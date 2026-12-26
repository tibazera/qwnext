#include "world/lightmap.h"

#include <algorithm>
#include <cmath>
#include <numeric>

namespace qw {

float lightstyleScale(const std::string& pattern, double t) {
    if (pattern.empty()) return 1.0f;
    size_t i = static_cast<size_t>(std::max(0.0, t) * 10) % pattern.size();
    int v = std::clamp(pattern[i] - 'a', 0, 25);
    return v * 22 / 264.0f;  // Quake: ('m'-'a')*22 = 264 is normal light
}

static std::pair<uint32_t, uint32_t> compose(LightmapAtlas& a, const BspWorld& w, const std::array<float, 64>& scale, const std::array<float, 64>* old = nullptr) {
    uint32_t first = a.size, last = 0;
    for (size_t fi = 0; fi < w.faces.size(); fi++) {
        const WorldFace& f = w.faces[fi];
        if (!f.lmW) continue;
        if (old) {
            bool moved = false;
            for (int s = 0; s < 4 && f.lightofs >= 0 && f.styles[s] != 255; s++) moved |= f.styles[s] < 64 && scale[f.styles[s]] != (*old)[f.styles[s]];
            if (!moved) continue;
        }
        first = std::min<uint32_t>(first, a.facePos[fi][1]);
        last = std::max<uint32_t>(last, a.facePos[fi][1] + f.lmH);
        const size_t area = static_cast<size_t>(f.lmW) * f.lmH;
        for (size_t y = 0; y < f.lmH; y++)
            for (size_t x = 0; x < f.lmW; x++) {
                float sum[4] = {};  // grey last
                for (int s = 0; s < 4 && f.lightofs >= 0 && f.styles[s] != 255; s++) {
                    const size_t luxel = f.lightofs + s * area + y * f.lmW + x;
                    const float much = f.styles[s] < 64 ? scale[f.styles[s]] : 1.0f;
                    sum[3] += w.lighting[luxel] * much;
                    if (a.channels == 4) for (size_t k = 0; k < 3; k++) sum[k] += w.colors[luxel * 3 + k] * much;
                }
                uint8_t* out = &a.pixels[((a.facePos[fi][1] + y) * a.size + a.facePos[fi][0] + x) * a.channels];
                for (uint32_t k = 0; k < a.channels; k++) out[k] = static_cast<uint8_t>(std::min(255.0f, sum[4 - a.channels + k] + 0.5f));
            }
    }
    return {std::min(first, last), last};
}

LightmapAtlas buildLightmapAtlas(BspWorld& w, const std::array<float, 64>& scale) {
    std::vector<size_t> order(w.faces.size());
    std::iota(order.begin(), order.end(), 0);
    std::stable_sort(order.begin(), order.end(), [&](size_t a, size_t b) { return w.faces[a].lmH > w.faces[b].lmH; });

    // Shelf packing, tallest first, with a 1 luxel border so bilinear filtering does not bleed between faces.
    for (uint32_t size = 256; size <= 4096; size *= 2) {
        LightmapAtlas a;
        a.size = size;
        a.channels = w.colors.empty() ? 1 : 4;
        a.facePos.assign(w.faces.size(), {0, 0});
        uint32_t x = 0, y = 0, shelf = 0;
        bool fit = true;
        for (size_t fi : order) {
            const WorldFace& f = w.faces[fi];
            if (!f.lmW) continue;
            uint32_t fw = f.lmW + 1u, fh = f.lmH + 1u;
            if (x + fw > size) { x = 0; y += shelf; shelf = 0; }
            if (fw > size || y + fh > size) { fit = false; break; }
            a.facePos[fi] = {static_cast<uint16_t>(x), static_cast<uint16_t>(y)};
            x += fw; shelf = std::max(shelf, fh);
        }
        if (!fit) continue;
        a.pixels.assign(static_cast<size_t>(size) * size * a.channels, 0);
        compose(a, w, scale);
        for (size_t fi = 0; fi < w.faces.size(); fi++) {
            const WorldFace& f = w.faces[fi];
            if (!f.lmW) continue;
            // Each face owns a contiguous vertex run (one fan): first index is the fan centre, last is the final vertex.
            const uint32_t first = w.indices[f.firstIndex], last = w.indices[f.firstIndex + f.indexCount - 1];
            for (uint32_t v = first; v <= last; v++) {
                w.vertices[v].lm[0] = (a.facePos[fi][0] + w.vertices[v].lm[0]) / size;
                w.vertices[v].lm[1] = (a.facePos[fi][1] + w.vertices[v].lm[1]) / size;
            }
        }
        return a;
    }
    return {};
}

std::pair<uint32_t, uint32_t> updateLightmapAtlas(LightmapAtlas& a, const BspWorld& w, const std::array<float, 64>& scale, const std::array<float, 64>* old) {
    return a.size ? compose(a, w, scale, old) : std::pair<uint32_t, uint32_t>{0, 0};
}

static int column(float v) { return static_cast<int>(std::floor(std::clamp(v, -32768.0f, 32768.0f) / 128)); }

FloorLight::FloorLight(const BspWorld& w) {
    if (w.lighting.empty() || w.models.empty()) return;
    int x1 = -1000, y1 = -1000;
    x0_ = y0_ = 1000;
    for (uint32_t fi = w.models[0].firstFace; fi < w.models[0].firstFace + w.models[0].numFaces; fi++) {
        const WorldFace& f = w.faces[fi];
        if (!f.lmW) continue;
        for (uint32_t i = 0; i + 2 < f.indexCount; i += 3) {
            Tri t;
            for (int k = 0; k < 3; k++) {
                const WorldVertex& v = w.vertices[w.indices[f.firstIndex + i + k]];
                std::copy(v.pos, v.pos + 3, t.p[k]);
                std::copy(v.lm, v.lm + 2, t.lm[k]);
            }
            const float area = (t.p[1][0] - t.p[0][0]) * (t.p[2][1] - t.p[0][1]) - (t.p[1][1] - t.p[0][1]) * (t.p[2][0] - t.p[0][0]);
            if (std::fabs(area) < 0.01f) continue;  // a wall
            tris_.push_back(t);
            for (int k = 0; k < 3; k++) {
                x0_ = std::min(x0_, column(t.p[k][0])), x1 = std::max(x1, column(t.p[k][0]));
                y0_ = std::min(y0_, column(t.p[k][1])), y1 = std::max(y1, column(t.p[k][1]));
            }
        }
    }
    if (tris_.empty()) return;
    w_ = x1 - x0_ + 1, h_ = y1 - y0_ + 1;
    cells_.resize(static_cast<size_t>(w_) * h_);
    for (uint32_t i = 0; i < tris_.size(); i++) {
        const auto& p = tris_[i].p;
        const auto [ax, bx] = std::minmax({p[0][0], p[1][0], p[2][0]});
        const auto [ay, by] = std::minmax({p[0][1], p[1][1], p[2][1]});
        for (int y = column(ay); y <= column(by); y++)
            for (int x = column(ax); x <= column(bx); x++) cells_[static_cast<size_t>(y - y0_) * w_ + (x - x0_)].push_back(i);
    }
}

float FloorLight::at(const LightmapAtlas& a, const float* p) const {
    if (cells_.empty() || !a.size) return 1;
    const int x = column(p[0]) - x0_, y = column(p[1]) - y0_;
    if (x < 0 || y < 0 || x >= w_ || y >= h_) return 0;
    float best = -1e9f, u = 0, v = 0;
    for (const uint32_t i : cells_[static_cast<size_t>(y) * w_ + x]) {
        const Tri& t = tris_[i];
        const float ax = t.p[1][0] - t.p[0][0], ay = t.p[1][1] - t.p[0][1], bx = t.p[2][0] - t.p[0][0], by = t.p[2][1] - t.p[0][1];
        const float cx = p[0] - t.p[0][0], cy = p[1] - t.p[0][1], area = ax * by - ay * bx;
        const float s = (cx * by - cy * bx) / area, r = (ax * cy - ay * cx) / area;
        if (s < -0.001f || r < -0.001f || s + r > 1.001f) continue;
        const float z = t.p[0][2] + s * (t.p[1][2] - t.p[0][2]) + r * (t.p[2][2] - t.p[0][2]);
        if (z > p[2] + 1 || z <= best) continue;
        best = z;
        u = t.lm[0][0] + s * (t.lm[1][0] - t.lm[0][0]) + r * (t.lm[2][0] - t.lm[0][0]);
        v = t.lm[0][1] + s * (t.lm[1][1] - t.lm[0][1]) + r * (t.lm[2][1] - t.lm[0][1]);
    }
    if (best < -1e8f) return 0;
    const float px = std::clamp(u * a.size - 0.5f, 0.0f, a.size - 1.001f), py = std::clamp(v * a.size - 0.5f, 0.0f, a.size - 1.001f);
    const uint32_t ix = static_cast<uint32_t>(px), iy = static_cast<uint32_t>(py);
    const float fx = px - ix, fy = py - iy;
    const size_t n = a.channels, row = a.size * n;
    const uint8_t* l = &a.pixels[iy * row + ix * n + n - 1];  // the grey
    return ((l[0] * (1 - fx) + l[n] * fx) * (1 - fy) + (l[row] * (1 - fx) + l[row + n] * fx) * fy) / 128;
}

}  // namespace qw
