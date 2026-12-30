#include "render/temporal.h"

#include <cstring>
#include <map>
#include <set>
#include <vector>

#include "render/fsr2/port.h"
#include "render/fsr2/ffx_fsr2.h"
#include "render/fsr2/vk/ffx_fsr2_vk.h"
#include "render/fsr2/vk/shaders/ffx_fsr2_shaders_vk.h"

#include "fsr2_accumulate.h"
#include "fsr2_autogen_reactive.h"
#include "fsr2_compute_luminance_pyramid.h"
#include "fsr2_depth_clip.h"
#include "fsr2_lock.h"
#include "fsr2_rcas.h"
#include "fsr2_reconstruct_previous_depth.h"
#include "fsr2_tcr_autogen.h"

namespace {

// AMD's build makes every variant of each shader with a tool for Windows only, and a list of what each one binds. We build
// one variant with glslang (LDR colour, plain depth, motion of the drawn size) and read the list from the SPIR-V itself.
struct Blob {
    std::vector<std::string> names[3];  // storage images, sampled images, uniform buffers
    std::vector<const char*> ptr[3];
    std::vector<uint32_t> at[3];
    Fsr2ShaderBlobVK out{};
    Blob(const uint32_t* code, size_t bytes) {
        std::map<uint32_t, std::string> name;
        std::map<uint32_t, uint32_t> binding, pointee;
        std::map<uint32_t, int> kind;
        const size_t n = bytes / 4;
        std::set<uint32_t> used;  // glslang keeps what a file declares; AMD's lists only have what the shader reads or writes
        for (size_t i = 5; i < n && code[i] >> 16; i += code[i] >> 16)
            if (const uint32_t op = code[i] & 0xffff; op == 60 || op == 61 || op == 65) used.insert(code[i + 3]);  // OpImageTexelPointer, OpLoad, OpAccessChain
        for (size_t i = 5; i < n && code[i] >> 16;) {
            const uint32_t op = code[i] & 0xffff, len = code[i] >> 16;
            const uint32_t* a = code + i + 1;
            if (op == 5) name[a[0]] = reinterpret_cast<const char*>(a + 1);                  // OpName
            else if (op == 71 && a[1] == 33) binding[a[0]] = a[2];                           // OpDecorate Binding
            else if (op == 25) kind[a[0]] = a[6] == 2 ? 0 : 1;                               // OpTypeImage: storage or sampled
            else if (op == 30) kind[a[0]] = 2;                                               // OpTypeStruct
            else if (op == 32) pointee[a[0]] = a[2];                                         // OpTypePointer
            else if (op == 59 && binding.count(a[1]) && used.count(a[1])) {                                      // OpVariable
                if (const auto k = kind.find(pointee[a[0]]); k != kind.end()) {
                    names[k->second].push_back(name[a[1]]);
                    at[k->second].push_back(binding[a[1]]);
                }
            }
            i += len;
        }
        for (int k = 0; k < 3; k++)
            for (const std::string& s : names[k]) ptr[k].push_back(s.c_str());
        out = {reinterpret_cast<const uint8_t*>(code), static_cast<uint32_t>(bytes),
               static_cast<uint32_t>(at[0].size()), static_cast<uint32_t>(at[1].size()), static_cast<uint32_t>(at[2].size()),
               ptr[0].data(), at[0].data(), ptr[1].data(), at[1].data(), ptr[2].data(), at[2].data()};
    }
    Blob(const Blob&) = delete;
};

}  // namespace

extern "C" Fsr2ShaderBlobVK fsr2GetPermutationBlobByIndexVK(FfxFsr2Pass pass, uint32_t) {
    static const Blob clip(fsr2_depth_clip, sizeof fsr2_depth_clip), previous(fsr2_reconstruct_previous_depth, sizeof fsr2_reconstruct_previous_depth),
        lock(fsr2_lock, sizeof fsr2_lock), accumulate(fsr2_accumulate, sizeof fsr2_accumulate), rcas(fsr2_rcas, sizeof fsr2_rcas),
        pyramid(fsr2_compute_luminance_pyramid, sizeof fsr2_compute_luminance_pyramid), reactive(fsr2_autogen_reactive, sizeof fsr2_autogen_reactive),
        composition(fsr2_tcr_autogen, sizeof fsr2_tcr_autogen);
    switch (pass) {
        case FFX_FSR2_PASS_DEPTH_CLIP: return clip.out;
        case FFX_FSR2_PASS_RECONSTRUCT_PREVIOUS_DEPTH: return previous.out;
        case FFX_FSR2_PASS_LOCK: return lock.out;
        case FFX_FSR2_PASS_ACCUMULATE:
        case FFX_FSR2_PASS_ACCUMULATE_SHARPEN: return accumulate.out;  // the renderer sharpens
        case FFX_FSR2_PASS_RCAS: return rcas.out;
        case FFX_FSR2_PASS_COMPUTE_LUMINANCE_PYRAMID: return pyramid.out;
        case FFX_FSR2_PASS_GENERATE_REACTIVE: return reactive.out;
        case FFX_FSR2_PASS_TCR_AUTOGENERATE: return composition.out;
        default: return {};
    }
}

