"""Takes a picture of each map for the server list, with our own renderer: qwnext-view from the map's intermission camera
(or a spawn point), 640 x 360. python tools/levelshots.py QWNEXT-VIEW BASEDIR OUTDIR [MAP ...]
Reads the maps of BASEDIR/id1 and BASEDIR/qw, loose or in .pak; pictures already in OUTDIR stay. OUTDIR is meant to be
GAME/qwnext/textures/levelshots. The pictures show the maps' art: they are for the player's own computer, not the repository."""
import glob, os, re, struct, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
from PIL import Image, ImageStat

exe, base, out, only = os.path.abspath(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4:]
os.makedirs(out, exist_ok=True)
maps = {}


def entities(b, at=0):
    o, n = struct.unpack('<ii', b[at + 4:at + 12])
    return b[at + o:at + o + n].decode('latin1')


for d in ('id1', 'qw'):
    for p in glob.glob(f'{base}/{d}/*.[pP][aA][kK]'):
        b = open(p, 'rb').read()
        o, n = struct.unpack('<ii', b[4:12])
        for i in range(o, o + n, 64):
            name = b[i:i + 56].split(b'\0')[0].decode('latin1').lower()
            if re.fullmatch(r'maps/[\w-]+\.bsp', name): maps[name[5:-4]] = entities(b, struct.unpack('<i', b[i + 56:i + 60])[0])
    for p in glob.glob(f'{base}/{d}/maps/*.bsp'):
        b = open(p, 'rb').read()
        if len(b) > 124: maps[os.path.basename(p)[:-4].lower()] = entities(b)


def shoot(name):
    target = f'{out}/{name}.jpg'
    if os.path.exists(target): return ''
    views = []
    for e in re.findall(r'\{([^}]*)\}', maps[name]):
        k = dict(re.findall(r'"([^"]*)"\s+"([^"]*)"', e))
        rank = {'info_intermission': 0, 'info_player_deathmatch': 1, 'info_player_start': 2}.get(k.get('classname'))
        if rank is None or 'origin' not in k: continue
        try:
            pos = [float(v) for v in k['origin'].split()]
            ang = [float(v) for v in k['mangle'].split()] if 'mangle' in k else [0, float(k.get('angle', 0)), 0]
        except ValueError: continue
        if len(pos) == 3 and len(ang) == 3: views.append((rank, [pos[0], pos[1], pos[2] + (22 if rank else 0)], ang))
    views.sort(key=lambda v: v[0])
    best = None
    with tempfile.TemporaryDirectory() as t:
        for rank, pos, ang in views[:1 + 11]:
            try:
                subprocess.run([exe, '--basedir', base, '--map', f'maps/{name}.bsp', '--pos', *map(str, pos), '--angles', *map(str, ang), '--fov', '100',
                                '--size', '1280x720', '--newart', 'world', '--out', t + '/a.ppm'], capture_output=True, timeout=30, stdin=subprocess.DEVNULL)
                im = Image.open(t + '/a.ppm').convert('RGB').resize((640, 360), Image.LANCZOS)
            except (OSError, subprocess.TimeoutExpired): continue
            os.remove(t + '/a.ppm')
            s = ImageStat.Stat(im.convert('L'))
            small = im.convert('L').resize((32, 18))
            black = sum(v < 10 for v in small.tobytes()) / 576
            # the picture with most to see: large shapes, little of it black, and neither the sky nor the floor alone; the mapper's own camera when it is as good
            score = ImageStat.Stat(small).stddev[0] - 40 * black - max(0, abs(ang[0]) - 25) + (8 if rank == 0 else 0)
            if best is None or score > best[0]: best = (score, s.mean[0], im)
    if best is None: return name
    _, mean, im = best
    gain = max(1.0, min(2.2, 70 / max(mean, 1)))
    im.point(lambda v: int(255 * (v / 255) ** (1 / gain ** 0.8))).save(target, quality=88)
    return ''


names = [n for n in sorted(maps) if not n.startswith('b_') and (not only or n in only)]
with ThreadPoolExecutor(3) as pool: failed = [f for f in pool.map(shoot, names) if f]
print(f'{len(names) - len(failed)} maps in {out}' + (f', without a picture: {" ".join(failed)}' if failed else ''))
