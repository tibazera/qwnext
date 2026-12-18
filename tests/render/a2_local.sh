#!/bin/sh
# M2 A2/A6 on local data (not CI, D7): fixed frames of the M1 QWD pub1b.qwd, checked region by region against
# approved references (D6 tolerance: max RGB channel diff <= 2 on >= 99.5% of each region).
#   surface:   textured wall, t=41
#   entity:    nail ammo boxes (pickup BSPs), t=41
#   occlusion: where a player stands behind a wall at t=85 (the wall must win)
#   player:    a player model on screen, t=135
# Also: the same QWD at t=130 and t=135 must place a player at different positions.
# Usage: QWNEXT_VIEW=... BASE=... QWD=... sh a2_local.sh [--bless]
# --bless regenerates the references (only after looking at them: they are the approved images).
set -e
VIEW=${QWNEXT_VIEW:-$HOME/qwnext-build/qwnext-view}
BASE=${BASE:-$HOME/qwnext-view-base}
QWD=${QWD:-$HOME/pub1b.qwd}
REFS=${REFS:-$HOME/qwnext-refs/a2}
OUT=${OUT:-/tmp/qwnext-a2}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$REFS" "$OUT"
expect_sha=608ddd7c14ff74d9
sha=$(sha256sum "$QWD" | cut -c1-16)
[ "$sha" = "$expect_sha" ] || { echo "FAIL: $QWD is not the pinned pub1b.qwd ($sha)"; exit 1; }

shot() {  # time name
    "$VIEW" --basedir "$BASE" --demo "$QWD" --time "$1" --size 320x200 --validation --entities --out "$OUT/$2.ppm" > "$OUT/$2.log"
    grep -q "validation messages 0" "$OUT/$2.log" || { echo "FAIL: validation messages at t=$1"; exit 1; }
}
shot 41 t41; shot 85 t85; shot 130 t130; shot 135 t135

# Regions on the 320x200 frames (x, y, width, height), from the projected entity positions of each frame.
cat > "$OUT/t41.json" <<'EOF'
{"surface": [200, 10, 100, 60], "entity": [100, 115, 100, 40]}
EOF
cat > "$OUT/t85.json" <<'EOF'
{"occlusion": [150, 45, 30, 30]}
EOF
cat > "$OUT/t135.json" <<'EOF'
{"player": [240, 115, 80, 85]}
EOF
# The regions must hold what they claim (positions from --entities).
grep -q "maps/b_nail0.bsp .* screen 150 140" "$OUT/t41.log" || { echo "FAIL: nail box not where the entity region expects"; exit 1; }
grep -q "progs/player.mdl .* screen 164 63" "$OUT/t85.log" || { echo "FAIL: occluded player not where expected"; exit 1; }
grep -q "progs/player.mdl .* screen 285 179" "$OUT/t135.log" || { echo "FAIL: player not where the player region expects"; exit 1; }

p130=$(grep "progs/player.mdl" "$OUT/t130.log" | awk '{print $4, $5, $6}' | sort)
p135=$(grep "progs/player.mdl" "$OUT/t135.log" | awk '{print $4, $5, $6}' | sort)
[ -n "$p130" ] && [ -n "$p135" ] && [ "$p130" != "$p135" ] || { echo "FAIL: player positions did not change between t=130 and t=135"; exit 1; }
echo "player positions t=130: $p130 | t=135: $p135"

if [ "$1" = "--bless" ]; then
    for f in t41 t85 t135; do cp "$OUT/$f.ppm" "$REFS/$f.ppm"; done
    echo "A2: references regenerated in $REFS"
    exit 0
fi
for f in t41 t85 t135; do
    [ -f "$REFS/$f.ppm" ] || { echo "FAIL: no reference $REFS/$f.ppm (run with --bless after review)"; exit 1; }
    python3 "$here/regions.py" "$REFS/$f.ppm" "$OUT/$f.ppm" "$OUT/$f.json" || { echo "FAIL: $f differs (capture kept in $OUT)"; exit 1; }
done
echo "A2 LOCAL: PASS"
