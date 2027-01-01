"""Pictures of a model (.mdl of the game or .md3) without the game: a small renderer, for icons and the catalogue."""
import struct
import cv2
import numpy as np
from skin_guide import read_mdl


def load_mdl(d):
    """(corners [3t, 3], uv [3t, 2], skins) of the first frame."""
    h = struct.unpack_from("<4si3f3ff3f8i", d)
    scale, move = np.array(h[2:5]), np.array(h[5:8])
    w, hgt, nv, nt = h[13:17]
    skins, st, tri = read_mdl(d)
    at = len_to_frames(d, h)
    kind, = struct.unpack_from("<i", d, at)
    at += 4
    if kind:
        n, = struct.unpack_from("<i", d, at)
        at += 12 + 4 * n
    v = np.frombuffer(d, np.uint8, nv * 4, at + 24).reshape(-1, 4)[:, :3] * scale + move
    uv = st[tri[:, 1:], 1:].astype(float)
    uv[..., 0] += ((tri[:, :1] == 0) & (st[tri[:, 1:], 0] != 0)) * (w / 2)
    return v[tri[:, 1:]].reshape(-1, 3), ((uv + .5) / (w, hgt)).reshape(-1, 2), skins


def len_to_frames(d, h):
    at = 84
    for _ in range(h[12]):
        group, = struct.unpack_from("<i", d, at)
        at += 4
        n = 1
        if group:
            n, = struct.unpack_from("<i", d, at)
            at += 4 + 4 * n
        at += n * h[13] * h[14]
    return at + h[15] * 12 + h[16] * 16


def load_md3(d, frame=0):
    h = struct.unpack_from("<9i", d, 72)
    surfaces, at, V, U = h[3], h[7], [], []
    for _ in range(surfaces):
        f, _, nv, nt, ot, _, ost, oxyz, end = struct.unpack_from("<10i", d, at + 68)[1:10]
        t = np.frombuffer(d, "<i4", nt * 3, at + ot)
        V.append(np.frombuffer(d, "<i2", f * nv * 4, at + oxyz).reshape(f, nv, 4)[min(frame, f - 1), :, :3][t] / 64.0)
        U.append(np.frombuffer(d, "<f4", nv * 2, at + ost).reshape(-1, 2)[t])
        at += end
    return np.concatenate(V), np.concatenate(U)


def view(V, U, tex, yaw, size, pitch=0.0, margin=1.06):
    """BGRA picture of `size` (w, h) of the model seen from `yaw` degrees, filling it."""
    W, H = size
    a, b = np.radians(yaw), np.radians(pitch)
    r = np.array([-np.sin(a), np.cos(a), 0])
    f = np.array([np.cos(a) * np.cos(b), np.sin(a) * np.cos(b), np.sin(b)])
    up = np.cross(f, r)
    X, Y, Z = V @ r, -(V @ up), V @ f
    k = min(W / max(np.ptp(X), 1e-3), H / max(np.ptp(Y), 1e-3)) / margin
    X = (X - (X.min() + X.max()) / 2) * k + W / 2
    Y = (Y - (Y.min() + Y.max()) / 2) * k + H / 2
    T = np.arange(len(V)).reshape(-1, 3)
    _, same = np.unique(V.round(2), axis=0, return_inverse=True)
    same = same.ravel()
    flat = np.cross(V[T[:, 1]] - V[T[:, 0]], V[T[:, 2]] - V[T[:, 0]])
    N = np.zeros((same.max() + 1, 3))
    for c in range(3):
        np.add.at(N, same[T[:, c]], flat)
    N = (N / (np.linalg.norm(N, axis=1, keepdims=True) + 1e-9))[same]
    out, deep = np.zeros((H, W, 4), np.float32), np.full((H, W), -1e9)
    th, tw = tex.shape[:2]
    key, fill = f * .6 - r * .45 + up * .65, -f * .3 + r * .8 + up * .4
    for t in T:
        x, y = X[t], Y[t]
        x0, x1, y0, y1 = int(max(0, x.min())), int(min(W - 1, x.max() + 1)), int(max(0, y.min())), int(min(H - 1, y.max() + 1))
        d = (y[1] - y[2]) * (x[0] - x[2]) + (x[2] - x[1]) * (y[0] - y[2])
        if x1 < x0 or y1 < y0 or abs(d) < 1e-9:
            continue
        gx, gy = np.meshgrid(np.arange(x0, x1 + 1), np.arange(y0, y1 + 1))
        A = ((y[1] - y[2]) * (gx - x[2]) + (x[2] - x[1]) * (gy - y[2])) / d
        B = ((y[2] - y[0]) * (gx - x[2]) + (x[0] - x[2]) * (gy - y[2])) / d
        C = 1 - A - B
        z = A * Z[t[0]] + B * Z[t[1]] + C * Z[t[2]]
        m = (A >= -1e-3) & (B >= -1e-3) & (C >= -1e-3) & (z > deep[y0:y1 + 1, x0:x1 + 1])
        if not m.any():
            continue
        deep[y0:y1 + 1, x0:x1 + 1][m] = z[m]
        w = np.stack([A[m], B[m], C[m]], 1)
        uv, n = w @ U[t], w @ N[t]
        n /= np.linalg.norm(n, axis=1, keepdims=True) + 1e-9
        n *= np.where(n @ f < 0, -1, 1)[:, None]
        light = .5 + .75 * np.clip(n @ key, 0, 1) + .3 * np.clip(n @ fill, 0, 1)
        c = tex[np.clip((uv[:, 1] * th).astype(int), 0, th - 1), np.clip((uv[:, 0] % 1.0 * tw).astype(int), 0, tw - 1)][:, :3] * light[:, None]
        out[y0:y1 + 1, x0:x1 + 1][m] = np.concatenate([c, np.full((len(c), 1), 255)], 1)
    return np.clip(out, 0, 255).astype(np.uint8)


def smooth_view(V, U, tex, yaw, size, pitch=0.0, over=3):
    p = view(V, U, tex, yaw, (size[0] * over, size[1] * over), pitch).astype(np.float32)
    p[..., :3] *= p[..., 3:] / 255
    p = cv2.resize(p, size, interpolation=cv2.INTER_AREA)
    p[..., :3] /= np.maximum(p[..., 3:] / 255, 1e-3)
    return np.clip(p, 0, 255).astype(np.uint8)
