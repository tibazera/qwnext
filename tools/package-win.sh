#!/bin/sh
# Windows pilot package: qwnext.exe (stripped), SDL3.dll, the qwnext/ folder (ui, server, configs) and the README in dist/qwnext-win64.zip.
# Run from the repo root in MSYS2/Git Bash after building build/win (vulkan-1.dll comes with the GPU driver).
set -e
out=dist/qwnext-win64
rm -rf "$out" "$out.zip"
mkdir -p "$out/qwnext/configs" "$out/qwnext/textures" "$out/qwnext/progs" "$out/qwnext/demos" "$out/qwnext/screenshots"
strip -o "$out/qwnext.exe" build/win/qwnext.exe
cp build/win/SDL3.dll "$out/"
cp -r ui "$out/qwnext/ui"
cp -r maps "$out/qwnext/maps"
cp docs/LEIAME-pasta.txt "$out/qwnext/LEIAME.txt"
if [ -d build/win/server ]; then cp -r build/win/server "$out/qwnext/server"; fi  # tools/build-server.sh build/win
cp docs/LEIAME-piloto.txt "$out/LEIAME.txt"
(cd dist && powershell -NoProfile -Command "Compress-Archive -Path qwnext-win64 -DestinationPath qwnext-win64.zip")
ls -la "$out.zip"
