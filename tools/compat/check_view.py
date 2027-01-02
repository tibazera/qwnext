#!/usr/bin/env python3
"""The same views drawn by the C++ client's qwnext-view and by the Rust renderer, compared pixel by pixel.

Needs the game's PAKs and a graphics card, so CI does not run it. A pixel differs when a channel is more than 4 apart:
the two programs round some corners differently, which moves a few edges by a pixel."""
import argparse
import concurrent.futures
import pathlib
import subprocess
import sys
import tempfile

import numpy as np

SCENES = {
    "walls": ["maps/dm3.bsp", "200 -200 100", "5 45 0", []],
    "start": ["maps/start.bsp", "544 288 60", "0 90 0", []],
    "lava": ["maps/dm2.bsp", "1700 -930 90", "35 -45 10", []],
    "slime": ["maps/e1m1.bsp", "1200 1350 -360", "25 45 0", ["--time", "7.3"]],
    "own water": ["maps/dm3.bsp", "1400 150 -100", "35 40 0", ["--water", "0.6", "--time", "3"]],
    "under water": ["maps/dm3.bsp", "1589 274 -230", "20 40 0", ["--water", "0.6", "--caustics", "1", "--time", "3"]],
    "solid water": ["maps/dm3.bsp", "1400 150 -100", "35 40 0", ["--water", "1"]],
    "sky": ["maps/dm3.bsp", "1600 600 0", "-40 45 0", ["--time", "9.5"]],
    "deep sky": ["maps/dm3.bsp", "1600 600 0", "-40 45 0", ["--sky3d", "--time", "9.5"]],
    "contrast": ["maps/dm6.bsp", "1200 -800 100", "10 120 0", ["--contrast", "1.4", "--map-light", "1.5"]],
    "samples": ["maps/dm3.bsp", "200 -200 100", "5 45 0", ["--msaa", "4", "--aniso", "16"]],
    "models": ["maps/dm3.bsp", "200 -200 100", "5 45 0", [
        "--model", "progs/soldier.mdl", "330", "-130", "90", "200", "17", "--model", "progs/ogre.mdl", "300", "-30", "90", "250", "3",
        "--model", "maps/b_bh25.bsp", "340", "-180", "60", "45", "0"]],
    "bloom": ["maps/dm3.bsp", "200 -200 100", "5 45 0", ["--bloom"]],
    "bloom, samples": ["maps/dm2.bsp", "1700 -930 90", "35 -45 10", ["--bloom", "--msaa", "4"]],
    "sharp at 67": ["maps/dm3.bsp", "200 -200 100", "5 45 0", ["--scale", "67", "--fsr", "1"]],
    "plain at 50": ["maps/dm3.bsp", "200 -200 100", "5 45 0", ["--scale", "50"]],
    "at 150": ["maps/dm3.bsp", "200 -200 100", "5 45 0", ["--scale", "150", "--bloom"]],
    "over time at 67": ["maps/dm3.bsp", "200 -200 100", "5 45 0", ["--scale", "67", "--fsr", "2", "--frames", "24", "--pan", "0.2"]],
    "over time at 100": ["maps/dm3.bsp", "200 -200 100", "5 45 0", ["--fsr", "2", "--frames", "24"]],
    "bent water": ["maps/dm3.bsp", "1400 150 -100", "35 40 0", ["--water", "0.6", "--refraction", "1", "--time", "3"]],
    "mirror water": ["maps/dm3.bsp", "1400 150 -100", "35 40 0", ["--water", "0.6", "--refraction", "2", "--time", "3"]],
    "shadows": ["maps/dm3.bsp", "200 -200 100", "25 45 0", ["--shadows", "3", "--model", "progs/soldier.mdl", "330", "-130", "90", "200", "17"]],
    "flames": ["maps/start.bsp", "544 288 60", "0 90 0", ["--fx", "--time", "2"]],
} | {
    f"{'new' if more else 'old'} {name}": ["maps/dm3.bsp", "200 -200 100", "5 45 0", ["--te", str(kind), str(age), "--time", "5", *more]]
    for more in ([], ["--fx"])
    for name, kind, age in (("gunshot", 2, 0.1), ("explosion", 3, 0.15), ("blood", 12, 0.1), ("teleport", 11, 0.1), ("rocket trail", 100, 0.02), ("grenade trail", 101, 0.02),
                            ("lightning", 102, 0.02))
    if more or kind < 100
}


