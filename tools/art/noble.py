"""The competitive walls: noble materials laid out by measure, one world per map.

    python tools/art/noble.py MATERIALS[,MORE] DEST [MAP...]

MATERIALS are the folders of Undertow's textures (stone, marble, gold, mosaic) and of the materials made since (jade, lacquer). DEST gets competitive/textures/MAP/NAME.png.
Everything is measured in units of the map (8 pixels each) and every course of stone is 16 high, so that walls that meet
carry on each other's lines. Nothing here looks at Quake's pictures: the set is a design of its own.
"""
import math, sys
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw

U = 8  # pixels to a unit
MAT = None


class Mat:
    def __init__(self, folders): self.folders, self.seen = [Path(f) for f in folders.split(",")], {}

    def __call__(self, name, scale=1.0, tone=1.0, tint=(1, 1, 1), sat=1.0, plate=False, calm=1.0):
        """plate: one slab of a picture made of 2x2, without its joints, mirrored so that it goes on for ever. calm: how much of its veins stays."""
        key = (name, scale, tone, tint, sat, plate, calm)
        if key not in self.seen:
            m = Image.open(next(f for f in (d / (name + ".png") for d in self.folders) if f.exists())).convert("RGB")
            m = m.resize((int(m.width * scale), int(m.height * scale)), Image.LANCZOS)
            a = np.asarray(m, np.float32)
            if plate:
                e = a.shape[0] // 64 + 2
                a = a[e:a.shape[0] // 2 - e, e:a.shape[1] // 2 - e]
                a = np.concatenate([a, a[:, ::-1]], 1); a = np.concatenate([a, a[::-1]], 0)
            a = a.mean((0, 1)) + (a - a.mean((0, 1))) * calm
            y = a @ np.float32([.299, .587, .114])
            self.seen[key] = np.clip((y[..., None] + (a - y[..., None]) * sat) * tone * np.float32(tint), 0, 255)
        return self.seen[key]


class Tex:
    def __init__(self, w, h): self.w, self.h, self.a = w, h, np.zeros((h * U, w * U, 3), np.float32)

    def fill(self, mat, x=0, y=0, w=None, h=None, at=(0, 0)):
        w, h = w or self.w - x, h or self.h - y
        X, Y, W, H = (int(round(v * U)) for v in (x, y, w, h))
        for axis, full in ((1, w == self.w), (0, h == self.h)):  # from edge to edge: the picture has to go on into itself, as book-matched marble
            n = (H, W)[axis]
            if full and n % mat.shape[axis]:
                half = np.take(mat, range((n + 1) // 2), axis, mode="wrap")
                mat = np.take(np.concatenate([half, np.flip(half, axis)], axis), range(n), axis)
        yy, xx = (np.arange(H) + int(at[1] * U)) % mat.shape[0], (np.arange(W) + int(at[0] * U)) % mat.shape[1]
        self.a[Y:Y + H, X:X + W] = mat[np.ix_(yy, xx)]
        return self

    def edge(self, x, y, w, h, up=True, t=.5, by=.3):  # a bevel inside the box: light from above
        X, Y, W, H, T = (int(round(v * U)) for v in (x, y, w, h, t))
        for i in range(max(T, 1)):
            k = by * (1 - i / max(T, 1)) * (1 if up else -1)
            for s, f in (((slice(Y + i, Y + i + 1), slice(X + i, X + W - i)), 1 + k), ((slice(Y + H - 1 - i, Y + H - i), slice(X + i, X + W - i)), 1 - k),
                         ((slice(Y + i, Y + H - i), slice(X + i, X + i + 1)), 1 + k * .4), ((slice(Y + i, Y + H - i), slice(X + W - 1 - i, X + W - i)), 1 - k * .4)):
                self.a[s] *= f
        return self

    def rim(self, x, y, w, h, mat, t=1.0):  # a frame standing out: a gold line with its own bevel
        for b in ((x, y, w, t), (x, y + h - t, w, t), (x, y, t, h), (x + w - t, y, t, h)): self.fill(mat, *b)
        return self.edge(x, y, w, h, True, t * .5, .35).edge(x + t, y + t, w - 2 * t, h - 2 * t, False, .5, .4)

    def line(self, y, mat, t=1.0):  # across the whole picture, so it runs on into the next one
        self.fill(mat, 0, y, self.w, t)
        Y, T = int(y * U), int(t * U)
        self.a[Y] *= 1.3; self.a[Y + T - 1] *= .6
        if Y + T < self.a.shape[0]: self.a[Y + T:Y + T + 3] *= .78
        return self

    def blocks(self, mat, y, h, wide=32, course=16, spread=.05, seed=1):  # ashlar with fine joints
        rows = max(1, round(h / course))
        for r in range(rows):
            y0 = y + r * course
            for c in range(-1, math.ceil(self.w / wide) + 1):
                x0 = c * wide + (wide / 2 if int(y0 // course) % 2 else 0)
                a, b = max(x0, 0), min(x0 + wide, self.w)
                if b <= a: continue
                n = c % max(1, round(self.w / wide))
                rng = np.random.default_rng([seed, int(y0 * 4), n])
                at = rng.integers(0, 64, 2)
                self.fill(mat * (1 + spread * rng.uniform(-1, 1)), a, y0, b - a, min(course, y + h - y0), (float(at[0]) + a - x0, float(at[1])))
                Y, H = int(y0 * U), int(min(course, y + h - y0) * U)
                for x, k in ((x0, 1.05), (x0 + wide - 1 / U * 2, .66)):
                    if 0 <= x < self.w: self.a[Y:Y + H, int(x * U):int(x * U) + 2] *= k
                self.a[Y:Y + 2, int(a * U):int(b * U)] *= 1.07; self.a[Y + H - 2:Y + H, int(a * U):int(b * U)] *= .64
        return self

    def waves(self, y, h, ground, gold, pitch=16):  # a running wave of gold over mosaic
        self.fill(ground, 0, y, self.w, h)
        S, W, H = 3, self.w * U, int(h * U)
        m = Image.new("L", (W * S, H * S)); d = ImageDraw.Draw(m)
        p, r = pitch * U * S, H * S * .30
        for c in range(-1, self.w // pitch + 1):
            cx, cy, pts = c * p + p * .55, H * S * .50, []
            for i in range(90):  # the curl, unwinding into the swell of the next one
                t = i / 89
                ang, rad = -math.pi * 2.4 + t * math.pi * 2.9, r * (.12 + .88 * t)
                pts.append((cx + rad * math.cos(ang), cy + rad * math.sin(ang) * .95))
            x0, y0 = pts[-1]
            for i in range(1, 30):
                t = i / 29
                pts.append((x0 + (cx + p - r * .98 - x0) * t, y0 + (cy + r * .1 - y0) * t + math.sin(math.pi * t) * r * .9))
            d.line(pts, fill=255, width=int(H * S * .085), joint="curve")
        k = np.asarray(m.resize((W, H), Image.LANCZOS), np.float32)[..., None] / 255
        Y = int(y * U); g = Tex(self.w, h).fill(gold).a[:H]
        shade = np.roll(k, 3, 0)
        self.a[Y:Y + H] = self.a[Y:Y + H] * (1 - .45 * shade) * (1 - k) + g * k
        return self

    def star(self, cx, cy, r, gold, points=8):
        S, n = 3, int(2 * r * U)
        m = [Image.new("L", (n * S, n * S)) for _ in range(2)]
        for i in range(points * 2):
            a0, a1 = math.pi * i / points, math.pi * (i + 1) / points
            q = lambda a, k: (n * S / 2 + math.sin(a) * n * S / 2 * k, n * S / 2 - math.cos(a) * n * S / 2 * k)
            ImageDraw.Draw(m[i % 2]).polygon([(n * S / 2, n * S / 2), q(a0, 1 if i % 2 == 0 else .38), q(a1, .38 if i % 2 == 0 else 1)], fill=255)
        X, Y = int((cx - r) * U), int((cy - r) * U)
        g = Tex(math.ceil(2 * r), math.ceil(2 * r)).fill(gold).a[:n, :n]
        for im, f in zip(m, (1.12, .62)):
            k = np.asarray(im.resize((n, n), Image.LANCZOS), np.float32)[..., None] / 255
            self.a[Y:Y + n, X:X + n] = self.a[Y:Y + n, X:X + n] * (1 - k) + g * f * k
        return self


    def path(self, cells, x, y, unit, mat, thick=None):  # a line of gold through points of a grid, with its own small bevel
        T = thick or unit
        for (ax, ay), (bx, by) in zip(cells, cells[1:]):
            self.fill(mat, x + min(ax, bx) * unit, y + min(ay, by) * unit, abs(bx - ax) * unit + T, abs(by - ay) * unit + T)
        return self

    def fret(self, y, ground, gold, pitch=16):  # the running key of Asian and Greek borders, 10 high
        self.fill(ground, 0, y, self.w, 10)
        for c in range(self.w // pitch):
            self.path([(0, 7), (0, 0), (6, 0), (6, 5), (3, 5), (3, 3)], c * pitch + 1, y + 1, 1.0, gold, 1.0).path([(0, 7), (15, 7)], c * pitch, y + 1, 1.0, gold, 1.0)
            self.path([(8, 7), (8, 0), (14, 0), (14, 5), (11, 5), (11, 3)], c * pitch + 1, y + 1, 1.0, gold, 1.0)
        return self

    def corners(self, x, y, w, h, gold, unit=.75):  # a small square spiral in each corner of a panel
        key = [(0, 9), (0, 0), (9, 0)], [(2, 6), (2, 2), (6, 2), (6, 5), (4, 5), (4, 4)]
        for fx in (0, 1):
            for fy in (0, 1):
                for k in key:
                    self.path([((w / unit - 1 - a) if fx else a, (h / unit - 1 - b) if fy else b) for a, b in k], x, y, unit, gold)
        return self


# A world is its materials; a layout is how a texture uses them.
def palace():
    k = .74  # lit by the map: paler than this burns out under its lamps
    return dict(field=MAT("mb_cream", .5, k * 1.1, (1.03, .97, .84), 1.1, True, .5), base=MAT("mb_green", 1, k * .8, (1, 1, 1), .85, True), gold=MAT("mt_gold", 1, k * 1.05), band=MAT("pl_tile", .5, k * .9, (.8, 1, .95), .85),
                deep=MAT("mb_lapis", 1, k * .95, (1, 1, 1), .85, True), floor=MAT("mb_cream", .5, k * .95, (1.02, .97, .87), 1, True, .7), dark=MAT("mb_nero", 1, k * 1.1))


def south():  # honey stone, blue mosaic, black marble underfoot
    k = .74
    return dict(palace(), field=MAT("mb_cream", .5, k * 1.08, (1.08, .93, .74), 1.15, True, .5), base=MAT("mb_lapis", 1, k * .9, (1, 1, 1), .8, True), band=MAT("pl_tile", .5, k * .85, (.62, .85, 1.25), .95),
                deep=MAT("mb_green", 1, k * .85, (1, 1, 1), .9, True), floor=MAT("mb_white", 1, k * .92, (1.03, 1, .94), 1, False, .7), dark=MAT("mb_nero", 1, k * 1.25, (1, 1, 1), 1, False, .7))


def keep():  # a castle by the water: pale grey stone, black marble, emerald, roofs of green copper
    k = .74
    return dict(palace(), field=MAT("mb_cream", .5, k * 1.12, (1.05, .97, .80), 1.15, True, .5), rose=MAT("mb_cream", .5, k * .92, (1.14, .76, .60), 1.2, True, .5), base=MAT("mb_nero", 1, k * 1.2, (1, 1, 1), 1, False, .6), band=MAT("pl_tile", .5, k * .85, (.7, 1.15, .8), .85),
                deep=MAT("mt_verd", 1, k * .95), floor=MAT("mb_cream", .5, k * .95, (1.02, .97, .86), 1, True, .7), dark=MAT("mb_green", 1, k * .85, (1, 1, 1), .9, True), red=MAT("mb_red", 1, k, (1, 1, 1), 1, True))


def jade():  # for maps with little light, so all of it is pale: jade in black lacquer, basalt underfoot, a vermilion ceiling
    return dict(palace(), field=MAT("jd_jade", 1, 1.08, (1, 1, .97), 1.1), base=MAT("jd_black", 1, 2), deep=MAT("jd_verm", 1, 1.25), floor=MAT("jd_basalt", 1, 1.9, (.96, 1, 1.04)), dark=MAT("jd_black", 1, 2), gold=MAT("mt_gold", 1, 1.1))


def pavilion():  # ivory between black lacquer, red pillars, a ceiling of jade: the rooms over the lava
    return dict(jade(), field=MAT("mb_cream", .5, .98, (1.03, .97, .86), 1, True, .5), deep=MAT("jd_jade", 1, 1, (1, 1, .97), 1.1), red=MAT("jd_verm", 1, .9))


def castle():  # walls of jade stone with a course of ivory, glazed roofs, ivory columns; its lamps are strong, so all of it is deeper
    return dict(jade(), field=MAT("jd_jade", 1, .62, (1, 1, .97), 1.1), rose=MAT("mb_cream", .5, .64, (1.03, .98, .88), .9, True, .5), red=MAT("jd_verm", 1, .85), roof=MAT("jd_jade", 1, .55, (.55, 1, .85), 1.5),
                floor=MAT("jd_basalt", 1, 1.7, (.96, 1, 1.04)), gold=MAT("mt_gold", 1, .8), deep=MAT("jd_verm", 1, .85))


def wall(w, h, P, band=True, base=True, seed=1, panel=None):
    t = Tex(w, h).blocks(P["field"], 0, h, seed=seed)
    if band: t.waves(1, 14, P["band"], P["gold"]).line(0, P["gold"]).line(15, P["gold"])
    if base: t.fill(P["base"], 0, h - 16, w, 16).line(h - 16, P["gold"])
    for x, y, pw, ph in panel or ():
        t.fill(P["band"], x, y, pw, ph).rim(x, y, pw, ph, P["gold"], 1.25)
    return t


def slab(w, h, P, mat, frame, t=1.0, inset=4, star=0):  # one plate in a border of another stone, a gold line between
    x = Tex(w, h).fill(P[frame]).edge(0, 0, w, h, True, .375, .3)
    x.fill(P[mat], inset, inset, w - 2 * inset, h - 2 * inset).rim(inset, inset, w - 2 * inset, h - 2 * inset, P["gold"], t)
    return x.star(w / 2, h / 2, star, P["gold"]) if star else x


def strip(w, h, P):  # the slim pieces: green marble between two gold lines
    t = Tex(w, h).fill(P["base"])
    if w > h: return t.line(0, P["gold"], 1.5).line(h - 2, P["gold"], 1.5)
    for x in (0, w - 1.5): t.fill(P["gold"], x, 0, 1.5, h)
    for x in (1.5, w - 1.5 - .25): t.a[:, int(x * U):int(x * U) + 2] *= .6
    return t


def floor(P, mat="floor", cross="base"):  # slabs of 64 in bands that cross
    t = Tex(64, 64).fill(P[cross]); b = 3.5
    t.fill(P[mat], b, b, 64 - 2 * b, 64 - 2 * b).rim(b, b, 64 - 2 * b, 64 - 2 * b, P["gold"], .625)
    for x in (32,): t.a[int(b * U) + 6:-int(b * U) - 6, x * U - 1:x * U + 1] *= .8; t.a[x * U - 1:x * U + 1, int(b * U) + 6:-int(b * U) - 6] *= .8
    return t


def octagons(P):  # pale plates with their corners cut by small dark ones
    t = Tex(64, 64).fill(P["floor"]); n = 64 * U; yy, xx = np.mgrid[0:n, 0:n] / U
    d = np.abs((xx + 16) % 32 - 16) + np.abs((yy + 16) % 32 - 16)
    line = (np.minimum((xx % 32), 32 - xx % 32) < .15) | (np.minimum((yy % 32), 32 - yy % 32) < .15)
    t.a[line] *= .7
    dark, gold = Tex(64, 64).fill(P["dark"]).a, Tex(64, 64).fill(P["gold"]).a
    t.a[d < 7] = gold[d < 7]; t.a[d < 6.1] = dark[d < 6.1]
    return t


def window(w, h, P):  # blue glass behind a lattice of gold, and it shines a little
    t = slab(w, h, P, "field", "gold", inset=2); g = Tex(w, h); e = 6
    X = slice(e * U, (w - e) * U); Y = slice(e * U, (h - e) * U)
    yy, xx = np.mgrid[0:h * U, 0:w * U] / U
    glow = (1 - .5 * np.hypot((xx - w / 2) / w, (yy - h / 2) / h) * 2)[..., None]
    t.a[Y, X] = (np.float32([70, 140, 190]) * glow)[Y, X]; g.a[Y, X] = (np.float32([45, 105, 150]) * glow)[Y, X]
    p = (w - 2 * e) / 4; rows = max(1, round((h - 2 * e) / p)); q = (h - 2 * e) / rows
    bars = [(e + i * p - .5, e, 1, h - 2 * e) for i in range(1, 4)] + [(e, e + i * q - .5, w - 2 * e, 1) for i in range(1, rows)]
    for b in bars:
        t.fill(P["gold"], *b).edge(*b, True, .4, .35)
        g.a[int(b[1] * U):int((b[1] + b[3]) * U), int(b[0] * U):int((b[0] + b[2]) * U)] = 0
    t.rim(e - 1, e - 1, w - 2 * e + 2, h - 2 * e + 2, P["gold"], 1.25)
    return t, g


def door(w, h, P):  # two leaves of three panels
    t = Tex(w, h).fill(P["gold"]).edge(0, 0, w, h, True, .5, .3)
    for i in range(2):
        for a, b in ((.03, .30), (.33, .67), (.70, .97)):
            x, y, pw, ph = w * i / 2 + 3, h * a, w / 2 - 6, h * (b - a)
            t.fill(P["base"], x, y, pw, ph).rim(x, y, pw, ph, P["gold"], 1).edge(x + 1, y + 1, pw - 2, ph - 2, False, .6, .4)
            if b > .6 > a: t.star(x + pw / 2, y + ph / 2, min(pw, ph) * .36, P["gold"])
    t.a[:, w * U // 2 - 3:w * U // 2 + 3] *= .35
    return t


def frieze(P, seed):  # stars in a row over the stones
    t = Tex(64, 64).blocks(P["field"], 0, 64, seed=seed).fill(P["base"], 0, 0, 64, 32).line(0, P["gold"]).line(30.5, P["gold"], 1.5)
    for x in (16, 48): t.star(x, 15.5, 11, P["gold"])
    return t


def stones(P, seed, w=64, h=64):  # with a course of rose stone in every four, where the world has one
    t = Tex(w, h).blocks(P["field"], 0, h, seed=seed)
    return t.blocks(P["rose"], 16, 16, seed=seed + 50) if "rose" in P else t


def lamp(w, h, P):  # returns also what shines
    t = slab(w, h, P, "field", "gold", inset=2)
    e = int(U * min(5, w / 4)); g = Tex(w, h); g.a[e:-e, e:-e] = (255, 205, 130)
    t.a[e:-e, e:-e] = (210, 175, 115)
    return t, g


def aerowalk(P):
    return dict(pwall3=wall(128, 256, P), pwall2=wall(128, 192, P, seed=2), techp_2=wall(128, 256, P, seed=3, panel=[(32, 80, 64, 96)]), pwall1=wall(128, 128, P, seed=4, panel=[(32, 32, 64, 64)]),
                tech10_2=wall(128, 128, P, band=False, seed=5), tech07_2=wall(128, 128, P, band=False, base=False, seed=6), tech_symb=wall(128, 128, P, seed=7).star(64, 64, 22, P["gold"]),
                tech04_5=strip(128, 16, P), tech04_7=strip(16, 128, P), tech04_3=strip(16, 128, P), twall2_6=Tex(64, 64).blocks(P["field"], 0, 64, seed=8).waves(25, 14, P["band"], P["gold"]).line(24, P["gold"]).line(39, P["gold"]),
                metal1_7=slab(64, 64, P, "deep", "gold", inset=2), sfloor4_2=floor(P), sfloor4_1=floor(P, "base", "dark"), metal2_2=Tex(64, 64).blocks(P["field"], 0, 64, seed=9), metal1_3=Tex(64, 64).fill(P["base"]),
                tlight08=lamp(32, 128, P), htek10_3=slab(64, 64, P, "deep", "gold", inset=2, star=14), tele_top=slab(64, 64, P, "dark", "gold", inset=3, star=18), ceil1_1=lamp(16, 16, P), **{"*teleport": Tex(64, 64).fill(MAT("#undertow", 512 / 512))}, unnamed_10=wall(128, 64, P, band=False, base=False, seed=10), unnamed_16=lamp(16, 16, P), unnamed_17=slab(32, 32, P, "deep", "gold", inset=1.5), twall2_3=Tex(64, 64).blocks(P["field"], 0, 64, seed=11))


def ztndm3(P):
    return dict(city5_4=stones(P, 1), city5_7=stones(P, 2).waves(1, 14, P["band"], P["gold"]).line(0, P["gold"]).line(15, P["gold"]), city5_6=frieze(P, 3), city5_8=stones(P, 4).fill(P["base"], 0, 48, 64, 16).line(48, P["gold"]),
                city2_1=slab(64, 64, P, "band", "gold", inset=2), cop1_1=slab(64, 64, P, "base", "gold", inset=1.5), city2_7=floor(P, "floor", "dark"), city4_7=octagons(P), city5_1=slab(64, 64, P, "deep", "gold", inset=2), citya1_1=slab(64, 64, P, "deep", "gold", inset=2, star=14),
                city5_3=stones(P, 5), cop3_4=slab(64, 64, P, "dark", "gold", inset=3, star=18), window02_1=window(64, 192, P), window1_3=window(64, 64, P), **{"*teleport": Tex(64, 64).fill(MAT("#undertow"))})


def e1m2(P):
    sign = lambda w, mat: slab(w, w, P, mat, "gold", inset=3, star=w * .3)
    t = dict(wbrick1_5=stones(P, 1), wswamp2_1=stones(P, 2).waves(1, 14, P["band"], P["gold"]).line(0, P["gold"]).line(15, P["gold"]), wswamp2_2=floor(P, "dark", "base"), wswamp1_2=octagons(P), wizmet1_2=slab(64, 64, P, "dark", "gold", inset=1.5), wizmet1_7=floor(P, "floor", "base"),
             wizwood1_5=slab(64, 64, P, "deep", "gold", inset=2), wizwood1_4=slab(64, 64, P, "deep", "gold", inset=2, star=14), wiz1_1=floor(P, "floor", "dark"), wiz1_4=stones(P, 3), woodflr1_4=octagons(P), door04_1=door(128, 192, P), adoor09_2=door(128, 192, P), door05_3=Tex(16, 16).fill(P["gold"]),
             wmet4_3=frieze(P, 4), altar1_3=frieze(P, 5), altar1_6=frieze(P, 6), altar1_7=frieze(P, 7), metal5_6=slab(64, 64, P, "base", "gold", inset=2), wmet4_5=slab(64, 64, P, "base", "gold", inset=1.5), wmet2_1=slab(64, 64, P, "base", "gold", inset=1.5), stone1_3=stones(P, 8), cop1_1=slab(64, 64, P, "dark", "gold", inset=1.5),
             cop3_4=sign(64, "base"), exit02_2=stones(P, 9), dem5_3=slab(64, 128, P, "base", "gold", inset=3, star=20), black=Tex(16, 16).fill(P["base"]), slipside=strip(16, 16, P), slipbotsd=strip(16, 64, P), sliplite=lamp(16, 16, P), **{"*teleport": Tex(64, 64).fill(MAT("#undertow")), "*04water1": Tex(64, 64).fill(MAT("#undertow"))})
    for f in "0123a":  # what is pressed or shot is red, and goes pale when it is done
        for n, w in (("button", 48), ("floorsw", 64), ("shoot", 48)): t[f"+{f}{n}"] = sign(w, "floor" if f == "a" else "red")
    return t


def screen(w, h, P, at=(0, 0), frame=1.75):  # a panel of jade in a frame of lacquer
    t = Tex(w, h).fill(P["base"]).edge(0, 0, w, h, True, .4, .5); f = frame
    t.fill(P["field"], f, f, w - 2 * f, h - 2 * f, at).edge(f, f, w - 2 * f, h - 2 * f, False, .75, .45)
    return t.rim(f, f, w - 2 * f, h - 2 * f, P["gold"], .5).corners(f + 1.5, f + 1.5, w - 2 * f - 3, h - 2 * f - 3, P["gold"])


def lattice(P):  # a ceiling of red lacquer behind gold bars
    t = Tex(64, 64).fill(P["deep"])
    for a in (20, 42): t.fill(P["gold"], a, 0, 1.5, 64).fill(P["gold"], 0, a, 64, 1.5)
    for a, b in ((20, 20), (42, 20), (20, 42), (42, 42)): t.fill(P["gold"], a - 2, b - 2, 5.5, 5.5).fill(P["deep"], a - .75, b - .75, 3, 3)
    for b in ((0, 0, 64, 2.5), (0, 61.5, 64, 2.5), (0, 0, 2.5, 64), (61.5, 0, 2.5, 64)): t.fill(P["base"], *b)
    return t.rim(2.5, 2.5, 59, 59, P["gold"], .75)


def basalt(P, inlay="field"):  # slabs with brass lines and a square of jade where they meet
    t = Tex(64, 64).fill(P["floor"])
    for b in ((31.7, 0, .6, 64), (0, 31.7, 64, .6), (0, 0, .3, 64), (63.7, 0, .3, 64), (0, 0, 64, .3), (0, 63.7, 64, .3)): t.fill(P["gold"], *b)
    if inlay: t.fill(P["gold"], 27.5, 27.5, 9, 9).fill(P[inlay], 28.25, 28.25, 7.5, 7.5).edge(28.25, 28.25, 7.5, 7.5, False, .4, .35)
    return t


def dm6(P):
    return dict(city2_6=screen(64, 64, P), city2_7=basalt(P), wmet4_8=basalt(P, None), city4_2=basalt(P, "deep"), city2_8=lattice(P), cop1_1=slab(64, 64, P, "base", "gold", inset=1.25).corners(4, 4, 56, 56, P["gold"]),
                metal4_4=Tex(64, 64).fill(P["field"]).fret(27, P["base"], P["gold"]).line(26, P["gold"]).line(37, P["gold"]), ground1_5=basalt(P, None), cop1_7=slab(64, 64, P, "base", "gold", inset=3, star=18), **{"*teleport": Tex(64, 64).fill(MAT("#undertow", 1, 1, (.8, 1.1, .75)))})


def dm4(P):
    panel = screen(64, 64, P)
    return dict(mmetal1_3=panel, metal1_3=panel, cop1_2=basalt(P, "deep"), metal1_6=screen(64, 64, dict(P, field=P["deep"])), metal1_4=slab(64, 64, P, "base", "gold", inset=1.25).corners(4, 4, 56, 56, P["gold"]), metal6_1=pillar(32, 64, P), metal6_2=pillar(32, 64, P),
                light3_7=lamp(32, 32, P), cop1_7=slab(64, 64, P, "red", "gold", inset=3, star=18), cop3_4=slab(64, 64, P, "base", "gold", inset=3, star=18), z_exit=slab(32, 32, P, "red", "gold", inset=2, star=9), metal5_8=slab(32, 48, P, "red", "gold", inset=2, star=9),
                **{"*teleport": Tex(64, 64).fill(MAT("#undertow", 1, 1, (.8, 1.1, .75)))})


def pillar(w, h, P):  # red lacquer, a key of gold at the foot
    t = Tex(w, h).fill(P["red"])
    return t.fret(h - 12, P["base"], P["gold"]).line(h - 13, P["gold"]).line(h - 2, P["gold"])


def column(w, h, P):  # a round shaft of ivory: in red a red player was lost against it
    t = Tex(w, h).fill(P["rose"]); x = (np.arange(w * U) + .5) / (w * U)
    t.a *= (.55 + .6 * np.sin(np.pi * x) ** .8)[None, :, None]
    return t


def twice(t):  # a pattern of 64 for a picture of 128
    x = Tex(t.w * 2, t.h * 2); x.a = np.tile(t.a, (2, 2, 1)); return x


def ashlar(w, h, P, seed=1):  # every fourth course is of ivory
    t = Tex(w, h).blocks(P["field"], 0, h, seed=seed)
    for y in range(16, h, 64): t.blocks(P["rose"], y, min(16, h - y), seed=seed + 50)
    return t


def cornice(w, h, P, seed=1):  # the key runs along the top of the wall
    return ashlar(w, h, P, seed).fret(1, P["base"], P["gold"]).line(0, P["gold"]).line(11, P["gold"])


def roof(w, h, P):  # glazed tiles in rows, each row throwing a shadow on the next
    t = Tex(w, h).fill(P["roof"]); yy, xx = np.mgrid[0:h * U, 0:w * U] / U
    t.a *= ((.5 + .62 * np.abs(np.sin(np.pi * xx / 8)) ** .7) * (.62 + .5 * ((yy % 16) / 16) ** .6))[..., None]
    for y in range(0, h, 16): t.a[y * U:y * U + 5] *= .45
    return t


def banner(w, h, P, behind=None):  # our own colors: red lacquer, a gold star, a fringe
    t = behind or Tex(w, h).fill(P["base"]); m = 16 if behind else 0
    t.fill(P["red"], m, m, w - 2 * m, h - 2 * m).rim(m + 2, m + 2, w - 2 * m - 4, h - 2 * m - 4, P["gold"], 1.25).corners(m + 5, m + 5, w - 2 * m - 10, h - 2 * m - 10, P["gold"], 1)
    return t.star(w / 2, h / 2, (min(w, h) - 2 * m) * .3, P["gold"])


def rosette(P):  # a round window of jade glass
    t = ashlar(128, 128, P, 5); n = 128 * U; yy, xx = np.mgrid[0:n, 0:n] / U - 64; d = np.hypot(xx, yy); a = np.arctan2(yy, xx)
    gold = Tex(128, 128).fill(P["gold"]).a; g = Tex(128, 128)
    t.a[d < 58] = gold[d < 58]; glass = np.float32([110, 200, 165]) * (1.05 - d / 110)[..., None]
    bars = (np.abs(d - 38) < 1) | (np.abs(np.sin(a * 6)) * d / 6 < .9) | (d < 20)
    k = (d < 54) & ~bars
    t.a[k] = glass[k]; g.a[k] = glass[k] * .6
    return t.star(64, 64, 20, P["gold"]), g


def carpet(P):
    return slab(128, 128, P, "red", "base", inset=6).corners(12, 12, 104, 104, P["gold"], 1.5).star(64, 64, 26, P["gold"])


def gate(w, h, P, seed):  # a door in the wall
    t = ashlar(w, h, P, seed); d = door(w - 32, h - 40, dict(P, base=P["red"]))
    t.fill(P["base"], 12, 36, w - 24, h - 36).rim(12, 36, w - 24, h - 36, P["gold"], 1)
    t.a[40 * U:, 16 * U:(w - 16) * U] = d.a
    return t


def pane(w, h, P, seed, *box):  # a window in the wall
    t, g = ashlar(w, h, P, seed), Tex(w, h); x, y, pw, ph = box; a, b = window(pw, ph, P); at = slice(y * U, (y + ph) * U), slice(x * U, (x + pw) * U)
    t.a[at], g.a[at] = a.a, b.a
    return t, g


def schloss(P):
    paving, hall, beams, garden = twice(basalt(P)), twice(basalt(P, "deep")), twice(screen(64, 64, P)), twice(octagons(dict(P, dark=P["field"])))
    t = {n: ashlar(128, 128, P, i) for i, n in enumerate("102 072 073 026 104".split(), 1)}
    t.update({n: paving for n in "114 115 153 089 143 113 046 090 065 110".split()}, **{n: hall for n in "142 003 086 169".split()}, **{n: garden for n in "148 148b 141".split()})
    t.update({"101": cornice(128, 128, P, 3), "163": roof(128, 128, P), "158": twice(lattice(P)), "004": beams, "001": beams, "128": beams, "117": slab(64, 64, P, "rose", "base", inset=1.5), "093": stones(dict(P, field=P["rose"]), 9), "170": slab(64, 64, P, "base", "gold", inset=1.25)})
    for n in ("103", "096"): t[n] = ashlar(128, 128, P, 12).fill(P["rose"], 0, 0, 12, 128).fill(P["rose"], 116, 0, 12, 128).edge(0, 0, 12, 128, True, .5).edge(116, 0, 12, 128, True, .5)
    for n in ("071", "088", "121", "066"): t[n] = cornice(128, 64, P, 14)
    for n, w, h in (("134", 32, 128), ("135", 32, 256), ("133", 16, 128)): t[n] = column(w, h, P)
    for n in ("154", "059", "078"): t[n] = pillar(32, 128, P)
    t.update({"094": Tex(64, 128).blocks(P["rose"], 0, 128, seed=15), "166": ashlar(128, 192, P, 16), "107": banner(128, 128, P, ashlar(128, 128, P, 17)), "138": banner(128, 128, P, ashlar(128, 128, P, 18)), "016": banner(128, 128, P), "019": banner(128, 128, P), "017": banner(64, 128, P), "040": banner(64, 96, P), "020": banner(64, 128, P),
              "069": pane(128, 256, P, 19, 16, 16, 96, 240), "157": pane(128, 256, P, 19, 16, 16, 96, 240), "125": pane(64, 256, P, 20, 8, 80, 48, 176), "164": pane(320, 112, P, 21, 136, 16, 48, 80), "155": rosette(P), "156": rosette(P), "049": carpet(P), "050": carpet(P),
              "147": gate(128, 192, P, 22), "030": gate(128, 192, P, 22), "160": gate(128, 256, P, 23), "061": gate(128, 256, P, 23), "063": slab(64, 128, P, "rose", "base", inset=3, star=20), "167": slab(64, 112, P, "red", "gold", inset=2), "168": slab(48, 48, P, "red", "gold", inset=2, star=14),
              "161": lamp(32, 32, P), "162": Tex(32, 32).fill(P["base"]), "048": strip(128, 16, P), "*teleport": Tex(64, 64).fill(MAT("#undertow", 1, 1, (.8, 1.1, .75)))})
    sunlit(t, .68, "117", "134", "135", "133")
    return t


# The gallery of the future: white ceramic, light oak, bronze, terrazzo, and light let into the joints.
GLOW = np.float32([120, 225, 240])


def gallery():
    k = .88
    return dict(field=MAT("ft_ceramic", 1, k, (1.03, .99, .93)), oak=MAT("ft_oak", 1, k * .95), base=MAT("mt_gold", 1, k * .5, (1, .92, .8), .7), gold=MAT("mt_gold", 1, k * 1.05, (1.15, .88, .72), .9), metal=MAT("ft_teal", 1, k * 1.25),
                floor=MAT("ft_terrazzo", .5, k * .62, (.74, 1.0, .98), .8), pale=MAT("ft_terrazzo", .5, k * .9, (1, .99, .95)), deep=MAT("ft_oak", 1, k * .95), dark=MAT("ft_teal", 1, k))


class Lit(Tex):  # a picture that also keeps what shines in it
    def __init__(self, w, h): super().__init__(w, h); self.g = Tex(w, h)

    def light(self, x, y, w, h, by=.75):
        X, Y, W, H = (int(round(v * U)) for v in (x, y, w, h)); m = U * 3
        yy, xx = np.mgrid[0:self.h * U, 0:self.w * U]
        d = np.hypot(np.maximum(np.maximum(X - xx, xx - (X + W - 1)), 0), np.maximum(np.maximum(Y - yy, yy - (Y + H - 1)), 0))
        halo = (np.clip(1 - d / m, 0, 1) ** 2 * .3)[..., None]
        self.a = self.a * (1 - halo) + GLOW * halo; self.g.a = np.maximum(self.g.a, GLOW * halo * .5)
        self.a[Y:Y + H, X:X + W] = GLOW; self.g.a[Y:Y + H, X:X + W] = GLOW * by
        return self

    def both(self): return self, self.g


def ceramic(w, h, P, joints=(64,), skirt=True):  # big plates, a copper line in each joint, a skirting of bronze
    t = Lit(w, h).fill(P["field"])
    for y in joints: t.line(y, P["gold"], .5)
    for x in (0, w - .25): t.a[:, int(x * U):int((x + .25) * U)] *= .72
    return t.fill(P["base"], 0, h - 10, w, 10).line(h - 10.5, P["gold"], .75) if skirt else t


def slats(w, h, P, across=False, step=8):  # boards of oak with a shadow between them
    t = Tex(w, h).fill(P["oak"]) if not across else Tex(w, h)
    if across: t.a = np.ascontiguousarray(Tex(h, w).fill(P["oak"]).a.transpose(1, 0, 2))
    rng = np.random.default_rng(3); n = (h if across else w) // step
    for i in range(n):
        at = slice(i * step * U, (i + 1) * step * U); cut = slice(i * step * U, i * step * U + 4); lip = slice(i * step * U + 4, i * step * U + 6); k = 1 + .07 * rng.uniform(-1, 1)
        if across: t.a[at] *= k; t.a[cut] *= .35; t.a[lip] *= 1.15
        else: t.a[:, at] *= k; t.a[:, cut] *= .35; t.a[:, lip] *= 1.15
    return t


def wing(t, P, mat, x, y, w, h, lean, glow=True):  # a panel that narrows to the top, light along its edge
    S = 2; m = [Image.new("L", (t.w * U * S, t.h * U * S)) for _ in range(2)]
    for im, o in zip(m, (0, .75)): ImageDraw.Draw(im).polygon([(v * U * S) for p in ((x + lean + o, y + o), (x + w - lean - o, y + o), (x + w - o * 1.2, y + h - o), (x + o * 1.2, y + h - o)) for v in p], fill=255)
    out, inn = (np.asarray(im.resize((t.w * U, t.h * U), Image.LANCZOS), np.float32)[..., None] / 255 for im in m)
    rim = np.broadcast_to(GLOW, t.a.shape) if glow else Tex(t.w, t.h).fill(P["gold"]).a
    t.a = t.a * (1 - out) + rim * out; t.a = t.a * (1 - inn) + Tex(t.w, t.h).fill(mat).a * inn
    if glow: t.g.a = np.maximum(t.g.a, GLOW * .6 * np.clip(out - inn, 0, 1))
    return t


def rail(w, h, P, glow=False):  # the slim pieces: oak between two copper lines
    t = Lit(w, h)
    if w > h:
        t.a = np.ascontiguousarray(Tex(h, w).fill(P["oak"]).a.transpose(1, 0, 2)); t.line(0, P["gold"], .75).line(h - 1, P["gold"], .75)
        return t.light(0, h / 2 - 1, w, 2).both() if glow else t
    t.fill(P["oak"])
    for x in (0, w - .75): t.fill(P["gold"], x, 0, .75, h)
    return t.light(w / 2 - 1, 0, 2, h).both() if glow else t


def console(P, seed):  # a wall of instruments: lines of light of different lengths on dark metal
    t = Lit(64, 64).fill(P["metal"]); rng = np.random.default_rng(seed)
    t.rim(0, 0, 64, 64, P["gold"], .75).fill(P["base"], 6, 6, 52, 52).edge(6, 6, 52, 52, False, .6, .45)
    for y in range(12, 54, 8):
        a = int(rng.integers(6, 30)); t.light(10, y, a, 1.5, .6)
        if a < 24: t.light(14 + a, y, int(rng.integers(6, 38 - a)), 1.5, .35)
    return t.both()


def grate(P):
    t = slab(64, 64, P, "metal", "gold", inset=1)
    for x in range(8, 56, 10): t.fill(P["base"], x, 8, 5, 48).edge(x, 8, 5, 48, False, .6, .5)
    return t


def glowing(w, h, P, *boxes):  # a lamp: panes of light in ceramic
    t = Lit(w, h).fill(P["field"]).edge(0, 0, w, h, True, .4, .25)
    for b in boxes: t.rim(b[0] - .75, b[1] - .75, b[2] + 1.5, b[3] + 1.5, P["gold"], .75).light(*b)
    return t.both()


def sunlit(t, by, *names):  # what the map lights several times more than the rest is painted darker, or it burns out to white
    for n in names: t[n].a = t[n].a * by


def dm3(P):
    terrazzo, teal = basalt(P, None), basalt(P, "oak")
    boards = ceramic(128, 128, P, ()); boards.a[:118 * U - 4, 16 * U:112 * U] = slats(96, 128, P).a[:118 * U - 4]; boards.edge(16, 0, 96, 117, False, .5, .4)
    lit = ceramic(128, 128, P, (64,)); lit.a[14 * U:26 * U] = slats(128, 16, P, True).a[:12 * U]; lit.line(13.5, P["gold"], .5).line(26, P["gold"], .5).light(0, 6, 128, 2)
    mark = ceramic(128, 128, P, ()); mark.a[:118 * U - 4, 16 * U:112 * U] = slats(96, 128, P).a[:118 * U - 4]; mark.light(60, 10, 2, 98).light(66, 10, 2, 98)
    t = dict(tech05_1=boards, tech06_1=boards, tech06_2=mark.both(), tech07_1=wing(ceramic(128, 128, P, (32, 64)), P, P["oak"], 40, 12, 48, 96, 0, False), tech07_2=wing(ceramic(128, 128, P, ()), P, P["metal"], 40, 12, 48, 96, 0, False), tech05_2=wing(ceramic(128, 128, P, ()), P, P["oak"], 16, 16, 96, 90, 14, False),
             tech03_1=wing(ceramic(128, 128, P, ()), P, P["field"] * .9, 24, 16, 80, 88, 14).both(), tech03_2=lit.both(), tech04_3=rail(16, 128, P), tech04_7=rail(16, 128, P), tech04_8=rail(16, 128, P), tech04_4=rail(16, 128, P), tech04_1=rail(128, 16, P), tech04_2=rail(128, 16, P), tech04_6=rail(128, 16, P), tech04_5=rail(128, 16, P, True),
             tech01_6=slats(64, 64, P, True), tech01_5=slats(64, 64, P, True), tech01_2=slats(64, 64, P, True), tech01_1=slats(64, 64, P, True), tech01_7=slats(64, 64, P), tech02_7=rail(32, 128, P), tech02_6=rail(32, 128, P),
             sfloor4_2=terrazzo, sfloor4_1=terrazzo, ecop1_6=teal, ecop1_4=slab(64, 64, P, "field", "gold", inset=1, t=.5), sfloor4_5=grate(P), sfloor4_8=grate(P), sfloor4_7=grate(P), plat_top1=grate(P), sfloor1_2=terrazzo, sfloor3_2=basalt(dict(P, floor=P["pale"]), None),
             ground1_6=basalt(dict(P, floor=P["pale"]), "metal"), ground1_2=basalt(dict(P, floor=P["pale"]), None), ground1_7=basalt(dict(P, floor=P["pale"]), "metal"), emetal1_3=slab(64, 64, P, "metal", "gold", inset=1), plat_stem=Tex(16, 64).fill(P["metal"]), plat_side1=rail(64, 16, P), z_exit=slab(32, 32, P, "metal", "gold", inset=2, star=9), tele_top=slab(64, 64, P, "metal", "gold", inset=3, star=18),
             sfloor4_4=glowing(64, 64, P, (5, 5, 24, 24), (35, 5, 24, 24), (5, 35, 24, 24), (35, 35, 24, 24)), tlight08=glowing(32, 128, P, (12, 8, 8, 112)), tlight07=glowing(32, 128, P, (13, 10, 6, 48), (13, 70, 6, 48)), tlight09=glowing(32, 128, P, (13, 10, 6, 48), (13, 70, 6, 48)), tlight02=glowing(64, 64, P, (6, 8, 52, 12)), tlight01=glowing(32, 32, P, (9, 9, 14, 14)), tlight03=glowing(32, 64, P, (10, 8, 12, 48)))
    sunlit(t, .5, "tech07_1", "ground1_6", "ground1_7")
    t.update({f"comp1_{i}": console(P, i) for i in range(1, 9)}, **{"*teleport": Tex(64, 64).fill(MAT("#undertow")), "*water1": Tex(64, 64).fill(MAT("#undertow"))})
    return t


MAPS = dict(dm3=(gallery, dm3), dm4=(pavilion, dm4), schloss=(castle, schloss), dm6=(jade, dm6), aerowalk=(palace, aerowalk), ztndm3=(south, ztndm3), e1m2=(keep, e1m2))


def main():
    global MAT
    MAT = Mat(sys.argv[1])
    for name in sys.argv[3:] or MAPS:
        world, layout = MAPS[name]
        out = Path(sys.argv[2]) / "competitive/textures" / name
        out.mkdir(parents=True, exist_ok=True)
        for n, t in layout(world()).items():
            for x, end in zip(t if isinstance(t, tuple) else (t,), ("", "_luma")):
                Image.fromarray(np.clip(x.a, 0, 255).astype(np.uint8)).save(out / f"{n.replace('*', '#')}{end}.png")
        print(name, len(list(out.glob("*.png"))))


if __name__ == "__main__": main()
