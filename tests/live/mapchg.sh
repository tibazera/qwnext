cd ~/qwnext-srv
SRV=${SRV:-./ezquakesv}; PORT=${PORT:-27600}
pkill -f "$SRV -port $PORT" 2>/dev/null; sleep 0.5
rm -f /tmp/srvfifo; mkfifo /tmp/srvfifo
( sleep 6; echo "map dm4"; sleep 6; echo "map dm2"; sleep 30 ) > /tmp/srvfifo &
$SRV -port $PORT -progtype 1 -game ktx +map dm6 < /tmp/srvfifo > srv_$PORT.log 2>&1 &
sleep 2
timeout 60 ~/qwnext-build/qwnext-spectate 127.0.0.1:$PORT --duration 18 --basedir ~/qwnext-srv > /tmp/mc.log 2>&1
grep -E "signon|RESULT|time |FAIL|error" /tmp/mc.log | tail -20
pkill -f "$SRV -port $PORT"