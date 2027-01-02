# AMD FSR 2.2.1 (src/render/fsr2, see README.md there): its shaders in the one variant temporal.cpp asks for, and its C++ with the
# warnings off. port.h gives GCC what the files expect of Microsoft's compiler.
set(QW_FSR2 "${CMAKE_CURRENT_LIST_DIR}/../src/render/fsr2")
file(GLOB QW_FSR2_PARTS CONFIGURE_DEPENDS ${QW_FSR2}/shaders/*)
foreach(pass tcr_autogen autogen_reactive accumulate compute_luminance_pyramid depth_clip lock reconstruct_previous_depth rcas)
  set(out ${CMAKE_CURRENT_BINARY_DIR}/shaders/fsr2_${pass}.h)
  add_custom_command(OUTPUT ${out}
    COMMAND ${CMAKE_COMMAND} -E make_directory ${CMAKE_CURRENT_BINARY_DIR}/shaders
    COMMAND ${Vulkan_GLSLANG_VALIDATOR_EXECUTABLE} -V --target-env vulkan1.1 -S comp --vn fsr2_${pass} -DFFX_GPU=1 -DFFX_GLSL=1 -DFFX_HALF=0
            -DFFX_FSR2_OPTION_REPROJECT_USE_LANCZOS_TYPE=1 -DFFX_FSR2_OPTION_HDR_COLOR_INPUT=0 -DFFX_FSR2_OPTION_LOW_RESOLUTION_MOTION_VECTORS=1
            -DFFX_FSR2_OPTION_JITTERED_MOTION_VECTORS=0 -DFFX_FSR2_OPTION_INVERTED_DEPTH=0 -DFFX_FSR2_OPTION_APPLY_SHARPENING=0
            -o ${out} ${QW_FSR2}/shaders/ffx_fsr2_${pass}_pass.glsl
    DEPENDS ${QW_FSR2_PARTS} VERBATIM)
  list(APPEND QW_SHADERS ${out})
endforeach()
add_library(qwfsr2 STATIC ${QW_FSR2}/ffx_fsr2.cpp ${QW_FSR2}/ffx_assert.cpp ${QW_FSR2}/vk/ffx_fsr2_vk.cpp)
target_include_directories(qwfsr2 PRIVATE ${QW_FSR2})
target_link_libraries(qwfsr2 PUBLIC Vulkan::Vulkan)
set_target_properties(qwfsr2 PROPERTIES CXX_STANDARD 17)
if(NOT MSVC)
  target_compile_options(qwfsr2 PRIVATE -w -include ${QW_FSR2}/port.h)
endif()
