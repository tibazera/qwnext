"""The simple signs of the HUD (ui/icons/hud): flat and white, the HUD gives them their color.

usage: python tools/hud_icons.py      (run from the repository root)"""
import math
import pathlib

from PIL import Image, ImageDraw

N, S = 96, 8  # side, and how much finer it is drawn first
OUT = pathlib.Path("ui/icons/hud")


def sign(name, draw):
    im = Image.new("L", (N * S, N * S), 0)
    d = ImageDraw.Draw(im)
    p = lambda pts, fill=255: d.polygon([(x * S, y * S) for x, y in pts], fill=fill)
    draw(d, p, lambda *b, r=0, fill=255: d.rounded_rectangle([v * S for v in b], r * S, fill=fill))
    a = im.resize((N, N), Image.LANCZOS)
    out = Image.new("RGBA", (N, N), (255, 255, 255, 0))
    out.putalpha(a)
    OUT.mkdir(parents=True, exist_ok=True)
    out.save(OUT / f"{name}.png", optimize=True)


def health(d, p, box):
    box(36, 12, 60, 84, r=5), box(12, 36, 84, 60, r=5)


def armor(d, p, box):
    p([(48, 8), (84, 20), (84, 48), (76, 68), (48, 90), (20, 68), (12, 48), (12, 20)])
    p([(48, 22), (71, 30), (71, 47), (65, 60), (48, 74)], 0)


def shells(d, p, box):
    for x in (18, 52):
        box(x, 14, x + 26, 62, r=7), box(x, 66, x + 26, 82, r=3)


def nails(d, p, box):
    for x in (20, 48, 76):
        box(x - 10, 12, x + 10, 22, r=2), p([(x - 5, 25), (x + 5, 25), (x + 5, 68), (x, 86), (x - 5, 68)])


def rockets(d, p, box):
    p([(48, 6), (62, 26), (62, 64), (34, 64), (34, 26)])
    p([(30, 46), (30, 76), (16, 84), (16, 66)]), p([(66, 46), (66, 76), (80, 84), (80, 66)]), box(38, 69, 58, 88, r=3)


def cells(d, p, box):
    p([(58, 4), (18, 54), (43, 54), (36, 92), (78, 38), (52, 38)])


for f in (health, armor, shells, nails, rockets, cells):
    sign(f.__name__, f)
