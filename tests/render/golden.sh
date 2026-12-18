#!/bin/sh
set -eu

case $#:$* in
    0:|1:--bless) ;;
    *) echo "Usage: $0 [--bless]" >&2; exit 2 ;;
esac

script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
view=${QWNEXT_VIEW:-"$script_dir/../../build/qwnext-view"}
work_dir=$(mktemp -d "${TMPDIR:-/tmp}/qwnext-golden.XXXXXX")
trap 'status=$?; if [ "$status" -eq 0 ]; then rm -rf -- "$work_dir"; else printf "GOLDEN: FAIL, captures kept in %s\n" "$work_dir" >&2; fi' EXIT
trap 'exit 1' HUP INT TERM

python3 "$script_dir/make_basedir.py" "$work_dir"

render() {
    "$view" --basedir "$work_dir" --map "maps/$1.bsp" --pos 0 0 0 \
        --angles 10 25 0 --size 160x120 --out "$work_dir/$2.ppm"
}

for format in bsp29 bsp2; do
    map=render-smoke
    if [ "$format" = bsp2 ]; then map=render-smoke-bsp2; fi
    render "$map" "$format"
    render "$map" "$format-repeat"
    python3 "$script_dir/check_ppm.py" "$work_dir/$format.ppm" 160 120
    cmp "$work_dir/$format.ppm" "$work_dir/$format-repeat.ppm"
    printf '%s determinism: PASS (byte-identical)\n' "$format"
done

python3 "$script_dir/regions.py" "$work_dir/bsp29.ppm" "$work_dir/bsp2.ppm" \
    "$script_dir/regions.json" --scene bsp "$@"
printf 'GOLDEN: PASS\n'
