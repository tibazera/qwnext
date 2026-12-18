#!/bin/sh
# M2 A4: record a live dm6 -> dm4 change with qwnext-spectate, then check the recording in the renderer:
# before the change qwnext-view shows dm6, after it dm4, both with clean validation.
# Needs the WSL test server (~/qwnext-srv, ezquakesv + KTX) and a render basedir with pak0 (BASE).
set -e
SRV=${SRV:-./ezquakesv}; PORT=${PORT:-27612}
BASE=${BASE:-$HOME/qwnext-live-base}
BUILD=${BUILD:-$HOME/qwnext-build}
QWD=/tmp/m2mapchg.qwd
cd ~/qwnext-srv
pkill -f "$SRV -port $PORT" 2>/dev/null || true; sleep 0.5
rm -f /tmp/srvfifo_m2; mkfifo /tmp/srvfifo_m2
( sleep 8; echo "map dm4"; sleep 30 ) > /tmp/srvfifo_m2 &
$SRV -port $PORT -progtype 1 -game ktx +map dm6 < /tmp/srvfifo_m2 > srv_$PORT.log 2>&1 &
sleep 2
timeout 60 "$BUILD/qwnext-spectate" 127.0.0.1:$PORT --duration 20 --basedir "$BASE" --record "$QWD" > /tmp/m2mapchg.log 2>&1 || { tail -5 /tmp/m2mapchg.log; exit 1; }
pkill -f "$SRV -port $PORT" || true
grep -q "map changes 1" /tmp/m2mapchg.log || { echo "FAIL: live map change not seen"; grep "time " /tmp/m2mapchg.log; exit 1; }
# Nobody plays on the test server: the camera must come from each map's own spawn point (M2-D4).
early_all=$("$BUILD/qwnext-view" --basedir "$BASE" --game ktx --demo "$QWD" --time 3 --size 160x120 --validation --out /tmp/m2a.ppm)
late_all=$("$BUILD/qwnext-view" --basedir "$BASE" --game ktx --demo "$QWD" --time 16 --size 160x120 --validation --out /tmp/m2b.ppm)
early=$(echo "$early_all" | tail -1); late=$(echo "$late_all" | tail -1)
s1=$(echo "$early_all" | grep "spawn point"); s2=$(echo "$late_all" | grep "spawn point")
echo "$s1"; echo "$s2"
[ -n "$s1" ] && [ -n "$s2" ] && [ "$s1" != "$s2" ] || { echo "FAIL: camera not placed at each map's spawn"; exit 1; }
echo "$early"; echo "$late"
case "$early" in *maps/dm6.bsp*"validation messages 0") ;; *) echo "FAIL: expected dm6 early"; exit 1;; esac
case "$late" in *maps/dm4.bsp*"validation messages 0") ;; *) echo "FAIL: expected dm4 late"; exit 1;; esac
# The same recording replayed in ONE client: the old map is dropped during the change, the first dm4 frame is
# captured, the camera sits at dm4's spawn (eye height +22) and no dm6 entity survives (scene reset).
one=$(timeout 90 xvfb-run -a "$BUILD/qwnext" --basedir "$BASE" --demo "$QWD" --validation --selftest 8 \
      --selftest-capture /tmp/m2first.ppm --selftest-capture-first maps/dm4.bsp --size 320x200 2>&1) || { echo "$one" | tail -5; exit 1; }
echo "$one" | grep -E "dropped|captured|camera|PASS"
echo "$one" | grep -q "map dropped while the next one signs on" || { echo "FAIL: dm6 not dropped in one process"; exit 1; }
echo "$one" | grep -q "(map maps/dm4.bsp, first frame" || { echo "FAIL: no first dm4 frame in one process"; exit 1; }
sx=$(echo "$s2" | sed -n 's/.*spawn point \([-0-9]*\) \([-0-9]*\) \([-0-9]*\) yaw \([-0-9]*\).*/\1 \2 \3 \4/p')
set -- $sx
want="camera $1 $2 $(($3 + 22)) yaw $4"
echo "$one" | grep -q "^qwnext: $want\$" || { echo "FAIL: first dm4 frame camera is not dm4's spawn ($want)"; exit 1; }
ents=$(echo "$one" | sed -n 's/.*first frame, \([0-9]*\) entities.*/\1/p')
late_ents=$("$BUILD/qwnext-view" --basedir "$BASE" --game ktx --demo "$QWD" --time 16 --size 160x120 --entities --out /tmp/m2c.ppm | grep -c "^entity " || true)
echo "first dm4 frame entities: $ents (dm4 at t16 on screen: $late_ents)"
# Nothing from dm6 may be drawn on dm4's first frame (its own entities arrive with later packets).
[ "$ents" = 0 ] || { echo "FAIL: $ents entities on the first dm4 frame (stale dm6 state)"; exit 1; }
echo "M2 MAPCHANGE: PASS"
