#include "render/dlss.h"

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

#include <sl.h>
#include <sl_dlss.h>
#include <sl_helpers_vk.h>

#include <cmath>
#include <cstdio>

namespace qw::dlss {
namespace {

HMODULE dll = nullptr;
bool ready = false;  // the device was handed over
PFun_slInit* init = nullptr;
PFun_slShutdown* shutdown = nullptr;
PFun_slIsFeatureSupported* isSupported = nullptr;
PFun_slGetFeatureRequirements* requirements = nullptr;
PFun_slSetVulkanInfo* setVulkan = nullptr;
PFun_slSetConstants* setConstants = nullptr;
PFun_slGetNewFrameToken* newToken = nullptr;
PFun_slGetFeatureFunction* featureFunction = nullptr;
PFun_slEvaluateFeature* evaluate = nullptr;
PFun_slFreeResources* freeResources = nullptr;
PFN_vkGetDeviceProcAddr deviceProc = nullptr;
PFun_slDLSSGetOptimalSettings* optimal = nullptr;
PFun_slDLSSSetOptions* setOptions = nullptr;

template <class F>
bool get(F& f, const char* name) {
    return (f = reinterpret_cast<F>(reinterpret_cast<void*>(GetProcAddress(dll, name)))) != nullptr;
}
void onLog(sl::LogType type, const char* text) {
    if (type != sl::LogType::eInfo) std::fprintf(stderr, "dlss: %s", text);
}

class Dlss final : public Temporal {
public:
    sl::DLSSOptions options;
    uint32_t frame = 0;
    ~Dlss() override { freeResources(sl::kFeatureDLSS, sl::ViewportHandle(0u)); }

    void nextJitter(float out[2]) override {  // Halton 2 and 3, more places the larger the enlargement
        const float larger = float(outW) / float(w);
        const uint32_t places = static_cast<uint32_t>(8 * larger * larger), at = frame++ % (places ? places : 1) + 1;
        for (uint32_t k = 0; k < 2; k++) {
            const uint32_t base = k + 2;
            float f = 1, r = 0;
            for (uint32_t i = at; i; i /= base) f /= float(base), r += f * float(i % base);
            out[k] = r - 0.5f;
        }
    }

