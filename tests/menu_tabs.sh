#!/bin/sh
# Opens every section of the settings page and fails if one is empty or does not show its values.
# menu_tabs.sh QWNEXT BASEDIR CONFIG OUTDIR   (pictures go to OUTDIR/TAB.ppm; three at a time, about half a minute)
exe=$1 base=$2 cfg=$3 out=$4
one() {
    cp "$cfg" "$out/$1.cfg"
    timeout 40 "$exe" --basedir "$base" --config "$out/$1.cfg" --selftest-page "settings:tab-$1" "$out/$1.ppm" --size 1920x1080 </dev/null >"$out/$1.log" 2>&1
    grep -q 'SELFTEST: PASS' "$out/$1.log" || { echo "FAIL $1: $(grep -i fail "$out/$1.log" | tail -1)"; : >"$out/failed"; }
}
mkdir -p "$out"; rm -f "$out/failed"
set -- cfgs jogador predicao time video mundo arsenal cores efeitos hud mira controles som letras interface
while [ $# -gt 0 ]; do
    for t in "$1" "$2" "$3"; do [ -n "$t" ] && one "$t" & done
    wait
    shift; [ $# -gt 0 ] && shift; [ $# -gt 0 ] && shift
done
cp "$cfg" "$out/clicks.cfg"  # the clicks: the HUD toggle, a key, and a config saved by name, put in use and deleted
timeout 40 "$exe" --basedir "$base" --config "$out/clicks.cfg" --selftest-page settings "$out/clicks.ppm" --size 1280x720 </dev/null >"$out/clicks.log" 2>&1
grep -q 'SELFTEST: PASS' "$out/clicks.log" || { echo "FAIL clicks: $(grep -i selftest-page "$out/clicks.log" | tail -1)"; : >"$out/failed"; }
[ ! -e "$out/failed" ] && echo "menu tabs: OK"
