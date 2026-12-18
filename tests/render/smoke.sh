#!/bin/sh
set -eu

script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
view=${QWNEXT_VIEW:-"$script_dir/../../build/qwnext-view"}
work_dir=$(mktemp -d)
trap 'rm -rf -- "$work_dir"' EXIT
trap 'exit 1' HUP INT TERM

python3 "$script_dir/make_basedir.py" "$work_dir"
width=160
height=120
VK_LOADER_LAYERS_ENABLE='*validation*' "$view" --validation \
    --basedir "$work_dir" --map maps/render-smoke.bsp --pos 0 0 0 \
    --angles 10 25 0 --size "${width}x${height}" --out "$work_dir/room.ppm"
python3 "$script_dir/check_ppm.py" "$work_dir/room.ppm" "$width" "$height"
