"""Textures that belong together, made from one wall: python family.py BASEDIR PARTS_DIR OUT_DIR [FAMILY...]

PARTS_DIR holds the raw pictures: whole walls, and ornaments alone on flat magenta. A window is not a picture of its own here:
it is the wall it stands in, at the same place and in the same colour, with the ornament laid over it. So a wall goes on
through its neighbours as long as the map lines them up (seams.py tells).
"""
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

from finish import crisp, meet
from inventory import pak_files, read_map

K = 16       # pixels for one unit of the map
PULL = 0.8   # how far the average colour goes towards the original's


def cut(cost):
    """The cheapest way from top to bottom: one column for each row"""
    c = cost.astype(np.float64).copy()
    for y in range(1, len(c)):
        up = np.pad(c[y - 1], 1, constant_values=np.inf)
        c[y] += np.minimum(np.minimum(up[:-2], up[1:-1]), up[2:])
    at = [int(c[-1].argmin())]
    for y in range(len(c) - 2, -1, -1):
        lo = max(at[-1] - 1, 0)
        at.append(lo + int(c[y, lo:at[-1] + 2].argmin()))
    return np.array(at[::-1])


def wrap(a, axis, band, feather=6):
    """Makes the picture repeat along one axis: its end is laid over its beginning, joined where the two differ least."""
    a = np.moveaxis(a, axis, 1)
    n = a.shape[1] - band
    head, tail = a[:, :band], a[:, n:]
    way = cut(((head - tail) ** 2).sum(2))
    k = np.clip((np.arange(band)[None] - way[:, None]) / feather + 0.5, 0, 1)[..., None]
    out = a[:, :n].copy()
    out[:, :band] = tail * (1 - k) + head * k
    return np.moveaxis(out, 1, axis)


def period(a, axis, slack=0.13, strip=6, small=512):
    """Where to cut so the end runs on into the beginning: (from, to) as shares of the side, before wrap()"""
    size = [small, small]
    a = np.asarray(Image.fromarray(a.astype(np.uint8)).resize(size, Image.BOX), np.float32)
    a = np.moveaxis(a, axis, 0).mean(2)
    a -= a.mean()
    far, best = round(small * slack), (np.inf, 0, small)
    for i in range(0, far):
        for j in range(small - far, small - strip * 2 + 1):
            cost = np.abs(a[i:i + strip * 2] - a[j:j + strip * 2]).mean() * (1 + 0.3 * (i + small - j) / small)
            if cost < best[0]:
                best = cost, i, j
    return best[1] / small, best[2] / small, strip * 2 / small


def repeat(im, w, h, axes=(1, 0)):
    """w x h pixels of a picture that repeat along these axes"""
    a = np.asarray(im.convert("RGB"), np.float32)
    for axis in axes:
        i, j, more = period(a, axis)
        n = a.shape[axis]
        a = np.take(a, np.arange(round(i * n), min(round((j + more) * n), n)), axis)
        a = wrap(a, axis, a.shape[axis] - round((j - i) * n), 4)
    return np.asarray(Image.fromarray(np.clip(a, 0, 255).astype(np.uint8)).resize((w, h), Image.LANCZOS), np.float32)


