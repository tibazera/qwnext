cmake_minimum_required(VERSION 3.20)
project(qwnext VERSION 0.1.11 LANGUAGES C CXX)  # the version: tools/release.sh and the updater go by it

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

option(QWNEXT_SANITIZE "Build with ASan and UBSan" OFF)
set(QWNEXT_STREAMLINE "" CACHE PATH "Folder of NVIDIA's Streamline SDK, for r_fsr 3 (DLSS); Windows only. Its libraries are closed: see docs/modulos/render.md before giving the program to anyone")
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
if(NOT CMAKE_VERSION VERSION_LESS 3.24)  # older ones always do so and do not know the word
  set(QW_STAMPS DOWNLOAD_EXTRACT_TIMESTAMP ON)
endif()
FetchContent_Declare(stb GIT_REPOSITORY https://github.com/nothings/stb.git GIT_TAG 21866938dc8288aec83f31bb02e655a0d3847cd7)
FetchContent_MakeAvailable(stb)
# MVDZ (MIT, C99, no dependencies): demos in a fifth of the size. v1.0.0-rc.7: before moving the pin, see docs/modulos/demo.md.
FetchContent_Declare(mvdz GIT_REPOSITORY https://github.com/galfthan/mvdz.git GIT_TAG 49547f167131bc00583781ce58b592159a043a5f SOURCE_SUBDIR not-built)
FetchContent_MakeAvailable(mvdz)
find_package(Threads REQUIRED)

add_library(qwcore STATIC
  src/proto/checksum.cpp
  src/proto/svc.cpp
  src/net/netchan.cpp
  src/net/udp.cpp src/net/qtv.cpp src/net/browser.cpp src/net/route.cpp src/net/https.cpp src/net/signin.cpp
  src/fs/vfs.cpp src/fs/stb_image.cpp src/client/textures.cpp src/client/texcache.cpp
  src/demo/qwd.cpp src/demo/stuff_filter.cpp src/demo/player.cpp src/demo/mvdz.cpp ${mvdz_SOURCE_DIR}/mvdz_c/mvdz.c src/demo/item_clock.cpp src/demo/moments.cpp src/client/scene.cpp src/client/motion.cpp src/client/settings.cpp src/client/arsenal.cpp src/client/console.cpp src/client/script.cpp src/client/updater.cpp src/client/match.cpp src/client/teamplay.cpp src/client/sbar.cpp src/client/ezhud.cpp src/client/hudedit.cpp src/client/crosshair.cpp src/client/minimap.cpp src/client/video.cpp src/client/hub.cpp src/client/league.cpp src/client/league_account.cpp src/client/share.cpp src/client/gallery.cpp src/client/race.cpp src/client/director.cpp src/client/control.cpp src/client/mouse.cpp src/client/chatfilter.cpp src/client/fchecks.cpp src/client/obituary.cpp src/client/cfgimport.cpp src/client/particles.cpp src/client/effects.cpp src/client/sound.cpp src/world/pmove.cpp
  src/csqc/vm.cpp src/csqc/builtins.cpp src/csqc/module.cpp
  src/world/bsp.cpp src/world/lightmap.cpp src/world/mdl.cpp src/render/sky.cpp)
target_include_directories(qwcore PUBLIC src)
target_include_directories(qwcore SYSTEM PUBLIC ${stb_SOURCE_DIR})
target_include_directories(qwcore SYSTEM PRIVATE ${mvdz_SOURCE_DIR}/mvdz_c)
target_link_libraries(qwcore PUBLIC Threads::Threads)
if(WIN32)
  target_link_libraries(qwcore PUBLIC ws2_32 ntdll synchronization winhttp crypt32 bcrypt)
endif()

# Live spectator and its map download (POSIX *at() calls, or pinned directory handles on Windows).
target_sources(qwcore PRIVATE src/fs/download.cpp src/client/live.cpp src/client/csqc_host.cpp src/client/ezpredict.cpp)
add_executable(qwnext-spectate src/app/spectate.cpp)
target_link_libraries(qwnext-spectate PRIVATE qwcore)
add_executable(qwnext-dlcheck tests/download_check.cpp)  # download containment, runs on Windows too
target_link_libraries(qwnext-dlcheck PRIVATE qwcore)

# The server behind `map NAME`, inside the program: MVDSV (GPLv2), pinned to one commit. Its own CMakeLists builds a program, so only its
# sources are used. KTX, the game it runs, comes from tools/build-server.sh.
FetchContent_Declare(mvdsv GIT_REPOSITORY https://github.com/QW-Group/mvdsv.git GIT_TAG 3333323a09080a1e181cdddd13fda863f0bf2e6c SOURCE_SUBDIR not-built)
FetchContent_MakeAvailable(mvdsv)
file(GLOB QW_SERVER CONFIGURE_DEPENDS ${mvdsv_SOURCE_DIR}/src/*.c)
list(FILTER QW_SERVER EXCLUDE REGEX "/(central|vfs_zip|sv_windows|sv_sys_[a-z]+|sys_[a-z_]+)\\.c$")  # sv_sys_*: included by host.c
if(WIN32)
  list(APPEND QW_SERVER ${mvdsv_SOURCE_DIR}/src/sys_win_shared.c)
else()
  list(APPEND QW_SERVER ${mvdsv_SOURCE_DIR}/src/sys_posix.c)
endif()
add_library(qwserver STATIC src/server/host.c ${QW_SERVER} ${mvdsv_SOURCE_DIR}/src/pcre/get.c ${mvdsv_SOURCE_DIR}/src/pcre/pcre.c)
target_include_directories(qwserver PRIVATE src ${mvdsv_SOURCE_DIR}/src ${mvdsv_SOURCE_DIR}/src/qwprot/src)
target_compile_definitions(qwserver PRIVATE SERVERONLY USE_PR2 SV_HAS_CSQC WITH_VOICECHAT __LITTLE_ENDIAN__Q__ _CONSOLE)
target_compile_options(qwserver PRIVATE -w)  # not our code
if(QWNEXT_SANITIZE)
  target_compile_options(qwserver PRIVATE -fno-sanitize=all)
endif()
target_link_libraries(qwserver PUBLIC Threads::Threads ${CMAKE_DL_LIBS})
if(WIN32)
  target_link_libraries(qwserver PUBLIC ws2_32 winmm)
else()
  target_link_libraries(qwserver PUBLIC m)
endif()

# M2 renderer: built only where Vulkan and glslangValidator are available.
find_package(Vulkan COMPONENTS glslangValidator)
if(Vulkan_FOUND AND Vulkan_GLSLANG_VALIDATOR_EXECUTABLE)
  set(QW_SHADERS)
  foreach(shader world.vert world.frag sky.frag skybox.frag ui.vert ui.frag fx.vert fx.frag post.vert post.frag fsr.frag fxaa.frag wide.frag motion.vert motion.frag motion_camera.frag)
    string(REPLACE "." "_" var ${shader})
    set(out ${CMAKE_CURRENT_BINARY_DIR}/shaders/${shader}.h)
    add_custom_command(OUTPUT ${out}
      COMMAND ${CMAKE_COMMAND} -E make_directory ${CMAKE_CURRENT_BINARY_DIR}/shaders
      COMMAND ${Vulkan_GLSLANG_VALIDATOR_EXECUTABLE} -V --vn ${var} -o ${out} ${CMAKE_CURRENT_SOURCE_DIR}/src/render/${shader}
      DEPENDS src/render/${shader} src/render/fsr1/ffx_a.h src/render/fsr1/ffx_fsr1.h VERBATIM)
    list(APPEND QW_SHADERS ${out})
  endforeach()
  # world.frag once more, for water that bends what is behind it (r_refraction)
  set(out ${CMAKE_CURRENT_BINARY_DIR}/shaders/refract.frag.h)
  add_custom_command(OUTPUT ${out}
    COMMAND ${CMAKE_COMMAND} -E make_directory ${CMAKE_CURRENT_BINARY_DIR}/shaders
    COMMAND ${Vulkan_GLSLANG_VALIDATOR_EXECUTABLE} -V -DREFRACT --vn refract_frag -o ${out} ${CMAKE_CURRENT_SOURCE_DIR}/src/render/world.frag
    DEPENDS src/render/world.frag VERBATIM)
  list(APPEND QW_SHADERS ${out})
  # AMD FSR 2.2.1 (src/render/fsr2, see README.md there): its shaders in the one variant temporal.cpp asks for, and its C++ with the
  # warnings off. port.h gives GCC what the files expect of Microsoft's compiler.
  set(QW_FSR2 ${CMAKE_CURRENT_SOURCE_DIR}/src/render/fsr2)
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
  add_library(qwrender STATIC src/render/renderer.cpp src/render/temporal.cpp src/client/assets.cpp src/client/figure.cpp src/ui/font.cpp src/ui/charset.cpp src/ui/hud.cpp src/ui/hud_draw.cpp src/ui/netgraph.cpp src/ui/race_view.cpp src/ui/menu.cpp ${QW_SHADERS})
  target_include_directories(qwrender PRIVATE ${CMAKE_CURRENT_BINARY_DIR}/shaders)
  target_link_libraries(qwrender PUBLIC qwcore qwfsr2 Vulkan::Vulkan)
  if(QWNEXT_STREAMLINE)
    if(NOT WIN32)
      message(FATAL_ERROR "QWNEXT_STREAMLINE: Streamline exists only for Windows")
    endif()
    target_sources(qwrender PRIVATE src/render/dlss.cpp)
    set_source_files_properties(src/render/dlss.cpp PROPERTIES INCLUDE_DIRECTORIES "${QWNEXT_STREAMLINE}/include" COMPILE_OPTIONS "-w")
    target_compile_definitions(qwrender PRIVATE QWNEXT_DLSS)
  endif()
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
    ${QW_STAMPS})
  FetchContent_MakeAvailable(rmlui)
  # RmlUi's text-transform knows only a-z: "Português" in capitals came out as "PORTUGUêS". This teaches it the accented
  # Latin-1 letters (UTF-8 C3 A0..BE, but for the division sign); done once, the marker tells.
  file(READ ${rmlui_SOURCE_DIR}/Source/Core/ElementText.cpp QW_RML_TEXT)
  if(NOT QW_RML_TEXT MATCHES "QWNext: accented")
    string(REPLACE "character += ('A' - 'a');" "character += ('A' - 'a');\n\t\t\t\telse if (!token.empty() && token.back() == '\\xC3' && static_cast<unsigned char>(character) >= 0xA0 && static_cast<unsigned char>(character) <= 0xBE && static_cast<unsigned char>(character) != 0xB7)\n\t\t\t\t\tcharacter -= 0x20;  // QWNext: accented Latin-1 letters" QW_RML_TEXT "${QW_RML_TEXT}")
    if(NOT QW_RML_TEXT MATCHES "QWNext: accented")
      message(FATAL_ERROR "RmlUi changed: the capitals of accented letters could not be added to ElementText.cpp")
    endif()
    file(WRITE ${rmlui_SOURCE_DIR}/Source/Core/ElementText.cpp "${QW_RML_TEXT}")
  endif()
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
      ${QW_STAMPS})
    FetchContent_MakeAvailable(sdl3)
  else()
    find_package(SDL3 CONFIG QUIET)
  endif()
  if(TARGET SDL3::SDL3)
    add_executable(qwnext src/app/client.cpp src/app/startup.cpp src/app/win_keys.cpp)
    if(WIN32)  # the icon of the program and of its window
      enable_language(RC)
      configure_file(src/app/qwnext.rc.in ${CMAKE_BINARY_DIR}/qwnext.rc @ONLY)  # with the version
      target_sources(qwnext PRIVATE ${CMAKE_BINARY_DIR}/qwnext.rc)
      set_source_files_properties(${CMAKE_BINARY_DIR}/qwnext.rc PROPERTIES OBJECT_DEPENDS ${CMAKE_SOURCE_DIR}/src/app/qwnext.ico)
      set_target_properties(qwnext PROPERTIES WIN32_EXECUTABLE ON)  # no terminal behind the game; output still goes to a file or pipe
    endif()
    target_compile_definitions(qwnext PRIVATE QWNEXT_VERSION="${PROJECT_VERSION}" QWNEXT_CLOUD="")  # the address of cloud/ once it is online
    target_link_libraries(qwnext PRIVATE qwrender qwserver SDL3::SDL3)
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
add_executable(qwnext-proto-reference EXCLUDE_FROM_ALL tools/compat/svc.cpp)
target_link_libraries(qwnext-proto-reference PRIVATE qwcore)
add_executable(qwnext-assets-reference EXCLUDE_FROM_ALL tools/compat/assets.cpp)
target_link_libraries(qwnext-assets-reference PRIVATE qwcore)
add_executable(qwnext-cfg-reference EXCLUDE_FROM_ALL tools/compat/cfg.cpp)
target_link_libraries(qwnext-cfg-reference PRIVATE qwcore)
add_executable(qwnext-net-reference EXCLUDE_FROM_ALL tools/compat/net.cpp)
target_link_libraries(qwnext-net-reference PRIVATE qwcore)
add_executable(qwnext-demo-reference EXCLUDE_FROM_ALL tools/compat/demo.cpp)
target_link_libraries(qwnext-demo-reference PRIVATE qwcore)
add_executable(qwnext-move-reference EXCLUDE_FROM_ALL tools/compat/move.cpp)
target_link_libraries(qwnext-move-reference PRIVATE qwcore)
add_executable(qwnext-motion-reference EXCLUDE_FROM_ALL tools/compat/motion.cpp)
target_link_libraries(qwnext-motion-reference PRIVATE qwcore)
add_executable(qwnext-input-reference EXCLUDE_FROM_ALL tools/compat/input.cpp)
target_link_libraries(qwnext-input-reference PRIVATE qwcore)
add_executable(qwnext-scene-reference EXCLUDE_FROM_ALL tools/compat/scene.cpp)
target_link_libraries(qwnext-scene-reference PRIVATE qwcore)
add_executable(qwnext-vm-reference EXCLUDE_FROM_ALL tools/compat/vm.cpp)
target_link_libraries(qwnext-vm-reference PRIVATE qwcore)
add_executable(qwnext-csqc-client-reference EXCLUDE_FROM_ALL tools/compat/csqc_client.cpp)
target_link_libraries(qwnext-csqc-client-reference PRIVATE qwcore)
add_executable(qwnext-art-reference EXCLUDE_FROM_ALL tools/compat/art.cpp)
target_link_libraries(qwnext-art-reference PRIVATE qwcore)

add_executable(qwnext-web-reference EXCLUDE_FROM_ALL tools/compat/web.cpp)
target_link_libraries(qwnext-web-reference PRIVATE qwcore)
option(QWNEXT_SERVER_REFERENCE "Fetch ezquakesv, which the server in Rust is compared with" OFF)
if(QWNEXT_SERVER_REFERENCE)
  FetchContent_Declare(ezquakesv GIT_REPOSITORY https://github.com/QW-Group/ezquake-source.git GIT_TAG 5f201349ee44fbc98dbdd5ca4bc3892270d0f9be
                       GIT_SUBMODULES src/qwprot SOURCE_SUBDIR not-built)
  FetchContent_MakeAvailable(ezquakesv)
  # The files of its own target ezquakesv, without what only the program needs: the zip reader and the sign-in by the web.
  file(READ ${ezquakesv_SOURCE_DIR}/CMakeLists.txt list)
  string(REGEX MATCH "\nset\\(common\n[^)]*\\)" common "${list}")
  string(REGEX MATCH "\nset\\(server\n[^)]*\\)" server "${list}")
  string(REGEX MATCHALL "[a-z0-9_]+\\.c" files "${common}${server}")
  if(WIN32)
    list(APPEND files localtime_win.c sv_sys_win.c sys_win_shared.c)
  else()
    list(APPEND files localtime_posix.c sv_sys_posix.c sys_posix.c)
  endif()
  list(APPEND files central.c utils.c)
  list(TRANSFORM files PREPEND ${ezquakesv_SOURCE_DIR}/src/)
  add_library(ezquakesv STATIC EXCLUDE_FROM_ALL ${files})
  target_include_directories(ezquakesv PUBLIC ${ezquakesv_SOURCE_DIR}/src ${ezquakesv_SOURCE_DIR}/src/qwprot/src)
  target_compile_definitions(ezquakesv PUBLIC SERVERONLY USE_PR2 SV_HAS_CSQC WITH_NQPROGS WITH_VOICECHAT PCRE2_CODE_UNIT_WIDTH=8 BUILDSTRING="" CPUSTRING=""
                             VERSION="" REVISION=1 $<$<BOOL:${WIN32}>:PCRE2_STATIC> PRIVATE main=ezquakesv_main)
  target_compile_options(ezquakesv PUBLIC -std=gnu17 -w)  # not our code
  target_link_libraries(ezquakesv PUBLIC pcre2-8 Threads::Threads ${CMAKE_DL_LIBS} $<IF:$<BOOL:${WIN32}>,ws2_32;winmm;shell32,m>)
  add_executable(qwnext-server-reference EXCLUDE_FROM_ALL tools/compat/server.c)
  target_link_libraries(qwnext-server-reference PRIVATE ezquakesv)
endif()
if(NOT WIN32)  # the unit tests cover the POSIX download code
  add_executable(qwnext-tests tests/test_main.cpp)
  target_link_libraries(qwnext-tests PRIVATE qwcore)
  target_compile_options(qwnext-tests PRIVATE -UNDEBUG)
  target_compile_definitions(qwnext-tests PRIVATE QW_TESTS_DIR="${CMAKE_CURRENT_SOURCE_DIR}/tests")
  add_test(NAME unit COMMAND qwnext-tests)
endif()

if(QWNEXT_SANITIZE)
  add_executable(fuzz-files tests/fuzz_files.cpp)  # damages real files by itself; no clang needed
  target_compile_definitions(fuzz-files PRIVATE FUZZ_MAIN)
  target_link_libraries(fuzz-files PRIVATE qwcore)
endif()

if(QWNEXT_FUZZ)
  # Instrument the code under test too, or libFuzzer gets no coverage from the parser.
  target_compile_options(qwcore PRIVATE -fsanitize=fuzzer-no-link,address,undefined -fno-sanitize-recover=all)
  target_link_options(qwcore INTERFACE -fsanitize=address,undefined)
  add_executable(fuzz-svc tests/fuzz_svc.cpp)
  target_compile_options(fuzz-svc PRIVATE -fsanitize=fuzzer,address,undefined -fno-sanitize-recover=all)
  target_link_options(fuzz-svc PRIVATE -fsanitize=fuzzer,address,undefined)
  target_link_libraries(fuzz-svc PRIVATE qwcore)
  add_executable(fuzz-files tests/fuzz_files.cpp)
  target_compile_options(fuzz-files PRIVATE -fsanitize=fuzzer,address,undefined -fno-sanitize-recover=all)
  target_link_options(fuzz-files PRIVATE -fsanitize=fuzzer,address,undefined)
  target_link_libraries(fuzz-files PRIVATE qwcore)
endif()
