"""Flat colour guides of model skins, for painting new ones on the same layout.

usage: python skin_guide.py ID1_DIR OUT_DIR MODEL[:SKIN] [MODEL...]      a model of the game (armor:2 is its third skin)
       python skin_guide.py ID1_DIR OUT_DIR ranger=FILE.mdl              a model in a file
       python skin_guide.py ID1_DIR OUT_DIR tex/NAME                     a picture of the ammo and health boxes
Writes OUT_DIR/NAME_N.png, 1536x1024 (1024x1024 for a square skin): areas of plain colour, no detail, on black. The
parts in the team colours are grey (shirt light, trousers dark) and the glowing ones are kept as they are.
The guide is for working only: it must not go into the packages.
"""
import struct, sys
from pathlib import Path
import cv2
import numpy as np
from inventory import pak_files, read_map


def read_mdl(d):
    """(skins [h, w], texture coordinates [n, 3] with the seam flag, triangles [t, 4] with the front flag first)"""
    h = struct.unpack_from("<4si3f3ff3f8i", d)
    count, w, hgt, nv, nt = h[12:17]
    at, skins = 84, []
    for _ in range(count):
        group, = struct.unpack_from("<i", d, at)
        at += 4
        n = 1
        if group:
            n, = struct.unpack_from("<i", d, at)
            at += 4 + 4 * n
        skins.append(np.frombuffer(d, np.uint8, w * hgt, at).reshape(hgt, w))
        at += n * w * hgt
    st = np.frombuffer(d, "<i4", nv * 3, at).reshape(-1, 3)
    tri = np.frombuffer(d, "<i4", nt * 4, at + nv * 12).reshape(-1, 4)
    return skins, st, tri


def used(st, tri, w, h, scale):
    """The part of the skin that the triangles show."""
    m = np.zeros((h * scale, w * scale), np.uint8)
    for front, *v in tri:
        p = st[v][:, 1:].astype(float)
        if not front:
            p[:, 0] += (st[v][:, 0] != 0) * (w / 2)
        cv2.fillConvexPoly(m, np.round((p + .5) * scale).astype(np.int32), 255)
    return m


def place(w, h):
    """Canvas and the box of the skin on it: (W, H, x, y, width, height)."""
    W, H = (1024, 1024) if w / h < 1.2 else (1536, 1024)
    k = min(W / w, H / h)
    bw, bh = round(w * k), round(h * k)
    return W, H, (W - bw) // 2, (H - bh) // 2, bw, bh


def boxes(files):
    """{name: pixels} of every picture in the boxes, the frames that no face asks for too."""
    return {n: np.frombuffer(px, np.uint8).reshape(h, w) for k in files if k.startswith("maps/b_")
            for n, w, h, px, _, _ in read_map(files[k]) if w}


def load(files, arg):
    """(key of the file names, skin, the part that shows at n times its size)"""
    if arg.startswith("tex/"):
        skin = boxes(files)[arg[4:]]
        return arg[4:], skin, lambda k: np.full((skin.shape[0] * k, skin.shape[1] * k), 255, np.uint8)
    name, _, file = arg.partition("=")
    name, _, n = name.partition(":")
    skins, st, tri = read_mdl(Path(file).read_bytes() if file else files["progs/%s.mdl" % name])
    skin = skins[int(n or 0)]
    return "%s_%s" % (name, n or 0), skin, lambda k: used(st, tri, skin.shape[1], skin.shape[0], k)


def nearest(img, known):
    """Every pixel outside `known` takes the colour of the nearest one inside."""
    _, label = cv2.distanceTransformWithLabels((~known).astype(np.uint8), cv2.DIST_L2, 5, labelType=cv2.DIST_LABEL_PIXEL)
    ys, xs = np.where(known)
    at = np.zeros(label.max() + 1, int)
    at[label[ys, xs]] = np.arange(len(ys))
    k = at[label]
    return img[ys[k], xs[k]]


def colours(skin, pal, team):
    """The skin in RGB, its blue background gone, the team colours grey."""
    rgb = pal[skin].copy()
    paper = (rgb[..., 2] > 150) & (rgb[..., 0] < 40) & (rgb[..., 1] < 40)
    if paper.any():
        rgb = nearest(rgb, ~paper)
    if team:
        for row, gain in ((1, 15), (6, 9)):
            k = skin >> 4 == row
            rgb[k] = ((skin[k] & 15) * gain)[:, None]
    return rgb


def guide(skin, shown, pal, team, light=True):
    h, w = skin.shape
    W, H, x, y, bw, bh = place(w, h)
    flat = cv2.medianBlur(cv2.resize(colours(skin, pal, team), None, fx=4, fy=4, interpolation=cv2.INTER_CUBIC), 9 if w > 40 else 5)
    flat = cv2.pyrMeanShiftFiltering(flat, 7, 26)
    flat = cv2.resize(flat, (bw, bh), interpolation=cv2.INTER_CUBIC)
    mask = cv2.dilate(cv2.resize(shown(4), (bw, bh)), np.ones((15, 15)))
    flat[mask < 128] = 0
    if light:  # the dark ones cannot be read: lighter to paint over, skin_fit.py puts the brightness back
        gain = np.clip(80 / max(1, flat[mask > 127].mean()), 1, 2.2)
        flat = 255 * (1 - (1 - flat / 255.0) ** gain)
    out = np.zeros((H, W, 3), np.uint8)
    out[y:y + bh, x:x + bw] = flat
    return out


def main():
    files, out = pak_files(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    pal = np.frombuffer(files["gfx/palette.lmp"], np.uint8).reshape(256, 3)
    for a in sys.argv[3:]:
        key, skin, shown = load(files, a)
        cv2.imwrite(str(out / (key + ".png")), guide(skin, shown, pal, key.startswith(("player", "ranger")))[..., ::-1])


if __name__ == "__main__":
    main()
