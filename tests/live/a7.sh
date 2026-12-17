cd ~/qwnext-srv
pkill -f "ezquakesv -port 27601" 2>/dev/null; sleep 0.3
./ezquakesv -port 27601 -progtype 1 -game ktx +set spectator_password secret +map dm6 > a7.log 2>&1 &
sleep 2
timeout 40 ~/qwnext-build/qwnext-spectate 127.0.0.1:27601 --duration 10 --basedir ~/qwnext-srv > ~/a7.out 2>&1; echo "exit=$?"
grep -E "server|RESULT|FAIL" ~/a7.out | tail -5
pkill -f "ezquakesv -port 27601"