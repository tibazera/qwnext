#!/bin/sh
# M2-D2: compile tri.slang to SPIR-V, render with the Vulkan prototype, compare with the GLSL render.
# Needs build.sh first and SLANGC pointing to slangc.
set -e
cd "$(dirname "$0")"; O=${OUT:-$HOME/m2-api}; S=${SLANGC:-slangc}
"$S" tri.slang -target spirv -entry vsMain -stage vertex -o "$O/tri.vert.slang.spv"
"$S" tri.slang -target spirv -entry fsMain -stage fragment -o "$O/tri.frag.slang.spv"
mkdir -p "$O/slang"; cp "$O/tri.vert.slang.spv" "$O/slang/tri.vert.spv"; cp "$O/tri.frag.slang.spv" "$O/slang/tri.frag.spv"
cd "$O/slang"; ../vk vk.ppm
cmp vk.ppm ../vk.ppm && echo "M2SLANG: PASS identical to GLSL"
