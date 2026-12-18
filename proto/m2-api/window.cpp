// M2-D1 Windows spike: SDL3 window/input, Vulkan 1.3 rendering and presentation.
#include <vulkan/vulkan.h>
#include <SDL3/SDL.h>
#include <SDL3/SDL_main.h>
#include <SDL3/SDL_vulkan.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <stdexcept>
#include <string>
#include <vector>

namespace {

void checkVk(VkResult result, const char* operation) {
    if (result != VK_SUCCESS)
        throw std::runtime_error(std::string(operation) + " returned " + std::to_string(result));
}

void checkSdl(bool success, const char* operation) {
    if (!success)
        throw std::runtime_error(std::string(operation) + ": " + SDL_GetError());
}

#define VK_CHECK(call) checkVk((call), #call)
#define SDL_CHECK(call) checkSdl((call), #call)

constexpr VkImageSubresourceRange colorRange{VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
constexpr auto colorStage = VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT;
constexpr auto colorWrite = VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT;
constexpr uint64_t waitNs = 25'000'000;

struct Report {
    unsigned recreates = 0;
    unsigned presented = 0;
    std::atomic<unsigned> messages{0};
    bool cleanupFailed = false;
};

VKAPI_ATTR VkBool32 VKAPI_CALL debugMessage(VkDebugUtilsMessageSeverityFlagBitsEXT,
    VkDebugUtilsMessageTypeFlagsEXT, const VkDebugUtilsMessengerCallbackDataEXT* data, void* user) {
    ++static_cast<Report*>(user)->messages;
    std::fprintf(stderr, "%s\n", data->pMessage);
    return VK_FALSE;
}

struct Frame {
    VkCommandBuffer commands{};
    VkSemaphore acquired{};
    VkFence fence{};
};

struct SwapImage {
    VkImage image{};
    VkImageView view{};
    VkSemaphore rendered{};
};

bool sameExtent(VkExtent2D a, VkExtent2D b) {
    return a.width == b.width && a.height == b.height;
}

void transition(VkCommandBuffer commands, VkImage image, VkImageLayout from, VkImageLayout to,
                VkPipelineStageFlags2 srcStage, VkAccessFlags2 srcAccess,
                VkPipelineStageFlags2 dstStage, VkAccessFlags2 dstAccess) {
    VkImageMemoryBarrier2 barrier{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER_2};
    barrier.srcStageMask = srcStage;
    barrier.srcAccessMask = srcAccess;
    barrier.dstStageMask = dstStage;
    barrier.dstAccessMask = dstAccess;
    barrier.oldLayout = from;
    barrier.newLayout = to;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image;
    barrier.subresourceRange = colorRange;
    VkDependencyInfo dependency{VK_STRUCTURE_TYPE_DEPENDENCY_INFO};
    dependency.imageMemoryBarrierCount = 1;
    dependency.pImageMemoryBarriers = &barrier;
    vkCmdPipelineBarrier2(commands, &dependency);
}

class WindowSpike {
public:
    explicit WindowSpike(Report& report) : report(report) {}
    WindowSpike(const WindowSpike&) = delete;
    WindowSpike& operator=(const WindowSpike&) = delete;
    ~WindowSpike();

    void init(bool validation);
    void run(bool selftest);

private:
    void createInstance(bool validation);
    void createDevice();
    void createFrames();
    void loadShader(VkShaderModule& module, const char* name) const;
    void createPipeline(VkFormat format);
    void destroySwapchain();
    bool recreateSwapchain(VkExtent2D pixels);
    void record(VkCommandBuffer commands, const SwapImage& image) const;
    void draw();

    Report& report;
    SDL_Window* window = nullptr;
    VkInstance instance{};
    VkDebugUtilsMessengerEXT messenger{};
    PFN_vkDestroyDebugUtilsMessengerEXT destroyMessenger = nullptr;
    VkSurfaceKHR surface{};
    VkPhysicalDevice physical{};
    VkDevice device{};
    uint32_t graphicsFamily = 0;
    uint32_t presentFamily = 0;
    VkQueue graphicsQueue{};
    VkQueue presentQueue{};
    VkCommandPool commandPool{};
    std::array<Frame, 2> frames{};
    size_t frameIndex = 0;
    VkShaderModule vertexShader{}, fragmentShader{};
    VkPipelineLayout pipelineLayout{};
    VkPipeline pipeline{};
    VkFormat pipelineFormat = VK_FORMAT_UNDEFINED;
    VkSwapchainKHR swapchain{};
    std::vector<SwapImage> images;
    VkExtent2D extent{};
    bool dirty = true;
};

WindowSpike::~WindowSpike() {
    if (device) {
        const VkResult idle = vkDeviceWaitIdle(device);
        if (idle != VK_SUCCESS) {
            std::fprintf(stderr, "Cleanup vkDeviceWaitIdle returned %d\n", idle);
            report.cleanupFailed = true;
        }
        destroySwapchain();
        vkDestroyCommandPool(device, commandPool, nullptr);
        for (const auto& frame : frames) {
            vkDestroySemaphore(device, frame.acquired, nullptr);
            vkDestroyFence(device, frame.fence, nullptr);
        }
        vkDestroyPipeline(device, pipeline, nullptr);
        vkDestroyPipelineLayout(device, pipelineLayout, nullptr);
        vkDestroyShaderModule(device, fragmentShader, nullptr);
        vkDestroyShaderModule(device, vertexShader, nullptr);
        vkDestroyDevice(device, nullptr);
    }
    if (surface) SDL_Vulkan_DestroySurface(instance, surface, nullptr);
    if (messenger) destroyMessenger(instance, messenger, nullptr);
    if (instance) vkDestroyInstance(instance, nullptr);
    if (window) SDL_DestroyWindow(window);
    SDL_Quit();
}

void WindowSpike::init(bool validation) {
    SDL_CHECK(SDL_Init(SDL_INIT_VIDEO));
    window = SDL_CreateWindow("QWNext Vulkan spike", 640, 480,
                             SDL_WINDOW_VULKAN | SDL_WINDOW_RESIZABLE);
    checkSdl(window != nullptr, "SDL_CreateWindow");
    createInstance(validation);
    SDL_CHECK(SDL_Vulkan_CreateSurface(window, instance, nullptr, &surface));
    createDevice();
    createFrames();
    loadShader(vertexShader, "tri.vert.spv");
    loadShader(fragmentShader, "tri.frag.spv");
    VkPipelineLayoutCreateInfo layout{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
    VK_CHECK(vkCreatePipelineLayout(device, &layout, nullptr, &pipelineLayout));
}

void WindowSpike::createInstance(bool validation) {
    Uint32 count = 0;
    const char* const* sdlExtensions = SDL_Vulkan_GetInstanceExtensions(&count);
    checkSdl(sdlExtensions != nullptr, "SDL_Vulkan_GetInstanceExtensions");
    std::vector<const char*> extensions(sdlExtensions, sdlExtensions + count);

    VkDebugUtilsMessengerCreateInfoEXT debug{VK_STRUCTURE_TYPE_DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT};
    debug.messageSeverity = VK_DEBUG_UTILS_MESSAGE_SEVERITY_WARNING_BIT_EXT |
                            VK_DEBUG_UTILS_MESSAGE_SEVERITY_ERROR_BIT_EXT;
    debug.messageType = VK_DEBUG_UTILS_MESSAGE_TYPE_GENERAL_BIT_EXT |
                        VK_DEBUG_UTILS_MESSAGE_TYPE_VALIDATION_BIT_EXT |
                        VK_DEBUG_UTILS_MESSAGE_TYPE_PERFORMANCE_BIT_EXT;
    debug.pfnUserCallback = debugMessage;
    debug.pUserData = &report;

    const VkValidationFeatureEnableEXT sync = VK_VALIDATION_FEATURE_ENABLE_SYNCHRONIZATION_VALIDATION_EXT;
    VkValidationFeaturesEXT features{VK_STRUCTURE_TYPE_VALIDATION_FEATURES_EXT};
    features.pNext = &debug;
    features.enabledValidationFeatureCount = 1;
    features.pEnabledValidationFeatures = &sync;

    VkApplicationInfo app{VK_STRUCTURE_TYPE_APPLICATION_INFO};
    app.pApplicationName = "QWNext window spike";
    app.apiVersion = VK_API_VERSION_1_3;
    VkInstanceCreateInfo info{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    info.pApplicationInfo = &app;
    const char* layer = "VK_LAYER_KHRONOS_validation";
    if (validation) {
        extensions.push_back(VK_EXT_DEBUG_UTILS_EXTENSION_NAME);
        extensions.push_back(VK_EXT_VALIDATION_FEATURES_EXTENSION_NAME);
        info.enabledLayerCount = 1;
        info.ppEnabledLayerNames = &layer;
        info.pNext = &features;
    }
    info.enabledExtensionCount = static_cast<uint32_t>(extensions.size());
    info.ppEnabledExtensionNames = extensions.data();
    VK_CHECK(vkCreateInstance(&info, nullptr, &instance));

    if (validation) {
        auto createMessenger = reinterpret_cast<PFN_vkCreateDebugUtilsMessengerEXT>(
            vkGetInstanceProcAddr(instance, "vkCreateDebugUtilsMessengerEXT"));
        destroyMessenger = reinterpret_cast<PFN_vkDestroyDebugUtilsMessengerEXT>(
            vkGetInstanceProcAddr(instance, "vkDestroyDebugUtilsMessengerEXT"));
        if (!createMessenger || !destroyMessenger) throw std::runtime_error("Debug utils unavailable");
        VK_CHECK(createMessenger(instance, &debug, nullptr, &messenger));
    }
}

void WindowSpike::createDevice() {
    uint32_t count = 0;
    VK_CHECK(vkEnumeratePhysicalDevices(instance, &count, nullptr));
    std::vector<VkPhysicalDevice> devices(count);
    VK_CHECK(vkEnumeratePhysicalDevices(instance, &count, devices.data()));
    devices.resize(count);
    const char* swapchainExtension = VK_KHR_SWAPCHAIN_EXTENSION_NAME;
    for (auto candidate : devices) {
        VkPhysicalDeviceProperties properties;
        vkGetPhysicalDeviceProperties(candidate, &properties);
        if (properties.apiVersion < VK_API_VERSION_1_3) continue;

        VkPhysicalDeviceVulkan13Features features{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES};
        VkPhysicalDeviceFeatures2 available{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
        available.pNext = &features;
        vkGetPhysicalDeviceFeatures2(candidate, &available);
        if (!features.dynamicRendering || !features.synchronization2) continue;

        uint32_t extensionCount = 0;
        VK_CHECK(vkEnumerateDeviceExtensionProperties(candidate, nullptr, &extensionCount, nullptr));
        std::vector<VkExtensionProperties> extensions(extensionCount);
        VK_CHECK(vkEnumerateDeviceExtensionProperties(candidate, nullptr, &extensionCount, extensions.data()));
        extensions.resize(extensionCount);
        const auto supportsSwapchain = [&](const auto& extension) {
            return std::strcmp(extension.extensionName, swapchainExtension) == 0;
        };
        if (std::none_of(extensions.begin(), extensions.end(), supportsSwapchain)) continue;

        uint32_t familyCount = 0;
        vkGetPhysicalDeviceQueueFamilyProperties(candidate, &familyCount, nullptr);
        std::vector<VkQueueFamilyProperties> families(familyCount);
        vkGetPhysicalDeviceQueueFamilyProperties(candidate, &familyCount, families.data());
        graphicsFamily = presentFamily = UINT32_MAX;
        for (uint32_t i = 0; i < familyCount; ++i) {
            const bool graphics = (families[i].queueFlags & VK_QUEUE_GRAPHICS_BIT) != 0;
            VkBool32 present = VK_FALSE;
            VK_CHECK(vkGetPhysicalDeviceSurfaceSupportKHR(candidate, i, surface, &present));
            if (graphics && present) {
                graphicsFamily = presentFamily = i;
                break;
            }
            if (graphics && graphicsFamily == UINT32_MAX) graphicsFamily = i;
            if (present && presentFamily == UINT32_MAX) presentFamily = i;
        }
        if (graphicsFamily != UINT32_MAX && presentFamily != UINT32_MAX) {
            physical = candidate;
            break;
        }
    }
    if (!physical) throw std::runtime_error("No Vulkan 1.3 device with dynamic rendering, sync2 and window presentation");

    const float priority = 1;
    VkDeviceQueueCreateInfo queues[2]{};
    const uint32_t families[]{graphicsFamily, presentFamily};
    for (size_t i = 0; i < 2; ++i) {
        queues[i].sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO;
        queues[i].queueFamilyIndex = families[i];
        queues[i].queueCount = 1;
        queues[i].pQueuePriorities = &priority;
    }
    VkPhysicalDeviceVulkan13Features features{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES};
    features.dynamicRendering = VK_TRUE;
    features.synchronization2 = VK_TRUE;
    VkDeviceCreateInfo info{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
    info.pNext = &features;
    info.queueCreateInfoCount = graphicsFamily == presentFamily ? 1 : 2;
    info.pQueueCreateInfos = queues;
    info.enabledExtensionCount = 1;
    info.ppEnabledExtensionNames = &swapchainExtension;
    VK_CHECK(vkCreateDevice(physical, &info, nullptr, &device));
    vkGetDeviceQueue(device, graphicsFamily, 0, &graphicsQueue);
    vkGetDeviceQueue(device, presentFamily, 0, &presentQueue);
}

void WindowSpike::createFrames() {
    VkCommandPoolCreateInfo pool{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
    pool.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
    pool.queueFamilyIndex = graphicsFamily;
    VK_CHECK(vkCreateCommandPool(device, &pool, nullptr, &commandPool));

    VkCommandBufferAllocateInfo commands{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
    commands.commandPool = commandPool;
    commands.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    commands.commandBufferCount = 1;
    VkSemaphoreCreateInfo semaphore{VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
    VkFenceCreateInfo fence{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
    fence.flags = VK_FENCE_CREATE_SIGNALED_BIT;
    for (auto& frame : frames) {
        VK_CHECK(vkAllocateCommandBuffers(device, &commands, &frame.commands));
        VK_CHECK(vkCreateSemaphore(device, &semaphore, nullptr, &frame.acquired));
        VK_CHECK(vkCreateFence(device, &fence, nullptr, &frame.fence));
    }
}

void WindowSpike::loadShader(VkShaderModule& module, const char* name) const {
    const char* base = SDL_GetBasePath();
    checkSdl(base != nullptr, "SDL_GetBasePath");
    const std::string path = std::string(base) + name;
    std::ifstream file(path, std::ios::binary | std::ios::ate);
    const auto bytes = static_cast<std::streamoff>(file.tellg());
    if (bytes <= 0 || bytes % sizeof(uint32_t) != 0)
        throw std::runtime_error("Cannot load SPIR-V from " + path);
    std::vector<uint32_t> code(static_cast<size_t>(bytes) / sizeof(uint32_t));
    file.seekg(0);
    if (!file.read(reinterpret_cast<char*>(code.data()), bytes))
        throw std::runtime_error("Cannot read SPIR-V from " + path);
    VkShaderModuleCreateInfo info{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO};
    info.codeSize = static_cast<size_t>(bytes);
    info.pCode = code.data();
    VK_CHECK(vkCreateShaderModule(device, &info, nullptr, &module));
}

void WindowSpike::createPipeline(VkFormat format) {
    vkDestroyPipeline(device, pipeline, nullptr);
    pipeline = VK_NULL_HANDLE;
    VkPipelineShaderStageCreateInfo stages[]{
        {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, nullptr, 0,
         VK_SHADER_STAGE_VERTEX_BIT, vertexShader, "main", nullptr},
        {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, nullptr, 0,
         VK_SHADER_STAGE_FRAGMENT_BIT, fragmentShader, "main", nullptr}
    };
    VkPipelineVertexInputStateCreateInfo vertices{VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
    VkPipelineInputAssemblyStateCreateInfo assembly{VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO};
    assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
    VkPipelineViewportStateCreateInfo viewport{VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO};
    viewport.viewportCount = viewport.scissorCount = 1;
    const VkDynamicState states[]{VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
    VkPipelineDynamicStateCreateInfo dynamic{VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO};
    dynamic.dynamicStateCount = 2;
    dynamic.pDynamicStates = states;
    VkPipelineRasterizationStateCreateInfo raster{VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO};
    raster.polygonMode = VK_POLYGON_MODE_FILL;
    raster.cullMode = VK_CULL_MODE_NONE;
    raster.lineWidth = 1;
    VkPipelineMultisampleStateCreateInfo samples{VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO};
    samples.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
    VkPipelineColorBlendAttachmentState attachment{};
    attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT |
                                VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
    VkPipelineColorBlendStateCreateInfo blend{VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO};
    blend.attachmentCount = 1;
    blend.pAttachments = &attachment;
    VkPipelineRenderingCreateInfo rendering{VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO};
    rendering.colorAttachmentCount = 1;
    rendering.pColorAttachmentFormats = &format;
    VkGraphicsPipelineCreateInfo info{VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO};
    info.pNext = &rendering;
    info.stageCount = 2;
    info.pStages = stages;
    info.pVertexInputState = &vertices;
    info.pInputAssemblyState = &assembly;
    info.pViewportState = &viewport;
    info.pRasterizationState = &raster;
    info.pMultisampleState = &samples;
    info.pColorBlendState = &blend;
    info.pDynamicState = &dynamic;
    info.layout = pipelineLayout;
    VK_CHECK(vkCreateGraphicsPipelines(device, VK_NULL_HANDLE, 1, &info, nullptr, &pipeline));
    pipelineFormat = format;
}

void WindowSpike::destroySwapchain() {
    for (const auto& image : images) {
        vkDestroyImageView(device, image.view, nullptr);
        vkDestroySemaphore(device, image.rendered, nullptr);
    }
    images.clear();
    vkDestroySwapchainKHR(device, swapchain, nullptr);
    swapchain = VK_NULL_HANDLE;
}

bool WindowSpike::recreateSwapchain(VkExtent2D pixels) {
    VkSurfaceCapabilitiesKHR caps;
    VK_CHECK(vkGetPhysicalDeviceSurfaceCapabilitiesKHR(physical, surface, &caps));
    VkExtent2D size = caps.currentExtent;
    if (size.width == UINT32_MAX) {
        size.width = std::clamp(pixels.width, caps.minImageExtent.width, caps.maxImageExtent.width);
        size.height = std::clamp(pixels.height, caps.minImageExtent.height, caps.maxImageExtent.height);
    }
    if (!size.width || !size.height) return false;
    if (!(caps.supportedUsageFlags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT))
        throw std::runtime_error("Surface does not support color attachments");

    uint32_t count = 0;
    VK_CHECK(vkGetPhysicalDeviceSurfaceFormatsKHR(physical, surface, &count, nullptr));
    std::vector<VkSurfaceFormatKHR> formats(count);
    VK_CHECK(vkGetPhysicalDeviceSurfaceFormatsKHR(physical, surface, &count, formats.data()));
    formats.resize(count);
    if (formats.empty()) throw std::runtime_error("Surface has no formats");
    const auto preferred = std::find_if(formats.begin(), formats.end(), [](const auto& format) {
        return format.format == VK_FORMAT_B8G8R8A8_UNORM &&
               format.colorSpace == VK_COLOR_SPACE_SRGB_NONLINEAR_KHR;
    });
    auto format = preferred == formats.end() ? formats.front() : *preferred;
    if (format.format == VK_FORMAT_UNDEFINED) format.format = VK_FORMAT_B8G8R8A8_UNORM;

    static constexpr VkCompositeAlphaFlagBitsKHR alphaModes[]{
        VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR, VK_COMPOSITE_ALPHA_PRE_MULTIPLIED_BIT_KHR,
        VK_COMPOSITE_ALPHA_POST_MULTIPLIED_BIT_KHR, VK_COMPOSITE_ALPHA_INHERIT_BIT_KHR
    };
    const auto alpha = std::find_if(std::begin(alphaModes), std::end(alphaModes), [&](auto mode) {
        return (caps.supportedCompositeAlpha & mode) != 0;
    });
    if (alpha == std::end(alphaModes)) throw std::runtime_error("Surface has no composite alpha mode");

    // Wait for both queues before freeing the previous generation's presentation resources.
    if (swapchain) {
        VK_CHECK(vkDeviceWaitIdle(device));
        destroySwapchain();
    }
    VkSwapchainCreateInfoKHR info{VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR};
    info.surface = surface;
    info.minImageCount = caps.minImageCount + 1;
    if (caps.maxImageCount) info.minImageCount = std::min(info.minImageCount, caps.maxImageCount);
    info.imageFormat = format.format;
    info.imageColorSpace = format.colorSpace;
    info.imageExtent = size;
    info.imageArrayLayers = 1;
    info.imageUsage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;
    info.imageSharingMode = VK_SHARING_MODE_EXCLUSIVE;
    const uint32_t families[]{graphicsFamily, presentFamily};
    if (graphicsFamily != presentFamily) {
        info.imageSharingMode = VK_SHARING_MODE_CONCURRENT;
        info.queueFamilyIndexCount = 2;
        info.pQueueFamilyIndices = families;
    }
    info.preTransform = caps.currentTransform;
    info.compositeAlpha = *alpha;
    info.presentMode = VK_PRESENT_MODE_FIFO_KHR;
    info.clipped = VK_TRUE;
    const VkResult result = vkCreateSwapchainKHR(device, &info, nullptr, &swapchain);
    if (result == VK_ERROR_OUT_OF_DATE_KHR) return false;
    checkVk(result, "vkCreateSwapchainKHR");

    VK_CHECK(vkGetSwapchainImagesKHR(device, swapchain, &count, nullptr));
    std::vector<VkImage> handles(count);
    VK_CHECK(vkGetSwapchainImagesKHR(device, swapchain, &count, handles.data()));
    images.resize(count);
    VkSemaphoreCreateInfo semaphore{VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO};
    for (uint32_t i = 0; i < count; ++i) {
        auto& image = images[i];
        image.image = handles[i];
        VkImageViewCreateInfo view{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO};
        view.image = image.image;
        view.viewType = VK_IMAGE_VIEW_TYPE_2D;
        view.format = format.format;
        view.subresourceRange = colorRange;
        VK_CHECK(vkCreateImageView(device, &view, nullptr, &image.view));
        VK_CHECK(vkCreateSemaphore(device, &semaphore, nullptr, &image.rendered));
    }
    if (pipeline) ++report.recreates;
    if (pipelineFormat != format.format) createPipeline(format.format);
    extent = size;
    dirty = false;
    return true;
}

void WindowSpike::record(VkCommandBuffer commands, const SwapImage& image) const {
    VK_CHECK(vkResetCommandBuffer(commands, 0));
    VkCommandBufferBeginInfo begin{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    begin.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
    VK_CHECK(vkBeginCommandBuffer(commands, &begin));

    // Discard the old pixels. Using the acquire wait's stage also orders the layout transition.
    constexpr auto colorLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    transition(commands, image.image, VK_IMAGE_LAYOUT_UNDEFINED, colorLayout,
               colorStage, 0, colorStage, colorWrite);

    VkRenderingAttachmentInfo attachment{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
    attachment.imageView = image.view;
    attachment.imageLayout = colorLayout;
    attachment.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
    attachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    attachment.clearValue.color = {{0.1f, 0.1f, 0.1f, 1}};
    const VkRect2D scissor{{0, 0}, extent};
    const VkViewport viewport{0, 0, static_cast<float>(extent.width), static_cast<float>(extent.height), 0, 1};
    VkRenderingInfo rendering{VK_STRUCTURE_TYPE_RENDERING_INFO};
    rendering.renderArea = scissor;
    rendering.layerCount = 1;
    rendering.colorAttachmentCount = 1;
    rendering.pColorAttachments = &attachment;
    vkCmdBeginRendering(commands, &rendering);
    vkCmdBindPipeline(commands, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
    vkCmdSetViewport(commands, 0, 1, &viewport);
    vkCmdSetScissor(commands, 0, 1, &scissor);
    vkCmdDraw(commands, 3, 1, 0, 0);
    vkCmdEndRendering(commands);

    transition(commands, image.image, colorLayout, VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
               colorStage, colorWrite, VK_PIPELINE_STAGE_2_NONE, 0);
    VK_CHECK(vkEndCommandBuffer(commands));
}

void WindowSpike::draw() {
    auto& frame = frames[frameIndex];
    const VkResult waited = vkWaitForFences(device, 1, &frame.fence, VK_TRUE, waitNs);
    if (waited == VK_TIMEOUT) return;
    checkVk(waited, "vkWaitForFences");

    uint32_t index = 0;
    const VkResult acquire = vkAcquireNextImageKHR(device, swapchain, waitNs, frame.acquired, VK_NULL_HANDLE, &index);
    if (acquire == VK_TIMEOUT || acquire == VK_NOT_READY) return;
    if (acquire == VK_ERROR_OUT_OF_DATE_KHR) {
        dirty = true;
        return;
    }
    if (acquire == VK_SUBOPTIMAL_KHR) dirty = true;
    else checkVk(acquire, "vkAcquireNextImageKHR");

    const auto& image = images[index];
    record(frame.commands, image);
    VkSemaphoreSubmitInfo wait{VK_STRUCTURE_TYPE_SEMAPHORE_SUBMIT_INFO};
    wait.semaphore = frame.acquired;
    wait.stageMask = colorStage;
    // Reacquiring this image orders reuse of its previous present wait semaphore.
    VkSemaphoreSubmitInfo signal{VK_STRUCTURE_TYPE_SEMAPHORE_SUBMIT_INFO};
    signal.semaphore = image.rendered;
    signal.stageMask = VK_PIPELINE_STAGE_2_ALL_COMMANDS_BIT;
    VkCommandBufferSubmitInfo command{VK_STRUCTURE_TYPE_COMMAND_BUFFER_SUBMIT_INFO};
    command.commandBuffer = frame.commands;
    VkSubmitInfo2 submit{VK_STRUCTURE_TYPE_SUBMIT_INFO_2};
    submit.waitSemaphoreInfoCount = submit.signalSemaphoreInfoCount = submit.commandBufferInfoCount = 1;
    submit.pWaitSemaphoreInfos = &wait;
    submit.pSignalSemaphoreInfos = &signal;
    submit.pCommandBufferInfos = &command;
    VK_CHECK(vkResetFences(device, 1, &frame.fence));
    VK_CHECK(vkQueueSubmit2(graphicsQueue, 1, &submit, frame.fence));
    frameIndex = (frameIndex + 1) % frames.size();

    VkPresentInfoKHR present{VK_STRUCTURE_TYPE_PRESENT_INFO_KHR};
    present.waitSemaphoreCount = present.swapchainCount = 1;
    present.pWaitSemaphores = &image.rendered;
    present.pSwapchains = &swapchain;
    present.pImageIndices = &index;
    const VkResult result = vkQueuePresentKHR(presentQueue, &present);
    if (result == VK_ERROR_OUT_OF_DATE_KHR || result == VK_SUBOPTIMAL_KHR) dirty = true;
    else checkVk(result, "vkQueuePresentKHR");
    if (result != VK_ERROR_OUT_OF_DATE_KHR) ++report.presented;
}

void WindowSpike::run(bool selftest) {
    constexpr unsigned target = 120;
    const auto windowId = SDL_GetWindowID(window);
    checkSdl(windowId != 0, "SDL_GetWindowID");
    const Uint64 deadline = SDL_GetTicks() + 8'000;
    bool minimized = false;
    bool resizeRequested = false, resized = false;
    bool minimizeRequested = false, restoreRequested = false, restored = false;
    unsigned recreatesBeforeResize = 0, framesBeforeRestore = 0;
    VkExtent2D originalExtent{};
    Uint64 restoreAt = 0;

    for (;;) {
        SDL_Event event;
        while (SDL_PollEvent(&event)) {
            if (event.type == SDL_EVENT_QUIT ||
                (event.type == SDL_EVENT_WINDOW_CLOSE_REQUESTED && event.window.windowID == windowId) ||
                (event.type == SDL_EVENT_KEY_DOWN && event.key.windowID == windowId && event.key.key == SDLK_ESCAPE)) {
                if (selftest) throw std::runtime_error("Window closed before self-test completed");
                return;
            }
            if (event.type < SDL_EVENT_WINDOW_FIRST || event.type > SDL_EVENT_WINDOW_LAST ||
                event.window.windowID != windowId) continue;
            switch (event.type) {
            case SDL_EVENT_WINDOW_RESIZED:
            case SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED:
                dirty = true;
                break;
            case SDL_EVENT_WINDOW_MINIMIZED:
                minimized = true;
                dirty = true;
                break;
            case SDL_EVENT_WINDOW_RESTORED:
            case SDL_EVENT_WINDOW_MAXIMIZED:
                minimized = false;
                dirty = true;
                break;
            }
        }
        const Uint64 now = SDL_GetTicks();
        if (selftest && now >= deadline)
            throw std::runtime_error("Self-test timed out waiting for resize, minimize/restore, or presentation");

        int width = 0, height = 0;
        SDL_CHECK(SDL_GetWindowSizeInPixels(window, &width, &height));
        const bool suspended = minimized || (SDL_GetWindowFlags(window) & SDL_WINDOW_MINIMIZED);
        if (suspended || width <= 0 || height <= 0) {
            dirty = true;
            if (selftest && minimizeRequested && suspended && !restoreRequested) {
                if (!restoreAt) restoreAt = now + 120;
                if (now >= restoreAt) {
                    framesBeforeRestore = report.presented;
                    SDL_CHECK(SDL_RestoreWindow(window));
                    restoreRequested = true;
                }
            }
            SDL_Delay(10);
            continue;
        }

        const VkExtent2D pixels{static_cast<uint32_t>(width), static_cast<uint32_t>(height)};
        if (dirty && !recreateSwapchain(pixels)) {
            SDL_Delay(10);
            continue;
        }
        draw();
        if (!selftest) continue;

        if (!resizeRequested && report.presented >= 35) {
            originalExtent = extent;
            recreatesBeforeResize = report.recreates;
            SDL_CHECK(SDL_SetWindowSize(window, 800, 540));
            resizeRequested = true;
        }
        if (resizeRequested && report.recreates > recreatesBeforeResize && !sameExtent(extent, originalExtent))
            resized = true;
        if (resized && !minimizeRequested && report.presented >= 65) {
            SDL_CHECK(SDL_MinimizeWindow(window));
            minimizeRequested = true;
        }
        if (restoreRequested && report.presented > framesBeforeRestore) restored = true;
        if (restored && report.presented >= target && report.presented - framesBeforeRestore >= 30) return;
    }
}

} // namespace

int main(int argc, char** argv) {
    const bool selftest = argc == 2 && std::strcmp(argv[1], "--selftest") == 0;
    if (argc != 1 && !selftest) {
        std::fprintf(stderr, "Usage: window [--selftest]\n");
        return 1;
    }
    const char* env = std::getenv("QWNEXT_VALIDATION");
    const bool validation = env && std::strcmp(env, "1") == 0;
    Report report;
    int status = 0;
    try {
        WindowSpike spike(report);
        spike.init(validation);
        spike.run(selftest);
    } catch (const std::exception& error) {
        std::fprintf(stderr, "Window spike failed: %s\n", error.what());
        status = 1;
    }

    const unsigned messages = report.messages.load();
    if (selftest) {
        std::printf("Swapchain recreates: %u\nFrames presented: %u\nValidation messages: %u\n",
                    report.recreates, report.presented, messages);
    }
    return status || report.cleanupFailed || messages ? 1 : 0;
}
