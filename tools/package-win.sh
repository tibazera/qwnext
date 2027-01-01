#!/bin/sh
# Windows package: qwnext.exe (stripped), the qwnext/ folder (ui, server, configs) and the README in dist/qwnext-win64.zip.
# Run from the repo root in MSYS2/Git Bash after building build/win (vulkan-1.dll comes with the GPU driver).
# Usage: tools/package-win.sh [ART [ranger]]   ART: a qwnext/ folder with our art (textures, progs, maps, env, arsenal). With it the package is
# dist/qwnext-full.zip and brings the clean settings of tools/clean.cfg: everything new, at the maximum.
# "ranger" adds the player body made from Chereptor's model (docs/CREDITS-ranger.txt); without it Quake's own body is used.
set -e
art=$1
out=dist/qwnext-win64
[ -z "$art" ] || out=dist/qwnext-full
rm -rf "$out" "$out.zip"
mkdir -p "$out/qwnext/configs" "$out/qwnext/textures" "$out/qwnext/progs" "$out/qwnext/demos" "$out/qwnext/screenshots"
strip -o "$out/qwnext.exe" build/win/qwnext.exe
cp -r ui "$out/qwnext/ui"
cp -r art/camquake "$out/qwnext/"
cp docs/CREDITS-camquake.txt "$out/qwnext/"
mkdir -p "$out/qwnext/textures/charsets"
cp ui/charsets/*.png "$out/qwnext/textures/charsets/"
cp docs/LEIAME-pasta.txt "$out/qwnext/LEIAME.txt"
cp docs/LICENSE-mvdz.txt "$out/qwnext/"
if [ -d build/win/server ]; then cp -r build/win/server "$out/qwnext/server"; fi  # tools/build-server.sh build/win
cp docs/LEIAME-piloto.txt "$out/LEIAME.txt"
cp docs/README-pilot.txt "$out/README.txt"
if [ -n "$art" ]; then
  for d in textures progs maps env arsenal; do mkdir -p "$out/qwnext/$d"; cp -r "$art/$d/." "$out/qwnext/$d/"; done
  if [ "$2" = ranger ]; then
    mkdir -p "$out/qwnext/new"; cp -r "$art/new/." "$out/qwnext/new/"
  else
    rm -rf "$out/qwnext/progs/players" "$out/qwnext/progs/w_axe.md3" "$out"/qwnext/textures/models/player_0*
  fi
  rm -f "$out/qwnext/new/progs/player.md3" "$out/qwnext/new/progs/vwplayer.md3" "$out"/qwnext/new/textures/models/player_0*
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
