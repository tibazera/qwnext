#!/bin/sh
# Opens every section of the settings page and fails if one is empty, does not show its values or has a button out of its column.
# menu_tabs.sh QWNEXT BASEDIR CONFIG OUTDIR   (pictures go to OUTDIR/TAB.ppm; three at a time, about half a minute)
exe=$1 base=$2 cfg=$3 out=$4
one() {
    { grep -v "^language " "$cfg"; echo "language ${2:-en}"; } >"$out/$1$2.cfg"
    timeout 40 "$exe" --basedir "$base" --config "$out/$1$2.cfg" --selftest-page "settings:tab-$1" "$out/$1$2.ppm" --size 1920x1080 </dev/null >"$out/$1$2.log" 2>&1
    grep -m 1 'no block for' "$out/$1$2.log" && : >"$out/failed"  # a setting that no section shows
    grep 'out of its column' "$out/$1$2.log"
    grep -q 'SELFTEST: PASS' "$out/$1$2.log" || { echo "FAIL $1 $2: $(grep -i fail "$out/$1$2.log" | tail -1)"; : >"$out/failed"; }
}
mkdir -p "$out"; rm -f "$out/failed"
set -- cfgs jogador controles mira time video mundo arsenal efeitos hud placar chat assistir som predicao interface
while [ $# -gt 0 ]; do
    for t in "$1" "$2" "$3"; do [ -n "$t" ] && one "$t" & done
    wait
    for t in "$1" "$2" "$3"; do [ -n "$t" ] && one "$t" pt-BR & done  # longer words
    wait
    shift; [ $# -gt 0 ] && shift; [ $# -gt 0 ] && shift
done
cp "$cfg" "$out/jump.cfg"  # the Speed Jump page: a click on the first course
( timeout 40 "$exe" --basedir "$base" --config "$out/jump.cfg" --selftest-page jump "$out/jump.ppm" --size 1280x720 </dev/null >"$out/jump.log" 2>&1
  grep -q 'SELFTEST: PASS' "$out/jump.log" || { echo "FAIL jump: $(grep -i selftest-page "$out/jump.log" | tail -1)"; : >"$out/failed"; } ) &
cp "$cfg" "$out/clicks.cfg"  # the clicks: the HUD toggle, a key, and a config saved by name, put in use and deleted
timeout 40 "$exe" --basedir "$base" --config "$out/clicks.cfg" --selftest-page settings "$out/clicks.ppm" --size 1280x720 </dev/null >"$out/clicks.log" 2>&1
grep -q 'SELFTEST: PASS' "$out/clicks.log" || { echo "FAIL clicks: $(grep -i selftest-page "$out/clicks.log" | tail -1)"; : >"$out/failed"; }
wait
[ ! -e "$out/failed" ] && echo "menu tabs: OK"
