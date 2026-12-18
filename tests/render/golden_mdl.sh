#!/bin/sh
set -eu

case $#:$* in
    0:|1:--bless) ;;
    *) echo "Usage: $0 [--bless]" >&2; exit 2 ;;
esac

script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
view=${QWNEXT_VIEW:-"$script_dir/../../build/qwnext-view"}
work_dir=$(mktemp -d "${TMPDIR:-/tmp}/qwnext-golden-mdl.XXXXXX")
trap 'status=$?; if [ "$status" -eq 0 ]; then rm -rf -- "$work_dir"; else printf "GOLDEN MDL: FAIL, captures kept in %s\n" "$work_dir" >&2; fi' EXIT
trap 'exit 1' HUP INT TERM

python3 "$script_dir/make_basedir.py" "$work_dir"

render() {
    name=$1
    shift
    "$view" --basedir "$work_dir" --size 160x120 --validation --out "$work_dir/$name.ppm" \
        "$@" >"$work_dir/$name.log" || { cat "$work_dir/$name.log"; return 1; }
    cat "$work_dir/$name.log"
}

render demo --demo "$work_dir/scene.qwd" --time 0.5 --entities
render map --map maps/render-smoke.bsp --pos 0 0 0 --angles 0 0 0
render repeat --demo "$work_dir/scene.qwd" --time 0.5 --entities

cmp "$work_dir/demo.ppm" "$work_dir/repeat.ppm"
printf 'MDL determinism: PASS (byte-identical)\n'

python3 -B - "$script_dir" "$work_dir" "$@" <<'PY'
from pathlib import Path
import json
import re
import sys

sys.path.insert(0, sys.argv[1])
from regions import check_reference_crop, read_ppm

work = Path(sys.argv[2])
bless = sys.argv[3:] == ["--bless"]
rects = json.loads((Path(sys.argv[1]) / "regions.json").read_text(encoding="utf-8"))["mdl"]
width, height, demo = read_ppm(work / "demo.ppm")
map_width, map_height, background = read_ppm(work / "map.ppm")
if (width, height) != (160, 120) or (map_width, map_height) != (width, height):
    sys.exit("expected two 160x120 PPMs")

log = (work / "demo.log").read_text(encoding="utf-8")
if "2 models drawn, validation messages 0" not in log:
    sys.exit("expected two model draws with zero validation messages")
projections = re.findall(r"^entity progs/box\.mdl origin (-?\d+ -?\d+ -?\d+) "
                         r"screen (\d+) (\d+) depth \d+$", log, re.MULTILINE)

# The fixed camera projects the two origins near (40, 60) and (120, 60).
for name, origin in (("entity", "24 12 0"), ("player", "24 -12 0")):
    x, y, w, h = rects[name]
    points = [(int(px), int(py)) for pos, px, py in projections if pos == origin]
    if len(points) != 1:
        sys.exit(f"{name}: expected one projection for origin {origin}, got {points}")
    px, py = points[0]
    if not (x <= px < x + w and y <= py < y + h):
        sys.exit(f"{name}: projection {px}, {py} is outside the expected region")

    changed = 0
    for row in range(y, y + h):
        start = 3 * (row * width + x)
        for i in range(start, start + 3 * w, 3):
            changed += any(abs(demo[i + c] - background[i + c]) > 2 for c in range(3))
    if changed < 100:
        sys.exit(f"{name}: only {changed} pixels differ from the map-only render (expected at least 100)")
    print(f"{name}: PASS (screen {px}, {py}; {changed}/{w * h} pixels differ from map-only)")

passed = True
for name, rect in rects.items():
    passed &= check_reference_crop("mdl", name, (width, height, demo), rect, bless)
sys.exit(not passed)
PY

printf 'GOLDEN MDL: PASS\n'
