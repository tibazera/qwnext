// Quake camera to a Vulkan clip-space matrix. Quake axes: x forward, y left, z up; angles in degrees
// (pitch down positive, yaw left positive, roll). Vulkan clip: x right, y down, depth 0..1.
#pragma once
#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>

namespace qw {

using Mat4 = std::array<float, 16>;  // column-major, as GLSL expects

struct Camera {
    float origin[3] = {0, 0, 0};
    float angles[3] = {0, 0, 0};  // pitch, yaw, roll
    float fovX = 90;              // horizontal field of view, degrees
    float time = 0;               // seconds, animates water and sky
    float reach = 16384;          // how far it draws (r_farclip)
    bool wet = false;             // under water: effects outside it are the ones dimmed by its surface
};

// How a split screen is cut: side by side, one above the other (two views; four are always quarters), or the first view over
// the whole picture with the others in small windows on top of it, one under the other from a corner.
struct SplitLook {
    enum Kind { Beside, Small, Above } kind = Beside;
    bool left = false, top = false;  // the corner of the small windows
    float size = 0.25f;              // of a small window, as a part of the picture
};

// Where view k of n goes in a picture of w x h, as x y width height.
inline std::array<uint32_t, 4> viewPart(size_t k, size_t n, uint32_t w, uint32_t h, const SplitLook& look = {}) {
    if (n < 2 || w < 8 || h < 8) return {0, 0, w, h};
    if (look.kind == SplitLook::Small) {
        if (!k) return {0, 0, w, h};
        const uint32_t edge = h / 50, room = (h - edge * static_cast<uint32_t>(n)) / static_cast<uint32_t>(n - 1);
        const uint32_t ch = std::max(std::min(static_cast<uint32_t>(static_cast<float>(h) * std::clamp(look.size, 0.1f, 0.5f)), room), 1u), cw = std::max(static_cast<uint32_t>(static_cast<uint64_t>(ch) * w / h), 1u);
        const uint32_t down = edge + static_cast<uint32_t>(k - 1) * (ch + edge);
        return {look.left ? edge : w - edge - cw, look.top ? down : h - down - ch, cw, ch};
    }
    if (look.kind == SplitLook::Above && n == 2) {
        const uint32_t gap = 1 + h / 720, ch = (h - gap) / 2;
        return {0, k ? h - ch : 0, w, ch};
    }
    const uint32_t gap = 1 + h / 720, cw = (w - gap) / 2, ch = n > 2 ? (h - gap) / 2 : h;
    return {k % 2 ? w - cw : 0, k / 2 ? h - ch : 0, cw, ch};
}
// The same angle up and down in a part of another shape.
inline float partFov(float fovX, float whole, float part) {
    return std::atan(std::tan(fovX * 3.14159265358979f / 360) * part / whole) * 360 / 3.14159265358979f;
}

inline Mat4 mul(const Mat4& a, const Mat4& b) {
    Mat4 r{};
    for (int c = 0; c < 4; c++)
        for (int rr = 0; rr < 4; rr++)
            for (int k = 0; k < 4; k++) r[c * 4 + rr] += a[k * 4 + rr] * b[c * 4 + k];
    return r;
}

// Quake's AngleVectors: forward, right, up.
inline void angleVectors(const float a[3], float f[3], float r[3], float u[3]) {
    const float d = 3.14159265358979f / 180;
    float sp = std::sin(a[0] * d), cp = std::cos(a[0] * d), sy = std::sin(a[1] * d), cy = std::cos(a[1] * d),
          sr = std::sin(a[2] * d), cr = std::cos(a[2] * d);
    f[0] = cp * cy; f[1] = cp * sy; f[2] = -sp;
    r[0] = -sr * sp * cy + cr * sy; r[1] = -sr * sp * sy - cr * cy; r[2] = -sr * cp;
    u[0] = cr * sp * cy + sr * sy; u[1] = cr * sp * sy - sr * cy; u[2] = cr * cp;
}

inline Mat4 viewProjection(const Camera& c, float aspect) {
    const float zNear = 4, zFar = c.reach;
    float f[3], r[3], u[3];
    angleVectors(c.angles, f, r, u);
    auto dot = [](const float* a, const float* b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; };
    // View space: x = right, y = down, z = forward (Vulkan-friendly, no flip needed later).
    Mat4 view = {r[0], -u[0], f[0], 0, r[1], -u[1], f[1], 0, r[2], -u[2], f[2], 0,
                 -dot(r, c.origin), dot(u, c.origin), -dot(f, c.origin), 1};
    const float tx = std::tan(c.fovX * 3.14159265358979f / 360), ty = tx / aspect;
    // Reversed-free standard depth: z_ndc = far*(z-near)/((far-near)*z).
    Mat4 proj = {1 / tx, 0, 0, 0, 0, 1 / ty, 0, 0, 0, 0, zFar / (zFar - zNear), 1, 0, 0, -zNear * zFar / (zFar - zNear), 0};
    return mul(proj, view);
}

// The way back, for an eye at the middle of the world: a point of the picture (-1 to 1) and its depth, to a point of the world
// (to be divided by its last number).
inline Mat4 fromPicture(const Camera& c, float aspect) {
    const float zNear = 4, zFar = c.reach;
    float f[3], r[3], u[3];
    angleVectors(c.angles, f, r, u);
    const float tx = std::tan(c.fovX * 3.14159265358979f / 360), ty = tx / aspect;
    const float a = zFar / (zFar - zNear), b = -zNear * zFar / (zFar - zNear);  // depth = a + b / distance
    return {r[0] * tx, r[1] * tx, r[2] * tx, 0, -u[0] * ty, -u[1] * ty, -u[2] * ty, 0, 0, 0, 0, 1 / b, f[0], f[1], f[2], -a / b};
}

// fov_natural (wide.frag): from the flat picture to the Panini one. d: 0 = flat, 1 = all of it.
struct Wide {
    float d = 0, tx = 1, edge = 1;
    Wide(float strength, float fovX) : d(strength), tx(std::tan(fovX * 3.14159265358979f / 360)) {
        const float c = 1 / std::sqrt(1 + tx * tx);
        edge = (d + 1) * tx * c / (d + c);
    }
    float zoom() const { return tx / edge; }  // how much larger the middle gets
    // u, v: tangents to the right and up. They become places in the picture, -1 to 1 across it; v on the scale of u.
    void place(float& u, float& v) const {
        const float c = 1 / std::sqrt(1 + u * u), s = (d + 1) / (d + c);
        u = s * u * c / edge;
        v = s * v * c / edge;
    }
};

}  // namespace qw
