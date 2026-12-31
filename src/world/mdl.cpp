#include "world/mdl.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstring>
#include <map>
#include <numeric>
#include <set>
#include <unordered_map>
#include <utility>

namespace qw {

namespace {
struct Rd {
    const std::vector<uint8_t>& d;
    size_t p = 0;
    bool ok = true;
    bool have(size_t n) { if (p + n > d.size() || p + n < p) ok = false; return ok; }
    int32_t i32() {
        if (!have(4)) return 0;
        int32_t v = static_cast<int32_t>(d[p] | d[p + 1] << 8 | d[p + 2] << 16 | static_cast<uint32_t>(d[p + 3]) << 24);
        p += 4;
        return v;
    }
    float f32() { int32_t v = i32(); float f; std::memcpy(&f, &v, 4); return f; }
    void skip(size_t n) { if (have(n)) p += n; }
};
}  // namespace

std::optional<std::vector<uint8_t>> loadPcxSkin(const std::vector<uint8_t>& data, uint32_t w, uint32_t h) {
    if (data.size() < 128 || data[0] != 0x0a || data[2] != 1 || data[3] != 8 || data[65] != 1) return std::nullopt;
    auto u16 = [&](size_t o) { return uint32_t(data[o] | data[o + 1] << 8); };
    const uint32_t xmin = u16(4), ymin = u16(6), xmax = u16(8), ymax = u16(10), stride = u16(66);
    if (xmax < xmin || ymax < ymin || xmax >= 320 || ymax >= 200) return std::nullopt;
    const uint32_t pw = xmax - xmin + 1, ph = ymax - ymin + 1;
    if (stride < pw) return std::nullopt;
    std::vector<uint8_t> out(size_t(w) * h, 0);
    size_t at = 128;
    for (uint32_t y = 0; y < ph; y++)
        for (uint32_t x = 0; x < stride;) {  // RLE runs may cross into the padding; each row is decoded to its stride
            if (at >= data.size()) return std::nullopt;
            uint8_t c = data[at++];
            uint32_t run = 1;
            if ((c & 0xc0) == 0xc0) {
                run = c & 0x3f;
                if (at >= data.size()) return std::nullopt;
                c = data[at++];
            }
            for (; run && x < stride; run--, x++)
                if (x < pw && x < w && y < h) out[size_t(y) * w + x] = c;
        }
    return out;
}

std::optional<MdlModel> loadMd3(const std::vector<uint8_t>& data, std::string& skinFile) {
    Rd r{data};
    auto at = [&](size_t p, const char* id) { return p + 108 <= data.size() && std::memcmp(&data[p], id, 4) == 0; };
    if (!at(0, "IDP3")) return std::nullopt;
    r.p = 4;
    if (r.i32() != 15) return std::nullopt;
    r.skip(64);
    MdlModel m;
    m.flags = static_cast<uint32_t>(r.i32()) & ~kMdlSpriteFlag;
    const int32_t frames = r.i32();
    r.skip(4);  // tags
    const int32_t surfaces = r.i32();
    r.skip(4 + 4 + 4);  // skins, frames and tags offsets
    size_t surface = static_cast<uint32_t>(r.i32());
    if (frames < 1 || frames > 1024 || surfaces < 1 || surfaces > 32) return std::nullopt;
    std::vector<std::vector<MdlVertex>> poses(static_cast<size_t>(frames));
    size_t total = 0;
    skinFile.clear();
    for (int32_t s = 0; s < surfaces; s++) {
        if (!at(surface, "IDP3")) return std::nullopt;
        r.p = surface + 72;
        const int32_t n = r.i32(), shaders = r.i32(), verts = r.i32(), tris = r.i32();
        const size_t triPos = surface + static_cast<uint32_t>(r.i32()), shaderPos = surface + static_cast<uint32_t>(r.i32()),
                     stPos = surface + static_cast<uint32_t>(r.i32()), xyzPos = surface + static_cast<uint32_t>(r.i32());
        surface += static_cast<uint32_t>(r.i32());
        if (n != frames || verts < 1 || verts > 65536 || tris < 1 || tris > 65536) return std::nullopt;
        if ((total += static_cast<size_t>(tris) * 3 * static_cast<size_t>(frames)) > size_t{1} << 24) return std::nullopt;  // a small file must not ask for gigabytes
        r.p = triPos;
        if (!r.have(static_cast<size_t>(tris) * 12)) return std::nullopt;
        r.p = stPos;
        if (!r.have(static_cast<size_t>(verts) * 8)) return std::nullopt;
        r.p = xyzPos;
        if (!r.have(static_cast<size_t>(verts) * 8 * static_cast<size_t>(frames))) return std::nullopt;
        if (skinFile.empty() && shaders > 0 && shaderPos + 64 <= data.size())
            skinFile.assign(reinterpret_cast<const char*>(&data[shaderPos]), strnlen(reinterpret_cast<const char*>(&data[shaderPos]), 64));
        for (int32_t c = 0; c < tris * 3; c++) {
            r.p = triPos + static_cast<size_t>(c) * 4;
            const int32_t v = r.i32();
            if (v < 0 || v >= verts) return std::nullopt;
            MdlVertex out;
            r.p = stPos + static_cast<size_t>(v) * 8;
            out.st[0] = r.f32();
            out.st[1] = r.f32();
            for (int32_t f = 0; f < frames; f++) {
                const uint8_t* q = &data[xyzPos + (static_cast<size_t>(f) * static_cast<size_t>(verts) + static_cast<size_t>(v)) * 8];
                for (int k = 0; k < 3; k++) out.pos[k] = static_cast<int16_t>(q[2 * k] | q[2 * k + 1] << 8) / 64.0f;
                poses[static_cast<size_t>(f)].push_back(out);
            }
        }
    }
    m.skinWidth = m.skinHeight = 1;
    m.skin = {15};  // white, until its picture is found
    m.vertsPerPose = static_cast<uint32_t>(poses[0].size());
    for (int32_t f = 0; f < frames; f++) {
        m.poses.insert(m.poses.end(), poses[static_cast<size_t>(f)].begin(), poses[static_cast<size_t>(f)].end());
        m.frameFirstPose.push_back(static_cast<uint32_t>(f));
        m.frameNumPoses.push_back(1);
        m.frameTimes.emplace_back();
    }
    return m;
}

std::optional<std::vector<MdlModel>> loadSprFrames(const std::vector<uint8_t>& data) {
    Rd r{data};
    if (data.size() < 36 || std::memcmp(data.data(), "IDSP", 4) != 0) return std::nullopt;
    r.p = 4;
    if (r.i32() != 1) return std::nullopt;
    r.skip(4 + 4 + 8);  // type (only parallel is drawn), radius, max width and height
    const int32_t numFrames = r.i32();
    r.skip(8);  // beam length, synctype
    if (!r.ok || numFrames < 1 || numFrames > 1024) return std::nullopt;
    std::vector<MdlModel> out;
    auto picture = [&](bool keep) -> bool {
        const int32_t ox = r.i32(), oy = r.i32(), w = r.i32(), h = r.i32();
        if (!r.ok || w <= 0 || h <= 0 || w > 4096 || h > 4096 || r.p + size_t(w) * h > data.size()) return false;
        if (keep) {
            MdlModel m;
            m.flags = kMdlSpriteFlag;
            m.skinWidth = static_cast<uint32_t>(w);
            m.skinHeight = static_cast<uint32_t>(h);
            m.skin.assign(data.begin() + static_cast<std::ptrdiff_t>(r.p), data.begin() + static_cast<std::ptrdiff_t>(r.p + size_t(w) * h));
            const float left = static_cast<float>(ox), right = left + static_cast<float>(w), up = static_cast<float>(oy), down = up - static_cast<float>(h);
            const MdlVertex c[4] = {{{0, -left, up}, {0, 0}}, {{0, -right, up}, {float(w), 0}}, {{0, -right, down}, {float(w), float(h)}},
                                    {{0, -left, down}, {0, float(h)}}};
            m.poses = {c[0], c[1], c[2], c[0], c[2], c[3]};
            m.vertsPerPose = 6;
            m.frameFirstPose = {0};
            m.frameNumPoses = {1};
            m.frameTimes = {{}};
            out.push_back(std::move(m));
        }
        r.p += size_t(w) * h;
        return true;
    };
    for (int32_t f = 0; f < numFrames; f++) {
        const int32_t type = r.i32();
        if (!r.ok) return std::nullopt;
        if (type == 0) {
            if (!picture(true)) return std::nullopt;
        } else {
            const int32_t n = r.i32();
            if (!r.ok || n < 1 || n > 1024) return std::nullopt;
            r.skip(4 * size_t(n));  // intervals
            for (int32_t i = 0; i < n; i++)
                if (!picture(i == 0)) return std::nullopt;
        }
    }
    return out;
}

std::optional<MdlModel> loadMdl(const std::vector<uint8_t>& data) {
    Rd r{data};
    if (data.size() < 84 || std::memcmp(data.data(), "IDPO", 4) != 0) return std::nullopt;
    r.p = 4;
    if (r.i32() != 6) return std::nullopt;
    float scale[3], translate[3];
    for (float& v : scale) v = r.f32();
    for (float& v : translate) v = r.f32();
    r.skip(4 + 12);  // radius, eye position
    const int32_t numSkins = r.i32(), sw = r.i32(), sh = r.i32(), nv = r.i32(), nt = r.i32(), nf = r.i32();
    r.skip(4);  // synctype
    const int32_t flags = r.i32();
    r.skip(4);  // size
    if (!r.ok || numSkins < 1 || sw <= 0 || sh <= 0 || sw > 4096 || sh > 4096 || nv <= 0 || nv > 65536 || nt <= 0 ||
        nt > 65536 || nf <= 0 || nf > 4096)
        return std::nullopt;
    MdlModel m;
    m.flags = static_cast<uint32_t>(flags);
    m.skinWidth = static_cast<uint32_t>(sw);
    m.skinHeight = static_cast<uint32_t>(sh);
    const size_t skinBytes = static_cast<size_t>(sw) * sh;
    for (int32_t s = 0; s < numSkins; s++) {
        int32_t type = r.i32();
        int32_t count = 1;
        if (type != 0) {
            count = r.i32();
            if (count <= 0 || count > 256) return std::nullopt;
            r.skip(static_cast<size_t>(count) * 4);
        }
        if (!r.have(skinBytes * count)) return std::nullopt;
        (s == 0 ? m.skin : m.moreSkins.emplace_back()).assign(data.begin() + r.p, data.begin() + r.p + skinBytes);
        r.p += skinBytes * count;
    }
    struct St { int32_t onseam, s, t; };
    std::vector<St> st(nv);
    for (St& v : st) { v.onseam = r.i32(); v.s = r.i32(); v.t = r.i32(); }
    struct Tri { int32_t front, v[3]; };
    std::vector<Tri> tris(nt);
    for (Tri& t : tris) {
        t.front = r.i32();
        for (int32_t& v : t.v) { v = r.i32(); if (v < 0 || v >= nv) return std::nullopt; }
    }
    if (!r.ok) return std::nullopt;
    m.vertsPerPose = static_cast<uint32_t>(nt) * 3;

    auto readPose = [&]() {
        r.skip(8 + 16);  // bboxmin, bboxmax, name
        if (!r.have(static_cast<size_t>(nv) * 4)) return false;
        const uint8_t* v = data.data() + r.p;
        for (const Tri& t : tris)
            for (int k = 0; k < 3; k++) {
                const uint8_t* pv = v + t.v[k] * 4;
                MdlVertex out;
                for (int a = 0; a < 3; a++) out.pos[a] = scale[a] * pv[a] + translate[a];
                const St& s = st[t.v[k]];
                out.st[0] = static_cast<float>(s.s) + (!t.front && s.onseam ? static_cast<float>(sw / 2) : 0.0f) + 0.5f;
                out.st[1] = static_cast<float>(s.t) + 0.5f;
                m.poses.push_back(out);
            }
        r.p += static_cast<size_t>(nv) * 4;
        return true;
    };
    for (int32_t f = 0; f < nf; f++) {
        int32_t type = r.i32();
        m.frameFirstPose.push_back(static_cast<uint32_t>(m.poses.size() / m.vertsPerPose));
        if (type == 0) {
            if (!readPose()) return std::nullopt;
            m.frameNumPoses.push_back(1);
            m.frameTimes.emplace_back();
        } else {
            int32_t n = r.i32();
            if (n <= 0 || n > 256) return std::nullopt;
            r.skip(8);  // group bboxmin, bboxmax
            std::vector<float> times(n);
            for (float& t : times) t = r.f32();
            for (int32_t i = 0; i < n; i++)
                if (!readPose()) return std::nullopt;
            m.frameNumPoses.push_back(static_cast<uint32_t>(n));
            m.frameTimes.push_back(std::move(times));
        }
        if (!r.ok) return std::nullopt;
    }
    padSkin(m, m.skin);
    for (auto& s : m.moreSkins) padSkin(m, s);
    return m;
}

void padSkin(const MdlModel& m, std::vector<uint8_t>& skin) {
    const int w = static_cast<int>(m.skinWidth), h = static_cast<int>(m.skinHeight);
    if (skin.size() != static_cast<size_t>(w) * h) return;
    std::vector<uint8_t> used(skin.size());
    std::vector<int> queue;
    size_t work = 0;
    auto take = [&](int i) { if (!used[i]) { used[i] = 1; queue.push_back(i); } };
    const size_t corners = m.indices.empty() ? m.vertsPerPose : m.indices.size();
    const auto corner = [&](size_t i) { return m.poses[m.indices.empty() ? i : m.indices[i]].st; };
    for (size_t t = 0; t + 2 < corners; t += 3) {
        const float *a = corner(t), *b = corner(t + 1), *c = corner(t + 2);
        auto range = [&](int k, int size, int& lo, int& hi) {
            lo = static_cast<int>(std::clamp(std::min({a[k], b[k], c[k]}) - 1, 0.0f, size - 1.0f));
            hi = static_cast<int>(std::clamp(std::max({a[k], b[k], c[k]}) + 1, 0.0f, size - 1.0f));
        };
        int x0, x1, y0, y1;
        range(0, w, x0, x1);
        range(1, h, y0, y1);
        if ((work += static_cast<size_t>(x1 - x0 + 1) * (y1 - y0 + 1)) > size_t{1} << 25) return;  // a hostile file: no padding
        const float side = (b[0] - a[0]) * (c[1] - a[1]) < (b[1] - a[1]) * (c[0] - a[0]) ? -1.0f : 1.0f;
        for (int y = y0; y <= y1; y++)
            for (int x = x0; x <= x1; x++) {
                bool in = true;  // its middle inside the triangle or within 3/4 of a texel of it
                for (const auto& [p, q] : {std::pair{a, b}, std::pair{b, c}, std::pair{c, a}}) {
                    const float ex = q[0] - p[0], ey = q[1] - p[1];
                    in &= side * (ex * (y + 0.5f - p[1]) - ey * (x + 0.5f - p[0])) >= -0.75f * std::hypot(ex, ey);
                }
                if (in) take(y * w + x);
            }
    }
    for (size_t at = 0; at < queue.size(); at++) {  // spreads one texel at a time, so the nearest comes first
        const int i = queue[at], x = i % w, y = i / w;
        for (const auto& [ok, j] : {std::pair{x > 0, i - 1}, std::pair{x + 1 < w, i + 1}, std::pair{y > 0, i - w}, std::pair{y + 1 < h, i + w}})
            if (ok && !used[j]) { skin[j] = skin[i]; take(j); }
    }
}

void packNormal(const float n[3], float out[2]) {
    const float sum = std::fabs(n[0]) + std::fabs(n[1]) + std::fabs(n[2]);
    out[0] = out[1] = 0;
    if (!(sum > 0)) return;
    const float x = n[0] / sum, y = n[1] / sum;
    out[0] = n[2] >= 0 ? x : (1 - std::fabs(y)) * (x >= 0 ? 1.0f : -1.0f);
    out[1] = n[2] >= 0 ? y : (1 - std::fabs(x)) * (y >= 0 ? 1.0f : -1.0f);
}

void unpackNormal(const float in[2], float n[3]) {
    n[2] = 1 - std::fabs(in[0]) - std::fabs(in[1]);
    const float t = std::max(-n[2], 0.0f);
    for (int k = 0; k < 2; k++) n[k] = in[k] + (in[k] >= 0 ? -t : t);
    const float len = std::sqrt(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]);
    for (int k = 0; k < 3; k++) n[k] /= len;
}

