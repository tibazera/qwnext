// r_fsr 3: NVIDIA DLSS, through NVIDIA's Streamline. Optional: built only with -DQWNEXT_STREAMLINE=<SDK folder>, for Windows, and
// its closed libraries stay out of this repository: they are looked for in the folder "dlss" beside the program.
// The order NVIDIA asks for: load, instance, needs, device, attach, create; unload before the device goes.
#pragma once
#include "render/temporal.h"

#include <vector>

namespace qw::dlss {

struct Needs {
    std::vector<const char*> extensions;
    VkPhysicalDeviceVulkan12Features f12;
    VkPhysicalDeviceVulkan13Features f13;
    uint32_t queues;  // beside ours, in the same family
};
bool load(std::vector<const char*>& instanceExtensions);  // false: not there; adds what it wants
bool supports(VkPhysicalDevice pd, Needs& needs);
bool attach(VkInstance instance, VkPhysicalDevice pd, VkDevice dev, uint32_t family);
PFN_vkVoidFunction hooked(VkDevice dev, const char* name);  // Streamline's own version of a function of the swapchain
std::unique_ptr<Temporal> create(uint32_t w, uint32_t h, uint32_t outW, uint32_t outH, std::string& err);
void unload();

}  // namespace qw::dlss
