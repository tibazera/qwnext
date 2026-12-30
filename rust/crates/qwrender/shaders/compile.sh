#!/bin/sh
# Compiles the shaders of the C++ client (src/render) that the Rust one uses. The result is in the repository, so that building
# needs no compiler of shaders: run this after changing one of them. GLSLANG: another glslangValidator.
set -e
cd "$(dirname "$0")"
for name in world.vert world.frag ui.vert ui.frag fx.vert fx.frag post.vert post.frag fxaa.frag fsr.frag sky.frag skybox.frag; do
    "${GLSLANG:-glslangValidator}" -V --quiet "../../../../src/render/$name" -o "$name.spv"
done
cd ../../..
QWRENDER_WRITE_SOURCES=1 cargo test --quiet -p qwrender shaders_are_of_these_sources
