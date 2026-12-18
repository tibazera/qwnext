// QWNext Vulkan 1.3 offscreen rendering spike.
#include <vulkan/vulkan.h>

#include <array>
#include <atomic>
#include <cstddef>
#include <cstring>
#include <stdexcept>
#include <string>

#include "common.h"

namespace {
constexpr uint32_t width = 256, height = 256;
constexpr uint32_t texSide = 8, texBytes = texSide * texSide * 4;
constexpr uint32_t frameSlots = 2, frameCount = 3;
constexpr VkFormat rgba = VK_FORMAT_R8G8B8A8_UNORM;
constexpr VkFormat depthFormat = VK_FORMAT_D32_SFLOAT;
constexpr VkRect2D area{{0, 0}, {width, height}};

#define VK_CHECK(call) check((call), #call)
void check(VkResult result, const char* operation) {
    if (result != VK_SUCCESS) {
        throw std::runtime_error(std::string(operation) + " returned " + std::to_string(result));
    }
}

struct Diagnostics {
    std::atomic<unsigned> warnings{0};
    bool cleanupFailed = false;
};

VKAPI_ATTR VkBool32 VKAPI_CALL onDebugMessage(
    VkDebugUtilsMessageSeverityFlagBitsEXT, VkDebugUtilsMessageTypeFlagsEXT type,
    const VkDebugUtilsMessengerCallbackDataEXT* message, void* user) {
    // The loader reports the requested layer enablement as a general warning.
    if (type == VK_DEBUG_UTILS_MESSAGE_TYPE_GENERAL_BIT_EXT && message->pMessageIdName &&
        std::strcmp(message->pMessageIdName, "Loader Message") == 0 &&
        std::strstr(message->pMessage, "forced enabled due to env var 'VK_LOADER_LAYERS_ENABLE'")) {
        return VK_FALSE;
    }
    static_cast<Diagnostics*>(user)->warnings.fetch_add(1);
    std::fprintf(stderr, "Validation warning/error: %s\n", message->pMessage);
    return VK_FALSE;
}

struct Vertex {
    float position[3], uv[2], tint[3];
};

using Vertices = std::array<Vertex, 8>;
// The foreground is drawn first so the background must lose the depth test.
constexpr uint16_t indices[]{0, 1, 2, 2, 3, 0, 4, 5, 6, 6, 7, 4};

Vertices poseVertices(uint32_t frameNumber) {
    Vertices vertices{};
    const auto quad = [&](size_t first, float left, float top, float right, float bottom,
                          float depth, const std::array<float, 3>& tint) {
        const float corners[][2]{{left, top}, {right, top}, {right, bottom}, {left, bottom}};
        constexpr float uv[][2]{{0, 0}, {1, 0}, {1, 1}, {0, 1}};
        for (size_t i = 0; i < 4; ++i) {
            vertices[first + i] = {
                {2 * corners[i][0] / width - 1, 2 * corners[i][1] / height - 1, depth},
                {uv[i][0], uv[i][1]}, {tint[0], tint[1], tint[2]}};
        }
    };
    // Interpolate the near quad between two poses.
    const float blend = static_cast<float>(frameNumber) / (frameCount - 1);
    quad(0, 48 + 32 * blend, 64, 144 + 32 * blend, 192, 0.25f, {1, 0.5f, 0.25f});
    quad(4, 32, 32, 224, 224, 0.75f, {0.25f, 0.5f, 1});
    return vertices;
}

std::array<uint8_t, 2 * texBytes> texturePixels() {
    std::array<uint8_t, 2 * texBytes> pixels{};
    for (uint32_t y = 0; y < texSide; ++y) {
        for (uint32_t x = 0; x < texSide; ++x) {
            const uint32_t offset = (y * texSide + x) * 4;
            const uint8_t checker = (x + y) % 2 ? 96 : 192;
            const auto light = static_cast<uint8_t>(56 + 8 * x);
            for (uint32_t channel = 0; channel < 3; ++channel) {
                pixels[offset + channel] = checker;
                pixels[texBytes + offset + channel] = light;
            }
            pixels[offset + 3] = pixels[texBytes + offset + 3] = 255;
        }
    }
    return pixels;
}

struct Buffer {
    VkBuffer handle = VK_NULL_HANDLE;
    VkDeviceMemory memory = VK_NULL_HANDLE;

