#!/bin/bash
# Compares the playback of demos in Rust with the C++ one: the same files through both, and the whole state after each step,
# with the clock of the items; then the moments of each.
# Usage: rust/parity/demo.sh STEP FILE.mvd|FILE.qwd...    Needs g++, cargo and the folder of stb_image.h in STB.
# STEP: seconds of the demo between two states, as 0.1. Not in the CI: the repository has no demos.
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
step=$1
shift
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
echo '#define STB_IMAGE_IMPLEMENTATION
#include <stb_image.h>' >"$work/stb.cpp"
src=$here/../src
g++ -std=c++20 -O2 -w -I"$src" -I"${STB:?the folder of stb_image.h}" "$here/parity/demo.cpp" "$work/stb.cpp" \
    "$src"/demo/{player,qwd,item_clock,moments}.cpp "$src"/client/obituary.cpp "$src"/net/{qtv,udp}.cpp "$src"/proto/{svc,checksum}.cpp -pthread -o "$work/cpp" &
(cd "$here" && cargo build --quiet --release --locked -p qwcore --examples)
wait $!
rust=${CARGO_TARGET_DIR:-$here/target}/release/examples/demo_state
"$work/cpp" "$step" -1 "$@" >"$work/cpp.txt" &
"$rust" "$step" -1 "$@" >"$work/rust.txt"
wait $!
if cmp -s "$work/cpp.txt" "$work/rust.txt"; then
    echo "same: $# demos, $(wc -l <"$work/rust.txt") states, $(grep -c ' refused ' "$work/rust.txt" || true) demos refused before their end"
    exit
fi
record=$(diff "$work/cpp.txt" "$work/rust.txt" | sed -n '2s/^[<>] \([0-9]*\) .*/\1/p' || true)
echo "different from line $record on:"
"$work/cpp" "$step" "$record" "$@" >"$work/a"
"$rust" "$step" "$record" "$@" >"$work/b"
{ diff "$work/a" "$work/b" || true; } | cut -c1-400 | sed -n 1,20p
exit 1
