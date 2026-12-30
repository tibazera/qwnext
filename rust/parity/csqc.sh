#!/bin/bash
# Compares the Rust virtual machine of client modules with the C++ one: the same modules run by both, and all of their memory
# to the last bit after every call. Usage: rust/parity/csqc.sh [SEED] [ROUNDS] [MODULE.dat]...    Needs g++ and cargo.
set -euo pipefail
cd "$(dirname "$0")/.."
seed=${1:-1} rounds=${2:-10}
shift $(($# > 2 ? 2 : $#))
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
g++ -std=c++20 -O2 -I../src parity/csqc.cpp ../src/csqc/{vm,builtins}.cpp -o "$work/cpp"
cargo build --quiet --release --locked -p qwcore --example csqc_corpus --example csqc_state
bin=${CARGO_TARGET_DIR:-target}/release/examples
compare() {
    "$work/cpp" "$@" >"$work/cpp.txt"
    "$bin/csqc_state" "$@" >"$work/rust.txt"
    if ! cmp -s "$work/cpp.txt" "$work/rust.txt"; then
        echo "different:"
        { diff "$work/cpp.txt" "$work/rust.txt" || true; } | cut -c1-300 | sed -n 1,20p
        exit 1
    fi
    echo "same: $# modules, $(grep -c ' done ' "$work/cpp.txt") calls that ended, $(grep -c ' fault' "$work/cpp.txt") that did not"
}
for ((i = seed; i < seed + rounds; i++)); do
    rm -rf "$work/corpus"
    mkdir "$work/corpus"
    "$bin/csqc_corpus" "$i" 150 "$work/corpus"
    compare "$work"/corpus/*
done
compare ../tests/csqc/host.dat "$@"
