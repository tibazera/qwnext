B=~/ezplay; mkdir -p $B/id1/maps $B/qw
cp ~/qwnext-srv/id1/pak0.pak $B/id1/; cp ~/qwnext-srv/id1/maps/*.bsp $B/id1/maps/; cp ${DEMO:-~/m1.qwd} $B/qw/m1.qwd
rm -f $B/qw/qconsole.log
cd ~/ezq-csqc/build-cl
timeout ${T:-40} xvfb-run -a ./ezquake-linux-x86_64 -basedir $B -condebug -window -width 640 -height 480 +s_nosound 1 +timedemo m1.qwd > $B/out.txt 2>&1
echo rc=$?
grep -aE "frames|Dark Zone|Bad Place|Claust|rror|llegible|Host_|EndOfDemo|disconnect" $B/qw/qconsole.log | head -20