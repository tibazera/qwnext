"""Builds the museum (map `museum`), where the player chooses what the game looks like: a straight nave, four rooms on each side,
three boards in each room, and on every board the same four columns: Quake's own, nQuake, camQuake, QWNext. All original, by QWNext:
geometry, textures and sky come out of this file.   python tools/museum_map.py OUTDIR [map|textures|sky ...]
Writes OUTDIR/maps/museum.{bsp,lit}, OUTDIR/textures/museum/*.png and OUTDIR/env/museum_*.png. Needs numpy, Pillow,
id1/pak0.pak for the palette (--pak FILE) and ericw-tools 0.18.1 (--ericw DIR; under Windows they run in WSL).
The client hangs the exhibits: "info_null" with "rack" marks the foot of a display board, with "area" the sign of an area."""
import math, os, struct, subprocess, sys, tempfile, time
from multiprocessing import Pool
import numpy as np
from PIL import Image, ImageDraw

THREADS = 6
PAK = 'C:/qwnext/id1/pak0.pak'
ERICW = '/root/ericw/ericw-tools-v0.18.1-Linux/bin'
WSL = ['wsl', '-d', 'Debian13', '--'] if os.name == 'nt' else []

# ---------------------------------------------------------------- textures: small tools

def arr(*c): return np.array(c, np.float32)
def smooth(a, b, x): t = np.clip((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t)
def mix(a, b, t): return a + (b - a) * (t[..., None] if np.ndim(t) == 2 else t)


def noise(n, beta, seed, lo=1, hi=1e9, ax=1, ay=1):
    """Noise that tiles, mean 0 and deviation 1: power falls with frequency^beta; ax, ay stretch it along x or y."""
    f = np.fft.rfft2(np.random.default_rng(seed).standard_normal((n, n), np.float32))
    fy, fx = np.fft.fftfreq(n, 1 / n)[:, None] * ay, np.fft.rfftfreq(n, 1 / n)[None] * ax
    k = np.hypot(fx, fy)
    out = np.fft.irfft2(f * np.where((k >= lo) & (k <= hi), np.maximum(k, 0.5) ** (-beta), 0), (n, n)).astype(np.float32)
    return (out - out.mean()) / out.std()


def warp(img, dx, dy):
    """img moved by (dx, dy) pixels, bilinear, wrapping around."""
    n, m = img.shape[:2]
    y, x = np.mgrid[0:n, 0:m].astype(np.float32)
    x, y = x + dx, y + dy
    x0, y0 = np.floor(x).astype(np.int32), np.floor(y).astype(np.int32)
    fx, fy = x - x0, y - y0
    if img.ndim == 3: fx, fy = fx[..., None], fy[..., None]
    x0, x1, y0, y1 = x0 % m, (x0 + 1) % m, y0 % n, (y0 + 1) % n
    return (img[y0, x0] * (1 - fx) + img[y0, x1] * fx) * (1 - fy) + (img[y1, x0] * (1 - fx) + img[y1, x1] * fx) * fy


def relief(h, k=1.0):
    """Light from above on a height field (pixels): 1 where it is flat."""
    dy = (np.roll(h, -1, 0) - np.roll(h, 1, 0)) / 2
    dx = (np.roll(h, -1, 1) - np.roll(h, 1, 1)) / 2
    l = (0.75 * dy + 0.25 * dx) * k
    return np.clip(1 + l / np.sqrt(1 + l * l), 0.25, 1.9)


def grid(n): return np.mgrid[0:n, 0:n].astype(np.float32) + 0.5  # y, x


def blocks(n, nx, ny, shift=0.0):
    """Number of the block at each pixel, and how far it is from the block's edge in pixels."""
    y, x = grid(n)
    row = np.floor(y / n * ny)
    fx, fy = (x / n * nx + (row % 2) * shift) % nx, y / n * ny % 1
    e = np.minimum(np.minimum(fx % 1, 1 - fx % 1) * n / nx, np.minimum(fy, 1 - fy) * n / ny)
    return (row * nx + np.floor(fx)).astype(int), e


def marble(n, seed, base, deep, vein, much=1.0, fine=1.0, scale=1.0):
    """Polished marble: cloudy body, veins that wander and thin out."""
    cloud = noise(n, 1.9, seed)
    wx, wy = noise(n, 2.3, seed + 1) * n / 22, noise(n, 2.3, seed + 2) * n / 22
    out = mix(arr(*base), arr(*deep), np.clip(0.42 + cloud * 0.24, 0, 1))
    for i, (cut, thick, strong) in enumerate(((3 * scale, 0.03, 0.85), (6 * scale, 0.035, 0.5), (13 * scale, 0.045, 0.3))):
        v = np.abs(warp(noise(n, 1.7, seed + 5 + i, 1, cut * 2.2), wx * (i + 1) * 0.6, wy))
        fade = np.clip(0.45 + 0.55 * noise(n, 2.0, seed + 11 + i), 0, 1.25)
        out = mix(out, arr(*vein), np.clip((np.exp(-(v / thick) ** 2) + 0.35 * np.exp(-(v / thick / 5) ** 2)) * fade * strong * much, 0, 1))
    return out * (1 + 0.018 * fine * noise(n, 0.7, seed + 20))[..., None]


def slabs(n, field, nx, ny, seed, joint=2.0, dark=0.45, shift=0.0, vary=0.05):
    """field cut into slabs, each from another part of the stone, with a fine joint."""
    r = np.random.default_rng(seed)
    b, e = blocks(n, nx, ny, shift)
    out = np.empty_like(field)
    for i in range(nx * ny):
        f = np.roll(field, tuple(r.integers(0, n, 2)), (0, 1))
        if r.random() < 0.5: f = f[:, ::-1]
        m = b == i
        out[m] = f[m] * (1 + r.uniform(-vary, vary))
    return out * relief(np.minimum(e, 6) * 0.35, 0.8)[..., None] * (dark + (1 - dark) * smooth(joint * 0.5, joint * 1.5, e))[..., None]


def inlay(idx, stones, line=3, brass=(214, 170, 96)):
    """Intarsia: stone idx at each pixel, with a brass line between two stones."""
    n = idx.shape[0]
    out = np.zeros((n, n, 3), np.float32)
    for i, s in enumerate(stones):
        m = idx == i
        out[m] = np.roll(s, (i * 131, i * 77), (0, 1))[m] if s.ndim == 3 else s
    edge = np.zeros((n, n), bool)
    for d in range(1, line + 1):
        for a in (0, 1): edge |= (idx != np.roll(idx, d, a)) | (idx != np.roll(idx, -d + 1, a))
    shine = 1 + 0.10 * noise(n, 1.2, 77)
    return np.where(edge[..., None], arr(*brass) * shine[..., None], out)


def metal(n, seed, color, streak=0.07, along='x', cloud=0.05):
    """Brushed metal: fine lines one way, slow changes of tone."""
    a = dict(ax=1, ay=0.02) if along == 'y' else dict(ax=0.02, ay=1)
    a = dict(ax=40, ay=1) if along == 'x' else dict(ax=1, ay=40)
    t = 1 + streak * noise(n, 0.5, seed, 2, **a) + cloud * noise(n, 1.9, seed + 1)
    return arr(*color) * t[..., None]


GOLD = ((62, 36, 12), (150, 98, 36), (226, 172, 84), (255, 232, 168))
BRONZE = ((40, 24, 14), (104, 66, 38), (170, 116, 70), (236, 194, 142))
SILVER = ((34, 38, 46), (104, 112, 124), (178, 186, 198), (246, 250, 255))
STEEL = ((22, 25, 30), (66, 72, 80), (120, 128, 138), (214, 222, 232))


def shiny(slope, tones):
    """The colour of polished metal by how much it leans: up shows the bright room, down the floor."""
    x = np.clip(slope * 0.5 + 0.5, 0, 1) ** 1.1 * 3
    i = np.clip(x.astype(int), 0, 2)
    t = arr(*tones)
    return mix(t[i], t[i + 1], smooth(0, 1, x - i))


def moulding(n, tones, seed, beads=8, profile=((0, .02), (.1, .5), (.2, .52), (.3, .9), (.42, 1), (.55, .82), (.62, .5), (.9, .42), (1, .02))):
    """A gilded frieze: a turned profile along x with a row of beads in its middle."""
    y, x = grid(n)
    h = np.interp(y[:, 0] / n, *zip(*profile)).astype(np.float32)
    h = np.convolve(np.pad(h, 12, 'edge'), np.ones(25) / 25, 'valid')
    slope = np.repeat(np.gradient(h)[:, None] * 260, n, 1)
    c = shiny(np.tanh(slope * (1024 / n)), tones)
    if beads:
        r, cx, cy = n / beads * 0.40, (x % (n / beads)) - n / beads / 2, y - n * 0.76
        d = np.hypot(cx, cy) / r
        ball = shiny(np.clip(-cy / r * 1.05 - 0.3 * cx / r, -1, 1), tones) * (0.55 + 0.45 * np.sqrt(np.clip(1 - d * d, 0, 1)))[..., None]
        glint = np.exp(-((cx + r * .3) ** 2 + (cy + r * .35) ** 2) / (r * .22) ** 2)
        ball = ball + glint[..., None] * 90
        c = c * (0.45 + 0.55 * smooth(1.0, 1.35, d))[..., None]
        c = mix(c, ball, 1 - smooth(0.96, 1.02, d))
    return c * (1 + 0.035 * noise(n, 1.0, seed, 2, ax=1, ay=8))[..., None]


def wood(n, seed, light, dark, along='y', rings=9, scale=1.0):
    """Planed and oiled wood, grain along one axis."""
    s = 14
    base = noise(n, 2.0, seed, 1, 60, ax=1 * scale, ay=s)
    ring = 0.5 + 0.5 * np.sin(base * rings + 1.5 * noise(n, 1.6, seed + 1, ax=1, ay=s))
    fibre = noise(n, 0.45, seed + 2, 8, ax=1, ay=60)
    pores = np.clip(noise(n, 0.3, seed + 3, 30, ax=1, ay=25) - 1.5, 0, 2)
    t = np.clip(0.52 * ring ** 1.4 + 0.22 + 0.10 * base + 0.07 * fibre, 0, 1)
    c = mix(arr(*light), arr(*dark), t) * (1 - 0.22 * pores)[..., None]
    return c if along == 'y' else c.transpose(1, 0, 2)

# ---------------------------------------------------------------- textures: the list

TEX = {}  # name -> (maker, side of the picture, side stored in the bsp in texels; two texels are a unit)


def tex(name, n=1024, texels=512):
    def add(f): TEX[name] = (f, n, texels); return f
    return add


CREAM = lambda n, s=100: marble(n, s, (232, 220, 200), (205, 188, 164), (140, 104, 70), 0.75)
WHITE = lambda n, s=140: marble(n, s, (236, 236, 236), (208, 210, 216), (112, 118, 132), 0.9)
NERO = lambda n, s=180: marble(n, s, (34, 33, 38), (18, 17, 21), (214, 178, 120), 0.75)
GREEN = lambda n, s=220: marble(n, s, (34, 92, 74), (14, 50, 42), (176, 214, 184), 0.55)
RED = lambda n, s=260: marble(n, s, (138, 40, 34), (84, 18, 20), (236, 190, 160), 0.55)
LAPIS = lambda n, s=300: marble(n, s, (34, 62, 142), (16, 28, 82), (226, 190, 110), 0.5)
TAN = lambda n, s=340: marble(n, s, (196, 158, 112), (168, 126, 84), (108, 70, 42), 0.6)

tex('mb_cream', 2048)(lambda n: slabs(n, CREAM(n), 2, 2, 1))
tex('mb_white', 1024)(lambda n: WHITE(n))
tex('mb_nero', 1024)(lambda n: NERO(n))
tex('mb_green', 1024)(lambda n: slabs(n, GREEN(n), 2, 2, 2))
tex('mb_red', 1024)(lambda n: slabs(n, RED(n), 2, 2, 3))
tex('mb_lapis', 1024)(lambda n: slabs(n, LAPIS(n), 2, 2, 4))
tex('mb_onyx', 1024)(lambda n: slabs(n, NERO(n, 400), 2, 2, 5))


@tex('fl_hub', 2048)
def _(n):  # large octagons with small squares between them
    y, x = grid(n) / n * 4
    fx, fy = np.abs(x % 1 - 0.5), np.abs(y % 1 - 0.5)
    small = (0.5 - fx) + (0.5 - fy) < 0.22
    odd = (np.floor(x) + np.floor(y)) % 2
    idx = np.where(small, 2, odd).astype(int)
    return inlay(idx, [CREAM(n, 101), TAN(n), NERO(n, 181)], 2)


@tex('fl_white', 2048)
def _(n):  # white and grey diamonds
    y, x = grid(n) / n * 4
    a, b = np.floor(x + y), np.floor(x - y)
    grey = marble(n, 146, (150, 154, 164), (116, 120, 132), (226, 228, 236), 0.6)
    return inlay(((a + b) % 2 * 0 + a % 2 * (b % 2) + (1 - a % 2) * (1 - b % 2)).astype(int), [WHITE(n, 141), grey], 2, (176, 180, 190))


@tex('fl_parquet', 2048)
def _(n):  # herringbone
    L, m = 5, 20
    y, x = grid(n) / n * m
    i, j = np.floor(x), np.floor(y)
    d = (i - j) % (2 * L)
    flat = d < L
    id_ = np.where(flat, (i - d) % m * 31 + j * 7, i * 13 + (j - (2 * L - 1 - d)) % m * 57 + 5000).astype(int)
    along, across = np.where(flat, d + x % 1, 2 * L - 1 - d + y % 1), np.where(flat, y % 1, x % 1)
    edge = np.minimum(np.minimum(along, L - along), np.minimum(across, 1 - across)) * n / m
    r = np.random.default_rng(9).random(9000)
    v = wood(n, 50, (196, 132, 78), (112, 62, 32), 'y', 7)
    h = v.transpose(1, 0, 2)
    ys, xs = np.mgrid[0:n, 0:n]
    off = (r[id_ % 9000] * n).astype(int)
    c = np.where(flat[..., None], h[(ys + off) % n, (xs + off * 3) % n], v[(ys + off * 3) % n, (xs + off) % n])
    return c * (0.80 + 0.36 * r[(id_ * 7) % 9000])[..., None] * relief(np.minimum(edge, 5) * 0.4)[..., None] * (0.35 + 0.65 * smooth(0.5, 2.5, edge))[..., None]


@tex('wd_panel', 2048)
def _(n):  # walnut panelling: a framed raised field, once per tile
    y, x = grid(n)
    e = np.minimum(np.minimum(x, n - x), np.minimum(y, n - y)) / n
    h = np.interp(e, (0, .004, .010, .110, .118, .128, .140, .165, .215, .222), (0, 0, 9, 9, 16, 16, 3, 3, 17, 17)).astype(np.float32) * n / 1024
    v, k = wood(n, 60, (150, 92, 54), (70, 36, 20), 'y', 6), wood(n, 64, (138, 82, 48), (66, 34, 18), 'x', 6)
    side = np.minimum(x, n - x) < np.minimum(y, n - y)
    c = np.where((e < 0.118)[..., None] & ~side[..., None], k, v)
    bead = np.exp(-((e - .123) / .006) ** 2)
    c = mix(c, arr(214, 164, 84), bead * 0.8)
    return c * relief(h, 0.9)[..., None]


tex('wd_beam', 1024)(lambda n: wood(n, 70, (156, 98, 58), (78, 42, 24), 'x', 6))
tex('wd_oak', 1024)(lambda n: slabs(n, wood(n, 74, (222, 184, 130), (174, 128, 80), 'y', 5), 8, 1, 6, 2, 0.5, 0, 0.06))


def board(n, color, seed):  # what the exhibits hang on: fine cloth, nothing that catches the eye
    y, x = grid(n)
    weave = np.sin(x * math.pi / 2) * np.sin(y * math.pi / 2)
    c = arr(*color) * (1 + 0.025 * weave + 0.02 * noise(n, 1.2, seed) + 0.012 * noise(n, 0.2, seed + 1))[..., None]
    return c


tex('brd_weapons')(lambda n: board(n, (196, 186, 170), 500))
tex('brd_shots')(lambda n: board(n, (168, 174, 182), 501))
tex('brd_armour')(lambda n: board(n, (204, 190, 164), 502))
tex('brd_supplies')(lambda n: board(n, (190, 200, 186), 503))
tex('brd_players')(lambda n: board(n, (176, 184, 200), 504))
tex('brd_keys')(lambda n: board(n, (104, 100, 112), 505))

tex('tr_gold', 1024, 64)(lambda n: moulding(n, GOLD, 80))
tex('tr_silver', 1024, 64)(lambda n: moulding(n, SILVER, 81))
tex('tr_bronze', 1024, 64)(lambda n: moulding(n, BRONZE, 82))
tex('mt_gold', 1024, 256)(lambda n: metal(n, 84, (212, 162, 82), 0.05))
tex('mt_silver', 1024, 256)(lambda n: metal(n, 86, (176, 184, 196), 0.05))
tex('mt_dark', 1024, 256)(lambda n: metal(n, 88, (62, 66, 74), 0.06))


@tex('st_panel', 2048)
def _(n):  # gunmetal wall plates: two stacked, bevelled, with a line of copper and four screws each
    y, x = grid(n)
    b, e = blocks(n, 1, 2)
    h = np.interp(e, (0, 5, 7, 22, 60, 66, 78, 84), (0, 0, 2, 16, 16, 10, 10, 16)).astype(np.float32) * n / 2048
    c = metal(n, 90, (92, 99, 110), 0.05, 'x') * np.where(b == 0, 1.03, 0.95)[..., None]
    c = mix(c, metal(n, 91, (196, 112, 58), 0.05), smooth(65, 67, e) - smooth(77, 79, e))
    for sx in (0.055, 0.945):
        for sy in (0.055, 0.445, 0.555, 0.945):
            dx, dy = x / n - sx, y / n - sy
            d = np.hypot(dx, dy) * n
            h += np.interp(d, (0, 11, 15, 19, 22), (7, 6, 0, -5, 0)) * (np.abs(dx + dy) * n > 2.5)
            c = mix(c, arr(140, 146, 156), 1 - smooth(14, 17, d))
    return c * relief(h, 0.8)[..., None]


@tex('fl_steel', 2048)
def _(n):  # hexagon plates of dark metal
    y, x = grid(n) / n
    a, best, second, who = 4, np.full((n, n), 9.0, np.float32), np.full((n, n), 9.0, np.float32), np.zeros((n, n), int)
    sy = 1 / 4  # four rows of brick-shifted centres: a hexagon a little flattened so that the tile closes
    for r in range(-1, 6):
        for c in range(-1, 6):
            cx, cy = (c + 0.5 * (r % 2)) / a, r * sy
            dx, dy = np.abs(x - cx) * a, np.abs(y - cy) * a
            d = np.maximum(dx, dx * 0.5 + dy * 0.75) * 2  # 1 at the edge
            m = d < best
            second = np.where(m, best, np.minimum(second, d))
            who = np.where(m, (r % 4) * 4 + c % 4, who)
            best = np.where(m, d, best)
    e = (second - best) * n / 16
    c = metal(n, 94, (88, 92, 100), 0.05, 'x') * (0.86 + 0.28 * np.random.default_rng(3).random(16))[who][..., None]
    h = np.interp(e, (0, 3, 5, 12), (0, 0, 1, 6)).astype(np.float32)
    ring = np.exp(-((best - 0.55) / 0.012) ** 2)
    c = mix(c, arr(208, 122, 64), ring * 0.85)
    return c * relief(h)[..., None] * (0.35 + 0.65 * smooth(2, 6, e))[..., None]


def damask(n, ground, figure, seed):  # quarter-turned leaf figures in two tones of one stone
    y, x = grid(n) / n * 2
    y = y + 0.5 * (np.floor(x) % 2)
    u, v = x % 1 - 0.5, y % 1 - 0.5
    r, a = np.hypot(u, v), np.arctan2(v, u)
    leaf = 0.30 + 0.12 * np.cos(8 * a) + 0.05 * np.cos(16 * a)
    f = 1 - smooth(-0.008, 0.008, np.abs(r - leaf * 0.86) - 0.02 - 0.02 * np.cos(8 * a))
    f = np.maximum(f, 1 - smooth(-0.008, 0.008, r - 0.10 - 0.035 * np.cos(8 * a)))
    f = np.maximum(f, 1 - smooth(-0.006, 0.006, np.abs(np.abs(u) + np.abs(v) - 0.47) - 0.008))
    t = 1 + 0.03 * noise(n, 1.5, seed)
    return mix(arr(*ground), arr(*figure), f * 0.9) * t[..., None] * relief(f * 1.6, 0.6)[..., None]


tex('wl_red', 1024, 256)(lambda n: damask(n, (112, 24, 26), (146, 44, 38), 110))
tex('wl_lapis', 1024, 256)(lambda n: damask(n, (22, 34, 84), (38, 58, 126), 111))


def band(n, stones, brass, kind):  # a border that repeats along x
    y, x = grid(n) / n
    idx = np.ones((n, n), int)
    idx[(y < 0.1) | (y > 0.9)] = 0
    if kind == 'diamonds':
        d = np.abs((x * 2) % 1 - 0.5) + np.abs(y - 0.5) * 1.3
        idx[d < 0.44], idx[d < 0.24] = 2, 0
    elif kind == 'waves':
        w = 0.5 + 0.2 * np.sin(x * 4 * math.pi)
        idx[(np.abs(y - w) < 0.09)] = 2
        idx[(np.abs(y - (1 - w)) < 0.09)] = 2
        idx[np.hypot((x * 2 + 0.5) % 1 - 0.5, (y - 0.5) * 2) < 0.12] = 0
    else:  # triangles
        t = np.abs((x * 4) % 1 - 0.5) * 2
        idx[(y > 0.14) & (y < 0.86) & ((y - 0.14) / 0.72 > t)] = 2
    return inlay(idx, stones, 3, brass)


tex('bd_hub', 1024, 128)(lambda n: band(n, [NERO(n, 182), CREAM(n, 102), GREEN(n, 221)], (222, 176, 98), 'diamonds'))
tex('bd_weapons', 1024, 128)(lambda n: band(n, [NERO(n, 183), WHITE(n, 142), TAN(n, 341)], (222, 176, 98), 'triangles'))
tex('bd_armour', 1024, 128)(lambda n: band(n, [NERO(n, 184), CREAM(n, 103), RED(n, 261)], (222, 176, 98), 'waves'))
tex('bd_supplies', 1024, 128)(lambda n: band(n, [GREEN(n, 222), WHITE(n, 143), TAN(n, 342)], (222, 176, 98), 'waves'))
tex('bd_players', 1024, 128)(lambda n: band(n, [LAPIS(n, 301), WHITE(n, 144), NERO(n, 185)], (196, 204, 216), 'diamonds'))
tex('bd_keys', 1024, 128)(lambda n: band(n, [NERO(n, 186), TAN(n, 343), NERO(n, 187)], (232, 186, 100), 'triangles'))


def medallion(n, stones, points, brass):  # a compass of inlaid stone; the client's floor shows it once
    y, x = grid(n) / n * 2 - 1
    r, a = np.hypot(x, y), np.arctan2(y, x) / (2 * math.pi)
    def star(k, out, inn, turn=0.0):  # a star of k points: inside, and which half of the point (for two tones)
        t = (a * k + turn) % 1
        s = np.abs(t - 0.5) * 2  # 0 between points, 1 on one
        th = (1 - s) * math.pi / k
        ox, ix, iy = out, inn * math.cos(math.pi / k), inn * math.sin(math.pi / k)
        px, py = r * np.cos(th), r * np.sin(th)
        return (px - ox) * iy - py * (ix - ox) < 0, t < 0.5
    idx = np.zeros((n, n), int)                 # 0 the ground
    idx[r < 0.985], idx[r < 0.93], idx[r < 0.86] = 1, 2, 1
    idx[(r < 0.93) & (r > 0.86) & ((a * points * 4) % 1 < 0.5)] = 3
    for out, inn, turn, one, two in ((0.84, 0.40, 0.5, 2, 3), (0.80, 0.30, 0.0, 0, 4)):
        s, half = star(points, out, inn, turn)
        idx[s & half], idx[s & ~half] = one, two
    idx[r < 0.26], idx[r < 0.22], idx[r < 0.11] = 2, 0, 3
    return inlay(idx, stones + stones[2:3], 3, brass)


tex('md_hub', 2048, 256)(lambda n: medallion(n, [CREAM(n, 104), NERO(n, 188), GREEN(n, 223), TAN(n, 344)], 7, (232, 186, 104)))
tex('md_weapons', 2048, 256)(lambda n: medallion(n, [WHITE(n, 145), NERO(n, 189), TAN(n, 345), RED(n, 262)], 10, (232, 186, 104)))
tex('md_armour', 2048, 256)(lambda n: medallion(n, [CREAM(n, 105), NERO(n, 190), RED(n, 263), TAN(n, 346)], 6, (232, 186, 104)))
tex('md_supplies', 2048, 256)(lambda n: medallion(n, [WHITE(n, 147), GREEN(n, 224), TAN(n, 347), GREEN(n, 225)], 8, (232, 186, 104)))
tex('md_players', 2048, 256)(lambda n: medallion(n, [WHITE(n, 148), NERO(n, 191), LAPIS(n, 302), WHITE(n, 149)], 12, (200, 208, 220)))
tex('md_keys', 2048, 256)(lambda n: medallion(n, [TAN(n, 348), NERO(n, 192), NERO(n, 193), CREAM(n, 106)], 6, (240, 194, 104)))
tex('md_shots', 2048, 256)(lambda n: medallion(n, [metal(n, 95, (120, 126, 136)), metal(n, 96, (52, 56, 64)), metal(n, 97, (92, 98, 108), along='y'), metal(n, 98, (70, 75, 84))], 6, (216, 126, 64)))


def coffer(n, field, rim, stars, seed):  # a panel of a dome: night, with a gilt star in its middle
    y, x = grid(n) / n * 2 - 1
    r, a = np.hypot(x, y), np.arctan2(x, -y)
    e = 1 - np.maximum(np.abs(x), np.abs(y))
    c = arr(*field) * (1.12 - 0.3 * np.clip(r, 0, 1.2) + 0.06 * noise(n, 1.9, seed))[..., None]
    if stars:
        t = np.abs(((a / (2 * math.pi) * 8) % 1) - 0.5) * 2
        edge = 0.42 * (0.34 + 0.66 * t ** 2.2)
        half = ((a / (2 * math.pi) * 8) % 1) < 0.5
        s = 1 - smooth(-0.004, 0.004, r - edge)
        g = np.where(half[..., None], arr(250, 206, 122), arr(172, 118, 54))
        c = mix(c, g, s)
        for rr, w in ((0.56, 0.010), (0.60, 0.004)): c = mix(c, arr(222, 172, 92), np.exp(-((r - rr) / w) ** 2))
        p = (a / (2 * math.pi) * 24) % 1 - 0.5
        c = mix(c, arr(232, 190, 110), 1 - smooth(0.008, 0.013, np.hypot(p * 2 * math.pi / 24 * 0.68, r - 0.68)))
    h = np.interp(e, (0, .02, .07, .11, .13), (14, 14, 10, 2, 0)).astype(np.float32) * n / 1024
    c = mix(arr(*rim) * (1 + 0.03 * noise(n, 1.2, seed + 1))[..., None], c, smooth(0.115, 0.125, e))
    return c * relief(h)[..., None] * (0.72 + 0.28 * smooth(0.11, 0.26, e) + 0.28 * (e < 0.11))[..., None]


tex('cf_hub', 1024, 256)(lambda n: coffer(n, (30, 62, 104), (24, 48, 82), True, 120))
tex('cf_weapons', 1024, 256)(lambda n: coffer(n, (216, 204, 184), (132, 80, 46), False, 121))
tex('cf_armour', 1024, 256)(lambda n: coffer(n, (118, 28, 28), (214, 164, 86), True, 122))
tex('cf_supplies', 1024, 256)(lambda n: coffer(n, (222, 226, 214), (196, 152, 98), False, 123))
tex('cf_shots', 1024, 256)(lambda n: coffer(n, (62, 67, 76), (104, 110, 122), False, 124))
tex('cf_keys', 1024, 256)(lambda n: coffer(n, (30, 28, 36), (218, 168, 88), True, 125))


@tex('cf_players', 1024, 512)
def _(n):  # a night sky under a roof: fine stars, some with rays
    c = arr(18, 26, 66) * (1 + 0.12 * noise(n, 2, 126))[..., None]
    r, big = np.random.default_rng(12), 4
    y, x = grid(n)
    for i in range(170):
        px, py, s = r.random() * n, r.random() * n, 1.0 + 3.0 * r.random() ** 4
        dx, dy = (x - px + n / 2) % n - n / 2, (y - py + n / 2) % n - n / 2
        ray = np.exp(-np.abs(dx) / (s * 1.3) - np.abs(dy) / (s * 5)) + np.exp(-np.abs(dy) / (s * 1.3) - np.abs(dx) / (s * 5)) if s > 2 else 0
        c = mix(c, arr(248, 222, 160), np.clip(np.exp(-(dx * dx + dy * dy) / (s * s)) + ray, 0, 1))
    return c


@tex('pl_tile', 1024, 128)
def _(n):  # pool: small glass tiles in blues
    b, e = blocks(n, 16, 16)
    r = np.random.default_rng(13)
    t = r.random(256)
    c = mix(arr(18, 92, 116), arr(96, 190, 196), t[b]) * (1 + 0.05 * noise(n, 1.5, 130))[..., None]
    c[r.random(256)[b] > 0.955] = arr(214, 172, 96)
    return np.where((e < 2.6)[..., None], arr(150, 166, 164), c * relief(np.minimum(e, 9) * 0.5)[..., None])


@tex('*museum', 512, 128)
def _(n):
    a = np.abs(noise(n, 1.8, 131)); b = np.abs(noise(n, 1.8, 132, 3))
    return mix(arr(16, 74, 92), arr(70, 150, 160), np.clip(np.exp(-a * 6) * 0.7 + np.exp(-b * 8) * 0.4, 0, 1))


@tex('fc_stone', 2048)
def _(n):  # facade: blocks of pale stone in courses
    b, e = blocks(n, 4, 8, 0.5)
    r = np.random.default_rng(14).random(64)
    base = mix(arr(206, 188, 160), arr(178, 156, 128), np.clip(0.5 + 0.22 * noise(n, 1.4, 140), 0, 1))
    pit = np.clip(noise(n, 0.7, 141, 6) - 1.9, 0, 1)
    h = np.interp(e, (0, 3, 14), (0, 0, 7)).astype(np.float32) + 0.35 * noise(n, 1.1, 142, 4)
    return base * (0.90 + 0.2 * r[b])[..., None] * relief(h)[..., None] * (1 - 0.35 * pit)[..., None] * (0.55 + 0.45 * smooth(1, 5, e))[..., None]


@tex('fl_terrace', 2048)
def _(n):  # paving: big and small slabs of two pale stones
    y, x = grid(n) / n * 2
    fx, fy = x % 1, y % 1
    idx = np.where((fx < 0.68) & (fy < 0.68), 0, np.where((fx >= 0.68) & (fy >= 0.68), 2, 1))
    stone = lambda s, a, b: mix(arr(*a), arr(*b), np.clip(0.5 + 0.2 * noise(n, 1.3, s), 0, 1)) * relief(0.5 * noise(n, 1.0, s + 1, 4))[..., None]
    return inlay(idx, [stone(150, (196, 182, 160), (168, 150, 126)), stone(152, (160, 146, 128), (134, 120, 104)), stone(154, (96, 86, 84), (74, 66, 66))], 2, (90, 80, 70))


@tex('rk_cliff', 1024, 512)
def _(n):  # the rock under the terrace and the floating stones
    h = 9 * np.abs(noise(n, 1.7, 160)) + 5 * np.abs(warp(noise(n, 1.4, 161, 4), noise(n, 2, 162) * 20, 0)) + noise(n, 0.9, 163)
    c = mix(arr(74, 62, 66), arr(166, 142, 122), np.clip(h / 20, 0, 1))
    return c * relief(h, 0.8)[..., None]


@tex('gr_hedge', 1024, 256)
def _(n):  # clipped box leaves, back to front
    r, s = np.random.default_rng(15), 2
    im = Image.new('RGB', (n, n), (10, 22, 12))
    d = ImageDraw.Draw(im)
    for layer in range(4):
        for _ in range(2600):
            x, y, a, l = r.random() * n, r.random() * n, r.random() * 6.283, r.uniform(9, 17)
            lum = (0.34 + 0.22 * layer) * r.uniform(0.75, 1.2) * (1.12 - 0.3 * math.sin(a))
            col = tuple(int(min(255, v * lum)) for v in (96, 152, 62))
            rib = tuple(int(min(255, v * lum * 1.3)) for v in (110, 164, 76))
            ux, uy = math.cos(a) * l, math.sin(a) * l
            shape = [(ux * t - uy * w, uy * t + ux * w) for t, w in ((-1, 0), (-.5, .42), (.2, .46), (1, 0), (.2, -.46), (-.5, -.42))]
            for ox in (-n, 0, n):
                for oy in (-n, 0, n):
                    if -20 < x + ox < n + 20 and -20 < y + oy < n + 20:
                        d.polygon([(x + ox + p, y + oy + q) for p, q in shape], fill=col)
                        d.line([(x + ox - ux, y + oy - uy), (x + ox + ux * .8, y + oy + uy * .8)], fill=rib)
    return np.asarray(im, np.float32)


@tex('tg_range', 1024, 256)
def _(n):  # a target for the range
    y, x = grid(n) / n * 2 - 1
    r = np.hypot(x, y)
    idx = np.where(r > 0.94, 0, np.where(r < 0.16, 2, np.floor((0.94 - r) / 0.156).astype(int) % 2 + 1))
    return inlay(idx, [NERO(n, 194), CREAM(n, 107), RED(n, 264)], 4, (232, 186, 104))


def glow(n, color, vertical=False):  # a strip of light behind milk glass
    y, x = grid(n) / n
    e = np.minimum(y, 1 - y) * 2
    c = mix(arr(*color) * 0.75, np.minimum(arr(*color) * 0.35 + 180, 255), smooth(0.0, 0.7, e))
    return c


LUMA = {}  # name -> how much of the picture shines
for k, c in dict(warm=(255, 206, 140), cool=(170, 206, 255), orange=(255, 142, 56), green=(190, 255, 196), gold=(255, 190, 88), white=(255, 240, 216)).items():
    tex('gl_' + k, 128, 64)(lambda n, c=c: glow(n, c))
    LUMA['gl_' + k] = 1.0
tex('lt_light', 256, 64)(lambda n: glow(n, (255, 220, 160)))  # "light" in a name: the client hangs a halo on it
LUMA['lt_light'] = 1.0


@tex('sky_museum', 256, 256)
def _(n):  # for clients without the skybox: evening clouds (left half in front, index 0 see-through)
    m = n // 2
    a, b = noise(m, 1.6, 170), noise(m, 1.8, 171)
    front = np.where((a > 0.35)[..., None], mix(arr(120, 84, 104), arr(222, 150, 120), np.clip(a - 0.35, 0, 1)), 0)
    return np.concatenate([np.concatenate([front, mix(arr(28, 34, 66), arr(72, 60, 98), np.clip(0.5 + b * 0.25, 0, 1))], 1)] * 2)


def palette(pak=PAK):
    d = open(pak, 'rb').read()
    ofs, size = struct.unpack('<2i', d[4:12])
    for i in range(ofs, ofs + size, 64):
        if d[i:i + 56].split(b'\0')[0] == b'gfx/palette.lmp':
            p = struct.unpack('<i', d[i + 56:i + 60])[0]
            return np.frombuffer(d[p:p + 768], np.uint8).reshape(256, 3).astype(np.float32)
    raise SystemExit('no gfx/palette.lmp in ' + pak)


def make_texture(job):
    """Writes the picture(s) of one texture and returns its miptex for the WAD."""
    name, out, pal = job
    f, n, texels = TEX[name]
    rgb = np.clip(f(n), 0, 255)
    img = Image.fromarray((rgb + 0.5).clip(0, 255).astype(np.uint8))
    if not name.startswith('sky'):
        path = os.path.join(out, name.replace('*', '#'))
        # the client adds the glow to the picture, so what shines keeps only a trace of itself there
        if name in LUMA:
            Image.fromarray((rgb * 0.9).astype(np.uint8)).save(path + '_luma.png')
            Image.fromarray((rgb * 0.1).astype(np.uint8)).save(path + '.png')
        else: img.save(path + '.png', compress_level=4)
    w, h = (256, 128) if name.startswith('sky') else (texels, texels)
    if name.startswith('sky'): img = img.crop((0, 0, 256, 128))
    lo, hi = (0, 256) if name in LUMA else (0, 224)  # from 224 on Quake's colours shine
    mips = []
    for k in range(4):
        a = np.asarray(img.resize((w >> k, h >> k), Image.BOX), np.float32).reshape(-1, 3)
        weight = arr(0.55, 0.77, 0.33)
        a, inv = np.unique((a / 4).round(), axis=0, return_inverse=True)
        idx = np.concatenate([(((a[i:i + 4096, None] * 4 - pal[None, lo:hi]) * weight) ** 2).sum(2).argmin(1) + lo for i in range(0, len(a), 4096)])
        mips.append(idx[inv.ravel()].astype(np.uint8).tobytes())
    head, offs = 40, []
    for m in mips: offs.append(head); head += len(m)
    return name, struct.pack('<16s6I', name.encode(), w, h, *offs) + b''.join(mips)


def write_wad(path, lumps):
    body, directory, at = b'', b'', 12
    for name, d in lumps:
        directory += struct.pack('<3i2BH16s', at, len(d), len(d), 0x44, 0, 0, name.encode())
        body += d; at += len(d)
    open(path, 'wb').write(struct.pack('<4s2i', b'WAD2', len(lumps), at) + body + directory)

# ---------------------------------------------------------------- the sky

SUN = (0.0, 13.0)  # yaw and height in degrees: in the window at the end of the weapon hall


def direction(yaw, up):
    a, b = math.radians(yaw), math.radians(up)
    return np.array([math.cos(b) * math.cos(a), math.cos(b) * math.sin(a), math.sin(b)], np.float32)


CUBE = np.random.default_rng(1).random(64 ** 3, np.float32)


def lattice(p, seed):
    """Value noise in space, 0 to 1."""
    i = np.floor(p)
    f = p - i
    f = f * f * f * (f * (f * 6 - 15) + 10)
    i = i.astype(np.int32) + np.array([seed * 23, seed * 41, seed * 7], np.int32)
    x0, y0, z0 = i[..., 0] & 63, (i[..., 1] & 63) << 6, (i[..., 2] & 63) << 12
    x1, y1, z1 = (i[..., 0] + 1) & 63, ((i[..., 1] + 1) & 63) << 6, ((i[..., 2] + 1) & 63) << 12
    x, y, z = f[..., 0], f[..., 1], f[..., 2]
    def row(at): a = CUBE[at + x0]; return a + (CUBE[at + x1] - a) * x
    def sheet(at): a = row(at + y0); return a + (row(at + y1) - a) * y
    a = sheet(z0)
    return a + (sheet(z1) - a) * z


def fbm(p, seed, octaves):
    s, a, t = 0, 0.5, 0
    for o in range(octaves):
        s = s + a * lattice(p * 2.03 ** o + 17.7 * o, seed + o); t += a; a *= 0.52
    return s / t


def ramp(x, stops):
    x0, c = [s[0] for s in stops], arr(*[s[1] for s in stops])
    return np.stack([np.interp(x, x0, c[:, k]) for k in range(3)], -1).astype(np.float32)


def heavens(d, clouds=True):
    """Colour of the sky in direction d (z >= 0): a sunset at SUN, night behind one's back."""
    z = np.clip(d[..., 2], 0, 1)
    s = np.clip(d @ direction(*SUN), -1, 1)
    flat = np.hypot(d[..., 0], d[..., 1]) + 1e-6
    toward = 0.5 + 0.5 * d[..., 0] / flat  # 1 on the sun's side
    day = ramp(z, [(0, (255, 170, 92)), (.05, (255, 150, 92)), (.13, (232, 122, 112)), (.28, (150, 96, 146)), (.5, (70, 72, 140)), (1, (26, 36, 88))])
    night = ramp(z, [(0, (150, 112, 150)), (.06, (138, 98, 152)), (.16, (84, 74, 140)), (.35, (38, 48, 108)), (1, (20, 30, 78))])
    c = mix(night, day, smooth(0.05, 0.95, toward))
    # the milky way: a frayed band across the dark side
    axis = np.array([0.55, 0.42, 0.72], np.float32); axis /= np.linalg.norm(axis)
    off = d @ axis + 0.10 * (fbm(d * 3.1, 40, 4) - 0.5)
    dust = fbm(d * 7.0, 50, 6)
    belt = np.exp(-(off / 0.16) ** 2) * smooth(0.10, 0.45, z) * (1 - 0.75 * smooth(0.55, 1, toward) * (1 - z))
    c = c + (belt * smooth(0.36, 0.72, dust))[..., None] * arr(118, 104, 150) + (belt * smooth(0.5, 0.8, fbm(d * 5.3, 60, 5)))[..., None] * arr(86, 40, 74)
    # the sun and its glow
    c = c + np.exp((s - 1) * 14)[..., None] * arr(96, 44, 8) + np.exp((s - 1) * 120)[..., None] * arr(120, 76, 30)
    if clouds:
        for h, scale, seed, cut, thick in ((0.10, 1.05, 70, 0.50, 0.9), (0.055, 0.62, 80, 0.53, 0.75)):
            p = np.stack([d[..., 0] / (z + h) * scale, d[..., 1] / (z + h) * scale * 0.55, np.full_like(z, seed)], -1)
            p[..., 0] *= 0.45 if seed == 80 else 0.8
            p = p + 0.8 * (np.stack([lattice(p * 0.9, seed + 7), lattice(p * 0.9, seed + 8), z * 0], -1) - 0.5)
            v = fbm(p, seed, 6)
            a = smooth(cut, cut + 0.24, v) * smooth(0.0, 0.05, z) * (1 - smooth(0.35, 0.8, z) * 0.75) * thick
            q = p + np.array([0.16, 0, 0], np.float32)
            edge = np.clip((v - fbm(q, seed, 4)) * 3.2 + 0.5, 0, 1)  # lit where it thins towards the sun
            lit = mix(ramp(edge, [(0, (76, 58, 104)), (.5, (150, 92, 122)), (1, (240, 160, 150))]), ramp(edge, [(0, (128, 66, 92)), (.5, (228, 118, 96)), (1, (255, 214, 150))]), smooth(0.2, 1, toward))
            lit = lit * (1.0 - 0.45 * smooth(0.2, 0.9, z))[..., None]
            c = mix(c, lit, a)
    if not clouds: return c
    disc = smooth(math.cos(math.radians(1.75)), math.cos(math.radians(1.55)), s)
    return mix(c, arr(255, 246, 214), disc)


def sky_strip(side, big, top, rows):
    v, u = (np.mgrid[top:top + rows, 0:big].astype(np.float32) + 0.5) / big * 2 - 1
    o = np.ones_like(u)
    r = dict(ft=(o, -v, -u), bk=(-o, -v, u), up=(u, o, v), dn=(u, -o, -v), rt=(u, -v, o), lf=(-u, -v, -o))[side]  # a cube face, as Vulkan samples it
    d = np.stack([r[2], -r[0], r[1]], -1)
    d /= np.linalg.norm(d, axis=-1, keepdims=True)
    z, az = d[..., 2], np.arctan2(d[..., 1], d[..., 0])
    # sea below: the sky mirrored, broken by waves that get finer towards the horizon, with a road of light
    m = d.copy()
    m[..., 2] = np.abs(z)
    low = z < 0.004
    c = heavens(m)
    if low.any():
        depth = np.maximum(-z, 0.004)
        p = np.stack([d[..., 0] / depth, d[..., 1] / depth, z * 0], -1)
        w1, w2 = fbm(p * 5, 90, 5) - 0.5, fbm(p * np.array([9, 21, 1], np.float32), 95, 3) - 0.5
        calm = smooth(0.0, 0.10, depth)
        k = d.copy()
        k[..., 2] = np.abs(-z + (w1 * 0.55 + w2 * 0.25) * (0.05 + 0.5 * calm) * 0.5) + 0.01
        k[..., 1] += w1 * 0.10
        k /= np.linalg.norm(k, axis=-1, keepdims=True)
        sea = heavens(k, False) * mix(arr(0.62, 0.60, 0.70), arr(0.20, 0.32, 0.46), smooth(0.02, 0.6, depth))
        side_ = np.abs(np.angle(np.exp(1j * (az - math.radians(SUN[0])))))
        road = np.exp(-(side_ / (0.035 + 0.16 * depth)) ** 2) * smooth(-0.10, 0.22, w1 + w2 * 0.8) * np.exp(-depth * 6)
        sea = sea + road[..., None] * arr(255, 176, 92)
        c = np.where((z < 0)[..., None], sea, c)
    # islands and mountains, farther ones paler; none in front of the sun
    ring = np.stack([np.cos(az), np.sin(az), az * 0], -1)
    clear = smooth(0.10, 0.55, np.abs(np.angle(np.exp(1j * (az - math.radians(SUN[0]))))))
    haze = heavens(np.stack([np.cos(az) * 0.998, np.sin(az) * 0.998, np.full_like(az, 0.03)], -1), False)
    for i, (high, freq, dark) in enumerate(((0.190, 2.6, 0.42), (0.120, 4.1, 0.66), (0.060, 7.0, 0.88))):
        q = ring * freq + 9.1 * i
        peaks = sum(np.abs(2 * lattice(q * 2.1 ** o, 100 + 9 * i + o) - 1) * 0.5 ** o for o in range(6)) / 1.97
        top = high * clear * smooth(0.0, 0.75, lattice(ring * 1.9 + 3.3 * i, 130 + i)) * (0.12 + 1.5 * peaks) - 0.004
        inside = smooth(-0.0012, 0.0012, top - np.abs(z)) * np.where(z > 0, 1, 0.35 * smooth(0.12, 0, -z))
        shade = 0.90 + 0.20 * fbm(np.stack([az * 60 + z * 160, z * 60, az * 0], -1), 140 + i, 4)
        c = mix(c, mix(haze, arr(44, 34, 66), dark) * shade[..., None] * (0.8 + 0.2 * smooth(0, high, z))[..., None], inside)
    return c


def make_sky_face(job):
    side, big, out = job
    c = np.concatenate([sky_strip(side, big, y, 64) for y in range(0, big, 64)])  # strips stay in the processor's cache
    # stars, only where it is dark
    g = np.random.default_rng(21)
    s = g.standard_normal((9000, 3)); s /= np.linalg.norm(s, axis=1, keepdims=True); s = s[s[:, 2] > 0.08]
    mag, hue = g.random(len(s)) ** 7, g.random(len(s))
    rr = np.stack([-s[:, 1], s[:, 2], s[:, 0]], 1)
    a = np.abs(rr)
    axis, sign = dict(ft=(0, 1), bk=(0, -1), up=(1, 1), dn=(1, -1), rt=(2, 1), lf=(2, -1))[side]
    on = (a.argmax(1) == axis) & (rr[:, axis] * sign > 0)
    for (x, y, zz), b, t in zip(rr[on], mag[on], hue[on]):
        mm = abs((x, y, zz)[axis])
        uu, vv = dict(ft=(-zz, -y), bk=(zz, -y), up=(x, zz), dn=(x, -zz), rt=(x, -y), lf=(-x, -y))[side]
        px, py, rad = (uu / mm + 1) / 2 * big, (vv / mm + 1) / 2 * big, (0.55 + 1.5 * b) * big / 1536
        x0, x1, y0, y1 = int(max(px - 9, 0)), int(min(px + 10, big)), int(max(py - 9, 0)), int(min(py + 10, big))
        if x0 >= x1 or y0 >= y1: continue
        yy, xx = np.mgrid[y0:y1, x0:x1] + 0.5
        dark = np.clip(1.25 - c[y0:y1, x0:x1].mean() / 118, 0, 1) * smooth(0.10, 0.28, zz * 0 + y / 1.0)
        c[y0:y1, x0:x1] += (np.exp(-((xx - px) ** 2 + (yy - py) ** 2) / (rad * rad)) * dark * (70 + 250 * b))[..., None] * mix(arr(1, .86, .72), arr(.78, .88, 1), t)
    c = c + np.random.default_rng(5).random(c.shape, np.float32) - 0.5  # no bands
    Image.fromarray(np.clip(c, 0, 255).astype(np.uint8)).save(os.path.join(out, 'museum_%s.png' % side), compress_level=4)

# ---------------------------------------------------------------- brushes

UP = np.array([0.0, 0, 1])
EDGE = 1e9
RACKS, SOLIDS = [], []  # for the checks: (id, frame, x of the board), and the planes of every solid brush


class Frame:
    """A place to build in: x ahead, y to the left, z up."""
    def __init__(s, o=(0, 0, 0), yaw=0.0):
        a = math.radians(yaw)
        s.o, s.yaw = np.array(o, float), yaw
        s.x, s.y = np.array([math.cos(a), math.sin(a), 0]), np.array([-math.sin(a), math.cos(a), 0])
    def __call__(s, x, y, z=0.0): return s.o + s.x * x + s.y * y + UP * z
    def at(s, x, y, z=0.0, yaw=0.0): return Frame(s(x, y, z), s.yaw + yaw)


PLANES, KNOWN = np.zeros((40000, 4)), []


def shared(nv, three):
    """The same three points for every face on one plane: two planes a hairline apart make the compiler leak."""
    sign = 1 if (nv > 1e-6).any() and nv[np.argmax(np.abs(nv) > 1e-6)] > 0 else -1
    want = np.append(nv * sign, nv @ three[0] * sign)
    off = np.abs(PLANES[:len(KNOWN)] - want)
    i = np.flatnonzero((off[:, :3].max(1) < 2e-5) & (off[:, 3] < 0.03))
    if len(i): three = KNOWN[i[0]]
    else:
        three = three if sign > 0 else three[::-1]
        PLANES[len(KNOWN)] = want; KNOWN.append(three)
    return three if sign > 0 else three[::-1]


class Group:
    """Brushes that become one entity of the map."""
    def __init__(s, **keys): s.keys, s.brushes = keys, []

    def loft(s, f, a, b, mat):
        """The body between two flat outlines with as many corners (in the frame's coordinates). mat: a texture or a dict of
        them for 'A', 'B', 'up', 'dn' and '*'; a texture is a name or (name, options): w, h size of the picture in units,
        polar: along y of the frame, mid: centred on the face, u, v: shift in units, side: frame to line up with."""
        a, b = [f(*p) for p in a], [f(*p) for p in b]
        n = len(a)
        middle = sum(a + b) / (2 * n)
        faces, planes = [('A', a), ('B', b)] + [(i, [a[i], a[(i + 1) % n], b[(i + 1) % n], b[i]]) for i in range(n)], []
        lines = []
        for key, pts in faces:
            pts = [p for i, p in enumerate(pts) if np.linalg.norm(p - pts[i - 1]) > 0.01]
            if len(pts) < 3: continue
            nv = sum((np.cross(pts[i] - pts[0], pts[(i + 1) % len(pts)] - pts[0]) for i in range(len(pts))), np.zeros(3))
            if np.linalg.norm(nv) < 0.01: continue
            nv /= np.linalg.norm(nv)
            if nv @ (pts[0] - middle) < 0: nv, pts = -nv, pts[::-1]
            k = len(pts)
            i, j = max(((i, j) for i in range(1, k) for j in range(i + 1, k)), key=lambda t: np.linalg.norm(np.cross(pts[t[0]] - pts[0], pts[t[1]] - pts[0])))
            p0, p1, p2 = pts[0], pts[i], pts[j]
            if np.cross(p0 - p1, p2 - p1) @ nv < 0: p0, p2 = p2, p0  # Quake's order
            assert max(abs((p - p0) @ nv) for p in pts) < 0.05, ('not flat', key, pts)
            planes.append((nv, float(nv @ p0)))
            m = mat
            if isinstance(m, dict): m = m.get(key, m.get('up' if nv[2] > .7 else 'dn' if nv[2] < -.7 else '*', m['*']))
            name, o = m if isinstance(m, tuple) else (m, {})
            lines.append(s.face(f, name, o, nv, pts, shared(nv, (p0, p1, p2))))
        s.brushes.append('{\n' + '\n'.join(lines) + '\n}')
        if mat not in ('*museum', 'clip', 'skip'): SOLIDS.append(planes)

    def face(s, f, name, o, nv, pts, three):
        texels = TEX[name][2] if name in TEX else 64
        th = 128 if name.startswith('sky') else texels
        w, h = o.get('w', texels / 2), o.get('h', o.get('w', th / 2))
        g = o.get('side', f)
        if abs(nv[2]) > 0.9: u = g.y if o.get('polar') else g.x
        else: u = np.cross(UP, nv); u /= np.linalg.norm(u)
        v = np.cross(u, nv)
        mid = sum(pts) / len(pts)
        su, sv = w / texels, h / th
        # the middle of the picture falls on the frame's origin; on a wall its lower edge is on the frame's floor
        at_u = (mid if o.get('mid') else g.o) @ u
        if o.get('mid') or abs(nv[2]) > 0.9: at_v, kv = (mid if o.get('mid') or o.get('polar') else g.o) @ v, 0.5
        else: at_v, kv = v @ (mid + v * ((g.o[2] - mid[2]) / v[2])), 1.0
        du = 0.5 * texels - (at_u - o.get('u', 0)) / su
        dv = kv * th - (at_v - o.get('v', 0)) / sv
        q = lambda p: '( %.7f %.7f %.7f )' % tuple(p)
        return '%s %s %s %s [ %.7f %.7f %.7f %.4f ] [ %.7f %.7f %.7f %.4f ] 0 %.6f %.6f' % (*map(q, three), name, *u, du % texels, *v, dv % th, su, sv)

    def box(s, f, x0, x1, y0, y1, z0, z1, mat):
        """y may be -EDGE or EDGE: to the corner with the next side of the room and 8 more, into that one's wall, so that nothing leaks."""
        cut = lambda x, y: math.copysign(x * f.k + 8, y) if abs(y) == EDGE else y
        p = [(x0, cut(x0, y0)), (x1, cut(x1, y0)), (x1, cut(x1, y1)), (x0, cut(x0, y1))]
        s.loft(f, [(x, y, z0) for x, y in p], [(x, y, z1) for x, y in p], mat)

    def disc(s, f, r, z0, z1, mat, n=16, r1=None, turn=0.5):
        """A round body, r0 below and r1 above; r is the distance of its sides."""
        c = lambda r, z: [(r / math.cos(math.pi / n) * math.cos(2 * math.pi * (i + turn) / n), r / math.cos(math.pi / n) * math.sin(2 * math.pi * (i + turn) / n), z) for i in range(n)]
        s.loft(f, c(r, z0), c(r if r1 is None else r1, z1), mat)

    def turned(s, f, profile, mat, n=12):
        for (r0, z0), (r1, z1) in zip(profile, profile[1:]):
            if z1 > z0: s.disc(f, r0, z0, z1, mat, n, r1)

    def ring(s, f, n, outline, mat, turn=0.5, only=None):
        """A convex outline of (r, z) led around: n flat sides, r is the distance of their middles."""
        k, lap = math.tan(math.pi / n), 4 if s in (WORLD, SMOOTH) else 0  # what seals the map overlaps, outside of what one sees
        for i in range(n):
            if only and i not in only: continue
            g = f.at(0, 0, 0, 360.0 * (i + turn - 0.5) / n)
            s.loft(g, [(r, -r * k - lap, z) for r, z in outline], [(r, r * k + lap, z) for r, z in outline], mat)

    def rib(s, f, yaw, outline, half, mat):
        g = f.at(0, 0, 0, yaw)
        s.loft(g, [(r, -half, z) for r, z in outline], [(r, half, z) for r, z in outline], mat)

    def arch(s, f, x0, x1, half, spring, rise, top, mat, steps=12, trim=None):
        """Fills a straight-topped opening down to a round arch; trim = (texture, width, how far it stands out)."""
        p = [(half * math.cos(math.pi * i / steps), spring + rise * math.sin(math.pi * i / steps)) for i in range(steps + 1)]
        for (y0, z0), (y1, z1) in zip(p, p[1:]):
            o = [(y0, z0), (y0, top), (y1, top), (y1, z1)]
            s.loft(f, [(x0, y, z) for y, z in o], [(x1, y, z) for y, z in o], mat)
        if trim:
            name, wide, out = trim
            q = [((half + wide) * math.cos(math.pi * i / steps), spring + (rise + wide) * math.sin(math.pi * i / steps)) for i in range(steps + 1)]
            for i in range(steps):
                o = [p[i], q[i], q[i + 1], p[i + 1]]
                l = math.dist(q[i], q[i + 1])
                for a, b in ((x0 - out, x0), (x1, x1 + out)): s.loft(f, [(a, y, z) for y, z in o], [(b, y, z) for y, z in o], name)
            for y in (-1, 1):
                for a, b in ((x0 - out, x0), (x1, x1 + out)): s.box(f, a, b, *sorted((y * half, y * (half + wide))), 0, spring, name)


WORLD = Group()                                                                   # the shell: seals the map and cuts the view
SMOOTH = Group(classname='func_group', _phong=1, _phong_angle=50)                  # shells that are lit as if they were round
DETAIL = Group(classname='func_detail')
ROUND = Group(classname='func_detail', _phong=1, _phong_angle=50)
CLIP = Group()
PILLARS = Group(classname='func_wall')  # unseen cores of columns and trees: clip stops only players, these stop rockets too
ENTS, ZONES = [], []
TRIM = BODY = None  # ornament of the place that is being built: entities of their own, so that they do not cut up the walls


def zone():
    """New entities for the next piece: TRIM is only seen, BODY is in one's way too. Small ones: the brushes of one cut each other."""
    global TRIM, BODY
    TRIM, BODY = [Group(classname=c, _phong=1, _phong_angle=50, _shadow=1) for c in ('func_illusionary', 'func_wall')]
    ZONES.extend((TRIM, BODY))


def ent(cls, at, **k): ENTS.append(dict(classname=cls, origin='%g %g %g' % tuple(np.round(at, 1)), **{a.lstrip('_') if a == '_angle' else a: v for a, v in k.items()}))


def light(at, power, color=(255, 226, 184), wait=1.0, **k): ent('light', at, light=int(power), _color='%d %d %d' % color, wait=wait, **k)


def spot(at, target, power, color=(255, 232, 200), cone=70, soft=30, wait=0.8, **k):
    d = np.array(target, float) - at
    light(at, power, color, wait, angle=cone, _softangle=soft, mangle='%.1f %.1f 0' % (math.degrees(math.atan2(d[1], d[0])), math.degrees(math.atan2(d[2], math.hypot(d[0], d[1])))), **k)


def skylight(texture, power, color, wait=1.0): ENTS.append(dict(classname='light', origin='0 0 %d' % (100 + len(ENTS) % 97), _surface=texture, light=power, _color='%d %d %d' % color, wait=wait, _surface_offset=2))

# ---------------------------------------------------------------- the museum

H = 850                  # every way and room is built in a frame of its own, in which the wall of the nave is at x = H
BAY, LONG, HALL = 750, 1500, 288  # the nave: a room every BAY, half its length, half its width
GATE, DOOR = 128, 160    # how long and half how wide the ways to the areas are; the two large rooms lie farther out
SPRING, RISE = 190, 106  # their arches
SIDE = 320.0             # half a side of every room
WIDE = 264               # half a board: four columns of 120 and some air
T = 48                   # walls
BOARD = 24               # how deep the display boards lie in the walls


def apothem(n): return SIDE / math.tan(math.pi / n)


def rack(f, a, name, look):
    """A display wall on a side of a room: f looks at the side, whose face is at x = a."""
    x, trim, strip, w = a + BOARD, look['metal'], look['strip'], WIDE
    ent('info_null', f(x, 0, 0), rack=name, wide='480', angle='%d' % round((f.yaw + 180) % 360))
    RACKS.append((name, f, x))
    WORLD.box(f, x, x + T, -EDGE, EDGE, -16, look['wall'], {'A': (look['board'], dict(w=264, h=236)), '*': look['board']})
    for y0, y1 in ((-EDGE, -w), (w, EDGE)): WORLD.box(f, a, x, y0, y1, -16, look['wall'], look['stone'])
    WORLD.box(f, a, x, -w, w, 236, look['wall'], look['stone'])
    # frame, standing out a little; ledges under the upper rows; light all around the board
    for y0, y1 in ((-w - 14, -w), (w, w + 14)): TRIM.box(f, a - 5, a, y0, y1, 0, 250, trim)
    TRIM.box(f, a - 5, a, -w, w, 236, 250, trim)
    for z in (72, 136): TRIM.box(f, x - 1.5, x, -w + 2, w - 2, z - 2, z, trim)
    TRIM.box(f, a + 3, a + 17, -w + 10, w - 10, 230, 236, {'dn': (strip, dict(w=32, polar=1)), '*': trim})
    for y0, y1 in ((-w, -w + 5), (w - 5, w)): TRIM.box(f, a + 8, a + 18, y0, y1, 4, 226, {'*': (strip, dict(w=32, h=32, mid=1)), 'up': trim, 'dn': trim})
    for y in (-180, -60, 60, 180): spot(f(a - 92, y, look['wall'] - 26), f(x, y, 70), look['lamp'] * 0.85, look['white'], 80, 44, 0.7)


def window(f, a, look, half=136, sill=40, spring=196):
    """An arched window with the evening behind it."""
    top = spring + half + 4
    for y0, y1 in ((-EDGE, -half), (half, EDGE)): WORLD.box(f, a, a + 56, y0, y1, -16, look['wall'], look['stone'])
    WORLD.box(f, a, a + 56, -half, half, -16, sill, look['stone'])
    WORLD.box(f, a, a + 56, -half, half, top, look['wall'], look['stone'])
    TRIM.arch(f, a, a + 56, half, spring, half, top, look['stone'], 14)
    p = [(math.cos(math.pi * i / 14), math.sin(math.pi * i / 14)) for i in range(15)]
    for (c0, s0), (c1, s1) in zip(p, p[1:]):
        o = [(half * c0, spring + half * s0), ((half + 12) * c0, spring + (half + 12) * s0), ((half + 12) * c1, spring + (half + 12) * s1), (half * c1, spring + half * s1)]
        TRIM.loft(f, [(a - 5, y, z) for y, z in o], [(a, y, z) for y, z in o], look['metal'])
    for y0, y1 in ((-half - 12, -half), (half, half + 12)): TRIM.box(f, a - 5, a, y0, y1, sill, spring, look['metal'])
    TRIM.box(f, a - 14, a + 40, -half - 20, half + 20, sill - 8, sill, look['base'])
    for y in (-half / 3, half / 3):  # slim mullions and a transom
        TRIM.box(f, a + 30, a + 36, y - 3, y + 3, sill, spring + math.sqrt(half * half - y * y), look['metal'])
    TRIM.box(f, a + 31, a + 35, -half, half, spring - 3, spring + 3, look['metal'])
    WORLD.box(f, a + 56, a + 72, -EDGE, EDGE, -16, look['wall'], 'sky_museum')


def plain(f, a, look):
    """A side without exhibits: a tall niche with a lamp and a clipped tree."""
    half, spring, top = 84, 190, 278
    WORLD.box(f, a + 40, a + 64, -EDGE, EDGE, -16, look['wall'], look['niche'])
    for y0, y1 in ((-EDGE, -half), (half, EDGE)): WORLD.box(f, a, a + 40, y0, y1, -16, look['wall'], look['stone'])
    WORLD.box(f, a, a + 40, -half, half, top, look['wall'], look['stone'])
    TRIM.arch(f, a, a + 40, half, spring, half, top, {'*': look['niche'], 'A': look['stone']}, 12)
    p = [(math.cos(math.pi * i / 12), math.sin(math.pi * i / 12)) for i in range(13)]
    for (c0, s0), (c1, s1) in zip(p, p[1:]):
        o = [(half * c0, spring + half * s0), ((half + 10) * c0, spring + (half + 10) * s0), ((half + 10) * c1, spring + (half + 10) * s1), (half * c1, spring + half * s1)]
        TRIM.loft(f, [(a - 4, y, z) for y, z in o], [(a, y, z) for y, z in o], look['metal'])
    for y0, y1 in ((-half - 10, -half), (half, half + 10)): TRIM.box(f, a - 4, a, y0, y1, 0, spring, look['metal'])
    tree(f.at(a + 10, 0), look)
    light(f(a + 8, 0, 238), 170, look['white'], 1.4)


def tree(f, look, high=150):
    """Box clipped to a cone of balls, in a stone pot."""
    TRIM.turned(f, [(20, 0), (18, 10), (28, 40)], {'*': look['base'], 'up': 'rk_cliff'}, 8)
    TRIM.turned(f, [(4, 40), (4, 54)], 'wd_beam', 8)
    z = 52
    for r in (30, 23, 16):
        TRIM.turned(f, [(r * .6, z), (r, z + r * .65), (r * .9, z + r * 1.3), (r * .4, z + r * 1.8)], 'gr_hedge', 8)
        z += r * 1.8
    PILLARS.disc(f, 24, 0, 200, 'skip', 8)


def column(f, look, top, r=20):
    m, b = look['metal'], look['base']
    TRIM.disc(f, r + 9, 0, 14, b, 8)
    TRIM.turned(f, [(r + 6, 14), (r + 1, 27)], m, 12)
    TRIM.turned(f, [(r, 27), (r - 2, top - 40)], (look['shaft'], dict(w=2 * math.pi * r)), 12)
    TRIM.turned(f, [(r + 2, top - 40), (r - 1, top - 30), (r + 9, top - 10)], m, 12)
    TRIM.disc(f, r + 11, top - 10, top, b, 8)
    PILLARS.disc(f, r + 2, 0, top, 'skip', 8)


def dome(c, n, look, r0, z0, high, eye, rings=4, turn=0.5, ribs=True, lantern=48, sky=True):
    """A shell of rings from radius r0 at z0 to a round eye; sky or a bright disc in the eye."""
    a1 = math.acos(eye / r0)
    p = [(r0 * math.cos(a1 * i / rings), z0 + high * math.sin(a1 * i / rings) / math.sin(a1)) for i in range(rings + 1)]
    m = look['metal']
    zone(); ribs_ = TRIM; zone()
    for i, ((ra, za), (rb, zb)) in enumerate(zip(p, p[1:])):
        w, h = 2 * ra * math.tan(math.pi / n), math.hypot(ra - rb, zb - za)
        dr, dz = (rb - ra) / h * 3, (zb - za) / h * 3  # each ring reaches a little into its neighbours
        SMOOTH.ring(c, n, [(ra - dr, za - dz), (rb + dr, zb + dz), (rb + 60, zb + 60), (ra + 60, za + (56 if i else -8))], (look['dome'], dict(w=max(w, 8), h=h, mid=1)), turn)
        if ribs:
            for k in range(0, n, 2 if n > 12 else 1): ribs_.rib(c, 360 * (k + 0.5) / n, [(x / math.cos(math.pi / n), z) for x, z in ((ra, za), (rb, zb), (rb - 9, zb - 5), (ra - 9, za - 5))], 5 if n > 12 else 7, m)
        if i: TRIM.ring(c, n, [(ra + 1, za + 1), (ra - 9, za - 5), (ra - 4, za - 11), (ra + 5, za - 7)], (m, dict(w=32, h=12, mid=1)), turn)
    z = p[-1][1]
    TRIM.ring(c, n, [(eye - 8, z - 6), (eye + 4, z - 10), (eye + 4, z + 8), (eye - 8, z + 8)], (m, dict(w=32, h=18, mid=1)), turn)
    SMOOTH.ring(c, n, [(eye, z), (eye, z + lantern), (eye + 60, z + lantern), (eye + 60, z)], look['base'], turn)
    WORLD.disc(c, eye + 60, z + lantern, z + lantern + 16, 'sky_museum' if sky else {'*': 'mt_dark', 'dn': (look['strip'], dict(w=2 * eye + 8))}, n, turn=turn)
    # a plain lid over the vault: whatever hairline the compiler finds between its plates ends here
    WORLD.ring(c, n, [(r0 + 44, z0 - 20), (r0 + 44, z + lantern + 40), (r0 + 64, z + lantern + 40), (r0 + 64, z0 - 20)], 'mt_dark', turn)
    WORLD.disc(c, r0 + 64, z + lantern + 40, z + lantern + 56, 'mt_dark', n, turn=turn)
    return z


def room(ray, n, look, sides, area, gate):
    """A many-sided room at the end of a way; sides: turn -> what is on that wall."""
    a, yaw = apothem(n), ray.yaw
    c = ray.at(H + gate + a, 0)
    wall = look['wall']
    zone(); columns = TRIM
    for i in range(n):
        g = c.at(0, 0, 0, 360 * i / n)
        g.k = math.tan(math.pi / n)
        zone()
        turn = (360 * i // n + 180) % 360 - 180
        if turn == -180:  # the way in
            for y0, y1 in ((-EDGE, -DOOR), (DOOR, EDGE)): WORLD.box(g, a, a + 32, y0, y1, -16, wall, look['stone'])
            WORLD.box(g, a, a + 32, -DOOR, DOOR, 300, wall, look['stone'])
        else:
            what = sides.get(turn)
            if what == 'window': window(g, a, look)
            elif what is None: plain(g, a, look)
            else: rack(g, a, what, look)
        # skirting left and right of what is on the wall
        inner = {None: 94, 'window': 0}.get(sides.get(turn), WIDE + 14) if turn != -180 else DOOR + 14
        for y0, y1 in ((-SIDE, -inner), (inner, SIDE)): TRIM.box(g, a - 4, a, y0, y1, 0, 14, look['base'])
        side, globals()['TRIM'] = TRIM, columns
        column(c.at(0, 0, 0, 360 * (i + 0.5) / n).at(a / math.cos(math.pi / n) - 8, 0), look, wall - 22)
        globals()['TRIM'] = side
    zone()
    # cornice: a gilt frieze, and light hidden behind it that washes the vault
    TRIM.ring(c, n, [(a, wall - 22), (a - 26, wall - 22), (a - 34, wall), (a, wall)], {'*': (look['frieze'], dict(w=22 * 2, h=24, mid=1)), 'up': look['base'], 'dn': look['base']}, 0.5)
    TRIM.ring(c, n, [(a - 6, wall), (a - 20, wall), (a - 20, wall + 6), (a - 6, wall + 6)], {'*': (look['strip'], dict(w=32, h=32, mid=1)), 'up': (look['strip'], dict(w=32, h=32, polar=1))}, 0.5)
    WORLD.ring(c, n, [(a - 2, wall), (a + T + 20, wall), (a + T + 20, wall + 40), (a - 2, wall + 40)], look['base'], 0.5)
    dome(c, n, look, a - 2, wall + 40, look['high'], look['eye'], look.get('rings', 3), sky=look.get('sky', True))
    # floor: a medallion, a border, the rest
    WORLD.disc(c, a + T + 30, -48, -16, look['floor'], n)
    r = 150
    m = (look['medal'], dict(w=2 * r))
    DETAIL.disc(c, r, -16, 0, {'*': m}, 24)
    k = math.pi / n
    bands = [(a - 60, a - 28, (look['band'], dict(w=2 * (a - 44) * math.tan(k) / round((a - 44) * math.tan(k) / 16), h=32, polar=1, mid=1))),
             (a - 28, a + 40, look['base'])]
    q = 24
    for i in range(q):  # from the round medallion out to the many-sided border
        t0, t1 = 2 * math.pi * (i + .5) / q, 2 * math.pi * (i + 1.5) / q
        edge = lambda t: (a - 60) / math.cos((t + k) % (2 * k) - k)
        inside = lambda t: r / math.cos(math.pi / q)
        cuts = [t0] + [x for x in (k * (2 * j + 1) for j in range(2 * n)) if t0 + 1e-6 < x < t1 - 1e-6] + [t1]
        pts = [(edge(t) * math.cos(t), edge(t) * math.sin(t)) for t in cuts]
        pts = [(inside(t0) * math.cos(t0), inside(t0) * math.sin(t0))] + pts + [(inside(t1) * math.cos(t1), inside(t1) * math.sin(t1))]
        DETAIL.loft(c, [(x, y, -16) for x, y in pts], [(x, y, 0) for x, y in pts], look['floor'])
    for r0, r1, m in bands: DETAIL.ring(c, n, [(r0, -16), (r0, 0), (r1, 0), (r1, -16)], m, 0.5)
    light(c(0, 0, wall - 20), look['fill'], look['white'], 0.5)
    for i in range(n): light(c.at(0, 0, 0, 360 * i / n)(a * 0.62, 0, wall + 10), look['fill'] * 0.6, look['white'], 0.8)
    ent('info_null', ray(H + gate / 2, 0, 164), area=area)
    s = ray.at(H + gate + 70, 0)
    ent('info_player_deathmatch', c(-a + 110, 0, 24), angle='%d' % (yaw % 360))
    return c


def way(f, look, gate=GATE):
    """The passage between the nave and a room, or the terrace."""
    x1 = H + gate
    for s in (-1, 1): WORLD.box(f, H, x1 - 16, *sorted((s * DOOR, s * 300)), -40, 420, {'*': look['stone'], 3: ('mb_cream', dict(side=Frame()))})
    WORLD.box(f, H, x1 - 16, -DOOR, DOOR, 300, 420, ('mb_cream', dict(side=Frame())))
    WORLD.box(f, H - 60, x1 + 40, -DOOR - 40, DOOR + 40, -48, -16, 'mb_nero')
    TRIM.arch(f, H, x1, DOOR, SPRING, RISE, 300, {'*': look['stone'], 'A': ('mb_cream', dict(side=Frame()))}, 14, ('mt_gold', 14, 4))
    m = 24
    DETAIL.box(f, H + 6, x1 + 6, -DOOR, DOOR, -16, 0, 'mb_nero')
    for y in (-1, 1):  # a line of light in the floor on both sides, and lamps at the portal
        TRIM.box(f, H + 24, x1 - 24, *sorted((y * (DOOR - 6), y * DOOR)), 6, 12, {'*': (look['strip'], dict(w=32, h=32, mid=1))})
        lamp(f.at(H, y * (DOOR + 34), 176))
    light(f(H + gate / 2, 0, 250), 210, look['white'], 1.0)


def lamp(f, power=120, color=(255, 204, 140)):
    """A wall lamp: a glowing globe on a bracket of brass, f looks into the wall."""
    TRIM.turned(f.at(-14, 0, -16), [(3, 0), (8, 6), (10, 10)], 'mt_gold', 8)
    TRIM.turned(f.at(-14, 0, -6), [(6, 0), (11, 6), (12, 12), (10, 18), (5, 23)], ('lt_light', dict(w=26, h=26, mid=1)), 8)
    TRIM.turned(f.at(-14, 0, 17), [(6, 0), (4, 4), (1.5, 12)], 'mt_gold', 8)
    TRIM.box(f, -14, 0, -2, 2, -14, -8, 'mt_gold')
    light(f(-34, 0, 4), power, color, 1.6)


def pedestal(f, item, z=16, r=30, **k):
    BODY.turned(f, [(r + 6, 0), (r + 6, 6), (r, 10), (r, 12), (r + 3, 16)], {'*': 'mt_gold', 'up': 'mb_nero'}, 16)
    ent(item, f(0, 0, 28), angle='%d' % ((f.yaw + 180) % 360), **k)


LOOK = dict(  # every area has its own stone, metal, light and vault
    weapons=dict(stone=('wd_panel', dict(w=128, h=128)), niche='wd_oak', base='mb_nero', shaft='mb_white', metal='mt_gold', frieze='tr_gold', board='brd_weapons', floor='fl_parquet', band='bd_weapons',
                 medal='md_weapons', dome='cf_weapons', strip='gl_warm', white=(255, 228, 188), wall=384, high=230, eye=230, rings=4, fill=410, lamp=320),
    projectiles=dict(stone=('st_panel', dict(w=128, h=128)), niche='st_panel', base='mt_dark', shaft='mt_dark', metal='mt_silver', frieze='tr_bronze', board='brd_shots', floor='fl_steel', band='fl_steel',
                     medal='md_shots', dome='cf_shots', strip='gl_orange', white=(255, 214, 176), wall=344, high=150, eye=120, fill=310, lamp=280),
    armour=dict(stone='mb_red', niche='wl_red', base='mb_nero', shaft='mb_cream', metal='mt_gold', frieze='tr_gold', board='brd_armour', floor='fl_hub', band='bd_armour',
                medal='md_armour', dome='cf_armour', strip='gl_gold', white=(255, 218, 170), wall=344, high=160, eye=130, fill=310, lamp=280),
    supplies=dict(stone='mb_green', niche='wd_oak', base='mb_white', shaft='mb_white', metal='mt_gold', frieze='tr_gold', board='brd_supplies', floor='fl_white', band='bd_supplies',
                  medal='md_supplies', dome='cf_supplies', strip='gl_green', white=(250, 250, 226), wall=360, high=190, eye=190, fill=360, lamp=290),
    players=dict(stone='mb_lapis', niche='wl_lapis', base='mb_white', shaft='mb_white', metal='mt_silver', frieze='tr_silver', board='brd_players', floor='fl_white', band='bd_players',
                 medal='md_players', dome='cf_players', strip='gl_cool', white=(214, 228, 255), wall=344, high=170, eye=70, sky=False, fill=320, lamp=285),
    keys=dict(stone='mb_onyx', niche='wl_red', base='mt_gold', shaft='mb_onyx', metal='mt_gold', frieze='tr_gold', board='brd_keys', floor='mb_onyx', band='bd_keys',
              medal='md_keys', dome='cf_keys', strip='gl_gold', white=(255, 214, 150), wall=344, high=150, eye=70, sky=False, fill=330, lamp=280),
)


def nave():
    """The long hall: a pier, a column and something to pick up between the rooms, windows above, a barrel vault, the sun at its end."""
    f, n = Frame(), HALL
    gold, look = 'mt_gold', dict(stone='mb_cream', base='mb_nero', metal='mt_gold', wall=940)
    edges = range(-LONG, LONG + 1, BAY)
    # floor: a dark aisle with a line of light on both sides, diamonds beside it, a medallion where the middle is
    WORLD.box(f, -LONG - 60, LONG + 60, -n - 60, n + 60, -48, -16, 'mb_nero')
    for x0 in range(-LONG, LONG, 250):
        for s in (-1, 1):
            DETAIL.box(f, x0, x0 + 250, *sorted((s * 96, s * 128)), -16, 0, {'*': 'mb_nero', 'up': ('bd_hub', dict(w=62.5, h=32, mid=1))})
            DETAIL.box(f, x0, x0 + 250, *sorted((s * 128, s * (n + 8))), -16, 0, {'*': 'mb_nero', 'up': 'fl_hub'})
        if not -250 <= x0 < 250: DETAIL.box(f, x0, x0 + 250, -96, 96, -16, 0, 'mb_nero')
    DETAIL.box(f, -250, -96, -96, 96, -16, 0, 'mb_nero'); DETAIL.box(f, 96, 250, -96, 96, -16, 0, 'mb_nero')
    DETAIL.box(f, -96, 96, -96, 96, -16, 0, {'*': 'mb_nero', 'up': ('md_hub', dict(w=192))})
    for s in (-1, 1):
        g = f.at(0, 0, 0, 90 * s)  # looks at the wall of this side; its y runs along the nave
        for e in edges:  # what stands between two portals
            zone()
            y0, y1 = max(e - 85, -LONG - 60), min(e + 85, LONG + 60)
            WORLD.box(g, n, n + T, y0, y1, -40, 420, 'mb_cream')
            y0, y1 = max(y0, -LONG), min(y1, LONG)
            TRIM.box(g, n - 8, n, y0, y1, 0, 18, 'mb_nero')
            TRIM.box(g, n - 5, n, y0, y1, 18, 24, gold)
            if abs(e) < LONG: column(g.at(n - 14, e), dict(metal=gold, base='mb_nero', shaft='mb_green'), 384, 24)
            else: tree(g.at(n - 64, e - math.copysign(64, e)), look)
        for x0 in range(-LONG, LONG, BAY):
            x1, m = x0 + BAY, x0 + BAY / 2
            zone()
            # entablature with hidden light, then a wall with a window over every portal
            TRIM.box(g, n - 14, n, x0, x1, 384, 402, {'*': ('tr_gold', dict(w=75, h=18, mid=1)), 'up': gold, 'dn': gold})
            TRIM.box(g, n - 22, n, x0, x1, 402, 420, {'*': 'mb_cream', 'dn': gold})
            TRIM.box(g, n - 16, n - 8, x0, x1, 420, 426, ('gl_warm', dict(w=32, h=32, mid=1)))
            out = lambda y: y + math.copysign(12, y) if abs(y) == LONG else y
            for y0, y1 in ((out(x0), m - 90), (m + 90, out(x1))): WORLD.box(g, n, n + T, y0, y1, 420, 640, 'mb_cream')
            WORLD.box(g, n, n + T, m - 90, m + 90, 420, 446, 'mb_cream')
            WORLD.box(g, n, n + T, m - 90, m + 90, 622, 640, 'mb_cream')
            TRIM.arch(g.at(0, m, 446), n, n + T, 90, 84, 88, 176, 'mb_cream', 12, (gold, 8, 3))
            for y in (-30, 30): TRIM.box(g, n + 26, n + 32, m + y - 2, m + y + 2, 446, 614, gold)
            WORLD.box(g, n + T, n + T + 16, out(x0), out(x1), 420, 640, 'sky_museum')
            TRIM.box(g, n - 10, n, x0, x1, 626, 640, {'*': ('tr_gold', dict(w=75, h=14, mid=1)), 'up': gold, 'dn': gold})
    # the vault, and a rib over every column
    zone()
    steps, rise = 12, 230
    at = lambda r, k: (r * math.cos(math.pi * k / steps), 640 + (rise + r - n) * math.sin(math.pi * k / steps))
    for k in range(steps):
        o = [at(n, k), at(n + 60, k), at(n + 60, k + 1), at(n, k + 1)]
        l = math.dist(o[0], o[3])
        for x0 in range(-LONG, LONG, BAY):
            a, b = x0 - (12 if x0 == -LONG else 0), x0 + BAY + (12 if x0 + BAY == LONG else 0)
            SMOOTH.loft(f, [(a, y, z) for y, z in o], [(b, y, z) for y, z in o], ('cf_hub', dict(w=75, h=l, mid=1)))
        o = [at(n - 12, k), at(n, k), at(n, k + 1), at(n - 12, k + 1)]
        for e in edges: TRIM.loft(f, [(e - 9, y, z) for y, z in o], [(e + 9, y, z) for y, z in o], gold)
    for s in (-1, 1): WORLD.box(f, -LONG - 72, LONG + 72, *sorted((s * (n + T), s * (n + T + 16))), 636, 960, 'mt_dark')
    WORLD.box(f, -LONG - 72, LONG + 72, -n - 64, n + 64, 944, 960, 'mt_dark')
    # its ends: a tall window with the evening sun, and over the way to the terrace a plain wall
    zone()
    e = Frame(); e.k = n / LONG
    window(e, LONG, look, 190, 70, 400)
    w = Frame(yaw=180)
    WORLD.box(w, LONG, LONG + T, -n - 60, n + 60, 420, 944, 'mb_cream')
    for y in (-1, 1): TRIM.box(w, LONG - 14, LONG, *sorted((y * 20, y * n)), 384, 402, {'*': ('tr_gold', dict(w=75, h=18, mid=1)), 'up': gold, 'dn': gold})
    # what one may pick up stands by the columns, so that the aisle is free
    things = [('weapon_supershotgun', 'item_shells'), ('weapon_nailgun', 'item_spikes'), ('weapon_supernailgun', 'item_spikes'), ('weapon_grenadelauncher', 'item_rockets'), ('weapon_rocketlauncher', 'item_rockets'), ('weapon_lightning', 'item_cells')]
    for i, (gun, ammo) in enumerate(things):
        g = f.at((i % 3 - 1) * BAY, 0, 0, 90 if i < 3 else -90)
        pedestal(g.at(n - 84, 0), gun)
        ent(ammo, g(n - 150, 0, 8) - np.array([16, 16, 0]))
    pedestal(f.at(LONG - 90, 0), 'item_armor2')
    ent('item_health', (LONG - 190, -16, 8))
    for x0 in range(-LONG, LONG, BAY):
        light((x0 + BAY / 2, 0, 520), 430, (255, 226, 190), 0.55)
        light((x0 + BAY / 2, 0, 250), 200, (255, 226, 190), 0.9)
    ent('info_player_start', (-LONG + 130, 0, 24), angle='0')
    for x, a in ((-LONG + 130, 0), (-BAY * 1.5, 0), (-BAY / 2, 0), (BAY / 2, 180), (BAY * 1.5, 180)): ent('info_player_deathmatch', (x, 0, 24), angle=str(a))


def terrace(f):
    """Outside, over the sea: a round terrace with a parapet, and targets that float far out."""
    yaw = f.yaw
    look = LOOK['weapons'] | dict(base='fc_stone')
    x0, D, r = H + GATE, 1598, 600
    top, roof, deep = 448, 1500, -900
    shape = [(x0, -256), (1700, -906), (3000, -906), (3000, 906), (1700, 906), (x0, 256)]
    prism = lambda g, p, a, b, m: g.loft(f, [(x, y, a) for x, y in p], [(x, y, b) for x, y in p], m)
    prism(WORLD, shape, roof, roof + 16, 'sky_museum')
    prism(WORLD, shape, deep - 16, deep, 'sky_museum')
    for i, ((ax, ay), (bx, by)) in enumerate(zip(shape, shape[1:] + shape[:1])):
        l = math.dist((ax, ay), (bx, by))
        g = f.at((ax + bx) / 2, (ay + by) / 2, 0, math.degrees(math.atan2(by - ay, bx - ax)) - 90)
        if i in (0, 4):  # the front of the house
            WORLD.box(g, 0, 32, -l / 2 - 20, l / 2 + 20, -160, top, 'fc_stone')
            for a, b in ((deep, -160), (top, roof)): WORLD.box(g, 0, 32, -l / 2 - 20, l / 2 + 20, a, b, 'sky_museum')
            TRIM.box(g, -16, 0, -l / 2, l / 2, top - 26, top, {'*': 'mb_white'})
            TRIM.box(g, -10, 0, -l / 2, l / 2, top - 46, top - 26, {'*': ('tr_gold', dict(w=32, h=20, v=-(top - 46)))})
            TRIM.box(g, -6, 0, -l / 2, l / 2, 0, 20, 'mb_nero')
        elif i == 5:  # around the way in
            for a, b in ((deep, -48), (top, roof)): WORLD.box(g, -0, 32, -300, 300, a, b, 'sky_museum')
            for y0, y1 in ((-300, -DOOR), (DOOR, 300)): WORLD.box(g, 0, 32, y0, y1, -48, top, 'fc_stone')
            WORLD.box(g, 0, 32, -DOOR, DOOR, 300, top, 'fc_stone')
            TRIM.box(g, -16, 0, -260, 260, top - 26, top, 'mb_white')
            TRIM.box(g, -10, 0, -260, 260, top - 46, top - 26, {'*': ('tr_gold', dict(w=32, h=20, v=-(top - 46)))})
        else: WORLD.box(g, 0, 16, -l / 2 - 16, l / 2 + 16, deep, roof, 'sky_museum')
    c = f.at(D, 0)
    n = 32
    ROUND.disc(c, r + 30, -48, -16, {'*': 'fc_stone', 'up': 'fl_terrace'}, n)
    for a, b, ra, rb in ((-48, -170, r + 20, r - 30), (-170, -420, r - 30, r - 260), (-420, -700, r - 260, 40)): ROUND.disc(c, rb, b, a, 'rk_cliff', n, ra)
    DETAIL.box(f, x0 - 8, x0 + 140, -300, 300, -48, 0, {'*': 'fc_stone', 'up': ('fl_terrace', dict(side=c))})
    k = math.tan(math.pi / n)
    DETAIL.ring(c, n, [(330, -16), (330, 0), (r + 30, 0), (r + 30, -16)], ('fl_terrace', dict(side=c)), 0.5)
    DETAIL.ring(c, n, [(300, -16), (300, 0), (330, 0), (330, -16)], ('bd_hub', dict(w=2 * 315 * k / 2, h=30, polar=1, mid=1)), 0.5)
    # a round basin in the middle
    DETAIL.disc(c, 300, -16, 0, {'*': 'fc_stone', 'up': ('fl_terrace', dict(side=c))}, n)
    zone()
    # parapet: posts, balusters and a rail; none where the house is
    side = [i for i in range(n) if abs((360 * i / n + 180) % 360 - 180) < 126]
    BODY.ring(c, n, [(r, 0), (r + 22, 0), (r + 22, 8), (r, 8)], 'mb_white', 0.5, side)
    BODY.ring(c, n, [(r - 2, 40), (r + 24, 40), (r + 24, 50), (r - 2, 50)], 'mb_white', 0.5, side)
    CLIP.ring(c, n, [(r + 6, 50), (r + 16, 50), (r + 16, roof), (r + 6, roof)], 'clip', 0.5, side)
    for i in side:
        g = c.at(0, 0, 0, 360 * i / n)
        w = r * k
        for j in range(3): BODY.turned(g.at(r + 11, w * (-0.66 + 0.66 * j)), [(8, 8), (4, 40)], 'mb_white', 4)
        if (i + 32) % 4 == 2:
            p = c.at(0, 0, 0, 360 * (i + .5) / n).at(r / math.cos(math.pi / n) + 10, 0)
            BODY.box(p, -17, 17, -17, 17, 0, 58, 'mb_white')
            BODY.box(p, -20, 20, -20, 20, 58, 64, 'mt_gold')
            BODY.turned(p.at(0, 0, 64), [(6, 0), (13, 7), (15, 15), (13, 23), (6, 30)], ('lt_light', dict(w=32, h=32, mid=1)), 8)
            light(p(-34, 0, 78), 260, (255, 200, 130), 1.0)
    for y in (-1, 1):
        zone()
        lamp(f.at(x0, y * (DOOR + 34), 176, 180), 220)
        for t in (100, 132): tree(c.at(0, 0, 0, y * t).at(r - 70, 0), look)
    for x, y, z, s in ((2150, 0, 60, 60), (2420, 330, 190, 72), (2420, -330, 190, 72), (2700, 0, 330, 90), (2620, 620, 20, 72), (2620, -620, 20, 72)):
        zone()
        g = f.at(x, y, z)  # floating stones with a target each
        BODY.disc(g, s * 1.05, -10, 0, {'*': 'rk_cliff', 'up': 'gr_hedge'}, 12)
        for a, b, ra, rb in ((-10, -40, 1.05, .8), (-40, -90, .8, .35), (-90, -130, .35, .06)): BODY.disc(g, s * rb, b, a, 'rk_cliff', 12, s * ra)
        BODY.box(g, -4, 4, -5, 5, 0, 30, 'mt_gold')
        w = g.at(0, 0, 26 + s * .8)
        o = [(s * .8 * math.cos(math.pi * (2 * i + 1) / 20), s * .8 * math.sin(math.pi * (2 * i + 1) / 20)) for i in range(20)]
        BODY.loft(w, [(-6, a, b) for a, b in o], [(6, a, b) for a, b in o], ('tg_range', dict(w=1.6 * s, mid=1)))
        light(w(-150, 0, 40), 260, (255, 216, 170), 0.8)
    ent('info_player_deathmatch', f(x0 + 90, 0, 24), angle='%d' % (yaw % 360))
    ent('item_rockets', f(x0 + 150, 120, 8))
    ent('item_cells', f(x0 + 150, -140, 8))
    for x, y in ((0, 0), (0, 380), (0, -380), (380, 0)): light(c(x, y, 330), 335, (255, 214, 190), 0.55)


ROOMS = [('shotguns', 'weapons', ('axe', 'sg', 'ssg')), ('nailguns', 'weapons', ('ng', 'sng', 'gl')), ('rockets', 'weapons', ('rl', 'lg', 'bolt')), ('projectiles', 'projectiles', ('nails', 'grenade', 'rocket')),
         ('armour', 'armour', ('armor', 'power', 'magic')), ('supplies', 'supplies', ('health', 'backpack', 'shells')), ('ammo', 'supplies', ('nailbox', 'rocketbox', 'cells')), ('players', 'players', ('goldkeys', 'player', 'silverkeys'))]
OUT = Frame((H - LONG, 0, 0), 180)  # to the terrace


def build():
    nave()
    for i, (area, look, sides) in enumerate(ROOMS):  # four on the left from the entrance on, four on the right; its boards: left, back, right
        ray = Frame(((i % 4 - 1.5) * BAY, (HALL - H) * (1 if i < 4 else -1), 0), 90 if i < 4 else -90)
        zone()
        way(ray, LOOK[look])
        room(ray, 4, LOOK[look], dict(zip((90, 0, -90), sides)), area, GATE)
    zone()
    way(OUT, dict(stone='fc_stone', strip='gl_warm', white=(255, 224, 180)))
    terrace(OUT)
    skylight('gl_warm', 95, (255, 206, 150))
    skylight('gl_cool', 95, (150, 190, 255))
    skylight('gl_orange', 95, (255, 160, 80))
    skylight('gl_green', 95, (220, 255, 214))
    skylight('gl_gold', 95, (255, 200, 110))
    world = dict(classname='worldspawn', message='The Museum - QWNext', wad='museum.wad', mapversion=220, sky='museum', worldtype=2,
                 _sunlight=260, _sun_mangle='180 -15 0', _sunlight_color='255 176 110', _sunlight_penumbra=3, _sunlight2=70, _sunlight2_color='150 150 220',
                 _bounce=1, _bouncescale=1.1, _bouncecolorscale=0.5, _dirt=1, _dirtdepth=72, _dirtscale=0.8, _minlight=14, _minlight_color='200 200 255', _anglescale=0.6)
    out = []
    for keys, brushes in [(world, WORLD.brushes + CLIP.brushes)] + [(g.keys, g.brushes) for g in [SMOOTH, DETAIL, ROUND, PILLARS] + [z for z in ZONES if z.brushes]] + [(e, []) for e in ENTS]:
        out.append('{\n' + ''.join('"%s" "%s"\n' % (k, v) for k, v in keys.items()) + ''.join(b + '\n' for b in brushes) + '}\n')
    return ''.join(out)

# ---------------------------------------------------------------- compile, check, write

def check():
    """The contract with the client: every rack and area once, nothing in front of a board, nobody in a wall."""
    want = 'axe sg ssg ng sng gl rl lg rocket grenade nails bolt armor power magic health backpack shells nailbox rocketbox cells player goldkeys silverkeys'.split()
    assert sorted(r[0] for r in RACKS) == sorted(want), sorted(r[0] for r in RACKS)
    assert sorted(e['area'] for e in ENTS if 'area' in e) == sorted(r[0] for r in ROOMS)
    N, Dd = [np.array([p[0] for p in b]) for b in SOLIDS], [np.array([p[1] for p in b]) for b in SOLIDS]
    def hits(lo, hi, f):  # a box of f against every brush: separated if all its corners are outside one plane
        c = np.array([f(x, y, z) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])])
        near = []
        for i, (n, d) in enumerate(zip(N, Dd)):
            if (((c @ n.T) - d).min(0) > -0.01).any(): continue
            pts = np.stack(np.meshgrid(*[np.linspace(lo[k] + .1, hi[k] - .1, m) for k, m in enumerate((12, 53, 28))], indexing='ij'), -1).reshape(-1, 3)
            w = f.o + pts[:, :1] * f.x + pts[:, 1:2] * f.y + pts[:, 2:] * UP
            if ((w @ n.T - d).max(1) < 0).any(): near.append(i)
        return near
    f = OUT  # the way back from the terrace, for a player: clip counts too
    assert not hits((H + 20, -60, 1), (H + GATE + 200, 60, 70), f), 'the way out of the terrace is closed'
    for name, f, x in RACKS: assert not hits((x - 110, -248, 0), (x - 3, 248, 216), f), ('something in front of the board', name)
    for e in ENTS:
        if e['classname'].startswith(('info_player', 'weapon_', 'item_')):
            o = np.array([float(v) for v in e['origin'].split()])
            big = e['classname'].startswith('info_')
            box = ((-16, -16, -24), (16, 16, 32)) if big else ((-16, -16, 0), (16, 16, 56)) if 'weapon' in e['classname'] or 'armor' in e['classname'] else ((0, 0, 0), (32, 32, 56))
            assert not hits(*box, Frame(o)), ('in a wall', e)


