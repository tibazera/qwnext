# Our movement against the server's: one game per line of the table, all at once, 40 ms each way on loopback (needs root).
# Each walks, turns, strafes and jumps for 15 s; at least 80% of the predictions must land within a quarter unit of the server.
BUILD=${BUILD:-$HOME/qwnext-build}; SRV=${SRV:-./ezquakesv}
cd ~/qwnext-srv || exit 1
tc qdisc replace dev lo root netem delay 40ms || { echo "predict: no netem, commands would be answered at once"; exit 1; }
port=27680; n=0; pids=
while read -r map args; do
  n=$((n + 1)); port=$((port + 1)); echo "$map $args" > /tmp/predict_$n.name
  { { sleep 24; } | timeout 24 $SRV -port $port -progtype 1 -game ktx $args +map $map > /tmp/predict_srv_$n.log 2>&1 & sleep 2
    timeout 20 "$BUILD/qwnext-spectate" 127.0.0.1:$port --play --duration 15 --basedir ~/qwnext-srv > /tmp/predict_$n.log 2>&1; } & pids="$pids $!"
  sleep 1.1  # the server picks the spawn point by the second it starts in
done <<'T'
dm6
dm3
dm4
dm2
dm6 +pm_airstep 1
dm6 +pm_slidefix 1
dm6 +pm_bunnyspeedcap 1.2 +pm_ktjump 0
dm3 +pm_rampjump 1
T
wait $pids
tc qdisc del dev lo root
bad=0
for k in $(seq $n); do
  line=$(grep -a "^PREDICT [PF]" /tmp/predict_$k.log)
  case "$line" in "PREDICT PASS"*) ;; *) bad=1 ;; esac
  echo "$(cat /tmp/predict_$k.name): ${line:-no answer}"
  grep -a "^PREDICT miss" /tmp/predict_$k.log | sort -t' ' -k3 -rn | head -${MISS:-0}
done
[ $bad = 0 ] && echo "PREDICT TABLE: PASS" || echo "PREDICT TABLE: FAIL"
exit $bad
