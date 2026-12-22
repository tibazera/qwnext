#include "world/mdl.h"

#include <cmath>
#include <cstring>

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
            const float left = static_cast<float>(ox), right = static_cast<float>(ox + w), up = static_cast<float>(oy), down = static_cast<float>(oy - h);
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
        if (s == 0) m.skin.assign(data.begin() + r.p, data.begin() + r.p + skinBytes);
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
                out.st[0] = static_cast<float>(s.s + (!t.front && s.onseam ? sw / 2 : 0)) + 0.5f;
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
    return m;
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