// One normal for each place, whatever the skin does there, so a hull pushed along them has no holes.
static void findNormals(MdlModel& m) {
    const uint32_t n = m.vertsPerPose;
    std::vector<uint64_t> key(n, 1469598103934665603u);
    for (size_t p = 0; p < m.poses.size(); p++) {
        uint32_t bits[3];
        std::memcpy(bits, m.poses[p].pos, sizeof bits);
        for (const uint32_t b : bits) key[p % n] = (key[p % n] ^ b) * 1099511628211u, key[p % n] ^= key[p % n] >> 29;
    }
    std::unordered_map<uint64_t, uint32_t> seen;
    std::vector<uint32_t> place(n);
    for (uint32_t i = 0; i < n; i++) place[i] = seen.try_emplace(key[i], static_cast<uint32_t>(seen.size())).first->second;
    std::vector<std::array<float, 3>> sum(seen.size());
    float side = 0;
    for (size_t p = 0; p < m.poses.size(); p += n) {
        std::fill(sum.begin(), sum.end(), std::array<float, 3>{});
        double volume = 0, mid[3] = {};  // from the middle: around the origin an open model (a weapon in hand) can come out inside out
        for (uint32_t i = 0; i < n; i++)
            for (int k = 0; k < 3; k++) mid[k] += double(m.poses[p + i].pos[k]) / n;
        for (size_t t = 0; t + 2 < m.indices.size(); t += 3) {
            const float *a = m.poses[p + m.indices[t]].pos, *b = m.poses[p + m.indices[t + 1]].pos, *c = m.poses[p + m.indices[t + 2]].pos;
            const float u[3] = {b[0] - a[0], b[1] - a[1], b[2] - a[2]}, v[3] = {c[0] - a[0], c[1] - a[1], c[2] - a[2]};
            const float cross[3] = {u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]};
            volume += (a[0] - mid[0]) * cross[0] + (a[1] - mid[1]) * cross[1] + (a[2] - mid[2]) * cross[2];
            for (int q = 0; q < 3; q++)
                for (int k = 0; k < 3; k++) sum[place[m.indices[t + q]]][k] += cross[k];
        }
        if (side == 0) side = volume < 0 ? -1.0f : 1.0f;  // whichever way round the triangles go, outwards
        for (uint32_t i = 0; i < n; i++) {
            const std::array<float, 3>& s = sum[place[i]];
            const float out[3] = {s[0] * side, s[1] * side, s[2] * side};
            packNormal(out, m.poses[p + i].normal);
        }
    }
}

