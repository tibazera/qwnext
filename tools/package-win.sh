#!/bin/sh
# Windows package: qwnext.exe (stripped), SDL3.dll, the qwnext/ folder (ui, server, configs) and the README in dist/qwnext-win64.zip.
# Run from the repo root in MSYS2/Git Bash after building build/win (vulkan-1.dll comes with the GPU driver).
# Usage: tools/package-win.sh [ART]   ART: a qwnext/ folder with our art (textures, progs, maps, arsenal). With it the package is
# dist/qwnext-full.zip and brings the clean settings of tools/clean.cfg: everything new, at the maximum.
set -e
art=$1
out=dist/qwnext-win64
[ -z "$art" ] || out=dist/qwnext-full
rm -rf "$out" "$out.zip"
mkdir -p "$out/qwnext/configs" "$out/qwnext/textures" "$out/qwnext/progs" "$out/qwnext/demos" "$out/qwnext/screenshots"
strip -o "$out/qwnext.exe" build/win/qwnext.exe
cp build/win/SDL3.dll "$out/"
cp -r ui "$out/qwnext/ui"
cp -r maps "$out/qwnext/maps"
cp docs/LEIAME-pasta.txt "$out/qwnext/LEIAME.txt"
if [ -d build/win/server ]; then cp -r build/win/server "$out/qwnext/server"; fi  # tools/build-server.sh build/win
cp docs/LEIAME-piloto.txt "$out/LEIAME.txt"
cp docs/README-pilot.txt "$out/README.txt"
if [ -n "$art" ]; then
  for d in textures progs maps arsenal; do mkdir -p "$out/qwnext/$d"; cp -r "$art/$d/." "$out/qwnext/$d/"; done
  # Made from somebody else's model (docs/modulos/arte.md): not ours to hand out. Quake's own body is used instead.
  rm -rf "$out/qwnext/progs/players" "$out/qwnext/progs/w_axe.md3" "$out"/qwnext/textures/models/player_0*
  cp tools/clean.cfg "$out/qwnext/configs/qwnext.cfg"
fi
python - "$out" <<'P'
import os, sys, zipfile
out = sys.argv[1]  # Compress-Archive stops at 2 GB; pictures do not get smaller, so they are only stored
with zipfile.ZipFile(out + '.zip', 'w', zipfile.ZIP_DEFLATED) as z:
    for d, _, files in os.walk(out):
        if not files: z.write(d, os.path.relpath(d, 'dist'))
        for f in files:
            p = os.path.join(d, f)
            z.write(p, os.path.relpath(p, 'dist'), zipfile.ZIP_STORED if f.lower().endswith(('.png', '.jpg')) else None)
P
ls -la "$out.zip"
