#!/bin/sh
set -eu

case $#:$* in
    0:|1:--bless) ;;
    *) echo "Usage: $0 [--bless]" >&2; exit 2 ;;
esac

script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
view=${QWNEXT_VIEW:-"$script_dir/../../build/qwnext-view"}
work_dir=$(mktemp -d "${TMPDIR:-/tmp}/qwnext-golden-d5.XXXXXX")
trap 'status=$?; if [ "$status" -eq 0 ]; then rm -rf -- "$work_dir"; else printf "GOLDEN D5: FAIL, captures kept in %s\n" "$work_dir" >&2; fi' EXIT
trap 'exit 1' HUP INT TERM

python3 "$script_dir/make_basedir.py" "$work_dir"

render() {
    name=$1
    shift
    "$view" --basedir "$work_dir" --size 160x120 --validation --entities \
        --out "$work_dir/$name.ppm" "$@" >"$work_dir/$name.log" 2>&1 ||
        { cat "$work_dir/$name.log"; return 1; }
    cat "$work_dir/$name.log"
}

render map --map maps/render-far.bsp --pos 6000 0 0 --angles 0 0 0
for variant in far far-rd; do
    render "$variant" --demo "$work_dir/scene-$variant.qwd" --time 0.5 --track 0
    render "$variant-repeat" --demo "$work_dir/scene-$variant.qwd" --time 0.5 --track 0
    cmp "$work_dir/$variant.ppm" "$work_dir/$variant-repeat.ppm"
    printf '%s determinism: PASS (byte-identical)\n' "$variant"
done

python3 -B - "$script_dir" "$work_dir" "$@" <<'PY'
from pathlib import Path
import re
import sys

sys.path.insert(0, sys.argv[1])
from regions import check_reference_crop, read_ppm

work = Path(sys.argv[2])
bless = sys.argv[3:] == ["--bless"]
width, height, background = read_ppm(work / "map.ppm")
if (width, height) != (160, 120):
    sys.exit("map: expected a 160x120 PPM")

for name, models in (("map", 0), ("far", 2), ("far-repeat", 2), ("far-rd", 2), ("far-rd-repeat", 2)):
    log = (work / f"{name}.log").read_text(encoding="utf-8")
    if not re.search(rf", {models} models drawn, validation messages 0$", log, re.MULTILINE):
        sys.exit(f"{name}: expected {models} model draws with zero validation messages")

crops = []
for variant in ("far", "far-rd"):
    actual_width, actual_height, demo = read_ppm(work / f"{variant}.ppm")
    if (actual_width, actual_height) != (width, height):
        sys.exit(f"{variant}: expected a {width}x{height} PPM")
    log = (work / f"{variant}.log").read_text(encoding="utf-8")
    projections = re.findall(r"^entity progs/box\.mdl origin (-?\d+ -?\d+ -?\d+) "
                             r"screen (\d+) (\d+) depth (\d+)$", log, re.MULTILINE)

    # At x=6000, looking along +X, both origins are 24 units ahead of the camera.
    for name, origin, (x, y, w, h) in (
        ("entity", "6024 12 0", (20, 44, 40, 32)),
        ("player", "6024 -12 0", (100, 44, 40, 32)),
    ):
        label = f"{variant} {name}"
        points = [(int(px), int(py), int(depth)) for pos, px, py, depth in projections if pos == origin]
        if len(points) != 1:
            sys.exit(f"{label}: expected one projection for origin {origin}, got {points}")
        px, py, depth = points[0]
        if depth != 24 or not (x <= px < x + w and y <= py < y + h):
            sys.exit(f"{label}: unexpected projection ({px}, {py}) at depth {depth}")

        changed = 0
        for row in range(y, y + h):
            start = 3 * (row * width + x)
            for i in range(start, start + 3 * w, 3):
                changed += any(abs(demo[i + c] - background[i + c]) > 2 for c in range(3))
        if changed < 100:
            sys.exit(f"{label}: only {changed} pixels differ from the map-only render (expected at least 100)")
        print(f"{label}: PASS (origin {origin}; screen {px}, {py}; {changed}/{w * h} pixels differ from map-only)")
        crops.append((variant, name, (width, height, demo), (x, y, w, h)))

passed = True
for variant, name, image, rect in crops:
    passed &= check_reference_crop(variant, name, image, rect, bless)
sys.exit(not passed)
PY

printf 'GOLDEN D5: PASS (extended coordinates and replacement deltas)\n'
