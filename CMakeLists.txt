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
  src/demo/qwd.cpp src/demo/stuff_filter.cpp
  src/world/bsp.cpp src/world/lightmap.cpp)
target_include_directories(qwcore PUBLIC src)

add_executable(qwnext-spectate src/app/spectate.cpp)
target_link_libraries(qwnext-spectate PRIVATE qwcore)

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
