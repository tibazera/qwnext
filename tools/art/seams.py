"""Where our textures do not meet as Quake's own do.

usage: python seams.py BASEDIR OUT.txt MAP [MAP...]   (BASEDIR holds id1/, qw/ and qwnext/textures)
Two faces of one plane that share an edge show two pictures side by side. Both sets are sampled along that edge, at the size
of the original. "tone" is how much bigger the step of colour is with ours (0 to 255); "lines" is how much less the drawing
of one side goes on in the other (0 to 1). A pair that never matched in Quake does not count. NAME | NAME is a picture beside
itself. The place is of the longest edge: x y z pitch yaw, as qwnext-view takes them.
"""
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image

from inventory import pak_files, read_map


def faces(bsp):
    """[(texture number, s and t axes, normal, corners)]"""
    wide = bsp[:4] == b"BSP2"
    lumps = [struct.unpack_from("<ii", bsp, 4 + 8 * i) for i in range(15)]
    lump = lambda i: bsp[lumps[i][0]:sum(lumps[i])]
    verts = np.frombuffer(lump(3), "<f4").reshape(-1, 3).astype(float)
    edges = np.frombuffer(lump(12), "<u4" if wide else "<u2").reshape(-1, 2)
    surf = np.frombuffer(lump(13), "<i4")
    planes = [struct.unpack_from("<3f", lump(1), 20 * i) for i in range(len(lump(1)) // 20)]
    info = [struct.unpack_from("<8fi", lump(6), 40 * i) for i in range(len(lump(6)) // 40)]
    for plane, side, first, count, ti, *_ in struct.iter_unpack("<5i4Bi" if wide else "<HHiHH4Bi", lump(7)):
        ids = [int(edges[e][0] if e >= 0 else edges[-e][1]) for e in surf[first:first + count]]
        yield info[ti][8], np.array(info[ti][:8]).reshape(2, 4), np.array(planes[plane]) * (-1 if side else 1), verts[ids]


def strip(px, axes, at):
    h, w = px.shape[:2]
    s, t = (at @ axes[0, :3] + axes[0, 3]).astype(int) % w, (at @ axes[1, :3] + axes[1, 3]).astype(int) % h
    return px[t, s]


def compare(a, b):
    """(step of colour, likeness of the drawing along the edge) of two strips, points x 3"""
    la, lb = a.mean(1), b.mean(1)
    k = np.ones(3) / 3
    la, lb = np.convolve(la, k, "valid"), np.convolve(lb, k, "valid")
    like = float(np.corrcoef(la, lb)[0, 1]) if la.std() > 2 and lb.std() > 2 else 0.0
    return float(np.abs(a.mean(0) - b.mean(0)).mean()), like


def view(at, normal):
    """Where to stand and how to look: x y z pitch yaw"""
    return (*(at + normal * 96), np.degrees(np.arcsin(np.clip(normal[2], -1, 1))), np.degrees(np.arctan2(-normal[1], -normal[0])))


def seams(bsp, old, new):
    beside, found = {}, {}
    for tex, axes, normal, p in faces(bsp):
        if old[tex] is None or new[tex] is None:
            continue
        mid = p.mean(0)
        for k in (0, 1):  # the picture repeats inside this face: its two ends side by side
            side = old[tex].shape[1 - k]
            on = p @ axes[k, :3] + axes[k, 3]
            if np.floor((on.max() - 1) / side) <= np.floor((on.min() + 1) / side):
                continue
            ends = [compare(*(np.moveaxis(set_[tex], 1 - k, 0)[i].mean(0) for i in ([0, 1, 2], [-1, -2, -3]))) for set_ in (old, new)]
            other = p @ axes[1 - k, :3]
            size = (other.max() - other.min()) / 2
            f = found.setdefault((tex, tex), [0.0, 0.0, 0.0, 0.0, None])
            f[0] += size
            f[1] += size * max(0.0, ends[1][0] - ends[0][0])
            f[2] += size * (max(0.0, ends[0][1] - max(ends[1][1], 0.0)) if ends[0][1] > 0.5 else 0.0)
            if size > f[3]:
                f[3], f[4] = size, view(mid, normal)
        for a, b in zip(p, np.roll(p, -1, 0)):
            key = tuple(sorted((tuple(a.round(1)), tuple(b.round(1)))))
            for tex2, axes2, normal2, mid2 in beside.get(key, ()):
                if normal @ normal2 < 0.99:
                    continue
                if tex == tex2 and np.allclose(axes, axes2):
                    continue  # one picture cut in two by the compiler
                along = b - a
                size = np.linalg.norm(along)
                if size < 16:
                    continue
                inside = np.cross(normal, along / size)
                inside *= 1 if inside @ (mid - a) > 0 else -1
                at = a + along * ((np.arange(int(size)) + 0.5) / int(size))[:, None]
                res = []
                for set_ in (old, new):
                    one = sum(strip(set_[tex], axes, at + inside * d) for d in (0.5, 1.5, 2.5)) / 3
                    two = sum(strip(set_[tex2], axes2, at - inside * d) for d in (0.5, 1.5, 2.5)) / 3
                    res.append(compare(one, two))
                (step0, like0), (step1, like1) = res
                f = found.setdefault(tuple(sorted((tex, tex2))), [0.0, 0.0, 0.0, 0.0, None])
                f[0] += size
                f[1] += size * max(0.0, step1 - step0)
                f[2] += size * (max(0.0, like0 - max(like1, 0.0)) if like0 > 0.5 else 0.0)
                if size > f[3]:
                    f[3], f[4] = size, view((a + b) / 2, normal)
            beside.setdefault(key, []).append((tex, axes, normal, mid))
    return found


def main():
    base = Path(sys.argv[1])
    files = pak_files(base / "id1") | pak_files(base / "qw") | pak_files(base / "qwnext")
    pal = np.frombuffer(files["gfx/palette.lmp"][:768], np.uint8).reshape(256, 3).astype(np.float32)
    ours, rows = {}, []
    root = base / "qwnext/textures"
    for m in sys.argv[3:]:
        bsp, old, new, names = files["maps/%s.bsp" % m], [], [], []
        for name, w, h, px, _, used in read_map(bsp):
            stem = name.replace("*", "#")
            path = next((p for d in (root / m, root) for e in (".jpg", ".png") if (p := d / (stem + e)).exists()), None)
            names.append(name)
            if not used or path is None or name[:1] in "*{" or name.startswith("sky"):
                old.append(None), new.append(None)
                continue
            if (path, w, h) not in ours:
                im = Image.open(path)
                im.draft("RGB", (w * 2, h * 2))
                a = np.asarray(im.convert("RGB").resize((w, h), Image.BOX), np.float32)
                luma = path.with_name(stem + "_luma.jpg")
                if luma.exists():
                    a = np.minimum(a + np.asarray(Image.open(luma).convert("RGB").resize((w, h), Image.BOX), np.float32), 255)
                ours[path, w, h] = a
            old.append(pal[np.frombuffer(px, np.uint8)].reshape(h, w, 3)), new.append(ours[path, w, h])
        for (a, b), (size, tone, lines, _, at) in seams(bsp, old, new).items():
            rows.append((size * (tone / size / 12 + lines / size), m, names[a], names[b], size, tone / size, lines / size, at))
    rows.sort(key=lambda r: -r[0])
    with open(sys.argv[2], "w") as f:
        for score, m, a, b, size, tone, lines, at in rows:
            print("%7.0f %-10s %-16s | %-16s edge %6.0f  tone %4.0f  lines %.2f  at %d %d %d %d %d" % (score, m, a, b, size, tone, lines, *at), file=f)
    print(*sys.argv[3:], len(rows), "pairs,", sum(r[5] > 12 or r[6] > 0.4 for r in rows), "do not meet")


if __name__ == "__main__":
    a = np.random.default_rng(1).random((64, 3)) * 255
    assert compare(a, a) == (0.0, 1.0) or abs(compare(a, a)[1] - 1) < 1e-6
    assert compare(a, a + 20)[0] > 19
    main()
