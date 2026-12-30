#!/bin/bash
# Compares the Rust sounds with the C++ ones: the same files read and mixed by both, and every sample to the last bit.
# Usage: rust/parity/sound.sh [SEED] [ROUNDS]    Needs g++ and cargo.
set -euo pipefail
cd "$(dirname "$0")/.."
seed=${1:-1} rounds=${2:-20}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
g++ -std=c++20 -O2 -I../src parity/sound.cpp ../src/client/sound.cpp -o "$work/cpp"
cargo build --quiet --release --locked -p qwcore --example sound_state
bin=${CARGO_TARGET_DIR:-target}/release/examples
for ((i = seed; i < seed + rounds; i++)); do
    "$bin/sound_state" "$i" 4000 "$work/steps" >"$work/rust.txt"
    "$work/cpp" "$work/steps" >"$work/cpp.txt"
    if ! cmp -s "$work/cpp.txt" "$work/rust.txt"; then
        echo "different with seed $i:"
        { diff "$work/cpp.txt" "$work/rust.txt" || true; } | cut -c1-300 | sed -n 1,20p
        exit 1
    fi
done
echo "same: $rounds rounds of 40 files and 4000 steps, from seed $seed"
