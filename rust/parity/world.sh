#!/bin/bash
# Compares the Rust maps and movement with the C++ ones: the same maps, traces and commands through both, and every number
# they give, to the last bit.
# Usage: rust/parity/world.sh [SEED] [RUNS] [BSP...]    Needs g++ and cargo. Without maps it makes some up.
set -euo pipefail
cd "$(dirname "$0")/.."
seed=${1:-1} runs=${2:-20}
shift $(($# < 2 ? $# : 2))
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# of vfs.cpp only what works on the bytes of a map is called; its archives need stb_image, which is left out
g++ -std=c++20 -O2 -ffunction-sections -fdata-sections -Wl,--gc-sections -I../src -Iparity/stub parity/world.cpp \
    ../src/world/pmove.cpp ../src/world/bsp.cpp ../src/fs/vfs.cpp ../src/proto/checksum.cpp -o "$work/cpp" &
cargo build --quiet --release --locked -p qwcore --examples
wait $!
bin=${CARGO_TARGET_DIR:-target}/release/examples
if [ $# = 0 ]; then
    "$bin/world_corpus" "$seed" 60 "$work"
    set -- "$work"/*.bsp
fi
"$work/cpp" "$seed" "$runs" "$@" >"$work/cpp.txt" &
"$bin/world_state" "$seed" "$runs" "$@" >"$work/rust.txt"
wait $!
if cmp -s "$work/cpp.txt" "$work/rust.txt"; then
    count() { grep -c " $1 [0-9a-f]*$" "$work/rust.txt" || true; }
    echo "same: $# maps, $(count load) loaded; $(($(count run) * 256)) commands, $(($(count traces) * 80)) traces;" \
        "$(count damaged) damaged maps read and $(count refused) refused, seed $seed"
    exit
fi
record=$(diff "$work/cpp.txt" "$work/rust.txt" | sed -n '2s/^[<>] \([0-9]*\) .*/\1/p' || true)
echo "different at $(sed -n "$((record + 1))p" "$work/cpp.txt" | cut -d' ' -f1-3), seed $seed:"
"$work/cpp" "$seed" "$runs" "-$record" "$@" >"$work/a"
"$bin/world_state" "$seed" "$runs" "-$record" "$@" >"$work/b"
{ diff "$work/a" "$work/b" || true; } | sed -n 1,20p
exit 1
