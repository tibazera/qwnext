#!/bin/sh
# M2-D1 prototype: build both, render offscreen, compare PPMs. Runs on Linux (WSL) with lavapipe.
set -e
cd "$(dirname "$0")"; O=${OUT:-$HOME/m2-api}; mkdir -p "$O"
glslangValidator -V tri.vert -o "$O/tri.vert.spv" >/dev/null
glslangValidator -V tri.frag -o "$O/tri.frag.spv" >/dev/null
c++ -std=c++20 -O1 -Wall -Wextra -Wno-missing-field-initializers vk.cpp -o "$O/vk" -lvulkan
c++ -std=c++20 -O1 -Wall -Wextra -Wno-missing-field-initializers sdlgpu.cpp -o "$O/sdlgpu" $(pkg-config --cflags --libs sdl3)
cd "$O"; export VK_LOADER_LAYERS_ENABLE=${VK_LOADER_LAYERS_ENABLE:-}
./vk vk.ppm; ./sdlgpu sdlgpu.ppm
# SDL_GPU uses Y-up clip space (D3D/Metal convention): same pixels, rows flipped.
python3 - <<'PY' || { echo "M2API: FAIL (captures kept in $O)"; exit 1; }
import sys
def load(p):
    d=open(p,"rb").read(); h=b"P6\n256 256\n255\n"
    assert d.startswith(h) and len(d)==len(h)+256*256*3, p+": bad header or size"
    return d[len(h):]
a=load("vk.ppm"); b=load("sdlgpu.ppm"); r=256*3
f=b"".join(b[i*r:(i+1)*r] for i in range(255,-1,-1))
px=lambda d,x,y: tuple(d[(y*256+x)*3:(y*256+x)*3+3])
assert px(a,0,0)==(26,26,26), "clear color"
c=px(a,128,128); assert c[0]>c[2] and c[1]>c[2] and sum(c)>200, "triangle pixel %r"%(c,)
assert a==f, "SDL_GPU differs from Vulkan after row flip"
print("M2API: PASS identical (SDL rows flipped)")
PY
