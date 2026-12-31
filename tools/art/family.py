"""Textures that belong together, made from one wall: python family.py BASEDIR PARTS_DIR OUT_DIR

PARTS_DIR holds the raw pictures: whole walls, and ornaments alone on flat magenta. A window is not a picture of its own here:
it is the wall it stands in, at the same place and in the same colour, with the ornament laid over it. So a wall goes on
through its neighbours as long as the map lines them up (seams.py tells).
"""
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

from finish import crisp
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


def wall(path, side, mean, tint=False):
    a = even(repeat(Image.open(path), side, side), side // 8)
    if tint:
        a = a.mean(2, keepdims=True) * np.ones(3, np.float32)
    pull = 1 if tint else PULL
    return a * (1 - pull + pull * mean / a.reshape(-1, 3).mean(0))


def ornament(path):
    """(picture, how solid) of what stands on magenta, trimmed to it"""
    a = np.asarray(Image.open(path).convert("RGB"), np.float32)
    pink = np.minimum(a[..., 0], a[..., 2]) - a[..., 1]
    solid = 1 - np.clip((pink - 40) / 80, 0, 1)
    a = a.copy()
    spill = np.clip(pink, 0, None) * (pink > 12)
    a[..., 0] -= spill
    a[..., 2] -= spill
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
    for m in ("schloss", "nova", "metron", "zeal", "chute", "pocket"):
        for name, w, h, px, *_ in read_map(files["maps/%s.bsp" % m]):
            if w * h:
                mean[name] = pal[np.frombuffer(px, np.uint8)].mean(0)

    def save(name, a):
        (out / name).parent.mkdir(parents=True, exist_ok=True)
        Image.fromarray(crisp(a, name).astype(np.uint8)).save(out / (name + ".jpg"), quality=93, subsampling=0)

    with ThreadPoolExecutor() as pool:
        for job in [pool.submit(f, parts, mean, save) for f in (schloss, nova)]:
            job.result()


def nova(parts, mean, save):
    for kind, part in (("techwall2_", "painel_tech"), ("techflr2_", "piso_tech"), ("techtrim3_", "faixas_tech")):
        for n in [n for n in mean if n.startswith(kind)]:
            save(n, wall(parts / (part + ".png"), 2048, mean[n], tint=True))

def schloss(parts, mean, save):
    s = lambda n, a: save("schloss/" + n, a)
    w = {n: wall(parts / ("parede_%s.png" % n), 128 * K, mean[n]) for n in ("072", "073", "102")}
    for n, a in w.items():
        s(n, a)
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
