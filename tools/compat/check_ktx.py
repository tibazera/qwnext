"""Run one game of KTX in ezquakesv and in the Rust server, step by step, and compare every entity and global after each step.

KTX itself plays: the library, its settings and its bots come from --ktx, a game directory with qwprogs.dll or qwprogs.so, and
the maps from --map, or one of boxes made here. Two players walk and shoot at random, give commands, and computer players join them."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import random
import shutil
import struct
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
from check_server import FIELDS, GLOBALS, box_map, with_text  # noqa: E402

SETTINGS = '''sv_progtype 1
sv_progsname qwprogs
sv_speedcheck 0
sv_antilag 0
sv_mapcheck 0
maxclients 16
maxspectators 4
set k_random_seed {seed}
set k_defmode {mode}
set k_motd_time 0
set k_fb_enabled 1
set demo_tmp_record 0
map {map}
'''


def words(names, first, last):
    """The number of each word, and what it is: text stays where the module keeps it, so it is a number like others."""
    out, at = {}, first
    for kind, name in zip(*[iter(names.split())] * 2):
        for i in range(3 if kind == 'v' else 1):
            out[at] = ('e' if kind == 'e' else 'f', name + ('.' + 'xyz'[i] if kind == 'v' else ''))
            at += 1
        if name == last:
            return out


def boxes(folder):
    """The map of boxes with what a match needs, and the ways of the bots in it."""
    things = [(f'info_player_deathmatch" "angle" "{90 * i}', x, y, 40) for i, (x, y) in enumerate(((0, 0), (-120, 60), (200, -50), (40, -140)))]
    things += [(name, 60 * i - 200, 100 - 50 * (i % 4), 40) for i, name in enumerate((
        'item_armor1', 'item_armor2', 'item_armorInv', 'weapon_rocketlauncher', 'weapon_lightning', 'item_health', 'item_rockets', 'item_cells'))]
    path = Path(folder, 'boxes.bsp')
    path.write_bytes(with_text(box_map(b'\x1d\0\0\0', -1), '{ "classname" "worldspawn" "message" "Boxes" }\n' + ''.join(
        f'{{ "classname" "{name}" "origin" "{x} {y} {z}" }}\n' for name, x, y, z in things)))
    spots = range(1, 9)
    ways = [f'CreateMarker {60 * i - 200} {50 * (i % 4) - 60} 40' for i in spots]
    ways += [f'SetZone {i} 1\nSetGoal {i} {i}' for i in spots]
    ways += [f'SetMarkerPath {i} {n} {other}' for i in spots for n, other in enumerate(x for x in spots if x != i)]
    path.with_suffix('.bot').write_text('\n'.join(ways) + '\n')
    return path


def script(rng, steps, fields, names):
    def word(x):
        return f'x{struct.unpack("<I", struct.pack("<f", x))[0]:08x}'
    lines = [f'F {at} {kind}' for at, (kind, _) in fields.items()] + [f'G {at} {kind}' for at, (kind, _) in names.items()]
    lines += ['S 1', 'n 1 one', 'j 1']
    people, angle = 1, 0.
    for step in range(steps):
        if step == 5:
            lines += ['n 2 two', 'j 2']
            people = 2
        if step in (60, 70, 80, 90):  # they wait for the map to have run for some frames
            lines.append('k 1 botcmd addbot')
        if step == 120:
            lines += ['k 1 ready', 'k 2 ready']
        who, what = rng.randint(1, people), rng.random()
        if step < 60 or what < 0.5:
            lines.append(f't {rng.choice((0.013, 0.014, 0.02, 0.05)):.3f}')
        elif what < 0.97:
            angle += rng.uniform(-40, 40)
            lines.append(f'm {who} 1 {rng.choice((13, 13, 25, 50))} {word(rng.uniform(-60, 60))} {word(angle)} {rng.choice((0, 400, 400))} '
                         f'{rng.choice((0, 0, 400, -400))} 0 {rng.choice((0, 0, 1, 1, 2))} {rng.choice((0, 0, 0, 0, 1, 2, 7))}')
        else:
            lines.append(f'k {who} ' + rng.choice(('kill', 'status', 'who', 'scores', 'rules', 'timeup', 'commands', 'tkfjump')))
    return '\n'.join(lines) + '\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--ktx', type=Path, required=True)
    parser.add_argument('--map', type=Path, action='append', help='the map of boxes, when none is given')
    parser.add_argument('--steps', type=int, default=400)
    parser.add_argument('--games', type=int, default=4, help='games on each map')
    parser.add_argument('--keep', type=Path, help='leave the files of the first difference here')
    args = parser.parse_args()
    library = next(p for p in (args.ktx / 'qwprogs.dll', args.ktx / 'qwprogs.so') if p.exists())
    fields, names = words(FIELDS, 0, 'noise3'), words(GLOBALS, 28, 'msg_entity')

    health = next(at for at, (_, name) in fields.items() if name == 'health')
    with tempfile.TemporaryDirectory() as folder:
        args.map = args.map or [boxes(folder)]
        def compare(job):
            number, (path, n) = job
            base = Path(folder, str(number))
            (base / 'qw/maps').mkdir(parents=True)
            (base / 'id1').mkdir()
            shutil.copy(library, base / 'qw' / library.name)
            shutil.copy(path, base / 'qw/maps')
            if path.with_suffix('.bot').exists():
                shutil.copy(path.with_suffix('.bot'), base / 'qw/maps')
            for name in ('bots', 'configs'):
                if (args.ktx / name).is_dir():
                    shutil.copytree(args.ktx / name, base / 'qw' / name)
            (base / 'qw/server.cfg').write_text(SETTINGS.format(map=path.stem, seed=number + 1, mode=('ffa', '1on1', '2on2')[n % 3]))
            (base / 'script').write_text(script(random.Random(number * 1000 + n), args.steps, fields, names))
            bsp = base / 'qw/maps' / path.name
            try:
                ref = subprocess.run([args.reference.resolve(), str(base), str(base / 'script'), str(28200 + number), path.stem], capture_output=True, text=True,
                                     timeout=90, errors='replace')
                out, why = ref.stdout, f'exit {ref.returncode}'
            except subprocess.TimeoutExpired as e:  # a server that gave up waits for ever
                out, why = (e.stdout or b'').decode('latin1'), 'gave up'
            cand = subprocess.run([args.candidate.resolve(), str(base / 'qw' / library.name), str(bsp), str(base / 'script'), str(base), path.stem],
                                  capture_output=True, text=True, errors='replace')
            a, b = [line for line in out.splitlines() if line.startswith('= ')], cand.stdout.splitlines()
            if a == b and cand.returncode == 0 and why == 'exit 0':
                if args.steps > 100 and not any(x.startswith(f'= 3.{health} ') and x[-8:] != '00000000' for x in a):
                    return f'{path.stem} game {n}: no computer player came in'
                shutil.rmtree(base)
                return len(a)
            at = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
            step = next((x for x in reversed(b[:at + 1]) if x.startswith('= step')), '= step -1 0')
            ops = [x for x in (base / 'script').read_text().splitlines() if x[0] in 'jtmk']

            def rest(lines):
                end = next((i for i in range(at + 1, len(lines)) if lines[i].startswith('= step')), len(lines))
                return lines[at:end]

            def named(lines):
                out = []
                for line in lines[:16]:
                    what, x = line[2:].split(' ', 1)
                    e, _, f = what.partition('.')
                    name = f'{e}.{fields[int(f)][1]}' if f else names[int(e[1:])][1] if e[0] == 'g' else e
                    out.append(f'{name} {struct.unpack("<f", bytes.fromhex(x)[::-1])[0]:.9g}({x})' if len(x) == 8 and ' ' not in x else f'{name} {x}')
                return ', '.join(out)
            mine, theirs = rest(a), rest(b)
            return (f'{path.stem} game {n}, {step}: {ops[int(step.split()[2])]}\n  C:    {why} {out.splitlines()[-3:] if len(a) <= at else ""} '
                    f'{named([x for x in mine if x not in theirs])}\n  Rust: {cand.stderr.strip()[-300:]} {named([x for x in theirs if x not in mine])}')

        with ThreadPoolExecutor(4) as pool:
            results = list(pool.map(compare, enumerate((path, n) for path in args.map for n in range(args.games))))
        first = next((n for n, r in enumerate(results) if isinstance(r, str)), None)
        if args.keep and first is not None:
            shutil.copytree(Path(folder, str(first)), args.keep, dirs_exist_ok=True)
    bad = [r for r in results if isinstance(r, str)]
    if bad:
        raise SystemExit(f'{len(bad)} of {len(results)} games differ\n' + '\n'.join(bad[:3]))
    print(f'KTX: {len(results)} games of {args.steps} steps, {sum(results)} changes match')


if __name__ == '__main__':
    main()
