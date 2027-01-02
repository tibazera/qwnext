"""A flight through a map, for a video of its textures: finds open ways by itself and never touches a wall.

    python tools/art/drone.py MAP.bsp SECONDS OUT.txt [RATE]

OUT.txt gets a camera per frame (qwnext-view --fly), OUT.txt.args the items and lamps of the map as --model arguments.
Needs numpy and scipy.
"""
import heapq, math, re, struct, sys
import numpy as np
from scipy.ndimage import distance_transform_edt, gaussian_filter1d, label, map_coordinates

STEP = 24
MODELS = dict(weapon_supershotgun="g_shot", weapon_nailgun="g_nail", weapon_supernailgun="g_nail2", weapon_grenadelauncher="g_rock", weapon_rocketlauncher="g_rock2", weapon_lightning="g_light",
              item_artifact_super_damage="quaddama", item_artifact_invulnerability="invulner", item_artifact_invisibility="invisibl", item_artifact_envirosuit="suit",
              light_torch_small_walltorch="flame", light_flame_large_yellow="flame2", light_flame_small_yellow="flame2", light_flame_small_white="flame2")


class Map:
    def __init__(self, path):
        b = open(path, "rb").read(); ver = struct.unpack_from("<i", b)[0]
        assert ver == 29, "only plain Quake maps"  # ponytail: BSP2 has wider nodes; add when a map needs it
        L = [struct.unpack_from("<ii", b, 4 + 8 * i) for i in range(15)]; lump = lambda i: b[L[i][0]:L[i][0] + L[i][1]]
        self.ents = [dict(re.findall(r'"([^"]*)" "([^"]*)"', e)) for e in re.findall(r"\{[^}]*\}", lump(0).decode("latin1"))]
        p = np.frombuffer(lump(1), np.dtype([("n", "<f4", 3), ("d", "<f4"), ("t", "<i4")])); self.n, self.d = p["n"].astype(np.float64), p["d"].astype(np.float64)
        nd = np.frombuffer(lump(5), np.dtype([("p", "<i4"), ("c", "<i2", 2), ("r", "V16")])); self.np, self.nc = nd["p"], nd["c"].astype(np.int32)
        self.leaf = np.frombuffer(lump(10), np.dtype([("c", "<i4"), ("r", "V24")]))["c"]
        cl = np.frombuffer(lump(9), np.dtype([("p", "<i4"), ("c", "<i2", 2)])); self.cp, self.cc = cl["p"], cl["c"].astype(np.int32)
        m = np.frombuffer(lump(14), np.dtype([("lo", "<f4", 3), ("hi", "<f4", 3), ("o", "<f4", 3), ("h", "<i4", 4), ("r", "<i4", 3)])); self.models = m

    def walk(self, P, root, planes, kids):  # the content number each point ends in
        at = np.full(len(P), root, np.int32)
        while (k := np.flatnonzero(at >= 0)).size:
            pl = planes[at[k]]; side = (np.einsum("ij,ij->i", self.n[pl], P[k]) - self.d[pl] < 0).astype(int)
            at[k] = kids[at[k], side]
        return at

    def open(self, P):  # air for a player's box, and for the eye itself
        P = np.asarray(P, np.float64)
        body = self.walk(P, self.models["h"][0][1], self.cp, self.cc) == -1
        eye = self.leaf[-1 - self.walk(P, self.models["h"][0][0], self.np, self.nc)] == -1
        return body & eye


