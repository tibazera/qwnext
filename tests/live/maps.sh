# Map matrix: one local ezquakesv per map, spectator signon + 6 s of frames,
# with classic entities and with replacement deltas. Prints one line per run.
cd ~/qwnext-srv
MAPS=${MAPS:-"start e1m1 e1m3 e1m7 dm1 dm2 dm3 dm4 dm5 dm6 e2m2 e3m7 end"}
for rd in 0 1; do
  for m in $MAPS; do
    pkill -f "ezquakesv -port 27605" 2>/dev/null; sleep 0.3
    ./ezquakesv -port 27605 -progtype 1 -game ktx +set sv_pext_replacementdeltas $rd $SVARGS +map $m < /dev/null > mapsrv.log 2>&1 &
    sleep 1.5
    timeout 40 ~/qwnext-build/qwnext-spectate 127.0.0.1:27605 --duration 6 --basedir ~/qwnext-srv > ~/map.log 2>&1
    printf '%-6s rd=%s  %s  %s\n' "$m" "$rd" "$(grep -c 'active: receiving' ~/map.log) active" "$(grep RESULT ~/map.log)  $(grep -o 'max |coord| seen: .*' ~/map.log)  $(grep -o 'effective FTEX=[^ ]*' ~/map.log)"
  done
done
pkill -f "ezquakesv -port 27605"