namespace qw {
namespace {

class Fsr2 final : public Temporal {
public:
    ~Fsr2() override {
        if (made_) ffxFsr2ContextDestroy(&ctx_);
    }
    bool make(VkPhysicalDevice pd, VkDevice dev, std::string& err) {
        scratch_.resize(ffxFsr2GetScratchMemorySizeVK(pd));
        FfxFsr2ContextDescription d{};
        FfxErrorCode e = ffxFsr2GetInterfaceVK(&d.callbacks, scratch_.data(), scratch_.size(), pd, vkGetDeviceProcAddr);
        if (e == FFX_OK) {
            d.device = ffxGetDeviceVK(dev);
            d.maxRenderSize = {w, h};
            d.displaySize = {outW, outH};
            e = ffxFsr2ContextCreate(&ctx_, &d);
        }
        if (e != FFX_OK) { err = "FSR 2 could not start (error " + std::to_string(static_cast<uint32_t>(e)) + ")"; return false; }
        return made_ = true;
    }
    void nextJitter(float out[2]) override {
        ffxFsr2GetJitterOffset(&out[0], &out[1], static_cast<int32_t>(index_++), ffxFsr2GetJitterPhaseCount(static_cast<int32_t>(w), static_cast<int32_t>(outW)));
    }
    bool record(VkCommandBuffer cmd, const Frame& f) override {
        const auto res = [&](const Picture& p, FfxResourceStates s) { return ffxGetTextureResourceVK(&ctx_, p.img, p.view, p.w, p.h, p.format, nullptr, s); };
        FfxFsr2DispatchDescription d{};
        if (f.opaque.img) {  // the values of AMD's own sample
            FfxFsr2GenerateReactiveDescription g{};
            g.commandList = ffxGetCommandListVK(cmd);
            g.colorOpaqueOnly = res(f.opaque, FFX_RESOURCE_STATE_COMPUTE_READ);
            g.colorPreUpscale = res(f.blended, FFX_RESOURCE_STATE_COMPUTE_READ);
            g.outReactive = res(f.reactive, FFX_RESOURCE_STATE_UNORDERED_ACCESS);
            g.renderSize = {w, h};
            g.scale = 1;
            g.cutoffThreshold = 0.2f;
            g.binaryValue = 0.9f;
            g.flags = FFX_FSR2_AUTOREACTIVEFLAGS_APPLY_THRESHOLD | FFX_FSR2_AUTOREACTIVEFLAGS_USE_COMPONENTS_MAX |
                      (f.opaque.format == VK_FORMAT_R16G16B16A16_SFLOAT ? FFX_FSR2_AUTOREACTIVEFLAGS_APPLY_TONEMAP : 0);
            if (ffxFsr2ContextGenerateReactiveMask(&ctx_, &g) != FFX_OK) return false;
            d.reactive = res(f.reactive, FFX_RESOURCE_STATE_UNORDERED_ACCESS);
        }
        d.commandList = ffxGetCommandListVK(cmd);
        d.color = res(f.color, FFX_RESOURCE_STATE_COMPUTE_READ);
        d.depth = res(f.depth, FFX_RESOURCE_STATE_COMPUTE_READ);
        d.motionVectors = res(f.motion, FFX_RESOURCE_STATE_COMPUTE_READ);
        d.output = res(f.out, FFX_RESOURCE_STATE_UNORDERED_ACCESS);
        d.jitterOffset = {f.jitter[0], f.jitter[1]};
        d.motionVectorScale = {static_cast<float>(w), static_cast<float>(h)};
        d.renderSize = {w, h};
        d.frameTimeDelta = f.milliseconds;
        d.preExposure = 1;
        d.reset = f.reset;
        d.cameraNear = f.nearest;
        d.cameraFar = f.farthest;
        d.cameraFovAngleVertical = f.fovY;
        d.viewSpaceToMetersFactor = 0.03f;
        return ffxFsr2ContextDispatch(&ctx_, &d) == FFX_OK;
    }
private:
    FfxFsr2Context ctx_{};
    std::vector<uint8_t> scratch_;
    uint32_t index_ = 0;
    bool made_ = false;
};

}  // namespace

bool Temporal::supported(VkPhysicalDevice pd) {
    VkPhysicalDeviceVulkan11Properties p11{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_PROPERTIES};
    VkPhysicalDeviceProperties2 p{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2};
    p.pNext = &p11;
    vkGetPhysicalDeviceProperties2(pd, &p);
    return (p11.subgroupSupportedOperations & VK_SUBGROUP_FEATURE_QUAD_BIT) && (p11.subgroupSupportedStages & VK_SHADER_STAGE_COMPUTE_BIT);
}

std::unique_ptr<Temporal> Temporal::create(VkPhysicalDevice pd, VkDevice dev, uint32_t w, uint32_t h, uint32_t outW, uint32_t outH, std::string& err) {
    auto t = std::make_unique<Fsr2>();
    t->w = w, t->h = h, t->outW = outW, t->outH = outH;
    if (!t->make(pd, dev, err)) return nullptr;
    return t;
}

}  // namespace qw
