"""Generate an original palette, matching BSP29/BSP2 rooms, and an MDL demo scene."""

import argparse
from itertools import product
from pathlib import Path
from struct import pack


def checker_texture(name, low, high):
    # Keep the checker below Quake's fullbright range so it uses the lightmap.
    mips = [bytes(high if (x // tile + y // tile) % 2 else low
                  for y in range(size) for x in range(size))
            for size, tile in ((16, 4), (8, 2), (4, 1), (2, 1))]
    return pack("<16s6I", name, 16, 16, 40, 296, 360, 376) + b"".join(mips)


def room_bsp(bsp2=False):
    half = 64
    bounds = (-half,) * 3 + (half,) * 3
    corners = list(product((-half, half), repeat=3))
    axes = ((1, 0, 0), (0, 1, 0), (0, 0, 1))
    luxels = 2 * half // 16 + 1
    light = bytes(40 + 12 * s + 8 * t for t in range(luxels) for s in range(luxels))

    partition = checker_texture(b"smoke_partition", 16, 56)
    room = checker_texture(b"smoke_wall", 96, 160)
    texture = pack("<3i", 2, 12, 12 + len(partition)) + partition + room

    face_format = "<5i4Bi" if bsp2 else "<2Hi2H4Bi"
    node_format = "<3i6f2I" if bsp2 else "<i2h6h2H"
    leaf_format = "<2i6f2I4B" if bsp2 else "<ii6h2H4B"
    edge_format = "<2I" if bsp2 else "<2H"
    mark_format = "<I" if bsp2 else "<H"

    planes, nodes, texinfo, faces = [], [], [], []
    edges = [(0, 0)]  # Edge 0 is reserved so every real edge can be reversed.
    edge_ids = {}
    surfedges = []

    def add_face(side, winding, texture_info):
        face = len(faces)
        faces.append(pack(face_format, face, side, len(surfedges), len(winding),
                          texture_info, 0, 255, 255, 255, face * len(light)))
        for start, end in zip(winding, winding[1:] + winding[:1]):
            edge = (min(start, end), max(start, end))
            if edge not in edge_ids:
                edge_ids[edge] = len(edges)
                edges.append(edge)
            surfedges.append(edge_ids[edge] if start < end else -edge_ids[edge])

    for axis in range(3):
        s, t = (axis + 1) % 3, (axis + 2) % 3
        texinfo.append(pack("<8f2i", *axes[s], 0, *axes[t], 0, 1, 0))
        for side, dist in enumerate((-half, half)):
            face = len(faces)
            planes.append(pack("<4fi", *axes[axis], dist, axis))
            # The interior child continues to the next plane.
            inside = face + 1
            children = (-1, inside) if side else (inside, -1)
            nodes.append(pack(node_format, face, *children, *bounds, face, 1))

            # s × t points along the plane normal. Reverse it on the positive wall.
            loop = [(-half, -half), (half, -half), (half, half), (-half, half)]
            if side:
                loop.reverse()
            winding = []
            for u, v in loop:
                corner = [0, 0, 0]
                corner[axis], corner[s], corner[t] = dist, u, v
                winding.append(corners.index(tuple(corner)))
            add_face(side, winding, axis)

    # A partition at x=32 covers the center and leaves the room visible around it.
    # Its texture sorts before the room texture, so it is drawn before the rear wall.
    face, first_corner = len(faces), len(corners)
    corners.extend(((32, 0, -16), (32, 0, 16), (32, 32, 16), (32, 32, -16)))
    planes.append(pack("<4fi", *axes[0], 32, 0))
    nodes.append(pack(node_format, face, -3, -2, *bounds, face, 1))
    texinfo.append(pack("<8f2i", *axes[1], 0, *axes[2], 0, 0, 0))
    add_face(1, list(range(first_corner, first_corner + 4)), len(texinfo) - 1)

    leaves = pack(leaf_format, -2, -1, *bounds, 0, 0, 0, 0, 0, 0)  # Solid.
    leaves += 2 * pack(leaf_format, -1, 0, *bounds, 0, len(faces), 0, 0, 0, 0)
    lumps = (
        b'{\n"classname" "worldspawn"\n}\n\0',              # Entities
        b"".join(planes),
        texture,
        b"".join(pack("<3f", *corner) for corner in corners),  # Vertexes
        b"\x03",                                            # Both room leaves are visible.
        b"".join(nodes),
        b"".join(texinfo),
        b"".join(faces),
        light * len(faces),
        b"",                                                # Clipnodes (unused hulls)
        leaves,
        b"".join(pack(mark_format, face) for face in range(len(faces))),  # Marksurfaces
        b"".join(pack(edge_format, *edge) for edge in edges),
        pack(f"<{len(surfedges)}i", *surfedges),
        pack("<9f7i", *bounds, 0, 0, 0, 0, -1, -1, -1, 2, 0, len(faces)),  # Model 0
    )

    directory, data = bytearray(), bytearray()
    header_size = 4 + 8 * len(lumps)
    for lump in lumps:
        directory.extend(pack("<2i", header_size + len(data), len(lump)))
        data.extend(lump)
        data.extend(bytes(-len(lump) % 4))
    return (b"BSP2" if bsp2 else pack("<i", 29)) + directory + data


def box_mdl():
    # IDPO v6 expands the byte vertices with scale 1 and translates them to ±3.
    corners = list(product((0, 6), repeat=3))
    triangles = []
    for axis in range(3):
        s, t = (axis + 1) % 3, (axis + 2) % 3
        for side in (0, 6):
            face = []
            for u, v in ((0, 0), (6, 0), (6, 6), (0, 6)):
                corner = [0, 0, 0]
                corner[axis], corner[s], corner[t] = side, u, v
                face.append(corners.index(tuple(corner)))
            if side == 0:
                face.reverse()
            a, b, c, d = face
            triangles.extend(((a, b, c), (a, c, d)))

    header = pack("<4si10f8if", b"IDPO", 6, 1, 1, 1, -3, -3, -3, 6, 0, 0, 0,
                  1, 8, 8, len(corners), len(triangles), 1, 0, 0, 6)
    # One ungrouped 8x8 skin. Fullbright indices keep it distinct from the room.
    skin = pack("<i", 0) + bytes(253 if (x // 2 + y // 2) % 2 else 225
                                 for y in range(8) for x in range(8))
    texcoords = b"".join(pack("<3i", 0, 7 if y else 0, 7 if z else 0) for _, y, z in corners)
    faces = b"".join(pack("<4i", 1, *triangle) for triangle in triangles)
    frame = pack("<i8B16s", 0, 0, 0, 0, 0, 6, 6, 6, 0, b"box")
    frame += b"".join(pack("<4B", *corner, 0) for corner in corners)
    return header + skin + texcoords + faces + frame


def scene_qwd():
    dem_read = 1
    svc_disconnect, svc_serverdata, svc_spawnbaseline = 2, 11, 22
    svc_playerinfo, svc_modellist, svc_packetentities = 42, 45, 47
    box_model, box_entity = 2, 33
    pf_model = 1 << 5

    def record(time, packet):
        return pack("<fBi", time, dem_read, len(packet)) + packet

    signon = pack("<2iB2i", 1, 0, svc_serverdata, 28, 1)
    signon += b"qw\0\0MDL fixture\0" + bytes(40)  # Slot 0, level name, movevars.
    signon += bytes((svc_modellist, 0)) + b"maps/render-smoke.bsp\0progs/box.mdl\0\0\0"
    # Coordinates are transmitted in eighths of a unit, interleaved with angles.
    signon += pack("<BH4BhBhBhB", svc_spawnbaseline, box_entity, box_model, 0, 0, 0,
                   24 * 8, 0, 12 * 8, 0, 0, 0)

    frame = pack("<2iB2H", 2, 0, svc_packetentities, box_entity, 0)  # Use the baseline unchanged.
    # The viewer hides the tracked body. Slot 0 sets the eye to (0, 0, 0) and
    # looks straight down +X. Slot 1 uses the cube on the other side of the view.
    frame += pack("<BBH3hB", svc_playerinfo, 0, 0, 0, 0, -22 * 8, 0)
    frame += pack("<BBH3h2B", svc_playerinfo, 1, pf_model, 24 * 8, -12 * 8, 0, 0, box_model)

    end = pack("<iB", -1, svc_disconnect) + b"EndOfDemo\0"
    return record(0, signon) + record(0.25, frame) + record(1, end)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("basedir", type=Path)
    args = parser.parse_args()
    id1 = args.basedir / "id1"
    (id1 / "gfx").mkdir(parents=True, exist_ok=True)
    (id1 / "maps").mkdir(parents=True, exist_ok=True)
    (id1 / "progs").mkdir(parents=True, exist_ok=True)
    palette = bytes(value for i in range(256) for value in (i, 255 - i, i // 2))
    (id1 / "gfx/palette.lmp").write_bytes(palette)
    (id1 / "maps/render-smoke.bsp").write_bytes(room_bsp())
    (id1 / "maps/render-smoke-bsp2.bsp").write_bytes(room_bsp(bsp2=True))
    (id1 / "progs/box.mdl").write_bytes(box_mdl())
    (args.basedir / "scene.qwd").write_bytes(scene_qwd())


if __name__ == "__main__":
    main()