def compile_map(folder, text, lumps, fast=False):
    open(os.path.join(folder, 'museum.map'), 'w').write(text)
    write_wad(os.path.join(folder, 'museum.wad'), lumps)
    unix = folder.replace('\\', '/')
    if WSL: unix = '/mnt/' + unix[0].lower() + unix[2:]
    quality = '' if fast else '-extra4'
    sh = '''set -e; w=$(mktemp -d); cd $w; cp %s/* .; chmod +x qbsp vis light; export LD_LIBRARY_PATH=$w; cp "%s"/museum.map "%s"/museum.wad .
./qbsp -nopercent -bsp2 -leaktest -subdivide 496 museum.map > qbsp.log || { tail -30 qbsp.log; exit 1; }
grep -v 'WARNING 12' qbsp.log | tail -14; grep -c 'WARNING 12' qbsp.log || true
./vis -threads %d %s museum.bsp > vis.log; tail -4 vis.log
./light -threads %d %s -lit -soft 1 museum.bsp > light.log; tail -5 light.log; grep -i warn light.log | sort | uniq -c | head || true
cp museum.bsp museum.lit "%s"/; cd /; rm -r $w''' % (ERICW, unix, unix, THREADS, '-fast' if fast else '-level 4', THREADS, quality, unix)
    script = os.path.join(folder, 'build.sh')
    open(script, 'w', newline='\n').write(sh)
    r = subprocess.run(WSL + ['bash', unix + '/build.sh'], capture_output=True, text=True, encoding="utf-8", errors='replace', env=dict(os.environ, MSYS_NO_PATHCONV='1'))
    print(r.stdout[-6000:], r.stderr[-2000:])
    if r.returncode: raise SystemExit('the map did not compile')