void weld(MdlModel& m) {
    const uint32_t n = m.vertsPerPose;
    if (!n || !m.indices.empty() || m.poses.size() % n) return;
    std::vector<uint64_t> key(n, 1469598103934665603u);  // of a corner's whole life: FNV over its bits in every pose
    for (size_t p = 0; p < m.poses.size(); p++) {
        uint32_t bits[5];
        std::memcpy(bits, &m.poses[p], sizeof bits);
        for (const uint32_t b : bits) key[p % n] = (key[p % n] ^ b) * 1099511628211u, key[p % n] ^= key[p % n] >> 29;
    }
    std::unordered_map<uint64_t, uint32_t> seen;
    std::vector<uint32_t> keep;
    m.indices.reserve(n);
    for (uint32_t i = 0; i < n; i++) {
        const auto [it, fresh] = seen.try_emplace(key[i], static_cast<uint32_t>(keep.size()));
        if (fresh) keep.push_back(i);
        m.indices.push_back(it->second);
    }
    size_t out = 0;
    for (size_t p = 0; p < m.poses.size(); p += n)
        for (const uint32_t i : keep) m.poses[out++] = m.poses[p + i];
    m.poses.resize(out);
    m.poses.shrink_to_fit();
    m.vertsPerPose = static_cast<uint32_t>(keep.size());
    findNormals(m);
}

