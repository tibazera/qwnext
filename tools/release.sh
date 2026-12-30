#!/bin/sh
# What a release needs, in dist/release: the Windows and the Linux package, each with the list its clients read to update
# themselves (update.txt, update-linux.txt). The Linux one is what CI built from the pushed HEAD: push, and wait for it.
# Raise the version in CMakeLists.txt and build build/win first. Usage: tools/release.sh "one line about it" [--publish]
# --publish creates the GitHub release vVERSION with all of them; everybody's client then takes it.
# Art packs stay on the pinned arte-v2 release; the installer carries the essential one.
set -e
notes=${1:?usage: tools/release.sh NOTES [--publish]}
publish=${2:-}
version=$(sed -n 's/^project(qwnext VERSION \([0-9.]*\).*/\1/p' CMakeLists.txt)
grep -aq "QWNext $version, " build/win/qwnext.exe || { echo "build/win/qwnext.exe is not version $version: build it" >&2; exit 1; }
head=$(git rev-parse HEAD)
run=$(gh run list -w ci -c "$head" -e push -L 1 --json databaseId -q '.[0].databaseId')
[ -n "$run" ] || { echo "CI has no run of this commit: push it" >&2; exit 1; }
sh tools/package-win.sh >/dev/null
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/package-installer.ps1
rm -rf dist/release
mkdir -p dist/release
gh run download "$run" -n qwnext-linux64 -D dist/release || { echo "no Linux package of this commit yet: wait for CI" >&2; exit 1; }
tar xzOf dist/release/qwnext-linux64.tar.gz qwnext-linux64/qwnext.x86_64 | grep -aq "QWNext $version, " || { echo "the Linux package is not version $version" >&2; exit 1; }
cp dist/qwnext-win64.zip dist/release/
list() {  # PACKAGE LIST
  printf 'version %s\nfile %s\nsize %s\nsha256 %s\nnotes %s\n' "$version" "$1" "$(stat -c %s "dist/release/$1")" "$(sha256sum "dist/release/$1" | cut -c1-64)" "$notes" > "dist/release/$2"
  cat "dist/release/$2"
}
list qwnext-win64.zip update.txt
list qwnext-linux64.tar.gz update-linux.txt
cp dist/QWNext-Setup.exe dist/release/
cp tools/install-linux.sh dist/release/
set -- dist/release/QWNext-Setup.exe dist/release/qwnext-win64.zip dist/release/update.txt dist/release/qwnext-linux64.tar.gz dist/release/update-linux.txt dist/release/install-linux.sh
awk -v v="## $version" '{ sub(/\r$/, "") } /^## /{ on = $0 == v; next } on' CHANGELOG.md > dist/changes.md
[ -s dist/changes.md ] || { echo "CHANGELOG.md says nothing about $version" >&2; exit 1; }
if [ "$publish" = --publish ]; then
  [ -z "$(git status --porcelain)" ] || { echo "commit first" >&2; exit 1; }
  [ "$(git rev-parse HEAD)" = "$(git rev-parse @{u})" ] || { echo "push first: the tag is the source of what is published" >&2; exit 1; }
  gh release create "v$version" --target "$(git rev-parse HEAD)" "$@" --title "QWNext $version" --notes-file dist/changes.md
fi
