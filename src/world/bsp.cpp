#include "world/bsp.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>

namespace qw {
namespace {

enum Lump { Entities = 0, Planes = 1, Textures = 2, Vertexes = 3, Texinfo = 6, Faces = 7, Lighting = 8, Edges = 12, Surfedges = 13, Models = 14 };

struct Reader {
    const std::vector<uint8_t>& d;
    bool ok = true;
    uint32_t u32(size_t o) {
        if (o + 4 > d.size()) { ok = false; return 0; }
        return d[o] | d[o + 1] << 8 | d[o + 2] << 16 | static_cast<uint32_t>(d[o + 3]) << 24;
    }
    int32_t i32(size_t o) { return static_cast<int32_t>(u32(o)); }
    uint16_t u16(size_t o) {
        if (o + 2 > d.size()) { ok = false; return 0; }
        return static_cast<uint16_t>(d[o] | d[o + 1] << 8);
    }
    float f32(size_t o) { uint32_t v = u32(o); float f; std::memcpy(&f, &v, 4); return f; }
};

}  // namespace

std::optional<BspWorld> loadBspWorld(const std::vector<uint8_t>& bsp) {
    Reader r{bsp};
    if (bsp.size() < 4 + 15 * 8) return std::nullopt;
    const bool wide = std::memcmp(bsp.data(), "BSP2", 4) == 0 || std::memcmp(bsp.data(), "2PSB", 4) == 0;
    const uint32_t version = r.u32(0);
    if (!wide && version != 29) return std::nullopt;  // 30 is Half-Life BSP: different textures, not in M2

    struct L { size_t ofs, len; };
    auto lump = [&](int i) -> std::optional<L> {
        size_t ofs = r.u32(4 + i * 8), len = r.u32(8 + i * 8);
        if (ofs > bsp.size() || len > bsp.size() - ofs) return std::nullopt;
        return L{ofs, len};
    };
    auto lv = lump(Vertexes), le = lump(Edges), lse = lump(Surfedges), lf = lump(Faces), lti = lump(Texinfo),
         lt = lump(Textures), ll = lump(Lighting), lm = lump(Models);
    if (!lv || !le || !lse || !lf || !lti || !lt || !ll || !lm) return std::nullopt;
    const auto lp = lump(Planes);

    const size_t faceSize = wide ? 28 : 20, edgeSize = wide ? 8 : 4;
    const size_t nVerts = lv->len / 12, nEdges = le->len / edgeSize, nSurf = lse->len / 4,
                 nFaces = lf->len / faceSize, nTexinfo = lti->len / 40;
    if (lm->len < 64) return std::nullopt;

    BspWorld w;
    w.lighting.assign(bsp.begin() + ll->ofs, bsp.begin() + ll->ofs + ll->len);
    size_t end = 0;  // BSPX: more lumps after the last one, by name
    for (int i = 0; i < 15; i++) if (const auto l = lump(i)) end = std::max(end, l->ofs + l->len);
    end = (end + 3) & ~size_t{3};
    if (!w.lighting.empty() && end <= bsp.size() && bsp.size() - end >= 8 && std::memcmp(&bsp[end], "BSPX", 4) == 0) {
        const size_t count = std::min<size_t>(r.u32(end + 4), (bsp.size() - end - 8) / 32);
        for (size_t i = 0; i < count; i++) {
            const size_t at = end + 8 + i * 32, ofs = r.u32(at + 24), len = r.u32(at + 28);
            if (std::strncmp(reinterpret_cast<const char*>(&bsp[at]), "RGBLIGHTING", 24) == 0 && len == w.lighting.size() * 3 && ofs <= bsp.size() && len <= bsp.size() - ofs)
                w.colors.assign(bsp.begin() + static_cast<std::ptrdiff_t>(ofs), bsp.begin() + static_cast<std::ptrdiff_t>(ofs + len));
        }
    }

    // Textures: miptex headers and mip 0 pixels when stored inside the BSP.
    if (lt->len >= 4) {
        int32_t n = r.i32(lt->ofs);
        if (n < 0 || static_cast<size_t>(n) > (lt->len - 4) / 4) return std::nullopt;
        w.textures.resize(n);
        for (int32_t i = 0; i < n; i++) {
            int32_t mo = r.i32(lt->ofs + 4 + i * 4);
            if (mo < 0) continue;  // -1 marks a missing texture
            size_t m = lt->ofs + mo;
            if (static_cast<size_t>(mo) + 40 > lt->len) return std::nullopt;
            WorldTexture& t = w.textures[i];
            t.name.assign(reinterpret_cast<const char*>(&bsp[m]), strnlen(reinterpret_cast<const char*>(&bsp[m]), 16));
            t.width = r.u32(m + 16); t.height = r.u32(m + 20);
            uint32_t p0 = r.u32(m + 24);
            if (t.width > 4096 || t.height > 4096) return std::nullopt;
            size_t px = static_cast<size_t>(t.width) * t.height;
            if (p0 && px && p0 <= lt->len - mo && px <= lt->len - mo - p0)
                t.pixels.assign(bsp.begin() + m + p0, bsp.begin() + m + p0 + px);
        }
    }

    const size_t nModels = lm->len / 64;
    for (size_t mi = 0; mi < nModels; mi++) {
        int32_t first = r.i32(lm->ofs + mi * 64 + 56), count = r.i32(lm->ofs + mi * 64 + 60);
        if (first < 0 || count < 0 || static_cast<size_t>(first) + count > nFaces) return std::nullopt;
        // Models partition the faces in real maps; refusing overlap caps the work at one pass over the lump.
        if (w.faces.size() + count > nFaces) return std::nullopt;
        w.models.push_back({static_cast<uint32_t>(w.faces.size()), static_cast<uint32_t>(count)});
        for (int32_t fi = first; fi < first + count; fi++) {
            size_t f = lf->ofs + fi * faceSize;
            int32_t firstEdge, numEdges, texinfo; size_t st;
            if (wide) { firstEdge = r.i32(f + 8); numEdges = r.i32(f + 12); texinfo = r.i32(f + 16); st = f + 20; }
            else { firstEdge = r.i32(f + 4); numEdges = r.u16(f + 8); texinfo = r.u16(f + 10); st = f + 12; }
            int32_t lightofs = r.i32(st + 4);
            if (!r.ok) return std::nullopt;
            if (numEdges < 3 || firstEdge < 0 || static_cast<size_t>(firstEdge) + numEdges > nSurf ||
                texinfo < 0 || static_cast<size_t>(texinfo) >= nTexinfo)
                return std::nullopt;

            size_t ti = lti->ofs + texinfo * 40;
            float vecs[2][4];
            for (int a = 0; a < 2; a++) for (int b = 0; b < 4; b++) vecs[a][b] = r.f32(ti + (a * 4 + b) * 4);
            int32_t miptex = r.i32(ti + 32);
            uint32_t flags = r.u32(ti + 36);

            WorldFace face;
            face.texture = miptex >= 0 && static_cast<size_t>(miptex) < w.textures.size() ? miptex : -1;
            face.texFlags = flags;
            for (int s = 0; s < 4; s++) face.styles[s] = bsp[st + s];
            face.firstIndex = static_cast<uint32_t>(w.indices.size());

            const size_t base = w.vertices.size();
            float mins[2] = {1e30f, 1e30f}, maxs[2] = {-1e30f, -1e30f};
            for (int32_t e = 0; e < numEdges; e++) {
                int32_t se = r.i32(lse->ofs + (firstEdge + e) * 4);
                size_t ei = static_cast<size_t>(se < 0 ? -static_cast<int64_t>(se) : se);
                if (ei >= nEdges) return std::nullopt;
                size_t eo = le->ofs + ei * edgeSize;
                uint32_t v = wide ? r.u32(eo + (se < 0 ? 4 : 0)) : r.u16(eo + (se < 0 ? 2 : 0));
                if (v >= nVerts) return std::nullopt;
                WorldVertex wv{};
                for (int k = 0; k < 3; k++) wv.pos[k] = r.f32(lv->ofs + v * 12 + k * 4);
                for (float c : wv.pos) if (!(std::fabs(c) <= 65536)) return std::nullopt;  // nor NaN; twice the largest world there is: grids are made over these
                for (int a = 0; a < 2; a++) {
                    // Quake computes extents in double precision; float here shifts luxels on far-out maps.
                    double s = static_cast<double>(wv.pos[0]) * vecs[a][0] + static_cast<double>(wv.pos[1]) * vecs[a][1] +
                               static_cast<double>(wv.pos[2]) * vecs[a][2] + vecs[a][3];
                    wv.st[a] = static_cast<float>(s);
                    mins[a] = std::fmin(mins[a], wv.st[a]); maxs[a] = std::fmax(maxs[a], wv.st[a]);
                }
                w.vertices.push_back(wv);
            }

            if (!(flags & 1) && lightofs >= 0) {
                int bmin[2], ext[2];
                for (int a = 0; a < 2; a++) {
                    if (!(std::fabs(mins[a]) < 1e9f && std::fabs(maxs[a]) < 1e9f)) return std::nullopt;  // no number an int holds
                    bmin[a] = static_cast<int>(std::floor(mins[a] / 16));
                    ext[a] = static_cast<int>(std::ceil(maxs[a] / 16)) - bmin[a] + 1;
                }
                size_t need = static_cast<size_t>(ext[0]) * ext[1];
                int nstyles = 0;
                while (nstyles < 4 && face.styles[nstyles] != 255) nstyles++;
                if (ext[0] <= 0 || ext[1] <= 0 || ext[0] > 1024 || ext[1] > 1024 ||
                    static_cast<size_t>(lightofs) > w.lighting.size() || need * nstyles > w.lighting.size() - lightofs)
                    return std::nullopt;
                face.lmW = static_cast<uint16_t>(ext[0]); face.lmH = static_cast<uint16_t>(ext[1]);
                face.lightofs = lightofs;
                for (size_t i = base; i < w.vertices.size(); i++)
                    for (int a = 0; a < 2; a++) w.vertices[i].lm[a] = w.vertices[i].st[a] / 16 - bmin[a] + 0.5f;
            } else if (!(flags & 1) && !w.lighting.empty()) {  // no light reaches it in a map that is lit: black, not fullbright
                face.lmW = face.lmH = 1;
                for (size_t i = base; i < w.vertices.size(); i++) w.vertices[i].lm[0] = w.vertices[i].lm[1] = 0.5f;
            }

            // The plane says which side of the face shows, as in Quake; its corners go clockwise seen from there, here too in a map that has them the other way.
            const int64_t plane = wide ? r.i32(f) : r.u16(f), back = wide ? r.i32(f + 4) : r.u16(f + 2);
            if (lp && plane >= 0 && static_cast<size_t>(plane) < lp->len / 20) {
                double area = 0;  // along the plane's normal: positive for corners that go counterclockwise
                for (int32_t e = 0; e < numEdges; e++) {
                    const float *a = w.vertices[base + e].pos, *b = w.vertices[base + (e + 1) % numEdges].pos;
                    for (int k = 0; k < 3; k++) {
                        const int i = (k + 1) % 3, j = (k + 2) % 3;
                        area += static_cast<double>(r.f32(lp->ofs + static_cast<size_t>(plane) * 20 + k * 4)) * (static_cast<double>(a[i]) * b[j] - static_cast<double>(a[j]) * b[i]);
                    }
                }
                if (back ? area < 0 : area > 0) std::reverse(w.vertices.begin() + static_cast<std::ptrdiff_t>(base), w.vertices.end());
            }
            for (int32_t k = 1; k + 1 < numEdges; k++) {  // triangle fan
                w.indices.push_back(static_cast<uint32_t>(base));
                w.indices.push_back(static_cast<uint32_t>(base + k));
                w.indices.push_back(static_cast<uint32_t>(base + k + 1));
            }
            face.indexCount = static_cast<uint32_t>(w.indices.size()) - face.firstIndex;
            w.faces.push_back(face);
        }
    }
    if (!r.ok) return std::nullopt;
    if (auto lent = lump(Entities)) {
        std::string text(reinterpret_cast<const char*>(bsp.data() + lent->ofs), lent->len);
        text.resize(std::min(text.size(), text.find('\0')));
        w.spawn = findSpawn(text);
        w.sky = mapSky(text);
    }
    return w;
}

std::vector<TextureAnim> textureAnims(const std::vector<WorldTexture>& textures) {
    auto lower = [](char c) { return c >= 'A' && c <= 'Z' ? static_cast<char>(c + 32) : c; };
    std::map<std::pair<uint32_t, std::string>, std::array<std::map<char, int32_t>, 2>> sets;  // (BSP, name) -> +0..+9 and +a..+j
    auto setOf = [&](const WorldTexture& t) -> std::array<std::map<char, int32_t>, 2>* {
        if (t.name.size() < 3 || t.name[0] != '+') return nullptr;
        std::string name = t.name.substr(1);
        for (char& c : name) c = lower(c);
        if (!((name[0] >= '0' && name[0] <= '9') || (name[0] >= 'a' && name[0] <= 'j'))) return nullptr;
        return &sets[{t.item, name.substr(1)}];
    };
    for (size_t i = 0; i < textures.size(); i++)
        if (auto* s = setOf(textures[i])) (*s)[textures[i].name[1] > '9'].try_emplace(lower(textures[i].name[1]), static_cast<int32_t>(i));
    std::vector<TextureAnim> out(textures.size());
    for (size_t i = 0; i < textures.size(); i++)
        if (auto* s = setOf(textures[i])) {
            const bool letter = textures[i].name[1] > '9';
            for (const auto& [c, t] : (*s)[letter]) out[i].own.push_back(t);
            for (const auto& [c, t] : (*s)[!letter]) out[i].other.push_back(t);
        }
    return out;
}

int32_t animatedTexture(const TextureAnim& a, int32_t self, bool pressed, double time) {
    const std::vector<int32_t>& f = pressed && !a.other.empty() ? a.other : a.own;
    return f.empty() ? self : f[static_cast<size_t>(std::max(time, 0.0) * 5) % f.size()];
}

bool readLit(BspWorld& w, const std::vector<uint8_t>& lit) {
    static const uint8_t head[8] = {'Q', 'L', 'I', 'T', 1, 0, 0, 0};
    if (w.lighting.empty() || lit.size() != 8 + w.lighting.size() * 3 || !std::equal(head, head + 8, lit.begin())) return false;
    w.colors.assign(lit.begin() + 8, lit.end());
    return true;
}

uint32_t appendBspModel(BspWorld& w, const BspWorld& it) {
    const uint32_t vBase = static_cast<uint32_t>(w.vertices.size()), iBase = static_cast<uint32_t>(w.indices.size());
    const int32_t tBase = static_cast<int32_t>(w.textures.size());
    const int32_t lBase = static_cast<int32_t>(w.lighting.size());
    const uint32_t fBase = static_cast<uint32_t>(w.faces.size());
    w.vertices.insert(w.vertices.end(), it.vertices.begin(), it.vertices.end());
    for (uint32_t i : it.indices) w.indices.push_back(i + vBase);
    w.textures.insert(w.textures.end(), it.textures.begin(), it.textures.end());
    for (size_t i = static_cast<size_t>(tBase); i < w.textures.size(); i++) w.textures[i].item = static_cast<uint32_t>(w.models.size());
    if (!w.colors.empty())
        for (size_t i = 0; i < it.lighting.size(); i++)
            for (size_t k = 0; k < 3; k++) w.colors.push_back(it.colors.empty() ? it.lighting[i] : it.colors[i * 3 + k]);
    w.lighting.insert(w.lighting.end(), it.lighting.begin(), it.lighting.end());
    const BspWorld::Model m0 = it.models.empty() ? BspWorld::Model{0, static_cast<uint32_t>(it.faces.size())} : it.models[0];
    for (const WorldFace& f0 : it.faces) {
        WorldFace f = f0;
        f.firstIndex += iBase;
        if (f.texture >= 0) f.texture += tBase;
        if (f.lightofs >= 0) f.lightofs += lBase;
        w.faces.push_back(f);
    }
    w.models.push_back({fBase + m0.firstFace, m0.numFaces});
    return static_cast<uint32_t>(w.models.size() - 1);
}

std::vector<std::array<float, 6>> worldCreases(const BspWorld& w, const BspWorld::Model& m) {
    using V = std::array<double, 3>;
    const auto dot = [](const V& a, const V& b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; };
    struct Part { double from, to; V normal; };
    struct Line { V dir, base; std::vector<Part> parts; };
    std::map<std::array<int64_t, 6>, Line> lines;
    for (uint32_t fi = m.firstFace; fi < m.firstFace + m.numFaces && fi < w.faces.size(); fi++) {
        const WorldFace& f = w.faces[fi];
        if (f.indexCount < 3) continue;
        if (f.texture >= 0 && static_cast<size_t>(f.texture) < w.textures.size()) {
            const std::string& t = w.textures[f.texture].name;
            if (t.empty() || t[0] == '*' || t.rfind("sky", 0) == 0 || t.rfind("SKY", 0) == 0) continue;
        }
        const uint32_t first = w.indices[f.firstIndex], count = f.indexCount / 3 + 2;  // a fan: its vertices lie in a row
        const auto at = [&](uint32_t i) { const float* p = w.vertices[first + i % count].pos; return V{p[0], p[1], p[2]}; };
        V n{};  // Newell's: right even where three corners are in line
        for (uint32_t i = 0; i < count; i++) {
            const V a = at(i), b = at(i + 1);
            for (int k = 0; k < 3; k++) n[k] += (a[(k + 1) % 3] - b[(k + 1) % 3]) * (a[(k + 2) % 3] + b[(k + 2) % 3]);
        }
        const double nl = std::sqrt(dot(n, n));
        if (!(nl > 0)) continue;
        for (double& k : n) k /= nl;
        for (uint32_t i = 0; i < count; i++) {
            const V a = at(i), b = at(i + 1);
            V d = {b[0] - a[0], b[1] - a[1], b[2] - a[2]};
            const double len = std::sqrt(dot(d, d));
            if (!(len > 0.1)) continue;
            const double big = std::fabs(d[0]) > 0.01 * len ? d[0] : std::fabs(d[1]) > 0.01 * len ? d[1] : d[2];
            for (double& k : d) k /= big < 0 ? -len : len;  // the same way whichever face it belongs to
            const double along = dot(a, d);
            const V base = {a[0] - d[0] * along, a[1] - d[1] * along, a[2] - d[2] * along};
            std::array<int64_t, 6> key;
            for (int k = 0; k < 3; k++) key[k] = std::llround(d[k] * 512), key[k + 3] = std::llround(base[k] * 2);
            Line& line = lines.try_emplace(key, Line{d, base, {}}).first->second;
            const double end = dot(b, d);
            line.parts.push_back({std::min(along, end), std::max(along, end), n});
        }
    }
    std::vector<std::array<float, 6>> out;
    for (const auto& [key, line] : lines) {
        std::vector<double> stops;
        for (const Part& p : line.parts) stops.push_back(p.from), stops.push_back(p.to);
        std::sort(stops.begin(), stops.end());
        double from = 0, to = -1;  // the crease being followed
        const auto put = [&] {
            if (to - from < 0.5) return;
            std::array<float, 6> e;
            for (int k = 0; k < 3; k++) e[k] = static_cast<float>(line.base[k] + line.dir[k] * from), e[k + 3] = static_cast<float>(line.base[k] + line.dir[k] * to);
            out.push_back(e);
        };
        for (size_t i = 0; i + 1 < stops.size(); i++) {
            const double middle = (stops[i] + stops[i + 1]) / 2;
            if (stops[i + 1] - stops[i] < 0.05) continue;
            const Part* one = nullptr;
            bool sharp = false;
            for (const Part& p : line.parts)
                if (p.from < middle && p.to > middle) {
                    if (one) sharp |= dot(one->normal, p.normal) < 0.99;
                    else one = &p;
                }
            if (!sharp) continue;
            if (stops[i] - to > 0.1) put(), from = stops[i];
            to = stops[i + 1];
        }
        put();
    }
    return out;
}

std::string mapSky(const std::string& ents) {  // worldspawn is the first block
    const std::string first = ents.substr(0, ents.find('}'));
    for (const char* key : {"\"sky\"", "\"skyname\"", "\"_sky\"", "\"_skyname\""}) {
        const size_t at = first.find(key), a = at == std::string::npos ? at : first.find('"', at + std::strlen(key));
        const size_t z = a == std::string::npos ? a : first.find('"', a + 1);
        if (z != std::string::npos) return first.substr(a + 1, z - a - 1);
    }
    return "";
}

std::optional<BspWorld::Spawn> findSpawn(const std::string& ents) {
    // Entities are { "key" "value" ... } blocks. Take the first info_player_start, else the first deathmatch spot.
    std::optional<BspWorld::Spawn> start, dm;
    size_t at = 0;
    while ((at = ents.find('{', at)) != std::string::npos) {
        size_t end = ents.find('}', at);
        if (end == std::string::npos) break;
        std::string block = ents.substr(at + 1, end - at - 1);
        at = end + 1;
        std::string cls, origin, angle;
        size_t p = 0;
        auto quoted = [&](std::string& out) {
            size_t a = block.find('"', p);
            if (a == std::string::npos) return false;
            size_t z = block.find('"', a + 1);
            if (z == std::string::npos) return false;
            out = block.substr(a + 1, z - a - 1);
            p = z + 1;
            return true;
        };
        std::string k, v;
        while (quoted(k) && quoted(v)) {
            if (k == "classname") cls = v;
            else if (k == "origin") origin = v;
            else if (k == "angle") angle = v;
        }
        if (cls != "info_player_start" && cls != "info_player_deathmatch") continue;
        BspWorld::Spawn s;
        if (std::sscanf(origin.c_str(), "%f %f %f", &s.origin[0], &s.origin[1], &s.origin[2]) != 3) continue;
        if (!angle.empty()) s.yaw = std::strtof(angle.c_str(), nullptr);
        if (cls == "info_player_start" && !start) start = s;
        if (cls == "info_player_deathmatch" && !dm) dm = s;
    }
    return start ? start : dm;
}

std::vector<SkyTriangle> skyTriangles(const BspWorld& w) {
    std::vector<SkyTriangle> out;
    if (w.models.empty()) return out;
    for (uint32_t fi = w.models[0].firstFace; fi < w.models[0].firstFace + w.models[0].numFaces; fi++) {
        const WorldFace& f = w.faces[fi];
        if (f.texture < 0) continue;
        const std::string& t = w.textures[static_cast<size_t>(f.texture)].name;
        if (t.rfind("sky", 0) != 0 && t.rfind("SKY", 0) != 0) continue;
        for (uint32_t i = 0; i + 2 < f.indexCount; i += 3) {
            SkyTriangle tri;
            for (size_t k = 0; k < 9; k++) tri[k] = w.vertices[w.indices[f.firstIndex + i + k / 3]].pos[k % 3];
            out.push_back(tri);
        }
    }
    return out;
}

// The colour of what shines by itself in rows from..to (0..1) of the picture that is drawn; 0 = a lamp that is off.
static uint32_t brightColor(const WorldTexture& t, const uint8_t* palette, float from, float to) {
    const bool own = !t.picture.rgba.empty();
    const size_t wide = own ? t.picture.w : t.width, high = own ? t.picture.h : t.height, all = own ? t.picture.rgba.size() / 4 : t.pixels.size();
    const size_t end = std::min(all, static_cast<size_t>(to * static_cast<float>(high)) * wide), step = std::max<size_t>(1, wide * high / 16384) | 1;
    float sum[3] = {}, most = 0;
    size_t seen = 0, lit = 0;
    for (size_t i = static_cast<size_t>(from * static_cast<float>(high)) * wide; i < end; i += step) {
        const uint8_t* q = own ? &t.picture.rgba[i * 4] : palette + t.pixels[i] * 3;
        const float shine = own ? static_cast<float>(q[3]) / 255 : t.pixels[i] >= 224 && t.pixels[i] != 255 ? 1.0f : 0.0f;
        const float bright = static_cast<float>(q[0] + q[1] + q[2]) / 765, weight = bright * bright * shine;
        seen++, lit += shine > 0.3f;
        for (int k = 0; k < 3; k++) sum[k] += weight * static_cast<float>(q[k]);
    }
    if (lit * 100 < seen || !(most = std::max({sum[0], sum[1], sum[2]}))) return 0;
    uint32_t rgb = 0;
    for (const float k : sum) rgb = rgb << 8 | static_cast<uint32_t>(k / most * 255);
    return rgb;
}

std::vector<Lamp> lamps(const BspWorld& w, const uint8_t* palette) {
    std::vector<Lamp> out;
    if (w.models.empty()) return out;
    for (uint32_t fi = w.models[0].firstFace; fi < w.models[0].firstFace + w.models[0].numFaces; fi++) {
        const WorldFace& f = w.faces[fi];
        if (f.texture < 0 || f.indexCount < 3) continue;
        const WorldTexture& t = w.textures[static_cast<size_t>(f.texture)];
        std::string name = t.name;
        for (char& c : name) c = c >= 'A' && c <= 'Z' ? static_cast<char>(c + 32) : c;
        if (name.find("light") == std::string::npos || !t.width || !t.height || name.rfind("sky", 0) == 0 || name[0] == '*') continue;
        const auto at = [&](uint32_t i) -> const WorldVertex& { return w.vertices[w.indices[f.firstIndex + i]]; };
        // The lamp is in the middle of the picture, or of each half of a tall one: where that falls on the face, for each time that it repeats.
        const float tw = static_cast<float>(t.width), th = static_cast<float>(t.height);
        const bool two = t.height >= t.width * 4;
        const float part = two ? th / 2 : th;
        const uint32_t color[2] = {brightColor(t, palette, 0, two ? 0.5f : 1.0f), brightColor(t, palette, two ? 0.5f : 0.0f, 1)};
        for (uint32_t i = 0; i + 2 < f.indexCount; i += 3) {
            const WorldVertex &a = at(i), &b = at(i + 1), &c = at(i + 2);
            const float us = b.st[0] - a.st[0], ut = b.st[1] - a.st[1], vs = c.st[0] - a.st[0], vt = c.st[1] - a.st[1], area = us * vt - ut * vs;
            if (std::fabs(area) < 0.01f) continue;
            float n[3], len = 0;
            for (int k = 0; k < 3; k++) {
                const int p = (k + 1) % 3, q = (k + 2) % 3;
                n[k] = (b.pos[p] - a.pos[p]) * (c.pos[q] - a.pos[q]) - (b.pos[q] - a.pos[q]) * (c.pos[p] - a.pos[p]);
                len += n[k] * n[k];
            }
            len = std::sqrt(len);
            const float s0 = std::min({a.st[0], b.st[0], c.st[0]}), s1 = std::max({a.st[0], b.st[0], c.st[0]});
            const float t0 = std::min({a.st[1], b.st[1], c.st[1]}), t1 = std::max({a.st[1], b.st[1], c.st[1]});
            for (float s = (std::floor(s0 / tw) + 0.5f) * tw; s < s1; s += tw)
                for (float v = (std::floor(t0 / part) + 0.5f) * part; v < t1; v += part) {
                    const float x = s - a.st[0], y = v - a.st[1], g = (x * vt - y * vs) / area, h = (us * y - ut * x) / area;
                    if (g < 0 || h < 0 || g + h > 1 || !(len > 0)) continue;
                    Lamp l{};
                    for (int k = 0; k < 3; k++) l.pos[k] = a.pos[k] + g * (b.pos[k] - a.pos[k]) + h * (c.pos[k] - a.pos[k]), l.normal[k] = n[k] / len;
                    bool twice = false;  // on the line between two triangles
                    for (const Lamp& o : out) twice = twice || (std::fabs(o.pos[0] - l.pos[0]) + std::fabs(o.pos[1] - l.pos[1]) + std::fabs(o.pos[2] - l.pos[2]) < 4);
                    if (twice) continue;
                    l.size = std::clamp(std::sqrt(tw * part) * 0.75f, 20.0f, 48.0f);
                    l.rgb = color[static_cast<size_t>(std::fabs(std::floor(v / part))) % 2];
                    if (!l.rgb) continue;
                    out.push_back(l);
                    if (out.size() >= 1024) return out;
                }
        }
    }
    return out;
}

Sight::Sight(const std::vector<uint8_t>& bsp) {
    Reader r{bsp};
    if (bsp.size() < 4 + 15 * 8 || std::memcmp(bsp.data(), "BSP2", 4) != 0) return;
    size_t at[15], len[15];
    for (size_t i = 0; i < 15; i++) {
        at[i] = r.u32(4 + i * 8), len[i] = r.u32(8 + i * 8);
        if (at[i] > bsp.size() || len[i] > bsp.size() - at[i]) return;
    }
    const size_t planes = len[1] / 20, nodes = len[5] / 44, leaves = len[10] / 44;  // lumps: 1 planes, 4 what is seen, 5 nodes, 10 leaves
    auto real = [&](size_t o) { float f; std::memcpy(&f, &bsp[o], 4); return f; };
    if (!len[4] || !nodes || !leaves) return;
    std::vector<Node> all(nodes);
    for (size_t i = 0; i < nodes; i++) {
        const size_t n = at[5] + i * 44, plane = r.u32(n);
        if (plane >= planes) return;
        for (size_t k = 0; k < 3; k++) all[i].normal[k] = real(at[1] + plane * 20 + k * 4);
        all[i].dist = real(at[1] + plane * 20 + 12);
        for (size_t k = 0; k < 2; k++) {
            const int32_t kid = all[i].kids[k] = r.i32(n + 4 + k * 4);
            if (kid >= 0 ? static_cast<size_t>(kid) <= i || static_cast<size_t>(kid) >= nodes : static_cast<size_t>(-1 - int64_t{kid}) >= leaves) return;  // children come later, so no walk is endless
        }
    }
    for (size_t i = 0; i < leaves; i++) lists_.push_back(r.i32(at[10] + i * 44 + 4));
    vis_.assign(bsp.begin() + static_cast<std::ptrdiff_t>(at[4]), bsp.begin() + static_cast<std::ptrdiff_t>(at[4] + len[4]));
    nodes_ = std::move(all);
}
int32_t Sight::leafAt(const float p[3]) const {
    int32_t n = 0;
    while (n >= 0) {
        const Node& k = nodes_[static_cast<size_t>(n)];
        n = k.kids[p[0] * k.normal[0] + p[1] * k.normal[1] + p[2] * k.normal[2] < k.dist];
    }
    return -1 - n;
}
void Sight::look(const float eye[3]) {
    if (nodes_.empty()) return;
    const int32_t leaf = leafAt(eye);
    if (leaf == from_) return;
    from_ = leaf;
    seen_.clear();
    const int32_t list = lists_[static_cast<size_t>(leaf)];
    if (!leaf || list < 0 || static_cast<size_t>(list) >= vis_.size()) return;  // in a wall: everything
    std::vector<uint8_t> seen(lists_.size(), 0);
    size_t i = static_cast<size_t>(list);
    for (size_t at = 1; at < seen.size(); i++) {  // a bit for each leaf from 1 on; 0 is followed by how many bytes of zeros
        if (i >= vis_.size()) return;
        if (!vis_[i]) {
            if (++i >= vis_.size() || !vis_[i]) return;
            at += size_t{vis_[i]} * 8;
        } else for (int b = 0; b < 8; b++, at++) if (at < seen.size()) seen[at] = vis_[i] >> b & 1;
    }
    seen_ = std::move(seen);
}
bool Sight::sees(const float middle[3], const float half[3]) const {
    if (seen_.empty()) return true;
    thread_local std::vector<int32_t> open;
    open.assign(1, 0);
    while (!open.empty()) {
        const int32_t n = open.back();
        open.pop_back();
        if (n < 0) {
            if (seen_[static_cast<size_t>(-1 - n)]) return true;
            continue;
        }
        const Node& k = nodes_[static_cast<size_t>(n)];
        float d = -k.dist, reach = 0;
        for (size_t a = 0; a < 3; a++) d += middle[a] * k.normal[a], reach += half[a] * std::abs(k.normal[a]);
        if (d >= -reach) open.push_back(k.kids[0]);
        if (d <= reach) open.push_back(k.kids[1]);
    }
    return false;
}

}  // namespace qw
