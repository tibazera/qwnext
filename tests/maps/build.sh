# Compiles tests/maps/farroom.map with ericw-tools qbsp (QBSP=path) into
# ~/qwnext-srv/id1/maps: farroom (BSP29) and farroom2 (BSP2), both far from the origin.
set -e
D="$(cd "$(dirname "$0")" && pwd)"; OUT=~/qwnext-srv/id1/maps
"$QBSP" -notex "$D/farroom.map" "$OUT/farroom.bsp" >/dev/null
"$QBSP" -notex -bsp2 "$D/farroom.map" "$OUT/farroom2.bsp" >/dev/null
for f in farroom farroom2; do printf '%s: ' $f; head -c 4 "$OUT/$f.bsp" | od -An -c | tr -d ' '; done