def tone(folder):
    """Presses the light together: nothing burns out, and no board has a hot spot. 128 is the texture as it is."""
    curve = lambda x: 150 * (1 - np.exp(-x / 130))
    bsp, lit = [os.path.join(folder, 'museum' + e) for e in ('.bsp', '.lit')]
    d = bytearray(open(bsp, 'rb').read()); at, size = struct.unpack_from('<2i', d, 4 + 8 * 8)
    d[at:at + size] = curve(np.frombuffer(bytes(d[at:at + size]), np.uint8).astype(np.float32)).round().astype(np.uint8).tobytes()
    open(bsp, 'wb').write(d)
    c = open(lit, 'rb').read(); rgb = np.frombuffer(c, np.uint8, offset=8).reshape(-1, 3).astype(np.float32); top = np.maximum(rgb.max(1, keepdims=True), 1)
    open(lit, 'wb').write(c[:8] + (rgb * curve(top) / top).round().astype(np.uint8).tobytes())


def main():
    global PAK, ERICW
    args = sys.argv[1:]
    for flag in ('--pak', '--ericw'):
        if flag in args:
            i = args.index(flag); value = args[i + 1]; del args[i:i + 2]
            if flag == '--pak': PAK = value
            else: ERICW = value
    fast = '--fast' in args
    args = [a for a in args if a != '--fast']
    if not args: raise SystemExit(__doc__)
    out, what = os.path.abspath(args[0]), args[1:] or ['textures', 'map', 'sky']
    dirs = {k: os.path.join(out, v) for k, v in dict(map='maps', textures='textures/museum', sky='env').items()}
    for d in dirs.values(): os.makedirs(d, exist_ok=True)
    t = time.time()
    cache = os.path.join(tempfile.gettempdir(), 'museum_miptex.npy')
    with Pool(THREADS) as pool:
        pal = palette(PAK)
        jobs = [pool.apply_async(make_sky_face, ((s, 1536, dirs['sky']),)) for s in ('ft', 'bk', 'up', 'dn', 'rt', 'lf')] if 'sky' in what else []
        made = pool.map_async(make_texture, [(n, dirs['textures'], pal) for n in TEX], 1) if 'textures' in what else None
        for j in jobs: j.get()
        lumps = made.get() if made else None
    if lumps: np.save(cache, np.array(lumps, object), allow_pickle=True)
    print('pictures: %.0f s' % (time.time() - t))
    if 'map' in what:
        if not lumps: lumps = [tuple(x) for x in np.load(cache, allow_pickle=True)]
        text = build()
        check()
        with tempfile.TemporaryDirectory() as tmp:
            compile_map(tmp, text, lumps, fast)
            tone(tmp)
            for f in ('museum.bsp', 'museum.lit'): os.replace(os.path.join(tmp, f), os.path.join(dirs['map'], f)) if tmp[0] == dirs['map'][0] else open(os.path.join(dirs['map'], f), 'wb').write(open(os.path.join(tmp, f), 'rb').read())
    print('all: %.0f s' % (time.time() - t))


if __name__ == '__main__': main()
