#!/bin/sh
# M2 A3: a QWD recorded by the M1 client plays from start to end with no network at all (unshare -n),
# (selftest plays at 4x: pause at demo 12 s, resume, end near wall 6 s, deadline 12 s) and the HUD states come in the expected order: rodando, pausado, rodando, fim.
set -e
DEMO=${DEMO:-$HOME/m1.qwd}
BUILD=${BUILD:-$HOME/qwnext-build}
BASE=${BASE:-$HOME/qwnext-live-base}
log=$(unshare -rn sh -c "ip link show 2>/dev/null | grep -c 'state UP' || true; timeout 300 xvfb-run -a '$BUILD/qwnext' --basedir '$BASE' --demo '$DEMO' --validation --selftest 12 --size 640x360" 2>&1) || { echo "$log" | tail -5; exit 1; }
echo "$log" | grep -E "^0$|state|PASS"
[ "$(echo "$log" | head -1)" = 0 ] || { echo "FAIL: an interface was up"; exit 1; }
order=$(echo "$log" | sed -n 's/^qwnext: state .* -> \([a-z]*\) at.*/\1/p' | tr '\n' ' ')
case "$order" in
    "rodando pausado rodando "*fim*) echo "A3 OFFLINE: PASS ($order)";;
    *) echo "A3 OFFLINE: FAIL: state order '$order'"; exit 1;;
esac
