#!/bin/sh
# What a release needs, in dist/release: the Windows package and update.txt, which the clients read to update themselves.
# Raise the version in CMakeLists.txt and build build/win first. Usage: tools/release.sh "one line about it" [--publish]
# --publish creates the GitHub release vVERSION with both files; everybody's client then takes it.
set -e
notes=${1:?usage: tools/release.sh NOTES [--publish]}
version=$(sed -n 's/^project(qwnext VERSION \([0-9.]*\).*/\1/p' CMakeLists.txt)
grep -aq "QWNext $version, " build/win/qwnext.exe || { echo "build/win/qwnext.exe is not version $version: build it" >&2; exit 1; }
sh tools/package-win.sh >/dev/null
rm -rf dist/release
mkdir -p dist/release
cp dist/qwnext-win64.zip dist/release/
printf 'version %s\nfile qwnext-win64.zip\nsize %s\nsha256 %s\nnotes %s\n' "$version" "$(stat -c %s dist/release/qwnext-win64.zip)" "$(sha256sum dist/release/qwnext-win64.zip | cut -c1-64)" "$notes" > dist/release/update.txt
cat dist/release/update.txt
awk -v v="## $version" '{ sub(/\r$/, "") } /^## /{ on = $0 == v; next } on' CHANGELOG.md > dist/changes.md
[ -s dist/changes.md ] || { echo "CHANGELOG.md says nothing about $version" >&2; exit 1; }
if [ "$2" = --publish ]; then
  [ -z "$(git status --porcelain)" ] || { echo "commit first" >&2; exit 1; }
  [ "$(git rev-parse HEAD)" = "$(git rev-parse @{u})" ] || { echo "push first: the tag is the source of what is published" >&2; exit 1; }
  gh release create "v$version" --target "$(git rev-parse HEAD)" dist/release/qwnext-win64.zip dist/release/update.txt --title "QWNext $version" --notes-file dist/changes.md
fi
