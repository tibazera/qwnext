#!/bin/sh
# Install the Linux release into a new directory using only the user's Quake PAKs.
set -eu
source=${1:?usage: install-linux.sh QUAKE_FOLDER EMPTY_DESTINATION [PACKAGE.tar.gz]}
target=${2:?usage: install-linux.sh QUAKE_FOLDER EMPTY_DESTINATION [PACKAGE.tar.gz]}
package=${3:-$(dirname "$0")/qwnext-linux64.tar.gz}
case $target in /|.|..|'') echo 'Choose a new destination directory' >&2; exit 1;; esac
[ ! -e "$target" ] || { echo "$target already exists" >&2; exit 1; }
[ -f "$source/id1/pak0.pak" ] && source=$source/id1
[ -f "$source/pak0.pak" ] || { echo 'pak0.pak not found' >&2; exit 1; }
[ "$(head -c 4 "$source/pak0.pak")" = PACK ] || { echo 'Invalid pak0.pak' >&2; exit 1; }
if [ -f "$source/pak1.pak" ]; then
  [ "$(head -c 4 "$source/pak1.pak")" = PACK ] || { echo 'Invalid pak1.pak' >&2; exit 1; }
fi
stage=$(mktemp -d "${target}.setup.XXXXXX")
trap 'rm -rf "$stage"' EXIT HUP INT TERM
tar xzf "$package" -C "$stage" --strip-components=1
[ -f "$stage/qwnext.x86_64" ] && [ -f "$stage/qwnext/ui/rml/menu.rml" ] || { echo 'Incomplete client package' >&2; exit 1; }
mkdir "$stage/id1"
cp "$source/pak0.pak" "$stage/id1/"
[ ! -f "$source/pak1.pak" ] || cp "$source/pak1.pak" "$stage/id1/"
python3 "$stage/qwnext/import-maps.py" "$source" "$stage"
mv "$stage" "$target"
trap - EXIT HUP INT TERM
printf 'Installed in %s\n' "$target"
