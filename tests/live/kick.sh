#!/bin/sh
# Map check at signon: a client whose copy differs only in vis data gets in (maps vised again for clear water),
# one with another map is refused, and the refusal must leave the client running in the menu, not crash it.
# Needs the WSL test server (~/qwnext-srv, SRV=./mvdsv for MVDSV) with the GPL maps and a basedir with pak0 (BASE).
set -e
SRV=${SRV:-./ezquakesv}; PORT=${PORT:-27618}
BASE=${BASE:-$HOME/qwnext-live-base}
BUILD=${BUILD:-$HOME/qwnext-build}
D=$(mktemp -d -p "$HOME"); trap 'pkill -f "$SRV -port $PORT" 2>/dev/null; rm -rf "$D"' EXIT
cd ~/qwnext-srv
for lump in 4 2; do  # one byte changed in the client's copy: 4 visibility, 2 textures
    mkdir -p "$D/$lump/id1/maps"; cp -L "$BASE/id1/pak0.pak" "$D/$lump/id1/"
    printf 'spectator 0\nvsync 0\nvolume 0\n' > "$D/$lump/qwnext.cfg"
    python3 -I - id1/maps/dm3.bsp "$D/$lump/id1/maps/dm3.bsp" $lump <<'EOF'
import struct, sys
b = bytearray(open(sys.argv[1], 'rb').read())
ofs, size = struct.unpack_from('<ii', b, 4 + int(sys.argv[3]) * 8)
b[ofs + size // 2] ^= 1
open(sys.argv[2], 'wb').write(b)
EOF
done
mkfifo "$D/in"
$SRV -port $PORT -progtype 1 -game ktx +map dm3 <> "$D/in" > srv_$PORT.log 2>&1 &
sleep 3
xvfb-run -a timeout 60 "$BUILD/qwnext" --basedir "$D/4" --connect 127.0.0.1:$PORT --selftest 8 --size 320x200 > "$D/vis.log" 2>&1 \
    || { echo "FAIL: map with other vis data refused"; tail -4 "$D/vis.log"; exit 1; }
code=0; xvfb-run -a timeout 8 "$BUILD/qwnext" --basedir "$D/2" --connect 127.0.0.1:$PORT --size 320x200 > "$D/other.log" 2>&1 || code=$?
grep -q "does not match" "$D/other.log" || { echo "FAIL: another map was not refused"; tail -4 "$D/other.log"; exit 1; }
[ $code = 124 ] || { echo "FAIL: client died after the refusal (exit $code)"; tail -4 "$D/other.log"; exit 1; }  # 124: still running at 8 s
echo "KICK: PASS"