// Keeps the triangles for which FITS(its first corner) holds.
template <class F>
static void keepTriangles(MdlModel& m, F&& fits) {
    std::vector<uint32_t> keep;
    for (uint32_t i = 0; i + 2 < m.vertsPerPose; i += 3)
        if (fits(i)) keep.insert(keep.end(), {i, i + 1, i + 2});
    std::vector<MdlVertex> left;
    for (size_t p = 0; p + m.vertsPerPose <= m.poses.size() && m.vertsPerPose; p += m.vertsPerPose)
        for (const uint32_t i : keep) left.push_back(m.poses[p + i]);
    m.vertsPerPose = static_cast<uint32_t>(keep.size());
    m.poses = std::move(left);
}

void dropFlash(MdlModel& m) {
    const uint32_t n = m.vertsPerPose;
    if (n < 6 || !m.indices.empty() || m.poses.size() < 2 * size_t{n}) return;
    std::vector<uint32_t> part(n);  // union-find over corners at the same place
    std::iota(part.begin(), part.end(), 0u);
    const auto root = [&](uint32_t i) { while (part[i] != i) i = part[i] = part[part[i]]; return i; };
    std::map<std::array<float, 3>, uint32_t> at;
    for (uint32_t i = 0; i < n; i++) {
        const auto& p = m.poses[i].pos;
        part[root(i)] = root(at.try_emplace({p[0], p[1], p[2]}, i).first->second);
        if (i % 3) part[root(i)] = root(i - i % 3);
    }
    std::map<uint32_t, std::pair<double, uint32_t>> moved;  // of each part, how far its middle goes when the shot begins; its corners
    for (uint32_t i = 0; i < n; i++) moved[root(i)].first += m.poses[n + i].pos[0] - m.poses[i].pos[0], moved[root(i)].second++;
    const auto gun = std::max_element(moved.begin(), moved.end(), [](const auto& a, const auto& b) { return a.second.second < b.second.second; });
    std::set<uint32_t> flash;
    for (const auto& [r, by] : moved) if (by.first / by.second - gun->second.first / gun->second.second > 12) flash.insert(r);
    if (!flash.empty()) keepTriangles(m, [&](uint32_t i) { return !flash.contains(root(i)); });
}

void dropFullbright(MdlModel& m) {
    auto lit = [&](const MdlVertex& v) {
        const auto x = static_cast<size_t>(std::clamp(v.st[0], 0.0f, m.skinWidth - 1.0f)), y = static_cast<size_t>(std::clamp(v.st[1], 0.0f, m.skinHeight - 1.0f));
        return m.skin[y * m.skinWidth + x] >= 224;
    };
    keepTriangles(m, [&](uint32_t i) { return !lit(m.poses[i]) && !lit(m.poses[i + 1]) && !lit(m.poses[i + 2]); });
}

uint32_t mdlPose(const MdlModel& m, int frame, double t) {
    if (frame < 0 || static_cast<size_t>(frame) >= m.frameFirstPose.size()) frame = 0;
    const uint32_t first = m.frameFirstPose[frame], n = m.frameNumPoses[frame];
    if (n <= 1) return first;
    const std::vector<float>& times = m.frameTimes[frame];
    const float total = times.back();
    if (!(total > 0)) return first;
    const double local = std::fmod(t, total);
    for (uint32_t i = 0; i < n; i++)
        if (local < times[i]) return first + i;
    return first + n - 1;
}

}  // namespace qw