def fly(m, seconds, rate):
    lo, hi = m.models["lo"][0], m.models["hi"][0]
    ax = [np.arange(lo[i] + 8, hi[i], STEP) for i in range(3)]; G = np.stack(np.meshgrid(*ax, indexing="ij"), -1); S = G.shape[:3]
    free = m.open(G.reshape(-1, 3)).reshape(S); lab, _ = label(free, np.ones((3, 3, 3)))
    stops = []
    for e in m.ents:
        c = e.get("classname", "")
        if "origin" in e and (c.startswith(("info_player", "weapon_", "item_art", "item_armor", "item_health"))):
            o = np.array([float(v) for v in e["origin"].split()[:3]]); stops.append(o + (16, 16, 44) * np.array([not c.startswith("info")] * 2 + [True]))
    cells = np.argwhere(free); pos = G[free]
    near = lambda o: tuple(cells[np.argmin(((pos - o) ** 2).sum(1))])
    stops = [near(o) for o in stops]; main = np.bincount([lab[s] for s in stops]).argmax(); stops = list(dict.fromkeys(s for s in stops if lab[s] == main))
    room = distance_transform_edt(np.pad(free, 1))[1:-1, 1:-1, 1:-1]; cost = 1 + 6 / np.maximum(room, .5) ** 1.5
    N = [(i, j, k) for i in (-1, 0, 1) for j in (-1, 0, 1) for k in (-1, 0, 1) if (i, j, k) != (0, 0, 0)]
    seen = np.zeros(S)  # a way already flown costs more, so the tour goes round instead of back

    def reach(a):
        D, back, q = {a: 0.0}, {}, [(0.0, a)]
        while q:
            d, c = heapq.heappop(q)
            if d > D[c]: continue
            for v in N:
                t = (c[0] + v[0], c[1] + v[1], c[2] + v[2])
                if not all(0 <= t[i] < S[i] for i in range(3)) or not free[t] or lab[t] != main: continue
                x = d + math.hypot(v[0], v[1], v[2] * 1.8) * (cost[t] + seen[t])
                if x < D.get(t, 1e9): D[t] = x; back[t] = c; heapq.heappush(q, (x, t))
        return D, back

    at = max(stops, key=lambda s: room[s]); way, left = [at], [s for s in stops if s != at]; want = seconds * 330 / STEP
    while left and len(way) < want:
        D, back = reach(at); left = [s for s in left if s in D]
        if not left: break
        t = min(left, key=lambda s: abs(D[s] - 45)); leg = [t]  # neither next door nor across the map
        while leg[-1] != at: leg.append(back[leg[-1]])
        way += leg[::-1][1:]; at = t
        for c in leg:
            seen[tuple(slice(max(v - 3, 0), v + 4) for v in c)] += 1.2
        left = [s for s in left if math.dist(s, t) > 6 and min(math.dist(s, c) for c in leg) > 4]
    P = np.array([G[c] for c in way[:int(want)]], float)
    space = lambda q: map_coordinates(room, ((q - G[0, 0, 0]) / STEP).T, order=1, mode="nearest")
    for _ in range(900):  # pull the line tight and round, as long as it stays in the open and does not come near a wall
        Q = P.copy(); Q[1:-1] += .45 * (P[:-2] + P[2:] - 2 * P[1:-1])
        ok = (space(Q) >= np.minimum(space(P), 2.2) - 1e-6) & m.open(Q) & m.open((Q + np.roll(Q, 1, 0)) / 2) & m.open((Q + np.roll(Q, -1, 0)) / 2); P[ok] = Q[ok]
    s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(P, axis=0), axis=1))]; n = int(seconds * rate)
    u = np.linspace(0, 1, n); u = np.where(u < .04, u * u / .08, np.where(u > .96, .96 - (1 - u) ** 2 / .08 + .02 - .02, u - .02)); u = (u - u[0]) / (u[-1] - u[0])
    C = np.stack([np.interp(u * s[-1], s, P[:, i]) for i in range(3)], 1); raw = C.copy()
    C = gaussian_filter1d(C, rate * .22, axis=0, mode="nearest"); bad = ~m.open(C); C[bad] = raw[bad]; C = gaussian_filter1d(C, rate * .05, axis=0, mode="nearest")
    A = np.stack([np.interp(np.minimum(u * s[-1] + 260, s[-1]), s, P[:, i]) for i in range(3)], 1) - C
    flat = np.hypot(A[:, 0], A[:, 1]); keep = flat > 60; i = np.arange(n); yaw = np.interp(i, i[keep], np.unwrap(np.arctan2(A[keep, 1], A[keep, 0])))
    k = np.arange(0, n, max(1, int(rate / 6))); turn = np.radians(np.arange(-70, 71, 10)); far = np.arange(40, 680, 40)  # look where there is something to see, not at the wall beside
    a = yaw[k][:, None] + np.radians(np.arange(-100, 101, 10)); ray = C[k][:, None, None] + np.stack([np.cos(a), np.sin(a), 0 * a], -1)[:, :, None] * far[:, None]
    clear = (m.leaf[-1 - m.walk(ray.reshape(-1, 3), m.models["h"][0][0], m.np, m.nc)] != -2).reshape(a.shape + far.shape); deep = np.cumprod(clear, 2).sum(2) * 40.0
    see = np.stack([deep[:, i:i + 7].mean(1) for i in range(len(turn))], 1) - 260 * np.abs(turn); best = see[0]; back = []  # the seven rays around each choice, less for turning away from the way
    for row in see[1:]:
        step = best[None] - 500 * np.abs(turn[:, None] - turn[None]); back.append(step.argmax(1)); best = row + step.max(1)
    pick = [int(best.argmax())]
    for b in back[::-1]: pick.append(int(b[pick[-1]]))
    yaw = yaw + np.interp(i, k, turn[pick[::-1]])
    yaw = gaussian_filter1d(yaw, rate * .6, mode="nearest"); pitch = gaussian_filter1d(np.clip(-np.degrees(np.arctan2(A[:, 2], np.maximum(flat, 120))) * .6 + 4, -16, 22), rate * .5, mode="nearest")
    roll = gaussian_filter1d(np.clip(-np.degrees(np.gradient(yaw)) * rate * .07, -9, 9), rate * .3, mode="nearest")
    print(f"length {s[-1]:.0f}, speed {s[-1] / seconds:.0f}, in a wall {(~m.open(C)).sum()} of {n}, fastest turn {np.abs(np.degrees(np.gradient(yaw))).max() * rate:.0f} deg/s")
    return np.c_[C, pitch, np.degrees(yaw) % 360, roll]


