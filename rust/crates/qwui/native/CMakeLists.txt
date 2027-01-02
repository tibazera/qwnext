# RmlUi and FreeType, both pinned by version and SHA-256, and the C functions that Rust calls.
cmake_minimum_required(VERSION 3.24)
project(qwui_native C CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
# Where build.rs looks; the expression keeps generators with many configurations from adding a folder.
set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY "$<1:${CMAKE_BINARY_DIR}/lib>")
# build.rs hands in the flags of Rust's own profile, which in a debug build do not optimize.
add_compile_definitions(NDEBUG)
if(MSVC)
  add_compile_options(/O2 /MP4)
else()
  add_compile_options(-O2)
endif()
include(FetchContent)

foreach(part ZLIB BZIP2 PNG HARFBUZZ BROTLI)
  set(FT_DISABLE_${part} ON CACHE BOOL "" FORCE)
endforeach()
FetchContent_Declare(freetype
  URL https://github.com/freetype/freetype/archive/refs/tags/VER-2-14-3.tar.gz
  URL_HASH SHA256=dc49de6b01a266eef4876a4dd34d9842c475d3e28ff2eff63bd2fb760ab56261
  OVERRIDE_FIND_PACKAGE)
FetchContent_MakeAvailable(freetype)
if(NOT TARGET Freetype::Freetype)
  add_library(Freetype::Freetype ALIAS freetype)
endif()

set(RMLUI_SAMPLES OFF CACHE BOOL "" FORCE)
set(RMLUI_FONT_ENGINE "freetype" CACHE STRING "" FORCE)
FetchContent_Declare(rmlui
  URL https://github.com/mikke89/RmlUi/archive/refs/tags/6.3.tar.gz
  URL_HASH SHA256=d977298bb6147610e5984d5db85ddf284020d655a8713913f6982074f1dbdede)
FetchContent_MakeAvailable(rmlui)
# As in the C++ client: capitals of accented Latin-1 letters, which RmlUi does not know.
set(text_file ${rmlui_SOURCE_DIR}/Source/Core/ElementText.cpp)
file(READ ${text_file} text)
if(NOT text MATCHES "QWNext: accented")
  string(REPLACE "character += ('A' - 'a');" "character += ('A' - 'a');\n\t\t\t\telse if (!token.empty() && token.back() == '\\xC3' && static_cast<unsigned char>(character) >= 0xA0 && static_cast<unsigned char>(character) <= 0xBE && static_cast<unsigned char>(character) != 0xB7)\n\t\t\t\t\tcharacter -= 0x20;  // QWNext: accented Latin-1 letters" text "${text}")
  if(NOT text MATCHES "QWNext: accented")
    message(FATAL_ERROR "RmlUi changed: the capitals of accented letters could not be added to ElementText.cpp")
  endif()
  file(WRITE ${text_file} "${text}")
endif()

set(client ${CMAKE_CURRENT_SOURCE_DIR}/../../../../src)
add_library(qwui_native STATIC ui.cpp ${client}/ui/charset.cpp)  # the charsets are still those of the C++ client
target_include_directories(qwui_native PRIVATE ${client} ${rmlui_SOURCE_DIR}/Source/Core/FontEngineDefault)
target_link_libraries(qwui_native PRIVATE RmlUi::RmlUi)
# One name for each library on every system and kind of build.
set_target_properties(freetype rmlui_core PROPERTIES DEBUG_POSTFIX "")
set_target_properties(freetype PROPERTIES OUTPUT_NAME freetype)
set_target_properties(rmlui_core PROPERTIES OUTPUT_NAME rmlui)
