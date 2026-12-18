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
python3 - <<'PY'
a=open("vk.ppm","rb").read()[15:]; b=open("sdlgpu.ppm","rb").read()[15:]; r=256*3
f=b"".join(b[i*r:(i+1)*r] for i in range(255,-1,-1))
assert a[:3]==bytes([26,26,26]), "clear color missing"
print("M2API: PASS identical (SDL rows flipped)" if a==f else "M2API: FAIL")
PY
