"""How much of each map our textures cover, by visible area, and what is missing the most.

usage: python coverage.py BASEDIR [MAP...]   (BASEDIR holds id1/, qw/ and qwnext/textures; default: every deathmatch map found)
"""
import sys
from pathlib import Path

from inventory import pak_files, read_map


def main():
    base = Path(sys.argv[1])
    files = pak_files(base / "id1") | pak_files(base / "qw") | pak_files(base / "qwnext")
    have = {p.relative_to(base / "qwnext/textures").with_suffix("").as_posix().lower() for p in (base / "qwnext/textures").rglob("*") if p.suffix in (".jpg", ".png", ".tga")}
    maps = sys.argv[2:] or sorted(n[5:-4] for n in files if n.startswith("maps/") and n.endswith(".bsp") and not n.startswith("maps/b_"))
    lack = {}
    for m in maps:
        total = done = 0.0
        try:
            faces_of = read_map(files["maps/%s.bsp" % m])
        except ValueError as e:
            print("   -    %s: %s" % (m, e))
            continue
        for name, w, h, _, area, faces in faces_of:
            if not faces or name.startswith("sky") or name in ("trigger", "clip"):
                continue
            total += area
            stem = name.replace("*", "#")
            if stem in have or "%s/%s" % (m, stem) in have:
                done += area
            else:
                lack.setdefault(name, [0.0, w, h, []])
                lack[name][0] += area / 1e6
                lack[name][3].append(m)
        print("%5.1f%%  %s" % (100 * done / max(total, 1), m))
    print("\nmissing, by area (millions of square units):")
    for name, (area, w, h, where) in sorted(lack.items(), key=lambda t: -t[1][0]):
        print("%7.2f  %-16s %3dx%-3d %s" % (area, name, w, h, " ".join(where)))


main()
