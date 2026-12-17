# Map change in the middle of a classic download: the transfer must be cancelled
# (no temp file left, nothing published), and the new map downloaded and loaded.
cd ~/qwnext-srv
pkill -f "port 27606" 2>/dev/null; sleep 0.3
rm -f /tmp/dlcfifo; mkfifo /tmp/dlcfifo
( sleep 8; echo "map dm4"; sleep 60 ) > /tmp/dlcfifo &
./ezquakesv -port 27606 -progtype 1 -game ktx +set allow_download 1 +set allow_download_maps 1 +map dm6 < /tmp/dlcfifo > dlcsrv.log 2>&1 &
sleep 2
rm -rf ~/qwnext-cl; mkdir -p ~/qwnext-cl/id1; cp ~/qwnext-srv/id1/pak0.pak ~/qwnext-cl/id1/
timeout 90 ~/qwnext-build/qwnext-spectate 127.0.0.1:27606 --duration 45 --basedir ~/qwnext-cl --no-chunked > ~/dlc.log 2>&1; rc=$?; echo exit=$rc
pkill -f "port 27606"
grep -E "download|reconnect|active|RESULT" ~/dlc.log | grep -v stuff
echo "files: $(find ~/qwnext-cl -name '*.bsp' -o -name '*.tmp' | sort | tr '\n' ' ')"
ok=1
[ "$rc" = 0 ] || ok=0
grep -q '^RESULT: OK' ~/dlc.log || ok=0
grep -q 'reconnect deferred' ~/dlc.log || ok=0
grep -q 'active: receiving' ~/dlc.log || ok=0
find ~/qwnext-cl -name '*.tmp' | grep -q . && ok=0
cmp -s ~/qwnext-cl/ktx/maps/dm4.bsp ~/qwnext-srv/id1/maps/dm4.bsp || ok=0
[ $ok = 1 ] && echo "DLCANCEL: PASS" || { echo "DLCANCEL: FAIL"; exit 1; }