    void destroy(VkDevice device) const {
        vkDestroyBuffer(device, handle, nullptr);
        vkFreeMemory(device, memory, nullptr);
    }
};

struct Image {
    VkImage handle = VK_NULL_HANDLE;
    VkDeviceMemory memory = VK_NULL_HANDLE;
    VkImageView view = VK_NULL_HANDLE;
    VkImageSubresourceRange range{};

    void destroy(VkDevice device) const {
        vkDestroyImageView(device, view, nullptr);
        vkDestroyImage(device, handle, nullptr);
        vkFreeMemory(device, memory, nullptr);
    }
};

struct Frame {
    Buffer vertices;
    VkCommandBuffer commands = VK_NULL_HANDLE;
    VkFence fence = VK_NULL_HANDLE;
};

struct ProvokedInitFailure {};

void imageBarrier(VkCommandBuffer commands, const Image& image,
                  VkImageLayout oldLayout, VkImageLayout newLayout,
                  VkPipelineStageFlags2 srcStage, VkAccessFlags2 srcAccess,
                  VkPipelineStageFlags2 dstStage, VkAccessFlags2 dstAccess) {
    VkImageMemoryBarrier2 barrier{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER_2};
    barrier.srcStageMask = srcStage;
    barrier.srcAccessMask = srcAccess;
    barrier.dstStageMask = dstStage;
    barrier.dstAccessMask = dstAccess;
    barrier.oldLayout = oldLayout;
    barrier.newLayout = newLayout;
    barrier.srcQueueFamilyIndex = barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image.handle;
    barrier.subresourceRange = image.range;
    VkDependencyInfo dependency{VK_STRUCTURE_TYPE_DEPENDENCY_INFO};
    dependency.imageMemoryBarrierCount = 1;
    dependency.pImageMemoryBarriers = &barrier;
    vkCmdPipelineBarrier2(commands, &dependency);
}

class Spike {
public:
    explicit Spike(Diagnostics& report) : diagnostics(report) {}
    Spike(const Spike&) = delete;
    Spike& operator=(const Spike&) = delete;
    ~Spike();

    void init(bool failInit);
    void render();
    void capture() const;

private:
    void createDevice();
    void createDescriptors();
    void createPipeline();
    void createFrames();
    void allocate(VkDeviceMemory&, VkMemoryRequirements, VkMemoryPropertyFlags) const;
    void createBuffer(Buffer&, VkDeviceSize, VkBufferUsageFlags) const;
    void createImage(Image&, VkExtent3D, VkFormat, VkImageUsageFlags, VkImageAspectFlags) const;
    void writeBuffer(const Buffer&, const void*, size_t) const;
    void loadShader(VkShaderModule&, const char*) const;
    void record(Frame&, uint32_t) const;
    void uploadTexture(VkCommandBuffer, const Image&, VkDeviceSize) const;
    void recordReadback(VkCommandBuffer) const;

    Diagnostics& diagnostics;
    VkInstance instance = VK_NULL_HANDLE;
    VkDebugUtilsMessengerEXT messenger = VK_NULL_HANDLE;
    PFN_vkDestroyDebugUtilsMessengerEXT destroyMessenger = nullptr;
    VkDevice device = VK_NULL_HANDLE;
    VkQueue queue = VK_NULL_HANDLE;
    uint32_t queueFamily = 0;
    VkPhysicalDeviceMemoryProperties memoryProperties{};

