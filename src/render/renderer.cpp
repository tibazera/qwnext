#include "render/renderer.h"

#include <vulkan/vulkan.h>
#ifdef _WIN32
#undef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#define WIN32_LEAN_AND_MEAN
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

#include <algorithm>
#include <mutex>
#include <tuple>
#include <memory>
#include <chrono>
#include <cctype>
#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdio>
#include <cstring>
#include <functional>
#include <future>
#include <map>
#include <stdexcept>
#include <thread>
#include <utility>

#include "render/sky.h"
#include "render/temporal.h"
#ifdef QWNEXT_DLSS
#include "render/dlss.h"
#endif
#include "refract.frag.h"
#include "world.frag.h"
#include "sky.frag.h"
#include "skybox.frag.h"
#include "world.vert.h"
#include "ui.frag.h"
#include "ui.vert.h"
#include "fx.frag.h"
#include "fx.vert.h"
#include "post.frag.h"
#include "fsr.frag.h"
#include "fxaa.frag.h"
#include "wide.frag.h"
#include "motion.frag.h"
#include "motion.vert.h"
#include "motion_camera.frag.h"
#include "post.vert.h"

#ifndef VK_AMD_anti_lag  // Vulkan headers older than 1.3.291 (Ubuntu 24.04): the declarations from the specification
#define VK_AMD_ANTI_LAG_EXTENSION_NAME "VK_AMD_anti_lag"
#define VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ANTI_LAG_FEATURES_AMD static_cast<VkStructureType>(1000476000)
#define VK_STRUCTURE_TYPE_ANTI_LAG_DATA_AMD static_cast<VkStructureType>(1000476001)
#define VK_STRUCTURE_TYPE_ANTI_LAG_PRESENTATION_INFO_AMD static_cast<VkStructureType>(1000476002)
enum VkAntiLagModeAMD { VK_ANTI_LAG_MODE_DRIVER_CONTROL_AMD, VK_ANTI_LAG_MODE_ON_AMD, VK_ANTI_LAG_MODE_OFF_AMD };
enum VkAntiLagStageAMD { VK_ANTI_LAG_STAGE_INPUT_AMD, VK_ANTI_LAG_STAGE_PRESENT_AMD };
struct VkPhysicalDeviceAntiLagFeaturesAMD { VkStructureType sType; void* pNext; VkBool32 antiLag; };
struct VkAntiLagPresentationInfoAMD { VkStructureType sType; void* pNext; VkAntiLagStageAMD stage; uint64_t frameIndex; };
struct VkAntiLagDataAMD {
    VkStructureType sType;
    const void* pNext;
    VkAntiLagModeAMD mode;
    uint32_t maxFPS;
    const VkAntiLagPresentationInfoAMD* pPresentationInfo;
};
typedef void(VKAPI_PTR* PFN_vkAntiLagUpdateAMD)(VkDevice, const VkAntiLagDataAMD*);
#endif

namespace qw {

std::vector<uint8_t> paletteToRgba(const std::vector<uint8_t>& idx, const std::array<uint8_t, 768>& pal) {
    std::vector<uint8_t> out(idx.size() * 4);
    for (size_t i = 0; i < idx.size(); i++) {
        const uint8_t c = idx[i];
        out[i * 4 + 0] = pal[c * 3 + 0];
        out[i * 4 + 1] = pal[c * 3 + 1];
        out[i * 4 + 2] = pal[c * 3 + 2];
        out[i * 4 + 3] = c >= 224 && c != 255 ? 255 : 0;
    }
    return out;
}

namespace {

struct VkError : std::runtime_error {
    using std::runtime_error::runtime_error;
};

void check(VkResult r, const char* what) {
    if (r != VK_SUCCESS) throw VkError(std::string(what) + " returned " + std::to_string(r));
}
#define VK(call) check((call), #call)

// Memory that many things of a map share: asking the driver once for each took most of a map's loading. Nothing is given
// back until the last of them goes, so only what lives as long as the map comes from here.
struct Block {
    VkDevice dev = VK_NULL_HANDLE;
    const std::atomic<bool>* keep = nullptr;  // the device did not go idle: nothing is freed any more
    VkDeviceMemory mem = VK_NULL_HANDLE;
    void* map = nullptr;
    VkDeviceSize size = 0, used = 0;
    uint32_t type = 0;
    ~Block() { if (mem && !*keep) vkFreeMemory(dev, mem, nullptr); }
};

struct Buffer {
    std::shared_ptr<Block> block;  // or mem, its own
    VkBuffer buf = VK_NULL_HANDLE;
    VkDeviceMemory mem = VK_NULL_HANDLE;
    void* map = nullptr;
    VkDeviceSize size = 0;
};

struct Image {
    std::shared_ptr<Block> block;  // or mem, its own
    VkImage img = VK_NULL_HANDLE;
    VkDeviceMemory mem = VK_NULL_HANDLE;
    VkImageView view = VK_NULL_HANDLE;
    uint32_t w = 0, h = 0, d = 1;  // d above 1: a volume
    uint32_t layers = 1;  // 6: a cube
    uint32_t mips = 1;  // mip levels; upload() fills levels past 0 by blitting
};

struct Batch {
    uint32_t firstIndex, indexCount;
    int32_t texture;  // index into textures_, or the missing texture
    bool lit;
};

struct PushConstants {
    float mvp[16];
    float texSize[2];
    float lit;
    float ambient;  // light level when lit == 0
    float eye[3];   // camera origin (sky direction)
    float time;     // seconds (water warp, sky scroll)
    float kind;     // 0 = plain, 1 = turbulent water/slime/lava ("*" textures), 2 = sky ("sky*"), 0.25 = holes ("{" textures)
    float lerp;     // alias models: 0 = previous pose (binding 1), 1 = current pose
    float shade[2];  // alias models: see world.vert
    float tint[3];  // coloured lights on alias models: added to ambient per channel
    float pad2;
};
static_assert(sizeof(PushConstants) == 128 && offsetof(PushConstants, tint) == 112, "matches the GLSL push constant block");

// QWNext effects (fx.vert, fx.frag): 128 bytes, the least any Vulkan device offers.
struct FxPush {
    float mvp[16];
    float right[3], clock;
    float up[3];
    float wet;                 // 1 = the eye is under water
    float eye[3], depthA;      // view distance = depthB / (depth - depthA)
    float depthB, boost, pixel, through;  // through: what see-through water lets by; boost: brightness of what adds light; pixel: half a pixel at distance 1
};
static_assert(sizeof(FxPush) == 128, "matches the GLSL push constant block");
struct PostPush { float texel[2]; float mode, strength; };
struct MotionPush { float mvp[16]; float before[3][4]; float jitter[2]; float lerp, lerpBefore; };
static_assert(sizeof(MotionPush) == 128, "matches motion.vert");

constexpr VkFormat kLdr = VK_FORMAT_R8G8B8A8_UNORM, kHdr = VK_FORMAT_R16G16B16A16_SFLOAT, kMotion = VK_FORMAT_R16G16_SFLOAT;
constexpr size_t kMaxFx = 32768;     // live effect particles; past that new ones are dropped
constexpr uint32_t kBloomLevels = 4;  // a quarter of the size down to 1/32: the half-size level cost more than all the others

constexpr size_t kMaxLights = 32;  // MAX_DLIGHTS; world.frag has the same array size

struct Model {
    Buffer vbuf, ibuf;
    uint32_t vertsPerPose = 0, poses = 0, indices = 0;
    int texture = -1;  // index into modelTextures_
    float texSize[2] = {1, 1};
    float low[3] = {}, high[3] = {};  // the box around it in every pose
    bool sprite = false;  // kMdlSpriteFlag: faces the camera, index 255 see-through, fullbright
};

// Between two questions of a loop that does not sleep: spares the processor and the driver.
inline void breathe() {
#if defined(__x86_64__) || defined(__i386__)
    __builtin_ia32_pause();
#else
    std::this_thread::yield();
#endif
}

// Sleeping on a word. MinGW's own atomic wait goes through winpthreads semaphores, some 40 us a frame.
void waitWhile(std::atomic<uint32_t>& state, uint32_t value) {
#ifdef _WIN32
    while (state.load(std::memory_order_acquire) == value) WaitOnAddress(&state, &value, sizeof value, INFINITE);
#else
    state.wait(value, std::memory_order_acquire);
#endif
}
void setState(std::atomic<uint32_t>& state, uint32_t value) {
    state.store(value, std::memory_order_release);
#ifdef _WIN32
    WakeByAddressAll(&state);
#else
    state.notify_all();
#endif
}

VKAPI_ATTR VkBool32 VKAPI_CALL onDebug(VkDebugUtilsMessageSeverityFlagBitsEXT, VkDebugUtilsMessageTypeFlagsEXT type,
                                       const VkDebugUtilsMessengerCallbackDataEXT* m, void* user) {
    // The loader announces layers forced on by VK_LOADER_LAYERS_ENABLE; that is not a problem.
    if (type == VK_DEBUG_UTILS_MESSAGE_TYPE_GENERAL_BIT_EXT && m->pMessage && std::strstr(m->pMessage, "VK_LOADER_LAYERS_ENABLE"))
        return VK_FALSE;
    static_cast<std::atomic<unsigned>*>(user)->fetch_add(1);
    std::fprintf(stderr, "vulkan: %s\n", m->pMessage);
    return VK_FALSE;
}

class VkRenderer final : public Renderer {
public:
    ~VkRenderer() override {
        // A device that never went idle may still be using anything: leave every Vulkan object to process exit
        // rather than free one under the GPU. ponytail: leak on that fatal path; a device-lost recovery would rebuild.
        stopPresenter();
        if (dev_ && !settle()) return;  // no second wait when the client already settled
        destroyWorld();
        destroyTarget();
        // Known limit without VK_EXT_swapchain_maintenance1: vkDeviceWaitIdle does not formally cover unfenced presents,
        // so teardown right after a swapchain change relies on the driver having finished them (all tested drivers do).
        destroySwapchain();
        freeRetired(true);
        if (dev_)
            for (Frame& f : frames_) { destroy(f.uiVerts); destroy(f.uiIdx); destroy(f.partVerts); destroy(f.lightmap); }  // the members only alias these
        if (surface_) vkDestroySurfaceKHR(instance_, surface_, nullptr);
        while (!cleanup_.empty()) { cleanup_.back()(); cleanup_.pop_back(); }
    }

