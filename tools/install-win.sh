#!/bin/sh
# Puts the program of build/win (qwnext.exe, SDL3.dll, the menu and the local server) in a Quake folder; run it again to
# update. Settings, art, maps and demos there are not touched. Usage: tools/install-win.sh /c/qwnext
set -e
to=${1:?usage: tools/install-win.sh QUAKE_FOLDER}
[ -d "$to/id1" ] || { echo "$to has no id1 folder" >&2; exit 1; }
mkdir -p "$to/qwnext/configs"
strip -o "$to/qwnext-new.exe" build/win/qwnext.exe
if [ -f "$to/qwnext.exe" ]; then mv -f "$to/qwnext.exe" "$to/qwnext-old.exe"; fi  # an open client can be renamed, not replaced
mv "$to/qwnext-new.exe" "$to/qwnext.exe"
cmp -s build/win/SDL3.dll "$to/SDL3.dll" || cp build/win/SDL3.dll "$to/"
cp -r ui "$to/qwnext/"
cp -r maps "$to/qwnext/"
if [ -d build/win/server ]; then cp -r build/win/server "$to/qwnext/"; fi
cp docs/LEIAME-pasta.txt "$to/qwnext/LEIAME.txt"
echo "installed in $to"
