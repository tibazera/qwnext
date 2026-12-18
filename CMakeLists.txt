cmake_minimum_required(VERSION 3.20)
project(qwnext LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

option(QWNEXT_SANITIZE "Build with ASan and UBSan" OFF)
option(QWNEXT_FUZZ "Build the libFuzzer target (needs clang)" OFF)

if(MSVC)
  add_compile_options(/W4)
else()
  add_compile_options(-Wall -Wextra)
endif()
if(QWNEXT_SANITIZE)
  add_compile_options(-fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer)
  add_link_options(-fsanitize=address,undefined)
endif()

add_library(qwcore STATIC
  src/proto/checksum.cpp
  src/proto/svc.cpp
  src/net/netchan.cpp
  src/net/udp.cpp
  src/fs/vfs.cpp src/fs/download.cpp
  src/demo/qwd.cpp src/demo/stuff_filter.cpp src/demo/player.cpp src/client/scene.cpp
  src/world/bsp.cpp src/world/lightmap.cpp src/world/mdl.cpp)
target_include_directories(qwcore PUBLIC src)

add_executable(qwnext-spectate src/app/spectate.cpp)
target_link_libraries(qwnext-spectate PRIVATE qwcore)

# M2 renderer: built only where Vulkan and glslangValidator are available.
find_package(Vulkan COMPONENTS glslangValidator)
if(Vulkan_FOUND AND Vulkan_GLSLANG_VALIDATOR_EXECUTABLE)
  set(QW_SHADERS)
  foreach(stage vert frag)
    set(out ${CMAKE_CURRENT_BINARY_DIR}/shaders/world.${stage}.h)
    add_custom_command(OUTPUT ${out}
      COMMAND ${CMAKE_COMMAND} -E make_directory ${CMAKE_CURRENT_BINARY_DIR}/shaders
      COMMAND ${Vulkan_GLSLANG_VALIDATOR_EXECUTABLE} -V --vn world_${stage} -o ${out} ${CMAKE_CURRENT_SOURCE_DIR}/src/render/world.${stage}
      DEPENDS src/render/world.${stage} VERBATIM)
    list(APPEND QW_SHADERS ${out})
  endforeach()
  add_library(qwrender STATIC src/render/renderer.cpp ${QW_SHADERS})
  target_include_directories(qwrender PRIVATE ${CMAKE_CURRENT_BINARY_DIR}/shaders)
  target_link_libraries(qwrender PUBLIC qwcore Vulkan::Vulkan)
  if(NOT MSVC)
    target_compile_options(qwrender PRIVATE -Wno-missing-field-initializers)  # Vulkan {sType} init
  endif()
  add_executable(qwnext-view src/app/view.cpp)
  target_link_libraries(qwnext-view PRIVATE qwrender)
else()
  message(STATUS "Vulkan or glslangValidator not found: qwnext-view is not built")
endif()

enable_testing()
add_executable(qwnext-tests tests/test_main.cpp)
target_link_libraries(qwnext-tests PRIVATE qwcore)
target_compile_options(qwnext-tests PRIVATE -UNDEBUG)
add_test(NAME unit COMMAND qwnext-tests)

if(QWNEXT_FUZZ)
  # Instrument the code under test too, or libFuzzer gets no coverage from the parser.
  target_compile_options(qwcore PRIVATE -fsanitize=fuzzer-no-link,address,undefined -fno-sanitize-recover=all)
  target_link_options(qwcore INTERFACE -fsanitize=address,undefined)
  add_executable(fuzz-svc tests/fuzz_svc.cpp)
  target_compile_options(fuzz-svc PRIVATE -fsanitize=fuzzer,address,undefined -fno-sanitize-recover=all)
  target_link_options(fuzz-svc PRIVATE -fsanitize=fuzzer,address,undefined)
  target_link_libraries(fuzz-svc PRIVATE qwcore)
endif()