    void init(const RendererOptions& opt) {
        VkApplicationInfo app{VK_STRUCTURE_TYPE_APPLICATION_INFO};
        app.pApplicationName = "QWNext";
        app.apiVersion = VK_API_VERSION_1_3;
        VkInstanceCreateInfo ici{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
        ici.pApplicationInfo = &app;
        const char* layer = "VK_LAYER_KHRONOS_validation";
        const char* exts[] = {VK_EXT_DEBUG_UTILS_EXTENSION_NAME, VK_EXT_VALIDATION_FEATURES_EXTENSION_NAME};
        VkDebugUtilsMessengerCreateInfoEXT dbg{VK_STRUCTURE_TYPE_DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT};
        dbg.messageSeverity = VK_DEBUG_UTILS_MESSAGE_SEVERITY_WARNING_BIT_EXT | VK_DEBUG_UTILS_MESSAGE_SEVERITY_ERROR_BIT_EXT;
        dbg.messageType = VK_DEBUG_UTILS_MESSAGE_TYPE_GENERAL_BIT_EXT | VK_DEBUG_UTILS_MESSAGE_TYPE_VALIDATION_BIT_EXT |
                          VK_DEBUG_UTILS_MESSAGE_TYPE_PERFORMANCE_BIT_EXT;
        dbg.pfnUserCallback = onDebug;
        dbg.pUserData = &messages_;
        const VkValidationFeatureEnableEXT sync = VK_VALIDATION_FEATURE_ENABLE_SYNCHRONIZATION_VALIDATION_EXT;
        VkValidationFeaturesEXT vf{VK_STRUCTURE_TYPE_VALIDATION_FEATURES_EXT};
        vf.pNext = &dbg;
        vf.enabledValidationFeatureCount = 1;
        vf.pEnabledValidationFeatures = &sync;
        std::vector<const char*> extList;
        for (const std::string& e : opt.instanceExtensions) extList.push_back(e.c_str());
        if (opt.validation) {
            ici.pNext = &vf;
            ici.enabledLayerCount = 1;
            ici.ppEnabledLayerNames = &layer;
            extList.insert(extList.end(), std::begin(exts), std::end(exts));
        }
#ifdef QWNEXT_DLSS
        dlss_ = dlss::load(extList);
#endif
        ici.enabledExtensionCount = static_cast<uint32_t>(extList.size());
        ici.ppEnabledExtensionNames = extList.data();
        wantSwapchain_ = !opt.instanceExtensions.empty();
        VK(vkCreateInstance(&ici, nullptr, &instance_));
        cleanup_.push_back([this] { vkDestroyInstance(instance_, nullptr); });
#ifdef QWNEXT_DLSS
        cleanup_.push_back([] { dlss::unload(); });
#endif
        if (opt.validation) {
            auto create = reinterpret_cast<PFN_vkCreateDebugUtilsMessengerEXT>(vkGetInstanceProcAddr(instance_, "vkCreateDebugUtilsMessengerEXT"));
            auto destroy = reinterpret_cast<PFN_vkDestroyDebugUtilsMessengerEXT>(vkGetInstanceProcAddr(instance_, "vkDestroyDebugUtilsMessengerEXT"));
            if (!create || !destroy) throw VkError("debug utils unavailable");
            VK(create(instance_, &dbg, nullptr, &messenger_));
            cleanup_.push_back([this, destroy] { destroy(instance_, messenger_, nullptr); });
        }

        uint32_t n = 0;
        VK(vkEnumeratePhysicalDevices(instance_, &n, nullptr));
        std::vector<VkPhysicalDevice> pds(n);
        VK(vkEnumeratePhysicalDevices(instance_, &n, pds.data()));
        // Prefer a discrete GPU, then integrated, then anything (lavapipe in CI).
        int best = -1;
        std::string seen;  // cards with an older Vulkan
        for (VkPhysicalDevice pd : pds) {
            gpus_.emplace_back();
            VkPhysicalDeviceProperties p;
            vkGetPhysicalDeviceProperties(pd, &p);
            if (p.apiVersion < VK_API_VERSION_1_3) {
                seen += std::string("\n") + p.deviceName + ": Vulkan " + std::to_string(VK_API_VERSION_MAJOR(p.apiVersion)) + "." + std::to_string(VK_API_VERSION_MINOR(p.apiVersion));
                continue;
            }
            gpus_.back() = p.deviceName;
            int score = static_cast<int>(gpus_.size()) - 1 == opt.device ? 9 : p.deviceType == VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU ? 3 : p.deviceType == VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU ? 2 : 1;
            uint32_t qn = 0;
            vkGetPhysicalDeviceQueueFamilyProperties(pd, &qn, nullptr);
            std::vector<VkQueueFamilyProperties> qf(qn);
            vkGetPhysicalDeviceQueueFamilyProperties(pd, &qn, qf.data());
            for (uint32_t i = 0; i < qn; i++)
                if ((qf[i].queueFlags & VK_QUEUE_GRAPHICS_BIT) && score > best) { best = score; pd_ = pd; qfi_ = i; }
        }
        if (!pd_) throw VkError("QWNext needs a graphics card and driver with Vulkan 1.3. Update the video driver first." + seen);
        VkPhysicalDeviceVulkan13Features f13{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES};
        VkPhysicalDeviceFeatures2 f2{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
        f2.pNext = &f13;
        vkGetPhysicalDeviceFeatures2(pd_, &f2);
        if (!f13.dynamicRendering || !f13.synchronization2) throw VkError("dynamic rendering or synchronization2 missing");
        VkPhysicalDeviceVulkan13Features want{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES};
#ifdef QWNEXT_DLSS
        dlss::Needs needs{};
        if (dlss_) {
            uint32_t qn = qfi_ + 1;
            std::vector<VkQueueFamilyProperties> qf(qn);
            vkGetPhysicalDeviceQueueFamilyProperties(pd_, &qn, qf.data());
            if (!dlss::supports(pd_, needs) || needs.queues >= qf[qfi_].queueCount) dlss_ = 0;
            else want = needs.f13, want.pNext = &needs.f12;
        }
#endif
        want.dynamicRendering = VK_TRUE;
        want.synchronization2 = VK_TRUE;
        VkPhysicalDeviceFeatures base{};
        base.samplerAnisotropy = f2.features.samplerAnisotropy;
        bc7_ = base.textureCompressionBC = f2.features.textureCompressionBC;
        if ((canTemporal_ = f2.features.shaderStorageImageExtendedFormats && f2.features.shaderStorageImageWriteWithoutFormat && Temporal::supported(pd_)))
            base.shaderStorageImageExtendedFormats = base.shaderStorageImageWriteWithoutFormat = VK_TRUE;
        float prio = 1;
        VkDeviceQueueCreateInfo qci{VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
        qci.queueFamilyIndex = qfi_;
        qci.queueCount = 1;
        qci.pQueuePriorities = &prio;
#ifdef QWNEXT_DLSS
        std::vector<float> prios(1 + needs.queues, 1.0f);
        if (dlss_) qci.queueCount = 1 + needs.queues, qci.pQueuePriorities = prios.data();
#endif
        VkDeviceCreateInfo dci{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
        std::vector<const char*> devExts;
        if (wantSwapchain_) devExts.push_back(VK_KHR_SWAPCHAIN_EXTENSION_NAME);
        // Optional: one result for each 2x2 pixels where the picture is soft anyway (the sky's clouds).
        uint32_t en = 0;
        VK(vkEnumerateDeviceExtensionProperties(pd_, nullptr, &en, nullptr));
        std::vector<VkExtensionProperties> have(en);
        VK(vkEnumerateDeviceExtensionProperties(pd_, nullptr, &en, have.data()));
        VkPhysicalDeviceFragmentShadingRateFeaturesKHR rate{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAGMENT_SHADING_RATE_FEATURES_KHR};
        if (std::any_of(have.begin(), have.end(), [](const VkExtensionProperties& e) { return !std::strcmp(e.extensionName, VK_KHR_FRAGMENT_SHADING_RATE_EXTENSION_NAME); })) {
            VkPhysicalDeviceFeatures2 q{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
            q.pNext = &rate;
            vkGetPhysicalDeviceFeatures2(pd_, &q);
            if ((coarse_ = rate.pipelineFragmentShadingRate == VK_TRUE)) {
                devExts.push_back(VK_KHR_FRAGMENT_SHADING_RATE_EXTENSION_NAME);
                rate = {VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAGMENT_SHADING_RATE_FEATURES_KHR};
                rate.pipelineFragmentShadingRate = VK_TRUE;
                rate.pNext = want.pNext;
                want.pNext = &rate;
            }
        }
        VkPhysicalDeviceAntiLagFeaturesAMD lag{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ANTI_LAG_FEATURES_AMD};
        bool antiLag = false;
        if (wantSwapchain_ && std::any_of(have.begin(), have.end(), [](const VkExtensionProperties& e) { return !std::strcmp(e.extensionName, VK_AMD_ANTI_LAG_EXTENSION_NAME); })) {
            VkPhysicalDeviceFeatures2 q{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
            q.pNext = &lag;
            vkGetPhysicalDeviceFeatures2(pd_, &q);
            if ((antiLag = lag.antiLag == VK_TRUE)) {
                devExts.push_back(VK_AMD_ANTI_LAG_EXTENSION_NAME);
                lag.pNext = want.pNext;
                want.pNext = &lag;
            }
        }
        const bool clocks = wantSwapchain_ && std::any_of(have.begin(), have.end(), [](const VkExtensionProperties& e) { return !std::strcmp(e.extensionName, VK_EXT_CALIBRATED_TIMESTAMPS_EXTENSION_NAME); });
        if (clocks) devExts.push_back(VK_EXT_CALIBRATED_TIMESTAMPS_EXTENSION_NAME);
#ifdef QWNEXT_DLSS
        if (dlss_)
            for (const char* e : needs.extensions)
                if (std::none_of(devExts.begin(), devExts.end(), [&](const char* h) { return !std::strcmp(h, e); })) devExts.push_back(e);
#endif
        dci.enabledExtensionCount = static_cast<uint32_t>(devExts.size());
        dci.ppEnabledExtensionNames = devExts.data();
        dci.pNext = &want;
        dci.pEnabledFeatures = &base;
        dci.queueCreateInfoCount = 1;
        dci.pQueueCreateInfos = &qci;
        VK(vkCreateDevice(pd_, &dci, nullptr, &dev_));
        cleanup_.push_back([this] { vkDestroyDevice(dev_, nullptr); });
        vkGetDeviceQueue(dev_, qfi_, 0, &queue_);
#ifdef QWNEXT_DLSS
        if (dlss_) {
            cleanup_.push_back([] { dlss::unload(); });  // before the device
            if (dlss::attach(instance_, pd_, dev_, qfi_)) {
                const auto take = [&](auto& f, const char* name) { if (const auto p = dlss::hooked(dev_, name)) f = reinterpret_cast<std::remove_reference_t<decltype(f)>>(p); };
                take(hook_.create, "vkCreateSwapchainKHR");
                take(hook_.destroy, "vkDestroySwapchainKHR");
                take(hook_.images, "vkGetSwapchainImagesKHR");
                take(hook_.acquire, "vkAcquireNextImageKHR");
                take(hook_.present, "vkQueuePresentKHR");
                take(hook_.idle, "vkDeviceWaitIdle");
            } else
                dlss_ = 0;
        }
#endif
        if (antiLag) antiLag_ = reinterpret_cast<PFN_vkAntiLagUpdateAMD>(vkGetDeviceProcAddr(dev_, "vkAntiLagUpdateAMD"));
        VkPhysicalDeviceProperties props;
        vkGetPhysicalDeviceProperties(pd_, &props);
        gpu_ = props.deviceName;
        if (base.samplerAnisotropy) maxAniso_ = props.limits.maxSamplerAnisotropy;
        sampleCounts_ = props.limits.framebufferColorSampleCounts & props.limits.framebufferDepthSampleCounts;

        VkFormatProperties fp;
        vkGetPhysicalDeviceFormatProperties(pd_, VK_FORMAT_D32_SFLOAT, &fp);
        if (!(fp.optimalTilingFeatures & VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT)) depthFormat_ = VK_FORMAT_X8_D24_UNORM_PACK32;  // one of the two always works; no stencil

        VkCommandPoolCreateInfo cpi{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
        cpi.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
        cpi.queueFamilyIndex = qfi_;
        VK(vkCreateCommandPool(dev_, &cpi, nullptr, &cmdPool_));
        cleanup_.push_back([this] { vkDestroyCommandPool(dev_, cmdPool_, nullptr); });
        VkCommandBufferAllocateInfo cai{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
        cai.commandPool = cmdPool_;
        cai.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
        cai.commandBufferCount = 1;
        VkFenceCreateInfo fci{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
        fci.flags = VK_FENCE_CREATE_SIGNALED_BIT;  // a slot not used yet must not block its first wait
        for (Frame& f : frames_) {
            VK(vkAllocateCommandBuffers(dev_, &cai, &f.cmd));
            VK(vkCreateFence(dev_, &fci, nullptr, &f.fence));
        }
        cleanup_.push_back([this] { for (Frame& f : frames_) vkDestroyFence(dev_, f.fence, nullptr); });
        cleanup_.push_back([this] { freeing_ = {}; for (Landing& l : landing_) destroy(l); destroy(batch_); closeBlocks(4); spare_.clear(); });
        cleanup_.push_back([this] { for (Upload& u : uploads_) { vkDestroyFence(dev_, u.fence, nullptr); destroy(u.staging); } });
        for (Upload& u : uploads_) {
            VK(vkAllocateCommandBuffers(dev_, &cai, &u.cmd));
            VK(vkCreateFence(dev_, &fci, nullptr, &u.fence));
        }
        cmd_ = frames_[0].cmd;
        fence_ = frames_[0].fence;

        uint32_t families = 0;
        vkGetPhysicalDeviceQueueFamilyProperties(pd_, &families, nullptr);
        std::vector<VkQueueFamilyProperties> fam(families);
        vkGetPhysicalDeviceQueueFamilyProperties(pd_, &families, fam.data());
        if (const uint32_t bits = fam[qfi_].timestampValidBits) {
            VkPhysicalDeviceProperties pp;
            vkGetPhysicalDeviceProperties(pd_, &pp);
            tickNs_ = pp.limits.timestampPeriod;
            tickMask_ = bits >= 64 ? UINT64_MAX : (uint64_t{1} << bits) - 1;
            VkQueryPoolCreateInfo qpi{VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO};
            qpi.queryType = VK_QUERY_TYPE_TIMESTAMP;
            qpi.queryCount = 2 * kFrames;
            VK(vkCreateQueryPool(dev_, &qpi, nullptr, &timePool_));
            cleanup_.push_back([this] { vkDestroyQueryPool(dev_, timePool_, nullptr); });
            if (clocks) bothClocks_ = reinterpret_cast<PFN_vkGetCalibratedTimestampsEXT>(vkGetDeviceProcAddr(dev_, "vkGetCalibratedTimestampsEXT"));
        }

        // Textures: linear with trilinear mipmaps and repeat (modern look); lightmap: linear and clamp, one level.
        texSampler_ = textureSampler(1, false, 0);
        cleanup_.push_back([this] { vkDestroySampler(dev_, texSampler_, nullptr); });
        worldSampler_ = textureSampler(1, false, 0);
        cleanup_.push_back([this] { vkDestroySampler(dev_, worldSampler_, nullptr); });
        VkSamplerCreateInfo si{VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO};
        si.magFilter = si.minFilter = VK_FILTER_LINEAR;
        si.mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST;
        si.maxLod = 0;
        si.addressModeU = si.addressModeV = si.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
        VK(vkCreateSampler(dev_, &si, nullptr, &lmSampler_));
        cleanup_.push_back([this] { vkDestroySampler(dev_, lmSampler_, nullptr); });

        VkDescriptorSetLayoutBinding b{0, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, nullptr};
        VkDescriptorSetLayoutCreateInfo dl{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO};
        dl.bindingCount = 1;
        dl.pBindings = &b;
        VK(vkCreateDescriptorSetLayout(dev_, &dl, nullptr, &setLayout_));
        cleanup_.push_back([this] { vkDestroyDescriptorSetLayout(dev_, setLayout_, nullptr); });

        VkDescriptorSetLayoutBinding lb{0, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, nullptr};
        dl.pBindings = &lb;
        VK(vkCreateDescriptorSetLayout(dev_, &dl, nullptr, &lightLayout_));
        cleanup_.push_back([this] { vkDestroyDescriptorSetLayout(dev_, lightLayout_, nullptr); });
        VkDescriptorPoolSize lps{VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, kFrames};
        VkDescriptorPoolCreateInfo lpi{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
        lpi.maxSets = kFrames;
        lpi.poolSizeCount = 1;
        lpi.pPoolSizes = &lps;
        VK(vkCreateDescriptorPool(dev_, &lpi, nullptr, &lightPool_));
        cleanup_.push_back([this] { if (!idleFailed_) vkDestroyDescriptorPool(dev_, lightPool_, nullptr); });
        for (Frame& f : frames_) {  // one light buffer per frame slot: the CPU rewrites it while the other frame draws
            f.light = createBuffer(64 + 48 * kMaxLights, VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT);
            std::memset(f.light.map, 0, f.light.size);
            VkDescriptorSetAllocateInfo ai{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
            ai.descriptorPool = lightPool_;
            ai.descriptorSetCount = 1;
            ai.pSetLayouts = &lightLayout_;
            VK(vkAllocateDescriptorSets(dev_, &ai, &f.lightSet));
            VkDescriptorBufferInfo bi{f.light.buf, 0, VK_WHOLE_SIZE};
            VkWriteDescriptorSet wr{VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET};
            wr.dstSet = f.lightSet;
            wr.descriptorCount = 1;
            wr.descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
            wr.pBufferInfo = &bi;
            vkUpdateDescriptorSets(dev_, 1, &wr, 0, nullptr);
        }
        cleanup_.push_back([this] { for (Frame& f : frames_) destroy(f.light); });
        lightBuf_ = frames_[0].light;
        lightSet_ = frames_[0].lightSet;

        VkPushConstantRange pcr{VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(PushConstants)};
        VkDescriptorSetLayout layouts[4] = {setLayout_, setLayout_, lightLayout_, setLayout_};  // the last: the scene's depth, for water that bends it
        VkPipelineLayoutCreateInfo pli{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
        pli.setLayoutCount = 4;
        pli.pSetLayouts = layouts;
        pli.pushConstantRangeCount = 1;
        pli.pPushConstantRanges = &pcr;
        VK(vkCreatePipelineLayout(dev_, &pli, nullptr, &pipeLayout_));
        cleanup_.push_back([this] { vkDestroyPipelineLayout(dev_, pipeLayout_, nullptr); });
        auto keep = [this](VkPipeline& slot, VkPipeline p) {
            slot = p;
            cleanup_.push_back([this, p] { vkDestroyPipeline(dev_, p, nullptr); });
        };
        cleanup_.push_back([this] { destroyScenePipelines(); });
        createScenePipelines();
        cleanup_.push_back([this] { destroy(skyNoise_); });
        cleanup_.push_back([this] { destroy(skyBox_); });
        keep(uiPipeline_, createPipeline(ui_vert, sizeof(ui_vert), ui_frag, sizeof(ui_frag), Kind::Ui, pipeLayout_, kLdr));

        // Effects and bloom: their own layouts, and one descriptor set per image they read (rewritten with the targets).
        pcr = {VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(FxPush)};
        pli.setLayoutCount = 1;
        VK(vkCreatePipelineLayout(dev_, &pli, nullptr, &fxLayout_));
        cleanup_.push_back([this] { vkDestroyPipelineLayout(dev_, fxLayout_, nullptr); });
        pcr = {VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(PostPush)};
        pli.setLayoutCount = 2;
        VK(vkCreatePipelineLayout(dev_, &pli, nullptr, &postLayout_));
        cleanup_.push_back([this] { vkDestroyPipelineLayout(dev_, postLayout_, nullptr); });
        for (int hdr = 0; hdr < 2; hdr++)
            keep(fxPipeline_[hdr], createPipeline(fx_vert, sizeof(fx_vert), fx_frag, sizeof(fx_frag), Kind::Fx, fxLayout_, hdr ? kHdr : kLdr));
        keep(downPipeline_, createPipeline(post_vert, sizeof(post_vert), post_frag, sizeof(post_frag), Kind::Post, postLayout_, kHdr));
        keep(upPipeline_, createPipeline(post_vert, sizeof(post_vert), post_frag, sizeof(post_frag), Kind::PostAdd, postLayout_, kHdr));
        keep(finalPipeline_, createPipeline(post_vert, sizeof(post_vert), post_frag, sizeof(post_frag), Kind::PostDepth, postLayout_, kLdr));
        keep(compositePipeline_, createPipeline(post_vert, sizeof(post_vert), post_frag, sizeof(post_frag), Kind::Post, postLayout_, kLdr));
        keep(motionPipeline_[0], createPipeline(post_vert, sizeof(post_vert), motion_camera_frag, sizeof(motion_camera_frag), Kind::PostDepth, fxLayout_, kMotion));
        keep(motionPipeline_[1], createPipeline(motion_vert, sizeof(motion_vert), motion_frag, sizeof(motion_frag), Kind::Motion, fxLayout_, kMotion));
        keep(easuPipeline_, createPipeline(post_vert, sizeof(post_vert), fsr_frag, sizeof(fsr_frag), Kind::Post, postLayout_, kLdr));
        keep(rcasPipeline_, createPipeline(post_vert, sizeof(post_vert), fsr_frag, sizeof(fsr_frag), Kind::PostDepth, postLayout_, kLdr));
        keep(fxaaPipeline_[0], createPipeline(post_vert, sizeof(post_vert), fxaa_frag, sizeof(fxaa_frag), Kind::Post, postLayout_, kLdr));
        keep(widePipeline_, createPipeline(post_vert, sizeof(post_vert), wide_frag, sizeof(wide_frag), Kind::PostDepth, postLayout_, kLdr));
        keep(fxaaPipeline_[1], createPipeline(post_vert, sizeof(post_vert), fxaa_frag, sizeof(fxaa_frag), Kind::PostDepth, postLayout_, kLdr));
        fxBuf_ = createBuffer(kMaxFx * sizeof(FxParticle), VK_BUFFER_USAGE_VERTEX_BUFFER_BIT);
        cleanup_.push_back([this] { destroy(fxBuf_); });
        fxDies_.assign(kMaxFx, 0);
        si.magFilter = si.minFilter = VK_FILTER_NEAREST;
        VK(vkCreateSampler(dev_, &si, nullptr, &depthSampler_));
        cleanup_.push_back([this] { vkDestroySampler(dev_, depthSampler_, nullptr); });
        VkDescriptorPoolSize fps{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, kBloomLevels + 9};
        VkDescriptorPoolCreateInfo fpi{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
        fpi.maxSets = fps.descriptorCount;
        fpi.poolSizeCount = 1;
        fpi.pPoolSizes = &fps;
        VK(vkCreateDescriptorPool(dev_, &fpi, nullptr, &targetPool_));
        cleanup_.push_back([this] { if (!idleFailed_) vkDestroyDescriptorPool(dev_, targetPool_, nullptr); });
        VkDescriptorSet* targetSets[kBloomLevels + 9] = {&wideSet_, &underSet_, &smoothSet_, &depthSet_, &hdrSet_, &skySet_, &sceneSet_, &easuSet_, &boxSet_};
        for (uint32_t i = 0; i < kBloomLevels; i++) targetSets[i + 9] = &bloomSets_[i];
        for (VkDescriptorSet* ts : targetSets) {
            VkDescriptorSetAllocateInfo ai{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
            ai.descriptorPool = targetPool_;
            ai.descriptorSetCount = 1;
            ai.pSetLayouts = &setLayout_;
            VK(vkAllocateDescriptorSets(dev_, &ai, ts));
        }
        // Overlay textures get their own pool: they outlive world reloads.
        VkDescriptorPoolSize ups{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1024};
        VkDescriptorPoolCreateInfo udp{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
        udp.flags = VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT;
        udp.maxSets = 1024;  // ponytail: fixed cap on live overlay textures (glyph atlases, images)
        udp.poolSizeCount = 1;
        udp.pPoolSizes = &ups;
        VK(vkCreateDescriptorPool(dev_, &udp, nullptr, &uiPool_));
        cleanup_.push_back([this] {
            for (auto& t : uiTextures_) if (t.img.img) destroy(t.img);
            if (!idleFailed_) vkDestroyDescriptorPool(dev_, uiPool_, nullptr);
        });
        si.magFilter = si.minFilter = VK_FILTER_LINEAR;
        VK(vkCreateSampler(dev_, &si, nullptr, &uiSampler_));
        cleanup_.push_back([this] { vkDestroySampler(dev_, uiSampler_, nullptr); });
        auto tiles = si;  // those that repeat, as the ground of a menu
        tiles.addressModeU = tiles.addressModeV = VK_SAMPLER_ADDRESS_MODE_REPEAT;
        VK(vkCreateSampler(dev_, &tiles, nullptr, &uiTiles_));
        cleanup_.push_back([this] { vkDestroySampler(dev_, uiTiles_, nullptr); });
        const uint8_t white[4] = {255, 255, 255, 255};
        std::string terr;
        if (createOverlayTexture(white, 1, 1, terr) != 0) throw VkError("white overlay texture: " + terr);
    }

    bool loadWorld(const BspWorld& w, const LightmapAtlas& atlas, const std::array<uint8_t, 768>& pal, std::string& err,
                   const std::vector<std::shared_ptr<Staged>>& ready) override {
        try {
            if (descPool_ || vbuf_.buf || !textures_.empty()) {  // of a world that is gone nothing is left to wait for, only this one's textures on their way
                idleOrThrow();
                destroyWorld();
            }
            // Textures, plus one grey checker for missing ones (last index).
            texSizes_.clear();
            texKinds_.clear();
            isWater_.clear();
            colorOf_.clear();
            skies_.clear();
            for (size_t ti = 0; ti < w.textures.size(); ti++) {
                const WorldTexture& t = w.textures[ti];
                textures_.reserve(textures_.size() + 1);
                if (Ready* up = ti < ready.size() ? static_cast<Ready*>(ready[ti].get()) : nullptr) {
                    if (up->staging.buf) submit(*up);
                    textures_.push_back(std::exchange(up->img, {}));
                } else {
                    const bool pic = !t.picture.rgba.empty() && !hasHoles(t.name);
                    const Picture own = pic ? Picture{} : ownPicture(t, pal);
                    const uint32_t tw = pic ? t.picture.w : own.w, th = pic ? t.picture.h : own.h;
                    textures_.push_back(createImage(tw, th, VK_FORMAT_R8G8B8A8_UNORM, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
                                                    VK_IMAGE_ASPECT_COLOR_BIT, mipCount(tw, th), 1, 1, 1, true));
                    upload(textures_.back(), pic ? t.picture.rgba.data() : own.rgba.data(), pic ? t.picture.rgba.size() : own.rgba.size());
                }
                texSizes_.push_back({static_cast<float>(t.width ? t.width : 64), static_cast<float>(t.height ? t.height : 64)});
                {
                    std::string low = t.name;
                    for (char& ch : low) ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
                    const auto has = [&](const char* s) { return low.find(s) != std::string::npos; };
                    colorOf_.push_back(isSky(t.name) ? 4 : low.empty() || low[0] != '*' ? -1 : has("lava") ? 2 : has("slime") ? 1 : has("tele") ? 3 : 0);
                    isWater_.push_back(colorOf_.back() == 0);
                }
                texKinds_.push_back(!t.name.empty() && t.name[0] == '*' ? 1.0f
                                    : isSky(t.name) ? 2.0f : hasHoles(t.name) ? 0.25f : 0.0f);
                skies_.push_back(texKinds_.back() == 2.0f ? skyTones(t, pal) : SkyTones{});
            }
            {  // the palette as a 256x1 texture: particles sample their colour from it
                std::vector<uint8_t> idx(256);
                for (int i = 0; i < 256; i++) idx[i] = static_cast<uint8_t>(i);
                auto rgba = paletteToRgba(idx, pal);
                textures_.push_back(createImage(256, 1, VK_FORMAT_R8G8B8A8_UNORM, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
                                                VK_IMAGE_ASPECT_COLOR_BIT, 1, 1, 1, 1, true));
                upload(textures_.back(), rgba.data(), rgba.size());
                texSizes_.push_back({256, 1});
                texKinds_.push_back(0);
                paletteTex_ = static_cast<int>(textures_.size() - 1);
            }
            {
                auto rgba = missingTexture();
                textures_.push_back(createImage(8, 8, VK_FORMAT_R8G8B8A8_UNORM, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
                                                VK_IMAGE_ASPECT_COLOR_BIT, 1, 1, 1, 1, true));
                upload(textures_.back(), rgba.data(), rgba.size());
                texSizes_.push_back({64, 64});
                texKinds_.push_back(0);
            }
            const uint32_t lmSize = atlas.size ? atlas.size : 1;
            std::vector<uint8_t> lmPixels = atlas.size ? atlas.pixels : std::vector<uint8_t>(atlas.channels, 128);
            lightmap_ = createImage(lmSize, lmSize, atlas.channels == 4 ? VK_FORMAT_R8G8B8A8_UNORM : VK_FORMAT_R8_UNORM, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
                                    VK_IMAGE_ASPECT_COLOR_BIT, 1, 1, 1, 1, true);
            upload(lightmap_, lmPixels.data(), lmPixels.size());
            lmPixels_ = std::move(lmPixels);  // whole, so that any of its rows can be sent again
            lmFirst_ = lmLast_ = 0;

            // Descriptor sets: one per texture (set 0) and one for the lightmap (set 1).
            // ponytail: fixed room for 2048 model skins (every precached model, sprite frame and player colour); a model past
            // that fails to load (raise it or add a second pool).
            VkDescriptorPoolSize ps{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, static_cast<uint32_t>(textures_.size() + 1 + 8192)};
            VkDescriptorPoolCreateInfo dpi{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
            dpi.maxSets = ps.descriptorCount;
            dpi.poolSizeCount = 1;
            dpi.pPoolSizes = &ps;
            VK(vkCreateDescriptorPool(dev_, &dpi, nullptr, &descPool_));
            texSets_.resize(textures_.size());
            for (size_t i = 0; i < textures_.size(); i++) texSets_[i] = makeSet(textures_[i].view, worldSampler_);
            texAnims_ = textureAnims(w.textures);
            texAnims_.resize(textures_.size());
            lmSet_ = makeSet(lightmap_.view, lmSampler_);

            // Per BSP model (0 = world, 1.. = submodels), group faces by (texture, lit) so each batch is one draw.
            const int32_t missing = static_cast<int32_t>(textures_.size() - 1);
            std::vector<uint32_t> indices;
            for (const BspWorld::Model& bm : w.models) {
                std::map<std::pair<int32_t, bool>, std::vector<uint32_t>> groups;
                for (uint32_t fi = bm.firstFace; fi < bm.firstFace + bm.numFaces; fi++) {
                    const WorldFace& f = w.faces[fi];
                    int32_t t = f.texture >= 0 && static_cast<size_t>(f.texture) < w.textures.size() ? f.texture : missing;
                    auto& v = groups[{t, f.lmW > 0}];
                    v.insert(v.end(), w.indices.begin() + f.firstIndex, w.indices.begin() + f.firstIndex + f.indexCount);
                }
                const uint32_t start = static_cast<uint32_t>(batches_.size());
                for (auto& [key, idx] : groups) {
                    batches_.push_back({static_cast<uint32_t>(indices.size()), static_cast<uint32_t>(idx.size()), key.first, key.second});
                    indices.insert(indices.end(), idx.begin(), idx.end());
                }
                modelBatches_.push_back({start, static_cast<uint32_t>(batches_.size())});
            }
            if (w.vertices.empty() || indices.empty()) throw VkError("world has no geometry");
            std::vector<WorldVertex> ends[2];  // the map's edges, four corners each: this end of the line and the other
            std::vector<uint32_t> corners;
            for (size_t mi = 0; mi < w.models.size(); mi++) {
                const uint32_t start = static_cast<uint32_t>(corners.size());
                for (const std::array<float, 6>& e : mi < w.creases.size() ? w.creases[mi] : worldCreases(w, w.models[mi])) {
                    const uint32_t at = static_cast<uint32_t>(ends[0].size());
                    for (int c = 0; c < 4; c++) {
                        WorldVertex a{}, b{};
                        std::memcpy(a.pos, &e[c < 2 ? 0 : 3], sizeof a.pos);
                        std::memcpy(b.pos, &e[c < 2 ? 3 : 0], sizeof b.pos);
                        a.st[0] = c == 0 || c == 3 ? 1.0f : -1.0f;  // seen from the other end the sides swap
                        ends[0].push_back(a);
                        ends[1].push_back(b);
                    }
                    for (const uint32_t c : {0, 1, 2, 2, 1, 3}) corners.push_back(at + c);
                }
                modelLines_.push_back({start, static_cast<uint32_t>(corners.size()) - start});
            }
            if (!corners.empty()) {
                for (int k = 0; k < 2; k++) lineEnds_[k] = createStaticBuffer(ends[k].data(), ends[k].size() * sizeof(WorldVertex), VK_BUFFER_USAGE_VERTEX_BUFFER_BIT, true);
                lineCorners_ = createStaticBuffer(corners.data(), corners.size() * 4, VK_BUFFER_USAGE_INDEX_BUFFER_BIT, true);
            }
            std::vector<WorldVertex> marked = w.vertices;  // world.vert has no room for a flag: a lightmap place 2 further says "under water"
            for (const WorldFace& f : w.faces)
                if (f.wet)
                    for (uint32_t i = 0; i < f.indexCount; i++) {
                        const uint32_t v = w.indices[f.firstIndex + i];
                        marked[v].lm[0] = w.vertices[v].lm[0] + 2;
                    }
            vbuf_ = createStaticBuffer(marked.data(), marked.size() * sizeof(WorldVertex), VK_BUFFER_USAGE_VERTEX_BUFFER_BIT, true);
            ibuf_ = createStaticBuffer(indices.data(), indices.size() * 4, VK_BUFFER_USAGE_INDEX_BUFFER_BIT, true);
            return true;
        } catch (const std::exception& e) {
            destroyWorld();
            err = e.what();
            return false;
        }
    }

    // A copy on its way: what it needs until its fence says that it is over.
    struct Landing {
        VkCommandPool pool = VK_NULL_HANDLE;
        VkCommandBuffer cmd = VK_NULL_HANDLE;
        VkFence fence = VK_NULL_HANDLE;
        std::vector<Buffer> staging;
        Image image;  // of a map that is gone (scrap)
    };
    // What a model or a picture needs on the GPU: created and copied to memory of its own, but not sent.
    // Nothing here touches the queue or the renderer's lists, so any thread may do it; submit() hands it over.
    struct Ready final : Staged {
        explicit Ready(VkRenderer& r) : r_(r) {}
        ~Ready() override {
            if (img.img && ahead) try { r_.idleOrThrow(); } catch (const std::exception&) {}  // never taken: its copy may still run
            r_.destroy(md);
            r_.destroy(img);
            r_.destroy(staging);
        }
        VkRenderer& r_;
        bool ahead = false;  // sendAhead
        Buffer staging;            // vertices, indices and, from `picture` on, the pixels; gone once submit() took it
        VkDeviceSize picture = 0;
        bool packed = false;  // BC7, with all its sizes
        Model md;   // no buffers: only a picture
        Image img;
    };
    std::shared_ptr<Ready> prepare(const MdlModel* m, const std::array<uint8_t, 768>* pal, const Picture* skin, int ofMap = 2) {
        auto up = std::make_shared<Ready>(*this);
        std::vector<uint8_t> own;
        if (!skin) {
            own = paletteToRgba(m->skin, *pal);
            if (m->flags & kMdlSpriteFlag)
                for (size_t i = 0; i < m->skin.size(); i++) own[i * 4 + 3] = m->skin[i] == 255 ? 0 : 255;
        }
        const bool packed = bc7_ && skin && !skin->packed.empty();
        const std::vector<uint8_t>& rgba = packed ? skin->packed : skin ? skin->rgba : own;
        const uint32_t w = packed ? skin->packedW : skin ? skin->w : m->skinWidth, h = packed ? skin->packedH : skin ? skin->h : m->skinHeight;
        if (!w || !h || rgba.size() != (packed ? packedSize(w, h) : size_t(w) * h * 4)) throw VkError("picture of a wrong size");
        std::vector<uint32_t> index;
        VkDeviceSize vertices = 0;
        if (m) {
            up->md.vertsPerPose = m->vertsPerPose;
            up->md.poses = m->vertsPerPose ? static_cast<uint32_t>(m->poses.size() / m->vertsPerPose) : 0;
            if (!up->md.poses) throw VkError("model has no poses");
            index = m->indices;
            if (index.empty()) for (uint32_t i = 0; i < m->vertsPerPose; i++) index.push_back(i);
            up->md.indices = static_cast<uint32_t>(index.size());
            up->md.sprite = (m->flags & kMdlSpriteFlag) != 0;
            up->md.texSize[0] = static_cast<float>(m->skinWidth);
            up->md.texSize[1] = static_cast<float>(m->skinHeight);
            vertices = m->poses.size() * sizeof(WorldVertex);
            for (int k = 0; k < 3; k++) up->md.low[k] = up->md.high[k] = m->poses[0].pos[k];
            for (const MdlVertex& p : m->poses)
                for (int k = 0; k < 3; k++) up->md.low[k] = std::min(up->md.low[k], p.pos[k]), up->md.high[k] = std::max(up->md.high[k], p.pos[k]);
        }
        const VkDeviceSize indices = index.size() * 4, picture = (vertices + indices + 15) / 16 * 16;
        up->staging = createBuffer(picture + rgba.size(), VK_BUFFER_USAGE_TRANSFER_SRC_BIT, true);
        uint8_t* to = static_cast<uint8_t*>(up->staging.map);
        if (m) {
            WorldVertex* v = reinterpret_cast<WorldVertex*>(to);
            for (const MdlVertex& p : m->poses) {
                WorldVertex one{};
                std::memcpy(one.pos, p.pos, sizeof one.pos);
                std::memcpy(one.st, p.st, sizeof one.st);
                std::memcpy(one.lm, p.normal, sizeof one.lm);  // nothing else needs that place: a model has no lightmap
                *v++ = one;
            }
            std::memcpy(to + vertices, index.data(), indices);
            up->md.vbuf = deviceBuffer(vertices, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT, ofMap);
            up->md.ibuf = deviceBuffer(indices, VK_BUFFER_USAGE_INDEX_BUFFER_BIT, ofMap);
        }
        std::memcpy(to + picture, rgba.data(), rgba.size());
        up->img = createImage(w, h, packed ? VK_FORMAT_BC7_UNORM_BLOCK : VK_FORMAT_R8G8B8A8_UNORM, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_ASPECT_COLOR_BIT, mipCount(w, h), 1, 1, 1, ofMap);
        up->packed = packed;
        up->picture = picture;
        return up;
    }
    std::shared_ptr<Staged> stageModel(const MdlModel& m, const std::array<uint8_t, 768>& pal, const Picture* skin) override {
        try { return prepare(&m, &pal, skin); } catch (const std::exception&) { return nullptr; }
    }
    // What the BSP itself has for a texture: its pixels, or a checker when there are none.
    static Picture ownPicture(const WorldTexture& t, const std::array<uint8_t, 768>& pal) {
        Picture p;
        if (!t.picture.rgba.empty()) {  // a pack's, but the holes are where the map has them
            p = t.picture;
            cutHoles(t, p);
            return p;
        }
        const bool ok = !t.pixels.empty() && t.width && t.height;
        p.w = ok ? t.width : 8;
        p.h = ok ? t.height : 8;
        p.rgba = ok ? paletteToRgba(t.pixels, pal) : missingTexture();
        if (ok && isSky(t.name)) skyAlpha(t, p.rgba);
        if (ok && hasHoles(t.name)) cutHoles(t, p);
        return p;
    }
    std::shared_ptr<Ready> ofWorld(const Picture& p) { return prepare(nullptr, nullptr, &p, 1); }
    std::shared_ptr<Staged> reclaimModel(int model) override {
        if (idleFailed_ || model < 0 || static_cast<size_t>(model) >= models_.size() || !models_[model].vbuf.buf) return nullptr;
        const int texture = models_[model].texture;
        auto up = std::static_pointer_cast<Ready>(reclaimSkin(texture));
        if (up) up->md = std::exchange(models_[model], {});
        return up;
    }
    std::shared_ptr<Staged> reclaimSkin(int skin) override {
        if (idleFailed_ || skin < 0 || static_cast<size_t>(skin) >= modelTextures_.size() || !modelTextures_[skin].img) return nullptr;
        auto up = std::make_shared<Ready>(*this);
        up->ahead = true;
        up->img = std::exchange(modelTextures_[skin], {});
        return up;
    }
    std::shared_ptr<Staged> stageTexture(const WorldTexture& t, const std::array<uint8_t, 768>& pal) override {
        try { return t.picture.rgba.empty() || hasHoles(t.name) ? ofWorld(ownPicture(t, pal)) : ofWorld(t.picture); } catch (const std::exception&) { return nullptr; }
    }
    bool sendAhead(Staged& s, std::string& err) override {
        Ready& up = static_cast<Ready&>(s);
        if (!up.staging.buf) return true;  // a model that a frame already took
        try { submit(up); up.ahead = true; } catch (const std::exception& e) { err = e.what(); return false; }
        return true;
    }
    std::shared_ptr<Staged> stagePicture(const Picture& p) override {
        try { return prepare(nullptr, nullptr, &p); } catch (const std::exception&) { return nullptr; }
    }
    // Its copies go to the GPU ahead of the next frame, which waits for nothing: the queue runs them in order. They gather in one
    // command buffer until something else is sent (flush): one for each texture, from many threads, took half of a map's loading.
    void submit(Ready& up) {
        if (idleFailed_) throw VkError("device did not go idle; command buffer not reusable");
        if (!up.staging.buf) throw VkError("already handed over");
        if (!batch_.cmd) {
            Landing fresh;
            try {
                VkCommandPoolCreateInfo cpi{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
                cpi.flags = VK_COMMAND_POOL_CREATE_TRANSIENT_BIT;
                cpi.queueFamilyIndex = qfi_;
                VK(vkCreateCommandPool(dev_, &cpi, nullptr, &fresh.pool));
                VkFenceCreateInfo fci{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
                VK(vkCreateFence(dev_, &fci, nullptr, &fresh.fence));
                VkCommandBufferAllocateInfo cai{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
                cai.commandPool = fresh.pool;
                cai.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
                cai.commandBufferCount = 1;
                VK(vkAllocateCommandBuffers(dev_, &cai, &fresh.cmd));
                VkCommandBufferBeginInfo bi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
                bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
                VK(vkBeginCommandBuffer(fresh.cmd, &bi));
            } catch (...) {
                destroy(fresh);
                throw;
            }
            batch_ = std::move(fresh);
        }
        batch_.staging.reserve(batch_.staging.size() + 1);  // nothing may throw once it is recorded
        if (up.md.vbuf.buf) {
            recordCopy(batch_.cmd, up.staging.buf, 0, up.md.vbuf);
            recordCopy(batch_.cmd, up.staging.buf, up.md.vbuf.size, up.md.ibuf);
        }
        up.packed ? recordPacked(batch_.cmd, up.img, up.staging.buf, up.picture) : recordUpload(batch_.cmd, up.img, up.staging.buf, up.picture, false);
        batch_.staging.push_back(std::exchange(up.staging, {}));
    }
    // Before anything else goes to the queue, and before a wait for it.
    void flush() {
        if (!batch_.cmd) return;
        landing_.reserve(landing_.size() + 1);
        finishPresent();
        landing_.push_back(std::exchange(batch_, {}));
        const Landing& l = landing_.back();
        VkCommandBufferSubmitInfo cbi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_SUBMIT_INFO};
        cbi.commandBuffer = l.cmd;
        VkSubmitInfo2 si{VK_STRUCTURE_TYPE_SUBMIT_INFO_2};
        si.commandBufferInfoCount = 1;
        si.pCommandBufferInfos = &cbi;
        settled_ = false;
        VkResult sent = vkEndCommandBuffer(l.cmd);
        if (sent == VK_SUCCESS) sent = vkQueueSubmit2(queue_, 1, &si, l.fence);
        if (sent != VK_SUCCESS) idleFailed_ = true;  // its pictures will never be there
        check(sent, "sending a map's copies");
    }
    // Gives back what the copies that are over used, on a thread of its own: freeing 64 MB takes up to 24 ms on Windows.
    // One copy at a time: the driver makes a frame wait while it frees, and all of a map in a row held one for 30 ms.
    void freeLanded() {
        if (freeing_.valid() && freeing_.wait_for(std::chrono::seconds(0)) != std::future_status::ready) return;
        if (landing_.empty()) {
            if (auto b = spareToFree()) freeing_ = std::async(std::launch::async, [b = std::move(b)]() mutable { b.reset(); });
            return;
        }
        if (landing_.front().fence && vkGetFenceStatus(dev_, landing_.front().fence) != VK_SUCCESS) return;  // they end in the order they were sent
        size_t n = 1;  // things of the old map have no fence and leave their memory in its block: all at once
        while (!landing_.front().fence && n < landing_.size() && !landing_[n].fence) n++;
        std::vector<Landing> over(std::make_move_iterator(landing_.begin()), std::make_move_iterator(landing_.begin() + static_cast<std::ptrdiff_t>(n)));
        landing_.erase(landing_.begin(), landing_.begin() + static_cast<std::ptrdiff_t>(n));
        freeing_ = std::async(std::launch::async, [this, over = std::move(over)]() mutable { for (Landing& l : over) destroy(l); });
    }
    int keepPicture(Ready& up) {  // its texture and set, in modelTextures_
        if (!descPool_) throw VkError("load the world before models");
        modelSets_.reserve(modelSets_.size() + 1);  // no push_back may throw once Vulkan objects exist
        modelTextures_.reserve(modelTextures_.size() + 1);
        const VkDescriptorSet set = makeSet(up.img.view, texSampler_);
        if (up.staging.buf) submit(up);  // or it went ahead
        modelSets_.push_back(set);
        modelTextures_.push_back(std::exchange(up.img, {}));
        return static_cast<int>(modelTextures_.size() - 1);
    }

    int loadModel(const MdlModel& m, const std::array<uint8_t, 768>& pal, std::string& err, const Picture* skin, const std::shared_ptr<Staged>& ready) override {
        try {
            const std::shared_ptr<Ready> up = ready ? std::static_pointer_cast<Ready>(ready) : prepare(&m, &pal, skin);
            models_.reserve(models_.size() + 1);
            const int texture = keepPicture(*up);
            models_.push_back(std::exchange(up->md, {}));
            models_.back().texture = texture;
            return static_cast<int>(models_.size() - 1);
        } catch (const std::exception& e) {
            err = e.what();
            return -1;
        }
    }

    int createSkin(int model, const std::vector<uint8_t>& indices, const std::array<uint8_t, 768>& pal, std::string& err) override {
        if (model < 0 || static_cast<size_t>(model) >= models_.size()) { err = "no such model"; return -1; }
        const uint32_t w = static_cast<uint32_t>(models_[model].texSize[0]), h = static_cast<uint32_t>(models_[model].texSize[1]);
        if (indices.size() != static_cast<size_t>(w) * h) { err = "skin size differs from the model's"; return -1; }
        return createSkin({w, h, paletteToRgba(indices, pal)}, err, nullptr);
    }
    int createSkin(const Picture& p, std::string& err, const std::shared_ptr<Staged>& ready) override {
        try {
            return keepPicture(ready ? static_cast<Ready&>(*ready) : *prepare(nullptr, nullptr, &p));
        } catch (const std::exception& e) {
            err = e.what();
            return -1;
        }
    }

    bool updateSkin(int skin, int model, const std::vector<uint8_t>& indices, const std::array<uint8_t, 768>& pal, std::string& err) override {
        try {
            if (skin < 0 || static_cast<size_t>(skin) >= modelTextures_.size()) throw VkError("no such skin");
            if (model < 0 || static_cast<size_t>(model) >= models_.size()) throw VkError("no such model");
            Image& img = modelTextures_[skin];
            if (indices.size() != static_cast<size_t>(img.w) * img.h) throw VkError("skin size differs");
            auto rgba = paletteToRgba(indices, pal);
            upload(img, rgba.data(), rgba.size(), true);
            return true;
        } catch (const std::exception& e) {
            err = e.what();
            return false;
        }
    }

    bool updateLightmap(const LightmapAtlas& atlas, std::string& err, uint32_t first, uint32_t last) override {
        const size_t row = size_t(atlas.size) * atlas.channels;
        if (!lightmap_.img || atlas.size != lightmap_.w || atlas.pixels.size() != lmPixels_.size()) {
            err = "lightmap atlas size changed; reload the world";
            return false;
        }
        last = std::min(last, atlas.size);
        if (first >= last) return true;
        std::memcpy(&lmPixels_[first * row], &atlas.pixels[first * row], (last - first) * row);
        lmFirst_ = lmLast_ > lmFirst_ ? std::min(lmFirst_, first) : first;
        lmLast_ = std::max(lmLast_, last);
        return true;
    }
    // In a frame's command buffer, before it draws: the lightmap rows that changed, from the frame slot's own buffer.
    void flushLightmap() {
        if (lmFirst_ >= lmLast_) return;
        Buffer& b = frames_[frameIndex_].lightmap;
        if (!b.buf || b.size < lmPixels_.size()) {  // only this slot's frames read it, and beginFrame waited for them
            destroy(b);
            b = createBuffer(lmPixels_.size(), VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
        }
        const VkDeviceSize row = lmPixels_.size() / lightmap_.h, at = lmFirst_ * row;
        std::memcpy(static_cast<uint8_t*>(b.map) + at, &lmPixels_[at], size_t(lmLast_ - lmFirst_) * row);
        imageBarrier(lightmap_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                     VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_NONE, VK_PIPELINE_STAGE_2_COPY_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT);
        VkBufferImageCopy reg{};
        reg.bufferOffset = at;
        reg.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        reg.imageOffset = {0, static_cast<int32_t>(lmFirst_), 0};
        reg.imageExtent = {lightmap_.w, lmLast_ - lmFirst_, 1};
        vkCmdCopyBufferToImage(cmd_, b.buf, lightmap_.img, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &reg);
        imageBarrier(lightmap_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                     VK_PIPELINE_STAGE_2_COPY_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_SHADER_READ_BIT);
        lmFirst_ = lmLast_ = 0;
    }

    bool renderOffscreen(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t width, uint32_t height, std::vector<uint8_t>& rgba, std::string& err,
                         const Overlay* overlay) override {
        try {
            if (idleFailed_) throw VkError("device did not go idle; command buffer not reusable");
            if (!width || !height || width > 8192 || height > 8192) throw VkError("bad target size");
            idleOrThrow();  // frames may be in flight on any slot
            ensureTarget(width, height);
            beginFrame();
            VK(vkResetCommandBuffer(cmd_, 0));
            VkCommandBufferBeginInfo bi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
            bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
            VK(vkBeginCommandBuffer(cmd_, &bi));
            flushLightmap();
            recordScene(cam, entities, width, height, overlay);
            VkBufferImageCopy reg{};
            reg.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
            reg.imageExtent = {width, height, 1};
            vkCmdCopyImageToBuffer(cmd_, color_.img, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, readback_.buf, 1, &reg);
            VkBufferMemoryBarrier2 hb{VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER_2};
            hb.srcStageMask = VK_PIPELINE_STAGE_2_COPY_BIT;
            hb.srcAccessMask = VK_ACCESS_2_TRANSFER_WRITE_BIT;
            hb.dstStageMask = VK_PIPELINE_STAGE_2_HOST_BIT;
            hb.dstAccessMask = VK_ACCESS_2_HOST_READ_BIT;
            hb.srcQueueFamilyIndex = hb.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
            hb.buffer = readback_.buf;
            hb.size = VK_WHOLE_SIZE;
            VkDependencyInfo di{VK_STRUCTURE_TYPE_DEPENDENCY_INFO};
            di.bufferMemoryBarrierCount = 1;
            di.pBufferMemoryBarriers = &hb;
            vkCmdPipelineBarrier2(cmd_, &di);
            VK(vkEndCommandBuffer(cmd_));
            submitAndWait();
            endFrame();
            rgba.assign(static_cast<const uint8_t*>(readback_.map), static_cast<const uint8_t*>(readback_.map) + size_t(width) * height * 4);
            return true;
        } catch (const std::exception& e) {
            err = e.what();
            return false;
        }
    }


    int createOverlayTexture(const uint8_t* rgba, uint32_t w, uint32_t h, std::string& err, bool tiles = false) override {
        try {
            if (!w || !h || w > 8192 || h > 8192) throw VkError("bad overlay texture size");
            UiTexture t;
            t.img = createImage(w, h, VK_FORMAT_R8G8B8A8_UNORM, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_ASPECT_COLOR_BIT);
            try {
                upload(t.img, rgba, size_t(w) * h * 4);
                return keepOverlay(t, tiles);
            } catch (...) {
                idle();  // its copy may be under way: freeing the image under the GPU lost the device
                destroy(t.img);
                throw;
            }
        } catch (const std::exception& e) {
            err = e.what();
            return -1;
        }
    }
    int createOverlayTexture(Staged& picture, std::string& err) override {
        try {
            Ready& up = static_cast<Ready&>(picture);
            submit(up);
            up.ahead = true;
            UiTexture t;
            t.img = up.img;
            const int slot = keepOverlay(t);
            up.img = {};
            return slot;
        } catch (const std::exception& e) {
            err = e.what();
            return -1;
        }
    }
    struct UiTexture { Image img; VkDescriptorSet set = VK_NULL_HANDLE; };
    int keepOverlay(UiTexture& t, bool tiles = false) {  // its set, and the first free place
        size_t slot = 0;
        while (slot < uiTextures_.size() && uiTextures_[slot].img.img) slot++;
        if (slot == uiTextures_.size()) uiTextures_.reserve(slot + 1);
        VkDescriptorSetAllocateInfo ai{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
        ai.descriptorPool = uiPool_;
        ai.descriptorSetCount = 1;
        ai.pSetLayouts = &setLayout_;
        VK(vkAllocateDescriptorSets(dev_, &ai, &t.set));
        VkDescriptorImageInfo ii{tiles ? uiTiles_ : uiSampler_, t.img.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
        VkWriteDescriptorSet wr{VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET};
        wr.dstSet = t.set;
        wr.descriptorCount = 1;
        wr.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        wr.pImageInfo = &ii;
        vkUpdateDescriptorSets(dev_, 1, &wr, 0, nullptr);
        if (slot == uiTextures_.size()) uiTextures_.push_back(t);
        else uiTextures_[slot] = t;
        return static_cast<int>(slot);
    }

    void releaseOverlayTexture(int handle) override {
        if (handle <= 0 || static_cast<size_t>(handle) >= uiTextures_.size() || !uiTextures_[handle].img.img) return;  // 0 = white, kept
        idle();
        if (!idleFailed_) vkFreeDescriptorSets(dev_, uiPool_, 1, &uiTextures_[handle].set);
        destroy(uiTextures_[handle].img);
        uiTextures_[handle] = UiTexture{};
    }

    void setViews(std::vector<View> others, const SplitLook& look) override { splitLook_ = look; views_ = std::move(others); if (views_.size() > 3) views_.resize(3); }
    void* vkInstance() const override { return instance_; }

    bool attachSurface(uint64_t surface, std::string& err) override {
        surface_ = reinterpret_cast<VkSurfaceKHR>(surface);
        VkBool32 ok = VK_FALSE;
        if (!wantSwapchain_ || vkGetPhysicalDeviceSurfaceSupportKHR(pd_, qfi_, surface_, &ok) != VK_SUCCESS || !ok) {
            err = "the graphics queue cannot present to this surface";
            return false;
        }
        return true;
    }

    bool present(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t width, uint32_t height, std::string& err,
                 const Overlay* overlay) override {
        try {
            if (!surface_) throw VkError("no surface attached");
            if (stalled_) throw VkError(kStalled);
            if (idleFailed_) throw VkError("device did not go idle; command buffer not reusable");
            if (!width || !height) return true;  // minimised
            if (!swapchain_ || reqW_ != width || reqH_ != height || swapVsync_ != vsync_ || swapTearFree_ != tearFree_ || swapCopied_ != (refraction_ > 0)) {
                takePresent();
                recreateSwapchain(width, height);
            }
            if (!swapchain_) return true;  // surface reports a zero extent right now
            width = swapW_;  // draw at the swapchain's real extent
            height = swapH_;
            ensureTarget(width, height);
            beginFrame();
            uint32_t idx = 0;
            if (direct_ && !reserved_) {  // the first frame of a swapchain
                takePresent();
                reserveImage();
                if (!reserved_) { if (!noImage_) destroySwapchain(); return true; }
            }
            Borrowed onScreen(*this);  // color_ is the window's own image until the end of this frame
            if (direct_) {
                idx = reservedImage_;
                acquired_ = reserveSems_[reserveAt_];
                reserveAt_ = (reserveAt_ + 1) % reserveSems_.size();
                reserved_ = false;
                onScreen.lend(swapImages_[idx], swapViews_[idx]);
            }
            VK(vkResetCommandBuffer(cmd_, 0));
            VkCommandBufferBeginInfo bi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
            bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
            VK(vkBeginCommandBuffer(cmd_, &bi));
            flushLightmap();
            recordScene(cam, entities, width, height, overlay);
            // The scene was recorded while the frame before was still being presented; from here on the swapchain is needed.
            takePresent();
            const VkResult ar = !swapchain_ ? VK_ERROR_OUT_OF_DATE_KHR : direct_ ? VK_SUCCESS : acquire(acquired_, idx);
            if (ar == VK_ERROR_OUT_OF_DATE_KHR || ar == VK_TIMEOUT) {  // this frame is dropped, and with it the lightmap rows it carried
                lmFirst_ = 0;
                lmLast_ = lmPixels_.empty() ? 0 : lightmap_.w;
                if (ar != VK_TIMEOUT) destroySwapchain();
                return true;
            }
            if (ar != VK_SUCCESS && ar != VK_SUBOPTIMAL_KHR) check(ar, "vkAcquireNextImageKHR");
            if (!direct_) {
            const VkImage sw = swapImages_[idx];
            imageBarrier(sw, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                         VK_PIPELINE_STAGE_2_BLIT_BIT, VK_ACCESS_2_NONE, VK_PIPELINE_STAGE_2_BLIT_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT);
            VkImageBlit blit{};
            blit.srcSubresource = blit.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
            blit.srcOffsets[1] = blit.dstOffsets[1] = {static_cast<int32_t>(width), static_cast<int32_t>(height), 1};
            vkCmdBlitImage(cmd_, color_.img, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, sw, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &blit,
                           VK_FILTER_NEAREST);
            imageBarrier(sw, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
                         VK_PIPELINE_STAGE_2_BLIT_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_2_NONE, VK_ACCESS_2_NONE);
            }
            VK(vkEndCommandBuffer(cmd_));
            VkSemaphoreSubmitInfo waitInfo{VK_STRUCTURE_TYPE_SEMAPHORE_SUBMIT_INFO};
            waitInfo.semaphore = acquired_;
            waitInfo.stageMask = direct_ ? VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT : VK_PIPELINE_STAGE_2_BLIT_BIT;
            VkSemaphoreSubmitInfo signalInfo{VK_STRUCTURE_TYPE_SEMAPHORE_SUBMIT_INFO};
            signalInfo.semaphore = rendered_[idx];
            signalInfo.stageMask = VK_PIPELINE_STAGE_2_ALL_COMMANDS_BIT;
            VkCommandBufferSubmitInfo cbi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_SUBMIT_INFO};
            cbi.commandBuffer = cmd_;
            VkSubmitInfo2 si{VK_STRUCTURE_TYPE_SUBMIT_INFO_2};
            si.waitSemaphoreInfoCount = 1;
            si.pWaitSemaphoreInfos = &waitInfo;
            si.commandBufferInfoCount = 1;
            si.pCommandBufferInfos = &cbi;
            si.signalSemaphoreInfoCount = 1;
            si.pSignalSemaphoreInfos = &signalInfo;
            flush();
            VK(vkResetFences(dev_, 1, &fence_));
            settled_ = false;  // work in flight again
            VK(vkQueueSubmit2(queue_, 1, &si, fence_));
            endFrame();  // kFrames in flight: the next present waits only for the frame that used its slot
            antiLagStage(VK_ANTI_LAG_STAGE_PRESENT_AMD);
            presented_ = true;
            if (direct_) reserveImage();  // now, while the swapchain is ours: the next frame is recorded during this present
            presentAside([this, idx, sem = rendered_[idx], chain = swapchain_] {
                VkPresentInfoKHR pi{VK_STRUCTURE_TYPE_PRESENT_INFO_KHR};
                pi.waitSemaphoreCount = 1;
                pi.pWaitSemaphores = &sem;
                pi.swapchainCount = 1;
                pi.pSwapchains = &chain;
                pi.pImageIndices = &idx;
                presentResult_ = hook_.present(queue_, &pi);
            });
            return true;
        } catch (const std::exception& e) {
            err = e.what();
            return false;
        }
    }

    bool readsBc7() const override { return bc7_; }
    uint64_t videoMemory() const override {
        VkPhysicalDeviceMemoryProperties m;
        vkGetPhysicalDeviceMemoryProperties(pd_, &m);
        uint64_t most = 0;
        for (uint32_t i = 0; i < m.memoryHeapCount; i++)
            if (m.memoryHeaps[i].flags & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) most = std::max<uint64_t>(most, m.memoryHeaps[i].size);
        return most;
    }
    double gpuMicros() const override { return gpuFrames_ ? gpuNs_ / 1000 / static_cast<double>(gpuFrames_) : 0; }
    void setVsync(bool on) override { vsync_ = on; }
    void setTearFree(bool on) override { tearFree_ = on; }
    bool tearFreeAvailable() const override { return mailbox_; }
    std::string gpuName() const override { return gpu_; }
    std::vector<std::string> gpuNames() const override { return gpus_; }
    bool lowLatencyAvailable() const override { return antiLag_ != nullptr; }
    void setLowLatency(int level) override {
        if (level == lowLatency_) return;
        lowLatency_ = std::clamp(level, 0, 2);
        if (!antiLag_ || lowLatency_) return;
        VkAntiLagDataAMD off{VK_STRUCTURE_TYPE_ANTI_LAG_DATA_AMD};  // no stage: only tells the driver to stop
        off.mode = VK_ANTI_LAG_MODE_OFF_AMD;
        antiLag_(dev_, &off);
    }
    void inputPoint() override {
        // At level 0 only the frame that still holds this one's buffers: waited for after the input, it would only make it older.
        // Level 1 costs no frames that could be measured: two in flight nearly always keep the GPU busy. An error shows up in beginFrame.
        if (dev_ && !idleFailed_) {
            const VkFence before = frames_[(frameIndex_ + static_cast<uint32_t>(lowLatency_)) % kFrames].fence;
            // Asked over and over for a moment first: sleeping and being woken by Windows takes longer than most of these waits.
            for (const double until = hostNs() + 500000; lowLatency_ && vkGetFenceStatus(dev_, before) == VK_NOT_READY && hostNs() < until;) breathe();
            try { waitFor(before); } catch (const VkError&) {}  // present tells it
        }
        lagFrame_++;
        antiLagStage(VK_ANTI_LAG_STAGE_INPUT_AMD);
        inputAt_ = delays_ ? hostNs() : 0;
    }
    void measureDelay(std::vector<float>* into) override { delays_ = into; }
    static double hostNs() {  // the clock that the driver compares with the GPU's
#ifdef _WIN32
        LARGE_INTEGER now, per;
        QueryPerformanceCounter(&now);
        QueryPerformanceFrequency(&per);
        return static_cast<double>(now.QuadPart) * 1e9 / static_cast<double>(per.QuadPart);
#else
        timespec t{};
        clock_gettime(CLOCK_MONOTONIC, &t);
        return static_cast<double>(t.tv_sec) * 1e9 + static_cast<double>(t.tv_nsec);
#endif
    }
    void noteDelay(uint64_t end) {
        const double asked = inputOf_[frameIndex_];
        if (!delays_ || !bothClocks_ || !asked) return;
        if (const double now = hostNs(); now - calibrated_ > 1e9) {  // the two drift apart
            VkCalibratedTimestampInfoEXT what[2] = {{VK_STRUCTURE_TYPE_CALIBRATED_TIMESTAMP_INFO_EXT}, {VK_STRUCTURE_TYPE_CALIBRATED_TIMESTAMP_INFO_EXT}};
            what[0].timeDomain = VK_TIME_DOMAIN_DEVICE_EXT;
#ifdef _WIN32
            what[1].timeDomain = VK_TIME_DOMAIN_QUERY_PERFORMANCE_COUNTER_EXT;
#else
            what[1].timeDomain = VK_TIME_DOMAIN_CLOCK_MONOTONIC_EXT;
#endif
            uint64_t t[2], off = 0;
            if (bothClocks_(dev_, 2, what, t, &off) != VK_SUCCESS) return;
            calibrated_ = now;
            gpuThen_ = t[0];
            hostThen_ = static_cast<double>(t[1]);
#ifdef _WIN32
            LARGE_INTEGER per;
            QueryPerformanceFrequency(&per);
            hostThen_ *= 1e9 / static_cast<double>(per.QuadPart);
#endif
        }
        const uint64_t ahead = (end - gpuThen_) & tickMask_, behind = (gpuThen_ - end) & tickMask_;
        const double at = hostThen_ + (ahead < behind ? static_cast<double>(ahead) : -static_cast<double>(behind)) * tickNs_;
        delays_->push_back(static_cast<float>((at - asked) / 1e6));
    }
    PFN_vkGetCalibratedTimestampsEXT bothClocks_ = nullptr;
    std::vector<float>* delays_ = nullptr;
    double inputAt_ = 0, inputOf_[8] = {}, calibrated_ = 0, hostThen_ = 0;  // inputOf_: per frame slot
    uint64_t gpuThen_ = 0;
    void antiLagStage(VkAntiLagStageAMD stage) {
        if (!antiLag_ || !lowLatency_) return;
        VkAntiLagPresentationInfoAMD info{VK_STRUCTURE_TYPE_ANTI_LAG_PRESENTATION_INFO_AMD};
        info.stage = stage;
        info.frameIndex = lagFrame_;
        VkAntiLagDataAMD data{VK_STRUCTURE_TYPE_ANTI_LAG_DATA_AMD};
        data.mode = VK_ANTI_LAG_MODE_ON_AMD;
        data.pPresentationInfo = &info;
        antiLag_(dev_, &data);
    }
    void setFsr(int mode) override {
        if (temporal_ && mode != fsr_) temporal_->w = 0;  // between FSR 2 and DLSS: made again in the next frame
        fsr_ = std::clamp(mode, 0, 3);
        smoothen();
    }
    void setFxaa(bool on) override { fxaa_ = on; }
    void setRenderScale(int percent) override {
        scale_ = std::clamp(percent, 25, 200);
        smoothen();
    }
    bool dlssAvailable() const override { return dlss_ != 0; }
    bool temporal() const { return fsr_ >= 2 && (canTemporal_ || dlss_) && scale_ <= 100; }
    void setSmoothing(int msaa, int anisotropy, bool pixels, int skip) override {
        askedMsaa_ = msaa;
        askedAniso_ = anisotropy;
        askedPixels_ = pixels;
        askedSkip_ = skip;
        smoothen();
    }
    void smoothen() {
        const int msaa = temporal() ? 1 : askedMsaa_, anisotropy = askedAniso_;  // FSR 2 smooths the edges itself and wants one sample
        const bool pixels = askedPixels_;
        const float bias = temporal() ? std::log2(float(scale_) / 100) - 1 : 0;  // AMD's rule: textures as sharp as the larger picture wants them
        uint32_t samples = 1;
        while (samples * 2 <= static_cast<uint32_t>(std::max(msaa, 1)) && (sampleCounts_ & (samples * 2))) samples *= 2;
        const float aniso = std::clamp(static_cast<float>(anisotropy), 1.0f, maxAniso_);
        try {
            if (temporal_ && !temporal()) {
                idleOrThrow();
                destroyTemporal();
            }
            if (samples != samples_) {
                idleOrThrow();
                destroyScenePipelines();
                destroyMs();
                samples_ = samples;
                createScenePipelines();
            }
            const int skip = std::clamp(askedSkip_, 0, 3);
            if (bias != bias_ || aniso != aniso_ || pixels != pixels_ || skip != skip_) {
                idleOrThrow();
                bias_ = bias;
                VkSampler fresh = textureSampler(aniso, pixels, 0), world = VK_NULL_HANDLE;
                try { world = textureSampler(aniso, pixels, skip); } catch (...) { vkDestroySampler(dev_, fresh, nullptr); throw; }
                vkDestroySampler(dev_, texSampler_, nullptr);
                vkDestroySampler(dev_, worldSampler_, nullptr);
                texSampler_ = fresh;
                worldSampler_ = world;
                aniso_ = aniso;
                pixels_ = pixels;
                skip_ = skip;
                for (size_t i = 0; i < texSets_.size(); i++) writeSet(texSets_[i], textures_[i].view, worldSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
                for (size_t i = 0; i < modelSets_.size(); i++) writeSet(modelSets_[i], modelTextures_[i].view, texSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
                if (skyBox_.img) writeSet(boxSet_, skyBox_.view, texSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
                if (skyNoise_.img) writeSet(skySet_, skyNoise_.view, texSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
            }
        } catch (const std::exception& e) {  // only a dying device gets here; the next frame says so to the caller
            std::fprintf(stderr, "vulkan: smoothing: %s\n", e.what());
        }
    }
    void setParticles(std::vector<DrawParticle> particles) override { particles_ = std::move(particles); }
    void setWide(float strength, float larger) override { wide_ = std::clamp(strength, 0.0f, 1.0f), larger_ = std::clamp(larger, 1.0f, 2.0f); }
    void setBloom(float strength, bool keeps) override { keepsColor_ = keeps; bloom_ = strength; }
    void addFx(const std::vector<FxParticle>& fresh, float clock, bool clear) override {
        if (clear) fxTail_ = fxHead_;
        fxClock_ = clock;
        while (fxTail_ < fxHead_ && fxDies_[fxTail_ % kMaxFx] <= clock) fxTail_++;
        // A slot is free once it is dead and no frame in flight reads it any more.
        const uint64_t held = std::min(fxTail_, *std::min_element(std::begin(fxDrawn_), std::end(fxDrawn_)));
        auto* map = static_cast<FxParticle*>(fxBuf_.map);
        for (const FxParticle& p : fresh) {
            if (fxHead_ - held >= kMaxFx) break;
            map[fxHead_ % kMaxFx] = p;
            fxDies_[fxHead_ % kMaxFx] = p.born + p.life;
            fxHead_++;
        }
    }
    void setLights(std::vector<DrawLight> lights) override { lights_ = std::move(lights); }
    void setGamma(float g) override { gamma_ = g; }
    void setFog(const Fog& f) override { fog_ = f; }
    void setShadows(const std::vector<std::array<float, 4>>& s, float dark) override { shadows_ = s; shadowDark_ = dark; }
    void setModelShade(int mode) override { modelShade_ = mode; }
    void setCaustics(float s) override { caustics_ = std::clamp(s, 0.0f, 2.0f); }
    void setMapLight(float t) override { mapLight_ = std::clamp(t, 0.02f, 3.0f); }
    void setContrast(float c) override { contrast_ = std::clamp(c, 1.0f, 3.0f); }
    void setFastSky(bool on) override { fastSky_ = on; }
    void setSkybox(const uint8_t* faces, uint32_t size) override {
        if (!size && !skyBox_.img) return;
        try {
            Image im;
            if (size) {
                im = createImage(size, size, VK_FORMAT_R8G8B8A8_UNORM, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_ASPECT_COLOR_BIT,
                                 mipCount(size, size), 1, 1, 6);
                try {
                    upload(im, faces, size_t{size} * size * 4 * 6);
                } catch (...) {
                    destroy(im);
                    throw;
                }
            }
            idleOrThrow();  // a frame may still show the old one
            destroy(skyBox_);
            skyBox_ = im;
            if (size) writeSet(boxSet_, im.view, texSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        } catch (const std::exception& e) {
            std::fprintf(stderr, "vulkan: no sky pictures: %s\n", e.what());
        }
    }
    void setSky3d(bool on) override {
        sky3d_ = on;
        if (!on || skyNoise_.img || skyFailed_) return;
        try {
            Image im = createImage(kSkyNoise, kSkyNoise, VK_FORMAT_R8G8_UNORM, VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
                                   VK_IMAGE_ASPECT_COLOR_BIT, mipCount(kSkyNoise, kSkyNoise), kSkyNoise);
            try {
                const std::vector<uint8_t> px = skyNoise();
                upload(im, px.data(), px.size());
            } catch (...) {
                destroy(im);
                throw;
            }
            skyNoise_ = im;
            writeSet(skySet_, im.view, texSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        } catch (const std::exception& e) {  // the classic sky then stays
            skyFailed_ = true;
            std::fprintf(stderr, "vulkan: no sky noise: %s\n", e.what());
        }
    }
    void setDrawFlat(bool floors, bool walls, int floorColor, int wallColor, int mode) override {
        drawFlat_ = floors || walls;
        flat_[0] = floors ? static_cast<float>(floorColor) : -2.0f;  // as the shader wants it: -1 the texture's average, -2 textured
        flat_[1] = walls ? static_cast<float>(wallColor) : -2.0f;
        flat_[2] = static_cast<float>(mode);
    }
    float flat_[3] = {-2, -2, 0};
    void setWater(float alpha) override { water_ = alpha; }
    void setRefraction(int mode) override { refraction_ = std::clamp(mode, 0, 2); }
    void setOutline(float models, float world, int worldColor) override { outlineModels_ = models; outlineWorld_ = world; outlineColor_ = worldColor; }
    void setMapColors(const std::array<std::array<float, 3>, 5>& colors) override { mapColors_ = colors; }
    void setFastTurb(bool on) override { fastTurb_ = on; }
    Fog fog_;
    float mapLight_ = 1, caustics_ = 0;
    int modelShade_ = 0;
    std::vector<std::array<float, 4>> shadows_;
    float gamma_ = 1, contrast_ = 1, water_ = 0;
    int refraction_ = 0;
    bool fastSky_ = false, drawFlat_ = false, fastTurb_ = false, sky3d_ = false, skyFailed_ = false;
    bool settle() override {  // the one authoritative shutdown wait; the destructor reuses its result
        if (!dev_) return true;
        if (shutdownWaited_) return !idleFailed_;
        shutdownWaited_ = true;
        settled_ = false;  // one real device wait at shutdown: it also gives queued presents their best chance to finish
        if (!idle()) return false;
        settled_ = true;
        return true;
    }
    unsigned validationMessages() const override { return messages_.load(); }

private:
    static std::vector<uint8_t> missingTexture() {
        std::vector<uint8_t> p(8 * 8 * 4);
        for (int i = 0; i < 64; i++) {
            uint8_t v = ((i % 8) / 4 + (i / 8) / 4) % 2 ? 96 : 160;
            p[i * 4] = p[i * 4 + 1] = p[i * 4 + 2] = v;
            p[i * 4 + 3] = 0;
        }
        return p;
    }

    uint32_t memType(uint32_t bits, VkMemoryPropertyFlags want, VkMemoryPropertyFlags better = 0) {
        VkPhysicalDeviceMemoryProperties mp;
        vkGetPhysicalDeviceMemoryProperties(pd_, &mp);
        for (const VkMemoryPropertyFlags f : {want | better, want})
            for (uint32_t i = 0; i < mp.memoryTypeCount; i++)
                if ((bits & (1u << i)) && (mp.memoryTypes[i].propertyFlags & f) == f) return i;
        throw VkError("no suitable memory type");
    }

    // A place in a block for something of the map; none when it is large enough for memory of its own. Buffers and images
    // have blocks apart, so bufferImageGranularity never matters.
    // The first is small and each one after it four times the last: the driver clears what it gives, 64 MB took 13 to 46 ms, and
    // a map of Quake needs less than 10.
    static constexpr VkDeviceSize kBlock = 64 << 20, kFirstBlock = 8 << 20;
    std::mutex asking_;  // the driver is asked for memory by one thread at a time: forty at once kept it, and with it the frame, up to 45 ms
    std::shared_ptr<Block> open_[VK_MAX_MEMORY_TYPES][4];  // a map's buffers and images, then those of models and pictures: these outlive it
    std::pair<std::shared_ptr<Block>, VkDeviceSize> place(const VkMemoryRequirements& mr, uint32_t type, int kind, bool mapped) {
        const std::lock_guard lock(asking_);
        const bool alone = mr.size > kBlock / 2;  // a block of its own, which the next map may still use again
        std::shared_ptr<Block> one;
        std::shared_ptr<Block>& b = alone ? one : open_[type][kind];
        VkDeviceSize at = b ? (b->used + mr.alignment - 1) / mr.alignment * mr.alignment : 0;
        if (!b || at + mr.size > b->size) {
            Block* fresh = nullptr;
            {
                const std::lock_guard spare(spareLock_);
                for (auto it = spare_.begin(); it != spare_.end(); ++it)
                    if ((*it)->type == type && (*it)->size >= mr.size && (*it)->size <= std::max(kBlock, mr.size * 2)) {
                        fresh = it->release();
                        spare_.erase(it);
                        break;
                    }
                lastPlaced_ = std::chrono::steady_clock::now();
            }
            if (!fresh) {
                auto made = std::make_unique<Block>();
                made->dev = dev_;
                made->keep = &idleFailed_;
                made->type = type;
                made->size = alone ? mr.size : std::max(std::min(b ? b->size * 4 : kFirstBlock, kBlock), mr.size);
                VkMemoryAllocateInfo mai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO};
                mai.allocationSize = made->size;
                mai.memoryTypeIndex = type;
                if (allocateOrTakeBack(mai, made->mem) != VK_SUCCESS) return {};  // little is left: its own size may still fit
                if (mapped && vkMapMemory(dev_, made->mem, 0, VK_WHOLE_SIZE, 0, &made->map) != VK_SUCCESS) return {};
                fresh = made.release();
            }
            fresh->used = 0;
            b = std::shared_ptr<Block>(fresh, [this](Block* done) { giveBack(done); });
            at = 0;
        }
        b->used = at + mr.size;
        return {b, at};
    }
    // What a map no longer uses waits for the next one: the driver takes 2 to 9 ms for each block and serves one thread at a
    // time, which was all of the wait for a map in the new art. What nobody took 2 s later goes back, one a frame.
    std::mutex spareLock_;
    std::vector<std::unique_ptr<Block>> spare_;
    std::chrono::steady_clock::time_point lastPlaced_{};
    void giveBack(Block* b) {
        std::unique_ptr<Block> own(b);
        if (idleFailed_) return;
        const std::lock_guard lock(spareLock_);
        spare_.push_back(std::move(own));
    }
    std::unique_ptr<Block> spareToFree() {
        const std::lock_guard lock(spareLock_);
        if (spare_.empty() || std::chrono::steady_clock::now() - lastPlaced_ < std::chrono::seconds(2)) return nullptr;
        auto b = std::move(spare_.back());
        spare_.pop_back();
        return b;
    }
    VkResult allocate(const VkMemoryAllocateInfo& mai, VkDeviceMemory& mem) {
        const std::lock_guard lock(asking_);
        return allocateOrTakeBack(mai, mem);
    }
    VkResult allocateOrTakeBack(const VkMemoryAllocateInfo& mai, VkDeviceMemory& mem) {  // a full card: what waits for the next map goes first
        const VkResult got = vkAllocateMemory(dev_, &mai, nullptr, &mem);
        if (got == VK_SUCCESS) return got;
        { const std::lock_guard spare(spareLock_); spare_.clear(); }
        return vkAllocateMemory(dev_, &mai, nullptr, &mem);
    }
    void closeBlocks(int kinds = 2) {
        const std::lock_guard lock(asking_);
        for (auto& of : open_) for (int k = 0; k < kinds; k++) of[k].reset();
    }

    // Host-visible, coherent and persistently mapped: fine for M2's sizes (dm2 is ~1 MB of vertices).
    // ponytail: no device-local copies; add a staging upload if the vertex fetch shows up in profiles.
    Buffer createBuffer(VkDeviceSize size, VkBufferUsageFlags usage, bool ofMap = false) {
        Buffer b;
        b.size = size;
        VkBufferCreateInfo bci{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO};
        bci.size = size;
        bci.usage = usage;
        VK(vkCreateBuffer(dev_, &bci, nullptr, &b.buf));
        VkMemoryRequirements mr;
        vkGetBufferMemoryRequirements(dev_, b.buf, &mr);
        VkMemoryAllocateInfo mai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO};
        mai.allocationSize = mr.size;
        // What the CPU reads back wants its cache: without it a 1080p picture took 37 ms to copy.
        mai.memoryTypeIndex = memType(mr.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                                      usage == VK_BUFFER_USAGE_TRANSFER_DST_BIT ? VK_MEMORY_PROPERTY_HOST_CACHED_BIT : 0);
        if (ofMap)
            if (auto [block, at] = place(mr, mai.memoryTypeIndex, 0, true); block) {
                b.map = static_cast<char*>(block->map) + at;
                b.block = std::move(block);
                if (vkBindBufferMemory(dev_, b.buf, b.block->mem, at) != VK_SUCCESS) { destroy(b); throw VkError("buffer bind failed"); }
                return b;
            }
        if (allocate(mai, b.mem) != VK_SUCCESS) { destroy(b); throw VkError("buffer allocation failed"); }
        if (vkBindBufferMemory(dev_, b.buf, b.mem, 0) != VK_SUCCESS || vkMapMemory(dev_, b.mem, 0, VK_WHOLE_SIZE, 0, &b.map) != VK_SUCCESS) {
            destroy(b);
            throw VkError("buffer bind/map failed");
        }
        return b;
    }

    // One copy to the GPU, in a command buffer and staging memory of its own: no frame waits for it and it waits for none,
    // because the queue runs them in order. kUploads may be under way; the staging memory is kept and only grows.
    struct Upload {
        VkCommandBuffer cmd = VK_NULL_HANDLE;
        VkFence fence = VK_NULL_HANDLE;
        Buffer staging;
    };
    static constexpr uint32_t kUploads = 10;
    Upload uploads_[kUploads];
    uint32_t uploadIndex_ = 0;
    class UploadScope {  // cmd_ is the upload's while it lives
    public:
        UploadScope(VkRenderer& r, const void* data, VkDeviceSize bytes) : r_(r), up_(r.uploads_[r.uploadIndex_]), frame_(r.cmd_) {
            if (r.idleFailed_) throw VkError("device did not go idle; command buffer not reusable");
            r.uploadIndex_ = (r.uploadIndex_ + 1) % kUploads;
            VK(r.waitFor(up_.fence));
            if (!up_.staging.buf || up_.staging.size < bytes) {
                r.destroy(up_.staging);
                up_.staging = r.createBuffer(std::max<VkDeviceSize>(bytes, 1 << 20), VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
            }
            std::memcpy(up_.staging.map, data, bytes);
            VK(vkResetCommandBuffer(up_.cmd, 0));
            VkCommandBufferBeginInfo bi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
            bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
            VK(vkBeginCommandBuffer(up_.cmd, &bi));
            r.cmd_ = up_.cmd;
        }
        ~UploadScope() { r_.cmd_ = frame_; }
        const Buffer& staging() const { return up_.staging; }
        void submit() {
            VK(vkEndCommandBuffer(up_.cmd));
            r_.flush();
            r_.finishPresent();
            VkCommandBufferSubmitInfo cbi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_SUBMIT_INFO};
            cbi.commandBuffer = up_.cmd;
            VkSubmitInfo2 si{VK_STRUCTURE_TYPE_SUBMIT_INFO_2};
            si.commandBufferInfoCount = 1;
            si.pCommandBufferInfos = &cbi;
            VK(vkResetFences(r_.dev_, 1, &up_.fence));
            r_.settled_ = false;
            const VkResult sent = vkQueueSubmit2(r_.queue_, 1, &si, up_.fence);
            if (sent != VK_SUCCESS) r_.idleFailed_ = true;  // nothing will ever signal this fence: an error at the next use, not a wait without end
            check(sent, "vkQueueSubmit2");
        }
    private:
        VkRenderer& r_;
        Upload& up_;
        VkCommandBuffer frame_;
    };

    // Geometry that never changes after loading (world, model poses): device-local, filled through a staging copy, so
    // the GPU does not read it over the bus every frame. Not mapped (map stays null).
    Buffer createStaticBuffer(const void* data, VkDeviceSize size, VkBufferUsageFlags usage, bool ofMap = false) {
        UploadScope up(*this, data, size);
        Buffer b = deviceBuffer(size, usage, ofMap);
        try {
            recordCopy(cmd_, up.staging().buf, 0, b);
            up.submit();
        } catch (...) {
            idle();
            destroy(b);
            throw;
        }
        return b;
    }
    void recordCopy(VkCommandBuffer cmd, VkBuffer staging, VkDeviceSize at, const Buffer& b) {
        const VkBufferCopy region{at, 0, b.size};
        vkCmdCopyBuffer(cmd, staging, b.buf, 1, &region);
        VkBufferMemoryBarrier2 hb{VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER_2};
        hb.srcStageMask = VK_PIPELINE_STAGE_2_COPY_BIT;
        hb.srcAccessMask = VK_ACCESS_2_TRANSFER_WRITE_BIT;
        hb.dstStageMask = VK_PIPELINE_STAGE_2_VERTEX_INPUT_BIT;
        hb.dstAccessMask = VK_ACCESS_2_VERTEX_ATTRIBUTE_READ_BIT | VK_ACCESS_2_INDEX_READ_BIT;
        hb.srcQueueFamilyIndex = hb.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        hb.buffer = b.buf;
        hb.size = VK_WHOLE_SIZE;
        VkDependencyInfo di{VK_STRUCTURE_TYPE_DEPENDENCY_INFO};
        di.bufferMemoryBarrierCount = 1;
        di.pBufferMemoryBarriers = &hb;
        vkCmdPipelineBarrier2(cmd, &di);
    }
    Buffer deviceBuffer(VkDeviceSize size, VkBufferUsageFlags usage, int ofMap = 0) {  // 1: goes with it, 2: may stay for the next;  // recordCopy fills it
        Buffer b;
        b.size = size;
        try {
            VkBufferCreateInfo bci{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO};
            bci.size = size;
            bci.usage = usage | VK_BUFFER_USAGE_TRANSFER_DST_BIT;
            VK(vkCreateBuffer(dev_, &bci, nullptr, &b.buf));
            VkMemoryRequirements mr;
            vkGetBufferMemoryRequirements(dev_, b.buf, &mr);
            VkMemoryAllocateInfo mai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO};
            mai.allocationSize = mr.size;
            mai.memoryTypeIndex = memType(mr.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
            if (auto [block, where] = ofMap ? place(mr, mai.memoryTypeIndex, 2 * ofMap - 2, false) : std::pair<std::shared_ptr<Block>, VkDeviceSize>{}; block) {
                b.block = std::move(block);
                VK(vkBindBufferMemory(dev_, b.buf, b.block->mem, where));
            } else {
                VK(allocate(mai, b.mem));
                VK(vkBindBufferMemory(dev_, b.buf, b.mem, 0));
            }
        } catch (...) {
            destroy(b);
            throw;
        }
        return b;
    }
    static uint32_t mipCount(uint32_t w, uint32_t h) {
        uint32_t n = 1;
        for (uint32_t m = w > h ? w : h; m > 1; m >>= 1) n++;
        return n;
    }
    Image createImage(uint32_t w, uint32_t h, VkFormat fmt, VkImageUsageFlags usage, VkImageAspectFlags aspect, uint32_t mips = 1, uint32_t d = 1,
                      uint32_t samples = 1, uint32_t layers = 1, int ofMap = 0) {
        Image im;
        im.w = w;
        im.h = h;
        im.d = d;
        im.mips = mips;
        im.layers = layers;
        if (mips > 1) usage |= VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
        VkImageCreateInfo ici{VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO};
        ici.imageType = d > 1 ? VK_IMAGE_TYPE_3D : VK_IMAGE_TYPE_2D;
        ici.format = fmt;
        ici.extent = {w, h, d};
        ici.mipLevels = mips;
        ici.arrayLayers = layers;
        if (layers == 6) ici.flags = VK_IMAGE_CREATE_CUBE_COMPATIBLE_BIT;
        ici.samples = static_cast<VkSampleCountFlagBits>(samples);
        ici.tiling = VK_IMAGE_TILING_OPTIMAL;
        ici.usage = usage;
        VK(vkCreateImage(dev_, &ici, nullptr, &im.img));
        VkMemoryRequirements mr;
        vkGetImageMemoryRequirements(dev_, im.img, &mr);
        VkMemoryAllocateInfo mai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO};
        mai.allocationSize = mr.size;
        mai.memoryTypeIndex = memType(mr.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
        VkDeviceSize at = 0;
        if (ofMap) std::tie(im.block, at) = place(mr, mai.memoryTypeIndex, 2 * ofMap - 1, false);
        if ((!im.block && allocate(mai, im.mem) != VK_SUCCESS) || vkBindImageMemory(dev_, im.img, im.block ? im.block->mem : im.mem, at) != VK_SUCCESS) {
            destroy(im);
            throw VkError("image allocation failed");
        }
        VkImageViewCreateInfo vci{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO};
        vci.image = im.img;
        vci.viewType = layers == 6 ? VK_IMAGE_VIEW_TYPE_CUBE : d > 1 ? VK_IMAGE_VIEW_TYPE_3D : VK_IMAGE_VIEW_TYPE_2D;
        vci.format = fmt;
        if (fmt == VK_FORMAT_R8_UNORM) vci.components = {VK_COMPONENT_SWIZZLE_R, VK_COMPONENT_SWIZZLE_R, VK_COMPONENT_SWIZZLE_R, VK_COMPONENT_SWIZZLE_R};  // one value is a grey
        vci.subresourceRange = {aspect, 0, mips, 0, layers};
        if (vkCreateImageView(dev_, &vci, nullptr, &im.view) != VK_SUCCESS) {
            destroy(im);
            throw VkError("image view failed");
        }
        return im;
    }

    // After a failed idle wait a copy may still read or write anything: frees become no-ops (the handles are dropped
    // and left to process exit, no allocation on this path), and nothing reuses the command buffer.
    std::atomic<bool> idleFailed_{false};  // read by the threads that prepare models too

    // The one way to wait for the device: a failure latches idleFailed_ for good (frees become no-ops, no submits).
    // No submitted work pending: set by a successful fence wait or idle wait, cleared by each submit. Then idle() is free,
    // so UI texture releases and the shutdown settle() cost nothing in the usual case.
    bool settled_ = false;
    bool shutdownWaited_ = false;
    bool idle() {
        if (!idleFailed_) try { flush(); } catch (const std::exception&) {}  // it has set idleFailed_
        finishPresent();
        if (idleFailed_) return false;
        if (settled_) return true;
        if (hook_.idle(dev_) != VK_SUCCESS) idleFailed_ = true;
        else settled_ = true;
        return !idleFailed_;
    }
    // Inside a frame or an upload: a failed wait stops the call before it allocates, records or submits anything more.
    void idleOrThrow() {
        if (!idle()) throw VkError("device did not go idle");
    }
    // Never for ever: after 10 s without an answer the driver is gone, and the client ends with a message instead of a
    // frozen picture. In parts of a second, so a computer that slept does not count. idleFailed_: nothing waits for it again.
    static constexpr const char* kStalled = "the graphics card stopped answering for 10 s";
    bool stalled_ = false;
    VkResult waitFor(VkFence fence) {
        const Doing doing("waiting for the graphics card to finish a frame");
        VkResult r = VK_TIMEOUT;
        for (int k = 0; k < 10 && r == VK_TIMEOUT; k++) r = vkWaitForFences(dev_, 1, &fence, VK_TRUE, 1'000'000'000);
        if (r != VK_TIMEOUT) return r;
        idleFailed_ = stalled_ = true;
        throw VkError(kStalled);
    }
    // A submit's fence: if the wait fails the work may still be pending, so fall back to idle() (and its latch).
    void waitFence() {
        const VkResult r = waitFor(fence_);
        if (r == VK_SUCCESS) {
            settled_ = true;  // every submit goes through fence_ and is waited: nothing of ours is left on the GPU
            return;
        }
        idle();
        check(r, "vkWaitForFences");
    }

    void destroy(Buffer& b) {
        if (idleFailed_) {
            b = {};
            return;
        }
        if (b.buf) vkDestroyBuffer(dev_, b.buf, nullptr);
        if (b.mem) vkFreeMemory(dev_, b.mem, nullptr);
        b = {};
    }
    std::vector<Landing> landing_;
    Landing batch_;  // what submit() gathered
    std::future<void> freeing_;
    void destroy(Landing& l) {
        if (!idleFailed_) {
            if (l.pool) vkDestroyCommandPool(dev_, l.pool, nullptr);
            if (l.fence) vkDestroyFence(dev_, l.fence, nullptr);
        }
        for (Buffer& b : l.staging) destroy(b);
        destroy(l.image);
        l = {};
    }
    // What the GPU no longer uses, to be freed little by little by freeLanded: a map in one go held the frame for 80 ms.
    void scrap(Image& im) {
        if (im.img) { landing_.emplace_back(); landing_.back().image = std::exchange(im, {}); }
    }
    void scrap(Buffer& b) {
        if (b.buf) { landing_.emplace_back(); landing_.back().staging.push_back(std::exchange(b, {})); }
    }
    void destroy(Model& m) {
        destroy(m.vbuf);
        destroy(m.ibuf);
    }
    void destroy(Image& im) {
        if (idleFailed_) {
            im = {};
            return;
        }
        if (im.view) vkDestroyImageView(dev_, im.view, nullptr);
        if (im.img) vkDestroyImage(dev_, im.img, nullptr);
        if (im.mem) vkFreeMemory(dev_, im.mem, nullptr);
        im = {};
    }

    void unloadWorld() override {
        if (!dev_) return;
        idle();
        destroyWorld();
    }

    void destroyWorld() {
        if (!dev_) return;
        seen_ = false;
        closeBlocks();  // the next map has its own, so that this one's memory goes back
        for (Image& t : textures_) scrap(t);
        textures_.clear();
        paletteTex_ = -1;
        scrap(lightmap_);
        scrap(vbuf_);
        scrap(ibuf_);
        for (Buffer& b : lineEnds_) scrap(b);
        scrap(lineCorners_);
        modelLines_.clear();
        if (descPool_ && !idleFailed_) vkDestroyDescriptorPool(dev_, descPool_, nullptr);
        descPool_ = VK_NULL_HANDLE;
        texSets_.clear();
        batches_.clear();
        modelBatches_.clear();
        for (Model& md : models_) { scrap(md.vbuf); scrap(md.ibuf); }
        models_.clear();
        for (Image& t : modelTextures_) scrap(t);
        modelTextures_.clear();
        modelSets_.clear();
    }
    void destroyTarget() {
        if (!dev_) return;
        destroy(color_);
        destroy(broad_);
        destroy(depth_);
        destroy(scene_);
        destroy(easu_);
        destroy(smooth_);
        destroyTemporal();
        destroyHdr();
        destroyMs();
        destroy(readback_);
    }

    // r_msaa: the scene is drawn to these and resolved into the image it would go to with one sample.
    void destroyMs() {
        for (Image& c : msColor_) destroy(c);
        destroy(msDepth_);
    }
    void ensureMs(uint32_t w, uint32_t h, bool hdr) {
        if (msDepth_.img && (msDepth_.w != w || msDepth_.h != h)) {
            idleOrThrow();
            destroyMs();
        }
        if (!msDepth_.img) msDepth_ = createImage(w, h, depthFormat_, VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT, VK_IMAGE_ASPECT_DEPTH_BIT, 1, 1, samples_);
        if (!msColor_[hdr].img) msColor_[hdr] = createImage(w, h, hdr ? kHdr : kLdr, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT, VK_IMAGE_ASPECT_COLOR_BIT, 1, 1, samples_);
    }

    VkSampler textureSampler(float anisotropy, bool pixels, int skip) {
        VkSamplerCreateInfo si{VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO};
        si.magFilter = pixels ? VK_FILTER_NEAREST : VK_FILTER_LINEAR;
        si.minFilter = VK_FILTER_LINEAR;  // far away squares would only shimmer
        si.mipmapMode = VK_SAMPLER_MIPMAP_MODE_LINEAR;
        si.minLod = static_cast<float>(skip);
        si.mipLodBias = bias_;
        si.addressModeU = si.addressModeV = si.addressModeW = VK_SAMPLER_ADDRESS_MODE_REPEAT;
        si.maxLod = VK_LOD_CLAMP_NONE;
        si.anisotropyEnable = anisotropy > 1 ? VK_TRUE : VK_FALSE;
        si.maxAnisotropy = anisotropy;
        VkSampler s;
        VK(vkCreateSampler(dev_, &si, nullptr, &s));
        return s;
    }

    // What draws the scene, for samples_ samples per pixel. The first slot of each: 8-bit colour, the second: floating point.
    void createScenePipelines() {
        for (int hdr = 0; hdr < 2; hdr++) {
            const VkFormat f = hdr ? kHdr : kLdr;
            waterPipeline_[hdr] = createPipeline(world_vert, sizeof(world_vert), world_frag, sizeof(world_frag), Kind::Water, pipeLayout_, f);
            refractPipeline_[hdr] = createPipeline(world_vert, sizeof(world_vert), refract_frag, sizeof(refract_frag), Kind::Water, pipeLayout_, f);
            wallPipeline_[hdr] = createPipeline(world_vert, sizeof(world_vert), world_frag, sizeof(world_frag), Kind::Wall, pipeLayout_, f);
            pipeline_[hdr] = createPipeline(world_vert, sizeof(world_vert), world_frag, sizeof(world_frag), Kind::World, pipeLayout_, f);
            skyPipeline_[hdr] = createPipeline(world_vert, sizeof(world_vert), sky_frag, sizeof(sky_frag), Kind::Sky, pipeLayout_, f);
            boxPipeline_[hdr] = createPipeline(world_vert, sizeof(world_vert), skybox_frag, sizeof(skybox_frag), Kind::World, pipeLayout_, f);
        }
    }
    void destroyScenePipelines() {
        for (auto* set : {waterPipeline_, refractPipeline_, wallPipeline_, pipeline_, skyPipeline_, boxPipeline_})
            for (int hdr = 0; hdr < 2; hdr++) {
                vkDestroyPipeline(dev_, set[hdr], nullptr);
                set[hdr] = VK_NULL_HANDLE;
            }
    }

    void destroyHdr() {
        destroy(hdr_);
        for (Image& b : bloomImg_) destroy(b);
    }
    // The floating point scene and its bloom levels, made on first use (r_bloom) and whenever the 3D size changes.
    void ensureHdr(uint32_t w, uint32_t h) {
        if (hdr_.img && hdr_.w == w && hdr_.h == h) return;
        idleOrThrow();
        destroyHdr();
        const VkImageUsageFlags use = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
        hdr_ = createImage(w, h, kHdr, use, VK_IMAGE_ASPECT_COLOR_BIT);
        writeSet(hdrSet_, hdr_.view, lmSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        for (uint32_t i = 0; i < kBloomLevels; i++) {
            bloomImg_[i] = createImage(std::max(1u, w >> (i + 2)), std::max(1u, h >> (i + 2)), kHdr, use, VK_IMAGE_ASPECT_COLOR_BIT);
            writeSet(bloomSets_[i], bloomImg_[i].view, lmSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        }
    }

    void ensureScene(uint32_t w, uint32_t h) {
        if (scene_.img && scene_.w == w && scene_.h == h) return;
        idleOrThrow();
        destroy(scene_);
        scene_ = createImage(w, h, kLdr, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT);
        writeSet(sceneSet_, scene_.view, lmSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    }
    static constexpr float kSmoothSpots = 0.5f;  // how much FXAA softens single bright pixels: more blurs the textures
    // One full-screen pass into dst, whose old content is not needed; texel sizes from sizeOf.
    void drawInto(Image& dst, VkPipeline pipe, VkDescriptorSet src, const Image& sizeOf, float strength, float mode = 0) {
        toAttachment(dst.img);
        VkRenderingAttachmentInfo ca{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
        ca.imageView = dst.view;
        ca.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        ca.loadOp = VK_ATTACHMENT_LOAD_OP_DONT_CARE;
        ca.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        VkRenderingInfo ri{VK_STRUCTURE_TYPE_RENDERING_INFO};
        ri.renderArea = {{0, 0}, {dst.w, dst.h}};
        ri.layerCount = 1;
        ri.colorAttachmentCount = 1;
        ri.pColorAttachments = &ca;
        vkCmdBeginRendering(cmd_, &ri);
        setView(dst.w, dst.h);
        drawPost(pipe, src, sizeOf, mode, strength);
        vkCmdEndRendering(cmd_);
    }
    // scene_ (attachment) to color_ by FXAA, scaled if need be, then the overlay.
    void drawSmooth(const Camera& cam, uint32_t w, uint32_t h, const Overlay* overlay) {
        toSampled(scene_.img);
        drawWorld(cam, {}, w, h, color_.view, depth_.view, overlay, Pass::Smooth);
    }
    // scene_ (attachment) to color_ at full size by FSR 1, then the overlay.
    void drawFsr(const Camera& cam, uint32_t w, uint32_t h, const Overlay* overlay) {
        if (!easu_.img || easu_.w != w || easu_.h != h) {
            idleOrThrow();
            destroyTemporal();  // the two share a set
            destroy(easu_);
            easu_ = createImage(w, h, kLdr, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT);
            writeSet(easuSet_, easu_.view, lmSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        }
        if (fxaa_) {
            if (!smooth_.img || smooth_.w != scene_.w || smooth_.h != scene_.h) {
                idleOrThrow();
                destroy(smooth_);
                smooth_ = createImage(scene_.w, scene_.h, kLdr, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT);
                writeSet(smoothSet_, smooth_.view, lmSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
            }
            toSampled(scene_.img);
            drawInto(smooth_, fxaaPipeline_[0], sceneSet_, scene_, kSmoothSpots);
            std::swap(scene_, smooth_);
            std::swap(sceneSet_, smoothSet_);
        }
        toSampled(scene_.img);
        drawInto(easu_, easuPipeline_, sceneSet_, easu_, 0);
        toSampled(easu_.img);
        drawWorld(cam, {}, w, h, color_.view, depth_.view, overlay, Pass::Sharpen);
    }

    void destroyTemporal() {
        temporal_.reset();
        for (Image* i : {&motion_, &opaque_, &reactive_, &large_}) destroy(*i);
        seen_ = false;
    }
    // False: this device cannot after all, FSR 1 takes its place.
    bool ensureTemporal(uint32_t w, uint32_t h, uint32_t outW, uint32_t outH) {
        if (temporal_ && temporal_->w == w && temporal_->h == h && temporal_->outW == outW && temporal_->outH == outH) return true;
        if (failedTemporal_) return false;
        idleOrThrow();
        destroyTemporal();
        std::string err;
#ifdef QWNEXT_DLSS
        if (fsr_ == 3 && dlss_ && !(temporal_ = dlss::create(w, h, outW, outH, err))) std::fprintf(stderr, "vulkan: %s: FSR 2 takes its place\n", err.c_str());
#endif
        if (!temporal_ && !(temporal_ = Temporal::create(pd_, dev_, w, h, outW, outH, err))) {
            std::fprintf(stderr, "vulkan: %s\n", err.c_str());
            failedTemporal_ = true;
            return false;
        }
        motion_ = createImage(w, h, kMotion, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT);
        reactive_ = createImage(w, h, VK_FORMAT_R32_SFLOAT, VK_IMAGE_USAGE_STORAGE_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT);
        large_ = createImage(outW, outH, kLdr, VK_IMAGE_USAGE_STORAGE_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT);
        writeSet(easuSet_, large_.view, lmSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        destroy(easu_);  // its set now belongs to large_
        return true;
    }
    // The picture as it is before the effects, to find what they change.
    void keepOpaque(const Image& from, VkFormat format) {
        if (!opaque_.img || opaqueAs_ != format || opaque_.w != from.w || opaque_.h != from.h) {
            idleOrThrow();
            destroy(opaque_);
            opaque_ = createImage(from.w, from.h, opaqueAs_ = format, VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_COLOR_BIT);
            writeSet(underSet_, opaque_.view, lmSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        }
        imageBarrier(from.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                     VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT, VK_PIPELINE_STAGE_2_COPY_BIT, VK_ACCESS_2_TRANSFER_READ_BIT);
        imageBarrier(opaque_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                     VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_NONE, VK_PIPELINE_STAGE_2_COPY_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT);
        VkImageCopy part{};
        part.srcSubresource = part.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        part.extent = {from.w, from.h, 1};
        vkCmdCopyImage(cmd_, from.img, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, opaque_.img, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &part);
        imageBarrier(from.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                     VK_PIPELINE_STAGE_2_COPY_BIT, VK_ACCESS_2_NONE, VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT,
                     VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
        toSampled(opaque_.img, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_PIPELINE_STAGE_2_COPY_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT);
    }
    // The whole box of a model is beyond one side of the picture (with some room, for its outline).
    static bool outside(const Mat4& mvp, const Model& md) {
        int beyond[4] = {};
        for (int i = 0; i < 8; i++) {
            const float p[3] = {i & 1 ? md.high[0] : md.low[0], i & 2 ? md.high[1] : md.low[1], i & 4 ? md.high[2] : md.low[2]};
            float c[4];
            for (size_t k = 0; k < 4; k++) c[k] = mvp[k] * p[0] + mvp[4 + k] * p[1] + mvp[8 + k] * p[2] + mvp[12 + k];
            const float side = c[3] + 0.05f * std::abs(c[3]);
            beyond[0] += c[0] < -side, beyond[1] += c[0] > side, beyond[2] += c[1] < -side, beyond[3] += c[1] > side;
        }
        return std::any_of(beyond, beyond + 4, [](int n) { return n == 8; });
    }
    Mat4 clipOf(const Camera& cam, uint32_t w, uint32_t h) const {
        Mat4 m = viewProjection(cam, float(w) / float(h));
        for (int c = 0; c < 4; c++)
            for (int k = 0; k < 2; k++) m[c * 4 + k] += jitter_[k] * m[c * 4 + 3];
        return m;
    }
    // The same thing in the last frame, or nullptr. Things have no number here: the nearest of the same model is it.
    const DrawEntity* before(const DrawEntity& e, size_t at) const {
        const auto apart = [&](const DrawEntity& o) {
            if (o.model != e.model || o.brush != e.brush || o.inHand != e.inHand) return 1e9f;
            float d = 0;
            for (int k = 0; k < 3; k++) d += (o.origin[k] - e.origin[k]) * (o.origin[k] - e.origin[k]);
            return d;
        };
        if (at < seenEntities_.size() && apart(seenEntities_[at]) < 16) return &seenEntities_[at];  // most often in the same place of the list
        const DrawEntity* best = nullptr;
        float nearest = 100 * 100;
        for (const DrawEntity& o : seenEntities_)
            if (const float d = apart(o); d < nearest) nearest = d, best = &o;
        return best;
    }
    // motion_: how far every point of the picture went since the last frame. depth_ stays readable.
    // ponytail: outlines, sprites and see-through things move as what is behind them does; give them their own if they smear
    void drawMotion(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t w, uint32_t h) {
        const VkPipelineStageFlags2 z = VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT;
        imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL, z,
                     VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT, z | VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
                     VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_2_SHADER_SAMPLED_READ_BIT);
        imageBarrier(motion_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                     VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT, VK_ACCESS_2_NONE, VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
        VkRenderingAttachmentInfo ca{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
        ca.imageView = motion_.view;
        ca.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        ca.loadOp = VK_ATTACHMENT_LOAD_OP_DONT_CARE;
        ca.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        VkRenderingAttachmentInfo da{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
        da.imageView = depth_.view;
        da.imageLayout = VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL;
        da.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
        da.storeOp = VK_ATTACHMENT_STORE_OP_NONE;
        VkRenderingInfo ri{VK_STRUCTURE_TYPE_RENDERING_INFO};
        ri.renderArea = {{0, 0}, {w, h}};
        ri.layerCount = 1;
        ri.colorAttachmentCount = 1;
        ri.pColorAttachments = &ca;
        ri.pDepthAttachment = &da;
        vkCmdBeginRendering(cmd_, &ri);
        setView(w, h);
        // Seen from the eye of now: far from the middle of the map the difference of two large numbers would shake.
        const float aspect = float(w) / float(h);
        Camera then = seenCam_;
        for (int k = 0; k < 3; k++) then.origin[k] -= cam.origin[k];
        const Mat4 was = viewProjection(then, aspect);
        MotionPush pc{};
        const auto put = [&](const Mat4& m) {
            for (int c = 0; c < 4; c++) pc.before[0][c] = m[c * 4], pc.before[1][c] = m[c * 4 + 1], pc.before[2][c] = m[c * 4 + 3];
        };
        const auto push = [&] { vkCmdPushConstants(cmd_, fxLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc); };
        pc.jitter[0] = jitter_[0];
        pc.jitter[1] = jitter_[1];
        put(mul(was, fromPicture(cam, aspect)));
        vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, motionPipeline_[0]);
        vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, fxLayout_, 0, 1, &depthSet_, 0, nullptr);
        push();
        vkCmdDraw(cmd_, 3, 1, 0, 0);
        vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, motionPipeline_[1]);
        const Mat4 m = clipOf(cam, w, h);
        for (size_t i = 0; i < entities.size(); i++) {
            const DrawEntity& e = entities[i];
            const bool alias = e.model >= 0;
            if (alias ? static_cast<size_t>(e.model) >= models_.size() || models_[e.model].sprite || e.pose >= models_[e.model].poses || e.alpha < 1
                      : e.brush <= 0 || static_cast<size_t>(e.brush) >= modelBatches_.size()) continue;
            const DrawEntity* o = before(e, i);
            if (!o) continue;
            const bool samePoses = o->pose == e.pose && o->pose2 == e.pose2;
            if (!e.inHand && samePoses && o->lerp == e.lerp && o->length == e.length && !std::memcmp(o->origin, e.origin, sizeof e.origin) &&
                !std::memcmp(o->angles, e.angles, sizeof e.angles)) continue;  // stood still: the camera's motion is its own
            const Mat4 mvp = mul(m, entityMatrix(e));
            std::memcpy(pc.mvp, mvp.data(), sizeof pc.mvp);
            DrawEntity old = *o;
            for (int k = 0; k < 3; k++) old.origin[k] -= cam.origin[k];
            put(mul(was, entityMatrix(old)));
            pc.lerp = alias ? e.lerp : 1;
            pc.lerpBefore = alias && samePoses ? o->lerp : pc.lerp;
            push();
            if (!alias) {
                const VkBuffer both[2] = {vbuf_.buf, vbuf_.buf};
                const VkDeviceSize none[2] = {0, 0};
                vkCmdBindVertexBuffers(cmd_, 0, 2, both, none);
                vkCmdBindIndexBuffer(cmd_, ibuf_.buf, 0, VK_INDEX_TYPE_UINT32);
                vkCmdSetCullMode(cmd_, VK_CULL_MODE_NONE);
                for (uint32_t b = modelBatches_[e.brush].first; b < modelBatches_[e.brush].second; b++)
                    vkCmdDrawIndexed(cmd_, batches_[b].indexCount, 1, batches_[b].firstIndex, 0, 0);
                continue;
            }
            const Model& md = models_[e.model];
            const VkBuffer both[2] = {md.vbuf.buf, md.vbuf.buf};
            const VkDeviceSize pose = VkDeviceSize(md.vertsPerPose) * sizeof(WorldVertex);
            const VkDeviceSize from[2] = {e.pose * pose, (e.pose2 < md.poses ? e.pose2 : e.pose) * pose};
            vkCmdBindVertexBuffers(cmd_, 0, 2, both, from);
            vkCmdBindIndexBuffer(cmd_, md.ibuf.buf, 0, VK_INDEX_TYPE_UINT32);
            vkCmdSetCullMode(cmd_, VK_CULL_MODE_BACK_BIT);
            if (e.inHand) setView(w, h, 0.3f);
            vkCmdDrawIndexed(cmd_, md.indices, 1, 0, 0, 0);
            if (e.inHand) setView(w, h);
        }
        vkCmdEndRendering(cmd_);
        toSampled(motion_.img);
        imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                     z | VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_NONE, VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT, VK_ACCESS_2_SHADER_SAMPLED_READ_BIT);
    }
    // scene_ (attachment) and depth_ to color_ at full size by FSR 2, then the overlay. blended: what the effects were drawn into.
    void drawTemporal(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t w, uint32_t h, const Overlay* overlay, const Image* blended) {
        const uint32_t sw = scene_.w, sh = scene_.h;
        const auto now = std::chrono::steady_clock::now();
        float moved = 0;
        for (int k = 0; k < 3; k++) moved += (cam.origin[k] - seenCam_.origin[k]) * (cam.origin[k] - seenCam_.origin[k]);
        const bool fresh = !seen_ || moved > 100 * 100;  // another place: a teleport, a cut, another player
        if (fresh) seenCam_ = cam, seenEntities_ = entities;
        drawMotion(cam, entities, sw, sh);
        toSampled(scene_.img);
        imageBarrier(large_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_GENERAL, VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_NONE,
                     VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT, VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT);
        Temporal::Frame f{};
        const auto picture = [](const Image& i, VkFormat format) { return Temporal::Picture{i.img, i.view, i.w, i.h, format}; };
        f.color = picture(scene_, kLdr);
        f.depth = picture(depth_, depthFormat_);
        f.motion = picture(motion_, kMotion);
        f.out = picture(large_, kLdr);
        if (blended) {
            imageBarrier(reactive_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_GENERAL, VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT, VK_ACCESS_2_NONE,
                         VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT, VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT);
            f.opaque = picture(opaque_, opaqueAs_);
            f.blended = picture(*blended, opaqueAs_);
            f.reactive = picture(reactive_, VK_FORMAT_R32_SFLOAT);
        }
        f.jitter[0] = aside_[0];
        f.jitter[1] = aside_[1];
        f.milliseconds = std::clamp(std::chrono::duration<float, std::milli>(now - seenAt_).count(), 0.05f, 200.0f);
        f.nearest = 4;  // viewProjection's own
        f.farthest = cam.reach;
        f.fovY = 2 * std::atan(std::tan(cam.fovX * 3.14159265358979f / 360) * float(sh) / float(sw));
        f.reset = fresh;
        const bool done = temporal_->record(cmd_, f);
        if (!done && fsr_ == 3 && dlss_) std::fprintf(stderr, "vulkan: DLSS failed, FSR 2 takes its place\n"), dlss_ = 0, temporal_->w = 0;
        else if (!done) std::fprintf(stderr, "vulkan: FSR 2 failed, FSR 1 takes its place\n"), failedTemporal_ = true;
        seen_ = done;
        seenCam_ = cam;
        seenEntities_ = entities;
        seenAt_ = now;
        const VkPipelineStageFlags2 z = VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT;
        imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL,
                     VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT, VK_ACCESS_2_NONE, z, VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
        toSampled(large_.img, VK_IMAGE_LAYOUT_GENERAL, VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT, VK_ACCESS_2_SHADER_STORAGE_WRITE_BIT);
        jitter_[0] = jitter_[1] = 0;
        drawWorld(cam, {}, w, h, color_.view, depth_.view, overlay, Pass::Sharpen);
    }

    void ensureTarget(uint32_t w, uint32_t h) {
        const bool wide = bends();
        const uint32_t fw = wide ? uint32_t(float(w) * larger_) : w, fh = wide ? uint32_t(float(h) * larger_) : h;
        const uint32_t dw = std::max(fw, fw * scale_ / 100), dh = std::max(fh, fh * scale_ / 100);  // above 100% the scene is the larger one
        if (color_.img && color_.w == w && color_.h == h && !broad_.img == !wide && (!wide || (broad_.w == fw && broad_.h == fh)) && depth_.w == dw && depth_.h == dh) return;
        idleOrThrow();
        destroyTarget();
        color_ = createImage(w, h, VK_FORMAT_R8G8B8A8_UNORM, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
                             VK_IMAGE_ASPECT_COLOR_BIT);
        if (wide) {
            broad_ = createImage(fw, fh, kLdr, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT,
                                VK_IMAGE_ASPECT_COLOR_BIT);
            writeSet(wideSet_, broad_.view, lmSampler_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        }
        depth_ = createImage(dw, dh, depthFormat_, VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_ASPECT_DEPTH_BIT);
        writeSet(depthSet_, depth_.view, depthSampler_, VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL);
        readback_ = createBuffer(VkDeviceSize(w) * h * 4, VK_BUFFER_USAGE_TRANSFER_DST_BIT);
    }

    VkDescriptorSet makeSet(VkImageView view, VkSampler sampler) {
        VkDescriptorSetAllocateInfo ai{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
        ai.descriptorPool = descPool_;
        ai.descriptorSetCount = 1;
        ai.pSetLayouts = &setLayout_;
        VkDescriptorSet s;
        VK(vkAllocateDescriptorSets(dev_, &ai, &s));
        writeSet(s, view, sampler, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        return s;
    }
    void writeSet(VkDescriptorSet s, VkImageView view, VkSampler sampler, VkImageLayout layout) {
        VkDescriptorImageInfo ii{sampler, view, layout};
        VkWriteDescriptorSet wr{VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET};
        wr.dstSet = s;
        wr.descriptorCount = 1;
        wr.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        wr.pImageInfo = &ii;
        vkUpdateDescriptorSets(dev_, 1, &wr, 0, nullptr);
    }

    template <class... A> void imageBarrier(A... a) { barrier(cmd_, a...); }
    static void barrier(VkCommandBuffer cmd, VkImage img, VkImageAspectFlags aspect, VkImageLayout from, VkImageLayout to, VkPipelineStageFlags2 s0,
                      VkAccessFlags2 a0, VkPipelineStageFlags2 s1, VkAccessFlags2 a1, uint32_t mip = 0,
                      uint32_t mipCount = VK_REMAINING_MIP_LEVELS) {
        VkImageMemoryBarrier2 b{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER_2};
        b.srcStageMask = s0;
        b.srcAccessMask = a0;
        b.dstStageMask = s1;
        b.dstAccessMask = a1;
        b.oldLayout = from;
        b.newLayout = to;
        b.srcQueueFamilyIndex = b.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        b.image = img;
        b.subresourceRange = {aspect, mip, mipCount, 0, VK_REMAINING_ARRAY_LAYERS};
        VkDependencyInfo di{VK_STRUCTURE_TYPE_DEPENDENCY_INFO};
        di.imageMemoryBarrierCount = 1;
        di.pImageMemoryBarriers = &b;
        vkCmdPipelineBarrier2(cmd, &di);
    }

    void submitAndWait() {
        finishPresent();
        VkCommandBufferSubmitInfo cbi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_SUBMIT_INFO};
        cbi.commandBuffer = cmd_;
        VkSubmitInfo2 si{VK_STRUCTURE_TYPE_SUBMIT_INFO_2};
        si.commandBufferInfoCount = 1;
        si.pCommandBufferInfos = &cbi;
        flush();
        VK(vkResetFences(dev_, 1, &fence_));
        settled_ = false;  // work in flight again
        VK(vkQueueSubmit2(queue_, 1, &si, fence_));
        waitFence();
    }

    // Uploads tightly packed pixels into a sampled image and leaves it in SHADER_READ_ONLY_OPTIMAL.
    void upload(Image& im, const void* data, size_t bytes, bool wasSampled = false) {
        UploadScope up(*this, data, bytes);
        recordUpload(cmd_, im, up.staging().buf, 0, wasSampled);
        up.submit();
    }
    static VkDeviceSize packedLevel(uint32_t w, uint32_t h) { return VkDeviceSize{(w + 3) / 4} * ((h + 3) / 4) * 16; }
    static size_t packedSize(uint32_t w, uint32_t h) {
        size_t all = 0;
        for (uint32_t i = 0; i < mipCount(w, h); i++) all += packedLevel(std::max(w >> i, 1u), std::max(h >> i, 1u));
        return all;
    }
    // A picture whose smaller sizes come with it: copied as it is.
    void recordPacked(VkCommandBuffer cmd, const Image& im, VkBuffer staging, VkDeviceSize at) {
        barrier(cmd, im.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_NONE,
                VK_PIPELINE_STAGE_2_ALL_TRANSFER_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT);
        std::vector<VkBufferImageCopy> parts(im.mips);
        for (uint32_t i = 0; i < im.mips; i++) {
            const uint32_t w = std::max(im.w >> i, 1u), h = std::max(im.h >> i, 1u);
            parts[i].bufferOffset = at;
            parts[i].imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, i, 0, 1};
            parts[i].imageExtent = {w, h, 1};
            at += packedLevel(w, h);
        }
        vkCmdCopyBufferToImage(cmd, staging, im.img, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, im.mips, parts.data());
        barrier(cmd, im.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_PIPELINE_STAGE_2_ALL_TRANSFER_BIT,
                VK_ACCESS_2_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_SHADER_SAMPLED_READ_BIT, 0, im.mips);
    }
    void recordUpload(VkCommandBuffer cmd, const Image& im, VkBuffer staging, VkDeviceSize at, bool wasSampled) {
        barrier(cmd, im.img, VK_IMAGE_ASPECT_COLOR_BIT, wasSampled ? VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL : VK_IMAGE_LAYOUT_UNDEFINED,
                     VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_NONE,
                     VK_PIPELINE_STAGE_2_ALL_TRANSFER_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT);  // the copy and the mip blits
        VkBufferImageCopy reg{};
        reg.bufferOffset = at;
        reg.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, im.layers};
        reg.imageExtent = {im.w, im.h, im.d};
        vkCmdCopyBufferToImage(cmd, staging, im.img, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &reg);
        // Mip chain: each level a linear blit of the one above, which then goes to shader reads.
        int32_t mw = static_cast<int32_t>(im.w), mh = static_cast<int32_t>(im.h), md = static_cast<int32_t>(im.d);
        for (uint32_t i = 1; i < im.mips; i++) {
            barrier(cmd, im.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                         VK_PIPELINE_STAGE_2_ALL_TRANSFER_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_2_BLIT_BIT,
                         VK_ACCESS_2_TRANSFER_READ_BIT, i - 1, 1);
            VkImageBlit blit{};
            blit.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, i - 1, 0, im.layers};
            blit.srcOffsets[1] = {mw, mh, md};
            mw = mw > 1 ? mw / 2 : 1;
            mh = mh > 1 ? mh / 2 : 1;
            md = md > 1 ? md / 2 : 1;
            blit.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, i, 0, im.layers};
            blit.dstOffsets[1] = {mw, mh, md};
            vkCmdBlitImage(cmd, im.img, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, im.img, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &blit,
                           VK_FILTER_LINEAR);
            barrier(cmd, im.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                         VK_PIPELINE_STAGE_2_BLIT_BIT, VK_ACCESS_2_TRANSFER_READ_BIT, VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
                         VK_ACCESS_2_SHADER_SAMPLED_READ_BIT, i - 1, 1);
        }
        barrier(cmd, im.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                     VK_PIPELINE_STAGE_2_ALL_TRANSFER_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
                     VK_ACCESS_2_SHADER_SAMPLED_READ_BIT, im.mips - 1, 1);
    }

    VkShaderModule module(const uint32_t* code, size_t bytes) {
        VkShaderModuleCreateInfo ci{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO};
        ci.codeSize = bytes;
        ci.pCode = code;
        VkShaderModule m;
        VK(vkCreateShaderModule(dev_, &ci, nullptr, &m));
        return m;
    }

    // World: WorldVertex input, depth test. Sky: the same, shaded once per 2x2 pixels where the device can. Water: World with premultiplied alpha without depth writes. Ui: OverlayVertex, premultiplied alpha, no depth test. Fx: FxParticle per
    // instance, premultiplied alpha, depth test without writes. Post*: a full-screen triangle; PostAdd adds to the
    // target, PostDepth runs in a pass that has the depth buffer attached (the overlay follows in it).
    enum class Kind { World, Wall, Sky, Water, Ui, Fx, Post, PostAdd, PostDepth, Motion };
    VkPipeline createPipeline(const uint32_t* vcode, size_t vbytes, const uint32_t* fcode, size_t fbytes, Kind kind, VkPipelineLayout layout,
                              VkFormat colorFormat) {
        const bool ui = kind == Kind::Ui, fx = kind == Kind::Fx, water = kind == Kind::Water, world = kind == Kind::World || kind == Kind::Wall || kind == Kind::Sky || water;
        const bool motion = kind == Kind::Motion, post = !ui && !fx && !world && !motion;
        VkPipeline result = VK_NULL_HANDLE;
        VkShaderModule vs = module(vcode, vbytes);
        VkShaderModule fs = VK_NULL_HANDLE;
        try {
            fs = module(fcode, fbytes);
            VkPipelineShaderStageCreateInfo st[2]{{VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO}, {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO}};
            st[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
            st[0].module = vs;
            st[0].pName = "main";
            st[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
            st[1].module = fs;
            st[1].pName = "main";
            static const VkBool32 yes = VK_TRUE;
            static const VkSpecializationMapEntry entry{0, 0, sizeof yes};
            static const VkSpecializationInfo plain{1, &entry, sizeof yes, &yes};
            if (kind == Kind::Wall) st[1].pSpecializationInfo = &plain;
            // World pipeline binding 1: the same vertices of the previous animation pose (alias models blend the two).
            VkVertexInputBindingDescription bind[2] = {
                {0, static_cast<uint32_t>(ui ? sizeof(OverlayVertex) : sizeof(WorldVertex)), VK_VERTEX_INPUT_RATE_VERTEX},
                {1, static_cast<uint32_t>(sizeof(WorldVertex)), VK_VERTEX_INPUT_RATE_VERTEX}};
            VkVertexInputAttributeDescription attr[6] = {
                {0, 0, VK_FORMAT_R32G32B32_SFLOAT, offsetof(WorldVertex, pos)},
                {1, 0, VK_FORMAT_R32G32_SFLOAT, offsetof(WorldVertex, st)},
                {2, 0, VK_FORMAT_R32G32_SFLOAT, offsetof(WorldVertex, lm)},
                {3, 1, VK_FORMAT_R32G32B32_SFLOAT, offsetof(WorldVertex, pos)}};
            if (ui) {
                attr[0] = {0, 0, VK_FORMAT_R32G32_SFLOAT, offsetof(OverlayVertex, pos)};
                attr[1] = {1, 0, VK_FORMAT_R8G8B8A8_UNORM, offsetof(OverlayVertex, color)};
                attr[2] = {2, 0, VK_FORMAT_R32G32_SFLOAT, offsetof(OverlayVertex, uv)};
                attr[3] = {3, 0, VK_FORMAT_R32_SFLOAT, offsetof(OverlayVertex, z)};
            }
            if (fx) {
                bind[0] = {0, sizeof(FxParticle), VK_VERTEX_INPUT_RATE_INSTANCE};
                attr[0] = {0, 0, VK_FORMAT_R32G32B32A32_SFLOAT, offsetof(FxParticle, org)};
                attr[1] = {1, 0, VK_FORMAT_R32G32B32A32_SFLOAT, offsetof(FxParticle, vel)};
                attr[2] = {2, 0, VK_FORMAT_R32G32B32A32_SFLOAT, offsetof(FxParticle, drag)};
                attr[3] = {3, 0, VK_FORMAT_R8G8B8A8_UNORM, offsetof(FxParticle, color0)};
                attr[4] = {4, 0, VK_FORMAT_R8G8B8A8_UNORM, offsetof(FxParticle, color1)};
                attr[5] = {5, 0, VK_FORMAT_R32G32_SFLOAT, offsetof(FxParticle, shape)};
            }
            VkPipelineVertexInputStateCreateInfo vin{VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
            vin.vertexBindingDescriptionCount = post ? 0 : world || motion ? 2 : 1;
            vin.pVertexBindingDescriptions = bind;
            if (motion) attr[1] = attr[3];
            vin.vertexAttributeDescriptionCount = post ? 0 : motion ? 2 : ui ? 4 : fx ? 6 : 4;
            vin.pVertexAttributeDescriptions = attr;
            VkPipelineInputAssemblyStateCreateInfo ia{VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO};
            ia.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
            VkPipelineViewportStateCreateInfo vp{VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO};
            vp.viewportCount = 1;
            vp.scissorCount = 1;
            VkPipelineRasterizationStateCreateInfo rs{VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO};
            rs.polygonMode = VK_POLYGON_MODE_FILL;
            rs.cullMode = VK_CULL_MODE_NONE;  // dynamic (world pipeline): alias models cull their back faces, the rest none
            rs.frontFace = VK_FRONT_FACE_CLOCKWISE;  // MDL triangles as seen through viewProjection
            rs.lineWidth = 1;
            VkPipelineMultisampleStateCreateInfo ms{VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO};
            ms.rasterizationSamples = static_cast<VkSampleCountFlagBits>(world ? samples_ : 1);
            VkPipelineDepthStencilStateCreateInfo ds{VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO};
            ds.depthTestEnable = world || fx || motion ? VK_TRUE : VK_FALSE;
            ds.depthWriteEnable = world && !water ? VK_TRUE : VK_FALSE;
            ds.depthCompareOp = motion ? VK_COMPARE_OP_LESS_OR_EQUAL : VK_COMPARE_OP_LESS;
            VkPipelineColorBlendAttachmentState cba{};
            cba.colorWriteMask = 0xF;
            if (ui || fx || water || kind == Kind::PostAdd) {
                cba.blendEnable = VK_TRUE;
                cba.srcColorBlendFactor = VK_BLEND_FACTOR_ONE;
                cba.dstColorBlendFactor = kind == Kind::PostAdd ? VK_BLEND_FACTOR_ONE : VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
                cba.colorBlendOp = VK_BLEND_OP_ADD;
                cba.srcAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
                cba.dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
                cba.alphaBlendOp = VK_BLEND_OP_ADD;
            }
            VkPipelineColorBlendStateCreateInfo cb{VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO};
            cb.attachmentCount = 1;
            cb.pAttachments = &cba;
            VkDynamicState dyn[5] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR, VK_DYNAMIC_STATE_CULL_MODE};
            if (ui) dyn[2] = VK_DYNAMIC_STATE_DEPTH_TEST_ENABLE, dyn[3] = VK_DYNAMIC_STATE_DEPTH_WRITE_ENABLE, dyn[4] = VK_DYNAMIC_STATE_DEPTH_COMPARE_OP;
            VkPipelineDynamicStateCreateInfo dy{VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO};
            if (water) dyn[3] = VK_DYNAMIC_STATE_DEPTH_COMPARE_OP;  // the other way round for what shows through walls
            dy.dynamicStateCount = ui ? 5 : water ? 4 : world || motion ? 3 : 2;
            dy.pDynamicStates = dyn;
            VkPipelineRenderingCreateInfo pr{VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO};
            pr.colorAttachmentCount = 1;
            pr.pColorAttachmentFormats = &colorFormat;
            pr.depthAttachmentFormat = kind == Kind::Post || kind == Kind::PostAdd ? VK_FORMAT_UNDEFINED : depthFormat_;
            VkPipelineFragmentShadingRateStateCreateInfoKHR sr{VK_STRUCTURE_TYPE_PIPELINE_FRAGMENT_SHADING_RATE_STATE_CREATE_INFO_KHR};
            sr.fragmentSize = {2, 2};
            sr.combinerOps[0] = sr.combinerOps[1] = VK_FRAGMENT_SHADING_RATE_COMBINER_OP_KEEP_KHR;
            if (kind == Kind::Sky && coarse_) pr.pNext = &sr;
            VkGraphicsPipelineCreateInfo gp{VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO};
            gp.pNext = &pr;
            gp.stageCount = 2;
            gp.pStages = st;
            gp.pVertexInputState = &vin;
            gp.pInputAssemblyState = &ia;
            gp.pViewportState = &vp;
            gp.pRasterizationState = &rs;
            gp.pMultisampleState = &ms;
            gp.pDepthStencilState = &ds;
            gp.pColorBlendState = &cb;
            gp.pDynamicState = &dy;
            gp.layout = layout;
            VK(vkCreateGraphicsPipelines(dev_, VK_NULL_HANDLE, 1, &gp, nullptr, &result));
        } catch (...) {
            vkDestroyShaderModule(dev_, vs, nullptr);
            if (fs) vkDestroyShaderModule(dev_, fs, nullptr);
            throw;
        }
        vkDestroyShaderModule(dev_, vs, nullptr);
        vkDestroyShaderModule(dev_, fs, nullptr);
        return result;
    }

    // Draws the scene into color_ and leaves it in TRANSFER_SRC_OPTIMAL (read by the copy or the blit).
    void recordScene(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t width, uint32_t height, const Overlay* overlay) {
        if (overlay) uploadOverlay(*overlay);
        if (timePool_) {
            vkCmdResetQueryPool(cmd_, timePool_, 2 * frameIndex_, 2);
            vkCmdWriteTimestamp2(cmd_, VK_PIPELINE_STAGE_2_ALL_COMMANDS_BIT, timePool_, 2 * frameIndex_);  // once the frame before is done
        }
        if (!broad_.img || !vbuf_.buf) return recordFlat(cam, entities, width, height, overlay);
        {  // fov_natural: all of the above into a larger picture without the HUD, which is then bent into the window
            struct Aside {
                VkRenderer& r;
                const bool lent = std::exchange(r.lent_, false);
                explicit Aside(VkRenderer& r) : r(r) { std::swap(r.color_, r.broad_), r.inner_ = true; }
                ~Aside() { std::swap(r.color_, r.broad_), r.inner_ = false, r.lent_ = lent; }
            } aside(*this);
            recordFlat(cam, entities, color_.w, color_.h, nullptr);
        }
        imageBarrier(color_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                     VK_PIPELINE_STAGE_2_COPY_BIT | VK_PIPELINE_STAGE_2_BLIT_BIT | VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_NONE,
                     VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
        drawWorld(cam, {}, width, height, color_.view, depth_.view, overlay, Pass::Wide);
        finishScene();
    }
    bool bends() const { return wide_ > 0 && views_.empty(); }
    void recordFlat(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t width, uint32_t height, const Overlay* overlay) {
        imageBarrier(color_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                     VK_PIPELINE_STAGE_2_COPY_BIT | VK_PIPELINE_STAGE_2_BLIT_BIT | VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT | (inner_ ? VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT : 0), VK_ACCESS_2_NONE,
                     VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
        imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL,
                     VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT,
                     VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
                     VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT,
                     VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
        const uint32_t sw = std::max(1u, width * scale_ / 100), sh = std::max(1u, height * scale_ / 100);
        const bool fx = vbuf_.buf && fxTail_ < fxHead_;
        fxDrawn_[frameIndex_] = fx ? fxTail_ : UINT64_MAX;
        const bool twice = vbuf_.buf && temporal() && views_.empty() && ensureTemporal(sw, sh, width, height);  // several views: FSR 1
        const bool fsr = twice || (fsr_ && vbuf_.buf && (sw < width || sh < height));
        if (twice) {
            temporal_->nextJitter(aside_);
            jitter_[0] = 2 * aside_[0] / float(sw);
            jitter_[1] = 2 * aside_[1] / float(sh);
        } else
            seen_ = false;
        if (!vbuf_.buf) {  // no map yet: make what its first frame will need now, not in the frame that joins the game (50 ms with MSAA)
            if (bloom_ > 0) ensureHdr(sw, sh);
            if (samples_ > 1) ensureMs(sw, sh, bloom_ > 0);
            if (temporal()) ensureTemporal(sw, sh, width, height);
        }
        if (vbuf_.buf && bloom_ > 0) {
            ensureHdr(sw, sh);
            toAttachment(hdr_.img);
            drawWorld(cam, entities, sw, sh, hdr_.view, depth_.view, nullptr, Pass::Scene, fx || twice, true);
            if (fx && twice) keepOpaque(hdr_, kHdr);
            if (fx) drawFx(cam, sw, sh, hdr_.view, true, nullptr);
            toSampled(hdr_.img);
            drawBloom();
            if (fsr || fxaa_) {
                ensureScene(sw, sh);
                toAttachment(scene_.img, VK_PIPELINE_STAGE_2_BLIT_BIT);
                if (twice) {  // the depth is still wanted
                    drawInto(scene_, compositePipeline_, hdrSet_, hdr_, bloom_ * 1.14f, 3);
                    drawTemporal(cam, entities, width, height, overlay, fx ? &hdr_ : nullptr);
                    return finishScene();
                }
                drawWorld(cam, entities, sw, sh, scene_.view, depth_.view, nullptr, Pass::Composite);
                if (fsr) drawFsr(cam, width, height, overlay);
                else drawSmooth(cam, width, height, overlay);
            } else
                drawWorld(cam, entities, width, height, color_.view, depth_.view, overlay, Pass::Composite);  // and scale
        } else if (vbuf_.buf && fxaa_ && !fsr) {
            ensureScene(sw, sh);
            toAttachment(scene_.img, VK_PIPELINE_STAGE_2_BLIT_BIT);
            drawWorld(cam, entities, sw, sh, scene_.view, depth_.view, nullptr, Pass::Scene, fx);
            if (fx) drawFx(cam, sw, sh, scene_.view, false, nullptr);
            drawSmooth(cam, width, height, overlay);
        } else if (sw == width && sh == height && fx && !twice) {
            drawWorld(cam, entities, width, height, color_.view, depth_.view, nullptr, Pass::Scene, true);
            drawFx(cam, width, height, color_.view, false, overlay);
        } else if (sw == width && sh == height && !twice && !(vbuf_.buf && samples_ > 1)) {
            drawWorld(cam, entities, width, height, color_.view, depth_.view, overlay);
        } else if (sw == width && sh == height && !twice) {  // the overlay has one sample: a pass of its own after the resolve
            drawWorld(cam, entities, width, height, color_.view, depth_.view, nullptr);
            colorBarrier();
            drawWorld(cam, entities, width, height, color_.view, depth_.view, overlay, Pass::Overlay);
        } else {
            // scene into scene_ (depth_ is full size; only its top-left sw x sh is used), FSR 1 or a nearest blit up into
            // color_, then the overlay over it at full resolution
            ensureScene(sw, sh);
            toAttachment(scene_.img, VK_PIPELINE_STAGE_2_BLIT_BIT);
            drawWorld(cam, entities, sw, sh, scene_.view, depth_.view, nullptr, Pass::Scene, fx || twice);
            if (fx && twice) keepOpaque(scene_, kLdr);
            if (fx) drawFx(cam, sw, sh, scene_.view, false, nullptr);
            if (twice) drawTemporal(cam, entities, width, height, overlay, fx ? &scene_ : nullptr);
            else if (fsr) drawFsr(cam, width, height, overlay);
            else {
            imageBarrier(scene_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                         VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT, VK_PIPELINE_STAGE_2_BLIT_BIT,
                         VK_ACCESS_2_TRANSFER_READ_BIT);
            imageBarrier(color_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                         VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_NONE, VK_PIPELINE_STAGE_2_BLIT_BIT,
                         VK_ACCESS_2_TRANSFER_WRITE_BIT);
            VkImageBlit up{};
            up.srcSubresource = up.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
            up.srcOffsets[1] = {static_cast<int32_t>(sw), static_cast<int32_t>(sh), 1};
            up.dstOffsets[1] = {static_cast<int32_t>(width), static_cast<int32_t>(height), 1};
            vkCmdBlitImage(cmd_, scene_.img, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, color_.img, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &up,
                           sw > width ? VK_FILTER_LINEAR : VK_FILTER_NEAREST);  // smaller again: linear averages what is there
            imageBarrier(color_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                         VK_PIPELINE_STAGE_2_BLIT_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT,
                         VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
            drawWorld(cam, entities, width, height, color_.view, depth_.view, overlay, Pass::Overlay);
            }
        }
        finishScene();
    }
    void finishScene() {
        jitter_[0] = jitter_[1] = 0;
        if (inner_) return toSampled(color_.img);  // recordScene goes on with it
        if (lent_) imageBarrier(color_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
                                VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT, VK_PIPELINE_STAGE_2_NONE, VK_ACCESS_2_NONE);
        else imageBarrier(color_.img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                     VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT,
                     VK_PIPELINE_STAGE_2_COPY_BIT | VK_PIPELINE_STAGE_2_BLIT_BIT, VK_ACCESS_2_TRANSFER_READ_BIT);
        if (timePool_) {
            vkCmdWriteTimestamp2(cmd_, VK_PIPELINE_STAGE_2_ALL_COMMANDS_BIT, timePool_, 2 * frameIndex_ + 1);
            timed_[frameIndex_] = true;
        }
    }

    void toAttachment(VkImage img, VkPipelineStageFlags2 alsoReadBy = 0) {  // its old content is not needed
        imageBarrier(img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                     VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT | alsoReadBy, VK_ACCESS_2_NONE, VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT,
                     VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
    }
    void colorBarrier() {  // colour drawn (or resolved) by the pass before, blended over by the next
        VkMemoryBarrier2 mb{VK_STRUCTURE_TYPE_MEMORY_BARRIER_2};
        mb.srcStageMask = mb.dstStageMask = VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT;
        mb.srcAccessMask = VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT;
        mb.dstAccessMask = VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT;
        VkDependencyInfo di{VK_STRUCTURE_TYPE_DEPENDENCY_INFO};
        di.memoryBarrierCount = 1;
        di.pMemoryBarriers = &mb;
        vkCmdPipelineBarrier2(cmd_, &di);
    }
    void toSampled(VkImage img, VkImageLayout from = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                   VkPipelineStageFlags2 by = VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VkAccessFlags2 how = VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT) {
        const VkPipelineStageFlags2 readers = VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT | (temporal_ ? VK_PIPELINE_STAGE_2_COMPUTE_SHADER_BIT : 0);
        imageBarrier(img, VK_IMAGE_ASPECT_COLOR_BIT, from, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, by, how, readers, VK_ACCESS_2_SHADER_SAMPLED_READ_BIT);
    }

    // The effect particles, after the scene: the same colour image, with the scene's depth both tested and sampled (soft
    // edges against walls). Leaves the depth image as an attachment again. overlay: drawn at the end of the same pass.
    void drawFx(const Camera& cam, uint32_t w, uint32_t h, VkImageView colorView, bool hdr, const Overlay* overlay) {
        const VkPipelineStageFlags2 depthStages = VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT;
        imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL,
                     depthStages | VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT,  // where a multisampled depth is resolved
                     VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT, depthStages | VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
                     VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_2_SHADER_SAMPLED_READ_BIT);
        colorBarrier();

        VkRenderingAttachmentInfo ca{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
        ca.imageView = colorView;
        ca.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        ca.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
        ca.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        VkRenderingAttachmentInfo da{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
        da.imageView = depth_.view;
        da.imageLayout = VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL;
        da.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
        da.storeOp = VK_ATTACHMENT_STORE_OP_NONE;
        VkRenderingInfo ri{VK_STRUCTURE_TYPE_RENDERING_INFO};
        ri.renderArea = {{0, 0}, {w, h}};
        ri.layerCount = 1;
        ri.colorAttachmentCount = 1;
        ri.pColorAttachments = &ca;
        ri.pDepthAttachment = &da;
        vkCmdBeginRendering(cmd_, &ri);
        vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, fxPipeline_[hdr]);
        vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, fxLayout_, 0, 1, &depthSet_, 0, nullptr);
        const VkDeviceSize zero = 0;
        vkCmdBindVertexBuffers(cmd_, 0, 1, &fxBuf_.buf, &zero);
        eachView(cam, {}, w, h, [&](const Camera& c, const auto&, uint32_t vw, uint32_t vh) { drawFxOf(c, vw, vh, hdr); }, true);
        if (overlay && !overlay->draws.empty() && !solidIn(overlay)) drawOverlay(*overlay, w, h);
        vkCmdEndRendering(cmd_);
        imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL,
                     depthStages | VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_NONE, depthStages,
                     VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
        if (solidIn(overlay)) overlayAlone(w, h, colorView, *overlay);
    }

    void drawFxOf(const Camera& cam, uint32_t w, uint32_t h, bool hdr) {
        FxPush pc{};
        const Mat4 m = clipOf(cam, w, h);
        std::memcpy(pc.mvp, m.data(), sizeof pc.mvp);
        float f[3];
        angleVectors(cam.angles, f, pc.right, pc.up);
        for (int k = 0; k < 3; k++) pc.eye[k] = cam.origin[k];
        pc.clock = fxClock_;
        // Read the depth mapping back from viewProjection's own numbers: depth = depthA + depthB / distance.
        const float zn = 4, zf = cam.reach;
        pc.depthA = zf / (zf - zn);
        pc.depthB = -zn * zf / (zf - zn);
        pc.boost = hdr ? 1 + 0.7f * std::min(bloom_ / 0.55f, 1.0f) : 1.0f;
        pc.pixel = std::tan(cam.fovX * 3.14159265f / 360) / float(w);
        pc.wet = cam.wet;
        pc.through = water_ > 0 && water_ < 1 && !fastTurb_ ? 1 - water_ : 1;  // opaque water hides by its depth
        vkCmdPushConstants(cmd_, fxLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc);
        const uint32_t first = static_cast<uint32_t>(fxTail_ % kMaxFx), n = static_cast<uint32_t>(fxHead_ - fxTail_);
        const uint32_t part = std::min<uint32_t>(n, static_cast<uint32_t>(kMaxFx) - first);  // the ring may wrap
        vkCmdDraw(cmd_, 6, part, 0, first);
        if (n > part) vkCmdDraw(cmd_, 6, n - part, 0, 0);
    }

    // Runs draw(camera, entities, width, height) for each view, with setView moved to its part of the picture.
    template <class F>
    void eachView(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t w, uint32_t h, const F& draw, bool over = false) {  // over: a second pass on the same picture
        for (viewAt_ = 0; viewAt_ <= views_.size(); viewAt_++) {
            const auto [x, y, pw, ph] = viewPart(viewAt_, views_.size() + 1, w, h, splitLook_);
            Camera c = viewAt_ ? views_[viewAt_ - 1].cam : cam;
            if (!views_.empty()) c.fovX = partFov(c.fovX, float(w) / float(h), float(pw) / float(ph));
            partX_ = x, partY_ = y;
            setView(pw, ph);
            const bool small = splitLook_.kind == SplitLook::Small && !views_.empty();
            if (small && over && !viewAt_) {  // the small windows are there already: around them, in three pieces
                const auto a = viewPart(1, views_.size() + 1, w, h, splitLook_), b = viewPart(views_.size(), views_.size() + 1, w, h, splitLook_);
                const uint32_t top = std::min(a[1], b[1]), end = std::max(a[1], b[1]) + a[3];
                for (const VkRect2D& r : {VkRect2D{{int32_t(splitLook_.left ? a[0] + a[2] : 0), 0}, {splitLook_.left ? w - a[0] - a[2] : a[0], h}}, VkRect2D{{int32_t(splitLook_.left ? 0 : a[0]), 0}, {splitLook_.left ? a[0] + a[2] : w - a[0], top}},
                                          VkRect2D{{int32_t(splitLook_.left ? 0 : a[0]), int32_t(end)}, {splitLook_.left ? a[0] + a[2] : w - a[0], h - end}}}) {
                    vkCmdSetScissor(cmd_, 0, 1, &r);
                    draw(c, entities, pw, ph);
                }
                continue;
            }
            if (small && !over && viewAt_) {  // on top of the first view
                VkClearAttachment none[2] = {{VK_IMAGE_ASPECT_DEPTH_BIT, 0, {}}, {VK_IMAGE_ASPECT_COLOR_BIT, 0, {}}};
                none[0].clearValue.depthStencil = {1, 0};
                const VkClearRect at{{{int32_t(x), int32_t(y)}, {pw, ph}}, 0, 1};
                vkCmdClearAttachments(cmd_, 2, none, 1, &at);
            }
            draw(c, viewAt_ ? views_[viewAt_ - 1].entities : entities, pw, ph);
        }
        viewAt_ = 0;
        partX_ = partY_ = 0;
        setView(w, h);
    }

    void setView(uint32_t w, uint32_t h, float maxDepth = 1) {
        const VkViewport vp{float(partX_), float(partY_), float(w), float(h), 0, maxDepth};
        const VkRect2D sc{{int32_t(partX_), int32_t(partY_)}, {w, h}};
        vkCmdSetViewport(cmd_, 0, 1, &vp);
        vkCmdSetScissor(cmd_, 0, 1, &sc);
    }

    // One full-screen triangle with post.frag in the pass already begun.
    void drawPost(VkPipeline pipe, VkDescriptorSet src, const Image& srcImg, float mode, float strength) {
        vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipe);
        const VkDescriptorSet bound[2] = {src, mode > 2.5f ? bloomSets_[0] : src};  // level 0 must not be bound while written
        vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, postLayout_, 0, 2, bound, 0, nullptr);
        const PostPush pc{{1.0f / srcImg.w, 1.0f / srcImg.h}, mode, strength};
        vkCmdPushConstants(cmd_, postLayout_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc);
        vkCmdDraw(cmd_, 3, 1, 0, 0);
    }

    // hdr_ (sampled) to bloomImg_[0] (left sampled): the light above 1, halved down the levels and added back up.
    void drawBloom() {
        auto pass = [&](Image& dst, VkPipeline pipe, VkDescriptorSet src, const Image& srcImg, float mode, float strength, bool load) {
            VkRenderingAttachmentInfo ca{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
            ca.imageView = dst.view;
            ca.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
            ca.loadOp = load ? VK_ATTACHMENT_LOAD_OP_LOAD : VK_ATTACHMENT_LOAD_OP_DONT_CARE;
            ca.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
            VkRenderingInfo ri{VK_STRUCTURE_TYPE_RENDERING_INFO};
            ri.renderArea = {{0, 0}, {dst.w, dst.h}};
            ri.layerCount = 1;
            ri.colorAttachmentCount = 1;
            ri.pColorAttachments = &ca;
            vkCmdBeginRendering(cmd_, &ri);
            setView(dst.w, dst.h);
            drawPost(pipe, src, srcImg, mode, strength);
            vkCmdEndRendering(cmd_);
            toSampled(dst.img);
        };
        for (uint32_t i = 0; i < kBloomLevels; i++) {
            toAttachment(bloomImg_[i].img);
            pass(bloomImg_[i], downPipeline_, i ? bloomSets_[i - 1] : hdrSet_, i ? bloomImg_[i - 1] : hdr_, i ? 1.0f : 0.0f, 1, false);
        }
        for (uint32_t i = kBloomLevels - 1; i > 0; i--) {
            imageBarrier(bloomImg_[i - 1].img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                         VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_NONE,
                         VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
            pass(bloomImg_[i - 1], upPipeline_, bloomSets_[i], bloomImg_[i], 2, 0.8f, true);
        }
    }

    // A swapchain being replaced is retired, not destroyed: vkDeviceWaitIdle does not cover its pending presents, which
    // still wait on its semaphores. It is freed once the new swapchain has presented kRetireFrames times (presents on one
    // queue complete in order), or at shutdown. ponytail: frame-count retirement; VK_EXT_swapchain_maintenance1 present
    // fences make it exact where the driver offers them.
    static constexpr int kRetireFrames = 4;
    struct Retired {
        VkSwapchainKHR swapchain = VK_NULL_HANDLE;
        std::vector<VkSemaphore> semaphores;
        std::vector<VkImageView> views;
        int framesLeft = kRetireFrames;
        bool replaced = false;  // already passed as oldSwapchain (a swapchain can be replaced once)
    };
    std::vector<Retired> retired_;
    bool presented_ = false;  // a present is under way or its result not yet looked at

    void destroySwapchain() {
        if (!dev_) return;
        if (swapchain_ || !rendered_.empty()) idleOrThrow();
        Retired r;
        r.swapchain = swapchain_;
        r.semaphores = std::move(rendered_);
        for (Frame& f : frames_) {
            if (f.acquired) r.semaphores.push_back(f.acquired);
            f.acquired = VK_NULL_HANDLE;
        }
        for (VkSemaphore& one : reserveSems_) if (one) r.semaphores.push_back(std::exchange(one, VK_NULL_HANDLE));
        r.views = std::move(swapViews_);
        swapViews_.clear();
        reserved_ = false;
        rendered_.clear();
        acquired_ = VK_NULL_HANDLE;
        swapchain_ = VK_NULL_HANDLE;
        swapImages_.clear();
        if (r.swapchain || !r.semaphores.empty()) retired_.push_back(std::move(r));
    }

    void freeRetired(bool all) {  // all: shutdown, after vkDeviceWaitIdle
        for (auto it = retired_.begin(); it != retired_.end();) {
            if (!all && it->framesLeft > 0) { ++it; continue; }
            for (VkSemaphore s : it->semaphores) vkDestroySemaphore(dev_, s, nullptr);
            for (VkImageView v : it->views) vkDestroyImageView(dev_, v, nullptr);
            if (it->swapchain) hook_.destroy(dev_, it->swapchain, nullptr);
            it = retired_.erase(it);
        }
    }

    // Takes the image of the next frame. No image (the window changed): reserved_ stays false and that frame starts over.
    void reserveImage() {
        noImage_ = false;
        if (!swapchain_) return;
        const VkResult r = acquire(reserveSems_[reserveAt_], reservedImage_);
        noImage_ = r == VK_TIMEOUT;
        reserved_ = r == VK_SUCCESS || r == VK_SUBOPTIMAL_KHR;
        if (!reserved_ && !noImage_ && r != VK_ERROR_OUT_OF_DATE_KHR) check(r, "vkAcquireNextImageKHR");
    }
    // The system may give no image for as long as it likes (a covered window on some desktops): that frame is dropped, and
    // the game goes on and stays connected.
    VkResult acquire(VkSemaphore sem, uint32_t& image) {
        const Doing doing("waiting for the system to give an image of the window");
        const VkResult r = hook_.acquire(dev_, swapchain_, 500'000'000, sem, VK_NULL_HANDLE, &image);
        return r == VK_NOT_READY ? VK_TIMEOUT : r;
    }
    struct Borrowed {  // color_ stands for an image of the swapchain while this lives
        explicit Borrowed(VkRenderer& r) : r_(r) {}
        Borrowed(const Borrowed&) = delete;
        ~Borrowed() { if (r_.lent_) r_.color_.img = img_, r_.color_.view = view_, r_.lent_ = false; }
        void lend(VkImage img, VkImageView view) {
            img_ = std::exchange(r_.color_.img, img);
            view_ = std::exchange(r_.color_.view, view);
            r_.lent_ = true;
        }
        VkRenderer& r_;
        VkImage img_ = VK_NULL_HANDLE;
        VkImageView view_ = VK_NULL_HANDLE;
    };

    void recreateSwapchain(uint32_t w, uint32_t h) {
        destroySwapchain();
        VkSurfaceCapabilitiesKHR caps;
        VK(vkGetPhysicalDeviceSurfaceCapabilitiesKHR(pd_, surface_, &caps));
        VkExtent2D ext = caps.currentExtent;
        if (ext.width == UINT32_MAX) ext = {std::clamp(w, caps.minImageExtent.width, caps.maxImageExtent.width),
                                            std::clamp(h, caps.minImageExtent.height, caps.maxImageExtent.height)};
        if (!ext.width || !ext.height) return;
        if (!(caps.supportedUsageFlags & VK_IMAGE_USAGE_TRANSFER_DST_BIT)) throw VkError("swapchain cannot be a blit target");
        uint32_t n = 0;
        VK(vkGetPhysicalDeviceSurfaceFormatsKHR(pd_, surface_, &n, nullptr));
        std::vector<VkSurfaceFormatKHR> fmts(n);
        VK(vkGetPhysicalDeviceSurfaceFormatsKHR(pd_, surface_, &n, fmts.data()));
        if (fmts.empty()) throw VkError("surface has no formats");
        // UNORM keeps Quake's palette colours as they are (no sRGB re-encoding); the blit converts RGBA to BGRA.
        VkSurfaceFormatKHR fmt = fmts[0];
        for (const VkSurfaceFormatKHR& f : fmts)
            if ((f.format == VK_FORMAT_B8G8R8A8_UNORM || f.format == VK_FORMAT_R8G8B8A8_UNORM) && f.colorSpace == VK_COLOR_SPACE_SRGB_NONLINEAR_KHR) fmt = f;
        // Drawn without a copy when the window takes the scene's own format. With V-sync an image reserved a frame ahead would be a frame
        // of delay, and a module between us and the swapchain (DLSS) does its own bookkeeping: those keep the copy.
        direct_ = false;
        const bool copied = swapCopied_ = refraction_ > 0;  // the water reads the picture under it
        if (!vsync_ && (!copied || caps.supportedUsageFlags & VK_IMAGE_USAGE_TRANSFER_SRC_BIT) && hook_.create == vkCreateSwapchainKHR && (caps.supportedUsageFlags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT))
            for (const VkSurfaceFormatKHR& f : fmts)
                if (f.format == kLdr && f.colorSpace == VK_COLOR_SPACE_SRGB_NONLINEAR_KHR) fmt = f, direct_ = true;
        VkSwapchainCreateInfoKHR sci{VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR};
        sci.surface = surface_;
        sci.minImageCount = caps.maxImageCount ? std::min(caps.minImageCount + 2, caps.maxImageCount) : caps.minImageCount + 2;  // room for kFrames
        sci.imageFormat = fmt.format;
        sci.imageColorSpace = fmt.colorSpace;
        sci.imageExtent = ext;
        sci.imageArrayLayers = 1;
        sci.imageUsage = VK_IMAGE_USAGE_TRANSFER_DST_BIT | (direct_ ? VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT : 0) | (direct_ && copied ? VK_IMAGE_USAGE_TRANSFER_SRC_BIT : 0);
        sci.imageSharingMode = VK_SHARING_MODE_EXCLUSIVE;
        sci.preTransform = caps.currentTransform;
        sci.compositeAlpha = VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR;
        sci.presentMode = VK_PRESENT_MODE_FIFO_KHR;
        {
            std::vector<VkPresentModeKHR> modes;
            for (VkResult q = VK_INCOMPLETE; q == VK_INCOMPLETE;) {  // the list may grow between the two calls
                VK(vkGetPhysicalDeviceSurfacePresentModesKHR(pd_, surface_, &n, nullptr));
                modes.resize(n);
                q = vkGetPhysicalDeviceSurfacePresentModesKHR(pd_, surface_, &n, modes.data());
                if (q != VK_INCOMPLETE) check(q, "vkGetPhysicalDeviceSurfacePresentModesKHR");
            }
            modes.resize(n);
            auto has = [&](VkPresentModeKHR m) { return std::find(modes.begin(), modes.end(), m) != modes.end(); };
            // V-sync off means uncapped: IMMEDIATE (may tear) first, MAILBOX only when the surface lacks it.
            mailbox_ = has(VK_PRESENT_MODE_MAILBOX_KHR);
            if (vsync_) sci.presentMode = VK_PRESENT_MODE_FIFO_KHR;
            else if (tearFree_ && mailbox_) sci.presentMode = VK_PRESENT_MODE_MAILBOX_KHR;
            else sci.presentMode = has(VK_PRESENT_MODE_IMMEDIATE_KHR) ? VK_PRESENT_MODE_IMMEDIATE_KHR
                            : has(VK_PRESENT_MODE_MAILBOX_KHR) ? VK_PRESENT_MODE_MAILBOX_KHR : VK_PRESENT_MODE_FIFO_KHR;
        }
        swapVsync_ = vsync_;
        swapTearFree_ = tearFree_;
        sci.clipped = VK_TRUE;
        // the surface still has the retired swapchain attached until it is replaced: hand it over as oldSwapchain
        for (auto it = retired_.rbegin(); it != retired_.rend(); ++it)
            if (it->swapchain && !it->replaced) {
                sci.oldSwapchain = it->swapchain;
                it->replaced = true;
                break;
            }
        VK(hook_.create(dev_, &sci, nullptr, &swapchain_));
        VK(hook_.images(dev_, swapchain_, &n, nullptr));
        swapImages_.resize(n);
        VK(hook_.images(dev_, swapchain_, &n, swapImages_.data()));
        VkSemaphoreCreateInfo sem{VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
        for (Frame& f : frames_) VK(vkCreateSemaphore(dev_, &sem, nullptr, &f.acquired));
        if (direct_) {
            for (VkSemaphore& one : reserveSems_) VK(vkCreateSemaphore(dev_, &sem, nullptr, &one));
            for (const VkImage img : swapImages_) {
                VkImageViewCreateInfo vi{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO};
                vi.image = img;
                vi.viewType = VK_IMAGE_VIEW_TYPE_2D;
                vi.format = fmt.format;
                vi.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
                VkImageView view = VK_NULL_HANDLE;
                VK(vkCreateImageView(dev_, &vi, nullptr, &view));
                swapViews_.push_back(view);
            }
        }
        rendered_.resize(n, VK_NULL_HANDLE);
        for (VkSemaphore& s : rendered_) VK(vkCreateSemaphore(dev_, &sem, nullptr, &s));
        reqW_ = w;
        reqH_ = h;
        swapW_ = ext.width;
        swapH_ = ext.height;
    }

    // Copies the overlay geometry into host-visible buffers (grown as needed). Safe to overwrite every frame:
    // the previous frame finished before this one is recorded (one frame in flight).
    void uploadOverlay(const Overlay& o) {
        auto fit = [&](Buffer& b, size_t bytes, VkBufferUsageFlags usage) {
            if (b.buf && b.size >= bytes) return;
            idleOrThrow();
            destroy(b);
            b = createBuffer(std::max<VkDeviceSize>(bytes, 64 * 1024), usage);
        };
        if (o.vertices.empty() || o.indices.empty()) return;
        fit(uiVerts_, o.vertices.size() * sizeof(OverlayVertex), VK_BUFFER_USAGE_VERTEX_BUFFER_BIT);
        fit(uiIdx_, o.indices.size() * 4, VK_BUFFER_USAGE_INDEX_BUFFER_BIT);
        std::memcpy(uiVerts_.map, o.vertices.data(), o.vertices.size() * sizeof(OverlayVertex));
        std::memcpy(uiIdx_.map, o.indices.data(), o.indices.size() * 4);
    }

    void drawOverlay(const Overlay& o, uint32_t w, uint32_t h) {
        if (!uiVerts_.buf || o.vertices.empty()) return;
        vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, uiPipeline_);
        VkDeviceSize zero = 0;
        vkCmdBindVertexBuffers(cmd_, 0, 1, &uiVerts_.buf, &zero);
        vkCmdBindIndexBuffer(cmd_, uiIdx_.buf, 0, VK_INDEX_TYPE_UINT32);
        const VkRect2D full{{0, 0}, {w, h}};
        int solid = -1;
        vkCmdSetDepthCompareOp(cmd_, VK_COMPARE_OP_LESS_OR_EQUAL);
        for (const OverlayDraw& d : o.draws) {
            if (!d.indexCount || uint64_t(d.firstIndex) + d.indexCount > o.indices.size()) continue;
            int t = d.texture < 0 ? 0 : d.texture;
            if (static_cast<size_t>(t) >= uiTextures_.size() || !uiTextures_[t].img.img) t = 0;
            VkRect2D sc = full;
            if (d.scissor) {  // clamp to the target; an empty rectangle draws nothing
                int x0 = std::clamp(d.clip[0], 0, int(w)), y0 = std::clamp(d.clip[1], 0, int(h));
                int x1 = std::clamp(d.clip[0] + d.clip[2], x0, int(w)), y1 = std::clamp(d.clip[1] + d.clip[3], y0, int(h));
                if (x1 == x0 || y1 == y0) continue;
                sc = {{x0, y0}, {uint32_t(x1 - x0), uint32_t(y1 - y0)}};
            }
            vkCmdSetScissor(cmd_, 0, 1, &sc);
            if (const int now = d.depth != OverlayDraw::Flat; now != solid) {
                solid = now;
                vkCmdSetDepthTestEnable(cmd_, now);
                vkCmdSetDepthWriteEnable(cmd_, now);
            }
            if (d.depth == OverlayDraw::First) {
                VkClearAttachment none{VK_IMAGE_ASPECT_DEPTH_BIT, 0, {}};
                none.clearValue.depthStencil = {1, 0};
                const VkClearRect at{sc, 0, 1};
                vkCmdClearAttachments(cmd_, 1, &none, 1, &at);
            }
            vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 0, 1, &uiTextures_[t].set, 0, nullptr);
            float pc[sizeof(PushConstants) / sizeof(float)] = {2.0f / w, 2.0f / h, d.translate[0], d.translate[1],
                                                               d.mode[0], d.mode[0] < 0.5f ? 1 - d.alpha : d.mode[1], d.mode[2], d.mode[3],
                                                               d.geo[0], d.geo[1], d.geo[2], d.geo[3]};
            vkCmdPushConstants(cmd_, pipeLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(PushConstants), pc);
            vkCmdDrawIndexed(cmd_, d.indexCount, 1, d.firstIndex, 0, 0);
        }
        vkCmdSetScissor(cmd_, 0, 1, &full);
    }

    // GLQuake's R_RotateForEntity: yaw about z, then -pitch about y, then roll about x, then the origin.
    static Mat4 entityMatrix(const DrawEntity& e) {
        const float d = 3.14159265358979f / 180;
        const float cy = std::cos(e.angles[1] * d), sy = std::sin(e.angles[1] * d);
        const float cp = std::cos(-e.angles[0] * d), sp = std::sin(-e.angles[0] * d);
        const float cr = std::cos(e.angles[2] * d), sr = std::sin(e.angles[2] * d);
        const Mat4 rz = {cy, sy, 0, 0, -sy, cy, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1};
        const Mat4 ry = {cp, 0, -sp, 0, 0, 1, 0, 0, sp, 0, cp, 0, 0, 0, 0, 1};
        const Mat4 rx = {1, 0, 0, 0, 0, cr, sr, 0, 0, -sr, cr, 0, 0, 0, 0, 1};
        Mat4 model = mul(rz, mul(ry, rx));
        for (int k = 0; k < 3; k++) model[k] *= e.length * e.size, model[4 + k] *= e.size, model[8 + k] *= e.size;
        model[12] = e.origin[0];
        model[13] = e.origin[1];
        model[14] = e.origin[2];
        return model;
    }

    // Scene: clear and draw it. Overlay: keep what color holds (the scaled-up scene). Composite: hdr_ and its bloom go into
    // color. Sharpen: easu_, sharpened, into color. Smooth: scene_, by FXAA. Each then draws the overlay, if given. keepDepth: the effects pass reads the depth afterwards.
    enum class Pass { Scene, Overlay, Composite, Sharpen, Smooth, Wide };
    void drawWorld(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t w, uint32_t h, VkImageView colorView, VkImageView depthView,
                   const Overlay* overlay, Pass pass = Pass::Scene, bool keepDepth = false, bool hdr = false) {
        if (pass != Pass::Scene) {  // this pass clears the depth the scene pass wrote
            const VkPipelineStageFlags2 st = VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT;
            imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL, st,
                         VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT, st, VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
        }
        VkRenderingAttachmentInfo ca{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
        ca.imageView = colorView;
        ca.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        ca.loadOp = pass == Pass::Overlay ? VK_ATTACHMENT_LOAD_OP_LOAD : pass != Pass::Scene ? VK_ATTACHMENT_LOAD_OP_DONT_CARE : VK_ATTACHMENT_LOAD_OP_CLEAR;
        ca.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        ca.clearValue.color = {{0, 0, 0, 1}};
        VkRenderingAttachmentInfo da{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
        da.imageView = depthView;
        da.imageLayout = VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL;
        da.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        da.storeOp = keepDepth ? VK_ATTACHMENT_STORE_OP_STORE : VK_ATTACHMENT_STORE_OP_DONT_CARE;
        da.clearValue.depthStencil = {1, 0};
        if (pass == Pass::Scene && vbuf_.buf && samples_ > 1) {
            ensureMs(w, h, hdr);
            const VkPipelineStageFlags2 zs = VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT;
            const VkPipelineStageFlags2 out = VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT;  // resolves run here, the depth's too
            imageBarrier(msColor_[hdr].img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, out,
                         VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT, out, VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
            imageBarrier(msDepth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL, zs | out,
                         VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT, zs | out,
                         VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT);
            ca.resolveMode = VK_RESOLVE_MODE_AVERAGE_BIT;
            ca.resolveImageView = colorView;
            ca.resolveImageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
            ca.imageView = msColor_[hdr].view;
            ca.storeOp = VK_ATTACHMENT_STORE_OP_DONT_CARE;
            if (keepDepth || bendsWater()) {  // the effects read one depth per pixel: the first sample's (every device can)
                imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL, zs,
                             VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT, out, VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
                da.resolveMode = VK_RESOLVE_MODE_SAMPLE_ZERO_BIT;
                da.resolveImageView = depthView;
                da.resolveImageLayout = VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL;
            }
            da.imageView = msDepth_.view;
            da.storeOp = VK_ATTACHMENT_STORE_OP_DONT_CARE;
        }
        VkRenderingInfo ri{VK_STRUCTURE_TYPE_RENDERING_INFO};
        ri.renderArea = {{0, 0}, {w, h}};
        ri.layerCount = 1;
        ri.colorAttachmentCount = 1;
        ri.pColorAttachments = &ca;
        ri.pDepthAttachment = &da;
        const bool bends = pass == Pass::Scene && vbuf_.buf && bendsWater();
        bool parted = false;
        if (bends) {
            ca.storeOp = da.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
            beforeWater_ = [&] {  // the scene so far becomes a picture, and its depth one to read: then the same pass again, to add the water
                vkCmdEndRendering(cmd_);
                parted = true;
                keepOpaque(colorView == hdr_.view ? hdr_ : colorView == scene_.view ? scene_ : color_, hdr ? kHdr : kLdr);
                const VkPipelineStageFlags2 zs = VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT, out = VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT;
                imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL, zs | out,
                             VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT, zs | VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT,
                             VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_2_SHADER_SAMPLED_READ_BIT);
                ca.loadOp = da.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
                if (samples_ > 1) {
                    imageBarrier(msColor_[hdr].img, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, out,
                                 VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT, out, VK_ACCESS_2_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
                    imageBarrier(msDepth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL, zs | out,
                                 VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT, zs, VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
                    da.resolveMode = VK_RESOLVE_MODE_NONE;  // done, and nothing after the water writes any
                    da.resolveImageView = VK_NULL_HANDLE;
                    ca.storeOp = da.storeOp = VK_ATTACHMENT_STORE_OP_DONT_CARE;
                } else {
                    da.imageLayout = VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL;
                    da.storeOp = VK_ATTACHMENT_STORE_OP_NONE;
                }
                vkCmdBeginRendering(cmd_, &ri);
            };
        }
        vkCmdBeginRendering(cmd_, &ri);
        setView(w, h);
        if (pass == Pass::Composite) drawPost(finalPipeline_, hdrSet_, hdr_, keepsColor_ ? 4 : 3, bloom_ * 1.14f);  // the weight of the level that is not there
        else if (pass == Pass::Sharpen) drawPost(rcasPipeline_, easuSet_, large_.img ? large_ : easu_, 1, large_.img ? 0.4f : 0.2f);  // AMD's own defaults, for FSR 2 and FSR 1
        else if (pass == Pass::Smooth) drawPost(fxaaPipeline_[1], sceneSet_, scene_, 0, kSmoothSpots);
        else if (pass == Pass::Wide) {
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, widePipeline_);
            const VkDescriptorSet bound[2] = {wideSet_, wideSet_};
            vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, postLayout_, 0, 2, bound, 0, nullptr);
            const float push[4] = {std::tan(cam.fovX * 3.14159265358979f / 360), float(w) / float(h), wide_, 0};
            static_assert(sizeof push == sizeof(PostPush));
            vkCmdPushConstants(cmd_, postLayout_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof push, push);
            vkCmdDraw(cmd_, 3, 1, 0, 0);
        }
        else if (vbuf_.buf && pass == Pass::Scene) eachView(cam, entities, w, h, [&](const Camera& c, const std::vector<DrawEntity>& e, uint32_t vw, uint32_t vh) { drawScene(c, e, vw, vh, hdr); });  // no world yet (menu before any map): overlay only
        const bool later = parted && solidIn(overlay);
        if (overlay && !overlay->draws.empty() && !later) drawOverlay(*overlay, w, h);
        vkCmdEndRendering(cmd_);
        beforeWater_ = nullptr;
        if (parted) {
            const VkPipelineStageFlags2 zs = VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT;
            imageBarrier(depth_.img, VK_IMAGE_ASPECT_DEPTH_BIT, VK_IMAGE_LAYOUT_DEPTH_READ_ONLY_OPTIMAL, VK_IMAGE_LAYOUT_DEPTH_ATTACHMENT_OPTIMAL,
                         zs | VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_NONE, zs, VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
        }
        if (later) overlayAlone(w, h, colorView, *overlay);
    }
    // Models on the HUD write depth: not in a pass that only reads it.
    static bool solidIn(const Overlay* o) {
        return o && std::any_of(o->draws.begin(), o->draws.end(), [](const OverlayDraw& d) { return d.depth != OverlayDraw::Flat; });
    }
    void overlayAlone(uint32_t w, uint32_t h, VkImageView colorView, const Overlay& overlay) {
        colorBarrier();
        drawWorld({}, {}, w, h, colorView, depth_.view, &overlay, Pass::Overlay);
    }
    std::function<void()> beforeWater_;  // set while a scene is drawn whose water is to bend it
    // ponytail: with several views on the screen the water stays plain; each would need a pass and a copy of its own
    bool bendsWater() const {
        return refraction_ && water_ > 0 && water_ < 1 && !fastTurb_ && views_.empty() && (!lent_ || swapCopied_) &&
               std::any_of(isWater_.begin(), isWater_.end(), [](char c) { return c != 0; });
    }

    void drawScene(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t w, uint32_t h, bool hdr) {
        vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline_[hdr]);
        vkCmdSetCullMode(cmd_, VK_CULL_MODE_NONE);
        const VkBuffer worldBufs[2] = {vbuf_.buf, vbuf_.buf};
        const VkDeviceSize zeros[2] = {0, 0};
        vkCmdBindVertexBuffers(cmd_, 0, 2, worldBufs, zeros);
        vkCmdBindIndexBuffer(cmd_, ibuf_.buf, 0, VK_INDEX_TYPE_UINT32);
        vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 1, 1, &lmSet_, 0, nullptr);
        // The previous frame's fence has been waited on before recording, so the light buffer is free to rewrite.
        const size_t nLights = std::min<size_t>(lights_.size(), kMaxLights);
        float* lb = static_cast<float*>(lightBuf_.map);
        lb[0] = static_cast<float>(nLights);
        lb[1] = gamma_;
        lb[2] = hdr ? 0.8f * std::min(bloom_ / 0.55f, 1.0f) : 0.0f;
        lb[3] = hdr ? 1.6f : 0.0f;
        lb[4] = contrast_;
        lb[5] = mapLight_;
        const bool foggy = fog_.model >= 0;
        lb[6] = fog_.model == 0 ? fog_.start : fog_.density;
        lb[7] = !foggy ? 0.0f : fog_.model == 0 ? std::max(fog_.end, 1.0f) : fog_.model == 1 ? -1.0f : -2.0f;
        for (int k = 0; k < 3; k++) lb[8 + k] = std::pow(float(fog_.rgb >> (16 - 8 * k) & 255) / 255.0f, gamma_);
        lb[11] = foggy ? std::clamp(fog_.sky, 0.0f, 1.0f) : 0.0f;
        const size_t nShadows = std::min<size_t>(shadows_.size(), kMaxLights);
        lb[12] = static_cast<float>(nShadows);
        lb[13] = caustics_;
        lb[14] = refraction_ > 1 ? 1.0f : 0.0f;
        lb[15] = shadowDark_;
        lb += 12;
        for (size_t i = 0; i < nShadows; i++) std::memcpy(lb + 4 + 4 * (2 * kMaxLights + i), shadows_[i].data(), 4 * sizeof(float));
        for (size_t i = 0; i < nLights; i++) {
            std::memcpy(lb + 4 + 4 * i, lights_[i].origin, 3 * sizeof(float));
            lb[4 + 4 * i + 3] = lights_[i].radius;
            std::memcpy(lb + 4 + 4 * (kMaxLights + i), lights_[i].color, 3 * sizeof(float));
        }
        vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 2, 1, &lightSet_, 0, nullptr);
        PushConstants pc{};
        for (int k = 0; k < 3; k++) pc.eye[k] = cam.origin[k];
        pc.time = cam.time;
        const Mat4 m = clipOf(cam, w, h);
        const bool niceWater = water_ > 0 && !fastTurb_;
        const bool clearWater = niceWater && water_ < 1;  // at 1 it goes with the walls and writes depth: effects under it stay hidden
        auto see = [&](const Batch& b) { return niceWater && static_cast<size_t>(b.texture) < isWater_.size() && isWater_[b.texture]; };
        const bool boxed = skyBox_.img && !fastSky_;
        auto cloudy = [&](const Batch& b) { return boxed ? texKinds_[b.texture] == 2.0f : sky3d_ && !fastSky_ && skyNoise_.img && static_cast<size_t>(b.texture) < skies_.size() && skies_[b.texture].clouds; };
        bool waterLeft = false, skyLeft = false;
        auto drawBatches = [&](uint32_t bspModel, const Mat4& mvp, bool pressed, bool waterPass = false) {
            std::memcpy(pc.mvp, mvp.data(), sizeof pc.mvp);
            bool culled = false, plain = false;
            for (uint32_t bi = modelBatches_[bspModel].first; bi < modelBatches_[bspModel].second; bi++) {
                const Batch& b = batches_[bi];
                const bool water = see(b);
                if (cloudy(b)) { skyLeft = true; continue; }
                if ((water && clearWater) != waterPass) { waterLeft = true; continue; }  // water waits until all that is solid is drawn
                const int32_t shown = animatedTexture(texAnims_[b.texture], b.texture, pressed, cam.time);
                vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 0, 1, &texSets_[shown], 0, nullptr);
                pc.texSize[0] = texSizes_[b.texture][0];
                pc.texSize[1] = texSizes_[b.texture][1];
                pc.lit = b.lit ? 1.0f : 0.0f;
                pc.ambient = water ? water_ : 1.0f;
                const int own = static_cast<size_t>(b.texture) < colorOf_.size() ? colorOf_[b.texture] : -1;
                for (int k = 0; k < 3; k++) pc.tint[k] = own >= 0 ? mapColors_[own][k] : 0.0f;
                pc.kind = water ? 7.0f : fastSky_ && texKinds_[b.texture] == 2.0f ? 4.0f : drawFlat_ && texKinds_[b.texture] == 0.0f ? 5.0f
                        : fastTurb_ && texKinds_[b.texture] == 1.0f ? 6.0f : texKinds_[b.texture];
                if (pc.kind == 5.0f) pc.tint[0] = flat_[0], pc.tint[1] = flat_[1], pc.tint[2] = flat_[2];
                vkCmdPushConstants(cmd_, pipeLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc);
                if (const bool wall = texKinds_[b.texture] == 0.0f; wall != culled) vkCmdSetCullMode(cmd_, (culled = wall) ? VK_CULL_MODE_BACK_BIT : VK_CULL_MODE_NONE);  // a wall has one side; not every map holds both of its liquids
                if (const bool wall = pc.kind == 0.0f; wall != plain) vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, (plain = wall) ? wallPipeline_[hdr] : pipeline_[hdr]);
                vkCmdDrawIndexed(cmd_, b.indexCount, 1, b.firstIndex, 0, 0);
            }
            if (culled) vkCmdSetCullMode(cmd_, VK_CULL_MODE_NONE);
            if (plain) vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline_[hdr]);
        };
        if (!modelBatches_.empty()) drawBatches(0, m, false);
        for (const DrawEntity& e : entities)
            if (e.model < 0 && e.brush > 0 && static_cast<size_t>(e.brush) < modelBatches_.size())
                drawBatches(static_cast<uint32_t>(e.brush), mul(m, entityMatrix(e)), e.pose != 0);
        const float pixel = 2 * std::tan(cam.fovX * 3.14159265358979f / 360) / float(w);  // how much of the world it covers one unit away
        const auto paint = [&](int rgb) { for (int k = 0; k < 3; k++) pc.tint[k] = std::pow(float(rgb >> (16 - 8 * k) & 255) / 255.0f, gamma_); };
        const auto drawLines = [&](uint32_t bspModel, const Mat4& mvp) {
            if (bspModel >= modelLines_.size() || !modelLines_[bspModel].second) return;
            std::memcpy(pc.mvp, mvp.data(), sizeof pc.mvp);
            vkCmdPushConstants(cmd_, pipeLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc);
            vkCmdDrawIndexed(cmd_, modelLines_[bspModel].second, 1, modelLines_[bspModel].first, 0, 0);
        };
        if (outlineWorld_ > 0 && lineCorners_.buf) {
            const VkBuffer both[2] = {lineEnds_[0].buf, lineEnds_[1].buf};
            vkCmdBindVertexBuffers(cmd_, 0, 2, both, zeros);
            vkCmdBindIndexBuffer(cmd_, lineCorners_.buf, 0, VK_INDEX_TYPE_UINT32);
            vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 0, 1, &texSets_[0], 0, nullptr);
            pc.kind = 9;
            pc.ambient = outlineWorld_ / 2;
            pc.texSize[0] = 2 / float(w);
            pc.texSize[1] = 2 / float(h);
            paint(outlineColor_);
            drawLines(0, m);
            for (const DrawEntity& e : entities)
                if (e.model < 0 && e.brush > 0) drawLines(static_cast<uint32_t>(e.brush), mul(m, entityMatrix(e)));
            for (float& t : pc.tint) t = 0;
            vkCmdBindVertexBuffers(cmd_, 0, 2, worldBufs, zeros);
            vkCmdBindIndexBuffer(cmd_, ibuf_.buf, 0, VK_INDEX_TYPE_UINT32);
        }
        // Players behind walls (gl_spec_xray): before any model, so that only the world hides them and their own arms do not.
        if (std::any_of(entities.begin(), entities.end(), [](const DrawEntity& e) { return e.xray >= 0; })) {
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, waterPipeline_[hdr]);
            vkCmdSetDepthCompareOp(cmd_, VK_COMPARE_OP_GREATER);
            vkCmdSetCullMode(cmd_, VK_CULL_MODE_BACK_BIT);
            const PushConstants before = pc;
            for (const DrawEntity& e : entities) {
                if (e.xray < 0 || e.inHand || e.model < 0 || static_cast<size_t>(e.model) >= models_.size()) continue;
                const Model& md = models_[e.model];
                if (e.pose >= md.poses || md.sprite) continue;
                const Mat4 mvp = mul(m, entityMatrix(e));
                std::memcpy(pc.mvp, mvp.data(), sizeof pc.mvp);
                pc.kind = 9;
                pc.ambient = 0;  // no wider than the model
                pc.lerp = e.lerp;
                paint(e.xray);
                const VkBuffer bufs[2] = {md.vbuf.buf, md.vbuf.buf};
                const VkDeviceSize offs[2] = {VkDeviceSize(e.pose) * md.vertsPerPose * sizeof(WorldVertex),
                                              VkDeviceSize(e.pose2 < md.poses ? e.pose2 : e.pose) * md.vertsPerPose * sizeof(WorldVertex)};
                vkCmdBindVertexBuffers(cmd_, 0, 2, bufs, offs);
                vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 0, 1, &modelSets_[md.texture], 0, nullptr);
                vkCmdPushConstants(cmd_, pipeLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc);
                vkCmdBindIndexBuffer(cmd_, md.ibuf.buf, 0, VK_INDEX_TYPE_UINT32);
                vkCmdDrawIndexed(cmd_, md.indices, 1, 0, 0, 0);
            }
            pc = before;
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline_[hdr]);
        }
        // Alias models.
        const auto drawModels = [&](bool seeThrough) {
          for (const DrawEntity& e : entities) {
            if (e.model < 0 || static_cast<size_t>(e.model) >= models_.size() || (e.alpha < 1) != seeThrough || e.alpha <= 0) continue;
            const Model& md = models_[e.model];
            if (e.pose >= md.poses) continue;
            DrawEntity facing = e;
            if (md.sprite) facing.angles[0] = -cam.angles[0], facing.angles[1] = cam.angles[1], facing.angles[2] = cam.angles[2];
            if (md.sprite && e.stands) {
                facing.angles[0] = facing.angles[2] = 0;
                if (e.stands == 2) facing.angles[1] = std::atan2(e.origin[1] - cam.origin[1], e.origin[0] - cam.origin[0]) * 180 / 3.14159265f;
                if (e.stands == 3) facing.angles[1] = e.angles[1];
            }
            const Mat4 mvp = mul(m, entityMatrix(facing));
            if (!md.sprite && !e.inHand && outside(mvp, md)) continue;
            std::memcpy(pc.mvp, mvp.data(), sizeof pc.mvp);
            pc.texSize[0] = md.texSize[0];
            pc.texSize[1] = md.texSize[1];
            pc.lit = std::clamp(e.glow, 0.0f, 1.0f) - 1;
            pc.kind = md.sprite ? 3.0f : seeThrough ? -e.alpha : 0.0f;
            pc.lerp = e.lerp;
            // Without culling the inside of a model shows where the near plane cuts it (the view weapon).
            vkCmdSetCullMode(cmd_, md.sprite ? VK_CULL_MODE_NONE : VK_CULL_MODE_BACK_BIT);
            float level[3] = {e.light, e.light, e.light};
            for (size_t i = 0; i < nLights && !e.fullLight; i++) {  // R_DrawAliasModel: each dlight in reach adds (radius - distance)
                const float dx = e.origin[0] - lights_[i].origin[0], dy = e.origin[1] - lights_[i].origin[1], dz = e.origin[2] - lights_[i].origin[2];
                const float add = lights_[i].radius - std::sqrt(dx * dx + dy * dy + dz * dz);
                if (add > 0)
                    for (int k = 0; k < 3; k++) level[k] += add / 127.5f * lights_[i].color[k];  // luxels to the lightmap scale (128 = normal light)
            }
            for (float& l : level) l = std::min(l, 1.5f);  // GLQuake caps shadelight at 192
            if (e.inHand && e.shell >= 0)  // the weapon in hand takes the color of the powerup
                for (int k = 0; k < 3; k++) level[k] *= 0.25f + 1.1f * float(e.shell >> (16 - 8 * k) & 255) / 255;
            pc.ambient = level[0];
            for (int k = 0; k < 3; k++) pc.tint[k] = level[k] - level[0];
            pc.shade[0] = pc.shade[1] = 0;
            if (modelShade_ && e.shaded && !e.fullLight && !md.sprite) {  // from (1, 0, 1) in the world, as in ezQuake
                const float yaw = e.angles[1] * 3.14159265f / 180, reach = modelShade_ > 1 ? 1.41421356f : 0.70710678f;
                pc.shade[0] = std::cos(yaw) * reach, pc.shade[1] = -std::sin(yaw) * reach;
            }
            const VkBuffer bufs[2] = {md.vbuf.buf, md.vbuf.buf};
            const uint32_t prev = e.pose2 < md.poses ? e.pose2 : e.pose;
            const VkDeviceSize offs[2] = {VkDeviceSize(e.pose) * md.vertsPerPose * sizeof(WorldVertex),
                                          VkDeviceSize(prev) * md.vertsPerPose * sizeof(WorldVertex)};
            vkCmdBindVertexBuffers(cmd_, 0, 2, bufs, offs);
            const int tex = e.skin >= 0 && static_cast<size_t>(e.skin) < modelSets_.size() ? e.skin : md.texture;
            vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 0, 1, &modelSets_[tex], 0, nullptr);
            vkCmdPushConstants(cmd_, pipeLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc);
            if (e.inHand) setView(w, h, 0.3f);  // R_DrawViewModel: glDepthRange(0, 0.3)
            vkCmdBindIndexBuffer(cmd_, md.ibuf.buf, 0, VK_INDEX_TYPE_UINT32);
            if (!e.hull) vkCmdDrawIndexed(cmd_, md.indices, 1, 0, 0, 0);
            if ((e.shell >= 0 || (e.outline >= 0 && outlineModels_ > 0)) && !seeThrough && !md.sprite && (!e.inHand || e.shell >= 0)) {  // its far side, a little larger, in one colour
                const float light = pc.ambient;
                pc.kind = 8;
                pc.shade[0] = pc.shade[1] = 0;
                pc.ambient = (e.shell >= 0 ? float(h) / 540 * (e.inHand ? 3 : e.hull ? 1.7321f : 1) : outlineModels_) * pixel / std::max(e.size, 0.01f);  // a shell: 2 pixels at 1080 lines
                paint(e.shell >= 0 ? e.shell : e.outline);
                // Many weapons in hand have no far side: all of it instead, a little deeper than the weapon.
                vkCmdSetCullMode(cmd_, e.inHand ? VK_CULL_MODE_NONE : VK_CULL_MODE_FRONT_BIT);
                if (e.inHand) setView(w, h, 0.33f);
                vkCmdPushConstants(cmd_, pipeLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc);
                vkCmdDrawIndexed(cmd_, md.indices, 1, 0, 0, 0);
                pc.ambient = light;
            }
            if (e.inHand) setView(w, h);
          }
        };
        drawModels(false);
        pc.shade[0] = pc.shade[1] = 0;
        vkCmdBindIndexBuffer(cmd_, ibuf_.buf, 0, VK_INDEX_TYPE_UINT32);  // the sky and the water: models leave their own there
        if (skyLeft) {  // after all that is solid, so no hidden pixel of it is worked out
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, (boxed ? boxPipeline_ : skyPipeline_)[hdr]);
            vkCmdSetCullMode(cmd_, VK_CULL_MODE_NONE);
            vkCmdBindVertexBuffers(cmd_, 0, 2, worldBufs, zeros);
            vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 1, 1, boxed ? &boxSet_ : &skySet_, 0, nullptr);
            pc.kind = 2.0f;  // world.vert also draws the sky. A preceding outline leaves it in edge mode.
            pc.lerp = 0;
            auto drawSky = [&](uint32_t bspModel, const Mat4& mvp) {
                std::memcpy(pc.mvp, mvp.data(), sizeof pc.mvp);
                for (uint32_t bi = modelBatches_[bspModel].first; bi < modelBatches_[bspModel].second; bi++) {
                    const Batch& b = batches_[bi];
                    if (!cloudy(b)) continue;
                    static_assert(offsetof(PushConstants, eye) - offsetof(PushConstants, texSize) == sizeof(SkyTones::tone), "sky.frag reads the tones there");
                    if (!boxed) std::memcpy(reinterpret_cast<char*>(&pc) + offsetof(PushConstants, texSize), dyed(skies_[b.texture].tone, mapColors_[4]).data(), sizeof(SkyTones::tone));
                    vkCmdPushConstants(cmd_, pipeLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc);
                    vkCmdDrawIndexed(cmd_, b.indexCount, 1, b.firstIndex, 0, 0);
                }
            };
            drawSky(0, m);
            for (const DrawEntity& e : entities)
                if (e.model < 0 && e.brush > 0 && static_cast<size_t>(e.brush) < modelBatches_.size())
                    drawSky(static_cast<uint32_t>(e.brush), mul(m, entityMatrix(e)));
            vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 1, 1, &lmSet_, 0, nullptr);
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline_[hdr]);
        }
        const bool bent = clearWater && waterLeft && beforeWater_;
        if (bent) beforeWater_();
        if (clearWater && waterLeft) {
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, (bent ? refractPipeline_ : waterPipeline_)[hdr]);
            if (bent) {
                vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 1, 1, &underSet_, 0, nullptr);
                vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 3, 1, &depthSet_, 0, nullptr);
            }
            vkCmdSetDepthCompareOp(cmd_, VK_COMPARE_OP_LESS);
            vkCmdSetCullMode(cmd_, VK_CULL_MODE_BACK_BIT);  // the map holds each surface twice, once per side: draw the near one
            vkCmdBindVertexBuffers(cmd_, 0, 2, worldBufs, zeros);
            pc.lerp = 0;
            for (float& t : pc.tint) t = 0;
            drawBatches(0, m, false, true);
            for (const DrawEntity& e : entities)
                if (e.model < 0 && e.brush > 0 && static_cast<size_t>(e.brush) < modelBatches_.size())
                    drawBatches(static_cast<uint32_t>(e.brush), mul(m, entityMatrix(e)), e.pose != 0, true);
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline_[hdr]);
        }
        if (std::any_of(entities.begin(), entities.end(), [](const DrawEntity& e) { return e.model >= 0 && e.alpha < 1; })) {
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, waterPipeline_[hdr]);
            vkCmdSetDepthCompareOp(cmd_, VK_COMPARE_OP_LESS);
            drawModels(true);
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline_[hdr]);
        }
        if (bent) {  // the depth is only read by now: the pipeline that writes none
            vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 1, 1, &lmSet_, 0, nullptr);
            vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, waterPipeline_[hdr]);
            vkCmdSetDepthCompareOp(cmd_, VK_COMPARE_OP_LESS);
        }
        vkCmdSetCullMode(cmd_, VK_CULL_MODE_NONE);
        drawParticles(cam, m);
    }

    // GLQuake R_DrawParticles: a square per particle facing the camera, 1.5 units grown 0.4% per unit of distance.
    void drawParticles(const Camera& cam, const Mat4& m) {
        if (particles_.empty() || paletteTex_ < 0) return;
        const size_t n = std::min<size_t>(particles_.size(), 65536);
        const VkDeviceSize bytes = n * 6 * sizeof(WorldVertex) * (1 + views_.size());  // each view turns them to its own camera
        if (!partVerts_.buf || partVerts_.size < bytes) {
            idleOrThrow();
            destroy(partVerts_);
            partVerts_ = createBuffer(std::max<VkDeviceSize>(bytes, 64 * 1024), VK_BUFFER_USAGE_VERTEX_BUFFER_BIT);
        }
        float f[3], r[3], u[3];
        angleVectors(cam.angles, f, r, u);
        const size_t first = viewAt_ * n * 6;
        auto* v = static_cast<WorldVertex*>(partVerts_.map) + first;
        for (size_t i = 0; i < n; i++) {
            const DrawParticle& p = particles_[i];
            float d = 0;
            for (int k = 0; k < 3; k++) d += (p.origin[k] - cam.origin[k]) * f[k];
            const float s = 0.75f * (d < 20 ? 1 : 1 + d * 0.004f);
            const float st[2] = {p.color + 0.5f, 0.5f};
            const float corner[6][2] = {{-1, -1}, {1, -1}, {1, 1}, {-1, -1}, {1, 1}, {-1, 1}};
            for (int c = 0; c < 6; c++, v++) {
                for (int k = 0; k < 3; k++) v->pos[k] = p.origin[k] + (r[k] * corner[c][0] + u[k] * corner[c][1]) * s;
                v->st[0] = st[0];
                v->st[1] = st[1];
                v->lm[0] = v->lm[1] = 0;
            }
        }
        const VkBuffer pb[2] = {partVerts_.buf, partVerts_.buf};
        const VkDeviceSize pz[2] = {0, 0};
        vkCmdBindVertexBuffers(cmd_, 0, 2, pb, pz);
        vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeLayout_, 0, 1, &texSets_[paletteTex_], 0, nullptr);
        PushConstants pc{};
        std::memcpy(pc.mvp, m.data(), sizeof pc.mvp);
        pc.texSize[0] = 256;
        pc.texSize[1] = 1;
        pc.ambient = 1;
        vkCmdPushConstants(cmd_, pipeLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof pc, &pc);
        vkCmdDraw(cmd_, static_cast<uint32_t>(n * 6), 1, static_cast<uint32_t>(first), 0);
    }

    std::vector<View> views_;                  // setViews
    SplitLook splitLook_;
    bool keepsColor_ = false;                  // setBloom
    size_t viewAt_ = 0;                        // the one being drawn, 0 = the camera of the frame
    uint32_t partX_ = 0, partY_ = 0;           // where its part of the picture begins
    std::vector<std::function<void()>> cleanup_;  // device-lifetime objects, destroyed in reverse order
    std::atomic<unsigned> messages_{0};
    VkInstance instance_ = VK_NULL_HANDLE;
    VkDebugUtilsMessengerEXT messenger_ = VK_NULL_HANDLE;
    VkPhysicalDevice pd_ = VK_NULL_HANDLE;
    uint32_t qfi_ = 0;
    VkDevice dev_ = VK_NULL_HANDLE;
    VkQueue queue_ = VK_NULL_HANDLE;
    VkFormat depthFormat_ = VK_FORMAT_D32_SFLOAT;
    VkCommandPool cmdPool_ = VK_NULL_HANDLE;
    VkCommandBuffer cmd_ = VK_NULL_HANDLE;
    VkFence fence_ = VK_NULL_HANDLE;
    std::string gpu_;
    std::vector<std::string> gpus_;
    float maxAniso_ = 1, aniso_ = 1;
    VkSampleCountFlags sampleCounts_ = 1;
    uint32_t samples_ = 1;
    Image msColor_[2], msDepth_;
    bool pixels_ = false;
    int skip_ = 0;  // what the samplers were made with
    VkSampler worldSampler_ = VK_NULL_HANDLE, texSampler_ = VK_NULL_HANDLE, lmSampler_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout setLayout_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout lightLayout_ = VK_NULL_HANDLE;  // set 2: the dynamic light uniform buffer
    VkDescriptorPool lightPool_ = VK_NULL_HANDLE;
    VkDescriptorSet lightSet_ = VK_NULL_HANDLE;
    Buffer lightBuf_;  // std140 { vec4 count; vec4 light[32]; vec4 lightColor[32]; } (xyz origin, w radius), host coherent
    std::vector<DrawLight> lights_;
    VkPipelineLayout pipeLayout_ = VK_NULL_HANDLE;
    VkPipeline wallPipeline_[2] = {};   // the world pipeline with kind 0 alone
    VkPipeline refractPipeline_[2] = {};
    VkPipeline waterPipeline_[2] = {};  // the same shaders blended, no depth writes
    VkPipeline pipeline_[2] = {};  // the world, drawn to [0] 8-bit colour, [1] floating point (bloom)
    VkPipeline skyPipeline_[2] = {}, boxPipeline_[2] = {};
    Image skyBox_;  // r_skyname
    VkDescriptorSet boxSet_ = VK_NULL_HANDLE;
    Image skyNoise_;  // made when r_sky3d is first on
    VkDescriptorSet skySet_ = VK_NULL_HANDLE;
    // Effects: a ring of FxParticle in host memory. [fxTail_, fxHead_) may be alive; both only count up.
    VkPipelineLayout fxLayout_ = VK_NULL_HANDLE, postLayout_ = VK_NULL_HANDLE;
    VkPipeline fxPipeline_[2] = {}, downPipeline_ = VK_NULL_HANDLE, upPipeline_ = VK_NULL_HANDLE, finalPipeline_ = VK_NULL_HANDLE;
    VkPipeline easuPipeline_ = VK_NULL_HANDLE, rcasPipeline_ = VK_NULL_HANDLE;
    VkDescriptorSet sceneSet_ = VK_NULL_HANDLE, easuSet_ = VK_NULL_HANDLE;
    Image easu_;  // FSR 1: the enlarged scene, before sharpening
    int fsr_ = 0;
    bool fxaa_ = false;
    // FSR 2 (render/temporal.h): what it adds up, and the last frame it saw.
    int dlss_ = 0;  // 1: this card has it, and this build too
    struct {        // of the swapchain: DLSS puts its own in their place
        PFN_vkCreateSwapchainKHR create = vkCreateSwapchainKHR;
        PFN_vkDestroySwapchainKHR destroy = vkDestroySwapchainKHR;
        PFN_vkGetSwapchainImagesKHR images = vkGetSwapchainImagesKHR;
        PFN_vkAcquireNextImageKHR acquire = vkAcquireNextImageKHR;
        PFN_vkQueuePresentKHR present = vkQueuePresentKHR;
        PFN_vkDeviceWaitIdle idle = vkDeviceWaitIdle;
    } hook_;
    bool bc7_ = false;  // the card reads BC7
    bool canTemporal_ = false, failedTemporal_ = false, seen_ = false;
    std::unique_ptr<Temporal> temporal_;
    Image motion_, opaque_, reactive_, large_;
    VkFormat opaqueAs_ = VK_FORMAT_UNDEFINED;
    VkPipeline motionPipeline_[2] = {}, compositePipeline_ = VK_NULL_HANDLE;
    float jitter_[2] = {0, 0}, aside_[2] = {0, 0}, bias_ = 0;  // jitter_: on the screen from -1 to 1; aside_: in pixels
    Camera seenCam_;
    std::vector<DrawEntity> seenEntities_;
    std::chrono::steady_clock::time_point seenAt_;
    int askedMsaa_ = 1, askedAniso_ = 1, askedSkip_ = 0;
    bool askedPixels_ = false;
    Image smooth_;  // FXAA before FSR 1: the scene without its jagged edges; the two then change places
    VkDescriptorSet smoothSet_ = VK_NULL_HANDLE;
    Image broad_;  // fov_natural: the 3D picture before it is bent, larger_ times the window
    VkDescriptorSet wideSet_ = VK_NULL_HANDLE;
    VkPipeline widePipeline_ = VK_NULL_HANDLE;
    float wide_ = 0, larger_ = 1;
    bool inner_ = false;  // recordFlat draws into broad_
    VkPipeline fxaaPipeline_[2] = {};  // into an image of its own; into the final picture, under the overlay
    VkSampler depthSampler_ = VK_NULL_HANDLE;
    VkDescriptorPool targetPool_ = VK_NULL_HANDLE;
    VkDescriptorSet underSet_ = VK_NULL_HANDLE;  // opaque_, for r_refraction
    VkDescriptorSet depthSet_ = VK_NULL_HANDLE, hdrSet_ = VK_NULL_HANDLE, bloomSets_[kBloomLevels] = {};
    Buffer fxBuf_;
    std::vector<float> fxDies_;  // when each slot's particle dies
    uint64_t fxTail_ = 0, fxHead_ = 0;
    float fxClock_ = 0, bloom_ = 0, shadowDark_ = 1;
    Image hdr_, bloomImg_[kBloomLevels];
    // Overlay.
    VkPipeline uiPipeline_ = VK_NULL_HANDLE;
    VkDescriptorPool uiPool_ = VK_NULL_HANDLE;
    VkSampler uiSampler_ = VK_NULL_HANDLE, uiTiles_ = VK_NULL_HANDLE;
    std::vector<UiTexture> uiTextures_;  // index = handle; img.img null = free slot
    Buffer uiVerts_, uiIdx_;
    Buffer partVerts_;                       // particle quads, rewritten every frame
    // Frames in flight. Each slot owns what the CPU rewrites per frame; beginFrame waits for the slot's last use and
    // points the working members (cmd_, fence_, acquired_, lightBuf_, lightSet_, uiVerts_, uiIdx_, partVerts_) at it.
    static constexpr uint32_t kFrames = 3;
    struct Frame {
        VkCommandBuffer cmd = VK_NULL_HANDLE;
        VkFence fence = VK_NULL_HANDLE;
        VkSemaphore acquired = VK_NULL_HANDLE;
        Buffer light, uiVerts, uiIdx, partVerts, lightmap;
        VkDescriptorSet lightSet = VK_NULL_HANDLE;
    };
    Frame frames_[kFrames];
    // direct_: the scene goes straight into the window's images, each reserved a frame ahead. One semaphore more than frames in
    // flight: the one used again belonged to a frame whose fence has been waited for.
    bool swapCopied_ = false;
    bool direct_ = false, reserved_ = false, lent_ = false;
    bool noImage_ = false;  // the last reserveImage ran out of time, the swapchain is good
    uint32_t reservedImage_ = 0;
    size_t reserveAt_ = 0;
    std::array<VkSemaphore, kFrames + 1> reserveSems_{};
    std::vector<VkImageView> swapViews_;
    uint64_t fxDrawn_[kFrames] = {UINT64_MAX, UINT64_MAX, UINT64_MAX};  // per slot: the oldest particle its frame reads, max = none
    uint32_t frameIndex_ = 0;
    VkQueryPool timePool_ = VK_NULL_HANDLE;  // two timestamps per frame slot, read when the slot comes round again
    bool timed_[kFrames] = {};
    double tickNs_ = 0, gpuNs_ = 0;
    uint64_t tickMask_ = 0, gpuFrames_ = 0;
    void beginFrame() {
        Frame& f = frames_[frameIndex_];
        const VkResult r = waitFor(f.fence);
        if (r != VK_SUCCESS) { idle(); check(r, "vkWaitForFences"); }
        freeLanded();
        uint64_t t[2];
        if (timed_[frameIndex_] && vkGetQueryPoolResults(dev_, timePool_, 2 * frameIndex_, 2, sizeof t, t, sizeof t[0], VK_QUERY_RESULT_64_BIT) == VK_SUCCESS) {
            gpuNs_ += static_cast<double>((t[1] - t[0]) & tickMask_) * tickNs_;
            gpuFrames_++;
            noteDelay(t[1]);
        }
        timed_[frameIndex_] = false;
        cmd_ = f.cmd; fence_ = f.fence; acquired_ = f.acquired; lightBuf_ = f.light; lightSet_ = f.lightSet;
        uiVerts_ = f.uiVerts; uiIdx_ = f.uiIdx; partVerts_ = f.partVerts;
    }
    void endFrame() {  // the slot keeps any buffer this frame grew
        Frame& f = frames_[frameIndex_];
        inputOf_[frameIndex_] = inputAt_;
        f.uiVerts = uiVerts_; f.uiIdx = uiIdx_; f.partVerts = partVerts_;
        frameIndex_ = (frameIndex_ + 1) % kFrames;
    }
    std::vector<DrawParticle> particles_;
    std::vector<uint8_t> lmPixels_;          // updateLightmap: the atlas as the next frame wants it
    uint32_t lmFirst_ = 0, lmLast_ = 0;      // and its rows that the GPU does not have yet
    // vkQueuePresentKHR costs up to a third of a frame on Windows: it runs beside the next frame's CPU work. One at a time;
    // finishPresent waits for it before anything else touches the queue, the swapchain or the semaphores.
    std::thread presenter_;
    std::function<void()> presentJob_;
    std::atomic<uint32_t> presentState_{0};  // 0 idle, 1 a job waits or runs, 2 stop
    VkResult presentResult_ = VK_SUCCESS;
    void presentAside(std::function<void()> job) {
        if (!presenter_.joinable())
            presenter_ = std::thread([this] {
                for (;;) {
                    waitWhile(presentState_, 0);
                    if (presentState_.load(std::memory_order_acquire) == 2) return;
                    presentJob_();
                    setState(presentState_, 0);
                }
            });
        presentJob_ = std::move(job);
        setState(presentState_, 1);
    }
    void finishPresent() {
        const Doing doing("waiting for the system to show a frame");
        waitWhile(presentState_, 1);
    }
    void stopPresenter() {
        finishPresent();
        if (!presenter_.joinable()) return;
        setState(presentState_, 2);
        presenter_.join();
        presentState_ = 0;
    }
    void takePresent() {  // waits for the frame before and looks at how its present went
        finishPresent();
        if (!std::exchange(presented_, false)) return;
        const VkResult pr = std::exchange(presentResult_, VK_SUCCESS);
        // Queued presents (SUCCESS or SUBOPTIMAL) count toward retirement. Known limit: a present count does not prove
        // the presentation engine released the old chain; maintenance1 present fences would (docs/modulos/render.md).
        if (pr == VK_SUCCESS || pr == VK_SUBOPTIMAL_KHR) {
            for (Retired& old : retired_) --old.framesLeft;
            freeRetired(false);
        }
        // SUBOPTIMAL keeps the chain (still presents); only OUT_OF_DATE or a size/V-sync change recreates it
        if (pr == VK_ERROR_OUT_OF_DATE_KHR) destroySwapchain();
        else if (pr != VK_SUBOPTIMAL_KHR) check(pr, "vkQueuePresentKHR");
    }
    int paletteTex_ = -1;                    // textures_ index of the 256x1 palette (particle colours)
    // World.
    std::vector<Image> textures_;
    std::vector<std::array<float, 2>> texSizes_;
    std::array<std::array<float, 3>, 5> mapColors_{};  // setMapColors
    std::vector<char> colorOf_;  // per map texture: which of them, -1 = none
    std::vector<char> isWater_;  // per map texture: water that setWater draws see-through
    std::vector<float> texKinds_;  // per texture: PushConstants::kind
    std::vector<TextureAnim> texAnims_;  // per texture
    std::vector<SkyTones> skies_;  // per map texture; clouds only for sky textures that have them
    std::vector<VkDescriptorSet> texSets_;
    Image lightmap_;
    VkDescriptorSet lmSet_ = VK_NULL_HANDLE;
    VkDescriptorPool descPool_ = VK_NULL_HANDLE;
    Buffer vbuf_, ibuf_, lineEnds_[2], lineCorners_;
    std::vector<std::pair<uint32_t, uint32_t>> modelLines_;  // first index and count in lineCorners_, per BSP model
    float outlineModels_ = 0, outlineWorld_ = 0;             // setOutline
    int outlineColor_ = 0;
    std::vector<Batch> batches_;
    std::vector<std::pair<uint32_t, uint32_t>> modelBatches_;  // [begin, end) into batches_ per BSP model
    // Alias models (freed with the world: their descriptor sets live in its pool).
    std::vector<Model> models_;
    std::vector<Image> modelTextures_;
    std::vector<VkDescriptorSet> modelSets_;
    // Window.
    bool wantSwapchain_ = false;
    bool coarse_ = false;  // VK_KHR_fragment_shading_rate at hand
    VkSurfaceKHR surface_ = VK_NULL_HANDLE;
    VkSwapchainKHR swapchain_ = VK_NULL_HANDLE;
    std::vector<VkImage> swapImages_;
    VkSemaphore acquired_ = VK_NULL_HANDLE;
    std::vector<VkSemaphore> rendered_;  // per swapchain image: presentation waits on it
    uint32_t swapW_ = 0, swapH_ = 0, reqW_ = 0, reqH_ = 0;
    bool vsync_ = true, swapVsync_ = true, tearFree_ = false, swapTearFree_ = false, mailbox_ = false;
    PFN_vkAntiLagUpdateAMD antiLag_ = nullptr;  // null: the driver has no Anti-Lag 2
    int lowLatency_ = 0;
    uint64_t lagFrame_ = 0;
    int scale_ = 100;  // render scale, percent; above 100 = supersampling
    // Offscreen target.
    Image color_, depth_, scene_;  // scene_: the scaled-down 3D target, only while scale_ < 100
    Buffer readback_;
};

}  // namespace

std::unique_ptr<Renderer> Renderer::create(const RendererOptions& opt, std::string& err) {
    auto r = std::make_unique<VkRenderer>();
    try {
        r->init(opt);
    } catch (const std::exception& e) {
        err = e.what();
        return nullptr;  // the destructor unwinds whatever init created
    }
    return r;
}

}  // namespace qw
