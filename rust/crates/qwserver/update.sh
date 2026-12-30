#!/bin/sh
# Copies the sources of MVDSV that the server needs into mvdsv/, as they are, so that the build needs no network.
# Usage: update.sh CHECKOUT   (a clone of github.com/QW-Group/mvdsv with its submodules, at the commit pinned in CMakeLists.txt)
set -e
from=$1
to=$(cd "$(dirname "$0")" && pwd)/mvdsv
pin=$(sed -n 's/.*QW-Group\/mvdsv.git GIT_TAG \([0-9a-f]*\).*/\1/p' "$to/../../../../CMakeLists.txt")
[ "$(git -C "$from" rev-parse HEAD)" = "$pin" ] || { echo "the checkout is not at $pin" >&2; exit 1; }
rm -rf "$to"
mkdir -p "$to/pcre" "$to/qwprot"
git -C "$from" archive HEAD src LICENSE.md | tar -x -C "$to"
git -C "$from/src/qwprot" archive HEAD src/protocol.h | tar -x -C "$to/qwprot"
mv "$to"/src/*.c "$to"/src/*.h "$to/"
mv "$to"/src/pcre/*.c "$to"/src/pcre/*.h "$to/pcre/"
mv "$to/qwprot/src/protocol.h" "$to/qwprot/"
rm -rf "$to/src" "$to/qwprot/src" "$to/central.c" "$to/sv_windows.c" "$to/vfs_zip.c" "$to/asm_i386.h"
echo "$pin" > "$to/COMMIT"
