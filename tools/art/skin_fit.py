"""Fits painted skins (made over the guides of skin_guide.py) back on the layout of their models.

usage: python skin_fit.py ID1_DIR GUIDE_DIR PAINTED_DIR OUT_DIR WHAT [...]      WHAT as in skin_guide.py
       WHAT@OTHER: the same layout in other colours (armor:1@armor:0), made from the painted picture of OTHER
Writes OUT_DIR/NAME_N.png, some 1536 wide, with NAME_N_luma.png for what glows and, of the
player, the grey layers _shirt and _pants that take the team colours. Prints how much of the layout matches: under 97 the
picture moved something and has to be painted again.
"""
import sys
from pathlib import Path
import cv2
import numpy as np
from inventory import pak_files
from skin_guide import colours, load, nearest, place


def grey(p):
    return cv2.GaussianBlur(cv2.cvtColor(p, cv2.COLOR_BGR2GRAY), (0, 0), 3).astype(np.float32) / 255


def whole(mask):
    """Without specks and pinholes: the old skins have single pixels of any colour."""
    mask = mask.astype(np.uint8)
    for side in (1, 0):
        n, label, stats, _ = cv2.connectedComponentsWithStats((mask == side).astype(np.uint8), connectivity=4)
        for i in range(1, n):
            if stats[i, cv2.CC_STAT_AREA] < 40:
                mask[label == i] = 1 - side
    return mask


def soft(mask, size):
    m = cv2.resize(mask.astype(np.float32), size, interpolation=cv2.INTER_CUBIC)
    return np.clip((cv2.GaussianBlur(m, (0, 0), 2.5) - .5) * 4 + .5, 0, 1)[..., None]


def fit(guide, painted):
    """The painted picture moved over the guide: first all of it, then the small drift that is left, in wide steps: what is straight stays straight."""
    H, W = guide.shape[:2]
    p = cv2.resize(painted, (W, H), interpolation=cv2.INTER_AREA)
    a, b = grey(guide), grey(p)
    m = np.eye(2, 3, dtype=np.float32)
    try:
        _, m = cv2.findTransformECC(a, b, m, cv2.MOTION_AFFINE, (cv2.TERM_CRITERIA_EPS | cv2.TERM_CRITERIA_COUNT, 200, 1e-6), None, 5)
    except cv2.error:
        pass
    K = painted.shape[1] / W
    X, Y = np.meshgrid(np.arange(W, dtype=np.float32), np.arange(H, dtype=np.float32))
    mx, my = m[0, 0] * X + m[0, 1] * Y + m[0, 2], m[1, 0] * X + m[1, 1] * Y + m[1, 2]
    q = cv2.remap(p, mx, my, cv2.INTER_LINEAR)
    flow = cv2.DISOpticalFlow_create(cv2.DISOPTICAL_FLOW_PRESET_MEDIUM).calc((grey(guide) * 255).astype(np.uint8), (grey(q) * 255).astype(np.uint8), None)
    flow = cv2.GaussianBlur(np.clip(flow, -8, 8), (0, 0), 60)
    fx, fy = X + flow[..., 0], Y + flow[..., 1]
    mx, my = m[0, 0] * fx + m[0, 1] * fy + m[0, 2], m[1, 0] * fx + m[1, 1] * fy + m[1, 2]
    size = (W * 2, H * 2)
    mx, my = (cv2.resize(v, size, interpolation=cv2.INTER_LINEAR) * K for v in (mx, my))
    return cv2.remap(painted, mx, my, cv2.INTER_CUBIC, borderMode=cv2.BORDER_REPLICATE)


