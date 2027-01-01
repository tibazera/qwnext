"""A charset of 16x16 letters redrawn at twice the size: sharp edges, a soft light from above and an even dark outline.

usage: python charset_hd.py IN.png OUT.png
Letters are traced from their own coverage, so every shape and place stays; the small pictures among them are only enlarged.
"""
import sys
import cv2
import numpy as np


def step(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def letter(c, z):
    """One cell, premultiplied 0..1 floats in BGRA."""
    a = c[..., 3]
    full = c[..., :3].max(-1)
    top = full.max()
    if top < 0.3: return None
    f = np.clip(full / top, 0, 1)
    n = c.shape[0]
    big = lambda m: cv2.resize(m, (n * z, n * z), interpolation=cv2.INTER_CUBIC)
    face = step(0.24, 0.56, cv2.GaussianBlur(big(f), (0, 0), 0.35 * z))
    solid = f > 0.9
    if not solid.any(): return None
    rows = np.array([c[y][solid[y], :3].mean(0) if solid[y].any() else [np.nan] * 3 for y in range(n)])
    ok = ~np.isnan(rows[:, 0])
    rows = np.stack([np.interp(np.arange(n), np.flatnonzero(ok), rows[ok, i]) for i in range(3)], 1).astype(np.float32)
    tint = cv2.resize(rows[:, None], (1, n * z), interpolation=cv2.INTER_LINEAR).reshape(-1, 1, 3)
    low, high = np.flatnonzero(ok)[[-1, 0]] * z
    light = np.interp(np.arange(n * z), [high, low + z], [1.0, 0.90])[:, None, None]
    edge = np.clip(face - np.roll(face, z // 2, 0) * 1.0, 0, 1)[..., None]  # the upper rim catches light
    col = np.clip(tint * light + edge * 0.25, 0, 1)
    ring = cv2.dilate(face, cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (2 * z + 1, 2 * z + 1)))
    drop = np.roll(ring, (z // 2, z // 2), (0, 1))
    drop[:z // 2] = 0; drop[:, :z // 2] = 0
    dark = np.maximum(ring * 0.85, cv2.GaussianBlur(drop, (0, 0), 0.4 * z) * 0.75)
    alpha = face + dark * (1 - face)
    return np.dstack([col * face[..., None], alpha])


def remake(src, z=2):
    p = src.astype(np.float32) / 255
    p[..., :3] *= p[..., 3:]
    n = p.shape[0] // 16
    out = np.zeros((p.shape[0] * z, p.shape[1] * z, 4), np.float32)
    for i in range(256):
        y, x = i // 16 * n, i % 16 * n
        c = p[y:y + n, x:x + n]
        words = (32 < i % 128 < 127) or 18 <= i % 128 <= 27  # letters, signs and the coloured digits
        g = letter(c, z) if words and c[..., 3].any() else None
        if g is None: g = np.clip(cv2.resize(c, (n * z, n * z), interpolation=cv2.INTER_CUBIC), 0, 1)
        out[y * z:(y + n) * z, x * z:(x + n) * z] = g
    a = np.maximum(out[..., 3:], 1e-4)
    out[..., :3] = np.clip(out[..., :3] / a, 0, 1)
    return (out * 255 + 0.5).astype(np.uint8)


if __name__ == "__main__":
    src = cv2.imread(sys.argv[1], cv2.IMREAD_UNCHANGED)
    assert src.shape[2] == 4 and src.shape[0] == src.shape[1] and src.shape[0] % 16 == 0, "a square picture of 16x16 letters with transparency"
    new = remake(src)
    back = cv2.resize(new, src.shape[:2], interpolation=cv2.INTER_AREA).astype(int)[..., 3]
    print("covered as before: %.1f%%" % (100 * ((back > 127) | (src[..., 3] < 128)).mean()))
    cv2.imwrite(sys.argv[2], new)
