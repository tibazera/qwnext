// M2-D1 prototype A: Vulkan 1.3 direct (dynamic rendering + sync2), offscreen triangle to PPM.
#include <vulkan/vulkan.h>
#include <cstring>
#include "common.h"
static const uint32_t W=256,H=256;
#define VK(x) do{ VkResult r_=(x); if(r_!=VK_SUCCESS){ fprintf(stderr,"FAIL %s = %d\n",#x,r_); return 1; } }while(0)
#define CHECK(x) do{ if(!(x)){ fprintf(stderr,"FAIL %s\n",#x); return 1; } }while(0)
static VkDevice dev;
static VkShaderModule shader(const char* p){
  auto code=readFile(p); if(code.empty()) return VK_NULL_HANDLE;
  VkShaderModuleCreateInfo ci{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO}; ci.codeSize=code.size(); ci.pCode=(const uint32_t*)code.data();
  VkShaderModule m=VK_NULL_HANDLE; vkCreateShaderModule(dev,&ci,nullptr,&m); return m;
}
static int memType(VkPhysicalDevice pd,uint32_t bits,VkMemoryPropertyFlags want){
  VkPhysicalDeviceMemoryProperties mp; vkGetPhysicalDeviceMemoryProperties(pd,&mp);
  for(uint32_t i=0;i<mp.memoryTypeCount;i++) if((bits&(1u<<i))&&(mp.memoryTypes[i].propertyFlags&want)==want) return (int)i;
  return -1;
}
int main(int argc,char** argv){
  const char* out=argc>1?argv[1]:"vk.ppm";
  VkApplicationInfo ai{VK_STRUCTURE_TYPE_APPLICATION_INFO}; ai.apiVersion=VK_API_VERSION_1_3;
  VkInstanceCreateInfo ici{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO}; ici.pApplicationInfo=&ai;
  VkInstance inst; VK(vkCreateInstance(&ici,nullptr,&inst));
  uint32_t n=1; VkPhysicalDevice pd; vkEnumeratePhysicalDevices(inst,&n,&pd); CHECK(n>=1);
  VkPhysicalDeviceProperties props; vkGetPhysicalDeviceProperties(pd,&props); CHECK(props.apiVersion>=VK_API_VERSION_1_3);
  uint32_t qn=0; vkGetPhysicalDeviceQueueFamilyProperties(pd,&qn,nullptr);
  std::vector<VkQueueFamilyProperties> qf(qn); vkGetPhysicalDeviceQueueFamilyProperties(pd,&qn,qf.data());
  uint32_t qfi=UINT32_MAX; for(uint32_t i=0;i<qn;i++) if(qf[i].queueFlags&VK_QUEUE_GRAPHICS_BIT){ qfi=i; break; } CHECK(qfi!=UINT32_MAX);
  float prio=1; VkDeviceQueueCreateInfo qci{VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO}; qci.queueFamilyIndex=qfi; qci.queueCount=1; qci.pQueuePriorities=&prio;
  VkPhysicalDeviceVulkan13Features f13{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES}; f13.dynamicRendering=VK_TRUE; f13.synchronization2=VK_TRUE;
  VkDeviceCreateInfo dci{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO}; dci.pNext=&f13; dci.queueCreateInfoCount=1; dci.pQueueCreateInfos=&qci;
  VK(vkCreateDevice(pd,&dci,nullptr,&dev));
  VkQueue q; vkGetDeviceQueue(dev,qfi,0,&q);
  const VkFormat fmt=VK_FORMAT_R8G8B8A8_UNORM;
  // Color target.
  VkImageCreateInfo imci{VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO}; imci.imageType=VK_IMAGE_TYPE_2D; imci.format=fmt; imci.extent={W,H,1};
  imci.mipLevels=1; imci.arrayLayers=1; imci.samples=VK_SAMPLE_COUNT_1_BIT; imci.tiling=VK_IMAGE_TILING_OPTIMAL;
  imci.usage=VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT|VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
  VkImage img; VK(vkCreateImage(dev,&imci,nullptr,&img));
  VkMemoryRequirements mr; vkGetImageMemoryRequirements(dev,img,&mr);
  int mt=memType(pd,mr.memoryTypeBits,VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT); CHECK(mt>=0);
  VkMemoryAllocateInfo mai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO}; mai.allocationSize=mr.size; mai.memoryTypeIndex=(uint32_t)mt;
  VkDeviceMemory imem; VK(vkAllocateMemory(dev,&mai,nullptr,&imem)); VK(vkBindImageMemory(dev,img,imem,0));
  VkImageViewCreateInfo vci{VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO}; vci.image=img; vci.viewType=VK_IMAGE_VIEW_TYPE_2D; vci.format=fmt;
  vci.subresourceRange={VK_IMAGE_ASPECT_COLOR_BIT,0,1,0,1};
  VkImageView view; VK(vkCreateImageView(dev,&vci,nullptr,&view));
  // Readback buffer.
  VkBufferCreateInfo bci{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO}; bci.size=W*H*4; bci.usage=VK_BUFFER_USAGE_TRANSFER_DST_BIT;
  VkBuffer buf; VK(vkCreateBuffer(dev,&bci,nullptr,&buf));
  vkGetBufferMemoryRequirements(dev,buf,&mr);
  mt=memType(pd,mr.memoryTypeBits,VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT|VK_MEMORY_PROPERTY_HOST_COHERENT_BIT); CHECK(mt>=0);
  mai.allocationSize=mr.size; mai.memoryTypeIndex=(uint32_t)mt;
  VkDeviceMemory bmem; VK(vkAllocateMemory(dev,&mai,nullptr,&bmem)); VK(vkBindBufferMemory(dev,buf,bmem,0));
  // Pipeline.
  VkShaderModule vs=shader("tri.vert.spv"), fs=shader("tri.frag.spv"); CHECK(vs&&fs);
  VkPipelineShaderStageCreateInfo st[2]{{VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO},{VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO}};
  st[0].stage=VK_SHADER_STAGE_VERTEX_BIT; st[0].module=vs; st[0].pName="main";
  st[1].stage=VK_SHADER_STAGE_FRAGMENT_BIT; st[1].module=fs; st[1].pName="main";
  VkPipelineVertexInputStateCreateInfo vin{VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
  VkPipelineInputAssemblyStateCreateInfo ia{VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO}; ia.topology=VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
  VkViewport vp{0,0,(float)W,(float)H,0,1}; VkRect2D sc{{0,0},{W,H}};
  VkPipelineViewportStateCreateInfo vps{VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO}; vps.viewportCount=1; vps.pViewports=&vp; vps.scissorCount=1; vps.pScissors=&sc;
  VkPipelineRasterizationStateCreateInfo rs{VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO}; rs.polygonMode=VK_POLYGON_MODE_FILL; rs.cullMode=VK_CULL_MODE_NONE; rs.lineWidth=1;
  VkPipelineMultisampleStateCreateInfo ms{VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO}; ms.rasterizationSamples=VK_SAMPLE_COUNT_1_BIT;
  VkPipelineColorBlendAttachmentState cba{}; cba.colorWriteMask=0xF;
  VkPipelineColorBlendStateCreateInfo cb{VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO}; cb.attachmentCount=1; cb.pAttachments=&cba;
  VkPipelineLayoutCreateInfo plci{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO}; VkPipelineLayout pl; VK(vkCreatePipelineLayout(dev,&plci,nullptr,&pl));
  VkPipelineRenderingCreateInfo prci{VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO}; prci.colorAttachmentCount=1; prci.pColorAttachmentFormats=&fmt;
  VkGraphicsPipelineCreateInfo gpci{VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO}; gpci.pNext=&prci; gpci.stageCount=2; gpci.pStages=st;
  gpci.pVertexInputState=&vin; gpci.pInputAssemblyState=&ia; gpci.pViewportState=&vps; gpci.pRasterizationState=&rs; gpci.pMultisampleState=&ms; gpci.pColorBlendState=&cb; gpci.layout=pl;
  VkPipeline pipe; VK(vkCreateGraphicsPipelines(dev,VK_NULL_HANDLE,1,&gpci,nullptr,&pipe));
  // Record.
  VkCommandPoolCreateInfo cpci{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO}; cpci.queueFamilyIndex=qfi;
  VkCommandPool pool; VK(vkCreateCommandPool(dev,&cpci,nullptr,&pool));
  VkCommandBufferAllocateInfo cbai{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO}; cbai.commandPool=pool; cbai.level=VK_COMMAND_BUFFER_LEVEL_PRIMARY; cbai.commandBufferCount=1;
  VkCommandBuffer cmd; VK(vkAllocateCommandBuffers(dev,&cbai,&cmd));
  VkCommandBufferBeginInfo cbbi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO}; cbbi.flags=VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT; VK(vkBeginCommandBuffer(cmd,&cbbi));
  auto barrier=[&](VkImageLayout from,VkImageLayout to,VkPipelineStageFlags2 s0,VkAccessFlags2 a0,VkPipelineStageFlags2 s1,VkAccessFlags2 a1){
    VkImageMemoryBarrier2 b{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER_2}; b.srcStageMask=s0; b.srcAccessMask=a0; b.dstStageMask=s1; b.dstAccessMask=a1;
    b.oldLayout=from; b.newLayout=to; b.image=img; b.subresourceRange=vci.subresourceRange;
    b.srcQueueFamilyIndex=b.dstQueueFamilyIndex=VK_QUEUE_FAMILY_IGNORED;
    VkDependencyInfo di{VK_STRUCTURE_TYPE_DEPENDENCY_INFO}; di.imageMemoryBarrierCount=1; di.pImageMemoryBarriers=&b; vkCmdPipelineBarrier2(cmd,&di);
  };
  barrier(VK_IMAGE_LAYOUT_UNDEFINED,VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,VK_PIPELINE_STAGE_2_NONE,0,
          VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT,VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT);
  VkRenderingAttachmentInfo ca{VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO}; ca.imageView=view; ca.imageLayout=VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
  ca.loadOp=VK_ATTACHMENT_LOAD_OP_CLEAR; ca.storeOp=VK_ATTACHMENT_STORE_OP_STORE; ca.clearValue.color={{0.1f,0.1f,0.1f,1}};
  VkRenderingInfo ri{VK_STRUCTURE_TYPE_RENDERING_INFO}; ri.renderArea=sc; ri.layerCount=1; ri.colorAttachmentCount=1; ri.pColorAttachments=&ca;
  vkCmdBeginRendering(cmd,&ri); vkCmdBindPipeline(cmd,VK_PIPELINE_BIND_POINT_GRAPHICS,pipe); vkCmdDraw(cmd,3,1,0,0); vkCmdEndRendering(cmd);
  barrier(VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,VK_PIPELINE_STAGE_2_COLOR_ATTACHMENT_OUTPUT_BIT,VK_ACCESS_2_COLOR_ATTACHMENT_WRITE_BIT,
          VK_PIPELINE_STAGE_2_COPY_BIT,VK_ACCESS_2_TRANSFER_READ_BIT);
  VkBufferImageCopy reg{}; reg.imageSubresource={VK_IMAGE_ASPECT_COLOR_BIT,0,0,1}; reg.imageExtent={W,H,1};
  vkCmdCopyImageToBuffer(cmd,img,VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,buf,1,&reg);
  VkBufferMemoryBarrier2 hb{VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER_2}; hb.srcStageMask=VK_PIPELINE_STAGE_2_COPY_BIT; hb.srcAccessMask=VK_ACCESS_2_TRANSFER_WRITE_BIT;
  hb.dstStageMask=VK_PIPELINE_STAGE_2_HOST_BIT; hb.dstAccessMask=VK_ACCESS_2_HOST_READ_BIT; hb.buffer=buf; hb.size=VK_WHOLE_SIZE;
  hb.srcQueueFamilyIndex=hb.dstQueueFamilyIndex=VK_QUEUE_FAMILY_IGNORED;
  VkDependencyInfo hdi{VK_STRUCTURE_TYPE_DEPENDENCY_INFO}; hdi.bufferMemoryBarrierCount=1; hdi.pBufferMemoryBarriers=&hb; vkCmdPipelineBarrier2(cmd,&hdi);
  VK(vkEndCommandBuffer(cmd));
  VkFenceCreateInfo fci{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO}; VkFence fence; VK(vkCreateFence(dev,&fci,nullptr,&fence));
  VkCommandBufferSubmitInfo cbsi{VK_STRUCTURE_TYPE_COMMAND_BUFFER_SUBMIT_INFO}; cbsi.commandBuffer=cmd;
  VkSubmitInfo2 si{VK_STRUCTURE_TYPE_SUBMIT_INFO_2}; si.commandBufferInfoCount=1; si.pCommandBufferInfos=&cbsi;
  VK(vkQueueSubmit2(q,1,&si,fence)); VK(vkWaitForFences(dev,1,&fence,VK_TRUE,UINT64_MAX));
  void* px; VK(vkMapMemory(dev,bmem,0,VK_WHOLE_SIZE,0,&px));
  bool ok=writePpm(out,(const uint8_t*)px,W,H); vkUnmapMemory(dev,bmem);
  vkDeviceWaitIdle(dev);
  vkDestroyFence(dev,fence,nullptr); vkDestroyCommandPool(dev,pool,nullptr); vkDestroyPipeline(dev,pipe,nullptr); vkDestroyPipelineLayout(dev,pl,nullptr);
  vkDestroyShaderModule(dev,vs,nullptr); vkDestroyShaderModule(dev,fs,nullptr); vkDestroyBuffer(dev,buf,nullptr); vkFreeMemory(dev,bmem,nullptr);
  vkDestroyImageView(dev,view,nullptr); vkDestroyImage(dev,img,nullptr); vkFreeMemory(dev,imem,nullptr); vkDestroyDevice(dev,nullptr); vkDestroyInstance(inst,nullptr);
  return ok?0:1;
}
