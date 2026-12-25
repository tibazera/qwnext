"""Turns the raw pictures of our own art into the textures the game loads.

usage: python finish.py ID1_DIR RAW_DIR OUT_DIR MAP [MAP...]
RAW_DIR/NAME.png becomes OUT_DIR/textures/NAME.jpg: the opposite edges are made to meet, and the average colour is moved
towards the original's, so a map keeps its mood. That average is all that is taken from the original. RAW_DIR/trims.txt
holds lines "NAME = SOURCE x y w h [turn]": a strip cut from another raw picture, in 1/128 of its side.
RAW_DIR/glow.txt holds lines "NAME bright [x y w h]...": what is brighter than that (0 to 255) inside those boxes shines by
itself and goes to NAME_luma.jpg (the game adds it to the lit picture).
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

from inventory import pak_files, read_map

SIZE = 2048  # for 128 units of map or for a whole smaller texture
PULL = 0.8   # how far the average colour goes towards the original's


def meet(a, axis, band=SIZE // 21):
    """Spreads the step between two opposite edges over a band on each side."""
    a = np.moveaxis(a, axis, 0).copy()
    step = (a[-1] - a[0]) / 2
    for i in range(band):
        k = (1 - i / band) ** 2
        a[i] += step * k
        a[-1 - i] -= step * k
    return np.moveaxis(a, 0, axis)


def finish(im, w, h, mean):
    big = max(w, h)
    im = im.convert("RGB").resize((max(SIZE * w // big, 1), max(SIZE * h // big, 1)), Image.LANCZOS)
    a = np.asarray(im, dtype=np.float32)
    for axis in (0, 1):
        a = meet(a, axis, min(48, a.shape[axis] // 4))
    if mean is not None:
        now = a.reshape(-1, 3).mean(0)
        a = a * ((1 - PULL) + PULL * mean / np.maximum(now, 1))
    return Image.fromarray(np.clip(a + 0.5, 0, 255).astype(np.uint8))


def crisp(a, name):
    """Edges get back what the enlargement took, and a fine grain (repeating with the texture) holds up close to a wall."""
    im = Image.fromarray(np.clip(a, 0, 255).astype(np.uint8)).filter(ImageFilter.UnsharpMask(2.2, 90, 2))
    a = np.asarray(im, dtype=np.float32)
    noise = np.random.default_rng(sum(map(ord, name))).standard_normal(a.shape[:2], dtype=np.float32)
    soft = (noise + np.roll(noise, 1, 0) + np.roll(noise, 1, 1) + np.roll(noise, (1, 1), (0, 1))) / 2
    return np.clip(a * (1 + 0.035 * soft[..., None]), 0, 255)


def split_glow(a, line):
    """(what the map lights, what shines by itself)"""
    bright, *boxes = (float(v) for v in line)
    where = np.zeros(a.shape[:2], np.float32)
    for x, y, w, h in zip(*[iter(boxes)] * 4):
        ky, kx = a.shape[0] / 128, a.shape[1] / 128
        where[round(y * ky):round((y + h) * ky), round(x * kx):round((x + w) * kx)] = 1
    share = (np.clip((a.max(2) - bright) / 40 + 0.5, 0, 1) * where)[..., None]
    return a * (1 - share), a * share


def main():
    files = pak_files(sys.argv[1])
    raw, out = Path(sys.argv[2]), Path(sys.argv[3]) / "textures"
    out.mkdir(parents=True, exist_ok=True)
    pal = np.frombuffer(files["gfx/palette.lmp"][:768], np.uint8).reshape(256, 3).astype(np.float32)
    info = {}
    for m in sys.argv[4:]:
        for name, w, h, px, _, faces in read_map(files["maps/%s.bsp" % m]):
            if faces:
                at = np.frombuffer(px, np.uint8)
                info[name] = (w, h, pal[at[at != 255] if name.startswith("{") and (at != 255).any() else at].mean(0))  # not the holes' pink
    art = {p.stem.replace("#", "*"): Image.open(p) for p in raw.glob("*.png")}
    trims = raw / "trims.txt"
    for line in trims.read_text().splitlines() if trims.exists() else []:
        if "=" not in line:
            continue
        name, rest = (s.strip() for s in line.split("="))
        src, x, y, w, h, *turn = rest.split()
        k = art[src].width / 128
        x, y, w, h = (float(v) for v in (x, y, w, h))
        im = art[src].crop((round(x * k), round(y * k), round((x + w) * k), round((y + h) * k)))
        art[name] = im.transpose(Image.ROTATE_90) if turn else im
    glow = {l.split()[0]: l.split()[1:] for l in (raw / "glow.txt").read_text().splitlines() if l.strip()} if (raw / "glow.txt").exists() else {}
    for name, im in art.items():
        if name not in info:
            print("not in these maps:", name)
            continue
        stem = name.replace("*", "#")
        done = finish(im, *info[name][:2], None if name in glow else info[name][2])
        done = Image.fromarray(crisp(np.asarray(done, dtype=np.float32), name).astype(np.uint8))
        if name in glow:  # its average counts the lamps: only what is not a lamp follows the original's colour
            lit, shine = split_glow(np.asarray(done, dtype=np.float32), glow[name])
            Image.fromarray(shine.astype(np.uint8)).save(out / (stem + "_luma.jpg"), quality=93, subsampling=0)
            done = Image.fromarray(lit.astype(np.uint8))
        done.save(out / (stem + ".jpg"), quality=93, subsampling=0)
    print(len(art), "textures;", "still the original:", " ".join(n for n in info if n not in art))


if __name__ == "__main__":
    a = np.random.default_rng(1).random((64, 64, 3), dtype=np.float32)
    assert crisp(a * 255, "x").shape == a.shape
    b = meet(meet(a, 0, 16), 1, 16)
    assert np.allclose(b[:, 0], b[:, -1], atol=1e-4) and np.allclose(b[0, 16:48], b[-1, 16:48], atol=1e-4)
    lit, shine = split_glow(np.full((128, 128, 3), 250, np.float32), ["200", "0", "0", "64", "128"])
    assert shine[5, 5, 0] == 250 and lit[5, 5, 0] == 0 and shine[5, 100, 0] == 0 and lit[5, 100, 0] == 250
    main()
