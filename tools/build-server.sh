#!/bin/sh
# Builds the server of the console command `map` into DIR/server: MVDSV and KTX, both GPLv2, from QW-Group's sources.
# Usage: tools/build-server.sh DIR [WORKDIR]   (DIR = the folder of the qwnext program; needs git, cmake, ninja, gcc)
set -e
mvdsv=3333323a09080a1e181cdddd13fda863f0bf2e6c
ktx=dc86daa034becb152b5cfd4c556636eb6348bbb8
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
out=$(cd "$1" && pwd)/server
work=${2:-$(mktemp -d)}
mkdir -p "$work" "$out/qwnext-ktx"
cd "$work"
for p in mvdsv ktx; do
  [ -d $p ] || git clone -q --recurse-submodules https://github.com/QW-Group/$p.git
  git -C $p checkout -q "$(eval echo \$$p)"
  git -C $p submodule update -q --init --recursive
  static=
  case "$(uname -s)" in MINGW*|MSYS*) static=-static ;; esac
  cmake -S $p -B b_$p -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_COMPILER=gcc -DGIT_SUBMODULE=OFF \
    -DCMAKE_DISABLE_FIND_PACKAGE_CURL=ON -DCMAKE_EXE_LINKER_FLAGS=$static -DCMAKE_SHARED_LINKER_FLAGS=$static > b_$p.log
  cmake --build b_$p -j 4 >> b_$p.log
done
cp b_mvdsv/mvdsv.exe "$out/" 2>/dev/null || cp b_mvdsv/mvdsv "$out/"
cp -r ktx/resources/example-configs/ktx/. "$out/qwnext-ktx/"
cp b_ktx/qwprogs.* "$out/qwnext-ktx/"
cp "$here/server.cfg" "$out/qwnext-ktx/server.cfg"
cp mvdsv/LICENSE.md "$out/LICENSE-mvdsv.md"
cp ktx/LICENSE.md "$out/LICENSE-ktx.md"
printf 'MVDSV https://github.com/QW-Group/mvdsv %s\nKTX https://github.com/QW-Group/ktx %s\nBuilt by tools/build-server.sh of QWNext.\n' $mvdsv $ktx > "$out/SOURCE.txt"
ls -la "$out"
