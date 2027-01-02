#!/bin/sh
# The compiled shaders are kept next to their text, so that the tests need no Vulkan SDK.
cd "$(dirname "$0")" && for f in quad.vert quad.frag invert.comp; do
    glslangValidator -V --target-env vulkan1.3 "$f" -o "$f.spv" || exit 1
done
