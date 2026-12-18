#!/bin/sh
# M2 A1: the window client spectates a live dm6 and its last frame (read back through the same draw path, HUD
# included) shows the map from inside and the HUD bar. Needs the WSL test server (~/qwnext-srv) and xvfb.
# CHANGE_TO=dm4: the server changes map after 6 s (A4) and the captured frame must be the new map.
set -e
SRV=${SRV:-./ezquakesv}; PORT=${PORT:-27615}
BASE=${BASE:-$HOME/qwnext-live-base}
BUILD=${BUILD:-$HOME/qwnext-build}
OUT=/tmp/a1_window.ppm
cd ~/qwnext-srv
pkill -f "$SRV -port $PORT" 2>/dev/null || true; sleep 0.5
EXPECT=dm6; FIRST=""
if [ -n "$CHANGE_TO" ]; then
    EXPECT=$CHANGE_TO
    FIRST="--selftest-capture-first maps/$CHANGE_TO.bsp"  # the first frame of the new map, not the last one
    rm -f /tmp/a1fifo; mkfifo /tmp/a1fifo
    ( sleep 8; echo "map $CHANGE_TO"; sleep 20 ) > /tmp/a1fifo &
    $SRV -port $PORT -progtype 1 -game ktx +map dm6 < /tmp/a1fifo > srv_$PORT.log 2>&1 &
else
    $SRV -port $PORT -progtype 1 -game ktx +map dm6 < /dev/null > srv_$PORT.log 2>&1 &
fi
sleep 2
rm -f "$OUT"
log=$(timeout 60 xvfb-run -a "$BUILD/qwnext" --basedir "$BASE" --connect 127.0.0.1:$PORT --validation --selftest ${SECONDS_RUN:-14} \
      --selftest-capture "$OUT" $FIRST --size 640x360 2>&1) || { echo "$log" | tail -5; pkill -f "$SRV -port $PORT"; exit 1; }
pkill -f "$SRV -port $PORT" || true
echo "$log" | grep -E "captured|PASS|dropped"
if [ -n "$CHANGE_TO" ]; then
    echo "$log" | grep -q "map dropped while the next one signs on" || { echo "FAIL: old map not dropped during the change"; exit 1; }
    echo "$log" | grep -q "first frame" || { echo "FAIL: no first frame of $CHANGE_TO"; exit 1; }
fi
echo "$log" | grep -q "captured 640x360 to $OUT (map maps/$EXPECT.bsp" || { echo "FAIL: no $EXPECT capture"; exit 1; }
python3 - "$OUT" <<'EOF'
import sys
d = open(sys.argv[1], 'rb').read()
w, h = 640, 360
px = d[len(d) - w * h * 3:]
def at(x, y): o = (y * w + x) * 3; return tuple(px[o:o + 3])
# Geometry: the view above the HUD is a textured, lit room, not a clear colour.
colours = {at(x, y) for y in range(0, h - 60, 3) for x in range(0, w, 3)}
dark = sum(1 for y in range(0, h - 60, 3) for x in range(0, w, 3) if max(at(x, y)) < 8)
total = len(range(0, h - 60, 3)) * len(range(0, w, 3))
# HUD: the accent line (40,170,230) across the top of the bar, near the bottom of the frame.
accent = [y for y in range(h - 60, h) if sum(1 for x in range(0, w, 8) if abs(at(x, y)[0] - 40) <= 3 and abs(at(x, y)[1] - 170) <= 3 and abs(at(x, y)[2] - 230) <= 3) > (w // 8) * 0.9]
print(f"view colours {len(colours)}, near-black {dark}/{total}, HUD accent rows {accent}")
ok = len(colours) > 200 and dark < total * 0.5 and accent
print("A1 WINDOW: PASS" if ok else "A1 WINDOW: FAIL")
sys.exit(0 if ok else 1)
EOF