ART = {  # with --art
    "remaster": ["maps/dm3.bsp", "200 -200 100", "5 45 0", ["--newart", "world,weapons,items,players", "--model", "progs/soldier.mdl", "330", "-130", "90", "200", "17"]],
    "competitive": ["maps/dm6.bsp", "1200 -800 100", "10 120 0", ["--newart", "competitive"]],
    "remaster, samples": ["maps/dm2.bsp", "1700 -930 90", "35 -45 10", ["--newart", "world", "--msaa", "4"]],
}
# with --demo: the players, items, lights and light styles of a game, from the eyes of its first player
GAME = {f"demo at {t} s": [None, "", "", ["--time", str(t), "--msaa", "4"]] for t in (15, 31.37, 62.5, 97.81, 140.2)}
MORE = {"deep sky": 5}  # the C++ client shades it once per 2x2 pixels where the card can


def read(path):
    head, size, _, data = path.read_bytes().split(b"\n", 3)
    assert head == b"P6"
    w, h = map(int, size.split())
    return np.frombuffer(data, np.uint8).reshape(h, w, 3).astype(int)


def main():
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("--reference", required=True, help="qwnext-view")
    a.add_argument("--candidate", required=True, help="the example view of qwrender")
    a.add_argument("--basedir", required=True)
    a.add_argument("--art", help="a game folder with our pictures, for three more views")
    a.add_argument("--demo", help="a .mvd or .qwd, for some views of a game (its map may have to be in --art)")
    a.add_argument("--keep", type=pathlib.Path, help="folder for the pictures")
    a.add_argument("--most", type=float, default=0.3, help="per cent of pixels that may differ")
    a = a.parse_args()
    a.reference, a.candidate = (str(pathlib.Path(p).resolve()) for p in (a.reference, a.candidate))
    scenes = SCENES | (ART if a.art else {}) | (GAME if a.demo else {})
    with tempfile.TemporaryDirectory() as temp:
        folder = a.keep or pathlib.Path(temp)
        folder.mkdir(exist_ok=True)

        def draw(name, rust):
            bsp, pos, angles, more = scenes[name]
            basedir = a.art if a.art and name not in SCENES else a.basedir
            out = folder / f"{name.replace(', ', '_').replace('.', '_').replace(' ', '_')}_{'rust' if rust else 'cpp'}.ppm"
            size = ["1280", "720"] if rust else ["1280x720"]
            program = [a.candidate] if rust else [a.reference, "--validation"]
            r = subprocess.run([*program, "--basedir", basedir, *(["--map", bsp, "--pos", *pos.split(), "--angles", *angles.split()] if bsp else ["--demo", a.demo]),
                                "--size", *size, "--out", out, *more], capture_output=True, text=True)
            if r.returncode or "validation messages 0" not in r.stdout:
                sys.exit(f"{name}: {r.stdout[-500:]}{r.stderr[-1500:]}")
            return read(out)

        bad = 0
        with concurrent.futures.ThreadPoolExecutor(3) as pool:
            pairs = {n: [pool.submit(draw, n, rust) for rust in (False, True)] for n in scenes}
            for name, pair in pairs.items():
                cpp, rust = (p.result() for p in pair)
                apart = abs(cpp - rust).max(2)
                share = 100 * (apart > 4).mean()
                bad += share > MORE.get(name, a.most)
                print(f"{name}: {share:.3f}% of the pixels differ, mean {apart.mean():.4f}, light {cpp.mean():.0f}")
        print(f"view: {len(scenes) - bad} of {len(scenes)} views match")
        return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
