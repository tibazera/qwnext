// r_fsr 2: AMD FidelityFX Super Resolution 2 (src/render/fsr2, AMD's own files). It adds up several frames, each drawn a
// fraction of a pixel aside, into a larger and smoother picture. The renderer brings colour, depth and motion.
#pragma once
#include <vulkan/vulkan.h>

#include <cstdint>
#include <memory>
#include <string>

namespace qw {

class Temporal {
public:
    struct Picture { VkImage img; VkImageView view; uint32_t w, h; VkFormat format; };
    struct Frame {
        Picture color, depth, motion;  // of the drawn size, readable by compute; motion: to the place in the last frame, in parts of the picture
        Picture opaque, blended;       // before and after the effects, to find what they cover; img null = there were none
        Picture reactive;              // then: R32_SFLOAT, VK_IMAGE_LAYOUT_GENERAL, filled here
        Picture out;                   // of the shown size, VK_IMAGE_LAYOUT_GENERAL
        float jitter[2];               // pixels
        float milliseconds, nearest, farthest, fovY;
        bool reset;                    // nothing in common with the last frame
    };
    static bool supported(VkPhysicalDevice pd);
    // nullptr and err if it cannot be.
    static std::unique_ptr<Temporal> create(VkPhysicalDevice pd, VkDevice dev, uint32_t w, uint32_t h, uint32_t outW, uint32_t outH, std::string& err);
    virtual ~Temporal() = default;  // the device must be idle
    virtual void nextJitter(float out[2]) = 0;
    virtual bool record(VkCommandBuffer cmd, const Frame& f) = 0;
    uint32_t w = 0, h = 0, outW = 0, outH = 0;
};

}  // namespace qw
