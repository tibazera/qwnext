"""Every look we have, side by side, and what is missing: sheets to look at, and a count.

usage: python catalog.py BASEDIR OUT_DIR [LIST.md]   (BASEDIR holds id1/ and qwnext/, with the packs in qwnext/arte-v2)
Writes weapons.jpg, others.jpg, hud.jpg, rest.jpg (skies, charsets, players), maps.jpg and missing.txt; LIST.md is the same in words (docs/inventario.md).
The sheets show id Software's originals: they are for working only and must not go into the repository or the packages.
"""
import struct, sys, zipfile
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
import cv2
import numpy as np
from inventory import pak_files, read_map
from mdl_view import load_mdl, load_md3, smooth_view

BACK, INK, RED, FONT = (62, 56, 52), (235, 235, 235), (60, 60, 235), cv2.FONT_HERSHEY_SIMPLEX
LOOKS = [("Classic", None), ("Remaster", "faithful/"), ("nQuake", "nquake/"), ("camQuake", "camquake/"), ("QWNext", "")]
WEAPONS = ("v_", "g_", "missile", "grenade", "spike", "s_spike", "laser", "bolt", "lavaball", "k_spike", "w_spike", "armor", "backpack", "quaddama", "invulner", "invisibl", "suit", "b_g_key", "b_s_key", "w_g_key", "w_s_key", "m_g_key", "m_s_key", "end", "player", "eyes")
_store = None


class Store:
    """The game's files as the client sees them: loose ones first, then the packs."""
    def __init__(self, base):
        self.q = Path(base) / "qwnext"
        self.pak = pak_files(Path(base) / "id1")
        self.pal = np.frombuffer(self.pak["gfx/palette.lmp"], np.uint8).reshape(256, 3)[:, ::-1]
        self.zips, self.at = [], {}
        for z in ("qwnext-arte.zip", "qwnext-texturas.zip", "qwnext-complementos-r1.zip"):
            if (self.q / "arte-v2" / z).exists():
                self.zips.append(zipfile.ZipFile(self.q / "arte-v2" / z))
                for n in self.zips[-1].namelist():
                    if n.startswith("qwnext/") and not n.endswith("/"):
                        self.at.setdefault(n[7:].lower(), (len(self.zips) - 1, n))
        for p in self.q.rglob("*"):
            r = p.relative_to(self.q).as_posix().lower()
            if not r.startswith(("arte-v2", "ui/", "server/", "demos")) and p.is_file():
                self.at[r] = (None, p)

    def read(self, name):
        z, n = self.at.get(name.lower(), (None, None))
        return None if n is None else n.read_bytes() if z is None else self.zips[z].read(n)

    def lit(self, stem):
        """The picture with its glow, as the game adds it."""
        p, glow = self.picture(stem), self.picture(stem + "_luma")
        if p is None or glow is None: return p
        three = lambda i: cv2.cvtColor(i, cv2.COLOR_GRAY2BGR) if i.ndim == 2 else i[..., :3]
        return cv2.add(three(p), cv2.resize(three(glow), p.shape[1::-1]))

    def picture(self, stem):
        for e in (".png", ".jpg", ".tga"):
            d = self.read(stem + e)
            if d and e != ".tga":
                p = cv2.imdecode(np.frombuffer(d, np.uint8), cv2.IMREAD_UNCHANGED)
                if p is not None: return p
            if d:
                return tga(d)


def tga(d):
    w, h, bits, flags = struct.unpack_from("<HHBB", d, 12)
    n, at, px = bits // 8, 18 + d[0], bytearray()
    if d[2] & 8:
        while len(px) < w * h * n:
            c = d[at]; at += 1
            if c & 128: px += d[at:at + n] * (c - 127); at += n
            else: px += d[at:at + n * (c + 1)]; at += n * (c + 1)
    else: px = d[at:at + w * h * n]
    p = np.frombuffer(bytes(px[:w * h * n]), np.uint8).reshape(h, w, n)
    return p if flags & 32 else p[::-1].copy()


