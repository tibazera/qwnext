cd ~/qwnext-srv
pkill -f "ezquakesv -port 27600" 2>/dev/null; sleep 0.5
nohup ./ezquakesv -port 27600 -progtype 1 -game ktx +map dm6 > ezsv.log 2>&1 &
sleep 2
~/qwnext-build/qwnext-spectate 127.0.0.1:27600 --duration ${DUR:-20} --basedir ~/qwnext-srv --record ~/m1.qwd > ~/m1.log 2>&1
grep RESULT ~/m1.log; ls -la ~/m1.qwd
[ -n "$DEMO_DIR" ] && cp ~/m1.qwd "$DEMO_DIR/"  # optional: folder that receives the demo
pkill -f "ezquakesv -port 27600"