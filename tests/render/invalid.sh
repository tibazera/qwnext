#!/bin/sh
set -eu

script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
view=${QWNEXT_VIEW:-"$script_dir/../../build/qwnext-view"}
work_dir=$(mktemp -d)
trap 'rm -rf -- "$work_dir"' EXIT
trap 'exit 1' HUP INT TERM

basedir="$work_dir/good"
no_palette="$work_dir/no-palette"
map=maps/render-smoke.bsp
stderr="$work_dir/stderr"
ppm="$work_dir/frame.ppm"
python3 "$script_dir/make_basedir.py" "$basedir"
python3 "$script_dir/make_basedir.py" "$no_palette"
rm "$no_palette/id1/gfx/palette.lmp"

python3 - "$work_dir" <<'PY'
from pathlib import Path
from struct import pack
import sys

work = Path(sys.argv[1])
maps = work / "good/id1/maps"
bsp = (maps / "render-smoke.bsp").read_bytes()
(maps / "trunc.bsp").write_bytes(bsp[:len(bsp) // 2])
(maps / "halflife.bsp").write_bytes(pack("<i", 30) + bsp[4:])

dem_read = 1
(work / "trunc.qwd").write_bytes(pack("<fBi", 0, dem_read, 8) + bytes(4))

# One packet with signon data, the model precache, and two players.
# Slot 0 supplies the camera. Slot 1 uses the missing default player model.
svc_serverdata, svc_modellist, svc_playerinfo = 11, 45, 42
packet = pack("<ii", 1, 0)  # Netchan sequence and acknowledgement.
packet += pack("<Bii", svc_serverdata, 28, 1) + b"qw\0\0Test room\0" + bytes(40)
packet += bytes((svc_modellist, 0)) + b"maps/render-smoke.bsp\0progs/player.mdl\0\0\0"
for slot in (0, 1):
    packet += pack("<BBHhhhB", svc_playerinfo, slot, 0, 0, 0, 0, 0)
(work / "missing-model.qwd").write_bytes(pack("<fBi", 0, dem_read, len(packet)) + packet)
# A 6 s version for the client (pause/resume checks need the clock to run): empty packets every 50 ms.
longer = pack("<fBi", 0, dem_read, len(packet)) + packet
for i in range(1, 121):
    longer += pack("<fBi", i * 0.05, dem_read, 8) + pack("<ii", i + 1, 0)
(work / "missing-model-long.qwd").write_bytes(longer)
# The same stream naming a damaged map: missing, truncated, foreign format (A7 in the client).
for name in ("missing", "trunc", "halflife"):
    p = packet.replace(b"maps/render-smoke.bsp", f"maps/{name}.bsp".encode())
    (work / f"map-{name}.qwd").write_bytes(pack("<fBi", 0, dem_read, len(p)) + p)
PY

run_view() {
    timeout -k 1 20 "$view" --size 160x120 --out "$ppm" "$@" >/dev/null
}

valid_run() {
    rm -f "$ppm" || return 1
    run_view --basedir "$basedir" --map "$map" --pos 0 0 0 --angles 10 25 0 || return 1
    python3 "$script_dir/check_ppm.py" "$ppm" 160 120 >/dev/null
}

fail() {
    printf 'INVALID: FAIL: %s\n' "$1" >&2
    cat "$stderr" >&2
    exit 1
}

expect_failure() {
    file=$1
    reason=$2
    shift 2
    status=0
    run_view "$@" 2>"$stderr" || status=$?
    if [ "$status" -eq 0 ] || [ "$status" -ge 124 ]; then
        fail "$file returned $status (expected a nonzero exit without a timeout or crash)"
    fi
    diagnostic=$(grep -F -- "$file" "$stderr" | grep -E -- "$reason") ||
        fail "$file stderr should name the file and the reason"
    valid_run || fail "valid render after $file failed"
    printf 'exit %s, valid render recovered: %s\n' "$status" "$diagnostic"
}

expect_failure maps/missing.bsp 'cannot read' --basedir "$basedir" --map maps/missing.bsp --pos 0 0 0
expect_failure maps/trunc.bsp 'truncat' --basedir "$basedir" --map maps/trunc.bsp --pos 0 0 0
expect_failure maps/halflife.bsp 'Half-Life|version' --basedir "$basedir" --map maps/halflife.bsp --pos 0 0 0
expect_failure trunc.qwd 'truncated dem_read' --basedir "$basedir" --demo "$work_dir/trunc.qwd"
expect_failure gfx/palette.lmp 'cannot read' --basedir "$no_palette" --map "$map" --pos 0 0 0

rm -f "$ppm"
run_view --basedir "$basedir" --demo "$work_dir/missing-model.qwd" 2>"$stderr" ||
    fail 'demo with a missing model failed to render'
diagnostic=$(grep -F 'assets: skipping progs/player.mdl:' "$stderr") ||
    fail 'missing model stderr should contain the skip warning'
python3 "$script_dir/check_ppm.py" "$ppm" 160 120 >/dev/null
valid_run || fail 'valid render after the missing model failed'
printf 'exit 0, valid render recovered: %s\n' "$diagnostic"

printf 'INVALID: PASS\n'

# A7 in one client process: every damaged source is refused through the menu path, then the good demo (whose
# player model is missing: skipped with a warning, the rest drawn) plays in the same process.
if [ -n "${QWNEXT_CLIENT:-}" ]; then
    out=$(timeout -k 1 60 xvfb-run -a "$QWNEXT_CLIENT" --basedir "$basedir" --validation --selftest 4 --size 320x200 \
        --selftest-bad "$work_dir/map-missing.qwd" --selftest-bad "$work_dir/map-trunc.qwd" \
        --selftest-bad "$work_dir/map-halflife.qwd" --selftest-bad "$work_dir/trunc.qwd" \
        --demo "$work_dir/missing-model-long.qwd" 2>&1) || { printf '%s\n' "$out"; fail "client in-process recovery"; }
    printf '%s\n' "$out" | grep -E "refused|skipping|PASS"
    [ "$(printf '%s\n' "$out" | grep -c "bad source refused")" -eq 4 ] || fail "client did not refuse all 4 bad sources"
    printf '%s\n' "$out" | grep -q "skipping progs/player.mdl" || fail "missing model not reported"
    # The menu message itself names the file and the reason (not only the test's log line).
    printf '%s\n' "$out" | grep -q "refused: .*trunc.qwd: trunc.qwd: truncated dem_read" || fail "menu message for trunc.qwd lacks the file name"
    printf '%s\n' "$out" | grep -q "refused: .*map-missing.qwd: cannot read maps/missing.bsp" || fail "menu message for map-missing.qwd lacks the map name"
    printf 'INVALID CLIENT: PASS\n'
fi
