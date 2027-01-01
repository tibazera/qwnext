#!/bin/sh
# Builds KTX (GPLv2, QW-Group), the game of the console command `map`, into DIR/server. The server itself, MVDSV, is inside the program (CMakeLists.txt).
# Usage: tools/build-server.sh DIR [WORKDIR]   (DIR = the folder of the qwnext program; needs git, cmake, ninja, gcc)
set -e
ktx=dc86daa034becb152b5cfd4c556636eb6348bbb8
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
out=$(cd "$1" && pwd)/server
work=${2:-$(mktemp -d)}
mkdir -p "$work" "$out/qwnext-ktx"
cd "$work"
for p in ktx; do
  [ -d $p ] || git clone -q --recurse-submodules https://github.com/QW-Group/$p.git
  git -C $p checkout -q "$(eval echo \$$p)"
  git -C $p submodule update -q --init --recursive
  static=
  case "$(uname -s)" in MINGW*|MSYS*) static=-static ;; esac
  cmake -S $p -B b_$p -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_COMPILER=gcc -DGIT_SUBMODULE=OFF \
    -DCMAKE_DISABLE_FIND_PACKAGE_CURL=ON -DCMAKE_EXE_LINKER_FLAGS=$static -DCMAKE_SHARED_LINKER_FLAGS=$static > b_$p.log
  cmake --build b_$p -j 4 >> b_$p.log
done
cp -r ktx/resources/example-configs/ktx/. "$out/qwnext-ktx/"
cp b_ktx/qwprogs.* "$out/qwnext-ktx/"
cp "$here/server.cfg" "$out/qwnext-ktx/server.cfg"
mkdir -p "$out/qwnext-ktx/configs/usermodes"
for map in maphub_next maphub_v2; do cp "$here/server-maphub.cfg" "$out/qwnext-ktx/configs/usermodes/$map.cfg"; done
cp ktx/LICENSE.md "$out/LICENSE-ktx.md"
printf 'KTX https://github.com/QW-Group/ktx %s\nBuilt by tools/build-server.sh of QWNext. The server, MVDSV, is inside qwnext.exe.\n' $ktx > "$out/SOURCE.txt"
ls -la "$out"
