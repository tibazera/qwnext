"""Generate original palette and BSP29 assets for the render smoke test."""

import argparse
from itertools import product
from pathlib import Path
from struct import pack


def room_bsp():
    half = 64
    bounds = (-half,) * 3 + (half,) * 3
    corners = list(product((-half, half), repeat=3))
    axes = ((1, 0, 0), (0, 1, 0), (0, 0, 1))
    luxels = 2 * half // 16 + 1
    light = bytes(40 + 12 * s + 8 * t for t in range(luxels) for s in range(luxels))

    # Keep the checker below Quake's fullbright range so it uses the lightmap.
    mips = [bytes(96 + 64 * ((x // tile + y // tile) % 2)
                  for y in range(size) for x in range(size))
            for size, tile in ((16, 4), (8, 2), (4, 1), (2, 1))]
    texture = pack("<2i16s6I", 1, 8, b"smoke_wall", 16, 16, 40, 296, 360, 376)
    texture += b"".join(mips)

    planes, nodes, texinfo, faces = [], [], [], []
    edges = [(0, 0)]  # Edge 0 is reserved so every real edge can be reversed.
    edge_ids = {}
    surfedges = []
    for axis in range(3):
        s, t = (axis + 1) % 3, (axis + 2) % 3
        texinfo.append(pack("<8f2i", *axes[s], 0, *axes[t], 0, 0, 0))
        for side, dist in enumerate((-half, half)):
            face = len(faces)
            planes.append(pack("<4fi", *axes[axis], dist, axis))
            faces.append(pack("<2Hi2H4Bi", face, side, len(surfedges), 4,
                              axis, 0, 255, 255, 255, face * len(light)))

            # The interior child continues to the next plane, then to leaf 1.
            inside = face + 1 if face < 5 else -2
            children = (-1, inside) if side else (inside, -1)
            nodes.append(pack("<i2h6h2H", face, *children, *bounds, face, 1))

            # s × t points along the plane normal. Reverse it on the positive wall.
            loop = [(-half, -half), (half, -half), (half, half), (-half, half)]
            if side:
                loop.reverse()
            winding = []
            for u, v in loop:
                corner = [0, 0, 0]
                corner[axis], corner[s], corner[t] = dist, u, v
                winding.append(corners.index(tuple(corner)))
            for start, end in zip(winding, winding[1:] + winding[:1]):
                edge = (min(start, end), max(start, end))
                if edge not in edge_ids:
                    edge_ids[edge] = len(edges)
                    edges.append(edge)
                surfedges.append(edge_ids[edge] if start < end else -edge_ids[edge])

    leaves = pack("<ii6h2H4B", -2, -1, *bounds, 0, 0, 0, 0, 0, 0)  # Solid.
    leaves += pack("<ii6h2H4B", -1, 0, *bounds, 0, len(faces), 0, 0, 0, 0)  # Room.
    lumps = (
        b'{\n"classname" "worldspawn"\n}\n\0',              # Entities
        b"".join(planes),
        texture,
        b"".join(pack("<3f", *corner) for corner in corners),  # Vertexes
        b"\x01",                                            # Visibility (leaf 1)
        b"".join(nodes),
        b"".join(texinfo),
        b"".join(faces),
        light * len(faces),
        b"",                                                # Clipnodes (unused hulls)
        leaves,
        pack("<6H", *range(len(faces))),                    # Marksurfaces
        b"".join(pack("<2H", *edge) for edge in edges),
        pack("<24i", *surfedges),
        pack("<9f7i", *bounds, 0, 0, 0, 0, -1, -1, -1, 1, 0, len(faces)),  # Model 0
    )

    directory, data = bytearray(), bytearray()
    header_size = 4 + 8 * len(lumps)
    for lump in lumps:
        directory.extend(pack("<2i", header_size + len(data), len(lump)))
        data.extend(lump)
        data.extend(bytes(-len(lump) % 4))
    return pack("<i", 29) + directory + data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("basedir", type=Path)
    args = parser.parse_args()
    id1 = args.basedir / "id1"
    (id1 / "gfx").mkdir(parents=True, exist_ok=True)
    (id1 / "maps").mkdir(parents=True, exist_ok=True)
    palette = bytes(value for i in range(256) for value in (i, 255 - i, i // 2))
    (id1 / "gfx/palette.lmp").write_bytes(palette)
    (id1 / "maps/render-smoke.bsp").write_bytes(room_bsp())


if __name__ == "__main__":
    main()
