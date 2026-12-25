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
printf 'version %s\nfile qwnext-win64.zip\nsha256 %s\nnotes %s\n' "$version" "$(sha256sum dist/release/qwnext-win64.zip | cut -c1-64)" "$notes" > dist/release/update.txt
cat dist/release/update.txt
if [ "$2" = --publish ]; then
  [ -z "$(git status --porcelain)" ] || { echo "commit first" >&2; exit 1; }
  gh release create "v$version" dist/release/qwnext-win64.zip dist/release/update.txt --title "QWNext $version" --notes "$notes"
fi
