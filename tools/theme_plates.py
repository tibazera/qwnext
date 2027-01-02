"""Draws the plates of two looks of the menu: python tools/theme_plates.py (needs Pillow and numpy).
ui/themes/classico/{frame,stone-tile}.png and ui/themes/industrial/{plate,steel-tile,hazard-tile}.png. All our own, made of noise and edges."""
import pathlib

import numpy as np
from PIL import Image, ImageFilter

T = pathlib.Path(__file__).resolve().parent.parent / "ui" / "themes"
rng = np.random.default_rng(96)


def wrap_blur(a, x, y):  # of a tile: what leaves on one side comes in on the other
    h, w = a.shape
    i = Image.fromarray(np.uint8(np.tile(a, (3, 3)) * 255)).filter(ImageFilter.BoxBlur((x, y)))
    b = np.asarray(i, float)[h:2 * h, w:2 * w] / 255
    return (b - b.mean()) / (b.std() + 1e-6)


def save(path, rgb, alpha=None):
    a = np.uint8(np.clip(rgb, 0, 255))
    if alpha is not None:
        a = np.dstack([a, np.uint8(alpha)])
    path.parent.mkdir(exist_ok=True)
    Image.fromarray(a).save(path, optimize=True)


# Classic: brown stone in large pixels and few shades, as the pictures of 1996 were
n = 96
s = 0.7 * wrap_blur(rng.random((n, n)), 7, 7) + 0.5 * wrap_blur(rng.random((n, n)), 2, 2) + 0.35 * wrap_blur(rng.random((n, n)), 0, 0)
s = np.round(s * 1.6) / 1.6
stone = np.array([44, 31, 20]) + s[..., None] * np.array([7, 5.2, 3.6])
save(T / "classico" / "stone-tile.png", np.kron(stone, np.ones((4, 4, 1))))

n = 24  # a frame four pixels thick, light from above and the left
f = np.full((n, n, 3), 0.0) + np.array([30, 21, 14])
y, x = np.mgrid[:n, :n]
d = np.minimum(np.minimum(x, y), np.minimum(n - 1 - x, n - 1 - y))
lit = np.minimum(x, y) <= np.minimum(n - 1 - x, n - 1 - y)
for k, (a, b) in enumerate([((20, 12, 7), (12, 7, 4)), ((168, 116, 66), (84, 54, 30)), ((124, 82, 46), (58, 36, 20)), ((16, 10, 6), (110, 72, 40))]):
    f[(d == k) & lit], f[(d == k) & ~lit] = a, b
save(T / "classico" / "frame.png", np.kron(f, np.ones((4, 4, 1))), np.kron(np.where(d > 3, 232, 255), np.ones((4, 4))))

# Industrial: brushed steel, a plate with a bolt in each corner, and the yellow and black of a machine
n = 256
steel = np.full((n, n, 3), 1.0) * np.array([74, 79, 84]) + (wrap_blur(rng.random((n, n)), 40, 0) * 3.4 + wrap_blur(rng.random((n, n)), 60, 60) * 2.2)[..., None]
save(T / "industrial" / "steel-tile.png", steel)
n, big = 128, 4
y, x = (np.mgrid[:n * big, :n * big] + 0.5) / big
d = np.minimum(np.minimum(x, y), np.minimum(n - x, n - y))
cut = np.minimum(np.minimum(x + y, n - x + y), np.minimum(x + n - y, 2 * n - x - y))  # corners cut off
d = np.minimum(d, (cut - 14) / 2 ** 0.5)
p = np.full(d.shape + (3,), 1.0) * np.array([46, 50, 54]) + wrap_blur(rng.random(d.shape), 90, 1)[..., None] * 1.5
up = (y < n / 2)[..., None]
p = np.where((d < 2)[..., None], np.where(up, [132, 138, 144], [20, 22, 24]), p)
p = np.where(((d >= 5) & (d < 6.5))[..., None], np.where(up, [24, 26, 28], [78, 83, 88]), p)
for cx in (20, n - 20):
    for cy in (20, n - 20):
        r = np.hypot(x - cx, y - cy)[..., None]
        light = np.clip(0.55 - ((x - cx) + (y - cy))[..., None] / 14, 0.15, 1)
        p = np.where(r < 6.5, [18, 20, 22], p)
        p = np.where(r < 5.2, np.array([150, 156, 162]) * light, p)
        slot = (np.abs((x - cx) * 0.8 + (y - cy) * 0.6) < 0.8)[..., None]
        p = np.where((r < 4) & slot, [22, 24, 26], p)
im = Image.fromarray(np.dstack([np.uint8(np.clip(p, 0, 255)), np.uint8(np.where(d > 0, 255, 0))])).resize((n, n), Image.LANCZOS)
im.save(T / "industrial" / "plate.png", optimize=True)
n = 64
y, x = np.mgrid[:n * 4, :n * 4] / 4
h = np.where((((x + y) % 32) < 16)[..., None], [222, 168, 20], [24, 24, 24]) * 1.0
im = Image.fromarray(np.uint8(h)).resize((n, n), Image.LANCZOS)
save(T / "industrial" / "hazard-tile.png", np.asarray(im, float) * (1 + 0.05 * wrap_blur(rng.random((n, n)), 1, 1)[..., None]))