def things(m):
    out = []
    for e in m.ents:
        c = e.get("classname", ""); o = [float(v) for v in e.get("origin", "0 0 0").split()[:3]]; f = int(float(e.get("spawnflags", 0))); mdl = None; k = 0
        if c in MODELS: mdl = f"progs/{MODELS[c]}.mdl"
        elif c.startswith("item_armor"): mdl, k = "progs/armor.mdl", dict(item_armor1=0, item_armor2=1).get(c, 2)
        elif c == "item_health": mdl = "maps/b_bh100.bsp" if f & 2 else "maps/b_bh10.bsp" if f & 1 else "maps/b_bh25.bsp"
        elif c in ("item_shells", "item_spikes", "item_rockets", "item_cells"): mdl = "maps/b_" + dict(item_shells="shell", item_spikes="nail", item_rockets="rock", item_cells="batt")[c] + ("1" if f & 1 else "0") + ".bsp"
        elif c in ("func_wall", "func_button", "func_illusionary", "func_plat", "func_train") and e.get("model", "").startswith("*"):
            mdl = e["model"]
            if c == "func_plat": b = m.models[int(mdl[1:])]; o[2] -= float(e.get("height", 0)) or b["hi"][2] - b["lo"][2] - 8
        if not mdl: continue
        if mdl[0] != "*" and not c.startswith("light"):  # an item falls to the floor
            z = o[2]; mid = 16 if mdl.startswith("maps") else 0
            while z > o[2] - 256 and m.walk(np.array([[o[0] + mid, o[1] + mid, z - 1]]), m.models["h"][0][0], m.np, m.nc)[0] != -1: z -= 1
            o[2] = z + (0 if mdl.startswith("maps") else 24)
        out += ["--model", mdl + (f"#{k}" if k else ""), *(f"{v:g}" for v in o), e.get("angle", "0"), "0"]
    return out


if __name__ == "__main__":
    m = Map(sys.argv[1]); np.savetxt(sys.argv[3], fly(m, float(sys.argv[2]), float(sys.argv[4]) if len(sys.argv) > 4 else 60), "%.3f")
    open(sys.argv[3] + ".args", "w").write("\n".join(things(m)))
