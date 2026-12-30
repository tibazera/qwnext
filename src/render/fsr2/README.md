# AMD FidelityFX Super Resolution 2.2.1

AMD's own files (MIT, `LICENSE.txt`), from the tag `v2.2.1` of `GPUOpen-Effects/FidelityFX-FSR2`, folder `src/ffx-fsr2-api`. Only the Vulkan
part is here. Ours is `port.h`: what the files expect of Microsoft's compiler, included before each of them by `CMakeLists.txt`.

Two files differ from AMD's:

- `shaders/ffx_fsr2_callbacks_glsl.h`, in two words. The images that `ffx_fsr2.cpp` creates did not have the format that the shaders declare, which
  Vulkan leaves undefined (the validation layer reports it): `rw_dilatedDepth` from `r16f` to `r32f`, `rw_prepared_input_color` from `rgba16` to `rgba16f`.
- `vk/ffx_fsr2_vk.cpp`, `findMemoryTypeIndex`: where all memory of the card is also visible to the processor (integrated cards, Mesa's software
  driver) it found none and FSR 2 did not start. Now it takes the visible one.

AMD builds every variant of the shaders with a tool for Windows only. We build one with glslang; `../temporal.cpp` hands it over and reads from
the SPIR-V what each shader binds.