def even(a, radius, strength=0.8):
    """Takes out stains of light larger than radius, which show as a chessboard once the picture repeats."""
    big = np.pad(a.mean(2), radius * 2, mode="wrap")
    lo, hi = big.min(), big.max()
    im = Image.fromarray(((big - lo) / (hi - lo + 1e-6) * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(radius))
    soft = np.asarray(im, np.float32)[radius * 2:-radius * 2, radius * 2:-radius * 2] / 255 * (hi - lo) + lo
    return a * ((soft.mean() / np.maximum(soft, 1)) ** strength)[..., None]


def wall(path, side, mean, tint=False, whole=False, relief=1):
    """whole: a drawing with a fixed number of plates, kept as it is but for its edges; relief: how much deeper it is made"""
    if whole:
        a = np.asarray(Image.open(path).convert("RGB").resize((side, side), Image.LANCZOS), np.float32)
        a = meet(meet(a, 0), 1)
    else:
        a = even(repeat(Image.open(path), side, side), side // 8)
    a = np.clip(a.mean() + (a - a.mean()) * relief, a * 0.3, 255)
    if tint:
        a = a.mean(2, keepdims=True) * np.ones(3, np.float32)
    pull = 1 if tint else PULL
    return a * (1 - pull + pull * mean / a.reshape(-1, 3).mean(0))


def ornament(path, trim=True):
    """(picture, how solid) of what stands on magenta, trimmed to it"""
    a = np.asarray(Image.open(path).convert("RGB"), np.float32)
    pink = np.minimum(a[..., 0], a[..., 2]) - a[..., 1]
    solid = 1 - np.clip((pink - 40) / 80, 0, 1)
    a = a.copy()
    spill = np.clip(pink, 0, None) * (pink > 12)
    a[..., 0] -= spill
    a[..., 2] -= spill
    if not trim:
        return a, solid
    ys, xs = np.where(solid > 0.5)
    box = np.s_[ys.min():ys.max() + 1, xs.min():xs.max() + 1]
    return a[box], solid[box]


def dye(a, mean):
    """The same stone as the wall: its own light and shade, the wall's hue"""
    return a.mean(2, keepdims=True) * (mean / mean.mean() * 0.8 + 0.2 * a.reshape(-1, 3).mean(0) / a.mean()).astype(np.float32)


def lay(under, orn, x, y, w, h, mean=None):
    """Lays an ornament on x y w h (units); mean: what the whole picture should average, reached with the ornament alone"""
    pic, solid = orn
    size = (round(w * K), round(h * K))
    pic = np.asarray(Image.fromarray(np.clip(pic, 0, 255).astype(np.uint8)).resize(size, Image.LANCZOS), np.float32)
    k = np.asarray(Image.fromarray((solid * 255).astype(np.uint8)).resize(size, Image.LANCZOS), np.float32)[..., None] / 255
    out = under.copy()
    here = np.s_[round(y * K):round(y * K) + size[1], round(x * K):round(x * K) + size[0]]
    if mean is not None:
        rest = out.sum() - (out[here] * k).sum()
        pic = pic * np.clip((mean.mean() * out.size - rest) / max((pic * k).sum(), 1), 0.45, 1.3)
    # a soft shade around it, so it sits in the wall
    shade = np.zeros(out.shape[:2], np.float32)
    shade[here] = k[..., 0]
    shade = np.asarray(Image.fromarray((shade * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(K)), np.float32)[..., None] / 255
    out *= 1 - 0.45 * shade
    out[here] = out[here] * (1 - k) + pic * k
    return out


def tiled(a, w, h, x=0, y=0):
    """w x h units of a wall, from its point x y on"""
    n = a.shape[0]
    return a[np.ix_((np.arange(h * K) + round(y * K)) % n, (np.arange(w * K) + round(x * K)) % n)].copy()


def main():
    base, parts, out = map(Path, sys.argv[1:4])
    files = pak_files(base / "id1") | pak_files(base / "qw")
    pal = np.frombuffer(files["gfx/palette.lmp"][:768], np.uint8).reshape(256, 3).astype(np.float32)
    mean = {}
    for m in ("cmt1b", "phantombase", "skull", "schloss", "nova", "metron", "zeal", "chute", "pocket", "e2m1"):
        for name, w, h, px, *_ in read_map(files["maps/%s.bsp" % m]):
            if w * h:
                mean[m, name] = mean[name] = pal[np.frombuffer(px, np.uint8)].mean(0)
                if name == "026":
                    mean["026 rows"] = pal[np.frombuffer(px, np.uint8)].reshape(h, w, 3).mean(1)
    if not sys.argv[4:] or "base" in sys.argv[4:]:  # one piece serves every colour of a texture, whatever the map
        for m in files:
            if m.startswith("maps/") and m.endswith(".bsp"):
                try:
                    textures = read_map(files[m])
                except Exception:  # a map of another format has nothing for us
                    continue
                for name, w, h, px, *_ in textures:
                    if w == h and w and name.lower().startswith(tuple(BASE)):
                        mean.setdefault(name.lower(), pal[np.frombuffer(px, np.uint8)].mean(0))

    def save(name, a, sharp=True):
        (out / name).parent.mkdir(parents=True, exist_ok=True)
        Image.fromarray((crisp(a, name) if sharp else np.clip(a, 0, 255)).astype(np.uint8)).save(out / (name + ".jpg"), quality=93, subsampling=0)

    with ThreadPoolExecutor() as pool:
        for job in [pool.submit(f, parts, mean, save) for f in (schloss, nova, skull, single, tech, base_maps) if f.__name__.split("_")[0] in sys.argv[4:] or not sys.argv[4:]]:
            job.result()


# texture names that begin so: (piece, whether it is a drawing of whole plates, how deep)
BASE = {"conc_c01_": ("concreto", False, 1.6), "conc_w07_": ("concreto_lajes", False, 1.6), "conc_f02_": ("concreto_piso", False, 1.5),
        "stone_pink_c2": ("reboco", False, 1.6), "techflr5_": ("piso_placas", True, 1.5),
        "twall3sm_": ("painel_nave", True, 1.4), "techpnl_": ("painel_oitavado", True, 1.8), "techwall1_": ("fachada_tech", True, 1.2)}


def base_maps(parts, mean, save):
    for kind, (part, whole, relief) in BASE.items():
        for n in [n for n in mean if isinstance(n, str) and n.startswith(kind)]:
            save(n, wall(parts / (part + ".png"), 2048, mean[n], tint=True, whole=whole, relief=relief))
    a = meet(np.asarray(Image.open(parts / "latao.png").convert("RGB").resize((1024, 2048), Image.LANCZOS), np.float32), 1)
    save("wtbb5_2", a * (mean["wtbb5_2"] / a.reshape(-1, 3).mean(0)))


def full(a):
    return a, np.ones(a.shape[:2], np.float32)


def crop(im, x, y, w, h):
    """A piece of a picture, in shares of its sides"""
    a = np.asarray(im.convert("RGB"), np.float32)
    H, W = a.shape[:2]
    return full(a[round(y * H):round((y + h) * H), round(x * W):round((x + w) * W)])


def shine(a, name, save):
    """What is pure red shines by itself: it goes to NAME_luma, and the rest is given back"""
    k = np.clip((a[..., :1] - 3 * a[..., 1:].max(2, keepdims=True) - 30) / 40, 0, 1)
    save(name + "_luma", np.clip(a * k * 1.6, 0, 255), False)
    return a * (1 - 0.8 * k)


def pic_rail(parts):
    """The steel along the top of the furnace ledge"""
    im = Image.open(parts / "faixa_fogo.png")
    return im.crop((0, round(im.height * 0.305), im.width, round(im.height * 0.36)))


def skull(parts, mean, save):
    s, of = lambda n, a: save("skull/" + n, a), lambda n: mean["skull", n]
    w = wall(parts / "parede_92.png", 128 * K, of("92"))
    iron = wall(parts / "metal_71.png", 128 * K, of("71"))
    s("71", iron)
    s("a02", lay(tiled(iron, 256, 256), ornament(parts / "orn_skull_a02.png"), 52, 52, 152, 152, of("a02")))
    dark = {n: w * (of(n) / of("92")) for n in ("72", "77")}
    for n, a in (("92", w), *dark.items()):
        s(n, a)
    for n in ("61", "62", "64", "55", "57", "10", "a06", "49", "50", "32"):
        high = 256 if n in ("49", "50", "32") else 128
        a = lay(tiled(w, 128, high), ornament(parts / ("orn_skull_%s.png" % n), False), 0, 0, 128, high, of(n))
        s(n, shine(a, "skull/" + n, save) if n == "32" else a)
    pic, solid = ornament(parts / "orn_skull_49.png", False)
    part = np.s_[round(pic.shape[0] * 0.1):round(pic.shape[0] * 0.65), round(pic.shape[1] * 0.3):]
    s("52", lay(w, (pic[part] * 0.6, solid[part]), 128 - 49, 56, 49, 72))
    # steel teeth hanging over a dark gap, a rail below it
    tooth = full(np.asarray(Image.open(parts / "dente.png").convert("RGB"), np.float32))[0]
    x, y = np.linspace(0, 1, tooth.shape[1])[None], np.linspace(0, 0.17, tooth.shape[0])[:, None]
    tooth = tooth * 0.7, ((x > y) & (x < 1 - y)).astype(np.float32)
    rail = repeat(pic_rail(parts), 128 * K, 6 * K, (1,))
    for n, rows in (("09", (62,)), ("a08", (62, -2))):
        a = w.copy()
        a[:82 * K] = dark["72"][:82 * K]
        for top in rows:
            y = np.arange(128 * K) / K - top
            a *= (1 - 0.92 * np.clip((y - 3) / 5, 0, 1) * (y < 20))[:, None, None] if top > 0 else 1
            a = np.roll(a, -16 * K, 1)  # the teeth stand on the edge of the picture: lay them half a step aside
            for i in range(4):
                a = lay(a, tooth, 5.5 + 32 * i, max(top, 0), 21, 15)
            a = np.roll(a, 16 * K, 1)
        s(n, lay(a, full(rail), 0, 81, 128, 6))
    # the furnace ledge: level, or coming down to one side
    pic = Image.open(parts / "faixa_fogo.png")
    fire = repeat(pic.crop((0, round(pic.height * 0.305), pic.width, round(pic.height * 0.775))), 128 * K, 20 * K, (1,))
    fire *= 0.8
    across = np.arange(128 * K) / (128 * K)
    for n, down in (("41", across * 0), ("a04", np.clip(1 - across / 0.45, 0, 1)), ("a03", np.clip((across - 0.5) / 0.4, 0, 1))):
        a = w.copy()
        for x, d in enumerate((down * 20 * K).astype(int)):
            a[108 * K + d:, x] = fire[:20 * K - d, x]
        s(n, a)
        glow = np.zeros_like(a)
        low = a[108 * K:]
        glow[108 * K:] = low * np.clip((low[..., :1] - low[..., 2:] * 2.2 - 25) / 30, 0, 1)
        save("skull/" + n + "_luma", glow, False)
    a = w.copy()
    a[82 * K:] = dark["72"][82 * K:]
    s("42", lay(a, full(fire[:4 * K]), 0, 82, 128, 5))


def single(parts, mean, save):
    n = "q060820a"
    save("phantombase/" + n, wall(parts / (n + ".png"), 2048, mean["phantombase", n]))
    a = even(repeat(Image.open(parts / "parede_93.png"), 256 * K, 128 * K, (1,)), 16 * K, 0.5)
    a *= mean["cmt1b", "93"] / a.reshape(-1, 3).mean(0)
    save("cmt1b/93", a)
    save("cmt1b/a03", lay(a, ornament(parts / "orn_cmt1b_a03.png", False), 0, 0, 256, 128, mean["cmt1b", "a03"]))


def tech(parts, mean, save):
    """The consoles of the base maps: one trapezoid plate with something else screwed onto it each time"""
    base = np.asarray(Image.open(parts / "tech05_2.png").convert("RGB").resize((128 * K, 128 * K), Image.LANCZOS), np.float32)
    base = meet(meet(base, 0), 1)
    base *= mean["tech05_2"] / base.reshape(-1, 3).mean(0)
    save("tech05_2", base)
    lamp, wires, board = (Image.open(parts / (n + ".png")) for n in ("tech06_2", "tech11_1", "tech12_1"))
    on = lambda a, im, x, y, w, h, m: lay(a, crop(im, x, y, w, h), x * 128, y * 128, w * 128, h * 128, m)
    save("tech06_2", shine(on(base, lamp, 0.405, 0.015, 0.19, 0.81, None), "tech06_2", save))
    a = base
    for box in ((0.09, 0.02, 0.82, 0.125), (0.145, 0.165, 0.72, 0.325), (0.26, 0.505, 0.475, 0.205)):
        a = on(a, wires, *box, None)
    save("tech11_1", a)
    a = on(base, board, 0.06, 0.01, 0.88, 0.13, None)
    pic, solid = crop(board, 0.15, 0.225, 0.70, 0.34)
    k = np.linspace(0, 0.215, len(pic))[:, None]
    x = np.linspace(0, 1, pic.shape[1])[None]
    a = lay(a, (pic, ((x > k) & (x < 1 - k)).astype(np.float32)), 0.15 * 128, 0.225 * 128, 0.70 * 128, 0.34 * 128)
    save("tech12_1", on(a, board, 0.36, 0.63, 0.28, 0.215, None))


def nova(parts, mean, save):
    for kind, part in (("techwall2_", "painel_tech"), ("techflr2_", "piso_tech"), ("techtrim3_", "faixas_tech")):
        for n in [n for n in mean if isinstance(n, str) and n.startswith(kind)]:
            save(n, wall(parts / (part + ".png"), 2048, mean[n], tint=True))

def schloss(parts, mean, save):
    s = lambda n, a: save("schloss/" + n, a)
    # one plain stone: bare, rusty at its foot, cracked; and the rough cast beside it
    stone = wall(parts / "pedra_065.png", 128 * K, mean["065"], tint=True, relief=1.5)
    s("065", stone)
    rows, rng = mean["026 rows"], np.random.default_rng(26)
    wave = sum(np.sin(np.arange(128 * K) / (128 * K) * 2 * np.pi * f + rng.uniform(0, 6.3)) * 5 / f ** 0.6 for f in (1, 2, 3, 5, 8, 13, 21))
    at = np.arange(128 * K)[:, None] / K + wave[None] + (stone.mean(2) / stone.mean() - 1) * 45 + rng.normal(0, 3, stone.shape[:2])
    rust = np.clip((at - 100) / 16, 0, 1)[..., None]
    foot = rows[112:].mean(0)
    s("026", stone * (1 - rust) + stone / stone.mean() * foot * rust)
    crack = Image.open(parts / "rachas.png").convert("L").filter(ImageFilter.GaussianBlur(1.5)).resize((128 * K, 128 * K), Image.LANCZOS)
    s("128", stone * (mean["128"].mean() / stone.mean()) * (-0.6 + 1.6 * np.clip(np.asarray(crack, np.float32)[..., None] / 255, 0.5, 1)))
    s("046", wall(parts / "pedra_046.png", 128 * K, mean["046"], tint=True, relief=1.5))
    w = {n: wall(parts / ("parede_%s.png" % n), 128 * K, mean[n]) for n in ("072", "073", "102")}
    for n, a in w.items():
        s(n, a)
    for n, y in (("104", 0), ("160", 96)):
        a = tiled(w["102"], 128, 256 if y else 128, 0, y)
        s(n, lay(a, ornament(parts / ("orn_schloss_%s.png" % n), False), 0, 0, 128, len(a) // K, mean[n]))
    s("061", lay(tiled(w["072"], 128, 256, 16, 32), ornament(parts / "orn_schloss_061.png", False), 0, 0, 128, 256, mean["061"]))
    window, rose = ornament(parts / "orn_janela.png"), ornament(parts / "orn_rosacea.png")
    for n, on in (("069", "072"), ("157", "073")):
        s(n, lay(tiled(w[on], 128, 256), window, 4, 5, 120, 250, mean[n]))
    for n, on in (("155", "072"), ("156", "073")):
        s(n, lay(tiled(w[on], 128, 128), rose, 5, 5, 118, 118, mean[n]))
    grate, solid = ornament(parts / "orn_grade.png")
    grate = dye(grate, mean["102"]), solid
    s("164", lay(tiled(w["102"], 320, 112), grate, 126, 10, 68, 88, mean["164"]))
    pic = Image.open(parts / "orn_cornija.png")
    band = repeat(pic.crop((0, 0, pic.width, round(pic.height * 0.555))), 128 * K, 50 * K, (1,))
    for n, on, high, tall, off in (("101", "102", 128, 50, 0), ("071", "072", 64, 26, 112)):
        a = tiled(w[on], 128, high, 0, off)
        s(n, lay(a, (dye(band, mean[on]), np.ones(band.shape[:2], np.float32)), 0, 0, 128, tall, mean[n]))
    a, pic = w["102"].copy(), np.asarray(Image.open(parts / "cantos.png").convert("RGB"), np.float32)
    n = round(pic.shape[1] * 0.148)
    for x, side in ((0, pic[:, :n]), (109, pic[:, -n:])):  # the pale corner stones
        a = lay(a, (dye(side, mean["102"]), np.ones(side.shape[:2], np.float32)), x, 0, 19, 128, mean["102"] * 1.12)
    s("103", a)
    pic, _ = ornament(parts / "orn_faixa.png")
    a = repeat(Image.fromarray(np.clip(pic, 0, 255).astype(np.uint8)), 32 * K, 128 * K, (0,))
    s("154", a * (1 - PULL + PULL * mean["154"] / a.reshape(-1, 3).mean(0)))


if __name__ == "__main__":
    t = np.random.default_rng(1).random((40, 60, 3), np.float32) * 255
    r = wrap(t, 1, 12)
    assert r.shape == (40, 48, 3) and np.allclose(r[:, 0], t[:, 48], atol=130)
    x = np.tile(np.random.default_rng(2).random((512, 100, 1)) * 255, (1, 6, 3))[:, 20:570]
    i, j, _ = period(x, 1)
    assert abs((j - i) * 550 / 100 - round((j - i) * 550 / 100)) < 0.05
    assert (cut(np.eye(5) * -1 + 1) == np.arange(5)).all()
    main()