    Image color, depth;
    std::array<Image, 2> textures;
    Buffer staging, indexBuffer, readback;
    VkSampler sampler = VK_NULL_HANDLE;
    VkDescriptorSetLayout descriptorLayout = VK_NULL_HANDLE;
    VkDescriptorPool descriptorPool = VK_NULL_HANDLE;
    VkDescriptorSet descriptors = VK_NULL_HANDLE;
    VkShaderModule vertexShader = VK_NULL_HANDLE, fragmentShader = VK_NULL_HANDLE;
    VkPipelineLayout pipelineLayout = VK_NULL_HANDLE;
    VkPipeline pipeline = VK_NULL_HANDLE;
    VkCommandPool commandPool = VK_NULL_HANDLE;
    std::array<Frame, frameSlots> frames;
};

Spike::~Spike() {
    if (device) {
        // An exception can leave work pending on either frame slot.
        const VkResult idle = vkDeviceWaitIdle(device);
        if (idle != VK_SUCCESS) {
            diagnostics.cleanupFailed = true;
            std::fprintf(stderr, "vkDeviceWaitIdle returned %d\n", static_cast<int>(idle));
        }
        vkDestroyCommandPool(device, commandPool, nullptr);
        for (const auto& frame : frames) {
            vkDestroyFence(device, frame.fence, nullptr);
            frame.vertices.destroy(device);
        }
        vkDestroyPipeline(device, pipeline, nullptr);
        vkDestroyPipelineLayout(device, pipelineLayout, nullptr);
        vkDestroyShaderModule(device, fragmentShader, nullptr);
        vkDestroyShaderModule(device, vertexShader, nullptr);
        vkDestroyDescriptorPool(device, descriptorPool, nullptr);
        vkDestroyDescriptorSetLayout(device, descriptorLayout, nullptr);
        vkDestroySampler(device, sampler, nullptr);
        for (const auto& texture : textures) texture.destroy(device);
        readback.destroy(device);
        indexBuffer.destroy(device);
        staging.destroy(device);
        depth.destroy(device);
        color.destroy(device);
        vkDestroyDevice(device, nullptr);
    }
    if (messenger) destroyMessenger(instance, messenger, nullptr);
    if (instance) vkDestroyInstance(instance, nullptr);
}

void Spike::init(bool failInit) {
    VkApplicationInfo app{VK_STRUCTURE_TYPE_APPLICATION_INFO};
    app.pApplicationName = "QWNext spike";
    app.apiVersion = VK_API_VERSION_1_3;
    const char* layer = "VK_LAYER_KHRONOS_validation";
    const char* extensions[]{VK_EXT_DEBUG_UTILS_EXTENSION_NAME, VK_EXT_VALIDATION_FEATURES_EXTENSION_NAME};
    VkDebugUtilsMessengerCreateInfoEXT debug{VK_STRUCTURE_TYPE_DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT};
    debug.messageSeverity = VK_DEBUG_UTILS_MESSAGE_SEVERITY_WARNING_BIT_EXT |
                            VK_DEBUG_UTILS_MESSAGE_SEVERITY_ERROR_BIT_EXT;
    debug.messageType = VK_DEBUG_UTILS_MESSAGE_TYPE_GENERAL_BIT_EXT |
                        VK_DEBUG_UTILS_MESSAGE_TYPE_VALIDATION_BIT_EXT |
                        VK_DEBUG_UTILS_MESSAGE_TYPE_PERFORMANCE_BIT_EXT;
    debug.pfnUserCallback = onDebugMessage;
    debug.pUserData = &diagnostics;
    const VkValidationFeatureEnableEXT sync = VK_VALIDATION_FEATURE_ENABLE_SYNCHRONIZATION_VALIDATION_EXT;
    VkValidationFeaturesEXT validation{VK_STRUCTURE_TYPE_VALIDATION_FEATURES_EXT};
    validation.pNext = &debug;
    validation.enabledValidationFeatureCount = 1;
    validation.pEnabledValidationFeatures = &sync;
    VkInstanceCreateInfo info{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    info.pNext = &validation;
    info.pApplicationInfo = &app;
    info.enabledLayerCount = 1;
    info.ppEnabledLayerNames = &layer;
    info.enabledExtensionCount = 2;
    info.ppEnabledExtensionNames = extensions;
    VK_CHECK(vkCreateInstance(&info, nullptr, &instance));

    const auto createMessenger = reinterpret_cast<PFN_vkCreateDebugUtilsMessengerEXT>(
        vkGetInstanceProcAddr(instance, "vkCreateDebugUtilsMessengerEXT"));
    destroyMessenger = reinterpret_cast<PFN_vkDestroyDebugUtilsMessengerEXT>(
        vkGetInstanceProcAddr(instance, "vkDestroyDebugUtilsMessengerEXT"));
    if (!createMessenger || !destroyMessenger) throw std::runtime_error("Debug utils unavailable");
    VK_CHECK(createMessenger(instance, &debug, nullptr, &messenger));

    createDevice();
    createImage(color, {width, height, 1}, rgba, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT |
                VK_IMAGE_USAGE_TRANSFER_SRC_BIT, VK_IMAGE_ASPECT_COLOR_BIT);
    createImage(depth, {width, height, 1}, depthFormat, VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT,
                VK_IMAGE_ASPECT_DEPTH_BIT);
    for (auto& texture : textures) {
        createImage(texture, {texSide, texSide, 1}, rgba,
                    VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT,
                    VK_IMAGE_ASPECT_COLOR_BIT);
    }
    const auto pixels = texturePixels();
    createBuffer(staging, pixels.size(), VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
    writeBuffer(staging, pixels.data(), pixels.size());
    createBuffer(indexBuffer, sizeof(indices), VK_BUFFER_USAGE_INDEX_BUFFER_BIT);
    writeBuffer(indexBuffer, indices, sizeof(indices));
    createBuffer(readback, width * height * 4, VK_BUFFER_USAGE_TRANSFER_DST_BIT);

    createDescriptors();
    createPipeline();
    // Fail after acquiring resources to exercise partial initialization unwind.
    if (failInit) throw ProvokedInitFailure{};
    createFrames();
}

void Spike::createDevice() {
    uint32_t count = 0;
    VK_CHECK(vkEnumeratePhysicalDevices(instance, &count, nullptr));
    if (!count) throw std::runtime_error("No Vulkan physical device");
    std::vector<VkPhysicalDevice> devices(count);
    VK_CHECK(vkEnumeratePhysicalDevices(instance, &count, devices.data()));
    devices.resize(count);
    VkPhysicalDevice physicalDevice = VK_NULL_HANDLE;
    for (auto candidate : devices) {
        VkPhysicalDeviceProperties properties;
        vkGetPhysicalDeviceProperties(candidate, &properties);
        if (properties.apiVersion < VK_API_VERSION_1_3) continue;

        VkPhysicalDeviceVulkan13Features features{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES};
        VkPhysicalDeviceFeatures2 available{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
        available.pNext = &features;
        vkGetPhysicalDeviceFeatures2(candidate, &available);
        if (!features.dynamicRendering || !features.synchronization2) continue;

        VkFormatProperties depthProperties;
        vkGetPhysicalDeviceFormatProperties(candidate, depthFormat, &depthProperties);
        if (!(depthProperties.optimalTilingFeatures & VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT)) continue;

        uint32_t familyCount = 0;
        vkGetPhysicalDeviceQueueFamilyProperties(candidate, &familyCount, nullptr);
        std::vector<VkQueueFamilyProperties> families(familyCount);
        vkGetPhysicalDeviceQueueFamilyProperties(candidate, &familyCount, families.data());
        for (uint32_t i = 0; i < familyCount; ++i) {
            if (families[i].queueFlags & VK_QUEUE_GRAPHICS_BIT) {
                physicalDevice = candidate;
                queueFamily = i;
                break;
            }
        }
        if (physicalDevice) break;
    }
    if (!physicalDevice) throw std::runtime_error("No Vulkan 1.3 graphics device with dynamic rendering, sync2 and D32");

    constexpr float priority = 1;
    VkDeviceQueueCreateInfo queueInfo{VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
    queueInfo.queueFamilyIndex = queueFamily;
    queueInfo.queueCount = 1;
    queueInfo.pQueuePriorities = &priority;
    VkPhysicalDeviceVulkan13Features features{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES};
    features.dynamicRendering = VK_TRUE;
    features.synchronization2 = VK_TRUE;
    VkDeviceCreateInfo info{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
    info.pNext = &features;
    info.queueCreateInfoCount = 1;
    info.pQueueCreateInfos = &queueInfo;
    VK_CHECK(vkCreateDevice(physicalDevice, &info, nullptr, &device));
    vkGetDeviceQueue(device, queueFamily, 0, &queue);
    vkGetPhysicalDeviceMemoryProperties(physicalDevice, &memoryProperties);
}

void Spike::allocate(VkDeviceMemory& memory, VkMemoryRequirements requirements,
                     VkMemoryPropertyFlags flags) const {
    for (uint32_t i = 0; i < memoryProperties.memoryTypeCount; ++i) {
        if ((requirements.memoryTypeBits & (1u << i)) &&
            (memoryProperties.memoryTypes[i].propertyFlags & flags) == flags) {
            VkMemoryAllocateInfo info{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO};
            info.allocationSize = requirements.size;
            info.memoryTypeIndex = i;
            VK_CHECK(vkAllocateMemory(device, &info, nullptr, &memory));
            return;
        }
    }
    throw std::runtime_error("No compatible memory type");
}

void Spike::createBuffer(Buffer& buffer, VkDeviceSize size, VkBufferUsageFlags usage) const {
    VkBufferCreateInfo info{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO};
    info.size = size;
    info.usage = usage;
    VK_CHECK(vkCreateBuffer(device, &info, nullptr, &buffer.handle));
    VkMemoryRequirements requirements;
    vkGetBufferMemoryRequirements(device, buffer.handle, &requirements);
    allocate(buffer.memory, requirements,
             VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    VK_CHECK(vkBindBufferMemory(device, buffer.handle, buffer.memory, 0));
}

void Spike::createImage(Image& image, VkExtent3D extent, VkFormat format,
                        VkImageUsageFlags usage, VkImageAspectFlags aspect) const {
    VkImageCreateInfo info{VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO};
    info.imageType = VK_IMAGE_TYPE_2D;
    info.format = format;
    info.extent = extent;
    info.mipLevels = info.arrayLayers = 1;
    info.samples = VK_SAMPLE_COUNT_1_BIT;
    info.tiling = VK_IMAGE_TILING_OPTIMAL;
    info.usage = usage;
    VK_CHECK(vkCreateImage(device, &info, nullptr, &image.handle));
    VkMemoryRequirements requirements;
    vkGetImageMemoryRequirements(device, image.handle, &requirements);
    allocate(image.memory, requirements, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    VK_CHECK(vkBindImageMemory(device, image.handle, image.memory, 0));

    image.range = {aspect, 0, 1, 0, 1};
    VkImageViewCreateInfo view{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO};
    view.image = image.handle;
    view.viewType = VK_IMAGE_VIEW_TYPE_2D;
    view.format = format;
    view.subresourceRange = image.range;
    VK_CHECK(vkCreateImageView(device, &view, nullptr, &image.view));
}

void Spike::writeBuffer(const Buffer& buffer, const void* data, size_t size) const {
    void* mapped = nullptr;
    VK_CHECK(vkMapMemory(device, buffer.memory, 0, size, 0, &mapped));
    std::memcpy(mapped, data, size);
    vkUnmapMemory(device, buffer.memory);
}

void Spike::createDescriptors() {
    VkSamplerCreateInfo samplerInfo{VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO};
    samplerInfo.magFilter = samplerInfo.minFilter = VK_FILTER_NEAREST;
    samplerInfo.addressModeU = samplerInfo.addressModeV = samplerInfo.addressModeW =
        VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    VK_CHECK(vkCreateSampler(device, &samplerInfo, nullptr, &sampler));

    VkDescriptorSetLayoutBinding bindings[2]{};
    for (uint32_t i = 0; i < 2; ++i) {
        bindings[i] = {i, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1, VK_SHADER_STAGE_FRAGMENT_BIT, nullptr};
    }
    VkDescriptorSetLayoutCreateInfo layoutInfo{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO};
    layoutInfo.bindingCount = 2;
    layoutInfo.pBindings = bindings;
    VK_CHECK(vkCreateDescriptorSetLayout(device, &layoutInfo, nullptr, &descriptorLayout));

    VkDescriptorPoolSize poolSize{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 2};
    VkDescriptorPoolCreateInfo poolInfo{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
    poolInfo.maxSets = 1;
    poolInfo.poolSizeCount = 1;
    poolInfo.pPoolSizes = &poolSize;
    VK_CHECK(vkCreateDescriptorPool(device, &poolInfo, nullptr, &descriptorPool));

    VkDescriptorSetAllocateInfo allocateInfo{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
    allocateInfo.descriptorPool = descriptorPool;
    allocateInfo.descriptorSetCount = 1;
    allocateInfo.pSetLayouts = &descriptorLayout;
    VK_CHECK(vkAllocateDescriptorSets(device, &allocateInfo, &descriptors));

    VkDescriptorImageInfo images[2]{};
    VkWriteDescriptorSet writes[2]{};
    for (uint32_t i = 0; i < 2; ++i) {
        images[i] = {sampler, textures[i].view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
        writes[i].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        writes[i].dstSet = descriptors;
        writes[i].dstBinding = i;
        writes[i].descriptorCount = 1;
        writes[i].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        writes[i].pImageInfo = &images[i];
    }
    vkUpdateDescriptorSets(device, 2, writes, 0, nullptr);
}

void Spike::loadShader(VkShaderModule& module, const char* path) const {
    const auto bytes = readFile(path);
    if (bytes.empty() || bytes.size() % sizeof(uint32_t)) {
        throw std::runtime_error(std::string("Cannot read SPIR-V from ") + path);
    }
    std::vector<uint32_t> words(bytes.size() / sizeof(uint32_t));
    std::memcpy(words.data(), bytes.data(), bytes.size());
    VkShaderModuleCreateInfo info{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO};
    info.codeSize = bytes.size();
    info.pCode = words.data();
    VK_CHECK(vkCreateShaderModule(device, &info, nullptr, &module));
}

void Spike::createPipeline() {
    loadShader(vertexShader, "spike.vert.spv");
    loadShader(fragmentShader, "spike.frag.spv");
    VkPipelineShaderStageCreateInfo stages[]{
        {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, nullptr, 0,
         VK_SHADER_STAGE_VERTEX_BIT, vertexShader, "main"},
        {VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO, nullptr, 0,
         VK_SHADER_STAGE_FRAGMENT_BIT, fragmentShader, "main"}
    };
    VkVertexInputBindingDescription binding{0, sizeof(Vertex), VK_VERTEX_INPUT_RATE_VERTEX};
    VkVertexInputAttributeDescription attributes[]{
        {0, 0, VK_FORMAT_R32G32B32_SFLOAT, offsetof(Vertex, position)},
        {1, 0, VK_FORMAT_R32G32_SFLOAT, offsetof(Vertex, uv)},
        {2, 0, VK_FORMAT_R32G32B32_SFLOAT, offsetof(Vertex, tint)}
    };
    VkPipelineVertexInputStateCreateInfo vertexInput{VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
    vertexInput.vertexBindingDescriptionCount = 1;
    vertexInput.pVertexBindingDescriptions = &binding;
    vertexInput.vertexAttributeDescriptionCount = 3;
    vertexInput.pVertexAttributeDescriptions = attributes;
    VkPipelineInputAssemblyStateCreateInfo assembly{VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO};
    assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;

    VkViewport viewport{0, 0, width, height, 0, 1};
    VkPipelineViewportStateCreateInfo viewportState{VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO};
    viewportState.viewportCount = viewportState.scissorCount = 1;
    viewportState.pViewports = &viewport;
    viewportState.pScissors = &area;
    VkPipelineRasterizationStateCreateInfo raster{VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO};
    raster.polygonMode = VK_POLYGON_MODE_FILL;
    raster.cullMode = VK_CULL_MODE_NONE;
    raster.lineWidth = 1;
    VkPipelineMultisampleStateCreateInfo samples{VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO};
    samples.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;

    VkPipelineDepthStencilStateCreateInfo depthState{VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO};
    depthState.depthTestEnable = depthState.depthWriteEnable = VK_TRUE;
    depthState.depthCompareOp = VK_COMPARE_OP_LESS;
    VkPipelineColorBlendAttachmentState attachment{};
    attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT |
                                VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
    VkPipelineColorBlendStateCreateInfo blend{VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO};
    blend.attachmentCount = 1;
    blend.pAttachments = &attachment;

    VkPipelineLayoutCreateInfo layoutInfo{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
    layoutInfo.setLayoutCount = 1;
    layoutInfo.pSetLayouts = &descriptorLayout;
    VK_CHECK(vkCreatePipelineLayout(device, &layoutInfo, nullptr, &pipelineLayout));

    VkPipelineRenderingCreateInfo rendering{VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO};
    rendering.colorAttachmentCount = 1;
    rendering.pColorAttachmentFormats = &rgba;
    rendering.depthAttachmentFormat = depthFormat;
    VkGraphicsPipelineCreateInfo info{VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO};
    info.pNext = &rendering;
    info.stageCount = 2;
    info.pStages = stages;
    info.pVertexInputState = &vertexInput;
    info.pInputAssemblyState = &assembly;
    info.pViewportState = &viewportState;
    info.pRasterizationState = &raster;
    info.pMultisampleState = &samples;
    info.pDepthStencilState = &depthState;
    info.pColorBlendState = &blend;
    info.layout = pipelineLayout;
    VK_CHECK(vkCreateGraphicsPipelines(device, VK_NULL_HANDLE, 1, &info, nullptr, &pipeline));
}

void Spike::createFrames() {
    VkCommandPoolCreateInfo poolInfo{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
    poolInfo.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
    poolInfo.queueFamilyIndex = queueFamily;
    VK_CHECK(vkCreateCommandPool(device, &poolInfo, nullptr, &commandPool));

    VkCommandBufferAllocateInfo commandsInfo{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
    commandsInfo.commandPool = commandPool;
    commandsInfo.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    commandsInfo.commandBufferCount = 1;
    VkFenceCreateInfo fenceInfo{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
    fenceInfo.flags = VK_FENCE_CREATE_SIGNALED_BIT;
    for (auto& frame : frames) {
        VK_CHECK(vkAllocateCommandBuffers(device, &commandsInfo, &frame.commands));
        VK_CHECK(vkCreateFence(device, &fenceInfo, nullptr, &frame.fence));
        createBuffer(frame.vertices, sizeof(Vertices), VK_BUFFER_USAGE_VERTEX_BUFFER_BIT);
    }
}

void Spike::uploadTexture(VkCommandBuffer commands, const Image& image, VkDeviceSize offset) const {
    imageBarrier(commands, image, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                 VK_PIPELINE_STAGE_2_NONE, 0, VK_PIPELINE_STAGE_2_COPY_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT);
    VkBufferImageCopy region{};
    region.bufferOffset = offset;
    region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.imageExtent = {texSide, texSide, 1};
    vkCmdCopyBufferToImage(commands, staging.handle, image.handle, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
    imageBarrier(commands, image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                 VK_PIPELINE_STAGE_2_COPY_BIT, VK_ACCESS_2_TRANSFER_WRITE_BIT,
                 VK_PIPELINE_STAGE_2_FRAGMENT_SHADER_BIT, VK_ACCESS_2_SHADER_SAMPLED_READ_BIT);
}

void Spike::recordReadback(VkCommandBuffer commands) const {
    imageBarrier(commands, color, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                 VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT, VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT,
                 VK_PIPELINE_STAGE_2_COPY_BIT, VK_ACCESS_2_TRANSFER_READ_BIT);
    VkBufferImageCopy region{}; // Zero row length and image height mean tightly packed rows.
    region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.imageExtent = {width, height, 1};
    vkCmdCopyImageToBuffer(commands, color.handle, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, readback.handle, 1, &region);

    VkBufferMemoryBarrier2 host{VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER_2};
    host.srcStageMask = VK_PIPELINE_STAGE_2_COPY_BIT;
    host.srcAccessMask = VK_ACCESS_2_TRANSFER_WRITE_BIT;
    host.dstStageMask = VK_PIPELINE_STAGE_2_HOST_BIT;
    host.dstAccessMask = VK_ACCESS_2_HOST_READ_BIT;
    host.srcQueueFamilyIndex = host.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    host.buffer = readback.handle;
    host.size = VK_WHOLE_SIZE;
    VkDependencyInfo dependency{VK_STRUCTURE_TYPE_DEPENDENCY_INFO};
    dependency.bufferMemoryBarrierCount = 1;
    dependency.pBufferMemoryBarriers = &host;
    vkCmdPipelineBarrier2(commands, &dependency);
}

void Spike::record(Frame& frame, uint32_t frameNumber) const {
    const auto commands = frame.commands;
    VkCommandBufferBeginInfo begin{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    begin.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
    VK_CHECK(vkBeginCommandBuffer(commands, &begin));
    const bool first = frameNumber == 0;
    if (first) {
        uploadTexture(commands, textures[0], 0);
        uploadTexture(commands, textures[1], texBytes);
    }

    // The frame slots have separate vertices but share the draw targets.
    // Order attachment accesses across submissions to the graphics queue.
    constexpr auto colorLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    constexpr auto depthLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
    constexpr auto colorStage = VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT;
    constexpr auto colorWrite = VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT;
    constexpr auto depthStages = VK_PIPELINE_STAGE_2_EARLY_FRAGMENT_TESTS_BIT |
                                 VK_PIPELINE_STAGE_2_LATE_FRAGMENT_TESTS_BIT;
    constexpr auto depthAccess = VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_READ_BIT |
                                 VK_ACCESS_2_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
    imageBarrier(commands, color, first ? VK_IMAGE_LAYOUT_UNDEFINED : colorLayout, colorLayout,
                 first ? VK_PIPELINE_STAGE_2_NONE : colorStage, first ? 0 : colorWrite,
                 colorStage, colorWrite);
    imageBarrier(commands, depth, first ? VK_IMAGE_LAYOUT_UNDEFINED : depthLayout, depthLayout,
                 first ? VK_PIPELINE_STAGE_2_NONE : depthStages, first ? 0 : depthAccess,
                 depthStages, depthAccess);

    VkRenderingAttachmentInfo colorAttachment{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
    colorAttachment.imageView = color.view;
    colorAttachment.imageLayout = colorLayout;
    colorAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
    colorAttachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    colorAttachment.clearValue.color = {{0, 0, 0, 1}};
    VkRenderingAttachmentInfo depthAttachment{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO};
    depthAttachment.imageView = depth.view;
    depthAttachment.imageLayout = depthLayout;
    depthAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
    depthAttachment.storeOp = VK_ATTACHMENT_STORE_OP_DONT_CARE;
    depthAttachment.clearValue.depthStencil = {1, 0};
    VkRenderingInfo rendering{VK_STRUCTURE_TYPE_RENDERING_INFO};
    rendering.renderArea = area;
    rendering.layerCount = 1;
    rendering.colorAttachmentCount = 1;
    rendering.pColorAttachments = &colorAttachment;
    rendering.pDepthAttachment = &depthAttachment;

    vkCmdBeginRendering(commands, &rendering);
    vkCmdBindPipeline(commands, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
    vkCmdBindDescriptorSets(commands, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout, 0, 1, &descriptors, 0, nullptr);
    const VkDeviceSize offset = 0;
    vkCmdBindVertexBuffers(commands, 0, 1, &frame.vertices.handle, &offset);
    vkCmdBindIndexBuffer(commands, indexBuffer.handle, 0, VK_INDEX_TYPE_UINT16);
    vkCmdDrawIndexed(commands, 6, 1, 0, 0, 0);
    vkCmdDrawIndexed(commands, 6, 1, 6, 0, 0);
    vkCmdEndRendering(commands);

    if (frameNumber == frameCount - 1) recordReadback(commands);
    VK_CHECK(vkEndCommandBuffer(commands));
}

void Spike::render() {
    for (uint32_t number = 0; number < frameCount; ++number) {
        auto& frame = frames[number % frameSlots];
        VK_CHECK(vkWaitForFences(device, 1, &frame.fence, VK_TRUE, UINT64_MAX));
        VK_CHECK(vkResetCommandBuffer(frame.commands, 0));

        // Submission makes coherent host writes visible to device accesses.
        const auto vertices = poseVertices(number);
        writeBuffer(frame.vertices, vertices.data(), sizeof(vertices));
        record(frame, number);

        VkCommandBufferSubmitInfo commandInfo{VK_STRUCTURE_TYPE_COMMAND_BUFFER_SUBMIT_INFO};
        commandInfo.commandBuffer = frame.commands;
        VkSubmitInfo2 submit{VK_STRUCTURE_TYPE_SUBMIT_INFO_2};
        submit.commandBufferInfoCount = 1;
        submit.pCommandBufferInfos = &commandInfo;
        VK_CHECK(vkResetFences(device, 1, &frame.fence));
        VK_CHECK(vkQueueSubmit2(queue, 1, &submit, frame.fence));
    }
    const auto& last = frames[(frameCount - 1) % frameSlots];
    VK_CHECK(vkWaitForFences(device, 1, &last.fence, VK_TRUE, UINT64_MAX));
}

void Spike::capture() const {
    void* mapped = nullptr;
    VK_CHECK(vkMapMemory(device, readback.memory, 0, VK_WHOLE_SIZE, 0, &mapped));
    const bool saved = writePpm("spike.ppm", static_cast<const uint8_t*>(mapped), width, height);
    vkUnmapMemory(device, readback.memory);
    if (!saved) throw std::runtime_error("Cannot write spike.ppm");
}

} // namespace

int main(int argc, char** argv) {
    const bool failInit = argc == 2 && std::strcmp(argv[1], "--fail-init") == 0;
    if (argc != 1 && !failInit) {
        std::fprintf(stderr, "Usage: spike [--fail-init]\n");
        return 1;
    }

    Diagnostics diagnostics;
    int status = 0;
    try {
        Spike spike(diagnostics);
        spike.init(failInit);
        spike.render();
        spike.capture();
    } catch (const ProvokedInitFailure&) {
        status = 2;
    } catch (const std::exception& error) {
        std::fprintf(stderr, "Spike failed: %s\n", error.what());
        status = 1;
    }

    const auto warnings = diagnostics.warnings.load();
    if (warnings) std::fprintf(stderr, "%u validation warning(s)/error(s)\n", warnings);
    if (warnings || diagnostics.cleanupFailed) return 1;
    if (status == 2) std::puts("Provoked initialization failure (validation clean)");
    if (status == 0) std::printf("Rendered %u frames to spike.ppm (validation clean)\n", frameCount);
    return status;
}
