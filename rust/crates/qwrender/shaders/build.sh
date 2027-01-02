#!/bin/sh
# Compiles the shaders, which are those of the C++ client (src/render). The result is kept in the repository, so that
# building needs no Vulkan SDK; `sources.txt` lets a test notice a text that changed without this.
cd "$(dirname "$0")" && from=../../../../src/render && : > sources.txt || exit 1
for f in world.vert world.frag sky.frag skybox.frag ui.vert ui.frag fx.vert fx.frag post.vert post.frag fsr.frag fxaa.frag motion.vert motion.frag motion_camera.frag; do
    glslangValidator -V --target-env vulkan1.3 "$from/$f" -o "$f.spv" || exit 1
    echo "$(tr -d '\r' < "$from/$f" | sha1sum | cut -d' ' -f1) $f" >> sources.txt
done
glslangValidator -V --target-env vulkan1.3 -DREFRACT "$from/world.frag" -o refract.frag.spv
