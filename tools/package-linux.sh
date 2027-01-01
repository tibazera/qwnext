#!/bin/sh
# Linux package: dist/qwnext-linux64.tar.gz with the program, the qwnext/ folder (ui, maps, server, configs) and the README.
# SDL3, FreeType and the C++ library go inside the program, so it needs only glibc, the Vulkan loader and the system's sound and
# window libraries, which SDL opens when it starts. Run it on the oldest system to be served: glibc only looks backwards
# (CI uses Ubuntu 22.04: glibc 2.35, so the Steam Deck and distributions since 2022).
# Usage: tools/package-linux.sh [WORKDIR]   needs git, curl, cmake, ninja, gcc 12 (CC and CXX), glslangValidator, libvulkan-dev and
# the X11, Wayland, ALSA, PulseAudio and PipeWire headers that SDL builds with.
set -e
cd "$(dirname "$0")/.."
root=$(pwd)
work=${1:-$(mktemp -d)}
mkdir -p "$work"
work=$(cd "$work" && pwd)
export CC=${CC:-gcc} CXX=${CXX:-g++}

fetch() {  # NAME URL SHA256: into $work/NAME
  [ -d "$work/$1" ] && return
  curl -fsSL "$2" -o "$work/$1.tar.gz"
  echo "$3  $work/$1.tar.gz" | sha256sum -c - >/dev/null
  mkdir "$work/$1.new"
  tar xzf "$work/$1.tar.gz" -C "$work/$1.new" --strip-components=1
  mv "$work/$1.new" "$work/$1"
}
build() {  # NAME OPTIONS: installs into $work/libs
  name=$1; shift
  cmake -S "$work/$name" -B "$work/b_$name" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$work/libs" -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=OFF "$@" > "$work/$name.log"
  cmake --build "$work/b_$name" >> "$work/$name.log"
  cmake --install "$work/b_$name" >> "$work/$name.log"
}
# The same SDL as in the Windows program: address and sum are in CMakeLists.txt.
fetch sdl "$(sed -n 's/^ *URL \(.*SDL3-.*\)$/\1/p' CMakeLists.txt)" "$(sed -n '/URL .*SDL3-/{n;s/.*SHA256=\([0-9a-f]*\).*/\1/p;}' CMakeLists.txt)"
fetch freetype https://github.com/freetype/freetype/archive/refs/tags/VER-2-13-3.tar.gz bc5c898e4756d373e0d991bab053036c5eb2aa7c0d5c67e8662ddc6da40c4103
build sdl -DSDL_SHARED=OFF -DSDL_STATIC=ON -DSDL_TEST_LIBRARY=OFF -DSDL_CAMERA=OFF -DSDL_GPU=OFF -DSDL_RENDER=OFF
build freetype -DFT_DISABLE_ZLIB=ON -DFT_DISABLE_BZIP2=ON -DFT_DISABLE_PNG=ON -DFT_DISABLE_HARFBUZZ=ON -DFT_DISABLE_BROTLI=ON
cmake -S . -B "$work/b_qwnext" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_PREFIX_PATH="$work/libs" -DCMAKE_EXE_LINKER_FLAGS="-static-libstdc++ -static-libgcc" > "$work/qwnext.log"
cmake --build "$work/b_qwnext" --target qwnext >> "$work/qwnext.log"
[ -d "$work/b_qwnext/server" ] || sh tools/build-server.sh "$work/b_qwnext" "$work/server" >> "$work/qwnext.log"

out="$work/pack/qwnext-linux64"
rm -rf "$work/pack"
mkdir -p "$out/qwnext/configs" "$out/qwnext/textures" "$out/qwnext/progs" "$out/qwnext/demos" "$out/qwnext/screenshots" dist
strip -o "$out/qwnext.x86_64" "$work/b_qwnext/qwnext"
cp -r ui art/camquake docs/CREDITS-camquake.txt "$out/qwnext/"
mkdir -p "$out/qwnext/textures/charsets"
cp ui/charsets/*.png "$out/qwnext/textures/charsets/"
mkdir -p "$out/qwnext/arte-v2"
curl -fsSL https://github.com/tibazera/qwnext/releases/download/arte-v2/qwnext-arte.zip -o "$out/qwnext/arte-v2/qwnext-arte.zip"
echo '13e714942697833b7b773a2a7aa889e4e0c9c226e17b492a1be248d0ebd02dfc  '"$out/qwnext/arte-v2/qwnext-arte.zip" | sha256sum -c -
printf 'download\n' > "$out/qwnext/art-download.txt"
cp -r "$work/b_qwnext/server" "$out/qwnext/server"
cp docs/LEIAME-pasta.txt "$out/qwnext/LEIAME.txt"
cp docs/LICENSE-mvdz.txt "$out/qwnext/"
cp docs/README-linux.txt "$out/README.txt"
cp tools/import_maps.py "$out/qwnext/import-maps.py"
tar czf "$root/dist/qwnext-linux64.tar.gz" -C "$work/pack" qwnext-linux64
extra=$(ldd "$out/qwnext.x86_64" | grep -vE 'linux-vdso|ld-linux|libc\.so|libm\.so|libvulkan\.so|libdl|libpthread|librt' || true)
[ -z "$extra" ] || { echo "the program needs more than it should:" >&2; echo "$extra" >&2; exit 1; }
ls -la "$root/dist/qwnext-linux64.tar.gz"
