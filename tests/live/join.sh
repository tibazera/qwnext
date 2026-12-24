# Joins a local KTX server as a player (qwnext-spectate --play), walks, and checks that our own origin moved.
cd ~/qwnext-srv
SRV=${SRV:-./ezquakesv}; PORT=${PORT:-27620}
[ -n "$LAG" ] && tc qdisc del dev lo root
pkill -f "$SRV -port $PORT" 2>/dev/null; sleep 0.5
rm -f /tmp/joinfifo; mkfifo /tmp/joinfifo
( sleep 30 ) > /tmp/joinfifo &
$SRV -port $PORT -progtype 1 -game ktx +map dm6 < /tmp/joinfifo > srv_$PORT.log 2>&1 &
sleep 2
# 40 ms each way on loopback, so commands wait for their answer and prediction has work to do
tc qdisc replace dev lo root netem delay 40ms 2>/dev/null && LAG=1 || echo "join: no netem, prediction check needs it"
timeout 40 "${BUILD:-$HOME/qwnext-build}/qwnext-spectate" 127.0.0.1:$PORT --play --duration 15 --basedir ~/qwnext-srv > /tmp/join.log 2>&1
grep -E "serverdata|RESULT|PLAY|PREDICT|FAIL|error" /tmp/join.log | tail -8
[ -n "$LAG" ] && tc qdisc del dev lo root
pkill -f "$SRV -port $PORT"
