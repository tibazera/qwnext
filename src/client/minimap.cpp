#include "client/minimap.h"

#include <algorithm>
#include <cmath>
#include <limits>

namespace qw {
namespace {
struct Turned { float x, y, near; };  // across, down, and how close to the viewer
Turned turned(const MiniMapView& v, const float p[3]) {
    const float c = std::cos(v.yaw), s = std::sin(v.yaw), x = p[0] * c - p[1] * s, y = p[0] * s + p[1] * c;
    return {x, -(y * std::sin(v.tilt) + p[2] * std::cos(v.tilt)), p[2] * std::sin(v.tilt) - y * std::cos(v.tilt)};
}
void blend(float* px, const float rgb[3], float a) {  // premultiplied
    for (int k = 0; k < 3; k++) px[k] = rgb[k] * a + px[k] * (1 - a);
    px[3] = a + px[3] * (1 - a);
}
}  // namespace

MiniMapShape miniMapShape(const BspWorld& w) {
    MiniMapShape out;
    for (size_t mi = 0; mi < w.models.size(); mi++) {
        const BspWorld::Model& m = w.models[mi];
        for (uint32_t fi = m.firstFace; fi < m.firstFace + m.numFaces; fi++) {
            const WorldFace& f = w.faces[fi];
            int liquid = 0;
            if (f.texture >= 0) {
                const WorldTexture& t = w.textures[static_cast<size_t>(f.texture)];
                std::string name = t.name;
                for (char& c : name) c = c >= 'A' && c <= 'Z' ? static_cast<char>(c + 32) : c;
                if (t.item || name.rfind("sky", 0) == 0 || name == "trigger" || name == "clip") continue;
                if (!name.empty() && name[0] == '*') liquid = name.rfind("*lava", 0) == 0 ? 3 : name.rfind("*slime", 0) == 0 ? 2 : name.rfind("*tele", 0) == 0 ? 4 : 1;
            }
            for (uint32_t i = 0; i + 2 < f.indexCount; i += 3) {
                MiniMapShape::Tri t{};
                for (uint32_t k = 0; k < 3; k++) std::copy_n(w.vertices[w.indices[f.firstIndex + i + k]].pos, 3, t.p[k].begin());
                float len = 0;
                for (size_t k = 0; k < 3; k++) {
                    const size_t p = (k + 1) % 3, q = (k + 2) % 3;
                    t.normal[k] = (t.p[1][p] - t.p[0][p]) * (t.p[2][q] - t.p[0][q]) - (t.p[1][q] - t.p[0][q]) * (t.p[2][p] - t.p[0][p]);
                    len += t.normal[k] * t.normal[k];
                }
                if (!(len > 0)) continue;
                for (float& n : t.normal) n /= std::sqrt(len);
                t.liquid = liquid;
                out.tris.push_back(t);
            }
        }
    }
    if (!w.models.empty()) out.lines = w.creases.empty() ? worldCreases(w, w.models[0]) : w.creases[0];
    return out;
}

std::array<float, 2> MiniMapView::at(const float p[3]) const {
    const Turned t = turned(*this, p);
    return {0.5f + (t.x - mid[0]) * scale, 0.5f + (t.y - mid[1]) * scale};
}

float MiniMapView::turn(float yawDegrees) const {
    const float a = yawDegrees / 57.29578f + yaw;
    return std::atan2(std::cos(a), std::sin(a) * std::sin(tilt)) * 57.29578f;
}

MiniMapView miniMapView(const MiniMapShape& s, bool tilted, float turn, float lean) {
    MiniMapView v;
    if (tilted) v.yaw = (30 + turn) / 57.29578f, v.tilt = std::clamp(52 + lean, 20.0f, 90.0f) / 57.29578f;
    float lo[2] = {1e9f, 1e9f}, hi[2] = {-1e9f, -1e9f};
    for (const auto& t : s.tris)
        for (const auto& p : t.p) {
            const Turned q = turned(v, p.data());
            lo[0] = std::min(lo[0], q.x), hi[0] = std::max(hi[0], q.x), lo[1] = std::min(lo[1], q.y), hi[1] = std::max(hi[1], q.y);
        }
    if (s.tris.empty()) return v;
    for (int k = 0; k < 2; k++) v.mid[k] = (lo[k] + hi[k]) / 2;
    v.scale = 0.94f / std::max({hi[0] - lo[0], hi[1] - lo[1], 1.0f});
    v.mid[1] = hi[1] - 0.47f / v.scale;  // it stands at the bottom of its square
    return v;
}

Picture drawMiniMap(const MiniMapShape& s, const MiniMapView& v, uint32_t size) {
    const int n = static_cast<int>(size) * 2;  // drawn at twice the size, for smooth edges
    std::vector<float> img(static_cast<size_t>(n) * static_cast<size_t>(n) * 4);
    const float dir[3] = {-std::cos(v.tilt) * std::sin(v.yaw), -std::cos(v.tilt) * std::cos(v.yaw), std::sin(v.tilt)};  // towards the viewer
    struct Face { const MiniMapShape::Tri* t; float near, facing; };
    std::vector<Face> faces;
    std::vector<float> heights;
    for (const auto& t : s.tris) {
        const float facing = t.normal[0] * dir[0] + t.normal[1] * dir[1] + t.normal[2] * dir[2];
        if (facing < 0.02f) continue;  // the back of a wall or a ceiling: looked through
        float near = 0;
        for (const auto& p : t.p) near += turned(v, p.data()).near / 3;
        faces.push_back({&t, near, facing});
        if (t.normal[2] > 0.7f) heights.push_back((t.p[0][2] + t.p[1][2] + t.p[2][2]) / 3);
    }
    std::sort(faces.begin(), faces.end(), [](const Face& a, const Face& b) { return a.near < b.near; });
    std::sort(heights.begin(), heights.end());
    const float low = heights.empty() ? 0 : heights[heights.size() / 50], high = heights.empty() ? 1 : std::max(heights[heights.size() - 1 - heights.size() / 50], low + 64);
    static constexpr float kRamp[4][3] = {{0.09f, 0.13f, 0.18f}, {0.20f, 0.27f, 0.33f}, {0.42f, 0.49f, 0.53f}, {0.80f, 0.84f, 0.82f}};
    static constexpr float kLiquid[5][3] = {{}, {0.10f, 0.38f, 0.78f}, {0.35f, 0.60f, 0.08f}, {0.95f, 0.36f, 0.06f}, {0.62f, 0.35f, 0.95f}};
    for (const Face& f : faces) {
        const auto& t = *f.t;
        float x[3], y[3], z = 0;
        for (size_t k = 0; k < 3; k++) {
            const auto a = v.at(t.p[k].data());
            x[k] = a[0] * static_cast<float>(n), y[k] = a[1] * static_cast<float>(n), z += t.p[k][2] / 3;
        }
        const float h = std::clamp((z - low) / (high - low), 0.0f, 1.0f) * 3;
        const int step = std::min(static_cast<int>(h), 2);
        const bool floor = t.normal[2] > 0.7f;
        float rgb[3];
        for (int k = 0; k < 3; k++) {
            rgb[k] = kRamp[step][k] + (kRamp[step + 1][k] - kRamp[step][k]) * (h - static_cast<float>(step));
            if (!floor) rgb[k] *= 0.35f + 0.35f * std::fabs(t.normal[0]);
            if (t.liquid) rgb[k] = kLiquid[t.liquid][k];
        }
        const float alpha = t.liquid ? 0.55f : floor ? 0.84f : 0.62f;
        const float area = (x[1] - x[0]) * (y[2] - y[0]) - (y[1] - y[0]) * (x[2] - x[0]);
        if (std::fabs(area) < 1e-6f) continue;
        const auto edge = [&](int a, int b, float px, float py) { return ((x[b] - x[a]) * (py - y[a]) - (y[b] - y[a]) * (px - x[a])) / area; };
        const auto owns = [&](int a, int b) {  // a pixel right on the line of two triangles belongs to one of them
            const float dx = (x[b] - x[a]) * (area > 0 ? 1 : -1), dy = (y[b] - y[a]) * (area > 0 ? 1 : -1);
            return dy < 0 || (dy == 0 && dx > 0);
        };
        const bool own[3] = {owns(0, 1), owns(1, 2), owns(2, 0)};
        const auto in = [&](float e, bool o) { return e > 0 || (e == 0 && o); };
        for (int py = std::max(0, static_cast<int>(std::min({y[0], y[1], y[2]}))); py < std::min(n, static_cast<int>(std::max({y[0], y[1], y[2]})) + 1); py++)
            for (int px = std::max(0, static_cast<int>(std::min({x[0], x[1], x[2]}))); px < std::min(n, static_cast<int>(std::max({x[0], x[1], x[2]})) + 1); px++) {
                const float cx = static_cast<float>(px) + 0.5f, cy = static_cast<float>(py) + 0.5f;
                if (in(edge(0, 1, cx, cy), own[0]) && in(edge(1, 2, cx, cy), own[1]) && in(edge(2, 0, cx, cy), own[2])) blend(&img[(static_cast<size_t>(py) * static_cast<size_t>(n) + static_cast<size_t>(px)) * 4], rgb, alpha);
            }
    }
    static constexpr float kLine[3] = {0.80f, 0.97f, 0.88f};
    for (const auto& l : s.lines) {
        const auto a = v.at(&l[0]), b = v.at(&l[3]);
        const float dx = (b[0] - a[0]) * static_cast<float>(n), dy = (b[1] - a[1]) * static_cast<float>(n);
        const int steps = static_cast<int>(std::max(std::fabs(dx), std::fabs(dy)));
        for (int i = 0; i < steps; i++) {
            const float at = static_cast<float>(i) / static_cast<float>(steps);
            const int px = static_cast<int>(a[0] * static_cast<float>(n) + dx * at), py = static_cast<int>(a[1] * static_cast<float>(n) + dy * at);
            if (px >= 0 && py >= 0 && px < n && py < n) blend(&img[(static_cast<size_t>(py) * static_cast<size_t>(n) + static_cast<size_t>(px)) * 4], kLine, 0.34f);
        }
    }
    Picture out;
    out.w = out.h = size;
    out.rgba.resize(static_cast<size_t>(size) * size * 4);
    for (size_t py = 0; py < size; py++)
        for (size_t px = 0; px < size; px++) {
            float sum[4] = {};
            for (size_t j = 0; j < 4; j++)
                for (size_t k = 0; k < 4; k++) sum[k] += img[((py * 2 + j / 2) * size * 2 + px * 2 + j % 2) * 4 + k] / 4;
            uint8_t* o = &out.rgba[(py * size + px) * 4];
            for (int k = 0; k < 3; k++) o[k] = static_cast<uint8_t>(sum[3] > 0 ? std::min(sum[k] / sum[3], 1.0f) * 255 : 0);
            o[3] = static_cast<uint8_t>(std::min(sum[3], 1.0f) * 255);
        }
    return out;
}

Picture heatMap(const MiniMapView& v, const std::vector<std::array<float, 3>>& places, uint32_t size) {
    const int n = static_cast<int>(size), reach = std::max(1, n / 48);
    std::vector<float> heat(static_cast<size_t>(n) * static_cast<size_t>(n)), next(heat.size());
    for (const auto& p : places) {
        const auto a = v.at(p.data());
        const int x = static_cast<int>(a[0] * static_cast<float>(n)), y = static_cast<int>(a[1] * static_cast<float>(n));
        if (a[0] >= 0 && a[1] >= 0 && x < n && y < n) heat[static_cast<size_t>(y * n + x)]++;
    }
    for (int pass = 0; pass < 6; pass++) {  // three box blurs each way are near enough to a round one
        for (int a = 0; a < n; a++) {
            const auto at = [&](int k) { return static_cast<size_t>(pass % 2 ? k * n + a : a * n + k); };
            float sum = 0;
            for (int k = 0; k < reach && k < n; k++) sum += heat[at(k)];
            for (int k = 0; k < n; k++) {
                if (k + reach < n) sum += heat[at(k + reach)];
                next[at(k)] = std::max(sum, 0.0f) / static_cast<float>(2 * reach + 1);
                if (k - reach >= 0) sum -= heat[at(k - reach)];
            }
        }
        std::swap(heat, next);
    }
    std::vector<float> order;
    for (const float h : heat) if (h > 0.001f) order.push_back(h);
    Picture out;
    out.w = out.h = size;
    out.rgba.assign(heat.size() * 4, 0);
    if (order.empty()) return out;
    std::sort(order.begin(), order.end());
    const float top = order[order.size() - 1 - order.size() / 50];  // someone who stood still must not make the rest pale
    static constexpr float kRamp[5][3] = {{30, 70, 255}, {0, 200, 230}, {60, 230, 80}, {255, 225, 40}, {255, 50, 20}};
    for (size_t k = 0; k < heat.size(); k++) {
        const float h = std::sqrt(std::min(heat[k] / top, 1.0f)), at = h * 4;
        const int step = std::min(static_cast<int>(at), 3);
        for (size_t c = 0; c < 3; c++) out.rgba[k * 4 + c] = static_cast<uint8_t>(kRamp[step][c] + (kRamp[step + 1][c] - kRamp[step][c]) * (at - static_cast<float>(step)));
        out.rgba[k * 4 + 3] = static_cast<uint8_t>(215 * std::clamp((h - 0.08f) * 2.2f, 0.0f, 1.0f));
    }
    return out;
}

Picture miniMapCone(uint32_t size, float wide) {
    Picture out;
    out.w = out.h = size;
    out.rgba.assign(static_cast<size_t>(size) * size * 4, 255);
    const float half = static_cast<float>(size) / 2;
    for (uint32_t y = 0; y < size; y++)
        for (uint32_t x = 0; x < size; x++) {
            const float dx = static_cast<float>(x) + 0.5f - half, dy = half - static_cast<float>(y) - 0.5f, d = std::sqrt(dx * dx + dy * dy) / half;
            const float side = std::fabs(std::atan2(dx, dy)) * 57.29578f;
            out.rgba[(static_cast<size_t>(y) * size + x) * 4 + 3] = static_cast<uint8_t>(255 * std::clamp(1 - d, 0.0f, 1.0f) * std::clamp((wide - side) / 4 + (wide >= 180 ? 1.0f : 0.0f), 0.0f, 1.0f));
        }
    return out;
}

}  // namespace qw
