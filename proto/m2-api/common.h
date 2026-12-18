// Shared by both prototypes: load SPIR-V, write the PPM.
#pragma once
#include <cstdio>
#include <cstdint>
#include <vector>
static std::vector<uint8_t> readFile(const char* p){
  std::vector<uint8_t> b; FILE* f=fopen(p,"rb"); if(!f) return b;
  fseek(f,0,SEEK_END); b.resize(ftell(f)); fseek(f,0,SEEK_SET);
  if(fread(b.data(),1,b.size(),f)!=b.size()) b.clear();
  fclose(f); return b;
}
static bool writePpm(const char* p,const uint8_t* rgba,int w,int h){
  FILE* f=fopen(p,"wb"); if(!f) return false;
  fprintf(f,"P6\n%d %d\n255\n",w,h);
  for(int i=0;i<w*h;i++) fwrite(rgba+i*4,1,3,f);
  return fclose(f)==0;
}
