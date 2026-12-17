cd ~/qwnext-srv
pkill -f "ezquakesv -port 27603" 2>/dev/null; sleep 0.3
rm -f /tmp/rdfifo; mkfifo /tmp/rdfifo
( sleep 6; echo "map dm4"; sleep 40 ) > /tmp/rdfifo &
./ezquakesv -port 27603 -progtype 1 -game ktx +set sv_pext_replacementdeltas 1 +map dm6 < /tmp/rdfifo > rdsrv.log 2>&1 &
sleep 2
timeout 60 ~/qwnext-build/qwnext-spectate 127.0.0.1:27603 --duration 15 --basedir ~/qwnext-srv --record ~/rd.qwd > ~/rd.log 2>&1; echo exit=$?
grep -E "ext |signon|replacement|RESULT|FAIL|error|time " ~/rd.log | grep -v stuff
pkill -f "ezquakesv -port 27603"