cmake_minimum_required(VERSION 3.20)
project(qwnext VERSION 0.1.0 LANGUAGES CXX)  # the version: tools/release.sh and the updater go by it

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

option(QWNEXT_SANITIZE "Build with ASan and UBSan" OFF)
option(QWNEXT_FUZZ "Build the libFuzzer target (needs clang)" OFF)

if(MSVC)
  add_compile_options(/W4)
else()
  add_compile_options(-Wall -Wextra -Werror=misleading-indentation)  # an unguarded line once crashed every disconnect
endif()
if(MINGW)
  add_link_options(-static)  # no libstdc++/libgcc DLLs to ship next to the exe
endif()
if(QWNEXT_SANITIZE)
  add_compile_options(-fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer)
  add_link_options(-fsanitize=address,undefined)
endif()

# stb_image (public domain, header only): PNG, JPG and TGA pictures, and the inflate that .pk3 archives need. Pinned to one commit.
include(FetchContent)
FetchContent_Declare(stb GIT_REPOSITORY https://github.com/nothings/stb.git GIT_TAG 21866938dc8288aec83f31bb02e655a0d3847cd7)
FetchContent_MakeAvailable(stb)
find_package(Threads REQUIRED)

add_library(qwcore STATIC
  src/proto/checksum.cpp
  src/proto/svc.cpp
  src/net/netchan.cpp
  src/net/udp.cpp src/net/browser.cpp src/net/route.cpp
  src/fs/vfs.cpp src/fs/stb_image.cpp src/client/textures.cpp
  src/demo/qwd.cpp src/demo/stuff_filter.cpp src/demo/player.cpp src/demo/item_clock.cpp src/client/scene.cpp src/client/motion.cpp src/client/settings.cpp src/client/arsenal.cpp src/client/console.cpp src/client/script.cpp src/client/updater.cpp src/client/match.cpp src/client/teamplay.cpp src/client/sbar.cpp src/client/ezhud.cpp src/client/crosshair.cpp src/client/gallery.cpp src/client/director.cpp src/client/mouse.cpp src/client/chatfilter.cpp src/client/fchecks.cpp src/client/obituary.cpp src/client/cfgimport.cpp src/client/particles.cpp src/client/effects.cpp src/client/sound.cpp src/world/pmove.cpp
  src/csqc/vm.cpp src/csqc/builtins.cpp src/csqc/module.cpp
  src/world/bsp.cpp src/world/lightmap.cpp src/world/mdl.cpp src/render/sky.cpp)
target_include_directories(qwcore PUBLIC src)
target_include_directories(qwcore SYSTEM PUBLIC ${stb_SOURCE_DIR})
target_link_libraries(qwcore PUBLIC Threads::Threads)
if(WIN32)
  target_link_libraries(qwcore PUBLIC ws2_32 ntdll synchronization)
endif()

# Live spectator and its map download (POSIX *at() calls, or pinned directory handles on Windows).
target_sources(qwcore PRIVATE src/fs/download.cpp src/client/live.cpp src/client/csqc_host.cpp src/client/ezpredict.cpp)
add_executable(qwnext-spectate src/app/spectate.cpp)
target_link_libraries(qwnext-spectate PRIVATE qwcore)
add_executable(qwnext-dlcheck tests/download_check.cpp)  # download containment, runs on Windows too
target_link_libraries(qwnext-dlcheck PRIVATE qwcore)

# M2 renderer: built only where Vulkan and glslangValidator are available.
find_package(Vulkan COMPONENTS glslangValidator)
if(Vulkan_FOUND AND Vulkan_GLSLANG_VALIDATOR_EXECUTABLE)
  set(QW_SHADERS)
  foreach(shader world.vert world.frag sky.frag skybox.frag ui.vert ui.frag fx.vert fx.frag post.vert post.frag fsr.frag fxaa.frag)
    string(REPLACE "." "_" var ${shader})
    set(out ${CMAKE_CURRENT_BINARY_DIR}/shaders/${shader}.h)
    add_custom_command(OUTPUT ${out}
      COMMAND ${CMAKE_COMMAND} -E make_directory ${CMAKE_CURRENT_BINARY_DIR}/shaders
      COMMAND ${Vulkan_GLSLANG_VALIDATOR_EXECUTABLE} -V --vn ${var} -o ${out} ${CMAKE_CURRENT_SOURCE_DIR}/src/render/${shader}
      DEPENDS src/render/${shader} src/render/fsr1/ffx_a.h src/render/fsr1/ffx_fsr1.h VERBATIM)
    list(APPEND QW_SHADERS ${out})
  endforeach()
  add_library(qwrender STATIC src/render/renderer.cpp src/client/assets.cpp src/client/figure.cpp src/ui/font.cpp src/ui/charset.cpp src/ui/hud.cpp src/ui/hud_draw.cpp src/ui/netgraph.cpp src/ui/menu.cpp ${QW_SHADERS})
  target_include_directories(qwrender PRIVATE ${CMAKE_CURRENT_BINARY_DIR}/shaders)
  target_link_libraries(qwrender PUBLIC qwcore Vulkan::Vulkan)
  if(MINGW)  # static FreeType from MSYS2 (plain names + -static pick the .a), with the codecs it pulls in
    find_package(PkgConfig REQUIRED)
    pkg_check_modules(FT REQUIRED freetype2)
    target_include_directories(qwrender PUBLIC ${FT_STATIC_INCLUDE_DIRS})
    target_link_libraries(qwrender PUBLIC ${FT_STATIC_LIBRARIES})
  else()
    find_package(Freetype REQUIRED)
    target_link_libraries(qwrender PUBLIC Freetype::Freetype)
  endif()
  if(NOT MSVC)
    target_compile_options(qwrender PRIVATE -Wno-missing-field-initializers)  # Vulkan {sType} init
  endif()
  # RmlUi 6.3 (D3, approved 2026-12-18): menus and HUD as RML/RCSS documents, drawn through our overlay.
  # Pinned by version and SHA-256 of the GitHub release archive; static, FreeType font engine, no Lua.
  set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
  set(RMLUI_SAMPLES OFF CACHE BOOL "" FORCE)
  set(RMLUI_FONT_ENGINE "freetype" CACHE STRING "" FORCE)
  FetchContent_Declare(rmlui
    URL https://github.com/mikke89/RmlUi/archive/refs/tags/6.3.tar.gz
    URL_HASH SHA256=d977298bb6147610e5984d5db85ddf284020d655a8713913f6982074f1dbdede
    DOWNLOAD_EXTRACT_TIMESTAMP ON)
  FetchContent_MakeAvailable(rmlui)
  target_sources(qwrender PRIVATE src/ui/rml.cpp src/ui/screens.cpp)
  target_link_libraries(qwrender PUBLIC RmlUi::RmlUi)
  target_include_directories(qwrender SYSTEM PRIVATE ${rmlui_SOURCE_DIR}/Source/Core/FontEngineDefault)  # charset.cpp extends its engine
  add_executable(qwnext-view src/app/view.cpp)
  target_link_libraries(qwnext-view PRIVATE qwrender)
  # Windowed client: needs SDL3. Windows: built into the program, so that no DLL has to go along; elsewhere the system's.
  if(WIN32)
    set(SDL_SHARED OFF CACHE BOOL "" FORCE)
    set(SDL_STATIC ON CACHE BOOL "" FORCE)
    set(SDL_TEST_LIBRARY OFF CACHE BOOL "" FORCE)
    foreach(part CAMERA GPU RENDER)  # not used here
      set(SDL_${part} OFF CACHE BOOL "" FORCE)
    endforeach()
    FetchContent_Declare(sdl3
      URL https://github.com/libsdl-org/SDL/releases/download/release-3.4.8/SDL3-3.4.8.tar.gz
      URL_HASH SHA256=e9fff7467fb60f037e6708da18b25560649e4c63edc2a69bb871b960d9cbfbba
      DOWNLOAD_EXTRACT_TIMESTAMP ON)
    FetchContent_MakeAvailable(sdl3)
  else()
    find_package(SDL3 CONFIG QUIET)
  endif()
  if(TARGET SDL3::SDL3)
    add_executable(qwnext src/app/client.cpp src/app/win_keys.cpp)
    if(WIN32)  # the icon of the program and of its window
      enable_language(RC)
      target_sources(qwnext PRIVATE src/app/qwnext.rc)
      set_target_properties(qwnext PROPERTIES WIN32_EXECUTABLE ON)  # no terminal behind the game; output still goes to a file or pipe
    endif()
    target_compile_definitions(qwnext PRIVATE QWNEXT_VERSION="${PROJECT_VERSION}")
    target_link_libraries(qwnext PRIVATE qwrender SDL3::SDL3)
    # The UI documents and the shipped font go next to the executable, where the client looks for ui/.
    add_custom_command(TARGET qwnext POST_BUILD
      COMMAND ${CMAKE_COMMAND} -E copy_directory ${CMAKE_CURRENT_SOURCE_DIR}/ui $<TARGET_FILE_DIR:qwnext>/ui VERBATIM)
  else()
    message(STATUS "SDL3 not found: the windowed client qwnext is not built")
  endif()
else()
  message(STATUS "Vulkan or glslangValidator not found: qwnext-view is not built")
endif()

enable_testing()
if(NOT WIN32)  # the unit tests cover the POSIX download code
  add_executable(qwnext-tests tests/test_main.cpp)
  target_link_libraries(qwnext-tests PRIVATE qwcore)
  target_compile_options(qwnext-tests PRIVATE -UNDEBUG)
  target_compile_definitions(qwnext-tests PRIVATE QW_TESTS_DIR="${CMAKE_CURRENT_SOURCE_DIR}/tests")
  add_test(NAME unit COMMAND qwnext-tests)
endif()

if(QWNEXT_FUZZ)
  # Instrument the code under test too, or libFuzzer gets no coverage from the parser.
  target_compile_options(qwcore PRIVATE -fsanitize=fuzzer-no-link,address,undefined -fno-sanitize-recover=all)
  target_link_options(qwcore INTERFACE -fsanitize=address,undefined)
  add_executable(fuzz-svc tests/fuzz_svc.cpp)
  target_compile_options(fuzz-svc PRIVATE -fsanitize=fuzzer,address,undefined -fno-sanitize-recover=all)
  target_link_options(fuzz-svc PRIVATE -fsanitize=fuzzer,address,undefined)
  target_link_libraries(fuzz-svc PRIVATE qwcore)
endif()
