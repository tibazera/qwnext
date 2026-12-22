# Skin download: one spectator announces skin "qwnexttest"; a second client without the file must fetch
# skins/qwnexttest.pcx from the server during the "skins" signon stage (chunked, then classic).
cd ~/qwnext-srv
PORT=27605
pkill -f "port $PORT" 2>/dev/null; sleep 0.3
mkdir -p ktx/skins
# 296x194 8-bit PCX, every pixel colour 7 (RLE runs of 63 + 1 per 296-wide row, no palette needed by the client)
python3 - <<'PY'
import struct
w, h = 296, 194
hdr = struct.pack('<BBBBHHHHHH', 10, 5, 1, 8, 0, 0, w - 1, h - 1, 72, 72) + bytes(48) + bytes([0, 1]) + struct.pack('<HH', w, 1) + bytes(58)
row = bytes([0xff, 7]) * (w // 63) + bytes([0xc0 | (w % 63), 7])
open('ktx/skins/qwnexttest.pcx', 'wb').write(hdr + row * h + bytes([12]) + bytes(768))
PY
cp ktx/skins/qwnexttest.pcx ktx/skins/qwnextlate.pcx  # for the late joiner; the server lists files at start
${SRV:-./ezquakesv} -port $PORT -progtype 1 -game ktx +set allow_download 1 +set allow_download_skins 1 +map dm6 > skinsrv.log 2>&1 &
sleep 2
timeout 60 ~/qwnext-build/qwnext-spectate 127.0.0.1:$PORT --duration 50 --basedir ~/qwnext-srv --name skinholder --skin qwnexttest > ~/skinholder.log 2>&1 &
sleep 4
for mode in "" "--no-chunked"; do
  rm -rf ~/qwnext-sk; mkdir -p ~/qwnext-sk/id1 ~/qwnext-sk/ktx/maps; cp ~/qwnext-srv/id1/pak0.pak ~/qwnext-sk/id1/; cp ~/qwnext-srv/id1/maps/dm6.bsp ~/qwnext-sk/ktx/maps/
  timeout 40 ~/qwnext-build/qwnext-spectate 127.0.0.1:$PORT --duration 8 --basedir ~/qwnext-sk $mode > ~/skindl.log 2>&1; echo "mode=[$mode] exit=$?"
  grep -E "download|begin sent|active" ~/skindl.log | grep -v stuff | head -6
  cmp ~/qwnext-sk/ktx/skins/qwnexttest.pcx ~/qwnext-srv/ktx/skins/qwnexttest.pcx && echo "SKIN DOWNLOAD: PASS$mode"
done
# a skin the server does not have: logged, the signon goes on
timeout 60 ~/qwnext-build/qwnext-spectate 127.0.0.1:$PORT --duration 20 --basedir ~/qwnext-srv --name ghost --skin nosuchskin > /dev/null 2>&1 &
sleep 3
timeout 40 ~/qwnext-build/qwnext-spectate 127.0.0.1:$PORT --duration 6 --basedir ~/qwnext-sk > ~/skindl.log 2>&1
grep -E "nosuchskin|active" ~/skindl.log | grep -v stuff | head -4
grep -q "active: receiving" ~/skindl.log && echo "MISSING SKIN: PASS"
# a player who joins after our signon: the skin is fetched while active, with no second "begin"
rm -rf ~/qwnext-sk/ktx/skins
timeout 40 ~/qwnext-build/qwnext-spectate 127.0.0.1:$PORT --duration 12 --basedir ~/qwnext-sk > ~/skinlate.log 2>&1 &
sleep 4
timeout 30 ~/qwnext-build/qwnext-spectate 127.0.0.1:$PORT --duration 8 --basedir ~/qwnext-srv --name latecomer --skin qwnextlate > /dev/null 2>&1 &
wait %3 2>/dev/null; sleep 9
grep -E "qwnextlate|begin sent" ~/skinlate.log | grep -v stuff | head -4
[ "$(grep -c 'begin sent' ~/skinlate.log)" = 1 ] && cmp ~/qwnext-sk/ktx/skins/qwnextlate.pcx ktx/skins/qwnextlate.pcx && echo "LATE SKIN: PASS"
pkill -f "port $PORT"; pkill -f "name skinholder"; pkill -f "name ghost"; pkill -f "name latecomer"