def over(cell, p):
    """A picture in the middle of the cell, whole."""
    H, W = cell.shape[:2]
    p = p if p.ndim == 3 else cv2.cvtColor(p, cv2.COLOR_GRAY2BGR)
    k = min((W - 8) / p.shape[1], (H - 8) / p.shape[0])
    p = cv2.resize(p, (max(1, int(p.shape[1] * k)), max(1, int(p.shape[0] * k))), interpolation=cv2.INTER_AREA if k < 1 else cv2.INTER_NEAREST)
    y, x = (H - p.shape[0]) // 2, (W - p.shape[1]) // 2
    a = p[..., 3:] / 255 if p.shape[2] == 4 else 1
    cell[y:y + p.shape[0], x:x + p.shape[1]] = cell[y:y + p.shape[0], x:x + p.shape[1]] * (1 - a) + p[..., :3] * a


def start(base):
    global _store
    cv2.setNumThreads(1)
    _store = Store(base)


def model(job):
    """(whether this look has a piece of its own, its cell)"""
    name, folder, W, H = job
    s, cell = _store, np.full((H, W, 3), BACK, np.uint8)
    box = name.startswith("box ")
    n = name[4:] if box else name
    try:
        if box:
            bsp, tex = n.split("/")
            if folder is None:
                px = next((np.frombuffer(p, np.uint8).reshape(h, w) for t, w, h, p, _, _ in read_map(s.pak["maps/%s.bsp" % bsp]) if t == tex and w), None)
                over(cell, s.pal[px]); return True, cell
            if folder == "" and s.read("maps/%s.md3" % bsp):
                d, pic = s.read("maps/%s.md3" % bsp), s.lit("textures/models/%s_0" % bsp)
                V, U = load_md3(d)
                over(cell, smooth_view(V, U, pic[..., :3], 35, (W - 8, H - 8), 20, 2)); return True, cell
            pic = next((p for f in ("bmodels/", "models/", "") if (p := s.lit("%stextures/%s%s" % (folder, f, tex))) is not None), None)
            if pic is None: return False, cell
            over(cell, pic); return True, cell
        pic = d = None
        if folder is not None:
            pic = next((p for f in ("models/", "") if (p := s.lit("%stextures/%s%s_0" % (folder, f, n))) is not None), None)
            if pic is None: pic = s.picture("%sprogs/%s" % (folder, n))  # some of nQuake's lie beside the model
            d = s.read("%sprogs/%s.md3" % (folder, n))
            if d and pic is not None: V, U = load_md3(d, 12 if n == "player" else 0)
            else: d = s.read("%sprogs/%s.mdl" % (folder, n))
            if d and d[:4] == b"IDP3": V, U = load_md3(d)
            if pic is None and d is None: return False, cell
        if not (d and d[:4] == b"IDP3"):
            V, U, skins = load_mdl(d or s.pak["progs/%s.mdl" % n])
            if pic is None: pic = s.pal[skins[0]]
        if pic.ndim == 2: pic = cv2.cvtColor(pic, cv2.COLOR_GRAY2BGR)
        side = n.startswith(("v_", "g_", "missile", "spike", "s_spike", "grenade"))
        p = smooth_view(V, U, pic[..., :3], 90 if side else 25, (W - 8, H - 8), 0 if side else 12, 2)
        p[..., :3] = 255 * (p[..., :3] / 255.0) ** 0.75
        over(cell, p)
        return True, cell
    except Exception as e:  # one broken file must not hide the other looks
        cv2.putText(cell, type(e).__name__, (4, H // 2), FONT, .4, RED)
        return True, cell


def table(pool, title, names, W=190, H=112, left=150):
    """Two columns of rows, so that the sheet is not a ribbon."""
    half = -(-len(names) // 2)
    (a, l1), (b, l2) = (one(pool, title if not i else "", names[i:i + half], W, H, left) for i in (0, half))
    b = cv2.copyMakeBorder(b, 0, a.shape[0] - b.shape[0], 16, 0, cv2.BORDER_CONSTANT, value=(40, 36, 33))
    return np.hstack([a, b]), l1 + l2


def one(pool, title, names, W, H, left):
    cells = list(pool.map(model, [(n, f, W, H) for n in names for _, f in LOOKS], chunksize=3))
    return lay(title, [n for n, _ in LOOKS], names, cells, W, H, left)


def lay(title, heads, names, cells, W, H, left):
    im = np.full((70 + len(names) * (H + 4), left + len(heads) * (W + 4), 3), (40, 36, 33), np.uint8)
    cv2.putText(im, title, (8, 26), FONT, .8, INK, 1, cv2.LINE_AA)
    lack = []
    for c, h in enumerate(heads):
        got = sum(cells[r * len(heads) + c][0] for r in range(len(names)))
        cv2.putText(im, "%s  %d/%d" % (h, got, len(names)), (left + c * (W + 4) + 4, 58), FONT, .5, INK, 1, cv2.LINE_AA)
    for r, n in enumerate(names):
        y = 70 + r * (H + 4)
        cv2.putText(im, n.replace("box ", ""), (6, y + H // 2), FONT, .45, INK, 1, cv2.LINE_AA)
        for c, h in enumerate(heads):
            ok, cell = cells[r * len(heads) + c]
            x = left + c * (W + 4)
            im[y:y + H, x:x + W] = cell
            if not ok:
                cv2.rectangle(im, (x, y), (x + W - 1, y + H - 1), RED, 1)
                cv2.putText(im, "missing", (x + W // 2 - 30, y + H // 2 + 5), FONT, .5, RED, 1, cv2.LINE_AA)
                lack.append("%s: %s" % (h, n))
    return im, lack


def grid(title, items, cols, W, H):
    im = np.full((40 + -(-len(items) // cols) * (H + 24), cols * (W + 4), 3), (40, 36, 33), np.uint8)
    cv2.putText(im, title, (8, 26), FONT, .7, INK, 1, cv2.LINE_AA)
    for i, (n, p) in enumerate(items):
        x, y = i % cols * (W + 4), 40 + i // cols * (H + 24)
        cell = np.full((H, W, 3), BACK, np.uint8)
        if p is not None: over(cell, p)
        im[y:y + H, x:x + W] = cell
        cv2.putText(im, n[:W // 8], (x + 2, y + H + 15), FONT, .42, INK, 1, cv2.LINE_AA)
    return im


def stack(*ims):
    w = max(i.shape[1] for i in ims)
    return np.vstack([cv2.copyMakeBorder(i, 0, 12, 0, w - i.shape[1], cv2.BORDER_CONSTANT, value=(40, 36, 33)) for i in ims])


def wad_pictures(s):
    w = s.pak["gfx.wad"]
    n, o = struct.unpack("<ii", w[4:12])
    out = {}
    for i in range(n):
        pos, _, _, kind, _, _, name = struct.unpack("<iiibbh16s", w[o + 32 * i:o + 32 * i + 32])
        if kind == 66:
            a, b = struct.unpack("<ii", w[pos:pos + 8])
            px = np.frombuffer(w, np.uint8, a * b, pos + 8).reshape(b, a)
            out[name.split(b"\0")[0].decode().lower()] = np.dstack([s.pal[px], np.where(px == 255, 0, 255)]).astype(np.uint8)
    return out


def write_list(path, lack, rows, wad, models, boxes, skies, bodies, chars, packs):
    """The same in words, for the repository: names only, no picture."""
    of = {}
    for line in lack:
        k, n = line.split(": ", 1)
        of.setdefault(k, []).append(n)
    t = ["# Inventário da arte", "", "Gerado por `tools/art/catalog.py`; não editar à mão. As folhas com as imagens ficam fora do repositório, em `qwnext-arte/catalogo`.", "",
         "## Modelos e caixas", "", "| Visual | Tem | Falta |", "|---|---|---|"]
    for look, _ in LOOKS:
        n = len(of.get(look, []))
        t.append("| %s | %d de %d | %d |" % (look, models + boxes - n, models + boxes, n))
    t += ["", "## Barra do HUD", "", "| Conjunto | Tem | Falta |", "|---|---|---|"]
    for look in ("Remaster", "New art", "Symbols", "Simple"):
        g = of.get("HUD " + look, [])
        t.append("| %s | %d de %d | %s |" % (look, wad["HUD"] - len(g), wad["HUD"], ", ".join(g) or "nada"))
    t += ["", "HUDs da comunidade: %d. Charsets: %d. Céus: %s. Rangers: %s." % (packs, chars, ", ".join(skies), ", ".join(bodies)), "",
          "## Paredes dos mapas do Quake, por área", "", ", ".join("%s %.0f%%" % (m, v) for v, m in rows) + ".", "", "## O que falta", ""]
    for k, names in of.items():
        t += ["**%s (%d):** %s" % ("Paredes" if k == "Walls" else k, len(names), ", ".join("`%s`" % (n.split(" (")[0] if k == "Walls" else n.replace("box ", "")) for n in names)), ""]
    path.write_text("\n".join(t), encoding="utf-8", newline="\n")


def main():
    base, out = Path(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    save = lambda n, im: cv2.imwrite(str(out / (n + ".jpg")), im, [cv2.IMWRITE_JPEG_QUALITY, 88])
    s, lack = Store(base), []
    names = sorted(k[6:-4] for k in s.pak if k.startswith("progs/") and k.endswith(".mdl"))
    first = [n for n in names if n.startswith(WEAPONS)]
    boxes = [("box %s/%s" % (k[5:-4], t)) for k in sorted(s.pak) if k.startswith("maps/b_") for t, w, h, p, _, f in read_map(s.pak[k]) if w and f]
    with ProcessPoolExecutor(5, initializer=start, initargs=(str(base),)) as pool:
        a, l1 = table(pool, "Weapons, projectiles, items, player", first)
        b, l2 = table(pool, "Health and ammo boxes, pictures", boxes, H=90)
        c, l3 = table(pool, "Monsters, gibs, torches and the rest", [n for n in names if n not in first])
    save("weapons", stack(a, b)); save("others", c)
    lack += l1 + l2 + l3

    wad = {k: v for k, v in wad_pictures(s).items() if k.startswith(("sbar", "ibar", "face", "inv_", "inv2_", "sb_", "num_", "anum_", "disc")) and k not in ("face_invul1", "inv_shells", "inv_nails", "inv_rocket", "inv_cells")}  # not the small ones, nor a face the game never shows
    heads, cells = [("Classic", None), ("Remaster", "hud_remaster"), ("New art", "wad"), ("Symbols", "hud_remodelado"), ("Simple", "hud_simples")], []
    for n in sorted(wad):
        for _, f in heads:
            p = wad[n] if f is None else s.picture("textures/%s/%s" % (f, n))
            cell = np.full((58, 260, 3), BACK, np.uint8)
            if p is not None: over(cell, p)
            cells.append((p is not None, cell))
    im, l4 = lay("The bar: pictures of each set", [h for h, _ in heads], sorted(wad), cells, 260, 58, 130)
    save("hud", im)
    lack += ["HUD " + x for x in l4]

    packs = sorted({k.split("/")[1] for k in s.at if k.startswith("textures/hud_wad_")})
    chars = sorted({Path(k).stem for k in s.at if k.startswith("textures/charsets/")}, key=lambda n: (not n[0].isdigit() or "_" in n and not n.startswith("21"), len(n), n))
    skies = sorted({Path(k).stem[:-2].rstrip("_") for k in s.at if k.startswith("env/") and Path(k).stem.endswith("up")})
    bodies = sorted(Path(k).stem for k in s.at if k.startswith("progs/players/") and k.endswith((".md3", ".mdl")))
    men = []
    for n in bodies:
        d, pic = s.read("progs/players/%s.md3" % n), s.picture("progs/players/%s_0" % n)
        if d and pic is not None:
            V, U = load_md3(d, 12)
            men.append((n, smooth_view(V, U, pic[..., :3], 25, (230, 290), 5, 2)))
        else: men.append((n + " (no picture)", None))
    save("rest", stack(grid("Player models of our own", men, 6, 260, 300),
                       grid("Skies", [(n, next((p for e in ("_ft", "ft") if (p := s.picture("env/" + n + e)) is not None), None)) for n in skies], 6, 260, 260),
                       grid("Charsets: %d (the first 24)" % len(chars), [(n, s.picture("textures/charsets/" + n)) for n in chars[:24]], 8, 195, 195),
                       grid("HUD packs of the community: %d (the first 24, by their number 5 and rocket launcher)" % len(packs),
                            [(n[8:-7], (lambda a, b: a if a is not None else b)(s.picture("textures/%s/face1" % n), s.picture("textures/%s/num_5" % n))) for n in packs[:24]], 8, 195, 100)))

    have = {k.rsplit(".", 1)[0][9:] for k in s.at if k.startswith("textures/")}
    rows, gone = [], {}
    maps = dict(s.pak)
    for k in [k for k in maps if k.startswith("maps/") and k.endswith(".bsp") and not k.startswith("maps/b_")]:
        m, total, done = k[5:-4], 0.0, 0.0
        for t, w, h, px, area, f in read_map(maps[k]):
            if not f or t.startswith("sky") or t in ("trigger", "clip"): continue
            total += area
            stem = t.replace("*", "#")
            if stem in have or m + "/" + stem in have: done += area
            else:
                g = gone.setdefault(t, [0.0, px, w, h, set()]); g[0] += area; g[4].add(m)
        rows.append((100 * done / max(total, 1), m))
    rows.sort(key=lambda r: (-round(r[0], 1), r[1]))
    im = np.full((50 + -(-len(rows) // 3) * 24, 1170, 3), (40, 36, 33), np.uint8)
    cv2.putText(im, "Walls of Quake's own maps in our new art, by area", (8, 28), FONT, .7, INK, 1, cv2.LINE_AA)
    for i, (v, m) in enumerate(rows):
        x, y = i % 3 * 390, 50 + i // 3 * 24
        cv2.putText(im, m, (x + 8, y + 15), FONT, .45, INK, 1, cv2.LINE_AA)
        cv2.rectangle(im, (x + 90, y + 3), (x + 310, y + 17), BACK, -1)
        cv2.rectangle(im, (x + 90, y + 3), (x + 90 + int(2.2 * v), y + 17), (90, 190, 90) if v > 95 else (60, 170, 230) if v > 60 else RED, -1)
        cv2.putText(im, "%.0f%%" % v, (x + 318, y + 15), FONT, .45, INK, 1, cv2.LINE_AA)
    worst = sorted(gone.items(), key=lambda g: -g[1][0])
    save("maps", stack(im, grid("Missing the most: %d in all, the first 40, in their original" % len(worst),
                                [(t, s.pal[np.frombuffer(g[1], np.uint8).reshape(g[3], g[2])] if g[1] is not None else None) for t, g in worst[:40]], 10, 113, 113)))
    lack += ["Walls: %s (%s)" % (t, " ".join(sorted(g[4]))) for t, g in worst]
    if len(sys.argv) > 3:
        write_list(Path(sys.argv[3]), lack, rows, {"HUD": len(wad)}, len(names), len(boxes), skies, bodies, len(chars), len(packs))
    (out / "missing.txt").write_text("\n".join(lack) + "\n", encoding="utf-8")
    print("models %d, boxes %d, bar pictures %d, players %d, skies %d, charsets %d, HUD packs %d; missing: %d lines" % (len(names), len(boxes), len(wad), len(bodies), len(skies), len(chars), len(packs), len(lack)))


if __name__ == "__main__":
    main()
