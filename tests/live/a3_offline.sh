#!/bin/sh
# M2 A3: play a local QWD to EOF in an isolated network namespace.
set -e
demo=${DEMO:-$HOME/m1.qwd}
BUILD=${BUILD:-$HOME/qwnext-build}
if [ "$demo" = pub1b ]; then
    demo=$HOME/pub1b.qwd
fi
case "$demo" in
    pub1b.qwd|*/pub1b.qwd)
        BASE=${BASE:-$HOME/qwnext-view-base}
        # At 16x, pause near demo time 240 s, check resume near 288 s,
        # and allow about 864 s of playback (60 s less the 6 s pause).
        set -- --selftest 60 --selftest-eof
        ;;
    *)
        BASE=${BASE:-$HOME/qwnext-live-base}
        # The short m1 recording reaches EOF at 4x after the resume check.
        set -- --selftest 12
        ;;
esac

log=$(unshare -rn sh -ec '
    links=$(ip -o link show up)
    if [ -n "$links" ]; then
        echo "A3 OFFLINE: FAIL: an interface was up" >&2
        exit 1
    fi
    echo "A3 OFFLINE: 0 interfaces up"
    exec timeout 300 xvfb-run -a "$@"
' sh "$BUILD/qwnext" --basedir "$BASE" --demo "$demo" --validation --size 640x360 "$@" 2>&1) ||
    { printf '%s\n' "$log" | tail -10; exit 1; }

printf '%s\n' "$log" | grep -E '^A3 OFFLINE:|^qwnext: state |PASS'
order=$(printf '%s\n' "$log" | sed -n 's/^qwnext: state .* -> \([a-z]*\) at.*/\1/p' | paste -sd ' ' -)
if [ "$order" != 'rodando pausado rodando fim' ]; then
    echo "A3 OFFLINE: FAIL: state order '$order'"
    exit 1
fi
echo "A3 OFFLINE: PASS ($order)"
