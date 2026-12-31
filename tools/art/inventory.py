"""Which textures a set of maps shows the most, by surface area.

usage: python inventory.py ID1_DIR OUT_DIR MAP [MAP...]
Writes OUT_DIR/inventory.csv (name, width, height, area in square units, faces, maps) and OUT_DIR/sheet_N.png, contact
sheets of the originals. The sheets are for looking only: id Software's art must not go into ours.
"""
import csv, struct, sys
from pathlib import Path


def pak_files(root):
    files = {}
    for pak in sorted(Path(root).glob("*.pak")):  # a later pak wins, as in the game
        data = pak.read_bytes()
        magic, off, size = struct.unpack_from("<4sii", data)
        if magic != b"PACK":
            continue
        for i in range(size // 64):
            name, pos, length = struct.unpack_from("<56sii", data, off + i * 64)
            files[name.split(b"\0")[0].decode("latin-1").lower()] = data[pos:pos + length]
    for p in Path(root).rglob("*.bsp"):
        files[p.relative_to(root).as_posix().lower()] = p.read_bytes()
    return files


def polygon_area(p):
    n = [0.0, 0.0, 0.0]
    for a, b in zip(p, p[1:] + p[:1]):
        for k in range(3):
            i, j = (k + 1) % 3, (k + 2) % 3
            n[k] += a[i] * b[j] - a[j] * b[i]
    return sum(c * c for c in n) ** 0.5 / 2


def read_map(bsp):
    """[(name, width, height, pixels, area, faces)] of a version 29 BSP."""
    wide = bsp[:4] == b'BSP2'
    if struct.unpack_from("<i", bsp)[0] != 29 and not wide:
        raise ValueError("not a BSP29 or BSP2")
    lumps = [struct.unpack_from("<ii", bsp, 4 + 8 * i) for i in range(15)]
    lump = lambda i: bsp[lumps[i][0]:sum(lumps[i])]
    verts = list(struct.iter_unpack("<3f", lump(3)))
    edges = list(struct.iter_unpack("<2I" if wide else "<2H", lump(12)))
    surfedges = [e[0] for e in struct.iter_unpack("<i", lump(13))]
    info = [struct.unpack_from("<i", lump(6), 40 * i + 32)[0] for i in range(len(lump(6)) // 40)]
    tex = lump(2)
    out = []
    for off in struct.unpack_from("<%di" % struct.unpack_from("<i", tex)[0], tex, 4):
        if off < 0:
            out.append(["", 0, 0, b"", 0.0, 0])
            continue
        name, w, h, mip = struct.unpack_from("<16sIII", tex, off)
        # a texture without a name goes by its place in the file, as in the game
        out.append([name.split(b"\0")[0].decode("latin-1").lower() or "unnamed_%d" % len(out), w, h, tex[off + mip:off + mip + w * h], 0.0, 0])
    for _, _, first, count, ti, *_ in struct.iter_unpack("<5i4Bi" if wide else "<HHiHH4Bi", lump(7)):
        poly = [verts[edges[e][0] if e >= 0 else edges[-e][1]] for e in surfedges[first:first + count]]
        out[info[ti]][4] += polygon_area(poly)
        out[info[ti]][5] += 1
    return out


def main():
    files = pak_files(sys.argv[1])
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    total = {}
    for m in sys.argv[3:]:
        for name, w, h, px, area, faces in read_map(files["maps/%s.bsp" % m]):
            if faces:
                t = total.setdefault(name, [w, h, px, 0.0, 0, []])
                t[3] += area
                t[4] += faces
                t[5].append(m)
    rows = sorted(total.items(), key=lambda kv: -kv[1][3])
    with open(out / "inventory.csv", "w", newline="") as f:
        c = csv.writer(f)
        c.writerow(["name", "width", "height", "area", "faces", "maps"])
        c.writerows([n, t[0], t[1], round(t[3]), t[4], " ".join(t[5])] for n, t in rows)
    from PIL import Image, ImageDraw
    pal, cell, cols, per = files["gfx/palette.lmp"], 256, 6, 24
    for s in range(0, len(rows), per):
        part = rows[s:s + per]
        sheet = Image.new("RGB", (cols * cell, -(-len(part) // cols) * (cell + 16)), (30, 30, 30))
        d = ImageDraw.Draw(sheet)
        for i, (n, t) in enumerate(part):
            im = Image.frombytes("P", (t[0], t[1]), t[2])
            im.putpalette(pal[:768])
            k = min(cell / t[0], cell / t[1])
            x, y = i % cols * cell, i // cols * (cell + 16)
            sheet.paste(im.convert("RGB").resize((int(t[0] * k), int(t[1] * k)), Image.NEAREST), (x, y + 16))
            d.text((x + 2, y + 2), "%s %dx%d %.0fk" % (n, t[0], t[1], t[3] / 1000), fill=(255, 255, 0))
        sheet.save(out / ("sheet_%d.png" % (s // per)))
    print(len(rows), "textures")


if __name__ == "__main__":
    main()
