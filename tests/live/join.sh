# Joins a local KTX server as a player (qwnext-spectate --play), walks, and checks that our own origin moved.
cd ~/qwnext-srv
SRV=${SRV:-./ezquakesv}; PORT=${PORT:-27620}
pkill -f "$SRV -port $PORT" 2>/dev/null; sleep 0.5
rm -f /tmp/joinfifo; mkfifo /tmp/joinfifo
( sleep 30 ) > /tmp/joinfifo &
$SRV -port $PORT -progtype 1 -game ktx +map dm6 < /tmp/joinfifo > srv_$PORT.log 2>&1 &
sleep 2
timeout 40 ~/qwnext-build/qwnext-spectate 127.0.0.1:$PORT --play --duration 10 --basedir ~/qwnext-srv > /tmp/join.log 2>&1
grep -E "serverdata|RESULT|PLAY|FAIL|error" /tmp/join.log | tail -8
pkill -f "$SRV -port $PORT"
