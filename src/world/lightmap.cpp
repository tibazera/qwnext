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

static void compose(LightmapAtlas& a, const BspWorld& w, const std::array<float, 64>& scale) {
    for (size_t fi = 0; fi < w.faces.size(); fi++) {
        const WorldFace& f = w.faces[fi];
        if (!f.lmW) continue;
        const size_t area = static_cast<size_t>(f.lmW) * f.lmH;
        for (size_t y = 0; y < f.lmH; y++)
            for (size_t x = 0; x < f.lmW; x++) {
                float sum = 0;
                for (int s = 0; s < 4 && f.lightofs >= 0 && f.styles[s] != 255; s++)
                    sum += w.lighting[f.lightofs + s * area + y * f.lmW + x] * (f.styles[s] < 64 ? scale[f.styles[s]] : 1.0f);
                a.pixels[(a.facePos[fi][1] + y) * a.size + a.facePos[fi][0] + x] =
                    static_cast<uint8_t>(std::min(255.0f, sum + 0.5f));
            }
    }
}

LightmapAtlas buildLightmapAtlas(BspWorld& w, const std::array<float, 64>& scale) {
    std::vector<size_t> order(w.faces.size());
    std::iota(order.begin(), order.end(), 0);
    std::stable_sort(order.begin(), order.end(), [&](size_t a, size_t b) { return w.faces[a].lmH > w.faces[b].lmH; });

    // Shelf packing, tallest first, with a 1 luxel border so bilinear filtering does not bleed between faces.
    for (uint32_t size = 256; size <= 4096; size *= 2) {
        LightmapAtlas a;
        a.size = size;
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
        a.pixels.assign(static_cast<size_t>(size) * size, 0);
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

void updateLightmapAtlas(LightmapAtlas& a, const BspWorld& w, const std::array<float, 64>& scale) {
    if (a.size) compose(a, w, scale);
}

}  // namespace qw
