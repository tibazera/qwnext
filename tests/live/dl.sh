# Map download: client basedir has no maps, the server must send dm6 (chunked, then classic).
cd ~/qwnext-srv
pkill -f "port 27604" 2>/dev/null; sleep 0.3
${SRV:-./ezquakesv} -port 27604 -progtype 1 -game ktx +set allow_download 1 +set allow_download_maps 1 +map dm6 > dlsrv.log 2>&1 &
sleep 2
for mode in "" "--no-chunked"; do
  rm -rf ~/qwnext-cl; mkdir -p ~/qwnext-cl/id1; cp ~/qwnext-srv/id1/pak0.pak ~/qwnext-cl/id1/
  timeout 90 ~/qwnext-build/qwnext-spectate 127.0.0.1:27604 --duration 40 --basedir ~/qwnext-cl --record ~/dl$mode.qwd $mode > ~/dl.log 2>&1; echo "mode=[$mode] exit=$?"
  grep -E "download|checksum|active|RESULT" ~/dl.log | grep -v stuff
  cmp ~/qwnext-cl/ktx/maps/dm6.bsp ~/qwnext-srv/id1/maps/dm6.bsp && echo "file identical"
done
pkill -f "port 27604"