    bool record(VkCommandBuffer cmd, const Frame& f) override {
        sl::FrameToken* token = nullptr;
        if (newToken(token, nullptr) != sl::Result::eOk || !token) return false;
        const sl::ViewportHandle viewport(0u);

        sl::Constants c;  // DLSS itself uses the jitter, the scale of the motion and the reset; Streamline wants the rest filled
        const float n = f.nearest, z = f.farthest, sy = 1 / std::tan(f.fovY / 2), sx = sy * float(f.color.h) / float(f.color.w);
        const sl::float4x4 same{{{1, 0, 0, 0}, {0, 1, 0, 0}, {0, 0, 1, 0}, {0, 0, 0, 1}}};
        c.cameraViewToClip = {{{sx, 0, 0, 0}, {0, sy, 0, 0}, {0, 0, z / (z - n), 1}, {0, 0, -n * z / (z - n), 0}}};
        c.clipToCameraView = {{{1 / sx, 0, 0, 0}, {0, 1 / sy, 0, 0}, {0, 0, 0, -(z - n) / (n * z)}, {0, 0, 1, 1 / n}}};
        c.clipToPrevClip = c.prevClipToClip = c.clipToLensClip = same;
        c.jitterOffset = {f.jitter[0], f.jitter[1]};
        c.mvecScale = {1, 1};  // our motion is in parts of the picture already
        c.cameraPinholeOffset = {0, 0};
        c.cameraPos = {0, 0, 0};
        c.cameraUp = {0, 1, 0};
        c.cameraRight = {1, 0, 0};
        c.cameraFwd = {0, 0, 1};
        c.cameraNear = n;
        c.cameraFar = z;
        c.cameraFOV = f.fovY;
        c.cameraAspectRatio = float(f.color.w) / float(f.color.h);
        c.depthInverted = c.motionVectors3D = sl::Boolean::eFalse;
        c.cameraMotionIncluded = sl::Boolean::eTrue;
        c.reset = f.reset ? sl::Boolean::eTrue : sl::Boolean::eFalse;
        if (setConstants(c, *token, viewport) != sl::Result::eOk) return false;

        const Picture* from[] = {&f.color, &f.out, &f.depth, &f.motion};
        const sl::BufferType as[] = {sl::kBufferTypeScalingInputColor, sl::kBufferTypeScalingOutputColor, sl::kBufferTypeDepth, sl::kBufferTypeMotionVectors};
        std::vector<sl::Resource> pictures;
        std::vector<sl::ResourceTag> tags;
        pictures.reserve(4);
        tags.reserve(4);
        for (int i = 0; i < 4; i++) {
            const bool out = from[i] == &f.out;
            sl::Resource r(sl::ResourceType::eTex2d, reinterpret_cast<void*>(from[i]->img), nullptr, reinterpret_cast<void*>(from[i]->view),
                           out ? VK_IMAGE_LAYOUT_GENERAL : VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
            r.width = from[i]->w;
            r.height = from[i]->h;
            r.nativeFormat = from[i]->format;
            r.mipLevels = r.arrayLayers = 1;
            r.flags = 0;
            r.usage = VK_IMAGE_USAGE_SAMPLED_BIT | (out ? VK_IMAGE_USAGE_STORAGE_BIT : 0);
            pictures.push_back(r);
            const sl::Extent drawn{0, 0, out ? outW : w, out ? outH : h};  // the depth buffer is larger than the drawn part
            tags.emplace_back(&pictures.back(), as[i], sl::ResourceLifecycle::eValidUntilEvaluate, &drawn);
        }
        const sl::BaseStructure* inputs[] = {&viewport, &tags[0], &tags[1], &tags[2], &tags[3]};
        return evaluate(sl::kFeatureDLSS, *token, inputs, 5, cmd) == sl::Result::eOk;
    }
};

}  // namespace

bool load(std::vector<const char*>& instanceExtensions) {
    wchar_t path[MAX_PATH * 2];
    const DWORD len = GetModuleFileNameW(nullptr, path, MAX_PATH);
    if (!len || len >= MAX_PATH) return false;
    std::wstring folder(path, len);
    folder = folder.substr(0, folder.find_last_of(L"\\/") + 1) + L"dlss";
    if (!(dll = LoadLibraryExW((folder + L"\\sl.interposer.dll").c_str(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH))) return false;
    const bool all = get(init, "slInit") && get(shutdown, "slShutdown") && get(isSupported, "slIsFeatureSupported") && get(requirements, "slGetFeatureRequirements") &&
                     get(setVulkan, "slSetVulkanInfo") && get(setConstants, "slSetConstants") && get(newToken, "slGetNewFrameToken") &&
                     get(featureFunction, "slGetFeatureFunction") && get(evaluate, "slEvaluateFeature") && get(freeResources, "slFreeResources") &&
                     get(deviceProc, "vkGetDeviceProcAddr");
    const wchar_t* folders[] = {folder.c_str()};
    const sl::Feature features[] = {sl::kFeatureDLSS};
    sl::Preferences p;
    p.pathsToPlugins = folders;
    p.numPathsToPlugins = 1;
    p.logMessageCallback = onLog;
    p.flags = sl::PreferenceFlags::eDisableCLStateTracking | sl::PreferenceFlags::eUseManualHooking;  // and nothing downloaded behind the player's back
    p.featuresToLoad = features;
    p.numFeaturesToLoad = 1;
    p.engineVersion = "1.0";
    p.projectId = "f6c97436-5bf9-4745-be01-a0ec9ead8d0a";  // made up for QWNext, as NVIDIA asks of a program without a number of its own
    p.renderAPI = sl::RenderAPI::eVulkan;
    const sl::Result r = all ? init(p, sl::kSDKVersion) : sl::Result::eErrorNotInitialized;
    sl::FeatureRequirements q;
    if (r != sl::Result::eOk || requirements(sl::kFeatureDLSS, q) != sl::Result::eOk) {
        std::fprintf(stderr, "dlss: could not start (%d)\n", static_cast<int>(r));
        if (r == sl::Result::eOk) unload();
        else FreeLibrary(dll), dll = nullptr;
        return false;
    }
    instanceExtensions.insert(instanceExtensions.end(), q.vkInstanceExtensions, q.vkInstanceExtensions + q.vkNumInstanceExtensions);
    return true;
}

bool supports(VkPhysicalDevice pd, Needs& needs) {
    sl::AdapterInfo card;
    card.vkPhysicalDevice = pd;
    sl::FeatureRequirements q;
    if (!dll || isSupported(sl::kFeatureDLSS, card) != sl::Result::eOk || requirements(sl::kFeatureDLSS, q) != sl::Result::eOk) return false;
    needs.extensions.assign(q.vkDeviceExtensions, q.vkDeviceExtensions + q.vkNumDeviceExtensions);
    needs.f12 = sl::getVkPhysicalDeviceVulkan12Features(q.vkNumFeatures12, q.vkFeatures12);
    needs.f13 = sl::getVkPhysicalDeviceVulkan13Features(q.vkNumFeatures13, q.vkFeatures13);
    needs.queues = q.vkNumComputeQueuesRequired + q.vkNumGraphicsQueuesRequired;
    return true;
}

bool attach(VkInstance instance, VkPhysicalDevice pd, VkDevice dev, uint32_t family) {
    sl::FeatureRequirements q;
    requirements(sl::kFeatureDLSS, q);
    sl::VulkanInfo info;
    info.instance = instance;
    info.physicalDevice = pd;
    info.device = dev;
    info.computeQueueFamily = info.graphicsQueueFamily = family;
    info.computeQueueIndex = 1;  // ours is 0
    info.graphicsQueueIndex = 1 + q.vkNumComputeQueuesRequired;
    void *a = nullptr, *b = nullptr;
    if (setVulkan(info) != sl::Result::eOk || featureFunction(sl::kFeatureDLSS, "slDLSSGetOptimalSettings", a) != sl::Result::eOk ||
        featureFunction(sl::kFeatureDLSS, "slDLSSSetOptions", b) != sl::Result::eOk)
        return false;
    optimal = reinterpret_cast<PFun_slDLSSGetOptimalSettings*>(a);
    setOptions = reinterpret_cast<PFun_slDLSSSetOptions*>(b);
    return ready = optimal && setOptions;
}

PFN_vkVoidFunction hooked(VkDevice dev, const char* name) { return deviceProc(dev, name); }

std::unique_ptr<Temporal> create(uint32_t w, uint32_t h, uint32_t outW, uint32_t outH, std::string& err) {
    if (!ready) return err = "DLSS is not there", nullptr;
    auto d = std::make_unique<Dlss>();
    d->w = w, d->h = h, d->outW = outW, d->outH = outH;
    d->options.outputWidth = outW;
    d->options.outputHeight = outH;
    d->options.colorBuffersHDR = sl::Boolean::eFalse;
    d->options.useAutoExposure = sl::Boolean::eTrue;
    // The mode made for the nearest size, among those that take this one.
    uint32_t best = UINT32_MAX;
    sl::DLSSMode mode = sl::DLSSMode::eOff;
    for (const sl::DLSSMode m : {sl::DLSSMode::eDLAA, sl::DLSSMode::eMaxQuality, sl::DLSSMode::eBalanced, sl::DLSSMode::eMaxPerformance, sl::DLSSMode::eUltraPerformance}) {
        sl::DLSSOptimalSettings s;
        d->options.mode = m;
        if (optimal(d->options, s) != sl::Result::eOk || !s.optimalRenderWidth) continue;
        const uint32_t away = w > s.optimalRenderWidth ? w - s.optimalRenderWidth : s.optimalRenderWidth - w;
        const bool takes = away <= 1 || (w >= s.renderWidthMin && w <= s.renderWidthMax && h >= s.renderHeightMin && h <= s.renderHeightMax);
        if (takes && away < best) best = away, mode = m;
    }
    d->options.mode = mode;
    if (mode == sl::DLSSMode::eOff || setOptions(sl::ViewportHandle(0u), d->options) != sl::Result::eOk)
        return err = "DLSS does not take " + std::to_string(w) + "x" + std::to_string(h) + " to " + std::to_string(outW) + "x" + std::to_string(outH), nullptr;
    return d;
}

void unload() {
    if (!dll) return;
    shutdown();
    FreeLibrary(dll);
    dll = nullptr;
    ready = false;
}

}  // namespace qw::dlss
