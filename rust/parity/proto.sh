#!/bin/bash
# Compares the Rust protocol with the C++ one: the same packets through both, and the whole state after each one.
# Usage: rust/parity/proto.sh [SEED] [SESSIONS] [QWD...]    Needs g++ and cargo.
set -euo pipefail
cd "$(dirname "$0")/.."
seed=${1:-1} sessions=${2:-400}
shift $(($# < 2 ? $# : 2))
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
g++ -std=c++20 -O1 -I../src parity/proto.cpp ../src/proto/svc.cpp ../src/proto/checksum.cpp -o "$work/cpp" &
cargo build --quiet --release --locked -p qwcore --examples
wait $!
bin=${CARGO_TARGET_DIR:-target}/release/examples
"$bin/proto_corpus" "$seed" "$sessions" "$work/corpus" "$@"
"$work/cpp" "$work/corpus" >"$work/cpp.txt" &
"$bin/proto_state" "$work/corpus" >"$work/rust.txt"
wait $!
if cmp -s "$work/cpp.txt" "$work/rust.txt"; then
    echo "same: $(grep -c ' P read ' "$work/rust.txt") packets read and $(grep -c ' P refused ' "$work/rust.txt") refused, $(grep -vc ' P ' "$work/rust.txt") other records, seed $seed"
    exit
fi
record=$(diff "$work/cpp.txt" "$work/rust.txt" | sed -n '2s/^[<>] \([0-9]*\) .*/\1/p' || true)
echo "different from record $record on, seed $seed:"
"$work/cpp" "$work/corpus" "$record" >"$work/a" # the text that the sums of that record were made of
"$bin/proto_state" "$work/corpus" "$record" >"$work/b"
{ diff "$work/a" "$work/b" || true; } | cut -c1-400 | sed -n 1,20p
exit 1