def sheet(files, arg, guides, src, pal, team):
    """The painted picture on the layout, as bright as the original: (key, skin, part that shows, picture, match)."""
    key, skin, shown = load(files, arg)
    h, w = skin.shape
    k = min(32, -(-1536 // max(w, h))) if not arg.startswith("tex/") else 16
    W, H, x, y, bw, bh = place(w, h)
    guide, painted = cv2.imread(str(guides / (key + ".png"))), cv2.imread(str(src / (key + ".png")))
    if painted is None:
        return None
    img = fit(guide, painted)[y * 2:(y + bh) * 2, x * 2:(x + bw) * 2]
    size = (w * k, h * k)
    img = cv2.resize(img, size, interpolation=cv2.INTER_AREA if img.shape[1] > size[0] else cv2.INTER_CUBIC)
    part = shown(k) > 0
    lit = part if arg.startswith("tex/") else img.max(2) > 9
    dark = cv2.connectedComponents((~lit | ~part).astype(np.uint8), connectivity=4)[1]  # a dark slot inside a piece is a part of it
    lit |= part & ~np.isin(dark, np.unique(dark[~part]))
    img = nearest(img, cv2.erode((lit & part).astype(np.uint8), np.ones((5, 5)), borderValue=1) > 0).astype(np.float32)
    was = cv2.resize(colours(skin, pal, team)[..., ::-1], size, interpolation=cv2.INTER_NEAREST)
    img *= np.clip(1.15 * was[part].mean() / max(1, img[part].mean()), .5, 1.6)
    return key, skin, part, np.clip(img, 0, 255), 100 * (lit & part).sum() / part.sum()


def main():
    files, guides, src, out = pak_files(sys.argv[1]), *map(Path, sys.argv[2:5])
    out.mkdir(parents=True, exist_ok=True)
    pal = np.frombuffer(files["gfx/palette.lmp"], np.uint8).reshape(256, 3)
    for a in sys.argv[5:]:
        a, _, other = a.partition("@")
        team = a.startswith(("player", "ranger"))
        got = sheet(files, other or a, guides, src, pal, team)
        if not got:
            print(a, "missing")
            continue
        key, skin, part, img, match = got
        if other:
            old, (key, skin, _) = skin, load(files, a)
            size = img.shape[1::-1]
            one, two = (cv2.GaussianBlur(cv2.resize(colours(s, pal, team)[..., ::-1].astype(np.float32), size, interpolation=cv2.INTER_CUBIC), (0, 0), size[0] / skin.shape[1] * .7) for s in (old, skin))
            grey_img = img.mean(2, keepdims=True)
            same = np.abs(one - two).max(2, keepdims=True)
            m = np.clip((same - 8) / 24, 0, 1)
            dye = two / np.maximum(8, two.mean(2, keepdims=True)) * grey_img * np.clip(two.mean(2, keepdims=True) / np.maximum(8, one.mean(2, keepdims=True)), .3, 3)
            img = np.clip(img * (1 - m) + dye * m, 0, 255)
            img = nearest(img, cv2.erode(part.astype(np.uint8), np.ones((9, 9)), borderValue=1) > 0)
        size, layers = img.shape[1::-1], {}
        if team:
            for row, layer, top in ((1, "_shirt", 250), (6, "_pants", 200)):
                m = soft(whole(skin >> 4 == row), size)
                g = img.mean(2, keepdims=True)
                low, high = np.percentile(g[(m > .9) & part[..., None]], (3, 98))  # the whole range of the team colour: scratches and edges show
                g = np.clip((g - low) / max(1, high - low), 0, 1) ** .8 * (top - 30) + 30
                layers[layer] = g.repeat(3, 2) * m
                img = img * (1 - m)
        glow = (skin >= 224) & (skin != 255)
        if glow.any() and not team:
            m = soft(glow, size)
            if (m[..., 0] * part).sum() > 40:
                layers["_luma"] = img * m
                img = img * (1 - m)
        for end, p in {"": img, **layers}.items():
            cv2.imwrite(str(out / (key + end + ".png")), np.clip(p, 0, 255).astype(np.uint8))
        print(key, "layout %.1f%%" % match, *layers)


if __name__ == "__main__":
    main()
