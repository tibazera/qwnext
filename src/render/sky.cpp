#include "render/sky.h"

#include <algorithm>
#include <cmath>
#include <numeric>

namespace qw {

namespace {
uint32_t mix(uint32_t h) {
    h ^= h >> 16; h *= 0x7feb352du; h ^= h >> 15; h *= 0x846ca68bu; h ^= h >> 16;
    return h;
}
int wrap(int v, int n) { return ((v % n) + n) % n; }
uint32_t cellHash(int x, int y, int z, int n, uint32_t seed) {  // the lattice repeats every n cells
    return mix(static_cast<uint32_t>(wrap(x, n) + 97 * wrap(y, n) + 9973 * wrap(z, n)) + seed * 7919u);
}

// Round lumps: 1 at a random point in each cell, falling to 0 at one cell away (Worley noise, inverted).
struct Lumps {
    int n;
    std::vector<std::array<float, 3>> points;
    Lumps(int cells, uint32_t seed) : n(cells), points(static_cast<size_t>(cells) * cells * cells) {
        for (int z = 0; z < n; z++)
            for (int y = 0; y < n; y++)
                for (int x = 0; x < n; x++)
                    for (uint32_t k = 0; k < 3; k++)
                        points[x + n * (y + static_cast<size_t>(n) * z)][k] = static_cast<float>(cellHash(x, y, z, n, seed + k) & 0xffff) / 65536.0f;
    }
    float at(float u, float v, float w) const {
        const float p[3] = {u * n, v * n, w * n};
        const int c[3] = {static_cast<int>(p[0]), static_cast<int>(p[1]), static_cast<int>(p[2])};
        float best = 1;
        for (int z = c[2] - 1; z <= c[2] + 1; z++)
            for (int y = c[1] - 1; y <= c[1] + 1; y++)
                for (int x = c[0] - 1; x <= c[0] + 1; x++) {
                    const auto& o = points[wrap(x, n) + n * (wrap(y, n) + static_cast<size_t>(n) * wrap(z, n))];
                    const float d[3] = {x + o[0] - p[0], y + o[1] - p[1], z + o[2] - p[2]};
                    best = std::min(best, d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
                }
        return 1 - std::sqrt(best);
    }
};

// Perlin's gradient noise, about -1..1, repeating every n cells.
float gradientNoise(float u, float v, float w, int n, uint32_t seed) {
    const float p[3] = {u * n, v * n, w * n};
    const int c[3] = {static_cast<int>(p[0]), static_cast<int>(p[1]), static_cast<int>(p[2])};
    float f[3], s[3];
    for (int k = 0; k < 3; k++) { f[k] = p[k] - c[k]; s[k] = f[k] * f[k] * f[k] * (f[k] * (f[k] * 6 - 15) + 10); }
    float sum = 0;
    for (int i = 0; i < 8; i++) {
        const int o[3] = {i & 1, i >> 1 & 1, i >> 2};
        const uint32_t h = cellHash(c[0] + o[0], c[1] + o[1], c[2] + o[2], n, seed) % 12;  // one of the 12 edges of a cube
        const float d[3] = {f[0] - o[0], f[1] - o[1], f[2] - o[2]};
        const float a = h < 8 ? d[0] : d[1], b = h < 4 ? d[1] : d[2];
        const float g = (h & 1 ? -a : a) + (h & 2 ? -b : b);
        sum += g * (o[0] ? s[0] : 1 - s[0]) * (o[1] ? s[1] : 1 - s[1]) * (o[2] ? s[2] : 1 - s[2]);
    }
    return sum;
}

// Spreads the values evenly over 0..255 by their rank.
void spread(const std::vector<float>& v, uint8_t* out) {
    std::vector<uint32_t> order(v.size());
    std::iota(order.begin(), order.end(), 0u);
    std::sort(order.begin(), order.end(), [&](uint32_t a, uint32_t b) { return v[a] != v[b] ? v[a] < v[b] : a < b; });
    for (size_t i = 0; i < order.size(); i++) out[order[i] * size_t{2}] = static_cast<uint8_t>(i * 256 / order.size());
}
}  // namespace

std::vector<uint8_t> skyNoise() {
    constexpr int n = kSkyNoise;
    const Lumps big[3] = {{4, 11}, {8, 23}, {16, 37}}, small[2] = {{9, 53}, {18, 71}};
    std::vector<float> shape(static_cast<size_t>(n) * n * n), edge(shape.size());
    size_t i = 0;
    for (int z = 0; z < n; z++)
        for (int y = 0; y < n; y++)
            for (int x = 0; x < n; x++, i++) {
                const float u = (x + 0.5f) / n, v = (y + 0.5f) / n, w = (z + 0.5f) / n;
                const float lumps = big[0].at(u, v, w) * 0.625f + big[1].at(u, v, w) * 0.25f + big[2].at(u, v, w) * 0.125f;
                const float soft = gradientNoise(u, v, w, 3, 5) * 0.6f + gradientNoise(u, v, w, 7, 7) * 0.3f + gradientNoise(u, v, w, 15, 9) * 0.15f;
                shape[i] = lumps + soft * 0.75f;
                edge[i] = small[0].at(u, v, w) * 0.65f + small[1].at(u, v, w) * 0.35f;
            }
    std::vector<uint8_t> out(shape.size() * 2);
    spread(shape, out.data());
    spread(edge, out.data() + 1);
    return out;
}

std::array<uint32_t, 4> dyed(std::array<uint32_t, 4> tone, const std::array<float, 3>& rgb) {
    const float sum = rgb[0] + rgb[1] + rgb[2];
    if (sum <= 0) return tone;
    for (uint32_t& t : tone) {
        const float light = static_cast<float>((t & 255) + (t >> 8 & 255) + (t >> 16 & 255));
        uint32_t out = t & 0xff000000u;
        for (int k = 0; k < 3; k++) out |= static_cast<uint32_t>(std::min(255.0f, rgb[k] * light / sum + 0.5f)) << (8 * k);
        t = out;
    }
    return tone;
}

SkyTones skyTones(const WorldTexture& t, const std::array<uint8_t, 768>& pal) {
    SkyTones s;
    if (t.pixels.empty() || t.width < 2 || t.pixels.size() < static_cast<size_t>(t.width) * t.height) return s;
    struct Half { float mean[3] = {0, 0, 0}, bright[3] = {0, 0, 0}, light = 0; size_t count = 0; };
    auto look = [&](uint32_t from, uint32_t to, bool seeThrough) {
        std::vector<std::pair<float, uint8_t>> px;
        for (uint32_t y = 0; y < t.height; y++)
            for (uint32_t x = from; x < to; x++) {
                const uint8_t c = t.pixels[static_cast<size_t>(y) * t.width + x];
                if (seeThrough && !c) continue;
                px.push_back({pal[c * 3] * 0.3f + pal[c * 3 + 1] * 0.59f + pal[c * 3 + 2] * 0.11f, c});
            }
        std::sort(px.begin(), px.end(), [](const auto& a, const auto& b) { return a.first > b.first; });
        Half h;
        h.count = px.size();
        const size_t top = std::max<size_t>(1, px.size() / 7);
        for (size_t i = 0; i < px.size(); i++)
            for (int k = 0; k < 3; k++) {
                const float c = pal[px[i].second * 3 + k];
                h.mean[k] += c / static_cast<float>(px.size());
                if (i < top) h.bright[k] += c / static_cast<float>(top);
            }
        for (const auto& p : px) h.light += p.first / 255 / static_cast<float>(px.size());
        return h;
    };
    const uint32_t half = t.width / 2;
    Half front = look(0, half, true), back = look(half, t.width, false);
    s.cover = static_cast<float>(front.count) / static_cast<float>(static_cast<size_t>(half) * t.height);
    if (s.cover < 0.05f || front.light < 0.01f) {  // no clouds in front: those behind, if the sky there is more than stars
        if (back.light < 0.05f) return s;
        front = back;
        s.cover = 0.7f;
    }
    s.clouds = true;
    auto pack = [](const float* c, float a) {
        uint32_t v = static_cast<uint32_t>(std::lround(std::clamp(a, 0.0f, 1.0f) * 255)) << 24;
        for (int k = 0; k < 3; k++) v |= static_cast<uint32_t>(std::lround(std::clamp(c[k], 0.0f, 255.0f))) << (8 * k);
        return v;
    };
    s.tone = {pack(front.mean, s.cover), pack(front.bright, 1), pack(back.mean, 1), pack(back.bright, 1)};
    return s;
}

bool isSky(const std::string& name) {
    return name.size() >= 3 && (name[0] | 32) == 's' && (name[1] | 32) == 'k' && (name[2] | 32) == 'y';
}

bool hasHoles(const std::string& name) { return !name.empty() && name[0] == '{'; }

void cutHoles(const WorldTexture& t, Picture& p) {
    const bool known = t.width && t.height && t.pixels.size() >= size_t{t.width} * t.height;
    const auto solid = [&](uint32_t x, uint32_t y) { return t.pixels[size_t{y % t.height} * t.width + x % t.width] == 255 ? 0.f : 255.f; };
    uint64_t sum[3] = {0, 0, 0}, n = 0;
    for (uint32_t y = 0; y < p.h; y++)
        for (uint32_t x = 0; x < p.w; x++) {
            uint8_t* c = &p.rgba[(size_t{y} * p.w + x) * 4];
            c[3] = 255;
            if (!known) continue;
            // between the four texels around, so that a larger picture gets a smooth edge
            const float fx = (static_cast<float>(x) + .5f) * static_cast<float>(t.width) / static_cast<float>(p.w) + static_cast<float>(t.width) - .5f;
            const float fy = (static_cast<float>(y) + .5f) * static_cast<float>(t.height) / static_cast<float>(p.h) + static_cast<float>(t.height) - .5f;
            const auto ix = static_cast<uint32_t>(fx), iy = static_cast<uint32_t>(fy);
            const float u = fx - static_cast<float>(ix), v = fy - static_cast<float>(iy);
            c[3] = static_cast<uint8_t>((solid(ix, iy) * (1 - u) + solid(ix + 1, iy) * u) * (1 - v) + (solid(ix, iy + 1) * (1 - u) + solid(ix + 1, iy + 1) * u) * v + .5f);
            if (c[3] < 128) continue;
            for (size_t k = 0; k < 3; k++) sum[k] += c[k];
            n++;
        }
    for (size_t i = 0; n && i < p.rgba.size(); i += 4)
        if (p.rgba[i + 3] < 128)
            for (size_t k = 0; k < 3; k++) p.rgba[i + k] = static_cast<uint8_t>(sum[k] / n);
}

void skyAlpha(const WorldTexture& t, std::vector<uint8_t>& rgba) {
    uint64_t sum[3] = {0, 0, 0}, n = 0;
    auto through = [&](size_t i) { return i % t.width < t.width / 2 && !t.pixels[i]; };
    for (size_t i = 0; i < t.pixels.size(); i++)
        if (i % t.width < t.width / 2 && t.pixels[i]) {
            for (int k = 0; k < 3; k++) sum[k] += rgba[i * 4 + k];
            n++;
        }
    for (size_t i = 0; i < t.pixels.size(); i++) {
        rgba[i * 4 + 3] = through(i) ? 0 : 255;
        if (through(i) && n)
            for (int k = 0; k < 3; k++) rgba[i * 4 + k] = static_cast<uint8_t>(sum[k] / n);
    }
}

}  // namespace qw
