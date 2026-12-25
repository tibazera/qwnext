"""Makes textures of ours without an image generator: a layout drawn here (blocks, planks, stones, plates, rivets) becomes a
relief, the relief is lit from above, and the surface comes from materials we already have (our own finished textures).

usage: python compose.py MATERIALS_DIR OUT_DIR [NAME...]     (then finish.py, as for any other raw picture)
Everything repeats at the edges. Units are the map's: a 64x64 texture is drawn in 0..64.
"""
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image

SIDE = 1536


class Canvas:
    def __init__(self, name, w, h, src):
        self.src, self.w, self.h = src, w, h
        k = SIDE / max(w, h)
        self.k, self.nx, self.ny = k, round(w * k), round(h * k)
        self.y, self.x = np.meshgrid((np.arange(self.ny) + .5) / k, (np.arange(self.nx) + .5) / k, indexing="ij")
        self.y, self.x = self.y.astype(np.float32), self.x.astype(np.float32)
        self.rng = np.random.default_rng(sum(ord(c) * (i + 7) for i, c in enumerate(name)))
        self.height = np.zeros((self.ny, self.nx), np.float32)  # units
        self.color = np.zeros((self.ny, self.nx, 3), np.float32)
        self.shine = np.zeros_like(self.height)

    # repeating noise, about 0 with deviation 1; size in units, stretch > 1 longer along y
    def noise(self, size, stretch=1.0, rough=1.6):
        f = np.fft.rfft2(self.rng.standard_normal((self.ny, self.nx)).astype(np.float32))
        fy = np.fft.fftfreq(self.ny)[:, None] * self.k * stretch
        fx = np.fft.rfftfreq(self.nx)[None] * self.k
        r = np.hypot(fx, fy) * size
        n = np.fft.irfft2(f * (1 + r * r) ** (-rough), s=(self.ny, self.nx)).astype(np.float32)
        return (n - n.mean()) / max(n.std(), 1e-6)

    def blur(self, a, size):
        fy, fx = np.fft.fftfreq(self.ny)[:, None] * self.k, np.fft.rfftfreq(self.nx)[None] * self.k
        return np.fft.irfft2(np.fft.rfft2(a) * np.exp(-2 * (np.pi * size) ** 2 * (fx * fx + fy * fy)), s=a.shape).astype(np.float32)

    # light and dark of one of our finished textures, about 1, `times` repeats across the width
    def grain(self, name, times=1, turn=0, amount=1.0):
        im = Image.open(self.src / (name + ".jpg")).convert("RGB")
        if turn:
            im = im.rotate(90 * turn, expand=True)
        side = max(round(self.nx / times), 8)
        im = im.resize((side, side), Image.LANCZOS)
        a = np.asarray(im, np.float32).mean(2)
        a = np.tile(a, (-(-self.ny // side), -(-self.nx // side)))[:self.ny, :self.nx]
        a = a / max(a.mean(), 1)
        return np.clip(1 + (a - 1) * amount, .15, 2.6)

    def fill(self, color, grain=None, mask=None):
        c = np.array(color, np.float32) * (1 if grain is None else grain[..., None])
        self.color = c * np.ones_like(self.color) if mask is None else self.color * (1 - mask[..., None]) + c * mask[..., None]

    def wrap(self, d, size):
        return (d + size / 2) % size - size / 2

    # distance inside a rectangle (positive inside), wrapping; r = corner radius
    def rect(self, x, y, w, h, r=0.0):
        dx = np.abs(self.wrap(self.x - x - w / 2, self.w)) - w / 2 + r
        dy = np.abs(self.wrap(self.y - y - h / 2, self.h)) - h / 2 + r
        return r - np.hypot(np.maximum(dx, 0), np.maximum(dy, 0)) - np.minimum(np.maximum(dx, dy), 0)

    # nearest of random points: (distance to the border between cells, cell number)
    def cells(self, nx, ny, jitter=.8, shift=0.0, warp=0.0):
        gx, gy = np.meshgrid(np.arange(nx), np.arange(ny))
        px = ((gx + .5 + (gy % 2) * shift + (self.rng.random(gx.shape) - .5) * jitter) * self.w / nx).ravel()
        py = ((gy + .5 + (self.rng.random(gx.shape) - .5) * jitter) * self.h / ny).ravel()
        x, y = self.x, self.y
        if warp:
            x, y = x + self.noise(8) * warp, y + self.noise(8) * warp
        ax, ay = nx / self.w, ny / self.h  # cells as wide as their share of the picture
        scale = min(self.w / nx, self.h / ny)
        first = np.full_like(x, 1e9); second = first.copy(); which = np.zeros(x.shape, np.int32)
        for i, (qx, qy) in enumerate(zip(px, py)):
            d = np.hypot(self.wrap(x - qx, self.w) * ax, self.wrap(y - qy, self.h) * ay)
            near = d < first
            second = np.where(near, first, np.minimum(second, d))
            which[near] = i
            first = np.where(near, d, first)
        return (second - first) * scale / 2, which

    def each(self, which, spread):  # one random value about 1 per block
        v = 1 + (self.rng.random(int(which.max()) + 1).astype(np.float32) - .5) * 2 * spread
        return v[which]

    def blocks(self, rects, gap, bevel, rough=.0, radius=1.0):
        """Raised blocks. Returns (mask of the blocks, number of the block at each point)."""
        edge = self.noise(5) * rough
        best, which = np.full_like(self.x, -1e9), np.zeros(self.x.shape, np.int32)
        for i, (x, y, w, h) in enumerate(rects):
            d = self.rect(x, y, w, h, radius) - gap / 2 + edge
            which[d > best] = i
            best = np.maximum(best, d)
        up = np.clip(best / bevel, 0, 1)
        self.height += np.sqrt(up * (2 - up)) * bevel
        return np.clip(best * self.k / 2 + .5, 0, 1), which

    def rivets(self, points, r, color=None):
        for x, y in points:
            d = np.hypot(self.wrap(self.x - x, self.w), self.wrap(self.y - y, self.h))
            dome = np.sqrt(np.clip(1 - (d / r) ** 2, 0, 1))
            self.height += dome * r * .75
            self.height -= np.exp(-((d - r * 1.12) / (r * .16)) ** 2) * r * .16
            if color is not None:
                self.fill(color, None, np.clip((r - d) * self.k / 2, 0, 1) * .8)
            self.shine += np.clip((r - d) * self.k / 2, 0, 1) * .5

    def save(self, path, depth=1.0, wear=.35, dirt=.5):
        h = self.height * depth
        gy = (np.roll(h, -1, 0) - np.roll(h, 1, 0)) * self.k / 2
        gx = (np.roll(h, -1, 1) - np.roll(h, 1, 1)) * self.k / 2
        n = 1 / np.sqrt(1 + gx * gx + gy * gy)
        light = (.62 * gy + .28 * gx + .9) * n / .9  # from above, a little from the left
        light = np.clip(light, .18, 2.1)
        near, wide = h - self.blur(h, .7), h - self.blur(h, 2.6)
        hollow = np.exp(np.minimum(near, 0) * 1.3 + np.minimum(wide, 0) * .55)
        edge = np.clip(near * 1.4, 0, 1)
        c = self.color * (light * hollow)[..., None]
        grime = np.clip(self.noise(14) * .5 + .35, 0, 1) * dirt * np.clip(.35 - wide, 0, 1)
        c *= (1 - .6 * grime)[..., None]
        c += c * (edge * wear)[..., None] + (self.shine * np.clip(light - 1.05, 0, 1) * 90)[..., None]
        c *= (1 + .10 * self.noise(20))[..., None]
        a = c / max(np.percentile(c, 99.7) / 235, .6)
        Image.fromarray(np.clip(a, 0, 255).astype(np.uint8)).save(path)


# ---- what each kind of surface looks like ----

STONE, BROWN, GREY, BLUE, RUST, GREEN, WOOD = (150, 135, 110), (140, 110, 70), (140, 140, 138), (105, 115, 145), (140, 85, 55), (110, 120, 50), (150, 100, 60)


def masonry(c, rects, color, src="city5_3", gap=2.2, bevel=2.0, rough=.35, pits=.35, moss=None, tint=.16, mortar=.42, amount=1.0):
    on, which = c.blocks(rects, gap, bevel, rough)
    c.height += (c.noise(6) * .35 + c.noise(1.6, rough=1.2) * .16) * pits * 2 * on
    c.height += (c.each(which, 1) - 1) * .5 * on
    g = c.grain(src, 1, 0, amount) * c.each(which, tint)
    c.fill(np.array(color) * mortar, c.grain("ground1_2", 2))
    c.fill(color, g, on)
    if moss is not None:
        m = np.clip(c.noise(11) * .9 + c.noise(2) * .35 - .1 + (1 - on) * .8, 0, 1)
        c.fill(moss, c.grain("ground1_6", 1), m * .8)


def rocks(c, nx, ny, color, src="city5_3", gap=.9, bevel=3.5, shift=.5, warp=.7, tint=.2, mortar=.3, jitter=.85, amount=1.0, flat=1.0):
    d, which = c.cells(nx, ny, jitter, shift, warp)
    up = np.clip((d - gap / 2) / bevel, 0, 1)
    c.height += np.sqrt(up * (2 - up)) * bevel * flat
    tilt = c.each(which, 1) - 1
    c.height += up * (tilt * .9 + c.noise(5) * .4 + c.noise(1.5, rough=1.2) * .16)
    on = np.clip((d - gap / 2) * c.k / 3, 0, 1)
    c.fill(np.array(color) * mortar, c.grain("ground1_5", 1))
    c.fill(color, c.grain(src, 1, 0, amount) * c.each(which, tint), on)
    return on


def wood(c, planks, color, gap=.7, tint=.2, turn=False, knots=True, joints=()):
    """planks: the left edges, in units; joints: (plank, y)."""
    x, y, w = (c.y, c.x, c.h) if turn else (c.x, c.y, c.w)
    edges = list(planks) + [planks[0] + w]
    which = np.zeros(x.shape, np.int32)
    d = np.full_like(x, 1e9)
    for i, (a, b) in enumerate(zip(edges, edges[1:])):
        inside = ((x - a) % w) < (b - a)
        which[inside] = i
        d = np.where(inside, np.minimum((x - a) % w, (b - x) % w), d)
    for i, at in joints:
        d = np.where(which == i, np.minimum(d, np.abs(c.wrap(y - at, c.w if turn else c.h))), d)
    n = (lambda s, st, r=1.6: c.noise(s, st, r)) if not turn else (lambda s, st, r=1.6: c.noise(s * st, 1 / st, r))
    bend = n(7, 5) * 1.4
    rings = np.sin((x + bend + c.each(which, 9)) * 3.1) * .5 + np.sin((x * 1.9 + bend * 2.3) * 4.3) * .3
    fibre = n(.5, 22, 1.0)
    crack = np.clip(n(1.1, 14, 1.3) - 1.5, 0, 1)
    up = np.clip((d - gap / 2) / 1.1, 0, 1)
    c.height += np.sqrt(up * (2 - up)) * 1.1 + rings * .09 + fibre * .07 - crack * .8
    g = (1 + rings * .13 + fibre * .15 - crack * .4) * c.each(which, tint)
    c.fill(color, np.clip(g, .2, 2) * np.where(d > gap / 2, 1, .3))


def metal(c, color, src="metal2_2", times=1, amount=1.1, rust=.35, hammer=.0, grid=0):
    c.height += c.noise(9) * .10 + c.noise(.8, rough=1.1) * .03 + (c.noise(2.6) * hammer if hammer else 0)
    c.fill(color, c.grain(src, times, 0, amount))
    if rust:
        r = np.clip(c.noise(12) * .8 + c.noise(1.6) * .4 - .55, 0, 1) * rust * 2
        c.fill(RUST, c.grain("metal2_2", 1), np.clip(r, 0, .9))
        c.height -= np.clip(r, 0, 1) * .12


def plate(c, x, y, w, h, up=1.0, bevel=.7, r=.6):
    d = c.rect(x, y, w, h, r)
    c.height += np.clip(d / bevel, 0, 1) * up
    c.height -= np.exp(-((d + .35) / .3) ** 2) * .5
    return np.clip(d * c.k / 2 + .5, 0, 1)


def row(x0, y0, x1, y1, n):
    return [(x0 + (x1 - x0) * i / max(n - 1, 1), y0 + (y1 - y0) * i / max(n - 1, 1)) for i in range(n)]


def bond(rows, cols, w=64, h=64, shift=.5):
    a, b = w / cols, h / rows
    return [((i + (j % 2) * shift) * a, j * b, a, b) for j in range(rows) for i in range(cols)]


def skulls(c, y, n, r, color):  # a frieze of plain domes with two sockets: ours, not a copy of anybody's skull
    for i in range(n):
        x = (i + .5) * c.w / n
        c.rivets([(x, y)], r, color)
        for s in (-1, 1):
            d = np.hypot(c.wrap(c.x - x - s * r * .42, c.w), (c.y - y - r * .15) * .8)
            c.height -= np.clip(1 - d / (r * .3), 0, 1) * r * .8
            c.fill((12, 10, 8), None, np.clip((r * .27 - d) * c.k / 2, 0, 1))


def water(c, color, streak=1.0):
    a = c.noise(9, .6) + c.noise(4) * .4
    c.fill(color, np.clip(1 + (.38 * a + .16 * np.abs(c.noise(7))) * streak, .3, 2))


T = {}


def tex(name, w=64, h=64, **save):
    def keep(f):
        T[name] = (w, h, f, save)
        return f
    return keep


# e1m2, e2m2, start: the wizard's castle
tex("wbrick1_5")(lambda c: masonry(c, [(0, 0, 64, 33), (-30, 33, 64, 31)], BROWN, gap=2.0))
tex("wiz1_4")(lambda c: masonry(c, [(-32, 0, 64, 32), (2, 32, 64, 32)], (190, 160, 135), "city5_3", gap=2.4))
tex("wswamp2_1")(lambda c: masonry(c, [(0, 0, 64, 33), (-30, 33, 64, 31)], BROWN, gap=2.0, moss=(95, 105, 35)))
tex("wswamp2_2")(lambda c: masonry(c, [(0, 0, 64, 33), (-30, 33, 64, 31)], (120, 120, 55), gap=1.6, moss=(105, 115, 35)))
tex("bricka2_4")(lambda c: masonry(c, [(-1, 0, 64, 33), (-32, 33, 33, 31), (1, 33, 31, 31)], (150, 120, 75), gap=3, bevel=3.4, rough=.5, pits=.6))
tex("wall14_5")(lambda c: masonry(c, [(0, 0, 64, 32), (-30, 32, 34, 32), (4, 32, 30, 32)], (150, 150, 160), "city5_3", gap=3, bevel=3, rough=.4, pits=.6))
tex("church1_2")(lambda c: masonry(c, [(0, -8, 38, 22), (38, -8, 26, 22), (-6, 20, 64, 28)] , (170, 110, 80), "city5_3", gap=5, bevel=5, rough=.45, pits=.7))
tex("city2_3")(lambda c: masonry(c, bond(8, 3), (145, 125, 80), "city2_8", gap=1.3, bevel=1.0, rough=.25, tint=.28, amount=.6))
tex("city4_1")(lambda c: masonry(c, HERRING, (110, 110, 35), "city4_2", gap=1.2, bevel=1.0, rough=.15, tint=.2))
tex("city4_6")(lambda c: masonry(c, HERRING, (90, 78, 60), "city4_2", gap=1.2, bevel=1.0, rough=.15, tint=.2))
HERRING = [(0, 0, 32, 16), (32, 0, 16, 16), (48, 0, 16, 32), (0, 16, 16, 32), (16, 16, 32, 16), (16, 32, 16, 32), (32, 32, 32, 16), (0, 48, 16, 16), (32, 48, 32, 16)]
tex("city1_4")(lambda c: (masonry(c, bond(8, 3), (150, 115, 70), "city5_3", gap=.5, bevel=.6, rough=.5, tint=.1, mortar=.7)))


@tex("afloor1_8")
def _(c):
    masonry(c, [(0, 0, 32, 32), (32, 0, 32, 32), (0, 32, 32, 32), (32, 32, 32, 32)], (185, 135, 60), "city5_3", gap=2.2, bevel=1.4, rough=.2, tint=.0)
    c.color *= np.where((c.x < 32) == (c.y < 32), .72, 1.18)[..., None]


@tex("city3_4", depth=1.2)
def _(c):
    c.height += c.noise(5) * .4 + c.noise(1.2, rough=1.2) * .15
    hole = np.clip(c.noise(3.2) - 1.1, 0, 1)
    c.height -= hole * 2.2
    c.fill((160, 120, 65), c.grain("city5_3") * (1 - hole * .5))


tex("rock3_8")(lambda c: rocks(c, 7, 3, (165, 105, 80), "city5_3", gap=.6, bevel=2.4, warp=.7, tint=.3))
tex("rock3_7")(lambda c: rocks(c, 3, 4, (180, 105, 85), "city5_3", gap=1.0, bevel=4, tint=.2))
tex("rock4_1", 128, 128)(lambda c: rocks(c, 9, 15, (125, 105, 65), gap=1.2, bevel=3, tint=.3))
tex("rock4_2", 128, 128)(lambda c: rocks(c, 11, 10, (140, 115, 75), gap=1.0, bevel=4, tint=.25, jitter=1.0, warp=1.5))
tex("rock5_2", 128, 128)(lambda c: rocks(c, 8, 9, (100, 80, 70), "ground1_5", gap=1.0, bevel=2, tint=.18, warp=1.2))
tex("bricka2_2")(lambda c: rocks(c, 4, 5, (150, 110, 70), gap=1.4, bevel=4, tint=.2, warp=1.2))
tex("afloor1_3")(lambda c: rocks(c, 4, 4, (165, 125, 70), gap=1.4, bevel=1.1, tint=.15, mortar=.35, warp=.5))
tex("bricka2_1")(lambda c: (rocks(c, 4, 5, (110, 78, 50), gap=.4, bevel=4, tint=.2, warp=1.2),
                           c.fill((190, 120, 45), c.grain("city5_3"), np.clip(1.0 - c.height * .8, 0, 1) * .8)))


@tex("wgrnd1_6")
def _(c):
    c.fill((95, 100, 30), c.grain("ground1_6"))
    d, which = c.cells(4, 4, .9, .5, .8)
    big = c.each(which, 1) > .85
    up = np.clip((d - 1.6) / 3, 0, 1) * big
    c.height += np.sqrt(up * (2 - up)) * 4 + c.noise(1.2, rough=1.1) * .25
    c.fill((95, 75, 65), c.grain("city5_3"), np.clip(up * 6, 0, 1))


@tex("wgrass1_1")
def _(c):
    d, which = c.cells(6, 6, 1.0, .5, 2)
    t = c.each(which, 1) * 3
    blade = np.sin((c.x * np.round(np.cos(t) * 3) + c.y * np.round(np.sin(t) * 3 + 1)) * 2 * np.pi / 64 * 6 + c.noise(4) * .8)
    c.height += blade * .5 + np.clip(d, 0, 3) * .7
    c.fill((125, 120, 50), c.grain("ground1_6") * (1 + .25 * blade))


@tex("wswamp1_2", depth=1.1)
def _(c):  # roots over a mossy net
    d, _w = c.cells(4, 4, .9, .5, 1.5)
    root = np.exp(-(d / 1.7) ** 2)
    e, _w = c.cells(7, 7, 1.0, .5, 1)
    vine = np.exp(-(e / .7) ** 2)
    c.height += np.sqrt(root) * 5 + vine * 1.5 + c.noise(1.5, rough=1.2) * .2
    c.fill((45, 38, 18), c.grain("ground1_5"))
    c.fill((125, 130, 30), c.grain("ground1_6"), np.clip(vine + root * .5, 0, 1))
    c.fill((130, 95, 60), c.grain("city5_3"), np.clip(root * 1.8 - .8, 0, 1))


# wood
tex("wizwood1_5")(lambda c: (wood(c, [0, 16, 32.5, 48.5], (165, 70, 35), joints=((0, 32), (2, 32))), c.rivets([(x, y) for x in (3, 13, 35.5, 45.5) for y in (29.5, 34.5)], .7, (60, 50, 45))))
tex("wizwood1_3")(lambda c: wood(c, [0], (105, 75, 48), gap=.01))
tex("wizwood1_8")(lambda c: wood(c, [0, 8, 18, 28, 33, 48, 53], (110, 78, 48), joints=((0, 32), (4, 33))))
tex("wwood1_7")(lambda c: wood(c, [0], (175, 125, 70), gap=.01))
tex("wood1_1")(lambda c: wood(c, [0, 11, 21, 32, 43, 53], (160, 115, 65), gap=.35))
tex("az1_6", 32, 64)(lambda c: (wood(c, [0], (160, 110, 60), gap=.01), c.blocks([(0, 0, 32, 64)], .8, 1.4)))


@tex("woodflr1_4")
def _(c):
    wood(c, [0, 16, 32, 48], (165, 120, 60), gap=.5)
    h1, c1 = c.height.copy(), c.color.copy()
    c.height[:] = 0
    wood(c, [0, 16, 32, 48], (125, 88, 45), gap=.5)
    even = (c.x < 32) == (c.y < 32)
    c.height, c.color = np.where(even, h1, c.height), np.where(even[..., None], c1, c.color)
    c.blocks([(0, 0, 32, 32), (32, 0, 32, 32), (0, 32, 32, 32), (32, 32, 32, 32)], .6, .8)


def banded(c, planks, color, top, bottom, band=(110, 115, 140)):
    wood(c, planks, color)
    for y, h in ((0, top), (64 - bottom, bottom)):
        if h:
            on = plate(c, -8, y, 80, h, 2.2)
            c.fill(band, c.grain("metal2_2", 1), on)
            c.rivets([(4 + 8 * i, y + h * .5) for i in range(8)], 1.5, (130, 135, 160))


tex("wizwood1_4")(lambda c: banded(c, [0, 32.5], (165, 70, 35), 8, 8))
tex("wwood1_5")(lambda c: banded(c, [0, 14, 24, 33, 46, 57], (170, 125, 75), 15, 0))


@tex("metal5_6")
def _(c):
    wood(c, [0, 8, 16, 24, 32, 40, 48, 56], (105, 72, 42))
    reach = 17 + 8 * np.sqrt(np.clip(1 - (c.wrap(c.x - 8, 16) / 8) ** 2, 0, 1))
    d = reach - c.y
    on = np.clip(d * c.k / 2, 0, 1)
    c.height += np.clip(d, 0, 1) * 1.6 + on * c.noise(2) * .1
    c.fill((95, 88, 90), c.grain("metal1_6"), on)
    c.rivets([(8 + 16 * i, 20) for i in range(4)] + [(4 + 8 * i, 4) for i in range(8)], 1.2, (120, 115, 115))


# metal
tex("wizmet1_2")(lambda c: (metal(c, (95, 85, 85), rust=.7), c.rivets([(8 + 16 * i, 8 + 16 * j) for i in range(4) for j in range(4)], 2.3, (75, 78, 100))))
tex("wizmet1_6")(lambda c: (metal(c, (100, 105, 130), rust=.12), mesh(c, 16, .55)))
tex("wizmet1_8")(lambda c: (metal(c, (125, 95, 65), "metal2_2", rust=.2), mesh(c, 12, .7)))
tex("wizmet1_7")(lambda c: (metal(c, (120, 80, 55), "metal2_2", rust=.5, hammer=.12), c.blocks([(0, 0, 64, 64)], 1.4, 1.2)))
tex("wizmet1_1")(lambda c: (metal(c, (95, 95, 105), rust=.2), c.blocks([(0, 0, 64, 64)], 2, 2), scratches(c)))
tex("wiz1_1")(lambda c: (metal(c, (62, 66, 90), rust=.08), c.blocks([(0, 0, 64, 64)], 1.5, 2.2), c.rivets([(8, 8), (56, 8), (8, 56), (56, 56)], 2.4, (90, 95, 125))))
tex("nmetal2_6")(lambda c: metal(c, (100, 105, 130), "metal1_6", rust=.12, hammer=.1))
tex("m5_8")(lambda c: metal(c, (100, 105, 130), "metal1_6", rust=.05, amount=.6))
tex("wmet4_5")(lambda c: (metal(c, (100, 100, 85), "metal4_5", rust=.3), streaks(c, .22)))
tex("wmet4_4")(lambda c: (metal(c, (100, 100, 85), "metal4_5", rust=.3), streaks(c, .15), c.blocks([(0, 0, 64, 32), (0, 32, 64, 32)], 1.3, 1.6)))
tex("cop1_6")(lambda c: (metal(c, (105, 65, 50), "cop1_1", rust=.2), c.rivets([(4 + 8 * i, y) for i in range(8) for y in (4, 60)] + [(x, 4 + 8 * i) for i in range(1, 7) for x in (4, 60)], 1.6, (80, 55, 50))))
tex("cop1_5")(lambda c: (metal(c, (130, 85, 60), "cop1_1", rust=.2), c.rivets([(8, 8), (56, 8)], 2.0, (90, 70, 60))))
tex("tech10_2", 128, 128)(lambda c: (metal(c, (155, 110, 58), "metal2_2", rust=.1, amount=.7), c.rivets([(x, 8 + 16 * i) for i in range(8) for x in (6, 122)], 2.3, (140, 110, 80))))


def mesh(c, n, deep):  # a pressed honeycomb of dimples
    s = 64 / n
    u, v = c.x / s, c.y / s * 1.0
    a = np.sin(2 * np.pi * u) * np.sin(np.pi * 2 * v * .5)
    c.height += a * deep * .7


def scratches(c):
    c.height -= np.clip(np.abs(np.sin((c.x + c.y) * 2 * np.pi / 64 * 9 + c.noise(9) * 1.5)) * -4 + .7, 0, 1) * .35


def streaks(c, amount):
    s = c.noise(.9, 6, 1.1)
    c.height += s * amount
    c.color *= np.clip(1 + s * amount, .4, 1.8)[..., None]


@tex("wizmet1_3")
def _(c):  # corrugated bars
    for a, b in ((0, 6), (8, 12), (16, 25), (27, 31), (33, 38), (41, 50), (52, 57), (59, 63)):
        t = np.clip(((c.x - a) / (b - a)), 0, 1)
        c.height += np.where((t > 0) & (t < 1), np.sqrt(np.maximum(1 - (2 * t - 1) ** 2, 0)) * (b - a) * .45, 0)
    bars = c.height.copy()
    metal(c, (100, 105, 135), rust=.4)
    streaks(c, .15)
    c.color *= np.clip(.25 + bars, 0, 1)[..., None]


@tex("metal2_4")
def _(c):
    metal(c, (125, 85, 65), "metal2_2", rust=.6)
    for r in ((0, 0, 44, 28), (44, 0, 20, 14), (44, 14, 20, 26), (8, 28, 36, 36), (44, 40, 20, 24), (-20 + 64, 40, 28, 24)):
        plate(c, *r, up=float(c.rng.random()) * .9 + .5)
    c.rivets([(3.5, 3.5), (40.5, 3.5), (3.5, 24.5), (40.5, 24.5), (47.5, 4), (60, 4), (47.5, 17.5), (60, 36), (11.5, 31.5), (40.5, 31.5), (11.5, 60.5), (40.5, 60.5), (60, 60)], 1.7, (130, 100, 85))


@tex("metal5_4")
def _(c):  # fish scales: each row over the one below
    c.fill((85, 105, 95), c.grain("cop1_2", 1, 0, .8))
    top = np.zeros_like(c.x)
    shade = np.ones_like(c.x)
    for j in range(7):  # from the top row down, later rows lie under
        cy = j * 16 - 16
        dx = c.wrap(c.x - (j % 2) * 16, 32)
        d = 17.2 - np.hypot(dx, (c.y - cy))
        new = (d > 0) & (top == 0) & (c.y >= cy - 1)
        lift = np.sqrt(np.clip(d / 3, 0, 1)) * 2.6 + np.clip(c.y - cy, 0, 17) * .06
        top = np.where(new, lift + .01, top)
        shade = np.where(new, np.clip(.35 + d / 2.0, .35, 1), shade)
    c.height += top + c.noise(1.5, rough=1.1) * .12
    c.color *= shade[..., None]


@tex("m5_5")
def _(c):
    metal(c, (100, 105, 130), "metal1_6", rust=.05, amount=.6)
    edge = 14 + np.abs(c.wrap(c.x, 16)) * 1.0
    d = edge - c.y
    on = np.clip(d * c.k / 2, 0, 1)
    c.height += np.clip(d, 0, 1.2) * 1.6
    c.fill((110, 85, 65), c.grain("metal2_2"), on)
    c.rivets([(8 + 16 * i, 12) for i in range(4)], 1.9, (70, 65, 65))


@tex("wmet4_3")
def _(c):
    metal(c, (100, 100, 85), "metal4_5", rust=.3)
    streaks(c, .2)
    c.fill((120, 105, 75), c.grain("metal2_2"), plate(c, -8, 0, 80, 19, 1.6))
    skulls(c, 8, 5, 5, (150, 130, 90))


def dado(c, y):  # the frieze over the bigger walls
    c.fill((125, 105, 75), c.grain("metal2_2"), plate(c, -8, 0, 80, y, 2.0))
    skulls(c, y * .48, 4, y * .3, (155, 130, 85))
    c.rivets([(4 + 8 * i, y - 2.4) for i in range(8)], 1.1, (110, 100, 90))


tex("metal4_2")(lambda c: (metal(c, (100, 100, 115), "metal1_6", rust=.2), dado(c, 30)))
@tex("metalt2_7")
def _(c):
    rocks(c, 4, 4, (125, 90, 90), gap=.7, bevel=2.5)
    c.height *= np.clip((c.y - 30) * c.k / 2, 0, 1)  # the frieze starts from a flat plate
    dado(c, 30)


@tex("metalt1_1")
def _(c):
    metal(c, (105, 105, 115), "metal1_6", rust=.35)
    for cx in (16, 48):
        r = np.hypot(c.x - cx, c.y - 42)
        for q in (13, 9):
            c.height += np.sqrt(np.clip(1 - ((r - q) / 1.5) ** 2, 0, 1)) * 1.6
        a = np.arctan2(c.y - 42, c.x - cx)
        spiral = np.abs(((r - (a / (2 * np.pi)) * 8) + 4) % 8 - 4)
        c.height += np.sqrt(np.clip(1 - (spiral / 1.1) ** 2, 0, 1)) * (r < 8) * 1.3
    dado(c, 20)


@tex("metal5_3")
def _(c):  # a key pattern in old copper
    metal(c, (150, 80, 55), "cop1_1", rust=.2)
    cell = ["11111100", "10000100", "10110100", "10100100", "10111100", "10000000", "11111111", "00000000"]
    p = np.array([[int(v) for v in r] for r in cell], np.float32)
    p = np.kron(np.ones((2, 2)), p)
    m = p[(c.y / 4).astype(int) % 16, (c.x / 4).astype(int) % 16]
    m = np.clip(c.blur(m, .35) * 2 - .5, 0, 1).astype(np.float32)
    c.height += m * 1.8
    c.fill((70, 115, 95), c.grain("cop1_2"), m * .85)


@tex("m5_3")
def _(c):  # bronze rings, open to the dark
    c.fill((62, 62, 70), c.grain("metal1_6"))
    m = np.zeros_like(c.x)
    for cx, cy in ((0, 0), (64, 0), (0, 64), (64, 64), (32, 32)):
        r = np.hypot(c.x - cx, c.y - cy)
        m = np.maximum(m, np.clip(6.5 - np.abs(r - 26), 0, 2) / 2)
    c.height += m * 4
    c.fill((160, 120, 60), c.grain("metal2_2"), np.clip(m * 3, 0, 1))


@tex("ceiling1_3")
def _(c):
    metal(c, (150, 95, 75), "cop1_1", rust=.2)
    d = np.abs(c.x - 32) + np.abs(c.y - 32)
    q = np.maximum(np.abs(c.x - 32), np.abs(c.y - 32))
    for r in (60, 50, 40, 31):
        c.height += np.sqrt(np.clip(1 - ((d - r) / 2.2) ** 2, 0, 1)) * 1.8 * (q > 17)
    for r in (16, 11, 6):
        c.height += np.clip(r - q, 0, 1) * 1.6
    c.fill((65, 110, 90), c.grain("cop1_2"), np.clip(c.noise(7) * .4 + .3 - c.height * .12, 0, .8))


# aerowalk's plates
def panel(c, cuts, color=(155, 110, 58)):
    metal(c, color, "metal2_2", rust=.1, amount=.7)
    for y, h in cuts:
        plate(c, -8, y, 144, h, 1.6, 1.0)


@tex("pwall3", 128, 256)
def _(c):
    panel(c, ((0, 64), (66, 124), (192, 64)))
    c.rivets([(8 + 16 * i, y) for i in range(8) for y in (56, 74, 182, 200)], 2.0, (140, 110, 80))


def vee(c, y0, y1, side, slats):  # the funnel of rivets between two bays
    t = np.clip((c.y - y0) / (y1 - y0), 0, 1)
    half = 38 - 24 * t
    d = np.abs(c.x - 64) - half
    on = np.clip(d * c.k / 3, 0, 1) * np.clip((c.y - y0) * c.k / 3, 0, 1) * np.clip((y1 + 14 - c.y - np.clip(24 - d, 0, 24) * 0) * c.k / 3, 0, 1)
    c.height -= c.blur(on, .5) * 3
    c.fill(side, c.grain("sfloor3_2" if slats else "metal2_2"), on)
    if slats:
        c.height += on * np.sin(c.y * 2 * np.pi / 6) * 1.0
    c.rivets([(64 + s * (30 - 22 * i / 6), y0 + 6 + (y1 - y0 - 8) * i / 6) for i in range(7) for s in (-1, 1)], 2.0, (140, 110, 80))


tex("techp_2", 128, 256)(lambda c: (panel(c, ((0, 62), (190, 66))), vee(c, 82, 174, (110, 78, 45), False), c.rivets([(8 + 16 * i, y) for i in range(8) for y in (55, 200, 246)], 2.0, (140, 110, 80))))
tex("pwall2", 128, 192)(lambda c: (panel(c, ((0, 64),)), vee(c, 78, 158, (200, 165, 145), True), c.rivets([(8 + 16 * i, y) for i in range(8) for y in (8, 56)], 2.0, (140, 110, 80))))
tex("tech08_1", 128, 128)(lambda c: (panel(c, ()), vee(c, 20, 100, (200, 165, 145), True)))
tex("pwall1", 128, 128)(lambda c: (panel(c, ((0, 62), (64, 64))), c.rivets([(8 + 16 * i, y) for i in range(8) for y in (8, 56, 72, 120)], 2.0, (140, 110, 80))))


@tex("twall2_6")
def _(c):  # pipes
    c.fill((60, 55, 55), c.grain("comp1_1"))
    for y, r in ((5, 5), (31, 5.5), (38.5, 3), (50, 4), (58, 5)):
        t = c.wrap(c.y - y, 64) / r
        on = np.abs(t) < 1
        c.height += np.where(on, np.sqrt(np.maximum(1 - t * t, 0)) * r * .8, 0)
        c.fill((165, 125, 110), c.grain("tech01_2", 1), np.clip((1 - np.abs(t)) * r * c.k / 2, 0, 1))
    c.rivets([(8 + 16 * i, 31) for i in range(4)], 1.6)


tex("qstairs4", 64, 16)(lambda c: (c.fill((120, 120, 120), c.grain("city5_3") * np.where(c.y < 8, 1, .3)), c.blocks([(0, 0, 64, 8), (0, 8, 64, 8)], .5, 1)))
tex("113", 128, 128)(lambda c: (c.fill((40, 40, 42), c.grain("city5_3")), c.blocks([(0, 0, 128, 128)], .01, .5)))
tex("fb_blue_l", 16, 16)(lambda c: c.fill((215, 250, 255)))
tex("#04water1")(lambda c: water(c, (95, 70, 38)))
tex("#04water2")(lambda c: water(c, (85, 65, 38)))
tex("#water2")(lambda c: water(c, (60, 62, 88)))


def crate(c, tone):
    wood(c, [0, 12, 26, 39, 52], tone, turn=True, gap=.5)
    c.height *= .7
    for r in ((-4, 0, 72, 10), (-4, 52, 72, 12), (0, 0, 6, 64), (58, 0, 6, 64)):
        on = plate(c, *r, up=2.0)
        c.fill((95, 66, 45), c.grain("metal2_2", 1), on)
    c.rivets([(3, 5), (61, 5), (3, 57), (61, 57), (3, 31), (61, 31)] + [(14 + 12 * i, y) for i in range(4) for y in (5, 58)], 1.2, (130, 100, 75))
    r = np.hypot(c.x - 32, c.y - 31)  # our own mark: the N arrow in a ring
    mark = np.clip(1.3 - np.abs(r - 13), 0, 1)
    arrow = (np.abs(c.x - 32 + (31 - c.y) * .55) < 1.8) & (np.abs(c.y - 31) < 8) | (np.abs(c.x - 27) < 1.5) & (np.abs(c.y - 31) < 8) | (np.abs(c.x - 37) < 1.5) & (np.abs(c.y - 31) < 8)
    c.fill((40, 26, 18), None, np.clip(np.maximum(mark, arrow) * (.75 + .2 * c.noise(1)), 0, .9))


tex("crate1_side")(lambda c: crate(c, (140, 105, 55)))
tex("crate0_side")(lambda c: crate(c, (120, 95, 60)))


def gate(c, tone):  # crossed bars over the dark
    c.fill((14, 11, 9))
    m = np.maximum(np.clip(5 - np.abs(c.wrap(c.x, 16)), 0, 1.5), np.clip(4 - np.abs(c.wrap(c.y - 0, 16)), 0, 1.5)) / 1.5
    c.height += m * 2.5
    c.fill(tone, c.grain("metal2_2"), np.clip(m * 2, 0, 1))
    c.rivets([(16 * i, 16 * j) for i in range(2) for j in range(2)], 1.6, tone)


tex("door03_5", 32, 32)(lambda c: gate(c, (100, 75, 45)))
tex("door03_3", 32, 32)(lambda c: gate(c, (170, 95, 65)))


# ztndm4, ztndm6
def shutter(c, color, y0, y1, step, src="metal2_2"):  # a rolled shutter between y0 and y1
    metal(c, color, src, rust=.35)
    on = np.clip((c.y - y0) * c.k / 3, 0, 1) * np.clip((y1 - c.y) * c.k / 3, 0, 1)
    wave = np.abs(np.sin(c.y * np.pi / step))
    c.height += on * np.sqrt(wave) * step * .32
    c.color *= (1 - on * .55 * (1 - wave) ** 2)[..., None]


def slots(c, boxes, color, lit=False):  # sunk openings: dark bars, or lamps
    for x, y, w, h in boxes:
        on = np.clip(c.rect(x, y, w, h, min(w, h) * .3) * c.k / 2, 0, 1)
        c.height -= c.blur(on, .25) * 1.6
        c.fill(color, None if lit else c.grain("metal1_6"), on)


STEEL, DARK = (100, 105, 130), (62, 66, 90)


def bay(c, lit):
    shutter(c, (125, 100, 55), 24, 100, 4)
    for y, h in ((0, 24), (100, 28)):
        c.fill(DARK, c.grain("metal1_6"), plate(c, -8, y, 144, h, 1.8, 1.0))
    slots(c, [(5.5 + 6 * i, 4, 3.4, 9) for i in range(20)], (120, 125, 150))
    for x in (20, 53, 86):
        slots(c, [(x, y, 25, 4.2) for y in ((106, 113) if lit else (105, 110, 115))], (255, 225, 190) if lit else (105, 110, 135), lit)
    if lit:
        c.color *= np.where(c.color.max(2) > 240, 1, .42)[..., None]  # beside its lamps
    c.rivets([(6, 105), (122, 105), (6, 122), (122, 122), (6, 19), (122, 19)], 1.8, (90, 95, 125))


tex("ztn_pn1", 128, 128)(lambda c: bay(c, True))
tex("head_mt6", 128, 128)(lambda c: bay(c, False))
tex("ztn_pn2")(lambda c: (shutter(c, (125, 95, 60), 9, 57, 4), c.fill(DARK, c.grain("metal1_6"), plate(c, -8, 58, 80, 8, 1.2)), c.fill(DARK, c.grain("metal1_6"), plate(c, -8, -2, 80, 9, 1.2)), c.rivets([(8 + 16 * i, 61) for i in range(4)], 1.6, STEEL)))
tex("iktkfl02")(lambda c: shutter(c, (150, 72, 40), 0, 64, 32 / 7))
tex("iktkfl01")(lambda c: shutter(c, (72, 78, 42), 0, 64, 32 / 7))
tex("head_mt7")(lambda c: (metal(c, (95, 70, 60), rust=.4), plate(c, 1, 1, 62, 62, 1.2), slots(c, [(7, 6 + 8 * i, 50, 2.6) for i in range(7)], (8, 7, 7)), c.rivets([(4, 4), (60, 4), (4, 60), (60, 60)], 1.5, STEEL)))


def banded_brick(c, bands):  # bricks with riveted bands of iron
    masonry(c, bond(16, 4, 64, 128), (165, 90, 52), "city2_8", gap=1.1, bevel=.9, rough=.25, tint=.22, amount=.7)
    for y, h, rows in bands:
        c.height *= 1 - np.clip(c.rect(-8, y, 80, h) * c.k / 2 + .5, 0, 1)  # the bricks do not show through
        on = plate(c, -8, y, 80, h, 2.8, .8)
        c.fill((72, 66, 68), c.grain("metal1_6"), on)
        c.rivets([(8 + 16 * i, r) for i in range(4) for r in rows], 2.1, (78, 80, 105))


tex("zmet01a", 64, 128)(lambda c: banded_brick(c, ((0, 16, (8,)), (63, 33, (72, 88)))))
tex("zmet02a", 64, 128)(lambda c: banded_brick(c, ((95, 33, (104, 120)),)))
tex("zmet03a", 64, 128)(lambda c: banded_brick(c, ((47, 33, (56, 72)),)))


# bravado
tex("wtbb5_2", 128, 256)(lambda c: (panel(c, ((0, 30), (32, 14), (48, 14), (64, 126), (192, 64))), c.rivets([(8 + 16 * i, y) for i in range(8) for y in (39, 74, 180)], 1.8, (140, 110, 80))))


@tex("wtbb5_3", 128, 256)
def _(c):
    panel(c, ((0, 64), (194, 62)))
    vee(c, 78, 158, (205, 175, 155), True)
    c.rivets([(8 + 16 * i, y) for i in range(8) for y in (8, 56, 202, 248)], 1.8, (140, 110, 80))
    slots(c, [(-8, 181, 64, 5), (72, 181, 64, 5)], (185, 225, 255), True)


@tex("wtbb5_1", 128, 128)
def _(c):
    panel(c, ((0, 62),))
    d = np.abs(((c.x + c.y * .9) % 64) - 32)  # a leaning trench of machinery, twice across
    on = np.clip((11 - d) * c.k / 3, 0, 1) * np.clip((c.y - 70) * c.k / 3, 0, 1) * np.clip((118 - c.y) * c.k / 3, 0, 1)
    c.height -= c.blur(on, .5) * 4
    c.fill((75, 72, 85), c.grain("comp1_1", 2), on)
    c.rivets([(8 + 16 * i, y) for i in range(8) for y in (8, 55)], 2.0, (140, 110, 80))


@tex("sf45bb5", 128, 128)
def _(c):  # a tread plate between two gutters
    metal(c, (95, 82, 70), "metal2_2", rust=.2)
    c.height += np.maximum(np.sin(c.x * np.pi / 2) * np.sin(c.y * np.pi / 2), 0) * .8
    c.blocks([(16 + 32 * i, 32 * j, 32, 32) for i in range(3) for j in range(4)], 1.2, 1.0, radius=.5)
    for x in (0, 112):
        c.fill((160, 118, 62), c.grain("metal2_2"), plate(c, x, -8, 16, 144, 2.2, 1.5))


@tex("grad", 16, 16)
def _(c):
    c.fill((70, 50, 38))
    d = np.abs(c.y - 7.5)
    c.fill((62, 64, 150), None, np.clip(1.6 - d / 2.6, 0, 1))
    c.fill((190, 190, 255), None, np.clip(1.5 - d, 0, 1))


# cmt4, cmt5b
tex("wmet4_2")(lambda c: (metal(c, (110, 100, 80), "metal4_5", rust=.3), streaks(c, .22), dado(c, 30)))
tex("ecop1_1")(lambda c: (metal(c, (120, 75, 50), "cop1_1", rust=.2), c.fill((45, 85, 65), c.grain("cop1_2"), np.clip(c.noise(8) * .6 + .1, 0, .85))))
tex("egypt19")(lambda c: (masonry(c, [(0, 64 / 10 * i, 64, 64 / 10) for i in range(10)], (165, 128, 78), "city5_3", gap=1.5, bevel=1.8, rough=.35, tint=.1)))
tex("dungwood3")(lambda c: wood(c, [0, 32], (110, 92, 78), tint=.12))
tex("#04mwat1")(lambda c: water(c, (88, 64, 34)))
tex("#b_water")(lambda c: water(c, (70, 72, 108), 1.3))


# start, e1m2, e2m2, e3m7, dm1
tex("cop2_3")(lambda c: (metal(c, (135, 85, 58), "cop1_1", rust=.3), c.fill((60, 110, 95), c.grain("cop1_2"), np.clip(c.noise(9) * .6 + .2, 0, .85))))
tex("cop2_5")(lambda c: (metal(c, (115, 88, 62), "cop1_1", rust=.2), c.fill((70, 88, 82), c.grain("cop1_2"), np.clip(c.noise(9) * .5 + .1, 0, .7))))
tex("wall9_8")(lambda c: (masonry(c, [(0, 0, 32, 32), (32, 0, 32, 32), (0, 32, 32, 32), (32, 32, 32, 32)], (110, 85, 68), "metal2_2", gap=1.8, bevel=2.2, rough=.1, tint=0, pits=.2),
                          c.color.__imul__(np.where(((c.x < 32) == (c.y < 32))[..., None], (1.05, 1, .95), (.55, .68, 1.1)).astype(np.float32))))


@tex("+0slip")
def _(c):
    metal(c, (150, 120, 105), "metal2_2", rust=.15)
    on = np.clip(c.rect(8, 8, 48, 48, 4) * c.k / 2, 0, 1)
    c.height -= c.blur(on, .3) * 3
    c.fill((175, 22, 16), None, on)
    for i in range(4):
        p = plate(c, 10.5 + 11 * i, 11, 8.5, 42, 2.4, .8)
        c.fill((95, 78, 55), c.grain("metal2_2"), p)
        slots(c, [(12 + 11 * i, 19, 5.5, 4)], (225, 180, 95), True)
        slots(c, [(12 + 11 * i, 28 + 3 * k, 5.5, 1.4) for k in range(5)], (30, 24, 20))
    c.rivets([(4, 4), (60, 4), (4, 60), (60, 60)], 2.2, (150, 125, 112))


@tex("metal6_4", 32, 32)
def _(c):  # a plate with a ring
    metal(c, (105, 95, 90), "metal1_6", rust=.3)
    plate(c, 1, 1, 30, 30, 1.0, .8)
    r = np.hypot(c.x - 16, c.y - 16)
    on = np.sqrt(np.clip(1 - ((r - 7) / 2) ** 2, 0, 1))
    c.height += on * 2
    c.fill((165, 130, 108), c.grain("metal2_2"), np.clip(on * 3, 0, 1))
    c.rivets([(5, 5), (27, 5), (5, 27), (27, 27)], 1.8, (150, 115, 95))


@tex("door04_1", 128, 192)
def _(c):  # two iron leaves under an arch, with a wheel over the seam
    metal(c, (165, 95, 65), "metal2_2", rust=.4)
    x, y = np.abs(c.x - 64), c.y
    top = np.hypot(x, np.maximum(64 - y, 0))  # 64 at the arch
    leaf = np.clip((58 - top) * c.k / 3, 0, 1) * np.clip((184 - y) * c.k / 3, 0, 1)
    bar = np.maximum(np.clip(3.4 - np.abs(((x - 3) % 11) - 0) , 0, 1), np.clip(3.2 - np.abs(((y - 6) % 15) - 7.5), 0, 1))
    hole = leaf * (1 - np.clip(bar, 0, 1)) * np.clip((x - 4) * c.k / 3, 0, 1)
    c.height -= c.blur(hole, .4) * 3.5
    c.fill((30, 20, 15), c.grain("metal1_6"), hole * .9)
    for y0 in (56, 100, 150):
        c.fill((150, 85, 58), c.grain("metal2_2"), plate(c, 6, y0, 116, 10, 2.2) )
        c.rivets([(12 + 104 / 9 * i, y0 + 5) for i in range(10)], 1.8, (175, 110, 80))
    r = np.hypot(x, y - 108)
    c.height += np.sqrt(np.clip(1 - ((r - 13) / 3) ** 2, 0, 1)) * 4
    a = np.arctan2(y - 108, c.x - 64)
    c.height += np.clip(np.cos(a * 8) * 3, 0, 1) * np.clip((21 - r), 0, 1) * np.clip(r - 14, 0, 1) * 2.4
    c.fill((180, 110, 78), c.grain("metal2_2"), np.clip((16 - np.abs(r - 8)) * c.k / 3, 0, 1) * np.clip((21 - r) * c.k / 3, 0, 1) * np.clip((r - 9) * c.k / 3, 0, 1))
    c.height -= np.clip(1.2 - x, 0, 1) * 4  # the seam
    c.color *= (1 - .7 * np.clip(1.4 - x, 0, 1))[..., None]


@tex("slip1", 128, 192)
def _(c):  # the inside of a machine: boards, ducts, slots and one screen
    metal(c, (150, 98, 66), "comp1_1", rust=.2)
    left = [(4, 4, 120, 184)]
    while left:  # cut into boxes until they are small
        bx, by, bw, bh = left.pop()
        if max(bw, bh) > 34 and min(bw, bh) > 8 or bw * bh > 1500:
            k = .35 + .3 * c.rng.random()
            if bw * (.7 + .6 * c.rng.random()) > bh:
                left += [(bx, by, bw * k, bh), (bx + bw * k, by, bw * (1 - k), bh)]
            else:
                left += [(bx, by, bw, bh * k), (bx, by + bh * k, bw, bh * (1 - k))]
            continue
        tone = [(165, 105, 70), (120, 80, 58), (140, 110, 80), (100, 75, 62)][int(c.rng.integers(4))]
        c.fill(tone, c.grain("metal2_2"), plate(c, bx + .8, by + .8, bw - 1.6, bh - 1.6, 1 + 2 * float(c.rng.random())))
        what, inner = int(c.rng.integers(4)), (bx + 3, by + 3, bw - 6, bh - 6)
        if min(inner[2:]) < 3:
            continue
        if what == 0:
            slots(c, [(inner[0], inner[1] + 3 * i, inner[2], 1.5) for i in range(int(inner[3] // 3))], (22, 16, 14))
        elif what == 1:
            slots(c, [(inner[0] + 3.4 * i, inner[1], 1.8, inner[3]) for i in range(int(inner[2] // 3.4))], (120, 28, 18))
        elif what == 2:
            c.rivets([(inner[0] + 4 * i + 2, inner[1] + 4 * j + 2) for i in range(int(inner[2] // 4)) for j in range(int(inner[3] // 4))], 1.1, (170, 125, 85))
    on = plate(c, 68, 64, 46, 30, 3.4)
    c.fill((150, 95, 68), c.grain("metal2_2"), on)
    slots(c, [(72, 68, 38, 22)], (115, 40, 28))


# monsoon, subterfuge: concrete, dark brick and iron
SLATE, CONCRETE = (92, 92, 104), (130, 130, 134)


def concrete(c, color, cracks=.5, stain=.25):
    c.height += c.noise(11) * .12 + c.noise(1.1, rough=1.2) * .07 - np.clip(c.noise(2.2) - 2.1, 0, 1) * 1.2
    d, _w = c.cells(3, 3, 1.0, .5, 2.6)
    line = np.exp(-(d / .22) ** 2) * np.clip(c.noise(16) - .3, 0, 1) * cracks
    c.height -= line * 1.2
    run = np.clip(c.noise(3.5, 7) * .5, -1, 1)
    c.fill(color, c.grain("ground1_5", 1, 0, .25) * (1 + stain * run + .10 * c.noise(18)) * (1 - line * .5))


def iron_edge(c, y, h=7):  # a rusted angle iron across the wall
    on = plate(c, -8, y, c.w + 16, h, 1.8, .8, .2)
    c.fill((88, 68, 50), c.grain("metal2_2", 2), on)
    c.fill((120, 74, 42), None, on * np.clip(c.noise(3) * .5, 0, .6))


def framed(c, color=(136, 140, 138)):
    concrete(c, color, .3, .3)
    iron_edge(c, 0)
    iron_edge(c, c.h - 9)


def bars(c, x, y, w, h, step, color, upright=True):  # half-round bars in a sunk frame
    on = np.clip(c.rect(x, y, w, h) * c.k / 2 + .5, 0, 1)
    t = ((c.x - x) if upright else (c.y - y)) % step / step
    wave = np.sqrt(np.clip(1 - (2.3 * t - 1.15) ** 2, 0, 1))
    c.height = c.height * (1 - on) + on * (wave * step * .42 - 1.6)
    c.fill(color, c.grain("metal1_6", 1), on)
    c.color *= (1 - on * .6 * (1 - wave))[..., None]


def holes(c, x, y, nx, ny, step, size):  # a punched plate
    dx, dy = (c.x - x) % step - step / 2, (c.y - y) % step - step / 2
    inside = (c.x >= x) & (c.x < x + nx * step) & (c.y >= y) & (c.y < y + ny * step)
    d = size / 2 - np.maximum(np.abs(dx), np.abs(dy))
    on = np.clip(d * c.k / 2 + .5, 0, 1) * inside
    c.height -= c.blur(on, .2) * 2.2
    c.fill((9, 9, 12), None, on)


tex("concrete1_1", 128, 128)(lambda c: concrete(c, SLATE))
tex("concrete2_1", 128, 128)(lambda c: concrete(c, (165, 165, 165)))
tex("concrete3_1", 128, 128)(lambda c: concrete(c, (72, 72, 84)))
tex("concrete5_1", 128, 128)(lambda c: concrete(c, CONCRETE))
tex("concrete1_10", 128, 128)(lambda c: concrete(c, SLATE, 1.0))
tex("concrete1_16", 128, 128)(lambda c: concrete(c, SLATE, 1.0))
tex("wall2_1", 128, 128)(lambda c: concrete(c, (136, 140, 138), .4, .3))
tex("wall3_1", 128, 128)(lambda c: concrete(c, (100, 101, 114), .4, .3))
tex("wall1_1", 128, 128)(lambda c: (framed(c)))
tex("trim1_3", 128, 64)(lambda c: (concrete(c, (130, 132, 130), .2, .4), iron_edge(c, 0, 8), iron_edge(c, 55, 8)))
tex("brick1_5")(lambda c: masonry(c, bond(8, 4), (128, 128, 132), "city2_8", gap=.7, bevel=.6, rough=.3, tint=.14, mortar=.7, amount=.6))
tex("brick2_1", 128, 128)(lambda c: masonry(c, bond(14, 7, 128, 128), (84, 86, 96), "city2_8", gap=1.0, bevel=.7, rough=.3, tint=.2, mortar=1.1, amount=.7))
tex("brick2_2", 128, 128)(lambda c: masonry(c, bond(14, 7, 128, 128), (112, 114, 126), "city2_8", gap=1.2, bevel=.7, rough=.35, tint=.2, mortar=1.35, amount=.7))
tex("brick3_1", 128, 128)(lambda c: masonry(c, bond(16, 8, 128, 128), (104, 104, 120), "city2_8", gap=1.0, bevel=.9, rough=.25, tint=.24, mortar=.3, amount=.7))


@tex("brick5_6", 128, 128)
def _(c):
    masonry(c, [(x, y + 32, w, h) for x, y, w, h in bond(4, 4, 128, 64)], CONCRETE, "city5_3", gap=1.6, bevel=1.6, rough=.2, pits=.25, tint=.1, mortar=.35)
    for y in (0, 100):
        on = plate(c, -8, y, 144, 28, 3.0, 2.0, 1)
        c.fill((150, 150, 152), c.grain("city5_3", 1, 0, .8), on)


@tex("floor1_1", 128, 128)
def _(c):  # a tread worn smooth here and there
    concrete(c, SLATE, 0, .1)
    left = np.clip(c.noise(18) * .6 + .35, 0, 1)
    c.height += np.maximum(np.sin((c.x + c.y) * np.pi / 4) * np.sin((c.x - c.y) * np.pi / 4), 0) * 1.0 * left


@tex("floor2_1", 128, 128)
def _(c):
    metal(c, (92, 92, 102), "metal1_6", rust=.08, amount=.7)
    left = np.clip(c.noise(18) * .4 + .8, .2, 1)
    c.height += np.maximum(np.sin((c.x + c.y) * np.pi / 2) * np.sin((c.x - c.y) * np.pi / 2), 0) * .9 * left


tex("floor4_1")(lambda c: (metal(c, (85, 85, 92), "metal1_6", rust=.1, amount=.7), c.rivets([((i + (j % 2) * .5) * 64 / 6, (j + .5) * 64 / 6) for j in range(6) for i in range(6)], 3.0, (150, 150, 152))))
tex("floor3_2", 128, 128)(lambda c: (metal(c, (110, 110, 116), "metal1_6", rust=.1, amount=.7), c.blocks([(64 * i, 64 * j, 64, 64) for i in range(2) for j in range(2)], 1.4, 1.2)))
tex("grate1_1")(lambda c: (metal(c, (52, 52, 66), "metal1_6", rust=.1, amount=.7), holes(c, 0, 0, 10, 10, 6.4, 3.8)))


def girder(c, tone, web):  # a riveted post, punched between its two flanges
    metal(c, web, "metal1_6", rust=.05, amount=.7)
    holes(c, 16, 0, 5, 10, 6.4, 3.6)
    for x in (0, 50):
        c.fill(tone, c.grain("metal1_6"), plate(c, x, -8, 14, 80, 2.6, 1.0))
        c.rivets([(x + 7, 16), (x + 7, 48)], 1.9, tone)


tex("support6_1")(lambda c: girder(c, (92, 92, 112), (48, 48, 60)))
tex("support6_2")(lambda c: girder(c, (92, 92, 112), (150, 150, 152)))
tex("support6_3")(lambda c: girder(c, (92, 92, 112), (100, 72, 48)))
tex("support3_1", 128, 128)(lambda c: (bars(c, -8, 0, 144, 128, 8, (92, 95, 104), False), streaks(c, .10)))


@tex("trim1_9", 128, 64)
def _(c):  # the wall with two round lamps
    concrete(c, (130, 132, 130), .2, .4)
    iron_edge(c, 0, 8)
    iron_edge(c, 55, 8)
    for x in (32, 96):
        r = np.hypot(c.x - x, c.y - 32)
        c.height += np.sqrt(np.clip(1 - ((r - 9) / 2) ** 2, 0, 1)) * 2.4
        c.fill((95, 95, 102), c.grain("metal1_6"), np.clip((11 - r) * c.k / 2, 0, 1))
        lamp(c, np.clip((7.2 - r) * c.k / 2, 0, 1))


def lamp(c, on, tone=(255, 255, 250)):  # flat and clear, so that nothing around darkens it
    c.height = c.height * (1 - on) + on * (c.height.max() + 1)
    c.fill(tone, None, on)


def rail(c, tone):
    metal(c, tone, "metal1_6", rust=.08, amount=.7)
    plate(c, -8, 0, 144, 15, 2.2, 1.4)
    c.rivets([(16 + 32 * i, 8) for i in range(4)], 1.7, tone)


tex("trim4_1", 128, 16)(lambda c: rail(c, (128, 128, 134)))
tex("trim4_3", 128, 16)(lambda c: rail(c, (100, 100, 118)))
tex("trim4_8", 128, 16)(lambda c: rail(c, (125, 92, 58)))
tex("step1_4", 128, 16)(lambda c: (metal(c, (115, 115, 120), "metal1_6", rust=.1, amount=.7), plate(c, -8, 0, 144, 7, 2.4, 1.2)))


@tex("trim5_5", 32, 128)
def _(c):
    metal(c, (112, 112, 120), "metal1_6", rust=.08, amount=.7)
    bars(c, 5, -8, 22, 144, 8, (110, 112, 122), False)
    for x in (1, 27.5):
        plate(c, x, -8, 3.5, 144, 2.0, .8)


@tex("wall1_17", 128, 128)
def _(c):
    concrete(c, (145, 147, 146), .2, .3)
    iron_edge(c, 0)
    iron_edge(c, 119)
    for y, h, step, tone in ((23, 12, 4, (60, 60, 66)), (39, 48, 8, (62, 62, 165)), (92, 12, 4, (60, 60, 66))):
        bars(c, -8, y, 144, h, step, tone)
    for y in (20, 35, 88, 104):
        c.fill((145, 145, 150), c.grain("metal1_6"), plate(c, -8, y, 144, 3.4, 2.0, .7))


@tex("wall5_3", 128, 128)
def _(c):
    masonry(c, bond(14, 7, 128, 128), (112, 112, 114), "city2_8", gap=1.0, bevel=.7, rough=.3, tint=.2, mortar=.6, amount=.7)
    bars(c, -8, 50, 144, 30, 4, (112, 114, 112))
    for y in (0, 42, 79, 119):
        iron_edge(c, y)


@tex("wall7_1", 128, 128)
def _(c):  # painted: white above, a blue stripe, a darker foot
    concrete(c, (132, 136, 134), .3, .3)
    worn = np.clip(1.15 - np.clip(c.noise(4, 2) - 1.0, 0, 1), 0, 1)
    c.fill((205, 208, 206), c.grain("ground1_5", 1, 0, .3), np.clip((22 - c.y) * c.k / 2, 0, 1) * worn)
    c.fill((62, 62, 160), c.grain("ground1_5", 1, 0, .3), np.clip(c.rect(-8, 23, 144, 12) * c.k / 2, 0, 1) * worn)
    c.fill((78, 80, 95), c.grain("ground1_5", 1, 0, .5), np.clip((c.y - 100) * c.k / 2, 0, 1))
    for y in (22.5, 35.5, 100):
        c.height -= np.exp(-((c.y - y) / .5) ** 2) * 1.2


def vents(c, rows, h=12):  # a wall with bands of thin upright bars between two rails
    for y in rows:
        bars(c, -8, y, 144, h, 4, (70, 70, 76))
        for e in (y - 3.4, y + h):
            c.fill((130, 130, 136), c.grain("metal1_6"), plate(c, -8, e, 144, 3.4, 1.8, .7))


tex("wall1_15", 128, 128)(lambda c: (framed(c, (112, 114, 116)), vents(c, (23, 91))))
tex("trim1_1", 128, 64)(lambda c: (metal(c, (100, 100, 104), "metal1_6", rust=.1, amount=.7), bars(c, -8, 12, 144, 42, 4, (100, 102, 102)), iron_edge(c, 0, 9), iron_edge(c, 55, 8)))
tex("wall1_4", 128, 128)(lambda c: (framed(c), c.fill((22, 22, 24), None, sum(np.exp(-((c.wrap(c.x - x, 128) ** 2 + (c.y - y) ** 2) / r) ** 2) for x, y, r in ((82, 47, 2), (86, 65, 4), (90, 72, 4), (32, 81, 2), (56, 85, 2), (100, 90, 2), (64, 60, 2), (76, 74, 1))).clip(0, .9))))
tex("wall1_3", 128, 128)(framed)
tex("wall1_10", 128, 128)(lambda c: (framed(c), [bars(c, x, 32, 15, 68, 4, (150, 150, 152), False) for x in (17, 96)]))
tex("wall2_3", 128, 128)(lambda c: (concrete(c, (128, 130, 131), .4, .3), c.fill((100, 100, 104), c.grain("metal1_6"), plate(c, 33, 33, 62, 62, 2.4)), holes(c, 40, 40, 6, 6, 8, 6)))


@tex("wall1_6", 128, 128)
def _(c):  # a stripe painted white between two irons
    framed(c)
    worn = np.clip(1.15 - np.clip(c.noise(4, 2) - 1.0, 0, 1), 0, 1)
    c.fill((225, 225, 224), c.grain("ground1_5", 1, 0, .3), np.clip(c.rect(-8, 48, 144, 34) * c.k / 2, 0, 1) * worn)
    iron_edge(c, 41, 9)
    iron_edge(c, 80, 8)


def crest(c, x, y, s):  # our arrow on a round shield
    r = np.hypot(c.x - x, c.y - y) / s
    c.height += np.clip(1 - np.abs(r - 1) / .1, 0, 1) * 2 - np.clip((1 - r) * 6, 0, 1) * 1.2
    u, v = (c.x - x) / s, (c.y - y) / s
    arrow = (np.abs(u - v * .55) < .13) & (np.abs(v) < .6) | (np.abs(np.abs(u) - .38) < .11) & (np.abs(v) < .6)
    c.height += c.blur(arrow.astype(np.float32), .25) * 2.6


tex("wall1_18", 128, 128)(lambda c: (framed(c), crest(c, 64, 62, 30)))
tex("wall1_18_ext", 256, 128)(lambda c: (framed(c), crest(c, 128, 62, 30)))


@tex("wall10_3", 128, 128)
def _(c):  # a post of stone between two iron cheeks
    concrete(c, (140, 142, 142), .3, .3)
    for x in (8, 84):
        c.fill((92, 92, 108), c.grain("metal1_6"), plate(c, x, -8, 40, 144, 2.4, 1.2))
    for x in (-3, 118):
        c.fill((88, 68, 50), c.grain("metal2_2", 2), plate(c, x, -8, 13, 144, 3.4, 1.0))
    c.rivets([(x, 16 + 32 * i) for i in range(4) for x in (16, 112)], 1.9, (120, 120, 128))


tex("trim3_1", 16, 64)(lambda c: (metal(c, (95, 72, 50), "metal2_2", rust=.2), bars(c, 3, -8, 10, 80, 8, (120, 120, 122), False)))
tex("trim6_1", 128, 16)(lambda c: (metal(c, (115, 115, 122), "metal1_6", rust=.05, amount=.7), slots(c, [(1.5 + 8 * i, 3, 4, 10) for i in range(16)], (16, 16, 18))))
tex("trim1_7", 128, 64)(lambda c: (concrete(c, (138, 140, 138), .3, .2), iron_edge(c, 0, 9), iron_edge(c, 55, 8)))


def post(c, tone):
    metal(c, (100, 100, 112), "metal1_6", rust=.08, amount=.7)
    c.fill(tone, c.grain("metal1_6"), plate(c, 5, -8, 22, 144, 2.4, 1.0))
    c.rivets([(16, 16 + 32 * i) for i in range(4)], 1.9, tone)


tex("trim5_1", 32, 128)(lambda c: post(c, (118, 120, 122)))
tex("trim5_4", 32, 128)(lambda c: post(c, (96, 96, 108)))
tex("brick3_4", 128, 256)(lambda c: masonry(c, bond(32, 8, 128, 256), (118, 118, 132), "city2_8", gap=1.0, bevel=.9, rough=.25, tint=.24, mortar=.3, amount=.7))


def boards(c, tone):  # ribbed plates under two riveted straps
    bars(c, -8, 0, 144, 128, 4, tone, False)
    c.height *= .5
    for x in (28, 88):
        c.fill([v * 1.25 for v in tone], c.grain("metal1_6"), plate(c, x, -8, 11, 144, 2.4, .8))
        c.rivets([(x + 5.5, 16 + 32 * i) for i in range(4)], 2.0, [v * 1.3 for v in tone])


tex("pipe1_4", 128, 128)(lambda c: boards(c, (92, 92, 140)))
tex("pipe1_7", 128, 128)(lambda c: boards(c, (125, 58, 72)))


@tex("basic_brush")
def _(c):  # a chequer of marble
    c.fill((225, 160, 125))
    dark = (c.x < 32) == (c.y < 32)
    c.color[dark] = (125, 55, 32)
    vein = np.exp(-(c.noise(9) / .06) ** 2) + np.exp(-(c.noise(14) / .05) ** 2)
    c.color *= (1 + .10 * c.noise(6) + np.clip(vein, 0, 1) * np.where(dark, .9, -.22))[..., None]
    c.height += c.noise(20) * .05
    c.blocks([(0, 0, 32, 32), (32, 0, 32, 32), (0, 32, 32, 32), (32, 32, 32, 32)], .5, .6)


@tex("floorgrate1_2", 128, 128)
def _(c):  # a lattice of triangles over the dark
    c.fill((12, 12, 14))
    d = np.full_like(c.x, 1e9)
    for v, size in ((c.y % 16, 16), ((c.y + 2 * c.x) % 32 / 2.236, 32 / 2.236), ((c.y - 2 * c.x) % 32 / 2.236, 32 / 2.236)):
        d = np.minimum(d, np.minimum(v, size - v))
    on = np.clip((1.3 - d) * c.k / 2, 0, 1)
    c.height += np.sqrt(np.clip(1 - (d / 1.4) ** 2, 0, 1)) * 1.6
    c.fill((110, 110, 118), c.grain("metal1_6"), on)


def tube(c):  # a long lamp in a sunk channel
    metal(c, (105, 105, 114), "metal1_6", rust=.05, amount=.7)
    plate(c, -8, -2, 144, 5, 2.0, 1.0)
    plate(c, -8, 12, 144, 6, 2.0, 1.0)
    lamp(c, np.clip((2 - np.abs(c.y - 7.5)) * c.k / 2, 0, 1), (215, 215, 255))


tex("light_h_1", 128, 16)(tube)
tex("light1_0", 128, 16)(tube)


@tex("light9_1", 32, 128)
def _(c):
    metal(c, (95, 95, 102), "metal1_6", rust=.1, amount=.7)
    c.height += np.clip(-c.rect(7, 5, 18, 118, 1), 0, 2)
    c.rivets([(x, 6 + 8 * i) for i in range(15) for x in (2.6, 29.4)], 1.1, (125, 125, 130))
    lamp(c, np.clip(np.maximum(c.rect(9, 8, 5.5, 112, 2), c.rect(17.5, 8, 5.5, 112, 2)) * c.k / 2, 0, 1), (235, 235, 238))


tex("light3_1", 32, 32)(lambda c: (metal(c, (112, 112, 116), "metal1_6", rust=.05, amount=.7), [lamp(c, np.clip(c.rect(4, y, 24, 6, .8) * c.k / 2, 0, 1)) for y in (4, 13, 22)]))
tex("light2_2", 32, 32)(lambda c: (metal(c, (105, 105, 110), "metal1_6", rust=.05, amount=.7), c.fill((130, 130, 200), None, np.clip((12.5 - np.hypot(c.x - 16, c.y - 16)) * c.k / 2, 0, 1)), lamp(c, np.clip((9.6 - np.hypot(c.x - 16, c.y - 16)) * c.k / 2, 0, 1))))


# cmt3
tex("cable", 128, 128)(lambda c: bars(c, -8, 0, 144, 128, 128 / 14, (98, 86, 68), False))
SLABS = [(0, 0, 54, 28), (54, 0, 58, 28), (112, 0, 30, 28), (14, 28, 40, 18), (54, 28, 32, 18), (86, 28, 20, 28), (106, 28, 36, 28), (0, 46, 35, 40), (35, 46, 51, 40), (86, 56, 56, 42), (54, 98, 88, 22), (14, 86, 40, 34), (54, 86, 32, 12), (0, 120, 56, 8), (56, 120, 72, 8), (0, 86, 14, 34)]
tex("blocks10", 128, 128)(lambda c: masonry(c, SLABS, (175, 138, 112), "city5_3", gap=1.5, bevel=1.6, rough=.35, pits=.7, tint=.18))
tex("blocks15", 128, 128)(lambda c: masonry(c, SLABS, (170, 122, 108), "city5_3", gap=1.5, bevel=1.8, rough=.35, pits=.9, tint=.22))


def ember(c, rects, tone=(120, 95, 72), glow=(175, 82, 28), pits=1.0):  # dark blocks with rust in their pores
    masonry(c, rects, tone, "city5_3", gap=1.6, bevel=1.6, rough=.35, pits=pits, tint=.12, mortar=.35)
    c.fill(glow, c.grain("metal2_2", 1), np.clip(c.noise(10) * .5 + c.noise(1.3, rough=1.1) * .5 - .35, 0, .75))


tex("blocks17e", 128, 128)(lambda c: ember(c, bond(8, 2, 128, 128, .5)))
tex("largeblockfloor", 128, 128)(lambda c: ember(c, [(0, 0, 64, 64), (64, 0, 64, 64), (-30, 64, 64, 64), (34, 64, 64, 64)]))
tex("xstucco7top", 128, 128)(lambda c: (c.fill((130, 102, 78), c.grain("city5_3")), c.height.__iadd__(c.noise(1.6, rough=1.1) * .35 + c.noise(5) * .2), c.fill((150, 92, 52), None, np.clip(c.noise(9) * .4 - .1, 0, .5))))
tex("dirt", 128, 128)(lambda c: rocks(c, 9, 9, (170, 132, 104), "ground1_5", gap=1.2, bevel=2.0, tint=.14, warp=1.6, jitter=1.0))


def half(c, floor):  # two blocks over a strip of iron
    ember(c, [(0, 0, 64, 64), (64, 0, 64, 64)])
    c.height *= np.clip((63 - c.y) * c.k / 2, 0, 1)
    c.fill((78, 62, 46), c.grain("metal2_2", 1), plate(c, -8, 64, 144, 64, 1.2, 1.0, .3))
    floor(c)


tex("gandhi-q3-07", 128, 128)(lambda c: half(c, lambda c: bars(c, -8, 66, 144, 60, 10, (98, 88, 62), False)))
tex("gandhi-q3-08", 128, 128)(lambda c: half(c, lambda c: c.rivets([(8 + 16 * i, 72 + 16 * j) for i in range(8) for j in range(4)], 2.1, (100, 78, 55))))
tex("gandhi-q3-09", 128, 128)(lambda c: half(c, lambda c: c.rivets([(4 + 8 * i, 68 + 8 * j) for i in range(16) for j in range(8)], 1.3, (165, 105, 55))))


@tex("metaltech06", 128, 128)
def _(c):  # channels turning around a few centres, cut in bronze
    metal(c, (150, 118, 108), "metal2_2", rust=.1, amount=.7)
    best, ring, turn = np.full_like(c.x, 1e9), np.zeros_like(c.x), np.zeros_like(c.x)
    for x, y, s in ((58, 62, 1), (8, 20, .7), (112, 14, .8), (104, 104, .75), (22, 112, .7)):
        dx, dy = c.wrap(c.x - x, 128), c.wrap(c.y - y, 128)
        r = np.hypot(dx, dy)
        near = r / s < best
        best, ring, turn = np.where(near, r / s, best), np.where(near, r, ring), np.where(near, np.arctan2(dy, dx), turn)
    step = 6.0
    n = np.floor(ring / step)
    t = np.abs(ring / step - n - .5) * 2
    spokes = np.maximum(np.round(n * 1.5), 1)
    a = (turn / (2 * np.pi) + n * .37) * spokes % 1
    cut = np.minimum(np.abs(a - .5) * 2, 1) * 2 * np.pi * np.maximum(ring, 2) / spokes / 2
    side = np.minimum((1 - t) * step / 2, (2 * np.pi * np.maximum(ring, 2) / spokes / 2 - cut))
    c.height += np.clip((side - .35) / .8, 0, 1) * (1.4 + .8 * np.sin(n * 2.4))


# shifter: brown iron and old concrete
UMBER, OLIVE = (112, 74, 54), (112, 84, 50)


def umber(c, tone=UMBER, rust=.15):
    metal(c, tone, "metal2_2", rust=rust, amount=.8)


def studs(c, points, r=2.0, tone=(120, 84, 60)):
    c.rivets(points, r, tone)


def pit(c, x, y, w, h):  # a black slot
    on = np.clip(c.rect(x, y, w, h, .3) * c.k / 2 + .5, 0, 1)
    c.height -= c.blur(on, .2) * 2
    c.fill((8, 6, 5), None, on)


def ledge(c, y, h, tone=OLIVE, up=2.2):
    c.fill(tone, c.grain("metal2_2"), plate(c, -8, y, c.w + 16, h, up, 1.0, .3))


tex("cr8_7y")(lambda c: umber(c, OLIVE, .1))
tex("cr8_7")(lambda c: umber(c, UMBER, .1))
tex("cr8_3")(umber)
tex("cr8_rivetsulove")(lambda c: (umber(c, (100, 66, 48)), studs(c, [(8 + 16 * i, 8 + 16 * j) for i in range(4) for j in range(4)], 2.8)))
tex("cr8_brick1", 128, 128)(lambda c: (masonry(c, bond(11, 4, 128, 128), (135, 100, 52), "city2_8", gap=1.6, bevel=1.0, rough=.5, tint=.3, mortar=.95, amount=.8)))
tex("cr8_brick3", 128, 128)(lambda c: masonry(c, bond(12, 5, 128, 128), (112, 104, 96), "city5_3", gap=1.3, bevel=.9, rough=.5, tint=.25, mortar=.9, amount=.9))
tex("cr8_li_brick2", 128, 128)(lambda c: masonry(c, bond(12, 5, 128, 128), (112, 104, 96), "city5_3", gap=1.3, bevel=.9, rough=.5, tint=.25, mortar=.9, amount=.9))
tex("cr8_li_brick3", 128, 128)(lambda c: masonry(c, bond(12, 5, 128, 128), (120, 104, 88), "city5_3", gap=1.3, bevel=1.0, rough=.45, tint=.25, mortar=.6, amount=.9))


def old_concrete(c):
    concrete(c, (128, 122, 114), .6, .45)
    c.fill((115, 80, 55), c.grain("metal2_2"), np.clip(c.noise(9, 4) * .5 - .15, 0, .6))


tex("cr8_conc", 128, 128)(old_concrete)
tex("cr8_conc2", 128, 128)(old_concrete)


@tex("cr8_conc1wall", 128, 128)
def _(c):  # iron above, a heater below
    old_concrete(c)
    ledge(c, 0, 15)
    ledge(c, 96, 32)
    ledge(c, 96, 6, up=1.4)
    studs(c, [(8 + 16 * i, 11) for i in range(8)], 1.2)
    for x in (24, 72):
        for i in range(12):
            lamp(c, np.clip(c.rect(x + 2.7 * i, 107, 1.5, 10, .3) * c.k / 2, 0, 1), (255, 140, 50))
    c.color *= np.where(c.color[..., 0] > 245, 1, .75)[..., None]  # beside what glows


@tex("cr8_22")
def _(c):  # tiles set on their corner
    umber(c)
    d = np.minimum(np.abs(c.wrap(c.x + c.y, 16)), np.abs(c.wrap(c.x - c.y, 16))) / 1.414
    c.height += np.clip(d / .7, 0, 1) * 1.1
    c.color *= (.45 + .55 * np.clip(d / .6, 0, 1))[..., None]


tex("cr8_31")(lambda c: (umber(c), [pit(c, 3.5 + 8 * i, 4 + 16 * j, 1.3, 8) for i in range(8) for j in range(4)]))


@tex("cr8_37")
def _(c):  # two sheets lapped along the diagonal
    umber(c)
    d = (c.x - c.y) / 1.414
    c.height += np.clip(d / .8, 0, 1) * 1.8 * np.clip((64 - c.x) / .8, 0, 1) * np.clip(c.y / .8, 0, 1)
    studs(c, [(15, 7), (56, 7), (56, 47), (7, 16), (7, 56), (48, 56)], 2.4)


def sheets(c, boxes, r=2.0):
    umber(c, (92, 58, 44))
    for x, y, w, h in boxes:
        c.fill([v * (.85 + .35 * c.rng.random()) for v in UMBER], c.grain("metal2_2"), plate(c, x + .5, y + .5, w - 1, h - 1, .8 + 1.2 * float(c.rng.random()), .8, 1))
        studs(c, [(x + a, y + b) for a in (5, w - 5) for b in (5, h - 5)], r)


tex("cr8_panels11b", 128, 128)(lambda c: sheets(c, [(2, 2, 61, 61), (67, 2, 59, 57), (2, 67, 61, 59), (67, 63, 59, 63)], 2.2))
tex("cr8_panels11", 128, 128)(lambda c: sheets(c, [(0, 0, 32, 50), (32, 0, 30, 34), (62, 0, 40, 20), (102, 0, 26, 38), (62, 20, 40, 24), (0, 50, 40, 50), (40, 44, 62, 58), (102, 38, 26, 50), (0, 100, 52, 28), (52, 102, 36, 26), (88, 88, 40, 40)], 1.6))
tex("cr8_8", 128, 128)(lambda c: sheets(c, [(0, 0, 63, 50), (0, 50, 63, 78), (63, 0, 17, 128), (80, 0, 48, 31), (80, 31, 48, 72), (80, 103, 48, 25)], 2.0))
tex("cr8_12", 64, 128)(lambda c: (umber(c), plate(c, 1, 1, 62, 126, 1.2), c.fill((70, 44, 32), c.grain("metal2_2"), plate(c, 12, 12, 42, 104, 1.4)), [pit(c, 16 + 4 * i, 17 + 12 * j, 1.8, 8) for i in range(9) for j in range(8)]))
tex("cr8_30b", 128, 128)(lambda c: (umber(c, OLIVE, .1), ledge(c, 0, 17), ledge(c, 112, 18), c.fill((52, 38, 24), c.grain("metal2_2"), np.clip(c.rect(-8, 97, 144, 15) * c.k / 2, 0, 1))))
tex("cr8_trim1", 128, 32)(lambda c: (umber(c), plate(c, -8, 1, 144, 30, 2.2, 1.5)))
tex("cr8_trim20", 128, 16)(lambda c: (umber(c), plate(c, -8, 1, 144, 14, 1.8, 1.2)))
tex("cr8_trim15", 128, 32)(lambda c: (umber(c, (88, 58, 44)), ledge(c, 0, 7), ledge(c, 25, 7)))
tex("cr8_trim11", 128, 32)(lambda c: (umber(c), ledge(c, 0, 9), ledge(c, 23, 9), studs(c, [(8 + 16 * i, 16) for i in range(8)], 1.8)))


def toothed(c, lamps):
    umber(c)
    for y, h in ((0, 17), (48, 16)):
        ledge(c, y, h, UMBER)
        studs(c, [(8 + 16 * i, y + h / 2) for i in range(8)], 1.4)
    c.fill((50, 34, 24), None, np.clip(c.rect(-8, 18, 144, 8) * c.k / 2, 0, 1))
    for i in range(32):
        if not (lamps and 38 < 4 * i < 88):
            pit(c, 1 + 4 * i, 28, 1.7, 8)
    for x in (48, 80) if lamps else ():
        c.fill((40, 28, 22), None, plate(c, x - 9, 23, 18, 17, 1.6))
        lamp(c, np.clip(c.rect(x - 6, 26, 12, 11, 1) * c.k / 2, 0, 1), (255, 225, 120))


tex("cr8_trim64_38", 128, 64)(lambda c: toothed(c, False))
tex("cr8_trim64_38l", 128, 64)(lambda c: toothed(c, True))


@tex("cr8_lampbeam3", 64, 32)
def _(c):
    umber(c)
    ledge(c, 0, 6)
    ledge(c, 26, 6)
    c.fill((30, 20, 15), None, np.clip(c.rect(-8, 8, 80, 16) * c.k / 2, 0, 1))
    lamp(c, np.clip(c.rect(-8, 11, 80, 9) * c.k / 2, 0, 1), (255, 238, 130))
    c.color *= np.where((c.y > 11) & (c.y < 20), .9 + .1 * np.sin(c.x * np.pi), 1)[..., None]


# skull
def slabs(c):
    masonry(c, SLABS, (140, 112, 98), "city5_3", gap=1.3, bevel=1.4, rough=.35, pits=.7, tint=.2)


def teeth(c, y, n, down):  # a rail with a row of iron teeth
    w = 128 / n
    t = np.abs(c.wrap(c.x - w / 2, w))
    reach = np.clip(w * .32 - t, 0, 2) / 2 * 11
    side = (c.y - y) if down else (y - c.y)
    on = np.clip((reach - side) * c.k / 3, 0, 1) * np.clip((side + 5) * c.k / 3, 0, 1)
    c.height = c.height * (1 - on) + on * (2.4 + 1.2 * np.clip((reach - side) / 2, 0, 1))
    c.fill((125, 100, 90), c.grain("metal2_2"), on)


tex("92", 128, 128)(slabs)
tex("72", 128, 128)(lambda c: masonry(c, SLABS, (112, 80, 66), "city5_3", gap=1.2, bevel=1.2, rough=.3, pits=.6, tint=.12))
tex("17b")(lambda c: (c.fill((150, 115, 92), c.grain("city5_3")), c.height.__iadd__(c.noise(3) * .3 + c.noise(1, rough=1.1) * .2)))
tex("15", 128, 128)(lambda c: (c.fill((135, 98, 92), c.grain("city5_3")), c.height.__iadd__(c.noise(3) * .25 + c.noise(1, rough=1.1) * .25)))
tex("26", 128, 128)(lambda c: (c.fill((110, 80, 62), c.grain("city5_3")), c.fill((165, 85, 45), None, np.clip(c.noise(8) * .5, 0, .6)), c.height.__iadd__(c.noise(3) * .3 + c.noise(1, rough=1.1) * .25)))
tex("a05")(lambda c: (c.fill((118, 88, 66), c.grain("ground1_5")), c.height.__iadd__(c.noise(5) * .4 + c.noise(1, rough=1.1) * .15)))
tex("19", 128, 128)(lambda c: masonry(c, [(32 * i, 32 * j, 32, 32) for i in range(4) for j in range(4)], (150, 100, 66), "city5_3", gap=.7, bevel=.8, rough=.3, tint=.14, mortar=.6))


@tex("09", 128, 128)
def _(c):
    slabs(c)
    c.fill((14, 10, 9), None, np.clip(c.rect(-8, 70, 144, 14) * c.k / 2, 0, 1))
    teeth(c, 66, 4, True)
    ledge(c, 82, 6, (125, 108, 102), 3)


@tex("a08", 128, 128)
def _(c):
    slabs(c)
    c.fill((14, 10, 9), None, np.clip(c.rect(-8, 70, 144, 14) * c.k / 2, 0, 1))
    teeth(c, 66, 4, True)
    teeth(c, 4, 4, True)
    ledge(c, 82, 6, (125, 108, 102), 3)


@tex("41", 128, 128)
def _(c):  # a row of small furnace mouths at the foot
    slabs(c)
    ledge(c, 102, 28, (105, 74, 64), 2.6)
    for i in range(6):
        slots(c, [(6 + 128 / 6 * i, 110, 10, 13)], (175, 85, 40), True)
        c.fill((30, 14, 9), None, np.clip(c.rect(8 + 128 / 6 * i, 110, 6, 9, 2) * c.k / 6, 0, .8))


@tex("42", 128, 128)
def _(c):
    slabs(c)
    c.fill((85, 52, 38), c.grain("metal2_2"), np.clip((c.y - 88) * c.k / 2, 0, 1))
    teeth(c, 86, 8, False)
    ledge(c, 84, 6, (135, 115, 105), 3)


@tex("71", 128, 128)
def _(c):  # thatch: long stalks lying flat, some over the others
    c.fill((150, 112, 55), c.grain("ground1_5", 1, 0, .5))
    for n in (34, 45):
        stalk = np.sin(c.y * 2 * np.pi * n / 128 + c.noise(5, 1 / 7) * 1.5)
        over = np.clip(c.noise(3, 1 / 7) * .8 + .5, 0, 1)
        c.height += stalk * over * .9
        c.color *= (1 + .26 * stalk * over)[..., None]
    c.color *= (1 + .12 * c.noise(18))[..., None]


@tex("62", 128, 128)
def _(c):  # our own: two iron pistons on a plate over the stones
    slabs(c)
    c.height *= np.clip((c.y - 84) * c.k / 2, 0, 1)
    c.fill((112, 84, 70), c.grain("metal2_2"), plate(c, -8, -8, 144, 92, 1.4))
    ledge(c, 0, 16, (125, 98, 78), 3)
    for x in (32, 96):
        for w, y, h, up in ((8, 10, 50, 3), (13, 14, 9, 4.5), (15, 50, 22, 5)):
            t = np.clip(1 - ((c.x - x) / w * 2) ** 2, 0, 1)
            on = np.clip(c.rect(x - w / 2, y, w, h, 1.5) * c.k / 2, 0, 1)
            c.height = np.where(on > .5, np.maximum(c.height, np.sqrt(t) * up + 1.4), c.height)
            c.fill((150, 126, 105), c.grain("metal1_6"), on)
    studs(c, [(8 + 16 * i, 8) for i in range(8)], 2.2, (140, 112, 90))


def engine(c, y0):  # instead of the bones: a wall of ducts and wheels of ours, the same left and right
    c.fill((70, 48, 34), c.grain("metal2_2"), np.clip((c.y - y0) * c.k / 2, 0, 1))
    m = np.abs(c.x - 64)
    c.height *= np.clip((y0 - c.y) * c.k / 2, 0, 1)
    for x in (4, 14, 24, 52, 60):
        t = 1 - ((m - x) / 4.2) ** 2
        up = np.sqrt(np.clip(t, 0, 1)) * 3.4 * np.clip((c.y - y0) / 1.5, 0, 1)
        c.height = np.maximum(c.height, up)
        c.fill((135, 104, 78), c.grain("metal1_6"), np.clip(up, 0, 1))
        c.height += np.where((t > 0) & (np.abs(c.wrap(c.y - y0 - 6, 16)) < 1.6), 1.2, 0)
    for y in np.arange(y0 + 22, 128, 42):
        r = np.hypot(m - 38, c.y - y)
        on = np.clip((13 - r) * c.k / 2, 0, 1)
        a = np.arctan2(c.y - y, m - 38)
        spoke = np.clip(np.cos(a * 6) * 3 + .4, 0, 1) * (r < 10) + np.clip(1.6 - np.abs(r - 11), 0, 1) + (r < 3.5)
        c.height = c.height * (1 - on) + on * (2.6 + np.clip(spoke, 0, 1) * 2.4)
        c.fill((140, 112, 88), c.grain("metal2_2"), on * np.clip(spoke + .35, 0, 1))
    ledge(c, y0 - 3, 6, (125, 98, 78), 3)


tex("64", 128, 128)(lambda c: (slabs(c), engine(c, 12)))
tex("61", 128, 128)(lambda c: (slabs(c), engine(c, 52)))


@tex("40", 128, 128)
def _(c):  # a band of red marble between the stones
    slabs(c)
    on = np.clip(c.rect(-8, 19, 144, 74) * c.k / 2, 0, 1)
    c.height *= 1 - on
    vein = np.exp(-(c.noise(16) / .09) ** 2) + .6 * np.exp(-(c.noise(9) / .06) ** 2)
    c.fill((128, 72, 88), 1 + .16 * c.noise(7) + .7 * np.clip(vein, 0, 1), on)
    for y in (17, 90):
        ledge(c, y, 5, (125, 100, 95), 2.6)


@tex("10", 128, 128)
def _(c):  # a ring of iron on the stones, with our arrow
    slabs(c)
    r = np.hypot(c.x - 64, c.y - 56)
    on = np.clip((34 - r) * c.k / 2, 0, 1)
    c.height = c.height * (1 - on) + on * (np.sqrt(np.clip(1 - ((r - 28) / 6) ** 2, 0, 1)) * 5 + 1)
    c.fill((170, 135, 112), c.grain("metal2_2"), on)
    c.fill((40, 28, 24), c.grain("metal1_6"), np.clip((22 - r) * c.k / 2, 0, 1))
    crest(c, 64, 56, 18)


tex("14")(lambda c: (umber(c, (80, 62, 44), .3), plate(c, 1, 1, 62, 62, 1.6), [pit(c, 8 + 12.3 * i, 7 + 5 * j, 10.6, 3) for i in range(4) for j in range(10)]))


@tex("77")
def _(c):  # a row of tubes in a riveted frame
    umber(c, (120, 96, 62), .2)
    c.fill((14, 12, 11), None, np.clip(c.rect(9, 9, 46, 46) * c.k / 2, 0, 1))
    studs(c, [(4.5 + 55 / 7 * i, y) for i in range(8) for y in (4.5, 59.5)] + [(x, 4.5 + 55 / 7 * i) for i in range(1, 7) for x in (4.5, 59.5)], 2.0, (140, 112, 76))
    for i in range(6):
        lamp(c, np.clip(c.rect(11, 11.5 + 7.2 * i, 42, 5, 2) * c.k / 2, 0, 1), (225, 225, 225))


@tex("a02", 256, 256)
def _(c):  # a rose window of iron in the ceiling
    c.fill((105, 76, 62), c.grain("metal2_2", 2))
    c.height += c.noise(3) * .2 + np.abs(np.sin(c.x * np.pi / 32)) ** .3 * 1.2
    r, a = np.hypot(c.x - 128, c.y - 128), np.arctan2(c.y - 128, c.x - 128)
    on = np.clip((76 - r) * c.k / 2, 0, 1)
    c.height *= 1 - on
    c.fill((150, 112, 84), c.grain("metal2_2", 2), on)
    c.fill((18, 13, 11), None, np.clip((54 - r) * c.k / 2, 0, 1))
    ring = sum(np.sqrt(np.clip(1 - ((r - q) / w) ** 2, 0, 1)) * w for q, w in ((72, 4), (57, 4), (44, 3), (13, 3)))
    petal = np.abs(np.hypot(c.wrap(a, np.pi / 4) * np.maximum(r, 1), (r - 29) * .75) - 9)
    ring += np.sqrt(np.clip(1 - (petal / 1.8) ** 2, 0, 1)) * 2.4 * (r < 44) * (r > 13)
    c.height += ring * 1.2
    c.fill((125, 92, 72), c.grain("metal1_6", 2), np.clip(ring, 0, 1) * on)
    studs(c, [(128 + 64.5 * np.cos(t), 128 + 64.5 * np.sin(t)) for t in np.arange(32) * np.pi / 16], 3, (165, 125, 95))


@tex("32", 128, 256)
def _(c):  # a tall window of red glass, pointed at both ends
    masonry(c, [(x, y + d, w, h) for x, y, w, h in SLABS for d in (0, 128)], (140, 112, 98), "city5_3", gap=1.3, bevel=1.4, rough=.35, pits=.7, tint=.2)
    m, v = np.abs(c.x - 64), np.abs(c.y - 128)
    half = 27 * np.clip((122 - v) / 60, 0, 1) ** .6
    on, inner = np.clip((half - m) * c.k / 2, 0, 1), np.clip((half - 10 - m) * c.k / 2, 0, 1) * (v > 4)
    c.height = c.height * (1 - on) + on * (4 - 3 * inner)
    c.fill((150, 120, 102), c.grain("metal1_6"), on)
    d, which = c.cells(12, 24, .9, .5)
    c.fill((190, 22, 14), (.55 + .45 * np.clip(d / 1.5, 0, 1)) * c.each(which, .3), inner)


# kjdm7, aerowalk
def rough_iron(c, tone=(125, 102, 78)):
    metal(c, tone, "metal2_2", rust=.25, amount=.7)
    c.fill((92, 98, 112), c.grain("metal1_6"), np.clip(c.noise(7, 3) * .45 - .1, 0, .6))


def bounded(c):
    rough_iron(c)
    ledge(c, 0, 8, (135, 108, 74))
    ledge(c, 121, 7, (150, 122, 84))


tex("blume7_2", 128, 128)(bounded)
tex("blume6_2", 128, 128)(bounded)
tex("unnamed_6", 128, 128)(rough_iron)
tex("floor3_6")(lambda c: (rough_iron(c, (130, 95, 62)), plate(c, .5, .5, 63, 63, .8)))
tex("unnamed_0", 64, 128)(lambda c: (rough_iron(c), c.height.__isub__(np.clip(c.rect(16, 15, 34, 90, 1) / 1.2, 0, 1) * 3)))
tex("q2wall_1", 64, 128)(lambda c: (rough_iron(c), c.height.__isub__(np.clip(np.maximum(c.rect(6, 15, 20, 88, 1), c.rect(39, 15, 20, 88, 1)) / 1.2, 0, 1) * 3)))
tex("unnamed_10", 128, 64)(lambda c: (metal(c, (150, 112, 62), "metal2_2", rust=.1, amount=.7), plate(c, -8, 1, 144, 62, 1.4), c.rivets([(6.4 + 12.8 * i, y) for i in range(10) for y in (7, 57)], 2.0, (145, 112, 72))))
tex("unnamed_16", 16, 16)(lambda c: (c.fill((190, 105, 50)), lamp(c, np.clip(c.rect(-8, 2.4, 32, 10.4) * c.k / 6, 0, 1), (255, 246, 205))))


def strip(c, tone):  # a lamp of two or three tubes in a frame
    umber(c, (125, 98, 70))
    c.height += np.clip(-c.rect(6, 6, 20, 116, 1), 0, 2)
    n = 3 if tone[2] > 200 else 2
    lamp(c, np.clip(np.max([c.rect(8 + 16 / n * i, 9, 16 / n - 1, 110, 2) for i in range(n)], 0) * c.k / 2, 0, 1), tone)


tex("reflt3_5", 32, 128)(lambda c: strip(c, (255, 245, 232)))
tex("+abaselt4_ubi", 32, 128)(lambda c: strip(c, (255, 225, 130)))


# katt
@tex("isle_stoneflr2d", 256, 256)
def _(c):
    masonry(c, [(2 * x, 2 * y, 2 * w, 2 * h) for x, y, w, h in ((0, 0, 32, 32), (32, 0, 50, 16), (82, 0, 28, 24), (110, 0, 18, 32), (32, 16, 32, 32), (64, 16, 18, 32), (82, 24, 28, 24), (110, 32, 46, 16), (28, 32, 4, 16), (64, 48, 32, 32), (96, 48, 32, 32), (0, 64, 48, 16), (48, 48, 16, 32), (0, 48, 48, 16), (0, 80, 32, 24), (32, 80, 32, 32), (64, 80, 16, 24), (80, 80, 48, 16), (80, 96, 32, 32), (64, 104, 16, 24), (112, 96, 48, 16), (32, 112, 32, 16), (0, 112, 32, 16), (0, 104, 32, 8), (112, 112, 16, 16))],
            (180, 158, 142), "city5_3", gap=3, bevel=2.6, rough=.5, pits=.7, tint=.14, mortar=.45)


def hide(c, tone):  # hammered iron with a soft, creased face
    c.fill(tone, c.grain("metal2_2", 2, 0, .7) * (1 + .10 * c.noise(16)))
    d, which = c.cells(18, 18, 1.0, .5, 2)
    c.height += np.clip(d, 0, 4) * .16 + c.noise(1.4, rough=1.1) * .12 + c.noise(12) * .3
    c.height -= np.exp(-(c.noise(20) / .03) ** 2) * .6


tex("isle_irongen1a", 256, 256)(lambda c: hide(c, (120, 124, 134)))
tex("isle_irongen2a", 256, 256)(lambda c: hide(c, (160, 125, 106)))


@tex("isle_irongen2c", 256, 256)
def _(c):
    hide(c, (160, 125, 106))
    for y in (31, 64, 96, 126, 143, 160, 175, 188, 200, 210, 218, 226, 233):
        c.height += np.exp(-((c.y - y) / .9) ** 2) * 1.6
    c.rivets([(6.4 + 12.8 * i, 247) for i in range(20)], 2.2, (150, 115, 98))


def weave(c, tone):
    t = c.noise(1.2, 14, 1.1) + (c.noise(1.2, 1 / 14, 1.1))
    c.height += (np.sin(c.x * np.pi) + np.sin(c.y * np.pi)) * .10
    c.fill(tone, 1 + .10 * t)


tex("isle_carpet1g", 256, 256)(lambda c: weave(c, (190, 135, 160)))
tex("isle_carpet1d", 256, 256)(lambda c: weave(c, (150, 60, 60)))


@tex("isle_grass1a", 256, 256)
def _(c):
    c.fill((125, 118, 32), c.grain("ground1_6", 2))
    for n in range(3):
        b = c.noise(1.0, 9 if n != 1 else 1 / 9, 1.0) if n < 2 else c.noise(1.6, 1, 1.0)
        c.height += b * .3
        c.color *= (1 + .16 * b)[..., None]
    c.fill((150, 112, 82), c.grain("ground1_5", 2), np.clip(c.noise(7) - 1.3, 0, .8))


@tex("isle_chest2a", 128, 64)
def _(c):
    wood(c, [0, 8, 16, 24, 32, 40, 48, 56], (140, 100, 72), turn=True)
    for b in ((0, 0, 128, 5), (0, 59, 128, 5), (0, 30, 100, 5), (0, 0, 5, 64), (30, 0, 6, 64), (95, 0, 6, 64), (123, 0, 5, 64), (36, 14, 60, 4), (36, 46, 60, 4)):
        c.fill((112, 118, 135), c.grain("metal1_6"), plate(c, *b, up=2.0))
    c.fill((130, 134, 145), c.grain("metal1_6"), plate(c, 60, 31, 9, 9, 2.6))
    pit(c, 63, 33.5, 3, 4)
    c.rivets([(x, y) for x in (2.5, 33, 98, 125.5) for y in (2.5, 32.5, 61.5)], 1.4, (130, 136, 150))


tex("isle_ironrail1", 32, 256)(lambda c: (metal(c, (118, 118, 126), "metal1_6", rust=.2, amount=.8), bars(c, 9, -8, 14, 272, 8, (110, 110, 118), False), [plate(c, x, -8, 5, 272, 2.2) for x in (2, 25)]))


@tex("isle_window3e", 128, 128)
def _(c):  # violet panes behind a lattice
    c.fill((150, 150, 235), 1 + .1 * c.noise(6))
    d = np.minimum(np.abs(c.wrap(c.x + c.y * .55, 32)), np.abs(c.wrap(c.x - c.y * .55, 32))) * .87
    frame = np.minimum.reduce([np.abs(c.wrap(c.x, 64)), np.abs(c.wrap(c.y, 64))])
    c.color *= (.35 + .65 * np.clip(np.minimum(d - 2, frame - 4) / 8, 0, 1))[..., None]
    on = np.clip(np.maximum(2.4 - d, 4.5 - frame) * c.k / 2, 0, 1)
    c.height += np.sqrt(np.clip(1 - (d / 2.4) ** 2, 0, 1)) * 2 + np.clip(4.5 - frame, 0, 1) * 2.6
    c.fill((80, 84, 98), c.grain("metal1_6"), on)


def glass(c, colour):  # leaded glass; colour(x, y, r) gives each piece its colour from its middle
    d, which = c.cells(12, 36, .9, .5)
    n = int(which.max()) + 1
    spot = np.zeros(n, np.int64)
    order = np.argsort(d.ravel(), kind="stable")
    spot[which.ravel()[order]] = order  # the deepest point of each piece
    px, py = c.x.ravel()[spot], c.y.ravel()[spot]
    tones = np.array([colour(float(a), float(b), float(c.rng.random())) for a, b in zip(px, py)], np.float32)
    lead = np.clip((.55 - d) * c.k / 2, 0, 1)
    c.color = tones[which] * (1 + .12 * c.noise(3))[..., None] * (.75 + .25 * np.clip(d / 1.5, 0, 1))[..., None]
    c.fill((26, 24, 24), None, lead)
    c.height += np.sqrt(np.clip(1 - (d / .8) ** 2, 0, 1)) * .9
    c.shine += (1 - lead) * .25


def shade(tone, r):
    return [v * (.7 + .6 * r) for v in tone]


def flame(x, y, r):  # tongues of fire on a violet night
    wide = 3 + 3 * np.sin(y / 7) + 19 * np.sin(np.clip((y - 20) / 172, 0, 1) * np.pi * .8) ** 1.3
    k = abs(x - 32) / max(wide, 1)
    return shade((255, 190, 70) if k < .35 else (215, 60, 25) if k < .7 else (150, 14, 12) if k < 1 else (92, 62, 78), r)


def river(x, y, r):  # two blue streams that part and meet between grey hills
    k = abs(abs(x - 32) - 13 * np.sin(y / 26 + .6) ** 2) / (4 + y / 40)
    return shade((95, 120, 245) if k < .45 else (38, 46, 165) if k < 1 else (150, 145, 140) if k < 2.6 and y < 150 else (120, 66, 38), r)


def rays(x, y, r):  # the sun low, with rays
    dx, dy = x - 32, 158 - y
    far, a = np.hypot(dx, dy), np.arctan2(dx, dy)
    if far < 13:
        return shade((255, 215, 90), r)
    if far < 21:
        return shade((225, 150, 40), r)
    return shade((165, 14, 10) if np.cos(a * 26) > 0 else (190, 88, 52), r)


tex("window01_1", 64, 192)(lambda c: glass(c, flame))
tex("window01_2", 64, 192)(lambda c: glass(c, river))
tex("window01_4", 64, 192)(lambda c: glass(c, rays))

# shifter's smaller pieces and obsidian
def lit(c, x, y, w, h, tone=(255, 236, 130)):  # a lamp in a dark seat
    c.fill((30, 20, 15), None, np.clip(c.rect(x - 2, y - 2, w + 4, h + 4, .6) * c.k / 2, 0, 1))
    lamp(c, np.clip(c.rect(x, y, w, h, .4) * c.k / 2, 0, 1), tone)


def cover(c, x, y, w, h):  # what is laid here hides the relief below it
    c.height *= 1 - np.clip(c.rect(x, y, w, h, .3) * c.k / 2 + .5, 0, 1)


def teethrow(c, y, h, n, w=1.8, x0=0, x1=None):  # a row of black slots
    step = ((x1 or c.w) - x0) / n
    for i in range(n):
        pit(c, x0 + step * i + (step - w) / 2, y, w, h)


def grid(c, n, tone, gap=.8, spread=.14):  # square plates, a dark joint between them
    c.fill([v * .4 for v in tone], c.grain("metal2_2"))
    s = c.w / n
    for j in range(n):
        for i in range(n):
            t = 1 + (c.rng.random() - .5) * 2 * spread
            c.fill([v * t for v in tone], c.grain("metal2_2"), plate(c, i * s + gap / 2, j * s + gap / 2, s - gap, s - gap, .8, .6, .3))


def louvre(c, x, w, n=8):  # openings that lie across the post
    s = 64 / n
    for i in range(n):
        pit(c, x, s * i + s * .22, w, s * .42)
        on = np.clip(c.rect(x, s * i + s * .68, w, s * .22, .2) * c.k / 2, 0, 1)
        c.height += on * .7


def seams(c, tone, n):  # an iron sheet framed by an angle iron
    c.fill(tone, c.grain("metal2_2"))
    c.height += c.noise(6) * .1 + c.noise(.9, rough=1.1) * .05
    c.fill((92, 98, 104), c.grain("metal1_6"), 1 - np.clip(c.rect(2.5, 2.5, c.w - 5, c.h - 5, .5) * c.k / 2, 0, 1))
    c.height += np.clip((2.5 - c.rect(0, 0, c.w, c.h)) / .5, 0, 1) * .9
    studs(c, [(x, y) for x in (7, c.w - 7) for y in n], 1.3, (105, 100, 90))


def speckle(c, tone, tint, size=5):
    c.fill(tone, c.grain("metal2_2", 1, 0, .8))
    c.fill(tint, c.grain("metal2_2"), np.clip(c.noise(size) * .5, 0, .7))
    c.height += c.noise(3) * .15 + c.noise(.9, rough=1.1) * .1


def crazed(c, tone, inlay, nx=6, ny=6):  # big broken slabs
    on = rocks(c, nx, ny, tone, "city5_3", gap=.5, bevel=1.0, warp=1.2, jitter=1.1, tint=.16, mortar=.25, flat=.8)
    d, which = c.cells(9, 9, 1.0, 0, 1.0)
    some = (np.random.default_rng(5).random(81) < .13)[which] * np.clip((d - .4) * c.k / 3, 0, 1) * on
    c.fill(inlay, c.grain("city5_3"), some * .7)


PLUM = (108, 72, 66)
tex("o_metal4_21")(lambda c: speckle(c, (92, 86, 76), (76, 88, 98)))
tex("o_metal4_20")(lambda c: speckle(c, (118, 88, 44), (84, 88, 62)))
tex("det_sld_gold3_1")(lambda c: (c.fill((168, 122, 54), c.grain("metal2_2", 1, 0, .6)), c.fill((196, 142, 52), None, np.clip(c.noise(9, 2) * .35, 0, .5)), c.height.__iadd__(c.noise(5) * .12 + c.noise(.9, rough=1.1) * .05)))
tex("cr8_li_brick1", 128, 128)(lambda c: masonry(c, bond(11, 4, 128, 128), (135, 100, 52), "city2_8", gap=1.6, bevel=1.0, rough=.5, tint=.3, mortar=.95, amount=.8))
tex("cr8_li_panels11", 128, 128)(lambda c: sheets(c, [(0, 0, 32, 50), (32, 0, 30, 34), (62, 0, 40, 20), (102, 0, 26, 38), (62, 20, 40, 24), (0, 50, 40, 50), (40, 44, 62, 58), (102, 38, 26, 50), (0, 100, 52, 28), (52, 102, 36, 26), (88, 88, 40, 40)], 1.6))
tex("cr8_li_czg_2")(lambda c: grid(c, 4, OLIVE))
tex("cr8_li_czg_1")(lambda c: grid(c, 4, PLUM))
tex("cr8_li_czg_4", 64, 128)(lambda c: (umber(c), plate(c, 1.5, -8, 61, 144, 1.0), studs(c, [(x, y) for x in (8, 56) for y in (24, 40, 88, 104)], 2.0)))
tex("cr8_li_31")(lambda c: (umber(c, (112, 78, 54)), [pit(c, 3.5 + 8 * i, 4 + 16 * j, 1.3, 8) for i in range(8) for j in range(4)]))
tex("o_floor5")(lambda c: (masonry(c, bond(4, 4, 64, 64, 0), (128, 104, 78), "city5_3", gap=1.4, bevel=.7, rough=.08, pits=.12, tint=.12), c.fill((100, 106, 122), c.grain("metal1_6"), np.clip(.6 - c.height, 0, .6))))
tex("o_floor5e")(lambda c: (masonry(c, bond(4, 4, 64, 64, 0), (128, 104, 78), "city5_3", gap=1.4, bevel=.7, rough=.2, pits=.3, tint=.25), c.fill((100, 106, 122), c.grain("metal1_6"), np.clip(.6 - c.height, 0, .6))))
SIDE_STUDS = (8, 24, 40, 56, 72, 88, 104, 120)
tex("o_metal1_11", 64, 128)(lambda c: seams(c, (124, 106, 78), SIDE_STUDS))
tex("o_metal1_54", 64, 128)(lambda c: (seams(c, (124, 106, 78), (8, 24, 40, 88, 104, 120)), c.fill((84, 72, 54), c.grain("metal2_2"), plate(c, 2, 43, 60, 6, 1.2)), c.fill((92, 78, 58), c.grain("metal2_2"), np.clip(c.rect(2, 49, 60, 30) * c.k / 2, 0, 1)), c.fill((84, 72, 54), c.grain("metal2_2"), plate(c, 2, 79, 60, 6, 1.2))))


@tex("o_metal1_35", 64, 128)
def _(c):  # burnt at the foot
    seams(c, (124, 106, 78), SIDE_STUDS)
    burn = np.clip(c.rect(4, 96, 56, 20, 6) / 5 + c.noise(5) * .35, 0, 1)
    c.fill((34, 22, 16), None, burn * .8)
    c.fill((150, 82, 34), None, np.clip(c.noise(2) * .7 - .3, 0, 1) * burn)


@tex("o_metal4_6", 256, 128)
def _(c):  # sheets meeting on two riveted straps
    speckle(c, (112, 98, 64), (84, 90, 74), 9)
    for x in (62, 194):
        half = 9 + 5 * np.clip(np.minimum(np.abs(c.wrap(c.y, 64)) - 8, 8) / 8, 0, 1)
        d = half - np.abs(c.x - x)
        c.height += np.clip(d / 1.0, 0, 1) * 1.6
        c.height -= np.exp(-((d + .6) / .6) ** 2) * .7
        studs(c, [(x, 16 + 32 * j) for j in range(4)], 4.0, (100, 96, 82))
    for y, side in ((44, 1), (108, 0)):
        inner = (c.x > 76) & (c.x < 180) if side else (c.x < 48) | (c.x > 208)
        c.height -= np.exp(-((c.y - y) / .5) ** 2) * inner * 1.2


@tex("o_base7_1", 128, 128)
def _(c):  # sheet iron streaked by rain, under a ledge
    c.fill((122, 96, 58), c.grain("metal2_2"))
    c.fill((92, 92, 76), None, np.clip(c.noise(3, 9) * .4, 0, .6))
    c.height += c.noise(2.5, 6) * .15 + c.noise(.9, rough=1.1) * .06
    ledge(c, 0, 9, (104, 82, 50))


tex("stone_brwn_c1", 128, 128)(lambda c: crazed(c, (140, 108, 80), (128, 126, 128)))
tex("stone_brwn_c3", 128, 128)(lambda c: crazed(c, (140, 108, 80), (128, 126, 128), 7, 7))
tex("stone_teal_c1", 128, 128)(lambda c: crazed(c, (88, 126, 100), (110, 148, 128)))
tex("stone_brwn2_c2", 128, 128)(lambda c: (c.fill((158, 124, 100), c.grain("city5_3")), c.fill((150, 108, 50), c.grain("city5_3"), np.clip(c.noise(9) * .6 - .1, 0, .85)), c.height.__iadd__(c.noise(6) * .4 + c.noise(1.2, rough=1.1) * .22)))
tex("ground_dblue_1", 128, 128)(lambda c: rocks(c, 26, 26, (92, 90, 138), "ground1_5", gap=.6, bevel=1.3, warp=.5, tint=.35, mortar=.3, jitter=1.0))


@tex("cliff_blk_13", 128, 128)
def _(c):  # slate: leaves lying one over the other
    ys = c.y + c.noise(16, .4) * 2.4 + c.noise(5, .5) * .8
    lift = np.zeros_like(c.x)
    for n, shift in ((16, 0.0), (8, .37)):
        t = (ys * n / 128 + shift + .35 * np.sin(c.x * 2 * np.pi * 3 / 128)) % 1
        lift += t ** .6 * (1.6 if n == 16 else 1.2)
    c.height += lift * 1.5 + c.noise(1.6, rough=1.1) * .2
    c.fill((124, 128, 130), c.grain("city5_3"))
    c.color *= (.6 + .22 * lift)[..., None]


def cornice(c):  # what shifter's walls have along the ceiling
    umber(c)
    ledge(c, 0, 13, UMBER)
    studs(c, [(8 + 16 * i, 10) for i in range(8)], 1.0)
    ledge(c, 24, 5, PLUM, 1.4)
    ledge(c, 40, 8, PLUM, 1.8)


@tex("cr8_29", 128, 128)
def _(c):
    cornice(c)
    ledge(c, 84, 26, UMBER, 1.6)
    ledge(c, 116, 12, UMBER, 1.6)
    studs(c, [(8 + 16 * i, 122) for i in range(8)], 1.4)


@tex("cr8_6", 128, 128)
def _(c):
    cornice(c)
    for i in range(4):
        cover(c, 8 + 32 * i, 17, 16, 70)
        c.fill((96, 62, 46), c.grain("metal2_2"), plate(c, 8 + 32 * i, 17, 16, 70, 2.8, 1.0))
    ledge(c, 87, 24, UMBER, 1.6)
    ledge(c, 112, 16, UMBER, 1.6)
    teethrow(c, 116, 8, 32)


@tex("cr8_15", 128, 128)
def _(c):
    sheets(c, [(-20, 16, 58, 40), (46, 16, 60, 42), (-20, 58, 62, 26), (44, 60, 58, 24)], 1.8)
    ledge(c, 0, 14, UMBER)
    studs(c, [(8 + 16 * i, 7) for i in range(8)], 1.0)
    ledge(c, 86, 16, UMBER)
    teethrow(c, 90, 8, 32)
    ledge(c, 114, 14, UMBER)


@tex("cr8_303", 128, 128)
def _(c):  # a hanging plate over two gratings
    umber(c)
    ledge(c, 0, 24, UMBER, 1.8)
    half = 34 - np.clip((c.y - 36) / 18, 0, 1) * 10
    d = np.minimum(half - np.abs(c.x - 64), 55 - c.y) * (c.y > 20)
    c.height += np.clip(d / .9, 0, 1) * 1.6
    studs(c, [(34, 31), (94, 31), (42, 48), (86, 48)], 2.0)
    for x in (8, 80):
        pit(c, x, 71, 40, 16)
        bars(c, x + 2, 73, 36, 12, 3, (104, 70, 54))
    pit(c, -8, 97, 144, 14)
    ledge(c, 112, 16, UMBER, 1.4)


@tex("cr8_1", 128, 128)
def _(c):  # two cages behind a riveted frame
    umber(c)
    plate(c, 1, 1, 126, 126, 1.4, 1.0)
    studs(c, [(x, y) for x in (8, 64, 120) for y in (16, 48, 80, 112)], 2.6)
    for x in (18, 74):
        pit(c, x, 13, 36, 102)
        c.fill((58, 40, 32), c.grain("metal2_2"), plate(c, x + 2, 15, 32, 98, 1.0))
        for j in range(8):
            for i in range(7):
                pit(c, x + 4.5 + 4 * i, 17 + 12 * j, 2, 9)


@tex("cr8_24", 128, 128)
def _(c):  # a hatch with a brace across it
    umber(c)
    plate(c, 1, 1, 126, 126, 1.6, 1.0)
    cut = np.minimum(c.rect(8, 8, 112, 112), 72 - (np.abs(c.x - 64) + np.abs(c.y - 64)) / 1.414)
    brace = 5.5 - np.abs(c.x - c.y) / 1.414
    hole = np.clip(np.minimum(cut, -brace) * c.k / 2, 0, 1)
    c.height -= c.blur(hole, .4) * 4
    c.fill((40, 26, 20), c.grain("metal2_2"), hole)


@tex("cr8_21")
def _(c):  # a tread of folded ribs
    umber(c, (112, 84, 54))
    fold = np.abs(c.wrap(c.y, 16)) - 4
    t = (c.x + fold) % 8 / 8
    c.height += np.clip(1 - np.abs(t - .5) * 2.6, 0, 1) * 1.7
    c.color *= (.45 + .55 * np.clip(1.6 - np.abs(t - .5) * 3.2, 0, 1))[..., None]


@tex("cr8_34")
def _(c):  # woven strips
    umber(c)
    for j in range(8):
        for i in range(16):
            pit(c, 4 * i + 1.2, 8 * j + (1 if i % 2 else 4), 1.6, 4)
            c.height += np.clip(c.rect(4 * i + .2, 8 * j + (5 if i % 2 else 0), 3.4, 3.6, .4) / .5, 0, 1) * .8


def bricks_under(c, top):
    masonry(c, bond(11, 4, 128, 128), (135, 100, 52), "city2_8", gap=1.6, bevel=1.0, rough=.5, tint=.3, mortar=.95, amount=.8)
    cover(c, -8, 0, 144, top)
    ledge(c, 0, top, UMBER)


@tex("cr8_brick1trim", 128, 128)
def _(c):  # a lintel with notches
    bricks_under(c, 21)
    for i in range(4):
        cover(c, 12 + 32 * i, 17, 14, 12)
        c.fill(UMBER, c.grain("metal2_2"), plate(c, 12 + 32 * i, 17, 14, 12, 2.2, 1.0, .5))


@tex("cr8_brick1trim2", 128, 128)
def _(c):
    bricks_under(c, 17)
    studs(c, [(8 + 16 * i, 9) for i in range(8)], 1.2)
    cover(c, -8, 112, 144, 16)
    ledge(c, 112, 16, UMBER)
    teethrow(c, 116, 8, 16, 3.5)


def upright(c):
    umber(c)
    plate(c, 1, 1, 62, 126, 1.6, 1.0)
    plate(c, 14, 8, 36, 112, 1.2, 1.0)


tex("cr8_28", 64, 128)(lambda c: (upright(c), studs(c, [(x, y) for x in (7, 57) for y in (16, 48, 80, 112)], 2.6), lit(c, 26, 18, 12, 92)))
tex("cr8_lamp_pan1", 64, 128)(lambda c: (upright(c), studs(c, [(x, y) for x in (7, 57) for y in (8, 64, 120)], 1.8), bars(c, 28, 50, 8, 30, 3, (150, 90, 62), False), [(plate(c, 20, y, 24, 24, 1.4), lit(c, 28, y + 7, 8, 10)) for y in (22, 86)]))
tex("cr8_lamp1", 128, 32)(lambda c: (umber(c), plate(c, 1, 1, 126, 30, 1.8, 1.0), lit(c, 9, 10, 110, 12)))
tex("cr8_lampbeam2", 64, 16)(lambda c: (umber(c), lit(c, -8, 5, 80, 6)))
tex("cr8_lampbtrim")(lambda c: (umber(c), ledge(c, 0, 16, UMBER), ledge(c, 48, 16, UMBER), studs(c, [(8 + 16 * i, y) for i in range(4) for y in (8, 56)], 2.6), lit(c, -8, 27, 80, 10)))
tex("cr8_trimv1")(lambda c: (umber(c), louvre(c, 16, 32)))
tex("cr8_trimv2")(lambda c: (umber(c), c.fill((46, 30, 24), c.grain("metal2_2"), np.clip(c.rect(7, -8, 7, 80) * c.k / 2, 0, 1) + np.clip(c.rect(50, -8, 7, 80) * c.k / 2, 0, 1)), louvre(c, 16, 32)))
tex("cr8_trim64b")(lambda c: (umber(c), plate(c, -8, 1, 80, 62, 1.4, 1.0), studs(c, [(8 + 16 * i, y) for i in range(4) for y in (7, 57)], 2.6)))
tex("cr8_trim6", 128, 16)(lambda c: (umber(c), plate(c, -8, 1, 144, 14, 1.6, 1.0), teethrow(c, 4, 8, 32)))
tex("cr8_trim17", 128, 32)(lambda c: (umber(c), plate(c, -8, 1, 144, 30, 1.8, 1.2), teethrow(c, 7, 18, 8, 9)))
tex("cr8_trim13", 128, 32)(lambda c: (umber(c), ledge(c, 0, 13, UMBER), studs(c, [(8 + 16 * i, 6) for i in range(8)], 1.4), teethrow(c, 17, 9, 5, 2.2, 38, 60), teethrow(c, 17, 9, 5, 2.2, 68, 90)))


def coil(c):
    umber(c)
    ledge(c, 0, 9, UMBER)
    ledge(c, 24, 8, UMBER)
    pit(c, -8, 10, 80, 12)
    bars(c, -8, 11, 80, 10, 2, (165, 92, 66))


tex("cr8_trim18", 64, 32)(coil)
tex("cr8_trim16", 64, 32)(lambda c: (coil(c), cover(c, 24, 8, 31, 17), c.fill(UMBER, c.grain("metal2_2"), plate(c, 24, 8, 31, 17, 3.0, 1.0))))

# rwild
EARTH = (150, 122, 92)
tex("bricks4")(lambda c: masonry(c, bond(4, 2), (150, 112, 88), "city5_3", gap=3.2, bevel=2.0, rough=.4, pits=.5, tint=.2, mortar=.25))
tex("lgbrick")(lambda c: masonry(c, [(-8, 0, 64, 32), (24, 32, 64, 32)], (150, 108, 82), "city5_3", gap=2.8, bevel=2.2, rough=.4, pits=.6, tint=.18, mortar=.25))
tex("brick1")(lambda c: masonry(c, [(0, 0, 64, 32), (-32, 32, 64, 32)], (150, 124, 100), "city5_3", gap=3.2, bevel=3.0, rough=.5, pits=.7, tint=.18, mortar=.25))
tex("mbrick4")(lambda c: masonry(c, [(-14, 0, 46, 7), (32, 0, 18, 7), (6, 7, 40, 10), (46, 7, 24, 10), (-10, 17, 34, 8), (24, 17, 30, 8), (0, 25, 26, 7), (26, 25, 38, 7), (-18, 32, 36, 10), (18, 32, 28, 10), (4, 42, 42, 6), (46, 42, 22, 6), (-12, 48, 30, 9), (18, 48, 34, 9), (0, 57, 40, 7), (40, 57, 24, 7)], (142, 118, 84), "city5_3", gap=1.8, bevel=1.4, rough=.5, pits=.5, tint=.28, mortar=.2))
tex("smblk3b3dim_wal", 128, 128)(lambda c: masonry(c, bond(4, 2, 128, 128, .35), (150, 122, 100), "city5_3", gap=1.6, bevel=1.2, rough=.3, pits=.5, tint=.15, mortar=.35))
tex("brickground", 128, 128)(lambda c: rocks(c, 6, 10, (160, 124, 86), "city5_3", gap=1.2, bevel=1.6, warp=.4, jitter=.95, tint=.14, mortar=.35, flat=.8))
tex("stoneflr02")(lambda c: rocks(c, 4, 4, (140, 118, 110), "city5_3", gap=1.0, bevel=1.1, warp=.5, jitter=1.0, tint=.14, mortar=.85, flat=.7))


def planks(c, n, tone, across=False):  # old boards, grain along them
    s = 64 / n
    a, b = (c.y, c.x) if across else (c.x, c.y)
    which = (a // s).astype(int) % n
    t = np.minimum(a % s, s - a % s)
    grain = c.noise(1.1, 1 / 14 if across else 14, 1.1)
    c.height += np.clip((t - .35) / .8, 0, 1) * 1.5 + grain * .16
    c.fill(tone, c.each(which, .2) * (1 + .22 * np.clip(grain, -2, 2)))
    c.color *= (.3 + .7 * np.clip(t / .7, 0, 1))[..., None]


tex("dungwood1")(lambda c: planks(c, 4, (150, 118, 88)))
tex("wood03")(lambda c: planks(c, 8, (142, 106, 80), True))


@tex("knottrim06", 32, 32)
def _(c):  # two cords plaited between plain borders
    metal(c, (92, 74, 64), rust=.05)
    for phase in (0, .5):
        y = 16 + 7.5 * np.sin((c.x / 16 + phase) * 2 * np.pi)
        d = 2.1 - np.abs(c.y - y) * .62
        over = 1 + .5 * np.sign(np.cos((c.x / 16 + phase) * 2 * np.pi))
        c.height = np.maximum(c.height, np.sqrt(np.clip(d / 2.1, 0, 1)) * 1.6 * over)
        c.fill((150, 124, 108), c.grain("metal2_2"), np.clip(d * c.k / 3, 0, 1))
    for y in (2, 26):
        c.fill((132, 108, 96), c.grain("metal2_2"), plate(c, -8, y, 48, 3, 1.5))


# travelert6: a ruin overgrown
MOSS = (96, 96, 34)
tex("lbrick3", 128, 128)(lambda c: masonry(c, [(-8, 0, 30, 20), (22, 0, 44, 20), (66, 0, 54, 20), (6, 20, 42, 23), (48, 20, 24, 23), (72, 20, 62, 23), (-14, 43, 48, 22), (34, 43, 44, 22), (78, 43, 36, 22), (10, 65, 28, 20), (38, 65, 50, 20), (88, 65, 50, 20), (-10, 85, 46, 22), (36, 85, 30, 22), (66, 85, 52, 22), (4, 107, 52, 21), (56, 107, 38, 21), (94, 107, 38, 21)], (140, 118, 62), "city5_3", gap=3.4, bevel=4.0, rough=.7, pits=.7, tint=.18, mortar=.2, moss=MOSS))
tex("newwall3", 128, 128)(lambda c: masonry(c, bond(4, 3, 128, 128), (142, 118, 70), "city5_3", gap=4.0, bevel=4.0, rough=.6, pits=.8, tint=.15, mortar=.18, moss=MOSS))
tex("rock03", 128, 128)(lambda c: (rocks(c, 5, 6, (130, 106, 50), "city5_3", gap=.8, bevel=8, warp=2.4, tint=.16, mortar=.3, flat=.7), c.fill(MOSS, c.grain("ground1_6"), np.clip(c.noise(9) * .6 + .2, 0, .8))))


def leaves(c, n, tones, long=7.0):  # blades fallen every way
    for i in range(n):
        x, y, a, s = *(c.rng.random(2) * (c.w, c.h)), c.rng.random() * 2 * np.pi, .6 + .7 * c.rng.random()
        dx, dy = c.wrap(c.x - x, c.w), c.wrap(c.y - y, c.h)
        near = (np.abs(dx) < long * 1.4) & (np.abs(dy) < long * 1.4)
        u, v = dx[near] * np.cos(a) + dy[near] * np.sin(a), dy[near] * np.cos(a) - dx[near] * np.sin(a)
        t = np.clip(1 - np.abs(u) / (long * s), 0, 1)
        d = np.sqrt(t) * long * s * .16 - np.abs(v)
        on = np.clip(d * c.k / 2, 0, 1)
        c.height[near] = np.where(on > .5, c.height[near] * .5 + .8 + d * .5, c.height[near])
        tone = np.array(tones[i % len(tones)], np.float32) * (.6 + .8 * c.rng.random())
        c.color[near] = c.color[near] * (1 - on[:, None]) + tone * on[:, None]


GREENS = [(96, 104, 40), (62, 84, 48), (120, 112, 44), (74, 62, 34)]


def ruin(c, plants):  # an old floor of tiles under leaves
    masonry(c, bond(4, 4, 128, 128, .5), (138, 108, 58), "city5_3", gap=1.6, bevel=1.2, rough=.4, pits=.5, tint=.2, mortar=.3)
    leaves(c, plants, GREENS)


tex("smpfloor02", 128, 128)(lambda c: ruin(c, 170))
tex("smpwall03", 128, 128)(lambda c: ruin(c, 330))
tex("smpfloor03", 128, 128)(lambda c: (c.fill((44, 50, 26), c.grain("ground1_5")), c.height.__iadd__(c.noise(4) * .5), leaves(c, 520, GREENS)))


def fret(c):  # square spirals between two rails: the step pattern is ours
    metal(c, (128, 100, 48), "city5_3", rust=0)
    for x0 in range(0, 128, 32):
        for x, y, w, h in ((2, 14, 28, 3), (2, 14, 3, 34), (2, 45, 22, 3), (21, 22, 3, 26), (10, 22, 14, 3), (10, 22, 3, 17)):
            on = np.clip(c.rect(x0 + x, y, w, h) * c.k / 2, 0, 1)
            c.height -= c.blur(on, .25) * 1.8
            c.color *= (1 - .65 * on)[..., None]
    for y in (1, 54):
        c.fill((112, 88, 44), c.grain("city5_3"), plate(c, -8, y, 144, 8, 1.6, 1.0))


tex("smptrim02", 128, 64)(fret)
tex("smptrim01", 128, 64)(lambda c: (fret(c), leaves(c, 70, GREENS)))


def carved(c, seed):  # four stones, each with rings cut in it
    masonry(c, bond(2, 2, 128, 128, 0), EARTH, "city5_3", gap=2.0, bevel=2.0, rough=.4, pits=.5, tint=.1, mortar=.3)
    r = np.random.default_rng(seed)
    best = np.full_like(c.x, 1e9)
    for i in range(9):
        x, y = r.random(2) * 128
        best = np.minimum(best, np.hypot(c.wrap(c.x - x, 128), c.wrap(c.y - y, 128)))
    wave = np.sin((best + c.noise(12) * 1.2) * 2 * np.pi / 6.5)
    c.height += wave * .7
    c.color *= (.85 + .15 * wave)[..., None]


tex("newbrick4", 128, 128)(lambda c: carved(c, 3))
tex("newbrick5", 128, 128)(lambda c: carved(c, 8))


@tex("detail1", 128, 128)
def _(c):  # a framed rosette
    c.fill((146, 106, 66), c.grain("city5_3"))
    c.height += c.noise(4) * .25 + c.noise(1.2, rough=1.1) * .15
    inside = np.clip(c.rect(20, 20, 88, 88) / 1.5, 0, 1)
    c.height -= inside * 4
    r, a = np.hypot(c.x - 64, c.y - 64), np.arctan2(c.y - 64, c.x - 64)
    for n, far, turn in ((12, 40, .5), (8, 26, 0), (6, 13, .5)):
        petal = far * (.62 + .38 * np.abs(np.cos(n / 2 * a + turn * np.pi))) - r
        c.height = np.maximum(c.height, np.where(petal > 0, -3.5 + np.sqrt(np.clip(petal / 7, 0, 1)) * (3 + (40 - far) * .06), -99))
    c.rivets([(64, 64)], 5)


# catalyst: smooth concrete
def smooth(c, tone, seams_x=(), seams_y=()):
    c.fill(tone, c.grain("city5_3", 1, 0, .25))
    c.height += c.noise(1.5, rough=1.1) * .05
    for x in seams_x:
        c.height -= np.exp(-(c.wrap(c.x - x, c.w) / .35) ** 2) * .9
    for y in seams_y:
        c.height -= np.exp(-(c.wrap(c.y - y, c.h) / .35) ** 2) * .9


tex("wall_hb")(lambda c: smooth(c, (140, 140, 140), (0,), (0, 32)))
tex("wall_vb", 64, 128)(lambda c: smooth(c, (140, 140, 140), (0, 32), (0,)))


@tex("floor4", 32, 32)
def _(c):  # a tread plate
    c.fill((128, 126, 126), c.grain("metal2_2", 1, 0, .4))
    for i in range(4):
        for j in range(4):
            dx, dy = c.wrap(c.x - 4 - 8 * i, 32), c.wrap(c.y - 4 - 8 * j, 32)
            s = 1 if (i + j) % 2 else -1
            u, v = (dx + s * dy) / 1.414, (dx - s * dy) / 1.414
            c.height += np.sqrt(np.clip(1 - (u / 3.2) ** 2 - (v / .9) ** 2, 0, 1)) * .8


@tex("c_mf_v1", 128, 128)
def _(c):  # cast panels
    c.fill((138, 136, 138), c.grain("city5_3", 1, 0, .6))
    c.height += c.noise(1.5, rough=1.1) * .08
    for x, y, w, h in ((0, 0, 48, 14), (0, 14, 46, 55), (48, 0, 46, 50), (48, 52, 46, 14), (96, 0, 13, 44), (111, 0, 17, 69), (0, 71, 34, 57), (36, 71, 40, 22), (36, 95, 40, 33), (78, 71, 50, 57)):
        plate(c, x + .6, y + .6, w - 1.2, h - 1.2, 1.4, .9, .5)


# toxicity
tex("bs04r2_", 128, 128)(lambda c: concrete(c, (165, 124, 92), .35, .4))
tex("wl12st1", 128, 128)(lambda c: (c.fill((165, 132, 108), c.grain("city5_3", 1, 0, .7)), c.fill((84, 64, 50), None, np.clip(c.noise(3) * .5 - .7, 0, .8)), c.height.__iadd__(c.noise(4) * .15 + c.noise(1, rough=1.1) * .12 - np.clip(c.noise(3) - 1.6, 0, 1) * .6)))
tex("pl-rng_l1_88", 128, 128)(lambda c: speckle(c, (150, 114, 86), (118, 88, 66), 6))
tex("bs08r2_", 128, 128)(lambda c: (umber(c, (140, 110, 80), .1), bars(c, -8, -4, 144, 136, 4, (142, 112, 82), False)))
tex("flr2_l1_1", 128, 128)(lambda c: masonry(c, [(16 * i, 32 * j + 16 * (i % 2), 16, 32) for i in range(8) for j in range(4)], (142, 142, 142), "city5_3", gap=.9, bevel=.8, rough=.12, pits=.2, tint=.14, mortar=.35))
tex("brck1", 128, 128)(lambda c: masonry(c, bond(12, 4, 128, 128), (168, 122, 86), "city5_3", gap=1.1, bevel=.7, rough=.12, pits=.25, tint=.16, mortar=.4))


def ladder(c, x, w, tone, step=8):  # rungs between two rails
    pit(c, x, -8, w, 144)
    bars(c, x, -8, w, 144, step, tone, False)
    for a in (x - 4, x + w):
        c.fill((96, 94, 96), c.grain("metal1_6"), plate(c, a, -8, 4, 144, 2.0))


STEEL, JADE, OCHRE = (92, 92, 96), (92, 108, 96), (160, 112, 48)
tex("bdr02r2_", 128, 128)(lambda c: (metal(c, STEEL, "metal1_6", rust=.25), ladder(c, 14, 36, OCHRE, 8), ladder(c, 78, 36, JADE, 8)))
tex("bdr01r2_", 128, 128)(lambda c: (metal(c, JADE, "metal1_6", rust=.25), ladder(c, 50, 12, (130, 92, 62), 5), [c.fill(STEEL, c.grain("metal1_6"), plate(c, x, -8, 5, 144, 2.4, 1.4)) for x in (10, 18, 26)], plate(c, 78, 12, 38, 104, 1.6), c.rivets([(x, y) for x in (83, 111) for y in (18, 110)], 1.8), pit(c, 90, 60, 14, 8), bars(c, 120, -8, 8, 144, 4, STEEL, False)))
tex("bdr07r1_-1", 128, 128)(lambda c: (metal(c, STEEL, "metal1_6", rust=.3), [(bars(c, x, -8, 5, 144, 4, STEEL, False), [c.fill(JADE, c.grain("metal1_6"), plate(c, x + 14, y, 34, 52, 2.4, 3.0, 4)) for y in (6, 70)], [c.fill((128, 84, 58), c.grain("metal2_2"), plate(c, x + 10, y, 42, 4, 3.0)) for y in (28, 92)]) for x in (0, 64)]))
tex("msc01st1", 128, 128)(lambda c: (metal(c, (112, 86, 66), "metal2_2", rust=.2), ladder(c, 34, 20, (120, 82, 50), 6), ladder(c, 102, 20, (86, 92, 90), 6), bars(c, 2, -8, 24, 144, 16, (138, 140, 146), False), plate(c, 62, -8, 32, 144, 1.8), plate(c, 66, 44, 24, 40, 1.6), c.rivets([(78, 64)], 8, (118, 90, 66)), c.rivets([(78, y) for y in (12, 28, 100, 116)], 2.4)))
tex("trm", 128, 16)(lambda c: (umber(c, (140, 106, 72)), [plate(c, 16 * i + .5, 1, 15, 14, 1.4, .8) for i in range(8)]))


@tex("cnc_l1_3", 128, 128)
def _(c):  # concrete buttresses, an iron strut between
    concrete(c, (150, 114, 86), .3, .4)
    lean = 14 + c.y * .12
    d = np.abs(np.abs(c.x - 64) - 14 - lean)
    c.height += np.clip((np.abs(c.x - 64) - 14 - lean) / 1.2, 0, 1) * 2.4
    c.color *= (.5 + .5 * np.clip(d / 1.5, 0, 1))[..., None]
    for x in (48, 56, 68, 76):
        c.fill((104, 80, 62), c.grain("metal2_2"), plate(c, x, -8, 4, 144, 2.4, 1.6))
    c.fill((112, 86, 66), c.grain("metal2_2"), plate(c, 44, 24, 40, 10, 3.2))
    c.rivets([(48, 29), (80, 29)], 2)


# cpm1qw
CEMENT = (128, 142, 134)


def cement(c, steps):  # poured in courses; (y, height, darkness)
    concrete(c, CEMENT, .15, .5)
    for y, h, dark in steps:
        on = np.clip(c.rect(-8, y, 144, h) * c.k / 2, 0, 1)
        c.height += np.clip(c.rect(-8, y, 144, h) / 1.0, 0, 1) * (1.6 - dark * 3)
        c.color *= (1 - on * dark)[..., None]


tex("cem_wall_3", 128, 128)(lambda c: cement(c, [(50, 28, 0), (78, 50, .6)]))
tex("cem_wall_4", 128, 128)(lambda c: cement(c, [(100, 28, .65)]))
tex("drkcem2", 128, 128)(lambda c: cement(c, [(0, 30, .45), (30, 82, 0), (112, 16, .5)]))
tex("drk_mtl")(lambda c: speckle(c, (84, 84, 90), (74, 80, 100)))
tex("cellar10", 128, 128)(lambda c: speckle(c, (124, 100, 72), (86, 86, 78), 3))
tex("bdirt2", 128, 128)(lambda c: rocks(c, 14, 14, (112, 102, 74), "ground1_5", gap=.8, bevel=1.4, warp=1.0, jitter=1.1, tint=.25, mortar=.25))
tex("floortilebig", 128, 128)(lambda c: masonry(c, bond(4, 4, 128, 128, 0), (104, 126, 112), "city5_3", gap=1.4, bevel=1.0, rough=.12, pits=.3, tint=.1, mortar=.3))


def crossed(c, tone, step):  # wires crossed over the dark
    c.fill([v * .3 for v in tone])
    for s in (1, -1):
        t = np.abs(c.wrap(c.x + s * c.y, step)) / 1.414
        up = np.sqrt(np.clip(1 - (t / (step * .16)) ** 2, 0, 1))
        c.height = np.maximum(c.height, up * step * .18)
        c.fill(tone, c.grain("metal2_2"), np.clip((step * .16 - t) * c.k / 2, 0, 1))


tex("flr_tmtl_drk", 128, 128)(lambda c: (c.fill((104, 108, 84), c.grain("metal2_2")), c.height.__isub__(np.exp(-(np.minimum(np.abs(c.wrap(c.x + c.y, 8)), np.abs(c.wrap(c.x - c.y, 8))) / .7) ** 2) * 1.2)))
tex("mmetal1_81")(lambda c: crossed(c, (142, 110, 80), 8))
tex("mtl_support", 48, 128)(lambda c: (metal(c, (88, 98, 96), "metal1_6", rust=.1), plate(c, 0, -8, 9, 144, 2.4, 1.2), plate(c, 39, -8, 9, 144, 2.4, 1.2), c.rivets([(x, 8 + 16 * i) for x in (4.5, 43.5) for i in range(8)], 1.5)))
tex("pipes2")(lambda c: (umber(c), bars(c, -8, 0, 80, 64, 8, (130, 106, 84), False)))
tex("smll_pipes", 128, 64)(lambda c: (umber(c), bars(c, -8, 0, 144, 64, 4, (140, 100, 74), False)))


@tex("smlgrt_rnd", 32, 32)
def _(c):  # a floor grating
    c.fill((118, 120, 106), c.grain("metal2_2", 1, 0, .7))
    c.fill((120, 80, 56), None, np.clip(c.noise(4) * .4 - .1, 0, .5))
    d = 1.05 - np.maximum(np.abs((c.x % 4) - 2), np.abs((c.y % 4) - 2))
    on = np.clip(d * c.k / 2 + .5, 0, 1)
    c.height -= c.blur(on, .15) * 1.6
    c.fill((6, 6, 5), None, on)


@tex("trm_rivetmtlgrt", 128, 48)
def _(c):
    metal(c, (132, 100, 66), "metal2_2", rust=.2)
    pit(c, -8, 12, 144, 22)
    for i in range(32):
        c.fill((112, 84, 56), c.grain("metal2_2"), plate(c, 4 * i + 1.3, 12, 1.4, 22, 1.4, .5, .1))
    for j in range(4):
        c.fill((112, 84, 56), c.grain("metal2_2"), plate(c, -8, 13 + 6 * j, 144, 1.4, 1.4, .5, .1))
    c.rivets([(8 + 16 * i, y) for i in range(8) for y in (6, 41)] , 2.2, (132, 100, 66))

# qobblestone: a grey village
SLATE = (132, 138, 136)


def uneven(c, rows, wide, w=128, h=128):  # courses of stones of many lengths
    out, y = [], 0.0
    for j in range(rows):
        start = c.rng.random() * wide
        cuts = [0.0]
        while cuts[-1] < w - wide * 1.3:
            cuts.append(cuts[-1] + wide * (.65 + .7 * c.rng.random()))
        cuts.append(w)
        out += [(start + a, y, b - a, h / rows) for a, b in zip(cuts, cuts[1:])]
        y += h / rows
    return out


def village(c, rows, wide, tone=SLATE, some=.0, **more):  # stones worn almost flat; `some` of them darker
    kind = dict(gap=.9, bevel=.8, rough=.4, pits=.5, tint=.14, mortar=.6)
    masonry(c, uneven(c, rows, wide), tone, "city5_3", **{**kind, **more})
    if some:
        for x, y, w, h in uneven(c, rows, wide):
            if c.rng.random() < some:
                c.color *= (1 - .45 * np.clip((c.rect(x + 1, y + 1, w - 2, h - 2, 1) + c.noise(3) * .4) * c.k / 6, 0, 1))[..., None]
    c.fill((96, 104, 76), c.grain("ground1_6"), np.clip(c.noise(8) * .4 - .15, 0, .45))


tex("102", 128, 128)(lambda c: village(c, 8, 26, some=.22))
tex("072", 128, 128)(lambda c: village(c, 9, 20, gap=1.6, bevel=1.6, pits=.7, mortar=.35))
tex("153", 128, 128)(lambda c: village(c, 4, 34, gap=1.8, bevel=1.4, tint=.22, mortar=.3))
tex("n_castle_1", 128, 128)(lambda c: village(c, 11, 22, (146, 124, 104), tint=.28, pits=.8))
tex("065", 128, 128)(lambda c: village(c, 14, 18, gap=.6, bevel=.5, pits=.7, mortar=.75))
tex("110", 128, 128)(lambda c: village(c, 14, 20, gap=.6, bevel=.5, pits=.7, mortar=.75))
tex("128", 128, 128)(lambda c: (c.fill(SLATE, c.grain("city5_3")), c.height.__iadd__(c.noise(7, .5) * .6 + c.noise(1.5, rough=1.1) * .2), c.fill((92, 100, 78), None, np.clip(c.noise(8) * .4 - .15, 0, .4))))


def cornice_of_stone(c, runs):
    for y, h, up in runs:
        cover(c, -8, y, 144, h)
        c.fill(SLATE, c.grain("city5_3"), plate(c, -8, y, 144, h, up, 1.6, .5))


tex("101", 128, 128)(lambda c: (village(c, 8, 26, some=.15), cornice_of_stone(c, [(0, 13, 4), (14, 7, 3), (22, 11, 2.4), (34, 6, 1.4)])))


@tex("066", 128, 64)
def _(c):  # little arches hanging under a cornice
    c.fill([v * .75 for v in SLATE], c.grain("city5_3"))
    c.height += c.noise(3) * .15
    d = np.hypot(c.wrap(c.x - 8, 16), np.maximum(37 - c.y, 0)) - 5.2
    on = np.clip(-d * c.k / 2, 0, 1) * np.clip((49 - c.y) * c.k / 2, 0, 1)
    c.height -= c.blur(on, .4) * 5
    c.color *= (1 - .85 * on)[..., None]
    cornice_of_stone(c, [(0, 12, 4), (13, 7, 3), (21, 5, 2), (50, 13, 3.4)])


@tex("096", 128, 128)
def _(c):  # dressed stones at both corners
    village(c, 14, 20, gap=.6, bevel=.5, pits=.7, mortar=.75)
    for i in range(8):
        w = (24, 15)[i % 2]
        for x in (0, 128 - w):
            cover(c, x, 16 * i, w, 16)
            c.fill((158, 158, 160), c.grain("city5_3"), plate(c, x + .5, 16 * i + .5, w - 1, 15, 2.6, 1.8, 2))
    c.height += c.noise(4) * .2


@tex("164", 320, 112)
def _(c):  # the wall with a barred window
    masonry(c, uneven(c, 8, 28, 320, 112), SLATE, "city5_3", gap=.9, bevel=.8, rough=.4, pits=.5, tint=.2, mortar=.6)
    for i in range(7):
        for x, w in ((108, 21 - 6 * (i % 2)), (191 + 6 * (i % 2), 21 - 6 * (i % 2))):
            x = x + 6 * (i % 2) if x < 150 else x - 6 * (i % 2)
            cover(c, x, 15 + 12 * i, w, 12)
            c.fill((160, 160, 162), c.grain("city5_3"), plate(c, x + .4, 15.4 + 12 * i, w - .8, 11.2, 2.4, 1.4, 1.5))
    for y in (5, 98):
        cover(c, 112, y, 96, 11)
        c.fill((160, 160, 162), c.grain("city5_3"), plate(c, 112, y, 96, 11, 2.8, 1.4, 1.5))
    on = np.clip(c.rect(129, 16, 62, 82) * c.k / 2, 0, 1)
    c.height = c.height * (1 - on) - 4 * on
    c.fill((24, 24, 26), None, on)
    bar = np.minimum(np.abs(c.wrap(c.x + c.y - 9, 14)), np.abs(c.wrap(c.x - c.y - 3, 14))) / 1.414
    lead = np.clip((1.1 - bar) * c.k / 2, 0, 1) * on
    c.height += lead * 1.4
    c.fill((92, 90, 88), None, lead)


def deck(c, n, tone, tint):  # long boards lying across
    s = 128 / n
    which = (c.y // s).astype(int) % n
    t = np.minimum(c.y % s, s - c.y % s)
    grain = c.noise(1.4, 1 / 16, 1.1)
    c.height += np.clip((t - .3) / .9, 0, 1) * 1.4 + grain * .2
    c.fill(tone, c.each(which, tint) * (1 + .24 * np.clip(grain, -2, 2)))
    c.color *= (.3 + .7 * np.clip(t / .6, 0, 1))[..., None]


tex("003", 128, 128)(lambda c: (deck(c, 9, (132, 104, 92), .22), c.fill((130, 70, 52), None, np.clip(c.noise(9) * .3 - .1, 0, .4))))
tex("086", 128, 128)(lambda c: deck(c, 11, (142, 98, 66), .14))


@tex("163", 128, 128)
def _(c):  # wooden shingles: every row over the one below
    rows, n = 8, 10
    j = (c.y // 16).astype(int)
    x = c.x + (j % 2) * 6.4 + (j % 3) * 1.7
    i = (x // 12.8).astype(int) % n
    which = j * n + i
    t = np.minimum(x % 12.8, 12.8 - x % 12.8)
    low = c.each(which, 1) - 1
    y = c.y % 16 / 16
    c.height += (y * 2.4 + low * .5) * np.clip(t / .5, 0, 1) + c.noise(1, 10, 1.1) * .16
    c.fill((142, 118, 100), c.each(which, .35) * (1 + .15 * c.noise(1, 12, 1.1)))
    c.fill((128, 134, 140), None, np.clip(low * .8, 0, .7))
    c.color *= (.35 + .65 * np.clip(t / .5, 0, 1) * np.clip(y * 7, 0, 1))[..., None]


@tex("141", 128, 128)
def _(c):  # glazed tiles on their corner; the stars are ours
    s = 32.0
    u, v = (c.x + c.y) / 2, (c.x - c.y) / 2
    i, j = np.floor(u / s).astype(int), np.floor(v / s).astype(int)
    a, b = u % s - s / 2, v % s - s / 2
    kind = (i + j) % 2 + 2 * ((i - j) // 2 % 2)
    t = s / 2 - np.maximum(np.abs(a), np.abs(b))
    c.height += np.clip((t - .5) / .8, 0, 1) * 1.2 + c.noise(1.4, rough=1.1) * .1
    tones = np.array([(132, 96, 60), (76, 80, 92), (150, 108, 62), (104, 76, 60)], np.float32)
    c.fill((1, 1, 1))
    c.color *= tones[kind] * c.grain("city5_3")[..., None]
    r, w = np.hypot(a, b), np.arctan2(b, a)
    star = np.clip((9.5 * (.62 + .38 * np.cos(4 * w)) - r) * c.k / 3, 0, 1) * (kind % 2 == 0)
    ring = np.clip((.8 - np.abs(r - 12)) * c.k / 3, 0, 1) * (kind % 2 == 0)
    c.fill((172, 158, 136), c.grain("city5_3"), np.maximum(star, ring) * .75)
    c.color *= (.3 + .7 * np.clip((t - .3) / .5, 0, 1))[..., None]


tex("road1c", 128, 128)(lambda c: masonry(c, uneven(c, 16, 9), (142, 118, 98), "city5_3", gap=1.4, bevel=1.8, rough=.35, pits=.3, tint=.25, mortar=.3))

# cmt1b: brown sheet iron and rows of studs
IRON = (134, 100, 62)


def studded(c, x, y, w, h, step=8.0, r=1.7):
    dx, dy = (c.x - x) % step - step / 2, (c.y - y) % step - step / 2
    on = (c.x >= x) & (c.x < x + w) & (c.y >= y) & (c.y < y + h)
    d = np.hypot(dx, dy)
    c.height += (np.sqrt(np.clip(1 - (d / r) ** 2, 0, 1)) * r * .8 - np.exp(-((d - r * 1.15) / .3) ** 2) * .3) * on
    c.shine += np.clip((r - d) * c.k / 2, 0, 1) * on * .4


def brass(c, rust=.1):
    metal(c, IRON, "metal2_2", rust=rust, amount=.8)


tex("87", 128, 128)(lambda c: speckle(c, (126, 90, 58), (104, 74, 50), 5))
tex("02", 128, 32)(lambda c: (brass(c), studded(c, 0, 0, 128, 32)))
tex("52", 128, 128)(lambda c: (brass(c), studded(c, 0, 0, 128, 128)))


def headlamps(c, y, n):
    cover(c, -8, y - 1, c.w + 16, 15)
    c.fill((34, 27, 20), c.grain("metal2_2", 1, 0, .4), np.clip(c.rect(-8, y - 1, c.w + 16, 15) * c.k / 2, 0, 1))
    for i in range(n):
        for a in (0, 15):
            x = 16 + 64 * i + a
            cover(c, x, y, 14, 13)
            lit(c, x + 1.5, y + 1.5, 11, 10, (232, 232, 232))


tex("02b", 128, 32)(lambda c: (brass(c), studded(c, 0, 0, 128, 32), headlamps(c, 17, 2)))
tex("98", 256, 128)(lambda c: (brass(c), studded(c, 0, 0, 256, 128), ribbed(c, [(44, 14), (68, 14)]), headlamps(c, 111, 4)))


@tex("05", 128, 128)
def _(c):  # a worn tread plate
    c.fill((122, 116, 104), c.grain("metal2_2", 1, 0, .6))
    c.height += c.noise(1, rough=1.1) * .06
    for s in (0, 1):
        dx, dy = c.wrap(c.x - 8 * s, 16), c.wrap(c.y - 8 * s, 16)
        for k, m in ((1, 0), (-1, 8)):
            a, b = c.wrap(dx - m, 16), dy
            u, v = (a + k * b) / 1.414, (a - k * b) / 1.414
            c.height = np.maximum(c.height, np.sqrt(np.clip(1 - (u / 4.4) ** 2 - (v / 1.0) ** 2, 0, 1)) * .9)


def quilt(c, n, step, tone):  # plates of small bosses
    c.fill(tone, c.grain("metal2_2"))
    c.fill((92, 98, 116), None, np.clip(c.noise(3) * .4, 0, .5))
    a, b = np.abs(c.wrap(c.x + c.y, step)), np.abs(c.wrap(c.x - c.y, step))
    c.height += np.minimum(a, b) / step * 2.6
    s = c.w / n
    e = np.minimum(np.abs(c.wrap(c.x, s)), np.abs(c.wrap(c.y, s)))
    c.height *= np.clip((e - 1.2) * c.k / 3, 0, 1)
    c.color *= (.55 + .45 * np.clip(e - .6, 0, 1))[..., None]


tex("06", 128, 128)(lambda c: quilt(c, 4, 8, (128, 108, 92)))
tex("75")(lambda c: quilt(c, 2, 8, (134, 106, 68)))
tex("67")(lambda c: (brass(c, .4), plate(c, 1.5, 1.5, 61, 61, 1.2), c.rivets([(x, y) for x in (6, 23, 41, 58) for y in (6, 23, 41, 58) if x in (6, 58) or y in (6, 58)], 1.9, IRON)))
tex("69", 32, 128)(lambda c: (brass(c, .3), plate(c, 1, -8, 30, 144, 1.2), c.rivets([(x, 8 + 16 * i) for x in (5, 27) for i in range(8)], 1.8, IRON)))
tex("73", 64, 128)(lambda c: (brass(c, .15), studded(c, 0, 0, 16, 128), studded(c, 48, 0, 16, 128), plate(c, 16, -8, 32, 144, 2.0), c.rivets([(x, 8 + 16 * i) for x in (21, 43) for i in range(8)], 1.8, IRON)))


@tex("68", 128, 128)
def _(c):  # two leaves with long recesses
    brass(c, .25)
    for x in (0, 64):
        plate(c, x + 1, 1, 62, 126, 1.4)
        for a in (6, 34):
            c.fill((104, 80, 54), c.grain("metal2_2"), np.clip(c.rect(x + a, 15, 22, 88, 3) * c.k / 2, 0, 1))
            c.height -= np.clip(c.rect(x + a, 15, 22, 88, 3) / 1.5, 0, 1) * 2.4
        c.rivets([(x + a, y) for a in (6, 23, 41, 58) for y in (6, 122)] + [(x + a, 112) for a in (6, 58)], 1.7, IRON)


@tex("50", 128, 128)
def _(c):  # a slanting beam over the dark
    brass(c, .1)
    slant = 64 + (64 - c.x) * .62
    up = np.minimum(np.minimum(slant - 14 - c.y, c.y - 27), 100 - c.x) * (c.x < 100)
    down = np.minimum(np.minimum(c.y - slant - 14, 100 - c.y), c.x - 28) * (c.x > 28)
    hole = np.clip(np.maximum(up, down) * c.k / 2, 0, 1)
    c.height -= c.blur(hole, .4) * 5
    c.fill((40, 32, 28), c.grain("metal2_2"), hole)
    ledge(c, 0, 16, IRON, 1.4)
    ledge(c, 112, 16, IRON, 1.4)
    studded(c, 0, 0, 128, 16)
    studded(c, 0, 112, 128, 16)


def ribbed(c, runs):  # pale bands between brown ones
    for y, h in runs:
        cover(c, -8, y, c.w + 16, h)
        c.fill((176, 136, 108), c.grain("metal2_2", 2, 0, .6), plate(c, -8, y, c.w + 16, h, 2.2, 1.0))


tex("94", 256, 128)(lambda c: (brass(c), ribbed(c, [(2 + 32 * i, 14) for i in range(4)])))
tex("99", 256, 64)(lambda c: (brass(c), ribbed(c, [(2 + 32 * i, 14) for i in range(2)])))
tex("96", 256, 160)(lambda c: (brass(c), ribbed(c, [(2 + 32 * i, 14) for i in range(4)]), studded(c, 0, 128, 256, 32)))


@tex("93", 256, 128)
def _(c):  # machinery between pale pipes
    brass(c)
    studded(c, 0, 0, 256, 24)
    studded(c, 0, 104, 256, 24)
    for y in (34, 74):
        pit(c, -8, y, 272, 18)
        for i in range(16):
            tone = np.array((150, 130, 112)) * (.45 + .5 * c.rng.random())
            w = 7 + 6 * c.rng.random()
            c.fill(tone, c.grain("metal2_2"), plate(c, 16 * i + 1, y + 2, w, 14 - 6 * c.rng.random(), 2.4, .8))
    bars(c, -8, 26, 272, 8, 8, (176, 136, 108), False)
    bars(c, -8, 56, 272, 16, 8, (176, 136, 108), False)
    bars(c, -8, 94, 272, 8, 8, (176, 136, 108), False)


@tex("a01", 256, 128)
def _(c):  # ropes laid side by side
    y = c.y + c.noise(40, .5) * 1.3
    t = np.abs(c.wrap(y, 8)) / 4
    twist = np.sin((c.x + c.wrap(y, 8) * 1.6) * 2 * np.pi / 6.4)
    c.height += np.sqrt(np.clip(1 - t * t, 0, 1)) * 2.6 + twist * .35
    c.fill((142, 104, 62), c.grain("ground1_5", 2, 0, .5))
    c.color *= (.35 + .65 * np.clip((1 - t) * 3, 0, 1))[..., None]


@tex("a15", 128, 128)
def _(c):  # slates with round ends
    best, which = np.full_like(c.x, -1e9), np.zeros(c.x.shape, np.int32)
    lift = np.zeros_like(c.x)
    for j in range(8):
        for i in range(8):
            dx = c.wrap(c.x - 16 * i - 8 * (j % 2) - 8, 128)
            dy = c.wrap(c.y - 16 * j - 8, 128)
            d = np.minimum(8.6 - np.hypot(dx, np.maximum(dy, 0) * .9), np.where(dy < 0, 8.6 - np.abs(dx), 99)) * (dy > -16) - 99 * (dy <= -16)
            top = np.where(d > 0, dy + 40, -1e9)
            win = top > best
            best, which, lift = np.where(win, top, best), np.where(win, 8 * j + i, which), np.where(win, np.clip(d / 1.2, 0, 1) * (1 + dy / 24), lift)
    c.height += lift * 2.4 + c.noise(1.4, rough=1.1) * .1
    c.fill((140, 126, 110), c.grain("city5_3") * c.each(which, .3))
    c.color *= (.35 + .65 * np.clip(lift, 0, 1))[..., None]


# nova, metron, ultrav, pkeg1. The 512-pixel ones are drawn as 128 units: the maps show them at a quarter of their size
SAND = (172, 122, 66)


def sandy(c, tone=SAND, size=.7):  # packed sand
    c.fill(tone, c.grain("ground1_5", 1, 0, .3) * (1 + .16 * c.noise(size, rough=1.0) + .06 * c.noise(9)))
    c.height += c.noise(size, rough=1.0) * .2 + c.noise(5) * .15


GLYPHS = 7


def glyph(c, x, y, s, kind):  # signs of our own, cut in the stone: rings, bars, steps; none of them says anything
    dx, dy = c.wrap(c.x - x, c.w) / s, c.wrap(c.y - y, c.h) / s
    r, box = np.hypot(dx, dy), np.maximum(np.abs(dx), np.abs(dy))
    if kind == 0:
        d = .10 - np.abs(r - .34)
    elif kind == 1:
        d = np.where(np.abs(dx) < .42, .07 - np.abs((dy + .45) % .3 - .15), -1) * (np.abs(dy) < .45) - (np.abs(dy) >= .45)
    elif kind == 2:
        d = np.maximum(.08 - np.abs(box - .36), .12 - r)
    elif kind == 3:
        d = np.minimum(.08 - np.abs(np.abs(dx) + dy * .5 - .2), .42 - np.abs(dy))
    elif kind == 4:
        d = np.maximum(np.minimum(.07 - np.abs(dx), .42 - np.abs(dy)), np.minimum(.07 - np.abs(dy), .42 - np.abs(dx)))
    elif kind == 5:
        d = np.minimum(.07 - np.abs(dy - .16 * np.sin(dx * 14)), .42 - np.abs(dx))
    else:
        d = np.minimum(.42 - np.abs(dx) - np.maximum(dy, -dy) * .9, .5)
        d = np.minimum(d, np.abs(np.abs(dx) + np.abs(dy) * .9 - .2) - .05)
    on = np.clip(d * s / .9, 0, 1)
    c.height -= on * 1.5
    c.color *= (1 - .35 * on)[..., None]


def glyphs(c, x0, y0, nx, ny, s, seed=0):
    for j in range(ny):
        for i in range(nx):
            glyph(c, x0 + (i + .5) * s, y0 + (j + .5) * s, s * .92, (3 * i + 5 * j + i * j + seed) % GLYPHS)


def ledges(c, runs):  # (y, height, how far out)
    for y, h, up in runs:
        on = plate(c, -8, y, c.w + 16, h, up, min(1.0, h / 3), .3)
        c.color *= (1 + .18 * (up - 1) * on)[..., None]


tex("egypt01", 128, 128)(lambda c: (masonry(c, [(0, 0, 64, 64), (64, 0, 64, 64), (-32, 64, 64, 64), (32, 64, 64, 64)], SAND, "city5_3", gap=2.0, bevel=1.6, rough=.4, pits=.45, tint=.08, mortar=.35, amount=.6)))
tex("maya1_9", 128, 128)(lambda c: masonry(c, bond(4, 4, 128, 128), SAND, "city5_3", gap=1.8, bevel=1.3, rough=.45, pits=.5, tint=.16, mortar=.35, amount=.6))
tex("maya2_2", 128, 128)(lambda c: sandy(c))
tex("egypt14", 128, 128)(lambda c: sandy(c, (188, 134, 76), .9))
tex("egypt02", 128, 32)(lambda c: (sandy(c), ledges(c, [(0, 4, 1.6), (28, 4, 1.6)]), glyphs(c, 0, 5.8, 6, 1, 128 / 6, 1)))
tex("egypt03")(lambda c: (sandy(c), glyphs(c, 0, 0, 4, 4, 16, 2)))
tex("egypt08", 128, 32)(lambda c: (sandy(c, (150, 74, 34)), c.fill((176, 126, 66), None, np.clip(c.rect(-8, 27, 144, 4) * c.k / 2, 0, 1)), ledges(c, [(27, 4, 1.8)])))
tex("egypt18", 128, 32)(lambda c: (sandy(c, (150, 108, 52)), ledges(c, [(4 * i + .3, 3.4, 1.0) for i in range(8)])))
tex("rome09")(lambda c: (sandy(c), ledges(c, [(0, 5, 1.8), (7, 3, 1.2), (36, 5, 1.6), (43, 4, 2.4), (49, 3, 1.4), (55, 9, 1.0)]), [pit(c, 8 * i + 2, 12, 4, 5) for i in range(8)], glyphs(c, 0, 20, 5, 1, 12.8, 2)))
tex("dirt1_1", 128, 128)(lambda c: (rocks(c, 9, 7, (196, 130, 92), "ground1_5", gap=.0, bevel=5, warp=3, jitter=1.0, tint=.1, mortar=.8), c.height.__iadd__(c.noise(4, .5) * .8 + c.noise(1.2, rough=1.2) * .25)))
tex("city3_2")(lambda c: (sandy(c, (150, 74, 34), 1.2), c.height.__isub__(np.clip(c.noise(1.8) - 1.6, 0, 1) * 1.6)))
tex("fribtrim01", 64, 16)(lambda c: (sandy(c, (186, 126, 80)), ledges(c, [(0, 2, 1.8), (10, 6, 1.5)]), pit(c, -8, 3, 80, 2)))


@tex("rome13", 128, 128)
def _(c):  # stucco, green in the hollows
    sandy(c)
    c.height += c.noise(3) * .4 + c.noise(1.4) * .12
    c.fill((96, 88, 36), c.grain("ground1_6"), np.clip(c.noise(18) * .6 - .2, 0, .6))


@tex("egypt04", 128, 128)
def _(c):  # a wall of signs between two borders
    sandy(c)
    ledges(c, [(0, 2, 1.8), (13, 2.5, 1.8), (121, 7, 1.6)])
    glyphs(c, 0, 2, 12, 1, 128 / 12, 3)
    glyphs(c, 0, 17, 6, 5, 128 / 6, 4)


@tex("maya1_4")
def _(c):  # instead of the skull: our sun on a round shield
    sandy(c)
    ledges(c, [(0, 2, 1.0), (62, 2, 1.0)])
    dx, dy = c.x - 32, c.y - 32
    r, a = np.hypot(dx, dy), np.arctan2(dy, dx)
    c.height += np.clip((23 - r) / 1.5, 0, 1) * 1.6 - np.exp(-((r - 19.5) / .7) ** 2) * 1.4
    ray = np.clip((r - 9.5) / 1.2, 0, 1) * np.clip((17.5 - r) / 1.2, 0, 1) * np.clip((np.cos(a * 12) - .1) * 3, 0, 1)
    dome = np.sqrt(np.clip(1 - (r / 8) ** 2, 0, 1))
    c.height += ray * 1.5 + dome * 3
    c.fill((200, 110, 46), c.grain("metal2_2"), np.maximum(ray, np.clip((8 - r) * c.k / 2, 0, 1)))


# rusted sheets
NIGHT, OLD = (92, 76, 60), (120, 82, 48)
tex("mt_pv_m16b", 128, 128)(lambda c: speckle(c, (104, 70, 42), (74, 82, 84), 9))
tex("mt_mf_v2a", 128, 128)(lambda c: speckle(c, (92, 68, 54), (70, 74, 66), 7))
tex("klabx0", 128, 128)(lambda c: speckle(c, (112, 98, 80), (82, 94, 102), 10))
tex("j_metpan06")(lambda c: speckle(c, (96, 72, 54), (78, 74, 70), 8))
tex("metal8_1")(lambda c: speckle(c, (96, 86, 78), (80, 90, 124), 1.5))
tex("bmetal1_1")(lambda c: (speckle(c, (150, 84, 92), (120, 92, 72), 6)))
tex("mt_pv_m16f")(lambda c: (speckle(c, (104, 70, 42), (74, 82, 84), 9), studs(c, [(x, y) for x in (4, 60) for y in (3, 14.5, 26, 38, 49.5, 61)], 2.2, (92, 66, 46))))
tex("tech10_1")(lambda c: (speckle(c, (146, 108, 56), (120, 96, 60), 7), studs(c, [(x, y) for x in (6.5, 57.5) for y in (10, 21, 32, 43, 54)], 2.4, (130, 98, 58))))


@tex("klabx1", 128, 128)
def _(c):  # four sheets with their corners cut, over the same iron
    speckle(c, (112, 98, 80), (82, 94, 102), 10)
    for x in (0, 64):
        for y in (0, 64):
            d = np.minimum(c.rect(x, y, 64, 64), 88 - (np.abs(c.wrap(c.x - x - 32, 128)) + np.abs(c.wrap(c.y - y - 32, 128))) * 1.55)
            c.height -= np.exp(-((d - .3) / .55) ** 2) * 1.6
            c.color *= (1 - .55 * np.exp(-((d - .3) / .6) ** 2))[..., None]


@tex("dr05_1", 64, 128)
def _(c):
    speckle(c, (140, 104, 68), (112, 100, 78), 8)
    c.height += np.clip((2.5 - c.rect(0, 0, 64, 128)) / .6, 0, 1) * .9 - np.clip(c.noise(1.3) - 1.9, 0, 1) * 2


@tex("o_metal2_47", 64, 128)
def _(c):  # a hatch with a warning stripe
    speckle(c, (124, 92, 58), (100, 88, 66), 8)
    c.height += np.clip((2 - c.rect(0, 0, 64, 128)) / .5, 0, 1) * 1.0
    stripe = np.clip(c.rect(3, 80, 58, 16) * c.k / 2, 0, 1) * np.clip(np.sin((c.x + c.y) * 2 * np.pi / 24) * 8, 0, 1)
    c.fill((236, 186, 112), None, stripe)
    studs(c, [(x, y) for x in (8, 56) for y in (8, 120)], 2.4, (112, 88, 62))


@tex("tech13_2", 128, 128)
def _(c):  # a post that narrows to its foot, between two dark sheets
    c.fill((96, 72, 44), c.grain("metal2_2", 2))
    edge = np.minimum(64 - np.abs(c.x - 64) - 4 - np.clip(c.y - 18, 0, 90) * .32, 99)
    on = np.clip(edge * c.k / 2, 0, 1) * (c.y < 118) + (c.y >= 118) + (c.y < 18) * (c.y < 118)
    on = np.clip(on, 0, 1)
    c.height += c.blur(on, .4) * 2.4
    c.fill((146, 108, 60), c.grain("metal2_2"), on)
    studs(c, [(64 + s * (52 - (y - 18) * .32), y) for s in (-1, 1) for y in range(28, 117, 11)], 1.9, (128, 98, 60))


# blackened concrete
COAL = (138, 132, 132)
tex("conc_c01_blk", 128, 128)(lambda c: concrete(c, COAL, .25, .15))
tex("conc_c01_blu", 128, 128)(lambda c: concrete(c, (122, 132, 160), .25, .15))
tex("conc_f02_blk", 128, 128)(lambda c: masonry(c, uneven(c, 14, 13), COAL, "city5_3", gap=.5, bevel=.4, rough=.3, pits=.2, tint=.08, mortar=.5, amount=.6))
tex("conc_w07_blk", 128, 128)(lambda c: masonry(c, uneven(c, 8, 17), COAL, "city5_3", gap=.5, bevel=.4, rough=.35, pits=.2, tint=.07, mortar=.5, amount=.6))
tex("stone_pink_c2", 128, 128)(lambda c: (concrete(c, (176, 100, 124), .15, .15), c.fill((206, 140, 160), None, np.clip(c.noise(12) * .35 - .1, 0, .4))))


def courses(c, tone):  # courses and borders cut in stone
    masonry(c, [(16 * i, y, 16, h) for y, h in ((0, 12), (14, 17), (31, 17), (72, 18)) for i in range(8)] + [(32 * i, 98, 32, 30) for i in range(4)] + [(-8, 48, 144, 24), (-8, 90, 144, 8)], tone, "city5_3", gap=.7, bevel=.6, rough=.15, pits=.2, tint=.07, mortar=.6, amount=.6)
    teethrow(c, 58, 4, 32, 1.6)
    ledges(c, [(50, 3, .8), (66, 3, .8), (91, 2, .7)])
    for i in range(4):
        r = np.hypot(c.x - 16 - 32 * i, c.y - 113)
        c.height -= np.exp(-((r - 10) / .6) ** 2) + np.exp(-((r - 5) / .6) ** 2)


tex("stone_pink_t1", 128, 128)(lambda c: courses(c, (176, 100, 124)))


# sheets of machinery, in four colours
TECH = {"blk1": (140, 134, 130), "brwn1": (170, 130, 100), "prpl1": (176, 130, 148), "blu1": (122, 122, 158)}


def machined(c, tone):
    c.fill([v * .45 for v in tone], c.grain("metal2_2"))
    y = 0
    for j, h in enumerate((9, 6, 12, 7, 9, 5, 11, 8, 6, 10, 7, 12, 6, 9, 11)):
        x = -float(c.rng.random() * 14)
        first = x
        while x < first + 128 - 3:
            w = min((3, 5, 8, 12, 18, 26)[c.rng.integers(6)], first + 128 - x)
            on = plate(c, x + .2, y + .2, w - .4, h - .4, .5 + 1.1 * c.rng.random(), .5, .3)
            t = 1 + (c.rng.random() - .5) * .3
            c.fill([v * t for v in tone], c.grain("metal1_6", 1, 0, .8), on)
            if w >= 12 and c.rng.random() < .25:
                teethrow(c, y + 2, h - 4, int(w // 2.5), 1.0, x + 1, x + w - 1)
            x += w
        y += h


for _n, _t in TECH.items():
    tex("techwall2_" + _n, 128, 128)(lambda c, t=_t: machined(c, t))


def buttressed(c, tone):  # two rows of tapering louvres, a lattice, then posts
    c.fill([v * .5 for v in tone], c.grain("metal2_2"))
    beam = lambda x, y, w, h, up=1.6: c.fill(tone, c.grain("metal1_6", 1, 0, .8), plate(c, x, y, w, h, up, .6, .4))
    for y in (0, 30, 60, 78, 94):
        beam(-8, y, 144, 3)
    for i in range(4):
        mid = 32 * i + 16
        beam(32 * i - 1.5, 0, 3, 128)
        for y0, y1 in ((3, 30), (33, 60)):
            half_ = 11 - (np.clip(c.y - y0, 0, 27) / 27) * 5
            d = np.minimum(half_ - np.abs(c.x - mid), np.minimum(c.y - y0 - 3, y1 - 3 - c.y))
            c.height -= np.clip(d / .8, 0, 1) * 1.8 - np.exp(-((d + .8) / .8) ** 2) * 1.2
            on = np.clip(d * c.k / 2, 0, 1)
            c.fill((70, 52, 40), None, on * .8)
            c.height += on * np.clip(np.sin(c.y * 2 * np.pi / 3), 0, 1) * .9
        beam(mid - 1.2, 60, 2.4, 36)
        for s in (-8, 8):
            beam(mid + s - .8, 63, 1.6, 31, 1.0)
        beam(mid - 9, 100, 18, 24, 1.2)
        teethrow(c, 104, 5, 6, 1.2, mid - 8, mid + 8)
    c.rivets([(32 * i, y) for i in range(4) for y in (31.5, 61.5, 95.5)], 1.6)


tex("techwall1_blk1", 128, 128)(lambda c: buttressed(c, TECH["blk1"]))
tex("techwall1_prpl1", 128, 128)(lambda c: buttressed(c, TECH["prpl1"]))


def octagons(c, tone):  # plates with cut corners between double seams
    c.fill(tone, c.grain("metal1_6", 1, 0, .8))
    c.height += c.noise(6) * .1
    for x in (0, 64):
        for y in (0, 64):
            dx, dy = np.abs(c.wrap(c.x - x - 32, 128)), np.abs(c.wrap(c.y - y - 32, 128))
            for size, deep in ((31, 1.0), (28.5, .7)):
                d = np.minimum(size - np.maximum(dx, dy), (size * 1.62 - dx - dy) * .7)
                c.height -= np.exp(-(d / .4) ** 2) * deep
                c.color *= (1 - .4 * np.exp(-(d / .5) ** 2))[..., None]
            for k in range(3):
                c.height -= np.exp(-((c.wrap(c.y - y - 14 - 18 * k, 128)) / .35) ** 2) * (dx < 28) * .6
    c.rivets([(x, y) for x in (0, 64) for y in (0, 64)], 3.0)


tex("techpnl_blk1", 128, 128)(lambda c: octagons(c, TECH["blk1"]))
tex("techpnl_blu1x", 128, 128)(lambda c: octagons(c, TECH["blu1"]))


@tex("techwallblk_4_2", 128, 128)
def _(c):  # two wide sheets, a duct along the joint
    c.fill(TECH["blk1"], c.grain("metal1_6", 1, 0, .8))
    for x, y0, y1 in ((32, 0, 61), (96, 0, 61), (0, 67, 128), (64, 67, 128)):
        c.height -= np.exp(-(c.wrap(c.x - x, 128) / .4) ** 2) * (c.y > y0) * (c.y < y1) * 1.2
    pit(c, -8, 61, 144, 6)
    for i in range(8):
        c.fill((112, 88, 68), c.grain("metal2_2"), plate(c, 16 * i + 1, 62, 14 if i % 2 else 9, 4, 1.8, .5))
    c.fill((150, 96, 60), None, np.clip(c.noise(5, 3) * .3 - .15, 0, .3))


@tex("twall3sm_grey1", 128, 128)
def _(c):  # pale panels around a dark channel; one small red lamp in the middle
    c.fill((156, 150, 150), c.grain("city5_3", 1, 0, .3))
    for x in (0, 72):
        for y in (0, 64):
            d = c.rect(x + 1, y + 1, 54, 62, 1)
            c.height += np.clip(d / .7, 0, 1) * 1.0
            e = np.minimum(c.rect(x + 7, y + 8, 42, 48), 40 - (np.abs(c.x - x - 28) + np.abs(c.y - y - 32)))
            c.height -= np.exp(-(e / .5) ** 2) * .9
    c.fill((78, 72, 78), c.grain("metal2_2"), np.clip(c.rect(56.5, -8, 15, 144) * c.k / 2, 0, 1))
    for i in range(16):
        plate(c, 58, 8 * i + 1, 12, 6, 1.0, .5)
    cover(c, 58, 57, 12, 14)
    c.fill((96, 90, 94), c.grain("metal2_2"), plate(c, 58, 57, 12, 14, 1.6, .6))
    d = np.hypot(c.x - 64, c.y - 64)
    c.fill((225, 40, 34), None, np.clip((2.4 - d) * c.k / 2, 0, 1))
    c.height += np.sqrt(np.clip(1 - (d / 2.6) ** 2, 0, 1)) * 1.6


def trims(c, tone):  # borders one over the other, cut from this sheet by the map
    c.fill([v * .55 for v in tone], c.grain("metal2_2"))
    beam = lambda y, h, up=1.4: c.fill(tone, c.grain("metal1_6", 1, 0, .8), plate(c, -8, y, 144, h, up, min(.7, h / 3), .3))
    for y, h in ((0, 5), (6, 3), (10, 5), (18, 3), (22, 8), (32, 2), (46, 2), (49, 5), (63, 2), (66, 6), (81, 2), (84, 3), (88, 5), (95, 3), (108, 2), (111, 14), (126, 2)):
        beam(y, h)
    teethrow(c, 12, 1.6, 16, 5)
    c.fill((74, 72, 72), c.grain("metal2_2"), plate(c, -8, 24, 144, 3.4, 1.2, .8))
    teethrow(c, 35, 9, 42, 1.4)
    for i in range(10):
        c.fill(tone, c.grain("metal2_2"), plate(c, 12.8 * i + 1, 55.5, 10.8, 6.6, 1.4, 1.0, 2.5))
    for i in range(4):
        c.fill((84, 80, 78), c.grain("metal2_2"), plate(c, 32 * i + 9, 73, 14, 7, 1.4, .6))
        teethrow(c, 74, 5, 4, 1.4, 32 * i + 10, 32 * i + 22)
        pit(c, 32 * i + 8, 114, 16, 7)
        c.fill((120, 104, 92), c.grain("metal2_2"), plate(c, 32 * i + 10, 115, 12, 5, 1.6, .6))
    teethrow(c, 99, 8, 26, 2.2)


tex("techtrim3_brwn1", 128, 128)(lambda c: trims(c, TECH["brwn1"]))
tex("techtrim3_prpl1", 128, 128)(lambda c: trims(c, TECH["prpl1"]))


def meshed(c, tone, n, marks=True):  # square plates of fine mesh
    s = 128 / n
    c.fill(tone, c.grain("metal1_6", 1, 0, .6))
    c.height += np.sin(c.x * 2 * np.pi / 2) * np.sin(c.y * 2 * np.pi / 2) * .3
    d = np.minimum(np.abs(c.wrap(c.x, s)), np.abs(c.wrap(c.y, s)))
    c.height -= np.exp(-(d / .5) ** 2) * 1.6
    c.color *= (1 - .6 * np.exp(-(d / .6) ** 2))[..., None]
    if marks:
        c.rivets([(s * i, s * j) for i in range(n) for j in range(n)], 1.5)


tex("techflr2_prpl1", 128, 128)(lambda c: meshed(c, TECH["prpl1"], 8))
tex("techflr5_blk1b", 128, 128)(lambda c: meshed(c, (112, 104, 94), 4))


@tex("metb_floor1a2xc", 128, 128)
def _(c):  # a tread of short bars, turn about
    speckle(c, (116, 100, 84), (92, 88, 84), 10)
    i, j = np.floor(c.x / 4), np.floor(c.y / 4)
    u, v = c.x % 4 - 2, c.y % 4 - 2
    a, b = (u + v) * .707, (u - v) * .707
    a, b = np.where((i + j) % 2 > 0, a, b), np.where((i + j) % 2 > 0, b, a)
    c.height += np.clip(1 - np.hypot(a / 2.1, b / .62), 0, 1) * 1.1


@tex("o_floor7")
def _(c):  # four grates
    speckle(c, (110, 92, 82), (84, 84, 96), 6)
    for x in (2, 34):
        for y in (2, 34):
            cover(c, x, y, 28, 28)
            pit(c, x, y, 28, 28)
            for k in range(7):
                c.fill((104, 92, 90), c.grain("metal2_2"), plate(c, x + 1, y + 1.4 + 3.8 * k, 26, 2, 2.0, .7))


@tex("gf5hzdc8", 128, 128)
def _(c):  # a grate with a cross of iron
    c.fill((14, 14, 12), None)
    for k in range(32):
        c.fill((104, 90, 66), c.grain("metal2_2"), plate(c, -8, 4 * k + 1, 144, 1.8, 1.6, .7))
    for k in range(16):
        c.fill((92, 84, 66), c.grain("metal2_2"), plate(c, 8 * k + 3, -8, 2, 144, 2.0, .7))
    for x, y, w, h in ((60, -8, 8, 144), (-8, 60, 144, 8), (-4, -8, 8, 144), (-8, -4, 144, 8)):
        cover(c, x, y, w, h)
        c.fill((122, 104, 68), c.grain("metal2_2"), plate(c, x, y, w, h, 3.4, .8))
    studs(c, [(x, y) for x in (0, 64) for y in range(16, 128, 16) if y != 64] + [(y, x) for x in (0, 64) for y in range(16, 128, 16) if y != 64], 1.8, (112, 98, 72))


@tex("cr8_trim64y")
def _(c):  # iron between two notched rails
    speckle(c, (128, 92, 58), (96, 84, 60), 7)
    for y in (0, 49):
        c.fill((104, 72, 60), c.grain("metal2_2"), plate(c, -8, y + .4, 80, 14.2, 1.8, .8))
        teethrow(c, y + 3.5, 8, 8, 3)


@tex("b_rc_v16b", 128, 128)
def _(c):  # a chequer of dark marble
    masonry(c, bond(4, 4, 128, 128, 0), (112, 88, 70), "city5_3", gap=.5, bevel=.4, rough=.05, pits=.08, tint=.05, mortar=.3, amount=.6)
    dark = np.where((np.floor(c.x / 32) + np.floor(c.y / 32)) % 2 > 0, .55, 1)
    vein = np.exp(-(c.noise(9) / .07) ** 2) * .3
    c.color *= (dark * (1 + vein))[..., None]


tex("wd_sy_m3", 128, 256)(lambda c: wood(c, [0, 16, 33, 48, 63, 80, 96, 111], (112, 100, 70), gap=1.0, tint=.2, joints=((0, 40), (2, 170), (3, 90), (5, 210), (6, 60), (7, 130))))


@tex("wd_sr_va2", 128, 128)
def _(c):  # boards between two beams
    wood(c, [8 * i for i in range(16)], (126, 94, 66), gap=.8, tint=.16)
    for y in (-1, 121):
        cover(c, -8, y, 144, 8)
        c.fill((112, 84, 60), c.grain("wood1_1", 1, 1) if (c.src / "wood1_1.jpg").exists() else c.grain("metal2_2"), plate(c, -8, y, 144, 8, 2.6, 1.0))


def boxed(c, cross):  # a crate of boards in an iron frame
    wood(c, [8 * i for i in range(8)], (150, 112, 76), gap=.8, tint=.16)
    iron = (110, 110, 116)
    if cross:
        for s in (-1, 1):
            d = 2.6 - np.abs((c.x - 32) + s * (c.y - 32)) * .707
            on = np.clip(d * c.k / 2, 0, 1)
            c.height = c.height * (1 - on) + np.clip(d / .8, 0, 1) * 2.4 * on
            c.fill(iron, c.grain("metal2_2"), on)
    else:
        cover(c, -8, 29, 80, 6)
        c.fill(iron, c.grain("metal2_2"), plate(c, -8, 29, 80, 6, 2.4, .8))
    d = 4.5 - np.minimum(np.minimum(c.x, 64 - c.x), np.minimum(c.y, 64 - c.y))
    on = np.clip(d * c.k / 2, 0, 1)
    c.height = c.height * (1 - on) + np.clip(d / .8, 0, 1) * 3 * on
    c.fill(iron, c.grain("metal2_2"), on)


tex("box_sr_m5")(lambda c: boxed(c, True))
tex("box_sr_m6")(lambda c: boxed(c, False))


# pocket, debello, q3dm6qw, genocide, dad2, hate, a2
BONE, SLAG = (176, 166, 160), (150, 96, 56)
tex("conc_c01_gry2", 128, 128)(lambda c: concrete(c, BONE, .25, .2))
tex("conc_c01_gry3", 128, 128)(lambda c: concrete(c, (142, 135, 133), .25, .2))
tex("conc_c01_blk1", 128, 128)(lambda c: concrete(c, (118, 114, 114), .25, .2))
tex("conc_c01_drk", 128, 128)(lambda c: concrete(c, (86, 80, 88), .15, .15))
tex("conc_t02_gry2", 128, 128)(lambda c: (concrete(c, BONE, .2, .2), ledges(c, [(0, 2, .7), (3, 1.4, .5), (12, 1.2, .5), (24, .8, .4), (48, .8, .4), (70, .8, .4), (102, .8, .4), (119, 1.2, .5), (124, 3, .7)])))
tex("techwall3_grey2", 128, 128)(lambda c: (octagons(c, (186, 180, 178)), c.fill((150, 96, 62), None, np.clip(c.noise(4, 3) * .3 - .2, 0, .35))))
tex("techflr2_blk1", 128, 128)(lambda c: meshed(c, (104, 98, 100), 8))
tex("techflr3_blk1", 128, 128)(lambda c: meshed(c, (108, 102, 102), 8, False))
tex("ind_dp01_blk1", 128, 128)(lambda c: meshed(c, (106, 96, 92), 1, False))
tex("techtrim1_red1", 128, 128)(lambda c: machined(c, (176, 92, 72)))
tex("techtrim1_rst2", 128, 128)(lambda c: machined(c, (128, 106, 102)))
tex("metal_iron3_t2", 128, 128)(lambda c: (speckle(c, (118, 104, 106), (96, 80, 78), 10), ledges(c, [(0, 1.6, .6), (3, 1.2, .5), (7, 5, .6), (13, 9, .6), (23, 8, .6), (32, 7, .6), (40, 14, .6), (55, 17, .6), (73, 14, .6), (88, 15, .6), (104, 14, .6), (119, 1.4, .5), (122, 5, .6)])))


@tex("conc_t01_gry3", 128, 128)
def _(c):  # courses of pillars, teeth and ledges
    concrete(c, (150, 140, 136), .2, .2)
    ledges(c, [(27, 5, 1.0), (52, 3, .8), (60, 3, .8), (68, 2, .7), (74, 4, 1.0), (80, 3, .8), (113, 3, .9), (118, 10, .5)])
    teethrow(c, 4, 22, 8, 8)
    teethrow(c, 33, 4, 16, 6)
    teethrow(c, 41, 4, 16, 5.6)
    teethrow(c, 48, 3.4, 24, 3)
    teethrow(c, 56, 3, 32, 2.6)
    teethrow(c, 64, 3, 42, 2)
    teethrow(c, 86, 8, 4, 22)
    teethrow(c, 97, 14, 16, 5)


@tex("conc_t08_gry2", 128, 128)
def _(c):  # a wall with two grooves and a row of paired openings
    concrete(c, BONE, .25, .25)
    for y in (34, 55, 98, 124):
        pit(c, -8, y, 144, 1.6 if y > 60 else 4)
    c.fill((120, 110, 104), c.grain("city5_3"), np.clip(c.rect(-8, 34, 144, 4) * c.k / 2, 0, 1) + np.clip(c.rect(-8, 55, 144, 4) * c.k / 2, 0, 1))
    for i in range(4):
        for y in (68, 80):
            pit(c, 32 * i + 5, y, 22, 9)
            c.fill((104, 94, 88), c.grain("city5_3"), np.clip(c.rect(32 * i + 5, y + 3, 22, 6) * c.k / 6, 0, 1))


@tex("ind_t01_blk1", 128, 128)
def _(c):  # rows of framed sheets over plain rails
    c.fill((66, 56, 54), c.grain("metal2_2"))
    tone = (124, 104, 98)
    for y, h, n in ((0, 15, 8), (16, 6, 8), (32, 14, 4), (48, 7, 4)):
        for i in range(n):
            c.fill(tone, c.grain("metal1_6", 1, 0, .8), plate(c, 128 / n * i + .6, y + .6, 128 / n - 1.2, h - 1.2, 1.1, .6))
    for y, h in ((24, 3), (28, 3), (57, 5), (63, 8), (73, 5), (80, 7), (89, 4), (95, 13), (110, 4)):
        c.fill(tone, c.grain("metal1_6", 1, 0, .8), plate(c, -8, y, 144, h, 1.2, .6))
    holes(c, 0, 116, 32, 2, 4, 2)


@tex("#lava2b")
def _(c):  # lightning under deep blue
    d, which = c.cells(4, 4, 1.0, .5, 1.6)
    d = d + .35 + c.noise(5) * .3
    vein = np.exp(-(np.maximum(d, 0) / .5) ** 2)
    c.fill((44, 44, 122), np.clip(1 + .3 * c.noise(5), .3, 2))
    c.fill((120, 124, 235), None, np.exp(-(np.maximum(d, 0) / 1.6) ** 2) * .7)
    c.fill((246, 246, 255), None, np.clip(vein * 1.3, 0, 1))


for _n in ("#slime", "#slime1"):
    tex(_n)(lambda c: water(c, (40, 72, 46), 1.2))

# debello and a2
tex("rome02")(lambda c: masonry(c, [(-31, 0, 64, 32), (-63, 32, 128, 32)], SAND, "city5_3", gap=2, bevel=1.4, rough=.3, pits=.4, tint=.06, mortar=.4, amount=.6))
tex("rome19")(lambda c: (sandy(c, (178, 132, 90), 1.1), c.height.__iadd__(np.sin((c.x + c.y * 2) * 2 * np.pi / 16 + c.noise(9) * 1.6) * .4)))
tex("floor3_3")(lambda c: (sandy(c, (186, 156, 134), 1.0), c.fill((128, 124, 122), c.grain("city5_3"), np.clip(c.noise(9, .6) * .5, 0, .8))))
tex("metal8_8")(lambda c: speckle(c, (132, 88, 48), (120, 64, 44), 5))


@tex("cliff1", 128, 128)
def _(c):  # rock split in tall splinters
    d, which = c.cells(20, 6, 1.0, .5, 1.0)
    up = np.clip(d / 1.6, 0, 1)
    c.height += up * (1.6 + (c.each(which, 1) - 1) * 2.0) + c.noise(.8, 9, 1.1) * .3 + c.noise(4, 3) * .4
    c.fill((156, 110, 60), c.grain("ground1_5", 1, 0, .5) * c.each(which, .3) * (.4 + .6 * up))


@tex("rome08")
def _(c):  # two rows of our fans under a beaded rail
    sandy(c, (186, 130, 82))
    for y in (0, 32):
        ledges(c, [(y, 4, 1.4), (y + 27, 3, 1.6)])
        c.rivets([(8 * i + 4, y + 2) for i in range(8)], 1.5)
        for i in range(2):
            dx, dy = c.wrap(c.x - 32 * i - 16, 64), c.y - y - 26
            r, a = np.hypot(dx, dy), np.arctan2(-dy, dx)
            on = np.clip((14 - r) / 1.2, 0, 1) * (dy < 0) * (c.y > y + 5)
            c.height += on * (1.2 + np.abs(np.sin(a * 5)) * 1.3)
            c.height -= np.exp(-((r - 14.6) / .6) ** 2) * (dy < 0) * (c.y > y + 5) * 1.2
        c.rivets([(32 * i, y + 13) for i in range(2)], 3.2)


@tex("rome10", 128, 128)
def _(c):  # a fluted column, chipped
    sandy(c, (178, 122, 74))
    flute = np.sqrt(np.clip(1 - ((c.x % 8 - 4) / 3.4) ** 2, 0, 1))
    chip = np.clip(c.noise(7) - 1.1, 0, 1)
    c.height += flute * 2.2 * (1 - chip) - np.exp(-(c.wrap(c.y - 64, 128) / .7) ** 2) * 1.8
    c.color *= (.4 + .6 * np.maximum(flute, chip))[..., None]


@tex("egypt20")
def _(c):  # dark matting
    sandy(c, (124, 92, 56), .8)
    c.height += np.sin((c.x + c.y) * 2 * np.pi / 4) * np.sin((c.x - c.y) * 2 * np.pi / 8) * .6


@tex("grass1_2")
def _(c):  # grass over damp stones
    leaves(c, 700, ((104, 122, 40), (70, 92, 34), (88, 84, 60)), 5.0)


@tex("adoor10_4", 128, 128)
def _(c):  # a door of two leaves, with bolts in square wells
    speckle(c, (124, 90, 54), (96, 78, 52), 8)
    for x in (0, 64):
        for i in range(3):
            for j in range(8):
                pit(c, x + 9 + 17 * i, 7 + 14 * j, 11, 10)
                c.fill((104, 78, 50), c.grain("metal2_2"), np.clip(c.rect(x + 10 + 17 * i, 8.5 + 14 * j, 9, 8) * c.k / 2, 0, 1))
                c.rivets([(x + 14.5 + 17 * i, 12 + 14 * j)], 2.2, (160, 124, 92))
    pit(c, 63.2, -8, 1.6, 144)


# q3dm6qw
tex("lrgblkflr3", 128, 128)(lambda c: masonry(c, [(-64, 0, 128, 64), (64, 0, 64, 64), (-28, 64, 62, 64), (34, 64, 66, 64)], (158, 120, 88), "city5_3", gap=2, bevel=1.6, rough=.6, pits=1.3, tint=.08, mortar=.3))
tex("xstu7top", 128, 128)(lambda c: (speckle(c, (156, 124, 96), (112, 110, 104), 12), c.height.__iadd__(c.noise(2.4) * .3)))
tex("pit_rust21", 128, 128)(lambda c: (speckle(c, (150, 100, 58), (108, 106, 80), 8), c.fill((178, 70, 36), None, np.clip(c.noise(26) * .4 - .1, 0, .5)), c.height.__isub__(np.clip(c.noise(1.2) - 1.7, 0, 1) * 1.6)))
tex("e3u1palmet3_2", 128, 128)(lambda c: (speckle(c, (156, 116, 66), (110, 108, 104), 6), c.height.__iadd__(np.clip((3 - c.rect(0, 0, 128, 128)) / .6, 0, 1) * 1.0)))
tex("metal1_2")(lambda c: speckle(c, (120, 88, 56), (92, 72, 56), 4))
tex("ogro19a", 128, 128)(lambda c: (rocks(c, 22, 22, (138, 106, 60), "ground1_5", gap=.0, bevel=2, warp=2, jitter=1.0, tint=.2, mortar=.5), c.fill((104, 108, 96), c.grain("city5_3"), np.clip(c.noise(7) * .4 - .1, 0, .5))))


@tex("met7", 128, 128)
def _(c):  # two sheets, brushed downwards
    c.fill((150, 124, 108), c.grain("metal2_2", 1, 0, .6) * (1 + .22 * c.noise(.6, 24, 1.0)))
    c.fill((112, 112, 164), None, np.clip(c.noise(1.2, 20) * .35, 0, .5))
    for y in (0, 64):
        c.height -= np.exp(-(c.wrap(c.y - y, 128) / .7) ** 2) * 2


@tex("crypto5", 128, 128)
def _(c):  # two bays of long recesses between toothed plates
    speckle(c, (110, 74, 48), (92, 72, 52), 9)
    for x in (0, 64):
        for y in (18, 39, 60, 81, 102):
            cover(c, x + 12, y, 40, 10)
            pit(c, x + 14, y + 1, 36, 8)
            c.fill((84, 58, 40), c.grain("metal2_2"), np.clip(c.rect(x + 15, y + 3, 34, 6) * c.k / 4, 0, 1))
        for k in range(4):
            for y in (0, 118):
                pit(c, x + 4 + 15 * k, y, 9, 10)
        pit(c, x - 1.4, -8, 2.8, 144)
    studs(c, [(x, y) for x in (6, 58, 70, 122) for y in (50, 64, 78)], 1.5, (120, 88, 62))


@tex("bot_wall")
def _(c):  # concrete over rust, a bright edge between them
    concrete(c, (146, 146, 146), .2, .3)
    rust = np.clip((c.y - 35) * c.k / 2, 0, 1)
    c.fill((156, 82, 40), c.grain("metal2_2") * (1 + .2 * c.noise(2, 3)), rust)
    c.fill((214, 142, 104), c.grain("metal1_6"), plate(c, -8, 33.4, 80, 2.4, 1.4, .6))


@tex("b_sr_c21", 32, 128)
def _(c):  # a chain of links in a channel
    speckle(c, (110, 80, 58), (88, 66, 52), 7)
    pit(c, 7, -8, 18, 144)
    for i in range(16):
        c.fill((110, 82, 62), c.grain("metal2_2"), plate(c, 9, 8 * i + .8, 14, 6.4, 2.4, 1.0))


# genocide: iron and dark brick; the skulls of the frieze become valves
tex("iron01_e", 128, 128)(lambda c: (speckle(c, (162, 112, 104), (124, 96, 82), 10), c.height.__isub__(np.clip(c.noise(1.8) - 1.2, 0, 1) * 1.6)))
tex("stbrk10", 128, 128)(lambda c: (masonry(c, bond(21, 7, 128, 128), (150, 112, 108), "city2_8", gap=.7, bevel=.5, rough=.35, tint=.26, mortar=.7, amount=.8), c.fill((104, 106, 126), c.grain("city5_3"), np.clip(c.noise(16) * .4, 0, .5))))
tex("blocks17", 128, 128)(lambda c: masonry(c, [(-19, 0, 73, 28), (54, 0, 55, 28), (-10, 28, 56, 17), (46, 28, 42, 30), (88, 28, 30, 30), (-12, 45, 48, 43), (36, 45, 10, 13), (36, 58, 49, 30), (85, 60, 31, 56), (-12, 88, 68, 30), (56, 88, 29, 28), (-12, 118, 97, 10), (85, 116, 31, 12)], (170, 140, 132), "city5_3", gap=.8, bevel=.6, rough=.5, pits=.5, tint=.1, mortar=1.25, amount=.8))
tex("blocks18c", 128, 128)(lambda c: (masonry(c, [(0, 0, 60, 18), (60, 0, 68, 18), (0, 18, 40, 28), (40, 18, 88, 28), (0, 46, 36, 42), (36, 46, 48, 42), (84, 46, 44, 42), (0, 88, 78, 24), (78, 88, 50, 24), (0, 112, 128, 16)], (150, 124, 114), "city5_3", gap=1.0, bevel=.7, rough=.4, pits=.4, tint=.12, mortar=.4, amount=.8), c.fill((130, 70, 52), None, np.clip(c.noise(5, 5) * .4 - .1, 0, .5))))


@tex("iron01_c", 128, 128)
def _(c):  # iron above, a toothed beam, worn paint below
    speckle(c, (162, 112, 104), (124, 96, 82), 10)
    c.fill((146, 142, 140), c.grain("city5_3"), np.clip((c.y - 86 + c.noise(7) * 6) * c.k / 40, 0, .8) * (c.y > 84))
    pit(c, -8, 68, 144, 14)
    for i in range(4):
        half_ = 5 + np.clip(c.y - 60, 0, 22) * .28
        d = np.minimum(half_ - np.abs(c.wrap(c.x - 32 * i - 16, 128)), np.minimum(c.y - 60, 86 - c.y))
        c.height = np.maximum(c.height, np.clip(d / .8, -5, 1) * 2.4)
        c.fill((158, 146, 138), c.grain("metal1_6"), np.clip(d * c.k / 2, 0, 1))
    c.fill((186, 176, 168), c.grain("metal1_6"), plate(c, -8, 82, 144, 5, 2.4, .9))


def valves(c, y, n, r):  # a round eye in a copper collar, n times
    for i in range(n):
        x = 128 / n * (i + .5)
        d = np.hypot(c.wrap(c.x - x, 128), c.y - y)
        ring = np.clip(1 - np.abs(d - r * .72) / (r * .28), 0, 1)
        on = np.clip((r - d) * c.k / 2, 0, 1)
        c.height = c.height * (1 - on) + on * (np.sqrt(ring) * r * .5 + .6)
        c.fill((198, 122, 76), c.grain("metal2_2"), on)
        c.fill((16, 13, 12), None, np.clip((r * .42 - d) * c.k / 2, 0, 1))


@tex("metbse8ab", 128, 128)
def _(c):  # brick above; copper, teeth and valves below
    masonry(c, [(x, y, w, h) for x, y, w, h in bond(6, 7, 128, 36)], (136, 108, 114), "city2_8", gap=.7, bevel=.5, rough=.3, tint=.2, mortar=.6, amount=.8)
    low = np.clip((c.y - 36) * c.k / 2, 0, 1)
    c.height *= 1 - low
    c.fill((62, 52, 48), c.grain("metal2_2"), low)
    c.fill((178, 98, 54), c.grain("metal2_2"), plate(c, -8, 36, 144, 18, 1.8, 1.0))
    for i in range(4):
        pit(c, 32 * i + 9, 39.5, 14, 11)
        c.fill((226, 186, 150), c.grain("metal1_6"), plate(c, 32 * i + 11, 41, 10, 8, 2.6, 1.4, 2.5))
    for i in range(8):
        c.fill((126, 112, 104), c.grain("metal1_6"), plate(c, 16 * i + 2, 60, 12, 20, 2.4, 1.4, 4))
    bars(c, -8, 85, 144, 8, 4, (134, 120, 112), True)
    valves(c, 111, 4, 13)


@tex("bsebrd09_g", 128, 64)
def _(c):  # copper valves between two chains
    c.fill((92, 72, 60), c.grain("metal2_2"))
    for y, h in ((0, 9), (52, 9)):
        c.fill((142, 118, 108), c.grain("metal1_6"), plate(c, -8, y, 144, h, 1.4, .8))
        teethrow(c, y + 3, 3, 32, 2)
    for i in range(8):
        c.fill((146, 100, 74), c.grain("metal2_2"), plate(c, 16 * i + 6, 11, 4, 39, 1.8, 1.0))
    valves(c, 30.5, 4, 12)


# dad2
def scorched(c, tone=(150, 80, 42)):
    c.fill(tone, c.grain("ground1_5", 1, 0, .5) * (1 + .14 * c.noise(1.2, rough=1.1)))
    c.fill((92, 48, 28), None, np.clip(c.noise(13) * .4, 0, .6))
    c.height += c.noise(1.0, rough=1.0) * .14 + c.noise(6) * .2


CHAR = (112, 108, 106)
tex("rm1", 128, 128)(lambda c: scorched(c))
tex("rx3", 128, 128)(lambda c: speckle(c, (138, 114, 94), (92, 96, 94), 13))
tex("g1", 128, 128)(lambda c: speckle(c, (100, 96, 94), (74, 76, 78), 12))
tex("g7", 128, 64)(lambda c: masonry(c, [(-28, 1, 63, 62), (35, 1, 65, 62)], CHAR, "city5_3", gap=1.4, bevel=1.4, rough=.4, pits=.5, tint=.06, mortar=.3))
tex("rg2", 128, 128)(lambda c: masonry(c, [(2 * x, 2 * y, 2 * w, 2 * h) for x, y, w, h in HERRING], (128, 118, 112), "city5_3", gap=1.8, bevel=1.4, rough=.35, pits=.5, tint=.14, mortar=.25))


@tex("rm1_1", 128, 128)
def _(c):  # the burnt wall with a dark rail and a dark foot
    scorched(c)
    for y, h in ((52, 5), (57, 7), (112, 8), (120, 9)):
        c.fill(CHAR, c.grain("metal2_2"), plate(c, -8, y, 144, h, 1.8, 1.0))


@tex("rm1_2", 128, 64)
def _(c):  # the burnt wall under a notched rail
    scorched(c)
    for y, h in ((0, 6), (58, 6)):
        c.fill(CHAR, c.grain("metal2_2"), plate(c, -8, y, 144, h, 1.6, .9))
    teethrow(c, 1.5, 3, 32, 1.6)


@tex("rm2", 128, 128)
def _(c):  # a seam of stones up the middle of the burnt wall
    scorched(c)
    for j in range(20):
        w = 20 + 9 * c.rng.random()
        x, y, h = 64 - w / 2, 6.4 * j, 6.4
        cover(c, x, y, w, h)
        c.fill(np.array(CHAR) * (.85 + .35 * c.rng.random()), c.grain("city5_3"), plate(c, x + .3, y + .3, w - .6, h - .6, 1.6, 1.0, 1))


# hate
tex("iktkfl09")(lambda c: (speckle(c, (114, 84, 60), (92, 70, 62), 6), c.height.__iadd__(np.sin(c.y * 2 * np.pi / 4) * .7 + np.sin(c.x * 2 * np.pi / 4) * .25)))
tex("ikgrnd1")(lambda c: (rocks(c, 7, 7, (116, 100, 44), "ground1_6", gap=1.2, bevel=3, warp=1.2, tint=.3), c.fill((92, 88, 100), c.grain("city5_3"), np.clip(c.noise(6) * .5 - .2, 0, .6))))


def notched(c, tone, rail, y):  # rails with slots along both ends of the wall
    speckle(c, tone, [v * .85 for v in tone], 9)
    for top in (0, 128 - y):
        c.fill(rail, c.grain("metal2_2"), plate(c, -8, top + .4, 144, y - .8, 1.8, 1.0))


@tex("ik_cwall06a", 128, 128)
def _(c):  # plaster brushed downwards
    notched(c, (166, 134, 108), (128, 112, 98), 22)
    mid = np.clip(c.rect(-8, 22, 144, 84) * c.k / 2, 0, 1)
    c.color *= (1 + .16 * c.noise(.7, 20, 1.0) * mid)[..., None]
    teethrow(c, 8, 10, 16, 4)
    teethrow(c, 110, 10, 16, 4)


@tex("iktpw05b", 128, 128)
def _(c):  # ribs in a sunk frame
    notched(c, (128, 94, 56), (128, 106, 62), 16)
    teethrow(c, 3, 10, 14, 5)
    teethrow(c, 115, 10, 14, 5)
    cover(c, 7, 24, 114, 80)
    on = np.clip(c.rect(7, 24, 114, 80, 1) * c.k / 2, 0, 1)
    c.height += on * (np.sin(c.y * 2 * np.pi / 4) * .8 - 1.4)
    c.color *= (1 + on * .16 * np.sin(c.y * 2 * np.pi / 4))[..., None]


@tex("q2grilles_a")
def _(c):  # four grates, each with two uprights
    speckle(c, (104, 92, 76), (82, 92, 92), 6)
    for x in (2, 34):
        for y in (2, 34):
            cover(c, x, y, 28, 28)
            pit(c, x, y, 28, 28)
            for k in range(7):
                c.fill((104, 90, 74), c.grain("metal2_2"), plate(c, x + .5, y + 1 + 4 * k, 27, 1.6, 1.8, .6))
            for k in (9, 18):
                c.fill((96, 90, 82), c.grain("metal2_2"), plate(c, x + k, y + .5, 1.8, 27, 2.2, .6))


# anwalk: one village of stone in five colours; the 512-pixel ones are drawn as 128 units
TAN, TAN2, BROWN2, SLATEBLUE, BRICKRED = (196, 158, 134), (204, 148, 116), (150, 112, 74), (112, 112, 160), (176, 104, 70)
for _n, _t in {"stone_tan_c2": TAN, "stone_tan2_c2": TAN2, "stone_blue2_c2": SLATEBLUE, "stone_red_c2": BRICKRED}.items():
    tex(_n, 128, 128)(lambda c, t=_t: (concrete(c, t, .1, .1), c.fill([v * 1.2 for v in t], None, np.clip(c.noise(10, .4) * .35 - .1, 0, .4))))


def cracked(c, tone):  # plaster broken into a few big plates
    concrete(c, tone, 0, .12)
    d, which = c.cells(5, 5, 1.0, .5, 1.4)
    line = np.exp(-(d / .3) ** 2) * np.clip(c.noise(14) * .6 + .7, 0, 1)
    c.height -= line * 1.1
    c.color *= ((1 - .55 * line) * c.each(which, .05))[..., None]


for _n, _t in {"stone_tan2_c1": TAN2, "stone_blue_c1": SLATEBLUE, "stone_blck_c3": (104, 108, 112), "stone_red_c3": (186, 112, 80), "stone_red_c1": BRICKRED, "stone_blue2_c3": SLATEBLUE}.items():
    tex(_n, 128, 128)(lambda c, t=_t: cracked(c, t))


def laid(c, tone, rows, wide, **more):
    masonry(c, uneven(c, rows, wide), tone, "city5_3", **{**dict(gap=.9, bevel=1.0, rough=.5, pits=.4, tint=.16, mortar=.4, amount=.7), **more})


tex("stone_tan_2", 128, 128)(lambda c: laid(c, TAN, 19, 9, gap=.7, bevel=.7))
tex("stone_brwn_1", 128, 128)(lambda c: (laid(c, (150, 120, 96), 14, 15), c.fill((116, 124, 136), c.grain("city5_3"), np.clip(c.noise(7) * .4 - .2, 0, .5))))
tex("stone_brwn_1_4", 128, 128)(lambda c: laid(c, (152, 120, 94), 6, 30, gap=1.0, bevel=1.0))
tex("stone_brwn2_1_3", 128, 128)(lambda c: laid(c, BROWN2, 8, 20, gap=2.2, bevel=2.0, rough=.9))
tex("stone_brwn2_3", 128, 128)(lambda c: laid(c, BROWN2, 24, 8, gap=.8, bevel=.8, tint=.24))
tex("stone_blue2_14", 128, 128)(lambda c: laid(c, SLATEBLUE, 26, 6, gap=.7, bevel=.7, tint=.2))
tex("stone_blue_5", 128, 128)(lambda c: masonry(c, bond(16, 16, 128, 128, 0), SLATEBLUE, "city5_3", gap=.6, bevel=.6, rough=.2, pits=.25, tint=.2, mortar=.4, amount=.7))
tex("stone_red_16", 128, 128)(lambda c: laid(c, BRICKRED, 40, 11, gap=.6, bevel=.9, rough=.5, tint=.24, mortar=.3))
tex("stone_brwn2_1_1", 128, 128)(lambda c: rocks(c, 15, 18, BROWN2, "city5_3", gap=.7, bevel=1.2, shift=.5, warp=.6, jitter=.6, tint=.2))
tex("cliff_brwn_4", 128, 128)(lambda c: rocks(c, 7, 7, (160, 124, 96), "city5_3", gap=.5, bevel=4, warp=.8, jitter=1.1, tint=.14, mortar=.25))
tex("stone_red_9", 128, 128)(lambda c: rocks(c, 14, 16, BRICKRED, "city5_3", gap=.5, bevel=.9, shift=.5, warp=.0, jitter=.12, tint=.12, mortar=.5, flat=.7))
tex("stone_tan2_9", 128, 128)(lambda c: rocks(c, 14, 16, TAN2, "city5_3", gap=1.2, bevel=1.4, shift=.5, warp=.0, jitter=.15, tint=.16, mortar=.35))
tex("stone_tan2_13", 128, 128)(lambda c: rocks(c, 26, 30, TAN2, "city5_3", gap=.7, bevel=.8, shift=.5, warp=.0, jitter=.1, tint=.16, mortar=.3))
for _n, _t in {"stone_tan2_t2": TAN2, "stone_blue2_t1": SLATEBLUE, "stone_brwn2_t1": BROWN2, "stone_brwn2_t2": BROWN2, "stone_tan2_t4": TAN2}.items():
    tex(_n, 128, 128)(lambda c, t=_t: courses(c, t))


@tex("roof_red2_1", 128, 128)
def _(c):  # clay tiles, each row over the one below
    u, v = np.abs(c.x % 8 - 4) / 4, c.y % 8
    which = (np.floor(c.x / 8) + 16 * np.floor(c.y / 8)).astype(np.int32)
    c.height += np.sqrt(np.clip(1 - u * u, 0, 1)) * 2.2 + v * .22
    c.fill((170, 88, 84), c.grain("city5_3", 1, 0, .6) * c.each(which, .22))
    c.color *= (np.clip(v / 1.6, .25, 1) * (.45 + .55 * np.clip((1 - u) * 4, 0, 1)))[..., None]


@tex("groundsm_brwn01", 128, 128)
def _(c):  # moss with bare earth showing through
    c.fill((122, 96, 70), c.grain("ground1_5"))
    moss = np.clip(c.noise(22) * 1.6 + 1.1 + c.noise(2) * .3, 0, 1)
    c.fill((132, 122, 36), np.clip(1 + .28 * c.noise(.8, rough=1.0) + .12 * c.noise(5), .3, 2), moss)
    c.height += moss * (.8 + .5 * c.noise(.9, rough=1.0)) + c.noise(1.5, rough=1.1) * .15


def grained(c, tone, dark):  # old wood, the grain lying across
    n = c.noise(16, .1, 1.2)
    rings = np.sin(c.y * 1.9 + n * 5) * .5 + np.sin(c.y * 4.7 + n * 8) * .3
    fibre = c.noise(12, .05, 1.0)
    crack = np.clip(c.noise(18, .08, 1.3) - 1.4, 0, 1)
    c.height += rings * .18 + fibre * .12 - crack * 1.2
    c.fill(tone, np.clip(1 + rings * .16 + fibre * .14, .3, 2))
    c.fill(dark, None, np.clip(crack * 1.4, 0, .85))


tex("woodc3_tbare01", 128, 128)(lambda c: grained(c, (196, 164, 142), (74, 52, 42)))
tex("woodc1_tred01", 128, 128)(lambda c: grained(c, (176, 78, 56), (56, 30, 26)))
tex("woodc3_pblue01", 128, 128)(lambda c: grained(c, (110, 116, 150), (40, 38, 52)))


@tex("woodc1_tbare02", 128, 128)
def _(c):  # rows of rough shingles
    edge = np.floor(c.y / 12.8 + .06 * c.noise(1.2, 8))
    v = c.y / 12.8 - edge
    c.height += c.noise(.6, 16, 1.0) * .5 + np.clip(v, 0, 1) * 1.6
    c.fill((140, 128, 124), np.clip(1 + .3 * c.noise(.8, 18, 1.0), .3, 2))
    c.fill((92, 106, 116), None, np.clip(c.noise(5, 3) * .4, 0, .6))
    c.color *= np.clip(v * 5 + .25, 0, 1)[..., None]


def panes(c, tone):  # little panes of glass laid around whirls
    x, y = c.x % 21.333 - 10.667, c.y % 21.333 - 10.667
    r, a = np.hypot(x, y), np.arctan2(y, x)
    turn = np.sin(r * 1.35 - a)
    d, which = c.cells(44, 44, .7, .5, 0)
    up = np.clip((d - .25) / .5, 0, 1) * np.clip((np.abs(turn) - .22) * 4, 0, 1)
    c.height += up * .9
    c.fill((14, 14, 18), None)
    c.fill(tone, np.clip(c.each(which, .4) * (1 + .3 * turn), .2, 2), up)
    c.shine += up * .4


tex("window_blue2_1", 128, 128)(lambda c: panes(c, (150, 146, 214)))
tex("window_red_1", 128, 128)(lambda c: panes(c, (176, 18, 16)))


@tex("#sparkle")
def _(c):  # light on shallow water
    T["#lava2b"][2](c)
    c.color = c.color * (.62, .72, .8) + (18, 26, 40)


# vdm3v3 and ztndm1
tex("cr8_4")(lambda c: speckle(c, (120, 84, 62), (96, 72, 52), 7))
tex("wdkn1_2", 128, 128)(lambda c: wood(c, [0, 15, 31, 47, 64, 79, 95, 112], (142, 108, 66), gap=1.0, tint=.22, joints=((0, 36), (1, 104), (3, 24), (4, 88), (6, 44), (7, 116))))


@tex("metal4_8")
def _(c):  # damp sheets, green along the joints
    sheets(c, [(0, 0, 34, 34), (34, 0, 30, 34), (0, 34, 24, 30), (24, 34, 40, 30)], 1.4)
    c.fill((132, 112, 60), c.grain("metal2_2") * (1 + .2 * c.noise(.8, 10)))
    c.fill((86, 104, 44), None, np.clip(c.noise(5, 3) * .4, 0, .6))


@tex("cr8_9", 64, 128)
def _(c):
    speckle(c, (130, 90, 68), (104, 76, 58), 8)
    c.height += np.clip((1.4 - c.rect(0, 0, 64, 128)) / .4, 0, 1) * .9
    studs(c, [(x, y) for x in (8, 56) for y in (7, 64, 121)], 2.0, (120, 84, 60))


@tex("cr8_30", 128, 128)
def _(c):  # four tall recesses over a dark ledge
    speckle(c, (128, 94, 58), (104, 82, 54), 9)
    ledges(c, [(0, 5, 1.0), (7, 4, .8), (116, 12, 1.4)])
    for i in range(4):
        cover(c, 32 * i + 8, 17, 16, 71)
        pit(c, 32 * i + 8, 17, 16, 71)
        c.fill((92, 62, 50), c.grain("metal2_2"), np.clip(c.rect(32 * i + 9, 19, 14, 68) * c.k / 3, 0, 1))
    c.color *= (1 - .55 * np.clip(c.rect(-8, 97, 144, 17) * c.k / 20, 0, 1))[..., None]
    studs(c, [(16 * i + 8, 122) for i in range(8)], 1.8, (120, 90, 58))


@tex("cr8_trim64c")
def _(c):  # four openings between two rows of rivets
    speckle(c, (122, 82, 62), (96, 68, 54), 7)
    ledges(c, [(0, 8, 1.4), (56, 8, 1.4)])
    for i in range(4):
        pit(c, 16 * i + 4, 24, 8, 16)
    studs(c, [(16 * i + 8, y) for i in range(4) for y in (15, 48)], 2.4, (112, 76, 56))


@tex("ecrate_drty", 128, 128)
def _(c):  # a crate of narrow boards in a wooden frame
    wood(c, [8 * i for i in range(16)], (136, 104, 58), gap=.7, tint=.14)
    for x, y, w, h in ((-1, -8, 9, 144), (120, -8, 9, 144), (-8, -1, 144, 9), (-8, 120, 144, 9)):
        cover(c, x, y, w, h)
        c.fill((128, 98, 56), c.grain("city5_3"), plate(c, x, y, w, h, 2.6, 1.0))


# the rest of genocide, dad2 and hate
tex("pit_rust3", 128, 128)(lambda c: (speckle(c, (154, 112, 96), (112, 112, 116), 12), c.fill((160, 88, 62), None, np.clip(c.noise(24) * .4, 0, .5))))
tex("blocks18b", 128, 128)(lambda c: (T["blocks18c"][2](c), c.fill((120, 28, 24), None, np.clip(c.noise(4, 5) * .5 - .5, 0, .7))))
tex("iktkfl03")(lambda c: (speckle(c, (112, 78, 46), (92, 68, 46), 6), c.height.__iadd__(np.sin(c.y * 2 * np.pi / 4) * .8)))
tex("iktkrk01", 128, 128)(lambda c: (rocks(c, 13, 9, (126, 100, 56), "ground1_5", gap=.0, bevel=5, warp=3, jitter=1.0, tint=.2, mortar=.5), c.height.__iadd__(c.noise(3, .6) * .8)))
tex("iktkbr06", 128, 16)(lambda c: (speckle(c, (136, 110, 62), (108, 100, 84), 7), ledges(c, [(0, 2.5, 1.0), (13.5, 2.5, 1.0)]), teethrow(c, 4, 8, 14, 5)))
tex("iktpw05", 128, 128)(lambda c: (T["iktpw05b"][2](c), c.fill((206, 164, 138), c.grain("metal1_6") * (1 + .2 * np.sin(c.y * 2 * np.pi / 4)), np.clip(c.rect(4, 19, 120, 90) * c.k / 2, 0, 1)), c.fill((168, 74, 46), None, np.clip(c.rect(4, 19, 120, 90), 0, 1) * np.clip(c.noise(3, 14) * .5 - .1, 0, .6))))


@tex("bluelite", 16, 128)
def _(c):  # a string of small blue lamps
    c.fill((44, 44, 46), c.grain("metal2_2"))
    for i in range(10):
        lit(c, 5.5, 12.8 * i + 1.6, 5, 9.4, (176, 174, 255))


def low_wall(c, top):  # iron with a worn foot under a beam; the beam at `top`
    speckle(c, (162, 112, 104), (124, 96, 82), 10)
    c.fill((144, 134, 130), c.grain("city5_3"), np.clip((c.y - top + c.noise(7) * 6) * c.k / 60, 0, .7) * (c.y > top))


@tex("iron01_b", 128, 128)
def _(c):
    low_wall(c, 88)
    for i in range(8):
        plate(c, 16 * i + 4, 79, 8, 12, 2.0, 1.4)
    c.fill((186, 176, 168), c.grain("metal1_6"), plate(c, -8, 86, 144, 5, 2.4, .9))


@tex("iron01_p2", 128, 128)
def _(c):  # spikes over a beam; eyes of copper where the skulls were
    low_wall(c, 88)
    pit(c, -8, 66, 144, 13)
    for i in range(5):
        d = np.minimum((c.y - 46) * .2, 80 - c.y) - np.abs(c.wrap(c.x - 25.6 * i - 12.8, 128))
        on = np.clip(d * c.k / 2, 0, 1)
        c.height = c.height * (1 - on) + np.clip(d / 3, 0, 1) * 4 * on
        c.fill((172, 156, 146), c.grain("metal1_6"), on)
    c.fill((178, 170, 166), c.grain("metal1_6"), plate(c, -8, 78, 144, 9, 3.0, 2.0))
    valves(c, 106, 5, 9)


@tex("iron01_m", 128, 128)
def _(c):  # green iron with three arched mouths over a row of valves
    speckle(c, (76, 112, 92), (104, 96, 78), 8)
    top = np.clip((16 - c.y) * c.k / 2, 0, 1)
    c.fill((150, 106, 98), c.grain("metal2_2"), top)
    c.fill((92, 136, 112), c.grain("metal1_6"), plate(c, -8, 16, 144, 9, 2.4, 1.4))
    for i in range(3):
        x = 42.667 * (i + .5)
        dx, dy = np.abs(c.x - x), c.y - 56
        d = np.where(dy < 0, 11.5 - np.hypot(dx, dy), 11.5 - dx) * (c.y < 95) - 9 * (c.y >= 95)
        c.fill((214, 134, 70), c.grain("metal2_2"), np.clip(d * c.k / 2, 0, 1))
        c.height += np.clip(d / .8, 0, 1) * 2.4 - np.clip((d - 3.4) / .6, 0, 1) * 4
        c.fill((28, 24, 22), None, np.clip((d - 3.4) * c.k / 2, 0, 1))
        for k in range(5):
            on = np.clip((d - 4) * c.k / 2, 0, 1) * (np.abs((c.y - 54 - 8 * k)) < 1.6)
            c.height += on * 1.4
            c.fill((92, 76, 66), c.grain("metal2_2"), on)
    c.fill((70, 58, 50), c.grain("metal2_2"), plate(c, -8, 95, 144, 33, .6, .6))
    teethrow(c, 98, 4, 32, 2)
    valves(c, 117, 6, 7)


def arrows(c, n):  # long slots like arrow loops in copper frames
    c.fill((128, 96, 82), c.grain("metal2_2"))
    for y, h in ((0, 5), (54, 9)):
        c.fill((172, 156, 148), c.grain("metal1_6"), plate(c, -8, y, 144, h, 1.8, 1.0))
    c.fill((176, 112, 72), c.grain("metal2_2"), plate(c, -8, 50, 144, 4, 2.2, 1.0))
    teethrow(c, 56, 4, 24, 2.6)
    for i in range(n):
        x = 128 / n * (i + .5)
        c.fill((206, 136, 84), c.grain("metal2_2"), plate(c, x - 5.5, 7, 11, 40, 2.4, 1.6, 5))
        on = np.clip(c.rect(x - 2.8, 10, 5.6, 34, 2.8) * c.k / 2, 0, 1)
        c.height -= on * 3
        c.fill((44, 30, 20), None, on)


tex("bsebrd09", 128, 64)(lambda c: arrows(c, 7))
tex("bsbrd09_c2", 128, 64)(lambda c: arrows(c, 4))
tex("rx1", 128, 80)(lambda c: masonry(c, uneven(c, 5, 32, 128, 80), (134, 114, 98), "city5_3", gap=.8, bevel=.7, rough=.5, pits=.5, tint=.14, mortar=.4))
tex("rg1", 128, 128)(lambda c: masonry(c, uneven(c, 6, 34), (110, 98, 90), "city5_3", gap=1.0, bevel=.9, rough=.4, pits=.5, tint=.18, mortar=.35))
tex("g4", 128, 64)(lambda c: masonry(c, [(-38, 0, 64, 32), (26, 0, 64, 32), (0, 32, 64, 32), (64, 32, 64, 32)], CHAR, "city5_3", gap=1.0, bevel=.9, rough=.5, pits=.6, tint=.08, mortar=.3))
tex("g9", 128, 16)(lambda c: (speckle(c, (100, 92, 88), (80, 74, 72), 6), ledges(c, [(0, 4, 1.2), (5, 11, .9)])))
tex("rm2_1", 128, 128)(lambda c: (T["rm2"][2](c), [(cover(c, -8, y, 144, h), c.fill(CHAR, c.grain("metal2_2"), plate(c, -8, y, 144, h, 1.8, 1.0))) for y, h in ((52, 5), (57, 7), (112, 8), (120, 9))]))


@tex("rm2_3", 128, 64)
def _(c):
    T["rm1_2"][2](c)
    for j in range(8):
        w = 20 + 9 * c.rng.random()
        x, y = 64 - w / 2, 7 + 6.4 * j
        cover(c, x, y, w, 6.4)
        c.fill(np.array(CHAR) * (.85 + .35 * c.rng.random()), c.grain("city5_3"), plate(c, x + .3, y + .3, w - .6, 5.8, 1.6, 1.0, 1))

# steam, thor, sabbath, qube, cpm3a, cpm3qw, efdm8, fmc
RED2, YELLOW, SOOT, DARK = (184, 102, 96), (208, 152, 78), (112, 108, 108), (104, 98, 98)


def peeled(c, much=.5):  # paint gone in runs: the concrete below shows
    on = np.clip((c.noise(4, 3.5) + .5 * c.noise(1.4, 2) - 1.5 + much) * 2.5, 0, 1)
    c.height -= c.blur(on, .15) * .35
    c.fill((136, 130, 128), c.grain("city5_3", 1, 0, .4), on * .85)


def lined(c, tone, coat=concrete):  # ledges crowding towards the top
    coat(c, tone, .2, .2)
    ledges(c, [(0, 1.6, .6), (3, 1.2, .5), (6, 1.2, .5), (12, 1.2, .5), (24, .8, .4), (32, .8, .4), (48, .8, .4), (55, .8, .4), (72, .8, .4), (88, .8, .4), (103, .8, .4), (119, 1.2, .5), (122, 1.2, .5), (125, 2, .7)])


for _n, _t, _p in (("blk2", SOOT, 0), ("red2", RED2, .5), ("ylw", YELLOW, .45)):
    tex("conc_c01_" + _n, 128, 128)(lambda c, t=_t, p=_p: (concrete(c, t, .3, .2), p and peeled(c, p)))
for _n, _t, _p in (("blk", COAL, 0), ("blk2", SOOT, 0), ("gry3", (142, 135, 133), 0), ("red2", RED2, .5), ("ylw", YELLOW, .4), ("blu2", (110, 120, 170), .4), ("orng1", (190, 118, 70), .4), ("prpl1", (140, 104, 150), .4)):
    tex("conc_t02_" + _n, 128, 128)(lambda c, t=_t, p=_p: (lined(c, t), p and peeled(c, p)))
for _n, _t in (("blk", COAL), ("blk2", SOOT)):
    tex("conc_w04_" + _n, 128, 128)(lambda c, t=_t: masonry(c, bond(4, 1, 128, 128), t, "city5_3", gap=.7, bevel=.5, rough=.25, pits=.25, tint=.05, mortar=.45, amount=.6))
for _n, _t, _p in (("blk", COAL, 0), ("ylw", YELLOW, .3), ("red2", RED2, .3), ("grn", (118, 140, 104), .3)):
    tex("conc_w_16_" + _n, 128, 128)(lambda c, t=_t, p=_p: (masonry(c, uneven(c, 16, 10), t, "city5_3", gap=.8, bevel=.6, rough=.5, pits=.35, tint=.12, mortar=.45, amount=.7), p and peeled(c, p)))
for _n, _t, _p in (("red2", RED2, .4), ("ylw", YELLOW, .4), ("blk", COAL, 0)):
    tex("conc_t01_" + _n, 128, 128)(lambda c, t=_t, p=_p: (T["conc_t01_gry3"][2](c), c.color.__imul__(np.array(t, np.float32) / 142), p and peeled(c, p)))


@tex("urb_st06_blk", 128, 128)
def _(c):  # coarse tar and grit
    c.fill((116, 108, 106), c.grain("city5_3", 1, 0, .4) * (1 + .1 * c.noise(1, rough=1.1)))
    c.height += c.noise(.9, rough=1.1) * .22 + c.noise(5) * .15


@tex("conc_f04_blk", 128, 128)
def _(c):  # squares of dots between plain bands
    concrete(c, COAL, .2, .15)
    for i in range(4):
        for j in range(4):
            d = c.rect(32 * i + 5, 32 * j + 5, 22, 22)
            c.height -= np.exp(-(d / .35) ** 2) * .8
            for k in range(8):
                for m in range(8):
                    q = np.hypot(c.wrap(c.x - 32 * i - 7.2 - 2.5 * k, 128), c.wrap(c.y - 32 * j - 7.2 - 2.5 * m, 128))
                    c.height -= np.exp(-(q / .4) ** 2) * .7


def hexes(c, tone, n, gap=.35):  # six-sided stones: n across, n rows
    w, h = c.w / n, c.h / n
    c.fill(tone, c.grain("city5_3", 1, 0, .6))
    first = np.full_like(c.x, 1e9); second = first.copy(); which = np.zeros(c.x.shape, np.int32)
    for j in range(n):
        for i in range(n):
            q = np.hypot(c.wrap(c.x - (i + .5 * (j % 2) + .25) * w, c.w), c.wrap(c.y - (j + .5) * h, c.h) * 1.12)
            near = q < first
            second = np.where(near, first, np.minimum(second, q)); which[near] = j * n + i; first = np.where(near, q, first)
    up = np.clip((second - first) / 2 / gap - .4 + c.noise(4) * .25, 0, 1)
    c.height += np.sqrt(up * (2 - up)) * .8 + c.noise(1.2, rough=1.2) * .08
    c.color *= ((.45 + .55 * up) * c.each(which, .12))[..., None]


tex("conc_f05_blk2", 128, 128)(lambda c: hexes(c, SOOT, 8))
tex("stn_f05_blk1", 128, 128)(lambda c: hexes(c, DARK, 12, .5))
tex("stn_c07_blk1", 128, 128)(lambda c: concrete(c, DARK, .3, .3))
tex("stn_t01b_blk1", 128, 128)(lambda c: lined(c, DARK))
tex("stn_t01a_blk1", 128, 128)(lambda c: lined(c, DARK))
tex("stn_w08_blk1", 128, 128)(lambda c: masonry(c, uneven(c, 16, 11), DARK, "city5_3", gap=.5, bevel=.4, rough=.4, pits=.3, tint=.13, mortar=.6, amount=.7))
tex("stn_w04_blk1", 128, 128)(lambda c: masonry(c, uneven(c, 21, 9), DARK, "city5_3", gap=.6, bevel=.6, rough=.35, pits=.35, tint=.12, mortar=.35, amount=.7))
tex("stn_w11_blk1", 128, 128)(lambda c: masonry(c, bond(4, 2, 128, 128), DARK, "city5_3", gap=.9, bevel=.8, rough=.4, pits=.4, tint=.06, mortar=.4, amount=.8))
tex("stn_c03_red2", 128, 128)(lambda c: masonry(c, uneven(c, 12, 12), (186, 100, 96), "city5_3", gap=.5, bevel=.6, rough=.4, pits=.35, tint=.18, mortar=.5, amount=.8))


def chequer(c, n, one, two, gap=.4, luck=None):  # square stones of two colours
    s = c.w / n
    masonry(c, [(s * i, s * j, s, s) for j in range(n) for i in range(n)], one, "city5_3", gap=gap, bevel=.4, rough=.25, pits=.25, tint=.12, mortar=.45, amount=.7)
    i, j = (c.x // s).astype(int) % n, (c.y // s).astype(int) % n
    pick = (i + j) % 2 == 1 if luck is None else (c.rng.random((n, n)) < luck)[j, i]
    c.color *= np.where(pick[..., None], np.array(two, np.float32) / np.array(one, np.float32), 1)


tex("stn_f02b_red2", 128, 128)(lambda c: chequer(c, 16, (92, 88, 88), (170, 92, 88)))
tex("stn_f13_blk1", 128, 128)(lambda c: chequer(c, 16, (96, 92, 94), (138, 84, 84), luck=.4))


@tex("mrbl_orn1_3", 128, 128)
def _(c):  # marble cut in squares set on their corners inside squares
    c.fill((118, 118, 122), c.grain("ground1_5", 1, 0, .3) * (1 + .16 * c.noise(9)))
    for ox, oy in ((0, 0), (64, 0), (0, 64), (64, 64)):
        dx, dy = np.abs(c.wrap(c.x - ox - 32, 128)), np.abs(c.wrap(c.y - oy - 32, 128))
        for d in (32 - np.maximum(dx, dy), (32 - dx - dy) * .7, 16 - np.maximum(dx, dy), (48 - dx - dy) * .7):
            line = np.exp(-(d / .3) ** 2)
            c.height -= line * .5
            c.color *= (1 - .45 * line)[..., None]
        c.color *= np.where((dx + dy < 32) & (np.maximum(dx, dy) > 16), .84, 1)[..., None]


def rusty(c, tone, much=.3, runs=3):  # bare sheet with rust running down it
    c.fill(tone, c.grain("metal1_6", 1, 0, .9))
    c.height += c.noise(7) * .15 + c.noise(1, rough=1.2) * .05
    c.fill((158, 92, 54), c.grain("metal2_2"), np.clip((c.noise(5, runs) + .4 * c.noise(1.5) - 1.2 + much) * 1.6, 0, .85))


def channel(c, tone, rust):  # panels around a stack of dark boxes, a red lamp on one
    rusty(c, tone, rust)
    for x, y, w, h in ((-8, 0, 64, 62), (76, 0, 60, 62), (-8, 74, 40, 62), (34, 74, 32, 54), (68, 66, 60, 62)):
        d = c.rect(x, y, w, h, 1.5)
        for q in (0, 6):
            seam = np.exp(-((d - q) / .4) ** 2)
            c.height -= seam * (1.2 if q == 0 else .5)
            c.fill((120, 74, 48), None, np.exp(-((d - q) / 1.0) ** 2) * .5)
    cover(c, 57, -8, 18, 72)
    c.fill((62, 60, 62), c.grain("metal2_2"), np.clip(c.rect(57, -8, 18, 72) * c.k / 2, 0, 1))
    for x, y, w, h in ((58, 1, 16, 9), (58, 11, 7, 10), (66, 11, 8, 10), (58, 22, 16, 8), (58, 31, 7, 16), (66, 31, 8, 7), (66, 39, 8, 8), (58, 48, 16, 14)):
        c.fill((104, 98, 98), c.grain("metal2_2"), plate(c, x, y, w, h, 1.5, .6))
    cover(c, 0, 64, 32, 8)
    for i in range(4):
        c.fill((92, 86, 86), c.grain("metal2_2"), plate(c, 8 * i + .5, 64.5, 7, 7, 1.4, .6))
    d = np.hypot(c.x - 72, c.y - 58)
    c.fill((225, 40, 34), None, np.clip((1.3 - d) * c.k / 2, 0, 1))


tex("twall3sm_rust1", 128, 128)(lambda c: channel(c, (176, 108, 78), .3))
tex("twall3sm_rust3", 128, 128)(lambda c: channel(c, (158, 152, 152), .05))
tex("twall4sm_rust3", 128, 128)(lambda c: channel(c, (166, 158, 156), .1))
tex("twall4sm_blk1", 128, 128)(lambda c: channel(c, (112, 104, 104), -.2))
tex("techwall3_red1", 128, 128)(lambda c: octagons(c, (172, 96, 80)))
tex("ind_dp01_grey1", 128, 128)(lambda c: meshed(c, (142, 132, 132), 1, False))
tex("techflat1_rst3", 128, 128)(lambda c: rusty(c, (150, 140, 138), .25, 6))
tex("techflat2_rst3", 128, 128)(lambda c: (rusty(c, (150, 144, 144), .1, 1), [pit(c, -8, y, 144, .7) for y in (3, 16, 32, 63, 110)]))
for _n, _t in (("rst2b", (112, 98, 100)), ("rst3", (142, 130, 128))):
    tex("ind_t02_" + _n, 128, 128)(lambda c, t=_t: (rusty(c, t, -.1, 1), ledges(c, [(y, 1, .5) for y in (0, 4, 7, 12, 24, 31, 47, 55, 72, 88, 104, 119, 122, 125)]), [c.fill((150, 88, 52), None, np.exp(-(c.wrap(c.y - y - 1.4, 128) / .5) ** 2) * .7) for y in (0, 4, 7, 12, 24, 31, 47, 55, 72, 88, 104, 119, 122, 125)]))


def tread(c, tone, step, size=(3.0, .9), rust=0.0):  # raised lozenges, turned one against the next
    c.fill(tone, c.grain("metal1_6", 1, 0, .8))
    n = round(c.w / step)
    for j in range(n):
        for i in range(n):
            u, v = c.wrap(c.x - (i + .5) * step, c.w), c.wrap(c.y - (j + .5) * step, c.h)
            near = np.maximum(np.abs(u), np.abs(v)) < step
            s = 1 if (i + j) % 2 else -1
            a, b = (u + s * v) * .707, (u - s * v) * .707
            q = np.clip(1 - np.hypot(a / size[0], b / size[1]), 0, 1) * near
            c.height += np.minimum(q * 3, 1) * .8
            c.shine += np.minimum(q * 3, 1) * .15
    if rust:
        c.fill((140, 84, 52), None, np.clip(c.noise(6) * .4 - .3 + rust, 0, .5))


tex("clang_floor2", 128, 128)(lambda c: tread(c, (118, 100, 92), 8, (3.4, 1.0), .15))
tex("techflr4_rst2b", 128, 128)(lambda c: tread(c, (120, 96, 88), 4, (1.8, .6), .2))


@tex("mtqp2_1", 128, 128)
def _(c):  # mesh in squares with rusted seams
    meshed(c, (136, 132, 130), 8, False)
    d = np.minimum(np.abs(c.wrap(c.x, 16)), np.abs(c.wrap(c.y, 16)))
    c.fill((156, 106, 78), None, np.exp(-(d / .5) ** 2) * .7)


@tex("conc_w09_gry3", 128, 128)
def _(c):  # slabs of concrete laid in and out of one another
    concrete(c, (118, 112, 110), .3, .2)
    for _k in range(170):
        w, h = [float(v) for v in c.rng.choice((6, 9, 14, 20, 28), 2)]
        x, y, up = float(c.rng.integers(32) * 4), float(c.rng.integers(32) * 4), .4 + 2.6 * float(c.rng.random())
        cover(c, x, y, w, h)
        t = .86 + .28 * float(c.rng.random())
        c.fill([v * t for v in (146, 138, 136)], c.grain("city5_3", 1, 0, .7), plate(c, x, y, w, h, up, .5, .2))
        if min(w, h) > 12 and c.rng.random() < .25:
            pit(c, x + 2, y + h - 4, w - 4, 1.6)


@tex("conc_w14_gry3", 128, 128)
def _(c):  # long slabs with bolted lips
    concrete(c, (146, 138, 136), .4, .3)
    for y, h in ((3, 14), (18, 9), (35, 17), (62, 6), (69, 18), (93, 7), (112, 12)):
        on = plate(c, -8, y, 144, h, 1.0, .6, .2)
        c.color *= (1 + .08 * on)[..., None]
        for x in (27, 91):
            c.fill((104, 96, 94), c.grain("metal2_2"), plate(c, x, y + h - 1, 10, 2.2, 1.2, .5))


@tex("conc_t05_blk1", 128, 128)
def _(c):  # beams over rows of dark blocks
    masonry(c, [(32 * i, y, 32, h) for y, h in ((58, 14), (74, 14), (89, 14), (105, 14)) for i in range(4)], (104, 100, 100), "city5_3", gap=1.0, bevel=.8, rough=.3, pits=.3, mortar=.35, amount=.7)
    for y, h in ((0, 3), (5, 3), (10, 3), (15, 4), (21, 4), (28, 5), (36, 5), (44, 5), (52, 5), (71, 4), (86, 4), (102, 4), (119, 9)):
        c.fill((136, 130, 130), c.grain("city5_3"), plate(c, -8, y, 144, h, 1.8, .7, .3))


@tex("conc_b06_gry1", 128, 128)
def _(c):  # sills of concrete around deep dark windows
    concrete(c, (166, 158, 156), .3, .3)
    for y in (2, 34, 66, 98):
        for i in range(4):
            d = c.rect(32 * i + 4, y + 2, 24, 24, 3)
            c.height += np.clip(1 - np.abs(d + 1) / 1.6, 0, 1) * 1.4
            on = np.clip(d * c.k / 2, 0, 1)
            c.height -= c.blur(on, .3) * 3
            c.fill((44, 44, 54), 1 + .35 * np.sin(c.x * 2 * np.pi / 2), on)


def cyan(c, tone, line):  # a dark square quartered by a paler line
    c.fill(tone, 1 + .04 * c.noise(6))
    d = np.minimum(np.abs(c.wrap(c.x, 32)), np.abs(c.wrap(c.y, 32)))
    c.fill(line, None, np.clip((1.1 - d) * c.k / 2, 0, 1))


tex("64_cyan_3")(lambda c: cyan(c, (100, 126, 100), (150, 210, 170)))


@tex("glsc1_1", 128, 128)
def _(c):  # slate split along a slant
    fy, fx = np.fft.fftfreq(c.ny)[:, None] * c.k, np.fft.rfftfreq(c.nx)[None] * c.k
    f = np.fft.rfft2(c.rng.standard_normal((c.ny, c.nx)).astype(np.float32))
    a, b = (fx - fy) * .707, (fx + fy) * .707
    slant = np.fft.irfft2(f * (1 + (a * 26) ** 2 + (b * 2.2) ** 2) ** -1.4, s=(c.ny, c.nx)).astype(np.float32)
    slant = (slant - slant.mean()) / slant.std()
    c.height += slant * .5
    c.fill((150, 150, 150), 1 + .14 * slant + .5 * np.clip(slant - 1.4, 0, 1))


tex("e8_mtlwall1", 128, 128)(lambda c: (c.fill((116, 118, 122), c.grain("metal1_6", 1, 0, .8)), [plate(c, -8, 21.333 * i + 6, 144, 14, 1.6, 2.0, .3) for i in range(6)], [pit(c, -8, 21.333 * i + 3, 144, .7) for i in range(6)]))
tex("base_flat_med", 128, 128)(lambda c: (c.fill((160, 160, 160), 1 + .06 * c.noise(3, 12) + .06 * c.noise(1, .08) + .05 * c.noise(12)), c.height.__iadd__(c.noise(1.5) * .06)))
tex("e8basictrim2_bl", 128, 64)(lambda c: (c.fill((92, 92, 150), c.grain("metal1_6", 1, 0, .5)), [c.fill((120, 120, 122), c.grain("metal1_6"), plate(c, -8, y, 144, 7.5, 1.8, .8, .3)) for y in (0, 56.5)]))


@tex("flr_tmtl_drk", 128, 128)
def _(c):  # small lozenges between rusted lines
    c.fill((96, 102, 78), c.grain("metal1_6", 1, 0, .7))
    a, b = np.abs(c.wrap(c.x + c.y, 8)), np.abs(c.wrap(c.x - c.y, 8))
    line = np.exp(-(np.minimum(a, b) / .7) ** 2)
    c.height -= line * .9
    c.fill((84, 56, 40), None, line * .8)


@tex("city4_8")
def _(c):  # big blocks of worn sandstone
    masonry(c, [(-32, 0, 64, 16), (32, 0, 16, 16), (48, 0, 16, 16), (16, 16, 48, 16), (0, 16, 16, 16), (0, 32, 32, 16), (32, 32, 32, 16), (-16, 48, 32, 16), (16, 48, 32, 16)], (150, 118, 66), "city5_3", gap=1.6, bevel=1.4, rough=.4, pits=.5, tint=.12)


tex("wizwood1_2")(lambda c: wood(c, [0, 16, 32, 48], (150, 84, 44), gap=.4, tint=.14))


def bolted(c, tone, stripe=False):  # an old rusted plate, bolts down both sides
    rusty(c, tone, .45, 2)
    d = c.rect(0, 0, 128, 128)
    c.height -= np.exp(-(d / .8) ** 2) * 1.4
    if stripe:
        band = np.clip(c.rect(-8, 86, 144, 16) * c.k / 2, 0, 1)
        c.fill((176, 140, 62), c.grain("metal1_6"), band * ((c.x + c.y) % 32 < 16) * .85)
        c.fill((70, 60, 52), c.grain("metal1_6"), band * ((c.x + c.y) % 32 >= 16) * .7)
    c.rivets([(x, y) for x in (10, 118) for y in (14, 47, 79, 111)], 3.2, (112, 96, 80))


tex("crypto1", 128, 128)(lambda c: bolted(c, (132, 114, 92)))
tex("e2u3metl10_2", 128, 128)(lambda c: bolted(c, (132, 108, 76), True))
tex("crypto_roof")(lambda c: rusty(c, (108, 98, 84), .3, 1))


def lozenges(c, tone, step):  # a plate scored in lozenges
    rusty(c, tone, .1, 1)
    d = np.minimum(np.abs(c.wrap(c.x + c.y, step)), np.abs(c.wrap(c.x - c.y, step)))
    c.height -= np.exp(-(d / .6) ** 2) * .9
    c.color *= (1 - .5 * np.exp(-(d / .8) ** 2))[..., None]


tex("crypto_floor1")(lambda c: lozenges(c, (138, 112, 78), 16))
tex("crypto_floor2")(lambda c: lozenges(c, (118, 100, 76), 16))


@tex("htek04_1", 128, 128)
def _(c):  # a pale rolled shutter between two brass rails
    c.fill((170, 134, 114), c.grain("metal1_6", 1, 0, .6))
    c.height += np.abs(np.sin(c.y * np.pi / 6.4)) * 1.6
    for y, h in ((0, 19), (118, 10)):
        cover(c, -8, y, 144, h)
        c.fill((128, 98, 48), c.grain("metal2_2"), plate(c, -8, y, 144, h, 2.0, 1.0, .3))
    teethrow(c, 20.5, 2.6, 64, 1.0)
    teethrow(c, 114, 2.6, 64, 1.0)


tex("rock0_2", 256, 128)(lambda c: rocks(c, 12, 6, (134, 84, 50), "city5_3", gap=.8, bevel=4, warp=1.0, tint=.18))


@tex("ob477", 128, 128)
def _(c):  # pipes and boxes over the dark
    c.fill((40, 36, 32), c.grain("metal2_2"))
    for _k in range(130):
        x, y, n = float(c.rng.integers(32) * 4), float(c.rng.integers(32) * 4), float(c.rng.choice((16, 24, 36, 48)))
        up = c.rng.random() < .65
        w, h = (3.2, n) if up else (n, 3.2)
        d = c.rect(x, y, w, h, 1.5)
        dome = np.sqrt(np.clip(1 - (1 - np.clip(d / 1.6, 0, 1)) ** 2, 0, 1))
        on = np.clip(d * c.k / 2, 0, 1)
        c.height = c.height * (1 - on) + on * (1 + dome * 1.6)
        c.fill((104, 98, 86) if _k % 3 else (84, 96, 84), c.grain("metal2_2"), on)
    for _k in range(9):
        x, y, w = float(c.rng.integers(16) * 8), float(c.rng.integers(16) * 8), float(c.rng.choice((9, 12)))
        cover(c, x, y, w, w)
        c.fill((112, 96, 70), c.grain("metal2_2"), plate(c, x, y, w, w, 4, .9, .6))
        teethrow(c, y + 3, w - 6, 3, 1.2, x + 1, x + w - 1)


def circuit(c, line, glass):  # glowing outlines of plates of glass
    c.fill([v * .3 for v in glass], None)
    for _k in range(230):
        w, h = [float(v) for v in c.rng.choice((4, 6, 8, 12, 16), 2)]
        x, y = float(c.rng.integers(64) * 2), float(c.rng.integers(64) * 2)
        dx, dy = np.abs(c.wrap(c.x - x - w / 2, 128)), np.abs(c.wrap(c.y - y - h / 2, 128))
        d = np.minimum(np.minimum(w / 2 - dx, h / 2 - dy), (w / 2 + h / 2 - 2 - dx - dy) * .7)
        on = np.clip(d * c.k / 2, 0, 1)
        t = .35 + .5 * float(c.rng.random())
        c.fill([v * t for v in glass], None, on)
        c.fill(line, None, np.exp(-(d / .32) ** 2))


for _n, _l, _g in (("blu2", (210, 235, 255), (120, 120, 200)), ("orng2", (255, 225, 170), (200, 120, 50)), ("grn1", (215, 255, 205), (90, 170, 80))):
    tex("techlzr_" + _n, 128, 128)(lambda c, l=_l, g=_g: circuit(c, l, g))


# hoppa2, catalyst, shine, spitfire, tridm3, qtdm3, leaks, fmc, boom
MUD, OLD = (128, 104, 74), (116, 90, 64)
tex("alkfloor")(lambda c: hexes(c, (150, 112, 70), 3, .9))
tex("azfloor1_1")(lambda c: rocks(c, 3, 3, (134, 114, 64), "city5_3", gap=1.6, bevel=1.4, warp=.3, tint=.12))
tex("bflor3_3")(lambda c: lozenges(c, (118, 112, 98), 12.8))
tex("floor2_7_")(lambda c: (lozenges(c, (124, 104, 68), 16), c.fill((112, 112, 40), None, np.clip(c.noise(7) * .4 - .1, 0, .45))))
for _n, _w, _h in (("brown", 64, 128), ("cellar10", 128, 128), ("green3_4", 64, 128), ("irnwall2flat", 128, 128), ("granite2", 64, 64), ("zxc_brick", 64, 32), ("dirt2", 128, 128)):
    tex(_n, _w, _h)(lambda c, t={"brown": OLD, "cellar10": (128, 106, 78), "green3_4": (150, 122, 90), "irnwall2flat": (124, 86, 72), "granite2": (156, 126, 98), "zxc_brick": (160, 126, 94)}.get(_n, MUD):
                    (speckle(c, t, [v * .82 for v in t], 7), c.height.__iadd__(c.noise(4) * .25)))


@tex("brown2", 64, 128)
def _(c):  # a tarred sheet, small rivets all around
    rusty(c, OLD, .1, 5)
    c.rivets([(x, 4 + 8 * i) for x in (3.5, 60.5) for i in range(16)] + [(11.6 + 8.2 * i, y) for y in (3.5, 124.5) for i in range(6)], 1.2, (120, 98, 72))


def clamp(c, y, h, n, tone=(120, 92, 68)):  # an iron strap with a row of bolts
    cover(c, -8, y, c.w + 16, h)
    c.fill(tone, c.grain("metal2_2"), plate(c, -8, y, c.w + 16, h, 2.0, .8, .3))
    c.rivets([(c.w / n * (i + .5), y + h / 2) for i in range(n)], 2.8, tone)


tex("citspeed_1", 64, 128)(lambda c: (masonry(c, uneven(c, 13, 14, 64, 128), (138, 116, 74), "city5_3", gap=1.4, bevel=1.4, rough=.4, pits=.4, tint=.14, mortar=.3), clamp(c, 0, 14, 2), clamp(c, 113, 14, 4)))
tex("citspeed_3", 64, 128)(lambda c: (rusty(c, OLD, .15, 5), clamp(c, 0, 14, 4), clamp(c, 97, 14, 4)))
tex("citspeed_2s", 64, 128)(lambda c: (masonry(c, uneven(c, 12, 16, 64, 128), (152, 128, 88), "city5_3", gap=1.6, bevel=1.6, rough=.4, pits=.4, tint=.14, mortar=.45), clamp(c, 0, 15, 4), clamp(c, 113, 15, 4)))
tex("citspeed_trim45", 128, 64)(lambda c: (rusty(c, OLD, .1, 2), ledges(c, [(0, 12, 1.2), (14, 3, 1.8), (22, 15, 1.4), (41, 9, 1.8)]), pit(c, -8, 38, 144, 1.6)))
tex("citspeed_trim", 128, 64)(lambda c: (rusty(c, OLD, .1, 2), ledges(c, [(0, 18, 1.2), (20, 3, 1.8)]), c.fill((62, 92, 72), c.grain("metal2_2"), np.clip(c.rect(-8, 27, 144, 20, .3) * c.k / 2 + .5, 0, 1)), pit(c, -8, 25, 144, 1.4), clamp(c, 48, 15, 8)))
tex("city2_5")(lambda c: masonry(c, bond(8, 2), (112, 112, 150), "city2_8", gap=1.3, bevel=1.0, rough=.3, tint=.2, amount=.6))
tex("cop1_4")(lambda c: (c.fill((160, 100, 58), c.grain("metal2_2")), c.height.__iadd__(c.noise(4) * .3), c.fill((60, 104, 80), c.grain("metal2_2"), np.clip(c.noise(7) * .8 - .1, 0, .75)), c.rivets([(x, y) for x in (8, 56) for y in (8, 56)], 3, (104, 90, 76))))


@tex("dis1door")
def _(c):  # planks between two pale straps
    wood(c, [0, 16, 33, 49], (150, 122, 82), gap=.8, tint=.12)
    for y in (0, 54):
        cover(c, -8, y, 80, 10)
        c.fill((178, 158, 146), c.grain("metal2_2"), plate(c, -8, y, 80, 10, 2.2, .9, .3))
        c.rivets([(8 + 16 * i, y + 5) for i in range(4)], 1.9, (170, 150, 138))


tex("e2u1rocks24_2", 128, 128)(lambda c: rocks(c, 8, 8, (160, 134, 106), "city5_3", gap=.7, bevel=5, warp=1.2, tint=.22))
tex("rock1_2", 128, 128)(lambda c: rocks(c, 9, 8, (146, 122, 60), "city5_3", gap=.8, bevel=5, warp=1.2, tint=.24))
tex("rock07", 128, 128)(lambda c: rocks(c, 7, 7, (134, 112, 82), "city5_3", gap=.8, bevel=5, warp=1.2, tint=.2))
tex("flmt_sr_mp1a")(lambda c: tread(c, (114, 94, 74), 8, (3.4, 1.0), .1))


def niche(c, boxes):  # openings sunk in rough plaster
    speckle(c, (150, 122, 90), (124, 100, 74), 7)
    c.height += c.noise(4) * .25
    for x, y, w, h in boxes:
        on = np.clip(c.rect(x, y, w, h, 2) * c.k / 10, 0, 1)
        c.height -= on * 4
        c.color *= (1 - .5 * on)[..., None]


tex("green2_1", 64, 128)(lambda c: niche(c, [(15, 16, 34, 82)]))
tex("green2_3", 64, 128)(lambda c: niche(c, [(14, y, 36, 16) for y in (8, 40, 72, 104)]))
tex("jf_plat1")(lambda c: (c.fill((60, 40, 26), c.grain("metal2_2")), [c.fill((150, 88, 48), c.grain("metal2_2"), plate(c, *b, 1.4, .6, .3)) for i in range(16) for b in ((4 * i + .8, -8, 1.6, 80), (-8, 4 * i + .8, 80, 1.6))]))
tex("jf_rust02")(lambda c: (rusty(c, (128, 108, 62), .2, 1), c.fill((70, 96, 66), None, np.clip(c.noise(8) * .4 - .2, 0, .4)), [pit(c, -8, y, 80, .9) for y in (30, 62)], ledges(c, [(31.5, 1.2, .6), (0, 1.2, .6)])))


@tex("maya2_9", 128, 128)
def _(c):  # moss and small leaves over dead ones
    d, which = c.cells(26, 26, 1.0, .5, 1.3)
    up = np.clip(d / 1.4, 0, 1)
    live = np.clip(c.noise(9) * 1.6, 0, 1)
    c.height += np.sqrt(up * (2 - up)) * (1.2 + 1.6 * live)
    v = c.each(which, .35) * (.55 + .45 * up)
    c.fill((112, 88, 58), v)
    c.fill((128, 134, 50), v, live * .85)


tex("metl10_2", 128, 128)(lambda c: bolted(c, (132, 110, 80), True))
tex("e2u3metal2_2", 128, 128)(lambda c: bolted(c, (130, 108, 78)))
tex("rtex254", 64, 128)(lambda c: masonry(c, uneven(c, 14, 17, 64, 128), (166, 132, 114), "city5_3", gap=.9, bevel=1.0, rough=.35, pits=.35, tint=.12, mortar=.4))
tex("rtex331", 64, 128)(lambda c: masonry(c, [(0, 0, 64, 64), (0, 64, 64, 64)], (164, 130, 98), "city5_3", gap=3, bevel=3, rough=.2, pits=.5, tint=.05, mortar=.25))
tex("rtex328")(lambda c: masonry(c, [(0, 0, 64, 31), (-32, 31, 64, 33), (32, 31, 64, 33)], (164, 130, 98), "city5_3", gap=2, bevel=2.4, rough=.2, pits=.5, tint=.05, mortar=.25))


@tex("sfloor1_3")
def _(c):  # four pale plates, square studs down their sides
    grid(c, 2, (182, 152, 134), .9, .08)
    for ox in (0, 32):
        for y in (4, 11, 19, 27, 36, 43, 51, 59):
            for x in (3, 25):
                c.fill((150, 118, 100), c.grain("metal2_2"), plate(c, ox + x, y, 3, 2.4, 1.0, .5, .3))


tex("sfloor4_6")(lambda c: (tread(c, (142, 94, 60), 4, (1.8, .7), .2), [pit(c, *b) for b in ((-8, 31.5, 80, 1), (31.5, -8, 1, 80), (-8, -.5, 80, 1), (-.5, -8, 1, 80))]))
tex("so_b6b", 128, 128)(lambda c: masonry(c, bond(8, 8, 128, 128, 0), (172, 128, 76), "city5_3", gap=1.0, bevel=.8, rough=.15, pits=.3, tint=.07, mortar=.35, amount=.6))
tex("so_s1c", 128, 128)(lambda c: masonry(c, uneven(c, 8, 34), (116, 106, 92), "city5_3", gap=1.0, bevel=1.0, rough=.4, pits=.5, tint=.08, mortar=.35, amount=.8))
tex("wmcs1b", 128, 128)(lambda c: masonry(c, uneven(c, 12, 17), (138, 106, 74), "city5_3", gap=.8, bevel=.8, rough=.4, pits=.5, tint=.22, mortar=.35, amount=.8))
tex("wall3_4")(lambda c: masonry(c, bond(4, 4), (166, 134, 108), "city5_3", gap=2.6, bevel=2.0, rough=.4, pits=.4, tint=.08, mortar=.35))


def columns(c, x0, x1, n):  # our own marks, one column beside the other
    w = (x1 - x0) / n
    for i in range(n):
        pit(c, x0 + w * i - .3, -8, .6, c.h + 16)
        for j in range(12):
            y, k, x = c.h / 12 * j + 1.5, int(c.rng.integers(4)), x0 + w * i + w * .22
            for a, b, p, q in (((0, 0, 1, .16), (.4, .2, .2, .7)), ((0, 0, .2, .8), (.8, 0, .2, .8), (0, .4, 1, .16)), ((0, .1, 1, .16), (0, .45, 1, .16)), ((.1, 0, .8, .2), (.1, .5, .8, .2), (.4, .2, .2, .3)))[k]:
                on = np.clip(c.rect(x + a * w * .56, y + b * 8, p * w * .56, q * 8, .2) * c.k / 4, 0, 1)
                c.height -= on * 1.1
                c.color *= (1 - .45 * on)[..., None]


tex("so_s8d", 128, 128)(lambda c: (speckle(c, (168, 124, 68), (138, 100, 54), 6), columns(c, 0, 128, 8)))
tex("so_v64_p", 32, 128)(lambda c: (speckle(c, (164, 122, 68), (136, 100, 54), 6), columns(c, 9, 23, 1), [(cover(c, x, -8, 7, 144), c.fill((92, 98, 142), c.grain("city5_3"), plate(c, x, -8, 7, 144, 1.8, 1.2, .3))) for x in (1, 24)]))


@tex("so_wg2a", 128, 128)
def _(c):  # a lattice of iron before the dark
    c.fill((46, 34, 28), c.grain("city5_3"))
    for i in range(8):
        for b in ((16 * i - 1.4, -8, 2.8, 144), (-8, 16 * i - 1.4, 144, 2.8)):
            c.fill((132, 124, 106), c.grain("metal2_2"), plate(c, *b, 2.2, .8, .3))


@tex("wrcka1x", 128, 128)
def _(c):  # a cliff in thin leaning shelves
    saw = (c.noise(30, .5, 3) * .75 + c.noise(5, .5, 2.4) * .06 + 40) % 1
    c.height += saw * 3 + c.noise(4) * .35 + c.noise(1.5, rough=1.2) * .15
    c.fill((138, 112, 74), c.grain("city5_3") * (.6 + .5 * saw))
    c.fill((92, 108, 108), None, np.clip(c.noise(12) * .35 - .2, 0, .35))


tex("br10", 64, 128)(lambda c: (rusty(c, OLD, .15, 5), clamp(c, 0, 13, 2), clamp(c, 113, 14, 4)))
tex("br09")(lambda c: (rusty(c, OLD, .15, 5), c.rivets([(x, 3.6 + 7.1 * i) for x in (5, 59) for i in range(9)], 1.6, (124, 104, 82))))
tex("city6_7")(lambda c: masonry(c, uneven(c, 7, 15, 64, 64), (150, 126, 86), "city5_3", gap=1.8, bevel=1.8, rough=.4, pits=.4, tint=.14, mortar=.5))

@tex("steckim1_3")
def _(c):  # rusty sheet, sixteen round holes with a worn rim
    rusty(c, (140, 104, 76), .25, 1)
    for y in range(8, 64, 16):
        for x in range(8, 64, 16):
            d = (5.4 - np.hypot(c.wrap(c.x - x, c.w), c.wrap(c.y - y, c.h))) * c.k
            rim, hole = np.clip(d / 2 + .5, 0, 1), np.clip((d - 1.4 * c.k) / 2 + .5, 0, 1)
            c.fill((168, 162, 152), c.grain("metal2_2"), rim)
            c.height += rim * .8 - hole * 4
            c.color *= (1 - .96 * hole)[..., None]


# cpm3a and boom
BARE = (150, 150, 148)


def sheet(c, seams, ribs=()):  # a bare concrete sheet: long joints, notches down both sides
    concrete(c, BARE, .3, .2)
    for y in seams:
        pit(c, -8, y, c.w + 16, .9)
    ledges(c, ribs)
    for y in (c.h * .22, c.h * .78):
        for x in (0, c.w - 3):
            pit(c, x, y - 5, 3, 10)


tex("base_wall", 256, 256)(lambda c: sheet(c, (22, 86, 118, 160, 230), [(88, 28, 1.0)]))
tex("base_small", 256, 256)(lambda c: sheet(c, (18, 92, 182, 244)))
tex("base_grooved", 256, 128)(lambda c: (sheet(c, (4, 122)), [pit(c, -8, y, 272, 1.1) for y in range(10, 120, 5)]))
tex("e8_base1c", 256, 256)(lambda c: speckle(c, (122, 122, 122), (100, 100, 102), 6))
tex("e8base_blue", 256, 256)(lambda c: speckle(c, (84, 84, 150), (66, 66, 124), 9))
tex("kceil0")(lambda c: (speckle(c, (142, 108, 80), (104, 78, 56), 4), c.height.__iadd__(c.noise(3) * .4)))
tex("column1_4")(lambda c: (speckle(c, (160, 108, 70), (132, 88, 56), 4), c.height.__iadd__(c.noise(2.4) * .25)))
tex("flr_tmtl", 128, 128)(lambda c: lozenges(c, (134, 132, 124), 12.8))
tex("flr_tmtl_drk", 128, 128)(lambda c: lozenges(c, (100, 106, 88), 12.8))
tex("stepside_con", 128, 16)(lambda c: (concrete(c, BARE, .3, .2), ledges(c, [(0, 5, 1.6)]), pit(c, -8, 5.4, 144, 1.2)))


def standing(c, tone, painted=False):  # standing openings along a sheet
    c.fill(tone, c.grain("metal2_2"))
    c.height += c.noise(4) * .2
    if painted:
        c.fill((190, 128, 44), c.grain("metal2_2"), np.clip((np.sin((c.x + c.y) * 2 * np.pi / 16) * 3 + .5), 0, 1) * .85)
    ledges(c, [(0, 6, 1.2), (58, 6, 1.2)])
    for i in range(16):
        pit(c, 16 * i + 4, 9, 8, 46)


tex("e8mtltrim1b", 256, 64)(lambda c: standing(c, (122, 122, 120)))
tex("e8wrntrim2b", 256, 64)(lambda c: standing(c, (132, 130, 126), True))


@tex("e8support06b", 64, 256)
def _(c):  # a post, rungs down its middle, rivets on both edges
    c.fill((126, 126, 124), c.grain("metal2_2"))
    c.height += c.noise(4) * .2
    for x in (14, 48.8):
        pit(c, x, -8, 1.2, 272)
    for i in range(16):
        pit(c, 19, 16 * i + 3, 26, 10)
    c.rivets([(x, 16 + 32 * i) for x in (7, 57) for i in range(8)], 2.0, (140, 140, 136))


@tex("e8trimlight2_bl", 256, 64)
def _(c):  # a tube of blue light between dark ledges
    c.fill((40, 40, 48), c.grain("metal2_2"))
    ledges(c, [(2, 8, 1.2), (54, 8, 1.2)])
    pit(c, -8, 18, 272, 28)
    cover(c, -8, 22, 272, 20)
    c.fill((96, 104, 250), 1.15 - np.abs(c.y - 32) / 22, np.clip(c.rect(-8, 22, 272, 20) * c.k / 2 + .5, 0, 1))


def banner(c, tone):  # boom's halls: a painted band between plaster and stone
    concrete(c, (178, 150, 128), .3, .2)
    for y in (0, 98):
        on = plate(c, -8, y, 144, 30, 2.4, 1.2, .3)
        c.fill((140, 114, 66), c.grain("city5_3"), on)
    c.rivets([(x, y) for x in (17.5, 36, 54.5, 73, 91.5, 110) for y in (21, 106)], 2.6, (112, 88, 54))
    on = plate(c, -8, 51, 144, 26, 1.0, .8, .3)
    c.fill(tone, c.grain("metal2_2") * np.clip(1 + c.noise(5) * .06, .7, 1.2), on)


tex("ctfbbs3", 128, 128)(lambda c: banner(c, (76, 80, 164)))
tex("ctfrbs3", 128, 128)(lambda c: banner(c, (176, 18, 14)))
tex("metal2", 64, 128)(lambda c: (rusty(c, (120, 112, 84), .12, 5), [pit(c, *b) for b in ((31.5, -8, 1, 144), (-8, 63.5, 80, 1), (-.5, -8, 1, 144), (-8, -.5, 80, 1))],
                                  c.rivets([(x, y + 64 * j) for x in (5, 26.5, 37.5, 59) for y in (6, 23, 41, 58) for j in (0, 1)], 1.8, (132, 116, 74))))


@tex("mtl_wlkway_mid", 128, 128)
def _(c):  # a grating held in a frame
    rusty(c, (132, 102, 78), .15, 1)
    pit(c, 7, 7, 114, 114)
    for i in range(19):
        at = 10 + 6 * i
        for b in ((at - .7, 7, 1.4, 114), (7, at - .7, 114, 1.4)):
            c.fill((112, 84, 62), c.grain("metal2_2"), plate(c, *b, 1.6, .6, .3))


@tex("sfloor1_1")
def _(c):
    grid(c, 2, (134, 122, 112), .9, .08)
    c.fill((158, 96, 54), None, np.clip(c.noise(5) * .35 - .1, 0, .5))
    for ox in (0, 32):
        for y in (4, 11, 19, 27, 36, 43, 51, 59):
            for x in (3, 25):
                c.fill((104, 90, 80), c.grain("metal2_2"), plate(c, ox + x, y, 3, 2.4, 1.0, .5, .3))


@tex("street3", 128, 128)
def _(c):  # tar, two yellow lines
    speckle(c, (96, 96, 94), (78, 78, 78), 5)
    c.height += c.noise(1.2, rough=1.1) * .25
    c.fill((14, 14, 14), None, np.clip(c.rect(-8, 53, 144, 13) * c.k / 2 + .5, 0, 1))
    for y in (45, 65):
        c.fill((196, 160, 22), c.grain("city5_3"), np.clip(c.rect(-8, y, 144, 9, .3) * c.k / 2 + .5, 0, 1) * np.clip(1.0 - c.noise(2) * .12, .6, 1))


def wedge(c, tone):  # a riveted plate, narrow at the foot, over ribbed walls
    c.fill((168, 142, 124), c.grain("metal2_2") * (1 + .14 * np.sin(c.x * 2 * np.pi / 4)))
    half = np.interp(c.y, (0, 16, 106, 116, 128), (64, 60, 30, 64, 64))
    on = np.clip((half - np.abs(c.x - 64)) * c.k / 6, 0, 1)
    c.height += on * 2.2 + c.noise(3) * .15
    c.fill(tone, c.grain("metal2_2"), on)
    ledges(c, [(0, 5, 1.0), (122, 6, 1.0)])
    c.rivets([(64 + s * (52 - 5.2 * i), 27 + 11 * i) for s in (-1, 1) for i in range(8)], 2.3, tone)


@tex("sym02_2", 128, 128)
def _(c):
    wedge(c, (166, 84, 52))
    for y, w in ((36, 44), (52, 30), (68, 16)):  # our own mark: three bars, one shorter than the other
        pit(c, 64 - w / 2, y, w, 7)


@tex("tech_wall_22", 128, 128)
def _(c):
    wedge(c, (132, 108, 60))
    c.fill((16, 13, 10), None, np.clip(c.rect(52, 5, 24, 114, 1) * c.k / 2 + .5, 0, 1))
    for x in (54, 66):
        for y in (12, 67):
            on = np.clip(c.rect(x, y, 8, 46, 2) * c.k / 2 + .5, 0, 1)
            c.height *= 1 - on
            c.fill((238, 206, 104), 1 - np.abs(c.x - x - 4) / 14, on)


@tex("kbrick_ceil1", 256, 256)
def _(c):  # a round window of red glass in an iron ring
    speckle(c, (128, 88, 66), (100, 70, 52), 5)
    r, a = np.hypot(c.x - 128, c.y - 128), np.arctan2(c.y - 128, c.x - 128)
    ring = np.clip((26 - np.abs(r - 98)) * c.k / 8, 0, 1)
    c.fill((128, 128, 128), c.grain("metal2_2"), ring)
    c.height += ring * 4
    glass = np.clip((72 - r) * c.k / 4, 0, 1)
    c.fill((186, 14, 10), 1.25 - r / 110, glass)
    rib = np.clip((3.2 - np.minimum(np.abs(c.x - 128), np.abs(c.y - 128))) * c.k / 4, 0, 1) * glass
    hub = np.clip((5 - np.abs(r - 17)) * c.k / 4, 0, 1)
    bars = np.maximum(rib * (r > 15), hub)
    c.fill((132, 92, 66), c.grain("metal2_2"), bars)
    c.height += bars * 3
    c.rivets([(128 + 98 * float(np.cos(t)), 128 + 98 * float(np.sin(t))) for t in np.arange(16) * np.pi / 8 + np.pi / 16], 4, (140, 140, 138))


# speed, ll_flat, slide1/3/7, way2ez, anwalk2, end2, ztricks, chute and other little-played maps

BLUEISH = (112, 112, 150)


def brushed(c, tone, scores=14):  # plate with fine diagonal scratches
    c.fill(tone, c.grain("metal1_6", 1, 0, .8))
    c.height += c.noise(6) * .12
    for _i in range(scores):
        x, y, n = c.rng.random() * c.w, c.rng.random() * c.h, c.w * (.08 + .16 * float(c.rng.random()))
        u, v = c.wrap(c.x - x, c.w), c.wrap(c.y - y, c.h)
        on = np.exp(-((u - v) / (c.w * .008)) ** 2) * np.clip((n - np.abs(u + v)) / n * 2, 0, 1)
        c.height -= on * .3
        c.color *= (1 + .3 * on)[..., None]


def gravel(c, tone, light, size, much=.7):  # tar with stones in it
    c.fill(tone, c.grain("ground1_5", 2, 0, .6))
    on = np.clip((c.noise(size) - 1 + much) * 2, 0, 1)
    c.height += on * size * .5 + c.noise(.6, rough=1.1) * .1
    c.fill(light, c.grain("city5_3"), on * .8)


def strata(c, tone, seams, wide=6, deep=1.6):  # rock split in lying layers
    s = c.w / 128
    n = c.noise(26 * s, .22, 3) + .5 * c.noise(12 * s, .3, 3)
    c.height += (np.abs(n) * deep * 1.8 + c.noise(9 * s, .6, 2.4) * .7) * s + c.noise(1.2, rough=1.2) * .15
    c.fill(tone, c.grain("city5_3", 1, 0, .7) * (1 + .12 * c.noise(12)))
    c.fill(seams, c.grain("metal2_2"), np.clip(1 - np.abs(n) * wide, 0, .8))


def dirt(c, tone, bumps=1.0):
    s = c.w / 128
    c.height += (c.noise(11 * s, 1, 3.2) * 1.8 + c.noise(4 * s, 1, 2.8) * .5) * bumps * s + c.noise(1, rough=1.2) * .1
    c.fill(tone, c.grain("ground1_5", 1, 0, .5) * (1 + .1 * c.noise(7)))


def shingles(c, tone, n, rows):  # rounded slates, each row over the one below
    a, b = c.w / n, c.h / rows
    c.fill([v * .3 for v in tone])
    for j in range(rows):
        for i in range(n):
            t = 1 + (float(c.rng.random()) - .5) * .4
            on = np.clip(c.rect((i + .5 * (j % 2)) * a + a * .04, j * b, a * .92, b * .95, a * .3) * c.k / 2 + .5, 0, 1)
            c.height = c.height * (1 - on) + on * (.5 + 1.6 * ((c.y - j * b) % c.h) / b)
            c.fill([v * t for v in tone], c.grain("city5_3", 1, 0, .6), on)


tex("city4_5")(lambda c: masonry(c, [(0, 0, 32, 16), (32, 0, 16, 16), (48, 0, 16, 16), (0, 16, 16, 32), (16, 16, 48, 16), (16, 32, 16, 16), (32, 32, 32, 16), (0, 48, 16, 16), (16, 48, 48, 16)], (104, 104, 134), gap=1.4, bevel=1.2))
tex("city6_8")(lambda c: rocks(c, 5, 8, (150, 122, 78), warp=.5, jitter=.6))
tex("city8_2")(lambda c: rocks(c, 5, 8, (140, 124, 52), warp=.5, jitter=.6))
tex("uwall1_2")(lambda c: rocks(c, 6, 9, (142, 108, 54), gap=.8, bevel=2.6, jitter=1.0, warp=.7, mortar=.2))
tex("wmet3_3")(lambda c: brushed(c, BLUEISH))
tex("wmet3_4")(lambda c: (brushed(c, BLUEISH), pit(c, 14.5, -8, 1.2, 80), c.fill((150, 150, 190), None, plate(c, 47.5, -8, 1.2, 80, .8, .3, .1))))
tex("metal3_2")(lambda c: (brushed(c, BLUEISH), c.fill(BLUEISH, c.grain("metal1_6"), plate(c, 8, 8, 48, 48, 1.4, 1.0, .5)), plate(c, 11, 11, 42, 42, -1.0, 1.0, .5)))
tex("asphalt", 128, 128)(lambda c: gravel(c, (52, 52, 56), (126, 126, 140), 2.6))
tex("street1", 128, 128)(lambda c: gravel(c, (100, 100, 100), (140, 140, 140), .9, .5))
tex("so_dirt3", 128, 128)(lambda c: dirt(c, (150, 130, 113)))
tex("rrock1_2", 128, 128)(lambda c: strata(c, (138, 124, 108), (134, 92, 62), 5))
tex("cliff_19_blk1", 512, 512)(lambda c: strata(c, (130, 124, 124), (74, 70, 72), 4))
tex("cliff_20_sand2", 512, 512)(lambda c: strata(c, (128, 116, 112), (168, 78, 52), 4))
tex("mmetal1_1")(lambda c: (rusty(c, (112, 94, 72), .5, 2), ledges(c, [(0, 2, 1.0)]), c.rivets([(4, 6), (60, 6), (4, 60), (60, 60)], 1.4, (120, 104, 88))))
tex("metal1_1")(lambda c: rusty(c, (128, 100, 58), .15, 1))
tex("rock3_8#")(lambda c: wood(c, [0, 9, 17, 27, 34, 45, 54], (150, 104, 62), joints=[(0, 18), (1, 44), (2, 9), (3, 33), (4, 52), (5, 24), (6, 40)], tint=.3))
tex("techtrim2_blk1", 512, 512)(lambda c: (rusty(c, (132, 122, 116), .15, 1), ledges(c, [(4, 26, 5), (40, 40, 3), (96, 8, 6), (116, 90, 2.5), (222, 10, 6), (244, 130, 2.5), (388, 90, 3), (490, 14, 6)])))
tex("stone_blck2_18", 512, 512)(lambda c: masonry(c, uneven(c, 16, 74, 512, 512), GREY, gap=4, bevel=4, rough=1.2, pits=1.2, tint=.14, mortar=.35))
tex("stone_blck_3", 512, 512)(lambda c: masonry(c, uneven(c, 22, 38, 512, 512), GREY, gap=4, bevel=5, rough=1.5, pits=1.2, tint=.2, mortar=.25))
tex("stone_blck2_c2", 512, 512)(lambda c: concrete(c, GREY, .2, .15))
tex("roofc1_rblck04", 512, 512)(lambda c: shingles(c, (140, 130, 124), 24, 22))
tex("e1u2pillar1_1")(lambda c: (rusty(c, (106, 98, 98), .1, 1), c.fill((106, 98, 98), c.grain("metal1_6"), plate(c, 2, 2, 60, 60, 1.6, 1.0, .5)), plate(c, 5, 5, 54, 54, -1.0, .6, .3), c.rivets([(x, y) for x in (6, 58) for y in (8, 20, 32, 44, 56)], 1.5, (120, 112, 110))))
tex("wallpanel_2", 256, 128)(lambda c: (rusty(c, (106, 100, 104), .1, 1), [plate(c, x + .8, .8, 62.4, 126.4, 1.2, 1.0, 1) for x in (0, 64, 128, 192)]))
tex("bigblock1", 128, 128)(lambda c: masonry(c, bond(2, 2, 128, 128), (148, 118, 92), gap=2.4, bevel=2.0, rough=.6, pits=.7, mortar=.3))
tex("lgmetal2", 320, 192)(lambda c: tread(c, (124, 114, 96), 8))
tex("pitted_rust3", 128, 128)(lambda c: (rusty(c, (134, 100, 80), .7, 1), setattr(c, "height", c.height - np.clip(c.noise(1.4) - .6, 0, 1.2) * .8)))
tex("grnbrick1", 128, 128)(lambda c: masonry(c, bond(4, 2, 128, 128), (132, 102, 58), gap=2.0, bevel=1.4, rough=.5, pits=.5))
tex("wizmet1_5")(lambda c: rusty(c, (132, 104, 66), .4, 6))
tex("pow2_1", 128, 128)(lambda c: machined(c, (124, 102, 84)))
tex("wstone1_2")(lambda c: (concrete(c, GREY, .3, .15), setattr(c, "height", c.height - np.clip(c.noise(1.3) - 1.2, 0, 1) * 1.6)))
tex("102", 128, 128)(lambda c: masonry(c, uneven(c, 9, 22), (116, 124, 120), gap=1.0, bevel=.9, rough=.7, pits=.5, tint=.22, mortar=.5))
tex("iktkfl03m")(lambda c: (rusty(c, (92, 112, 116), 0, 1), ledges(c, [(2 + 7.75 * i, 4.6, 1.2) for i in range(8)]), pit(c, -8, 31, 80, 1.4)))
tex("rock1_1", 128, 128)(lambda c: (dirt(c, (156, 108, 72), .7), c.fill((116, 98, 54), c.grain("ground1_5"), np.clip(c.noise(3) * .5, 0, .6))))
tex("bs04r2_", 128, 128)(lambda c: concrete(c, (156, 120, 90), .5, .2))
tex("aardfflrbr256_1", 128, 128)(lambda c: masonry(c, uneven(c, 10, 34), (142, 108, 76), gap=2.6, bevel=1.8, rough=.7, pits=.5, tint=.2, mortar=.3))


@tex("elwall2_4")
def _(c):  # broken slabs over embers
    rocks(c, 4, 4, (156, 108, 60), gap=1.0, bevel=1.6, jitter=.7, warp=.3)
    c.fill((150, 14, 8), None, np.clip(.7 - c.height, 0, 1) * .8)


@tex("ll_floor")
def _(c):  # a chequer of tiles
    grid(c, 8, (200, 146, 74), .5, .06)
    dark = ((c.x // 8 + c.y // 8) % 2 == 1)
    c.color *= np.where(dark, .3, 1)[..., None] * np.where(dark[..., None], (1, .25, .25), 1)


@tex("ground_wht04", 1024, 1024)
def _(c):  # snow with the ground coming through
    dirt(c, (172, 146, 136), 1)
    snow = np.clip(c.noise(90, 1, 3.4) * 1.6 + c.noise(20, 1, 2.6) * .5 + .4, 0, 1)
    c.height += snow * 5
    c.fill((226, 226, 230), 1 + .04 * c.noise(5), snow)


@tex("street2", 128, 128)
def _(c):
    gravel(c, (100, 100, 100), (140, 140, 140), .9, .5)
    worn = np.clip(c.rect(27, 52, 70, 12, 1) * c.k / 2 + .5, 0, 1) * np.clip(1.3 - .4 * np.abs(c.noise(1.5)), 0, 1)
    c.fill((214, 178, 20), c.grain("ground1_5", 1, 0, .4), worn * .95)


@tex("warn1")
def _(c):
    c.height += c.noise(5) * .1
    band = np.clip(np.abs(c.wrap(c.x + c.y - 64, 64)) - 10, -1, 1) * .5 + .5
    c.fill((24, 20, 14), c.grain("metal1_6"))
    c.fill((232, 206, 24), c.grain("metal1_6", 1, 0, .5), band * np.clip(1.25 - .3 * np.abs(c.noise(1.6)), 0, 1))


def barrels(c, rows, tone):  # rounded steel plates between straps
    c.fill([v * .5 for v in tone], c.grain("metal2_2"))
    for y, h in rows:
        for x in (0, 32, 64, 96):
            on = plate(c, x + 1, y + 1, 30, h - 2, .6, 1, 2)
            c.height += on * 2.4 * np.sqrt(np.clip(1 - (c.wrap(c.x - x - 16, 128) / 16) ** 2, 0, 1))
            c.fill(tone, c.grain("metal1_6", 1, 0, .8), on)
    c.fill((176, 104, 62), c.grain("metal2_2"), np.clip(c.noise(3, 7) * .6 - .2, 0, .8))


tex("dwall1", 128, 128)(lambda c: barrels(c, [(0, 12), (12, 34), (46, 12), (58, 12), (70, 42), (112, 16)], (158, 150, 144)))


@tex("dwall2", 128, 128)
def _(c):  # ribbed sheet, two high, under a rail with teeth
    c.height += np.abs(np.sin(c.x * np.pi / 8)) * 1.8
    c.fill((154, 122, 98), c.grain("metal2_2") * (1 + .1 * c.noise(3, 7)))
    ledges(c, [(14, 5, 3), (72, 3, 3)])
    teethrow(c, 6, 8, 8, 7)


# anwalk2, hohoho2, mvdsv-kg, schduel, sacredb1, doomed, hippos, zed2, pkeg and way2ez2


def snowed(c, much=.5):  # snow left in what lies low
    low = np.clip((c.blur(c.height, 9) - c.height) * .6 + much, 0, 1)
    c.fill((222, 224, 230), None, low * np.clip(.8 + .4 * c.noise(12, 1, 2.6), 0, 1))


def shattered(c, tone, n, deep=2.0):  # one stone broken in large pieces
    s = c.w / 128
    d, which = c.cells(n, n, 1.0, .5, 1.4)
    line = np.exp(-(d / (.5 * s)) ** 2)
    c.height += c.noise(6 * s, 1, 2.6) * .4 * s + c.noise(1.2, rough=1.2) * .12 + (c.each(which, 1) - 1) * .6 * s - line * deep * s * .6
    c.fill(tone, c.grain("city5_3", 1, 0, .7) * c.each(which, .1) * (1 - .6 * line))


def riveted(c, tone, rows, points):  # rusted sheets one over the other
    rusty(c, tone, .5, 4)
    ledges(c, [(y, 1.6, 1.4) for y in rows])
    c.rivets(points, 1.3, tone)


NIGHT, SANDY = (122, 126, 124), (160, 114, 58)

tex("stone_blck2_t7", 512, 512)(lambda c: (concrete(c, GREY, .2, .2), ledges(c, [(6, 14, 5), (26, 40, 3), (78, 16, 6), (188, 14, 6), (208, 22, 3), (416, 14, 6), (478, 10, 4)]), [pit(c, x, 236, 2, 178) for x in range(30, 512, 60)]))
tex("stone_blck_t7", 512, 512)(lambda c: (concrete(c, (134, 134, 138), .2, .2), ledges(c, [(6, 14, 5), (26, 40, 3), (78, 16, 6), (188, 14, 6), (208, 22, 3), (416, 14, 6), (478, 10, 4)]), [pit(c, x, 100, 2, 86) for x in range(20, 512, 40)]))
tex("stone_blck_7", 512, 512)(lambda c: masonry(c, uneven(c, 38, 34, 512, 512), (134, 134, 138), gap=3, bevel=3, rough=1.0, pits=.8, tint=.18, mortar=.3))
tex("stone_blck2_14", 512, 512)(lambda c: rocks(c, 18, 24, GREY, gap=3, bevel=5, warp=2, jitter=.7))
tex("stone_blck2_c3", 512, 512)(lambda c: shattered(c, GREY, 5))
tex("stn_c08_blk1", 512, 512)(lambda c: shattered(c, (136, 126, 124), 5))
tex("stn_f10_gry2b", 512, 512)(lambda c: shattered(c, (156, 142, 134), 6))
tex("stn_c05_snow3b", 512, 512)(lambda c: (rocks(c, 13, 13, (140, 136, 138), gap=5, bevel=6, warp=1, jitter=.6), snowed(c, .1)))
tex("stn_w07_snow4b", 512, 512)(lambda c: (masonry(c, uneven(c, 16, 70, 512, 512), (150, 112, 82), gap=6, bevel=5, rough=1.8, pits=1.2, tint=.2, mortar=.6), snowed(c, .1)))
tex("cliff_27_sand2", 512, 512)(lambda c: strata(c, (136, 124, 120), (170, 76, 52), 4))
tex("woodc1_fdark03", 512, 512)(lambda c: wood(c, range(0, 512, 32), (146, 98, 92), gap=2, turn=True, tint=.18, joints=[(i, 128 + 256 * (i % 2)) for i in range(16)]))
tex("so_dirt4", 128, 128)(lambda c: dirt(c, (164, 120, 68)))
tex("so_s4b", 128, 128)(lambda c: masonry(c, [(0, 0, 64, 64), (64, 0, 64, 64), (-32, 64, 64, 64), (32, 64, 64, 64)], SANDY, gap=1.8, bevel=1.6, rough=.4, pits=.4, mortar=.3))
tex("so_s3b", 128, 128)(lambda c: masonry(c, bond(4, 2, 128, 128), SANDY, gap=1.8, bevel=1.6, rough=.4, pits=.4, mortar=.3))
tex("so_s8b", 128, 128)(lambda c: masonry(c, [(32 * i, 0, 32, 128) for i in range(4)], SANDY, gap=1.8, bevel=1.6, rough=.4, pits=.4, mortar=.3))
tex("so_v12_o", 64, 128)(lambda c: (masonry(c, [(8 + 16 * i, 32 * j, 16, 32) for i in range(3) for j in range(4)], SANDY, gap=1.4, bevel=1.2, mortar=.3), c.fill((140, 26, 18), c.grain("metal2_2"), np.maximum(plate(c, -7, -8, 14, 144, 1.8, 1, .5), 0))))
tex("so_chess", 128, 128)(lambda c: (grid(c, 4, (112, 98, 92), 1.4, .12), c.fill((78, 82, 128), c.grain("city5_3"), ((c.x // 32 + c.y // 32) % 2 == 1) * .8 * np.clip(c.height, 0, 1))))
tex("so_s7d", 128, 128)(lambda c: (rusty(c, (92, 96, 124), .1, 6), setattr(c, "height", c.height + np.abs(np.sin(c.x * np.pi / 6)) * 1.2), ledges(c, [(0, 6, 2.6), (62, 5, 2.6), (122, 6, 2.6)])))
tex("rocks21_1", 256, 128)(lambda c: (shattered(c, (138, 118, 100), 9, 3), c.fill((88, 92, 170), None, np.clip(c.noise(5, 1, 2.6) - 1.3, 0, .8))))
tex("j_metpan04")(lambda c: (rusty(c, (126, 94, 66), .35, 3), plate(c, 1, 1, 62, 62, 1.2, 1, .6)))
tex("j_brickw01p", 256, 256)(lambda c: (masonry(c, bond(32, 8, 256, 256), (118, 104, 60), gap=1.2, bevel=1, rough=.4, tint=.2, mortar=.3), ledges(c, [(0, 6, 3), (248, 8, 3)])))
tex("florr2_5")(lambda c: rusty(c, (126, 98, 70), .3, 5))
tex("rtnick2c", 128, 128)(lambda c: masonry(c, bond(4, 2, 128, 128), (144, 100, 54), gap=2.6, bevel=2.0, rough=.7, pits=.7, tint=.2, mortar=.25))
tex("klabt0", 128, 128)(lambda c: rusty(c, (142, 122, 102), .2, 2))
tex("palmet3_1", 128, 128)(lambda c: (rusty(c, (150, 116, 78), .2, 1), setattr(c, "height", c.height - np.clip(c.noise(1.8) - .9, 0, 1) * .8)))
tex("pl-rng_l1_88", 128, 128)(lambda c: concrete(c, (150, 116, 88), .3, .2))
tex("meee", 128, 128)(lambda c: (rusty(c, (142, 112, 80), .35, 4), ledges(c, [(0, 5, 2.4), (6, 10, 1.4), (17, 3, 2.4), (122, 6, 2.0)])))
tex("bs08r2_", 128, 128)(lambda c: (rusty(c, (146, 116, 88), .15, 1), setattr(c, "height", c.height + np.sin(c.y * np.pi / 2) * .5)))
tex("mt_sr_mp1a")(lambda c: tread(c, (120, 96, 72), 8, rust=.2))
tex("floor1")(lambda c: lozenges(c, (128, 98, 74), 8))
tex("ceiling2")(lambda c: (rusty(c, (142, 108, 84), .1, 1), [ledges(c, [(y, 3, 2)]) for y in (0, 61)], c.fill((142, 108, 84), c.grain("metal2_2"), plate(c, 5, 5, 54, 54, 2.2, 3, 12))))
tex("grn_flr_flr")(lambda c: (grid(c, 2, (158, 122, 92), 1.0, 0), c.fill((62, 44, 34), c.grain("city5_3"), ((c.x // 32 + c.y // 32) % 2 == 0) * np.clip(c.height, 0, 1))))
tex("fgsfloor", 128, 128)(lambda c: (rusty(c, (146, 114, 90), .1, 1), [plate(c, x + 2, y + 2, 60, 60, 1.5, 1.2, 1) for x in (0, 64) for y in (0, 64)]))
tex("fgsfloofgsflo_2", 256, 64)(lambda c: (rusty(c, (112, 110, 104), .1, 1), ledges(c, [(0, 9, 2), (56, 8, 2)])))
tex("e1u1wgrate1_4")(lambda c: (rusty(c, (116, 106, 100), .3, 1), c.rivets([(3, 8 * j + 4) for j in range(8)] + [(61, 8 * j + 4) for j in range(8)], 1.1), [pit(c, x, 8 * j + 6.5, w, 3) for j in range(7) for x, w in (((8, 10), (28, 28)) if j % 2 == 0 else ((8, 28), (46, 10)))]))
tex("101", 128, 128)(lambda c: (masonry(c, uneven(c, 9, 22), (116, 124, 120), gap=1.0, bevel=.9, rough=.7, pits=.5, tint=.22, mortar=.5), ledges(c, [(2, 12, 3), (18, 8, 4), (30, 10, 3), (44, 5, 4)])))
tex("072", 128, 128)(lambda c: masonry(c, uneven(c, 11, 22), (122, 124, 124), gap=1.4, bevel=1.4, rough=.8, pits=.5, tint=.2, mortar=.3))
tex("073", 128, 128)(lambda c: masonry(c, uneven(c, 10, 22), (122, 126, 126), gap=.7, bevel=.8, rough=.7, pits=.5, tint=.14, mortar=.55))
tex("148", 128, 128)(lambda c: (rusty(c, (120, 78, 58), .5, 1), c.fill((108, 116, 110), c.grain("metal1_6"), np.clip(c.noise(7, 1, 2) - .6, 0, .7))))
tex("163", 128, 128)(lambda c: masonry(c, [(12.8 * i + 6.4 * (j % 2), 16 * j, 12.8, 16) for j in range(8) for i in range(10)], (136, 116, 98), "metal2_2", gap=.8, bevel=.8, tint=.3, mortar=.2))
tex("br05b", 64, 128)(lambda c: riveted(c, (122, 90, 62), range(0, 128, 16), row(4, 4, 60, 4, 8) + row(4, 124, 60, 124, 8)))
tex("br05d", 64, 128)(lambda c: riveted(c, (122, 94, 62), range(0, 128, 16), [(8 * i + 4, 16 * j + 9) for i in range(8) for j in range(8)]))
tex("br07", 64, 128)(lambda c: riveted(c, (124, 92, 62), range(0, 128, 16), row(8, 9, 56, 9, 4) + row(4, 124, 60, 124, 8)))
tex("z2_lamp", 128, 128)(lambda c: (rusty(c, (112, 86, 58), .4, 1), c.fill((250, 250, 235), None, np.clip((4 - np.hypot(c.x - 8, c.y - 8)) * c.k / 3, 0, 1))))
tex("c1")(lambda c: rusty(c, (200, 10, 8), 0, 1))
tex("c2")(lambda c: rusty(c, (92, 92, 196), 0, 1))
tex("c4")(lambda c: rusty(c, (176, 176, 20), 0, 1))
tex("aardfflrbr256_2", 128, 128)(lambda c: masonry(c, bond(4, 3, 128, 128, .4), (146, 110, 64), gap=3.4, bevel=3, rough=.9, pits=.6, mortar=.2))
tex("woodf", 128, 128)(lambda c: wood(c, range(0, 128, 16), (134, 98, 54), joints=[(i, 37 * i % 128) for i in range(8)]))
tex("wall06", 128, 128)(lambda c: shattered(c, NIGHT, 5, 1.2))
tex("wall02", 128, 128)(lambda c: (masonry(c, uneven(c, 8, 20), NIGHT, gap=1, bevel=1, rough=.5, tint=.18, mortar=.4), ledges(c, [(0, 3, 2)])))
tex("wall01", 128, 128)(lambda c: (masonry(c, uneven(c, 8, 20), NIGHT, gap=1, bevel=1, rough=.6, tint=.18, mortar=.4), ledges(c, [(0, 9, 2.4), (12, 3, 2)]), teethrow(c, 2, 5, 16, 3), setattr(c, "color", c.color * np.clip(1.5 - c.y / 100, .35, 1)[..., None])))
tex("flr04c", 128, 128)(lambda c: rocks(c, 13, 13, (122, 114, 94), gap=1.1, bevel=1.8, jitter=.7, warp=.4))
tex("red20", 128, 128)(lambda c: (rusty(c, (142, 76, 46), .4, 4), ledges(c, [(61, 3, 1.8)]), pit(c, 30, 66, 3, 10), pit(c, 95, 66, 3, 10), ledges(c, [(0, 2, 1), (126, 2, 1)])))
tex("red01", 128, 128)(lambda c: (rusty(c, (148, 82, 48), .4, 4), ledges(c, [(0, 2, 1.2), (31, 3, 1.8), (63, 3, 1.8), (95, 3, 1.8)]), [c.fill((140, 116, 92), c.grain("metal1_6"), plate(c, x, y, 7, 13, 1.4, .8, .6)) for x, y in ((4, 44), (117, 44))]))


@tex("red18", 128, 128)
def _(c):  # a grate in four leaves, clamped to an iron cross
    rusty(c, (142, 82, 50), .3, 1)
    for x0 in (10, 72):
        for y0 in (10, 72):
            for i in range(5):
                for j in range(5):
                    pit(c, x0 + 9.4 * i + 1, y0 + 9.4 * j + 1, 6.4, 6.4)
    for box in ((60, -8, 8, 144), (-8, 60, 144, 8), (0, 0, 128, 3), (0, 125, 128, 3), (0, 0, 3, 128), (125, 0, 3, 128)):
        cover(c, *box)
        c.fill((96, 100, 98), c.grain("metal2_2"), plate(c, *box, 2, .8, .3))
    for a in (22, 42, 86, 106):
        for box in ((a - 4, 57, 8, 14), (57, a - 4, 14, 8)):
            c.fill((106, 110, 108), c.grain("metal2_2"), plate(c, *box, 1.6, .8, 1))


@tex("q1metal7_98a", 128, 128)
def _(c):  # small worn plates of two metals
    grid(c, 8, (150, 148, 140), .5, .1)
    d, which = c.cells(5, 5, 1.0, .5, 1)
    c.fill((156, 122, 100), c.grain("metal2_2"), np.clip((c.each(which, 1) - 1.1) * 2, 0, .55))


# four, lady, q3dm6ish, nacmidair, vaporize_beta103, doomed, sacredb1, toxicity_test2 and what was left of anwalk2, hohoho2, chute


def edged(c, tone, w=1.6):  # rusted plate with a raised rim
    rusty(c, tone, .3, 2)
    for box in ((0, 0, c.w, w), (0, c.h - w, c.w, w), (0, 0, w, c.h), (c.w - w, 0, w, c.h)):
        plate(c, *box, 1.2, .6, .2)


OLIVE = (126, 110, 74)

tex("114", 128, 128)(lambda c: (concrete(c, (122, 122, 130), .3, .2), setattr(c, "height", c.height + c.noise(3) * .5)))
tex("158", 128, 128)(lambda c: (concrete(c, (120, 126, 132), .3, .2), setattr(c, "height", c.height + c.noise(3) * .5)))
tex("j0", 128, 128)(lambda c: speckle(c, (150, 112, 74), (112, 84, 54), 4))
tex("wl12st1", 128, 128)(lambda c: (speckle(c, (156, 126, 104), (110, 88, 72), 5), setattr(c, "height", c.height * .6)))
tex("metalbridge06c", 128, 128)(lambda c: (speckle(c, (152, 146, 140), (166, 146, 132), 4), setattr(c, "height", c.height + c.noise(2) * .3)))
tex("goopq1metal798d")(lambda c: (rusty(c, (150, 142, 132), .1, 0), c.fill((118, 142, 130), c.grain("metal1_6"), np.clip(c.noise(7, 1, 2) - .4, 0, .7))))
tex("mt_pv_m16bb")(lambda c: (rusty(c, (112, 80, 54), .3, 0), c.fill((74, 100, 90), c.grain("metal1_6"), np.clip(c.noise(6, 1, 2) - .7, 0, .6))))
tex("fgsmetal2", 128, 128)(lambda c: brushed(c, (124, 124, 124), 10))
tex("techflat1_blk1", 512, 512)(lambda c: (c.fill((128, 126, 122), c.grain("metal1_6", 1, 0, .5)), setattr(c, "height", c.height + c.noise(20, 1, 2.6) * .3 + c.noise(2.4) * .15)))
tex("stone_blck_c2", 512, 512)(lambda c: (concrete(c, (124, 127, 130), .1, .15), setattr(c, "height", c.height + c.noise(40, 1, 3) * 1.2 + c.noise(8, 1, 2) * .3)))
tex("stone_blck_5", 512, 512)(lambda c: masonry(c, [(32 * i, 32 * j, 32, 32) for i in range(16) for j in range(16)], (124, 124, 127), gap=2, bevel=2.4, rough=.6, pits=.6, tint=.24, mortar=.4))
tex("stn_f01c_blk1", 512, 512)(lambda c: (grid(c, 8, (112, 108, 108), 2.0, .12), c.fill((176, 72, 78), c.grain("city5_3"), ((c.x // 64 + c.y // 64) % 2 == 0) * np.clip(c.height, 0, 1) * .9)))
tex("stn_f07_blk2", 512, 512)(lambda c: masonry(c, [(32 * i + (16 if j % 2 else 0), 32 * j + (0 if i % 2 else 8), 32, 32) for i in range(16) for j in range(16)], (142, 124, 116), gap=4, bevel=4, rough=.6, pits=.5, tint=.2, mortar=.3))
tex("groundsm_blck01", 512, 512)(lambda c: (dirt(c, (108, 104, 112), .8), mossy(c)))
tex("aardograss_1", 128, 128)(lambda c: (dirt(c, (136, 122, 44), .7), c.fill((96, 108, 40), c.grain("ground1_5"), np.clip(c.noise(3) * .6, 0, .8)), setattr(c, "height", c.height + c.noise(1.6) * .5)))
tex("a_1", 128, 128)(lambda c: (masonry(c, bond(8, 3, 128, 128), (164, 120, 104), gap=2.2, bevel=.7, rough=.2, pits=.2, tint=.1, mortar=1.0), brick_mix(c)))
tex("brck1", 256, 256)(lambda c: masonry(c, bond(20, 7, 256, 256), (164, 124, 84), gap=1.4, bevel=1.0, rough=.3, pits=.3, tint=.22, mortar=.35))
tex("aardfflrwv32_1")(lambda c: masonry(c, [(0, 0, 16, 32), (16, 0, 16, 16), (32, 0, 32, 16), (16, 16, 32, 16), (48, 16, 16, 32), (0, 32, 32, 16), (32, 32, 16, 32), (0, 48, 16, 16), (16, 48, 16, 16), (48, 48, 16, 16)], (150, 98, 54), gap=1.4, bevel=1.2, rough=.2, pits=.3, tint=.16, mortar=.3))
tex("aardmtile64_1r")(lambda c: (grid(c, 2, (142, 116, 52), 1.0, .08), c.fill((94, 54, 34), c.grain("metal2_2"), ((c.x // 32 + c.y // 32) % 2 == 1) * .8 * np.clip(c.height, 0, 1))))
tex("aardmmet32_1", 32, 32)(lambda c: (rusty(c, (140, 104, 60), .1, 0), c.rivets([(6, 6), (22, 6), (6, 22), (22, 22)], 1.8, (150, 112, 70))))
tex("flr2_l1_1", 128, 128)(lambda c: masonry(c, [(16 * i, 32 * j + 8 * (i * 5 % 4) + (0 if k == 0 else 24), 16, 24 if k == 0 else 8) for i in range(8) for j in range(4) for k in range(2)], (134, 134, 134), gap=.9, bevel=.8, rough=.15, pits=.3, tint=.12, mortar=.4))
tex("floor03", 128, 128)(lambda c: hexes(c, (134, 106, 98), 2, .7))
tex("flr04b", 128, 128)(lambda c: (rocks(c, 10, 8, (124, 124, 118), gap=1.0, bevel=1.5, jitter=.5, warp=.4), ledges(c, [(0, 3, 1.6), (125, 3, 1.6)])))
tex("j_brick01")(lambda c: (masonry(c, uneven(c, 10, 16, 64, 64), (74, 96, 72), gap=.8, bevel=.7, rough=.5, pits=.6, tint=.3, mortar=.3), c.fill((112, 76, 46), c.grain("metal1_6"), np.clip(c.noise(5, 1, 2) - .5, 0, .6))))
tex("j_brick01p", 256, 256)(lambda c: (masonry(c, uneven(c, 34, 16, 256, 256), (104, 92, 54), gap=.9, bevel=.8, rough=.5, tint=.26, mortar=.3), ledges(c, [(0, 5, 3), (240, 5, 2.4), (250, 6, 3)])))
tex("j_plaster01", 128, 64)(lambda c: (concrete(c, (112, 106, 72), .4, .3), c.fill((74, 104, 94), c.grain("metal1_6"), np.clip(c.noise(9, 1, 2.4) - .1, 0, .6)), ledges(c, [(0, 11, 3), (11, 2, 1.6), (59, 5, 2.6)]), [pit(c, 16 * i + 6, 4, 4, 3) for i in range(8)]))
tex("newstuc9")(lambda c: (dirt(c, (158, 124, 100), .5), ledges(c, [(0, 4, 2.4), (62, 2, 1.6)])))
tex("red15")(lambda c: (rusty(c, (150, 74, 40), .2, 1), ledges(c, [(31, 1.6, 1.4)]), cover(c, 29, -8, 6, 80), c.fill((92, 96, 94), c.grain("metal2_2"), plate(c, 29, -8, 6, 80, 1.8, .8, .3))))
tex("so_v12_q", 64, 128)(lambda c: (masonry(c, [(8 + 16 * i, 32 * j, 16, 32) for i in range(3) for j in range(4)], SANDY, gap=1.4, bevel=1.2, mortar=.3), c.fill((72, 80, 128), c.grain("metal2_2"), np.maximum(plate(c, -7, -8, 14, 144, 1.8, 1, .5), 0))))
tex("tunl2_1")(lambda c: tread(c, (134, 106, 66), 4, (1.5, .6)))
tex("tunl3_4")(lambda c: lozenges(c, (130, 98, 56), 16))
tex("grip1")(lambda c: tread(c, (128, 86, 50), 4, (1.7, .7), .2))
tex("fgsfloortrimtop", 128, 128)(lambda c: tread(c, (116, 124, 134), 4, (.9, .9)))
tex("exmetalrib01_s", 256, 256)(lambda c: (rusty(c, (116, 126, 126), 0, 0), setattr(c, "height", c.height + np.sin(c.y * np.pi / 4) * 1.0)))
tex("jr32", 128, 128)(lambda c: (rusty(c, (142, 106, 70), .2, 1), [c.fill((142, 106, 70), None, .15 * plate(c, 32 * i + 3, 8 * j + 2, 26, 4, 1.5, 1.2, 1.6)) for i in range(4) for j in range(16)]))
tex("kmalmet12", 64, 128)(lambda c: (rusty(c, (142, 112, 70), .2, 1), [pan(c, 13, 32 * j + 10, 36, 16) for j in range(4)]))
tex("mplate_blt1")(lambda c: (rusty(c, (136, 110, 80), .3, 1), c.rivets([(16 * i + 8, 16 * j + 8) for i in range(4) for j in range(4)], 2.4, (92, 80, 66))))
tex("mtl_rst5", 128, 128)(lambda c: (rusty(c, (142, 108, 70), .3, 4), [pit(c, 6.4 * i + 1.2, 6.6 * j + 1.4, 4.2, 4.2) for i in range(20) for j in range(3)], ledges(c, [(20, 1.6, 1.4), (100, 7, 1.4), (118, 9, 1.4)]), c.fill((196, 150, 50), c.grain("metal2_2"), ((c.x + c.y) % 8 < 4) * (np.abs(c.y - 112.5) < 4)), c.rivets(row(8, 103.5, 120, 103.5, 8) + row(8, 122.5, 120, 122.5, 8), 1.3)))
tex("e1u2pillar1_2")(lambda c: (edged(c, (112, 108, 116), 2.4), c.rivets([(x, y) for x in (6, 58) for y in (6, 18, 31, 44)], 1.3), slots(c, [(10, 49, 44, 8)], (250, 206, 196), True)))
tex("fgswallpanel_6", 128, 128)(lambda c: (rusty(c, (104, 108, 130), .1, 0), clear(c, 0, 32, (128, 112, 76)), clear(c, 96, 32, (128, 112, 76))))
tex("techflr1_brwn1", 512, 512)(lambda c: (grid(c, 8, (150, 114, 90), 1.6, .06), [plate(c, 64 * i + 12, 64 * j + 12, 40, 40, 1.6, 1.4, 2) for i in range(8) for j in range(8)], [pit(c, 64 * i + dx, 64 * j + dy, 6, 3) for i in range(8) for j in range(8) for dx, dy in ((3, 30), (55, 30), (29, 3), (29, 58))]))
tex("techtrim2_grey1", 512, 512)(lambda c: (brushed(c, (134, 132, 132), 20), ledges(c, [(0, 10, 3), (14, 10, 2), (28, 60, 3), (94, 92, 2), (190, 28, 4), (224, 66, 2), (294, 54, 3), (352, 60, 2), (416, 58, 3), (478, 12, 4), (494, 18, 2)])))
tex("wall60wal", 128, 128)(lambda c: (rusty(c, (128, 106, 84), .1, 1), [plate(c, 32 * i + (0 if j % 2 else 16) + 1, 10.67 * j + 1, 30, 8.6, 1.2, .9, .6) for i in range(-1, 5) for j in range(12)]))
tex("z05", 128, 128)(lambda c: (rusty(c, (126, 106, 92), .3, 1), [(plate(c, x + 2, y + 2, 60, 60, 1.8, 1.2, 3), c.rivets([(x + a, y + b) for a in (8, 56) for b in (8, 56)], 2)) for x in (0, 64) for y in (0, 64)]))
tex("wall08", 128, 160)(lambda c: (masonry(c, uneven(c, 16, 16, 128, 160), (124, 128, 112), gap=.8, bevel=.8, rough=.6, tint=.2, mortar=.4), ledges(c, [(5, 10, 3), (16, 3, 1.6), (154, 6, 2.4)]), [plate(c, x, 16, 9, 140, 1.8, 1, .4) for x in (0, 119)], [pit(c, x, y, 6, 14) for x, y in ((38, 30), (61, 30), (84, 30), (38, 102), (84, 102))]))


def mossy(c):  # moss in wide patches over the ground
    on = np.clip((c.noise(60, 1, 2.8) + .4) * 2 + c.noise(5) * .4, 0, 1)
    c.fill((84, 132, 106), c.grain("ground1_5", 1, 0, .8), on)
    c.height += on * (1.2 + c.noise(2.6, 1, 1.6) * .6)


def brick_mix(c):  # grey bricks among the red ones, white joints
    on = np.clip(c.height, 0, 1)
    c.fill((112, 114, 112), c.grain("city5_3"), np.clip((c.each((c.y // 16).astype(np.int32) * 5 + ((c.x + 21.3 * (c.y // 16 % 2)) // 42.7 % 3).astype(np.int32), 1) - 1.05) * 20, 0, 1) * on)
    c.fill((236, 236, 238), None, 1 - np.clip(on * 1.6, 0, 1))


def pan(c, x, y, w, h):  # a pressed hollow
    d = c.rect(x, y, w, h, 2)
    c.height -= np.clip(d / 3, 0, 1) * 3
    c.color *= (1 - .4 * np.clip(d / 3, 0, 1))[..., None]


def clear(c, y, h, tone):  # a strip of fine mesh
    cover(c, -8, y, c.w + 16, h)
    on = np.clip(c.rect(-8, y, c.w + 16, h, .3) * c.k / 2, 0, 1)
    c.fill(tone, c.grain("metal2_2"), on)
    c.height += on * (1 + np.sin((c.x + c.y) * np.pi / 2) * np.sin((c.x - c.y) * np.pi / 2) * .8)


# sacredb1, and anwalk2's stones, glass and grates


def vault(c, x, y, w, h, pointed=False):  # distance inside an arched opening (positive inside)
    rise = w * .866 if pointed else w / 2
    dx, dy = c.x - x - w / 2, c.y - y - rise
    top = w - np.maximum(np.hypot(dx + w / 2, dy), np.hypot(dx - w / 2, dy)) if pointed else w / 2 - np.hypot(dx, dy)
    return np.minimum(np.where(dy < 0, top, w / 2 - np.abs(dx)), y + h - c.y)


def sink(c, d, deep, dark=.5, soft=1.5):  # what is inside d goes down and darkens
    on = np.clip(d / soft, 0, 1)
    c.height -= on * deep
    c.color *= (1 - dark * on)[..., None]


def rim(c, d, wide, up):  # a raised moulding along the line d = 0
    t = np.clip(1 - np.abs(d) / wide, 0, 1)
    c.height += np.sqrt(t * (2 - t)) * up


def old_wall(c, rows=8, wide=20, **more):
    masonry(c, uneven(c, rows, wide), NIGHT, **(dict(gap=1, bevel=1, rough=.6, tint=.18, mortar=.4) | more))


def dusk(c, y0=100):  # darker towards the foot
    c.color *= np.clip(1.5 - c.y / y0, .35, 1)[..., None]


def sign(c, y, ring=False):  # a sunk square with a mark of ours: a stud in a diamond, or a pull ring
    d = c.rect(45, y, 38, 36, .5)
    cover(c, 45, y, 38, 36)
    sink(c, d, 3, .55)
    cx, cy = 64, y + 18
    dx, dy = c.x - cx, c.y - cy
    if ring:
        c.rivets([(cx, cy - 7)], 5, (150, 100, 70))
        r = np.hypot(dx, dy - 5)
        t = np.clip(1 - np.abs(r - 10) / 1.8, 0, 1)
        c.fill((150, 100, 70), c.grain("metal2_2"), np.clip(t * 4, 0, 1))
        c.height += np.sqrt(t) * 2.4
    else:
        e = 12 - np.abs(dx) - np.abs(dy)
        on = np.clip(e * c.k / 2, 0, 1) * np.clip((np.hypot(dx, dy) - 4) * c.k / 2, 0, 1)
        c.fill((250, 250, 250), c.grain("city5_3"), on)
        c.height += on * 1.6


def fans(c, tone, r=32.0, ring=6.0):  # small stones laid in fans
    best = np.full(c.x.shape, -1, np.int32); d, a, own = np.zeros_like(c.x), np.zeros_like(c.x), np.zeros(c.x.shape, np.int32)
    for j in range(-1, round(c.h / (r / 2)) + 2):
        for i in range(round(c.w / (2 * r))):
            dx, dy = c.wrap(c.x - 2 * r * i - (r if j % 2 else 0), c.w), c.y - j * r / 2
            q = np.hypot(dx, dy)
            on = q < r
            d, a = np.where(on, q, d), np.where(on, np.arctan2(dx, -dy), a)
            own = np.where(on, (j % round(c.h / (r / 2))) * 64 + i, own)
    k = np.floor(d / ring)
    n = np.maximum(np.round(2 * np.pi * (k + .5) * ring / 8), 1)
    t = (a / (2 * np.pi) + .5) * n
    side = np.minimum(np.minimum(d % ring, ring - d % ring), np.minimum(t % 1, 1 - t % 1) * 2 * np.pi * np.maximum(d, 1) / n)
    up = np.clip((side - .5 + c.noise(4) * .15) / 1.5, 0, 1)
    c.fill(tone, c.grain("city5_3", 1, 0, .5) * c.each(((own * 7 + k * 131 + np.floor(t) * 17) % 997).astype(np.int32), .22) * (.25 + .75 * up))
    c.height += np.sqrt(up * (2 - up)) * 2.6


def leaded(c, n, tones, lead):  # broken pieces of glass in lead
    d, which = c.cells(n, n, .75, .5, 0)
    pick = c.rng.integers(0, len(tones), int(which.max()) + 1)
    on = np.clip((d - lead / 2) * c.k / 2, 0, 1)
    c.color = np.array(tones, np.float32)[pick[which]] * (c.each(which, .2) * (1 + .1 * c.noise(5)))[..., None]
    c.fill((40, 36, 34), None, 1 - on)
    c.height += (1 - np.clip(d / lead, 0, 1)) * 2.4
    c.shine += on * .4


def bark(c, tone, size, stretch):
    n = c.noise(size, stretch, 1.8) + .35 * c.noise(size / 3, stretch, 1.6)
    ridge = 1 - np.exp(-np.abs(n) * 2.2)
    c.fill(tone, (.35 + .8 * ridge) * (1 + .12 * c.noise(2.2, 5)))
    c.height += ridge * size * .5 + c.noise(2, 4) * .3


def tracery(c, deep):  # two pointed windows, each a rose over four lights
    for x in (0, 256):
        d = vault(c, x + 10, 36, 236, 470, True)
        rim(c, d, 9, 6)
        for i in range(4):
            e = vault(c, x + 20 + 56 * i, 276, 48, 222, True)
            sink(c, e, deep, .25, 4); rim(c, e, 5, 4)
        for cx, cy, r in ((128, 136, 46), (74, 232, 34), (182, 232, 34)):
            q = np.hypot(c.x - x - cx, c.y - cy)
            rim(c, r - q, 5, 5)
            leaf = np.max([r * .36 - np.hypot(c.x - x - cx - r * .4 * u, c.y - cy - r * .4 * v) for u, v in ((1, 0), (-1, 0), (0, 1), (0, -1))], 0)
            sink(c, leaf, deep, .25, 4); rim(c, leaf, 4, 3)


def coffers(c, tone, n):  # sunk squares, one step inside another
    s = c.w / n
    c.fill(tone, c.grain("city5_3"))
    e = s / 2 - np.maximum(np.abs(c.x % s - s / 2), np.abs(c.y % s - s / 2))
    for at, deep in ((5, 4), (12, 3)):
        sink(c, e - at, deep, .18, 2)
    c.height += np.clip(e - 20, 0, 1.5) * 1.2 + c.noise(3) * .25


tex("wall03", 128, 128)(lambda c: (old_wall(c, 9, 26), ledges(c, [(0, 3, 2), (108, 4, 2.4)])))
tex("wall03b", 128, 128)(lambda c: (old_wall(c, 9, 26), ledges(c, [(0, 3, 2), (108, 4, 2.4)]), sign(c, 37)))
tex("wall04", 128, 128)(lambda c: (old_wall(c, 9, 32), ledges(c, [(0, 3, 2)])))
tex("wall04b", 128, 128)(lambda c: (old_wall(c, 9, 32), ledges(c, [(0, 3, 2)]), sign(c, 43, True)))
tex("wall04c", 128, 128)(lambda c: (old_wall(c, 9, 32), ledges(c, [(0, 3, 2)]), sign(c, 43)))
tex("wall05", 128, 128)(lambda c: old_wall(c, 11, 30, gap=.8, bevel=.8))
tex("wall02b", 128, 128)(lambda c: (old_wall(c), ledges(c, [(0, 3, 2)]), sign(c, 48)))
tex("wall01b", 128, 128)(lambda c: (old_wall(c), ledges(c, [(0, 9, 2.4), (12, 3, 2)]), teethrow(c, 2, 5, 16, 3), dusk(c), sign(c, 43)))


@tex("wall02c", 128, 128)
def _(c):  # a stone wheel with an iron ring through it
    old_wall(c)
    ledges(c, [(0, 3, 2)])
    q = np.hypot(c.x - 64, c.y - 45)
    c.fill(NIGHT, c.grain("city5_3"), np.clip((30 - q) * c.k / 2, 0, 1))
    rim(c, 28 - q, 4, 5)
    rim(c, 13 - q, 3, 3)
    turn = np.arctan2(c.x - 64, c.y - 45)
    c.height += np.clip((q - 14) / 3, 0, 1) * np.clip((25 - q) / 3, 0, 1) * np.abs(np.cos(turn * 6)) * 2.2
    c.rivets([(64, 45)], 7, (150, 104, 74))
    r = np.hypot(c.x - 64, c.y - 60)
    t = np.clip(1 - np.abs(r - 17) / 2.6, 0, 1)
    c.fill((150, 100, 70), c.grain("metal2_2"), np.clip(t * 4, 0, 1))
    c.height += np.sqrt(t) * 3.5


@tex("wall09", 128, 128)
def _(c):  # a drain: an arched hole behind bars, rust below it
    old_wall(c)
    ledges(c, [(0, 9, 2.4), (12, 3, 2)])
    teethrow(c, 2, 5, 16, 3)
    dusk(c)
    c.fill((150, 60, 40), c.grain("metal2_2"), np.clip((25 - np.abs(c.x - 64)) / 8, 0, 1) * np.clip((c.y - 42) / 6, 0, 1) * np.clip((96 - c.y) / 50, 0, 1) * np.clip(.6 + .3 * c.noise(3, 10), 0, .8))
    d = vault(c, 37, 16, 54, 29)
    cover(c, 37, 40, 54, 4)
    sink(c, d, 4, .92, 1)
    rim(c, d, 2.6, 2.6)
    for i in range(7):
        t = np.clip(1 - np.abs(c.x - 43 - 7 * i) / 1.3, 0, 1) * (d > 0)
        c.fill((130, 112, 96), None, np.clip(t * 3, 0, 1))
        c.height += np.sqrt(t) * 3


tex("flr02", 128, 128)(lambda c: (grid(c, 2, NIGHT, .9, .06), setattr(c, "height", c.height + c.noise(3) * .35)))
tex("flr01b", 128, 128)(lambda c: (grid(c, 4, NIGHT, .9, .12), setattr(c, "height", c.height + c.noise(3) * .35)))
tex("flr01", 128, 128)(lambda c: (grid(c, 4, NIGHT, .9, .12), setattr(c, "height", c.height + c.noise(3) * .3)))


@tex("flr03", 128, 128)
def _(c):  # square stones set on their corners
    u, v = (c.x + c.y) / 16, (c.x - c.y) / 16
    e = np.minimum(np.minimum(u % 1, 1 - u % 1), np.minimum(v % 1, 1 - v % 1)) * 11.3
    up = np.clip((e - .5 + c.noise(4) * .15) / 1.2, 0, 1)
    c.fill(NIGHT, c.grain("city5_3") * c.each((np.floor(u) % 8 * 8 + np.floor(v) % 8).astype(np.int32), .16) * (.4 + .6 * up))
    c.height += up * 1.4 + c.noise(3) * .2
    c.color *= np.clip(1.25 - np.abs(c.y - 64) / 90, .4, 1)[..., None]


tex("other01", 128, 128)(lambda c: shattered(c, NIGHT, 5, 1.4))
tex("other05", 128, 128)(lambda c: shattered(c, NIGHT, 6, 1.6))
tex("other02", 128, 128)(lambda c: shattered(c, NIGHT, 4, 1.4))


@tex("other03", 128, 128)
def _(c):  # two blind niches
    old_wall(c, 9, 20)
    for x in (0, 64):
        d = vault(c, x + 12, 24, 40, 98)
        c.fill(NIGHT, c.grain("city5_3"), np.clip((d + 7) * c.k / 2, 0, 1))
        c.height = np.where(d > -7, c.height.mean() + 1.4, c.height)
        rim(c, d + 5, 3.5, 2.6)
        sink(c, d, 5, .45, 3)
        cx = x + 32
        e = 13 - np.abs(c.x - cx) - np.abs(c.y - 74) * .5
        rim(c, e, 1.6, 2.2)
        rim(c, 5 - np.hypot(c.x - cx, c.y - 74), 1.4, 2)


@tex("door01", 192, 224)
def _(c):  # a frame of stones around the dark
    masonry(c, uneven(c, 12, 26, 192, 224), NIGHT, gap=1, bevel=1, rough=.5, tint=.18, mortar=.4)
    d = vault(c, 31, 32, 130, 200)
    rim(c, d + 5, 5, 4)
    ledges(c, [(10, 5, 2.4), (20, 3, 1.6)])
    dark = np.clip(d / 2, 0, 1)
    c.fill((3, 3, 3), None, dark)
    c.height = c.height * (1 - dark)


tex("door02", 64, 128)(lambda c: (masonry(c, uneven(c, 8, 14, 64, 128), NIGHT, gap=.9, bevel=.9, rough=.5, tint=.18, mortar=.4), [plate(c, x, -8, w, 144, 2, 1.4, .5) for x, w in ((0, 5), (22, 5), (37, 5), (59, 5))], sink(c, c.rect(27, -8, 10, 144, .5), 3, .7)))
tex("trim10", 128, 32)(lambda c: (concrete(c, NIGHT, .5, .3), ledges(c, [(0, 2, 1.6)])))
tex("trim08", 128, 16)(lambda c: (concrete(c, NIGHT, .3, .3), ledges(c, [(0, 2, 1.6), (12, 3, 2)]), [pan(c, 8 * i + 1.4, 4, 5.2, 6) for i in range(16)]))
tex("trim01", 128, 16)(lambda c: (concrete(c, NIGHT, .3, .3), ledges(c, [(0, 3, 1.8), (12, 3, 1.8)]), [plate(c, 8 * i + 1.4, 5, 5.2, 5, 1.2, .9, 1.4) for i in range(16)]))
tex("trim05", 128, 16)(lambda c: (concrete(c, NIGHT, .3, .3), ledges(c, [(0, 4, 2), (6, 3, 1.4), (12, 3, 1.8)])))
tex("trim02", 128, 16)(lambda c: (concrete(c, NIGHT, .3, .3), ledges(c, [(0, 3, 1.6), (11, 4, 2.2)])))
tex("trim09", 128, 16)(lambda c: (concrete(c, NIGHT, .3, .3), ledges(c, [(1, 5, 2), (9, 5, 2)])))
tex("trim03", 128, 64)(lambda c: (masonry(c, uneven(c, 4, 22, 128, 64), NIGHT, gap=1.4, bevel=1.4, rough=.6, tint=.18, mortar=.3), ledges(c, [(16 * j, 3, 2.2) for j in range(4)])))
tex("pilar01", 64, 128)(lambda c: (masonry(c, uneven(c, 6, 24, 64, 128), NIGHT, gap=.8, bevel=.8, rough=.6, tint=.16, mortar=.45), ledges(c, [(0, 9, 2.4), (12, 3, 2)]), teethrow(c, 2, 5, 8, 3), [plate(c, x, 15, 5, 114, 1.6, 1, .4) for x in (22, 37)], dusk(c)))
tex("wood01", 128, 128)(lambda c: ([c.fill([v * t for v in (120, 106, 88)], c.grain("wood1_1", 1, 0, .8) if (c.src / "wood1_1.jpg").exists() else c.grain("metal2_2"), plate(c, x, 9.14 * j + .4, 7.4, 8.6, 1.5, .8, .3)) for j in range(14) for x, t in ((8 * i + 4 * (j % 2), .75 + .5 * float(c.rng.random())) for i in range(16))], setattr(c, "height", c.height + c.y % 9.14 * .14)))
tex("wood02", 128, 128)(lambda c: wood(c, range(0, 128, 14)[:9], (122, 96, 78), gap=1.2, tint=.16))
tex("wood04", 256, 32)(lambda c: (wood(c, (0, 16), (112, 106, 98), gap=.9, turn=True, tint=.12), ledges(c, [(0, 2, 1.4), (29, 2, 1.4)])))


@tex("wood03", 64, 128)
def _(c):  # a door of boards with three slits and iron straps
    wood(c, range(0, 64, 11)[:6], (116, 104, 94), gap=1.0, tint=.14)
    for x in (22, 38):
        pit(c, x, 28, 6, 32)
    for y in (6, 62, 112):
        cover(c, -8, y, 80, 8)
        c.fill((104, 98, 92), c.grain("metal2_2"), plate(c, -8, y, 80, 8, 1.8, .9, .4))
        c.rivets(row(5, y + 4, 59, y + 4, 7), 1.3)


LEAD = (124, 124, 127)
tex("stone_blck2_26", 512, 512)(lambda c: masonry(c, bond(4, 2, 512, 512), GREY, gap=3, bevel=3, rough=1.4, pits=1.2, tint=.08, mortar=.5))
tex("stone_blck2_t16", 512, 512)(lambda c: (masonry(c, bond(8, 4, 512, 512), LEAD, gap=1.6, bevel=1.6, rough=.8, pits=.6, tint=.06, mortar=.7), tracery(c, 8), ledges(c, [(0, 12, 4), (16, 5, 3), (500, 12, 4)])))
tex("stone_blck_11", 512, 512)(lambda c: fans(c, LEAD, 64.0, 8.0))
tex("stone_blck_13", 512, 512)(lambda c: hexes(c, LEAD, 20, 1.2))
tex("stone_blck_9", 512, 512)(lambda c: rocks(c, 17, 18, LEAD, gap=3, bevel=5, jitter=.35, warp=.6))
tex("stone_blck_c16", 512, 512)(lambda c: coffers(c, LEAD, 8))
tex("sand_blcksm02", 512, 512)(lambda c: (c.fill((124, 126, 128), 1 + .08 * c.noise(1.2)), setattr(c, "height", c.height + (1 - np.abs(np.sin(c.y * np.pi / 32 + c.noise(46, .4, 3) * 1.3))) * 7 + c.noise(1.6) * .25)))
tex("win_rnbw1_03", 512, 512)(lambda c: leaded(c, 17, [(236, 180, 136), (244, 196, 150), (222, 160, 122), (170, 160, 206), (206, 200, 214), (190, 130, 150)], 1.6))
tex("metal_iron1_01", 512, 512)(lambda c: rusty(c, (140, 134, 132), .4, 6))
tex("treebark_04", 256, 512)(lambda c: bark(c, (150, 108, 80), 14, 6))
tex("treebark_tan3", 512, 512)(lambda c: bark(c, (168, 122, 96), 9, 9))


@tex("win_red1_07", 512, 512)
def _(c):  # red panes set on their corners, a bead on each crossing
    u, v = (c.x + c.y) / 32, (c.x - c.y) / 32
    e = np.minimum(np.minimum(u % 1, 1 - u % 1), np.minimum(v % 1, 1 - v % 1)) * 22
    c.fill((220, 24, 20), c.each((np.floor(u) % 16 * 16 + np.floor(v) % 16).astype(np.int32), .16) * (1 + .08 * c.noise(5)))
    c.fill((46, 40, 38), None, np.clip((1.8 - e) * c.k / 2, 0, 1))
    c.height += np.clip(1 - e / 2.4, 0, 1) * 2.4
    c.shine += np.clip(e / 4, 0, 1) * .4


# the map's own picture says where the holes are; this is only what the bars are made of
tex("{metal_iron1f01", 512, 512)(lambda c: rusty(c, (116, 122, 120), .0, 3))
tex("{metal_iron1f03", 512, 512)(lambda c: rusty(c, (116, 122, 120), .0, 3))
tex("{metal_iron1_c2", 512, 512)(lambda c: rusty(c, (116, 122, 120), .0, 3))
tex("{stone_blck2_f1", 512, 512)(lambda c: concrete(c, LEAD, .1, .2))
tex("{woodc1_wblck08", 512, 512)(lambda c: wood(c, range(0, 512, 32), (118, 116, 110), gap=.6, tint=.1))


def make(job):
    name, src, out = job
    w, h, f, save = T[name]
    c = Canvas(name, w, h, src)
    f(c)
    c.save(out / (name + ".png"), **save)
    return name


if __name__ == "__main__":
    src, out = Path(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    names = sys.argv[3:] or list(T)
    with ProcessPoolExecutor(4) as pool:
        for n in pool.map(make, [(n, src, out) for n in names]):
            print(n, flush=True)
