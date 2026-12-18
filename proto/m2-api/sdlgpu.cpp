// M2-D1 prototype B: SDL_GPU (Vulkan backend), offscreen triangle to PPM.
#include <SDL3/SDL.h>
#include "common.h"
static const int W=256,H=256;
#define CHECK(x) do{ if(!(x)){ fprintf(stderr,"FAIL %s: %s\n",#x,SDL_GetError()); return 1; } }while(0)
static SDL_GPUShader* shader(SDL_GPUDevice* d,const char* p,SDL_GPUShaderStage st){
  auto code=readFile(p); if(code.empty()) return nullptr;
  SDL_GPUShaderCreateInfo ci{}; ci.code=code.data(); ci.code_size=code.size(); ci.entrypoint="main";
  ci.format=SDL_GPU_SHADERFORMAT_SPIRV; ci.stage=st; return SDL_CreateGPUShader(d,&ci);
}
int main(int argc,char** argv){
  const char* out=argc>1?argv[1]:"sdlgpu.ppm";
  // SDL_GPU needs the video subsystem even with no window; the offscreen driver avoids a display.
  if(!SDL_getenv("SDL_VIDEO_DRIVER")) SDL_SetHint(SDL_HINT_VIDEO_DRIVER,"offscreen");
  CHECK(SDL_Init(SDL_INIT_VIDEO));
  SDL_GPUDevice* d=SDL_CreateGPUDevice(SDL_GPU_SHADERFORMAT_SPIRV,true,"vulkan"); CHECK(d);
  SDL_GPUShader* vs=shader(d,"tri.vert.spv",SDL_GPU_SHADERSTAGE_VERTEX); CHECK(vs);
  SDL_GPUShader* fs=shader(d,"tri.frag.spv",SDL_GPU_SHADERSTAGE_FRAGMENT); CHECK(fs);
  SDL_GPUColorTargetDescription ctd{}; ctd.format=SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM;
  SDL_GPUGraphicsPipelineCreateInfo pci{}; pci.vertex_shader=vs; pci.fragment_shader=fs;
  pci.primitive_type=SDL_GPU_PRIMITIVETYPE_TRIANGLELIST;
  pci.target_info.color_target_descriptions=&ctd; pci.target_info.num_color_targets=1;
  SDL_GPUGraphicsPipeline* pipe=SDL_CreateGPUGraphicsPipeline(d,&pci); CHECK(pipe);
  SDL_GPUTextureCreateInfo tci{}; tci.type=SDL_GPU_TEXTURETYPE_2D; tci.format=ctd.format;
  tci.usage=SDL_GPU_TEXTUREUSAGE_COLOR_TARGET; tci.width=W; tci.height=H; tci.layer_count_or_depth=1; tci.num_levels=1;
  SDL_GPUTexture* tex=SDL_CreateGPUTexture(d,&tci); CHECK(tex);
  SDL_GPUTransferBufferCreateInfo bci{}; bci.usage=SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD; bci.size=W*H*4;
  SDL_GPUTransferBuffer* tb=SDL_CreateGPUTransferBuffer(d,&bci); CHECK(tb);
  SDL_GPUCommandBuffer* cb=SDL_AcquireGPUCommandBuffer(d); CHECK(cb);
  SDL_GPUColorTargetInfo ct{}; ct.texture=tex; ct.clear_color={0.1f,0.1f,0.1f,1}; ct.load_op=SDL_GPU_LOADOP_CLEAR; ct.store_op=SDL_GPU_STOREOP_STORE;
  SDL_GPURenderPass* rp=SDL_BeginGPURenderPass(cb,&ct,1,nullptr);
  SDL_BindGPUGraphicsPipeline(rp,pipe); SDL_DrawGPUPrimitives(rp,3,1,0,0); SDL_EndGPURenderPass(rp);
  SDL_GPUCopyPass* cp=SDL_BeginGPUCopyPass(cb);
  SDL_GPUTextureRegion src{}; src.texture=tex; src.w=W; src.h=H; src.d=1;
  SDL_GPUTextureTransferInfo dst{}; dst.transfer_buffer=tb;
  SDL_DownloadFromGPUTexture(cp,&src,&dst); SDL_EndGPUCopyPass(cp);
  SDL_GPUFence* fence=SDL_SubmitGPUCommandBufferAndAcquireFence(cb); CHECK(fence);
  CHECK(SDL_WaitForGPUFences(d,true,&fence,1)); SDL_ReleaseGPUFence(d,fence);
  auto* px=(const uint8_t*)SDL_MapGPUTransferBuffer(d,tb,false); CHECK(px);
  bool ok=writePpm(out,px,W,H); SDL_UnmapGPUTransferBuffer(d,tb);
  SDL_ReleaseGPUTransferBuffer(d,tb); SDL_ReleaseGPUTexture(d,tex); SDL_ReleaseGPUGraphicsPipeline(d,pipe);
  SDL_ReleaseGPUShader(d,vs); SDL_ReleaseGPUShader(d,fs); SDL_DestroyGPUDevice(d); SDL_Quit();
  return ok?0:1;
}
