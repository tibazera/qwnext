"""Writes maps/galeria.bsp: an empty lit hall of our own (BSP 29), where the client lays out every model, Quake's next to
ours (src/client/gallery.cpp). python tools/gallery_map.py GAME/qw/maps/galeria.bsp"""
import math, random, struct, sys

X0, X1, Y0, Y1, Z0, Z1 = -1056, 1056, -672, 672, 0, 288
TILE = 96  # side of a face: at most 16 + 1 luxels
P = struct.pack
random.seed(1)


def miptex(name, base, line):
    """64 x 64 in the greys of the palette (indices 0 to 15): plaster with a joint around it."""
    def at(x, y, k):
        edge = min(x, y, 63 - x, 63 - y) < max(1, k)
        return line if edge else max(0, min(15, base + random.choice((0, 0, 0, 1, -1))))
    mips = [bytes(at(x * k, y * k, k) for y in range(64 // k) for x in range(64 // k)) for k in (1, 2, 4, 8)]
    head, offs = 40, []
    for m in mips:
        offs.append(head)
        head += len(m)
    return P('<16s6I', name.encode(), 64, 64, *offs) + b''.join(mips)


verts, edges, surfedges, faces, light, texinfo = [], [(0, 0)], [], [], bytearray(), []
planes = [((1, 0, 0), X0, 0), ((1, 0, 0), X1, 0), ((0, 1, 0), Y0, 1), ((0, 1, 0), Y1, 1), ((0, 0, 1), Z0, 2), ((0, 0, 1), Z1, 2)]
side = [0, 1, 0, 1, 0, 1]  # 1: the room is behind the plane
node_faces = []
lamps = [(x, y, Z1 - 24) for x in range(-880, 881, 352) for y in (-448, -224, 0, 224, 448)]


def shade(p, n):
    total = 30.0
    for l in lamps:
        d = [l[i] - p[i] for i in range(3)]
        r = math.sqrt(sum(v * v for v in d)) + 1
        total += max(0.25, sum(d[i] * n[i] for i in range(3)) / r) * 42 * math.exp(-(r / 330) ** 2)
    return min(255, int(total))


for i, (n, dist, axis) in enumerate(planes):
    u, v = [a for a in range(3) if a != axis]
    s, t = [0.0] * 4, [0.0] * 4
    s[u], t[v] = 1.0, -1.0 if v == 2 else 1.0
    texinfo.append(P('<8f2i', *s, *t, 0 if axis == 2 and not side[i] else 1, 0))
    facing = [(-c if side[i] else c) for c in n]
    lo, hi = (X0, Y0, Z0), (X1, Y1, Z1)
    first = len(faces)
    for a in range(lo[u], hi[u], TILE):
        for b in range(lo[v], hi[v], TILE):
            corners = [(a, b), (a, b + TILE), (a + TILE, b + TILE), (a + TILE, b)]
            pts = []
            for q in corners:
                p = [0, 0, 0]
                p[u], p[v], p[axis] = q[0], q[1], dist
                pts.append(p)
            e1, e2 = [[pts[k + 1][c] - pts[k][c] for c in range(3)] for k in (0, 1)]
            cross = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]]
            if sum(cross[c] * facing[c] for c in range(3)) > 0:  # Quake's faces turn clockwise, seen from the room
                pts.reverse()
            at = len(verts)
            verts.extend(pts)
            start = len(surfedges)
            for k in range(4):
                surfedges.append(len(edges))
                edges.append((at + k, at + (k + 1) % 4))
            faces.append(P('<hhihh4Bi', i, side[i], start, 4, i, 0, 255, 255, 255, len(light)))
            ts = sorted(-(b + k * 16) for k in range(TILE // 16 + 1)) if v == 2 else [b + k * 16 for k in range(TILE // 16 + 1)]
            for tv in ts:
                for k in range(TILE // 16 + 1):
                    p = [0, 0, 0]
                    p[u], p[v], p[axis] = a + k * 16, abs(tv) if v == 2 else tv, dist
                    light.append(shade(p, facing))
    node_faces.append((first, len(faces) - first))

box = P('<6h', X0, Y0, Z0, X1, Y1, Z1)


def chain(inside, solid):
    """The six planes one after the other: outside of any is solid."""
    for i in range(6):
        nxt = inside if i == 5 else i + 1
        yield i, (solid, nxt) if side[i] else (nxt, solid)


nodes = b''.join(P('<i2h', i, *c) + box + P('<2H', *node_faces[i]) for i, c in chain(-2, -1))
grow = [(16, 16, 24, 32), (32, 32, 24, 64)]  # hulls 1 and 2: how far a body's origin stays from walls, floor and ceiling
clip, clip_planes = b'', b''
for h, (wx, wy, down, up) in enumerate(grow):
    for i, d in enumerate((X0 + wx, X1 - wx, Y0 + wy, Y1 - wy, Z0 + down, Z1 - up)):
        clip_planes += P('<4fi', *planes[i][0], d, planes[i][2])
    for i, c in chain(-1, -2):
        clip += P('<i2h', 6 + h * 6 + i, *[v + h * 6 if v >= 0 else v for v in c])

spots = [(-1000, y, 24, 0) for y in (-560, -336, -112, 112, 336, 560)] + [(1000, y, 24, 180) for y in (-336, -112, 112, 336)]
ents = '{\n"classname" "worldspawn"\n"message" "Galeria de modelos do QWNext"\n"wad" ""\n}\n'
for k, (x, y, z, yaw) in enumerate(spots):
    for cls in (('info_player_start', 'info_player_deathmatch') if k == 2 else ('info_player_deathmatch',)):
        ents += '{\n"classname" "%s"\n"origin" "%d %d %d"\n"angle" "%d"\n}\n' % (cls, x, y, z, yaw)
tex = [miptex('gal_floor', 4, 2), miptex('gal_wall', 6, 4)]
lumps = [
    ents.encode() + b'\0',
    b''.join(P('<4fi', *n, d, t) for n, d, t in planes) + clip_planes,
    P('<3i', 2, 12, 12 + len(tex[0])) + b''.join(tex),
    b''.join(P('<3f', *p) for p in verts), b'', nodes, b''.join(texinfo), b''.join(faces), bytes(light), clip,
    P('<2i', -2, -1) + bytes(12) + P('<2H4B', 0, 0, 0, 0, 0, 0) + P('<2i', -1, -1) + box + P('<2H4B', 0, len(faces), 0, 0, 0, 0),
    b''.join(P('<H', k) for k in range(len(faces))), b''.join(P('<2H', *e) for e in edges), b''.join(P('<i', k) for k in surfedges),
    P('<9f7i', X0, Y0, Z0, X1, Y1, Z1, 0, 0, 0, 0, 0, 6, 0, 1, 0, len(faces)),
]
out, at = P('<i', 29), 4 + 15 * 8
for l in lumps:
    out += P('<2i', at, len(l))
    at += len(l) + 3 & ~3
body = b''.join(l + bytes(-len(l) % 4) for l in lumps)
open(sys.argv[1], 'wb').write(out + body)
print(len(faces), 'faces', len(out + body), 'bytes')
