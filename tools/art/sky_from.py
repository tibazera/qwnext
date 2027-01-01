"""A sky of six pictures from one painted panorama, all the way round.

usage: python sky_from.py PANORAMA NAME OUT_DIR [SIZE] [HORIZON]
Writes OUT_DIR/NAME_{ft,bk,up,dn,rt,lf}.jpg for r_skyname (put them in qwnext/env). HORIZON: where it is in the picture, from the
top (0.5). The ends are blended into each other, and straight up and straight down fade to one colour, where a panorama always pinches.
"""
import sys
from pathlib import Path
import cv2
import numpy as np


def closed(p, share=0.08):
    """The panorama without its last strip, which is laid over the start: what leaves on the right comes in on the left."""
    w = p.shape[1]
    n = int(w * share)
    k = np.linspace(0, 1, n, dtype=np.float32)[None, :, None]
    out = p[:, :w - n].copy()
    out[:, :n] = p[:, w - n:] * (1 - k) + p[:, :n] * k
    return out


def face(p, side, size, horizon):
    v, u = (np.mgrid[0:size, 0:size].astype(np.float32) + 0.5) / size * 2 - 1
    o = np.ones_like(u)
    x, y, z = dict(ft=(o, -v, -u), bk=(-o, -v, u), up=(u, o, v), dn=(u, -o, -v), rt=(u, -v, o), lf=(-u, -v, -o))[side]  # as Vulkan samples a cube; y is up
    h, w = p.shape[:2]
    lat = np.arcsin(y / np.sqrt(x * x + y * y + z * z)) / (np.pi / 2)  # 1 straight up
    px = (np.arctan2(-x, z) / (2 * np.pi) % 1) * w
    py = np.where(lat > 0, horizon * (1 - lat), horizon + (1 - horizon) * -lat) * (h - 1)
    wide = np.concatenate([p[:, -2:], p, p[:, :2]], 1)
    c = cv2.remap(wide, (px + 1.5).astype(np.float32), py.astype(np.float32), cv2.INTER_CUBIC, borderMode=cv2.BORDER_REPLICATE)
    for end, rows in ((1, p[:h // 20]), (-1, p[-h // 20:])):
        k = np.clip((lat * end - 0.62) / 0.3, 0, 1)[..., None]
        k = k * k * (3 - 2 * k)
        c = c * (1 - k) + rows.reshape(-1, 3).mean(0) * k
    return c


def main():
    p = closed(cv2.imread(sys.argv[1]).astype(np.float32))
    name, out = sys.argv[2], Path(sys.argv[3])
    size = int(sys.argv[4]) if len(sys.argv) > 4 else 1024
    horizon = float(sys.argv[5]) if len(sys.argv) > 5 else 0.5
    out.mkdir(parents=True, exist_ok=True)
    grain = np.random.default_rng(5)
    f = {s: face(p, s, size, horizon) for s in ("ft", "bk", "up", "dn", "rt", "lf")}
    assert np.abs(f["ft"][:, 0] - f["rt"][:, -1]).mean() < 6 and np.abs(f["rt"][0] - f["up"][-1]).mean() < 6, "the faces do not meet"
    for s, c in f.items():
        cv2.imwrite(str(out / f"{name}_{s}.jpg"), np.clip(c + grain.random(c.shape) - 0.5, 0, 255).astype(np.uint8), [cv2.IMWRITE_JPEG_QUALITY, 92])


if __name__ == "__main__":
    main()
