#include "ui/hud_draw.h"

#include <algorithm>
#include <chrono>
#include <cmath>

#include "ui/charset.h"

namespace qw {

static void add(Overlay& o, int texture, const std::vector<OverlayVertex>& fan) {  // a convex shape
    const auto base = static_cast<uint32_t>(o.vertices.size()), first = static_cast<uint32_t>(o.indices.size());
    o.vertices.insert(o.vertices.end(), fan.begin(), fan.end());
    for (uint32_t k = 2; k < fan.size(); k++) o.indices.insert(o.indices.end(), {base, base + k - 1, base + k});
    const auto count = static_cast<uint32_t>(o.indices.size()) - first;
    if (!o.draws.empty() && o.draws.back().texture == texture && !o.draws.back().scissor && o.draws.back().mode[0] == 0 && o.draws.back().translate[0] == 0 &&
        o.draws.back().translate[1] == 0 && o.draws.back().firstIndex + o.draws.back().indexCount == first) {
        o.draws.back().indexCount += count;
        return;
    }
    OverlayDraw d;
    d.firstIndex = first;
    d.indexCount = count;
    d.texture = texture;
    o.draws.push_back(d);
}

static void rect(Overlay& o, int texture, float x, float y, float w, float h, const std::array<uint8_t, 4>& c, const float uv[4]) {
    OverlayVertex v[4];
    for (int k = 0; k < 4; k++) {
        const bool right = k == 1 || k == 2, down = k >= 2;
        v[k].pos[0] = right ? x + w : x;
        v[k].pos[1] = down ? y + h : y;
        v[k].uv[0] = uv[right ? 2 : 0];
        v[k].uv[1] = uv[down ? 3 : 1];
        for (int i = 0; i < 3; i++) v[k].color[i] = static_cast<uint8_t>(c[static_cast<size_t>(i)] * c[3] / 255);
        v[k].color[3] = c[3];
    }
    add(o, texture, {v, v + 4});
}

static void rounded(Overlay& o, float x, float y, float w, float h, const std::array<uint8_t, 4>& c, const std::array<float, 4>& radius) {
    std::vector<OverlayVertex> fan;
    for (int corner = 0; corner < 4; corner++) {
        const float r = std::clamp(radius[static_cast<size_t>(corner)], 0.f, std::min(w, h) / 2);
        const float cx = corner == 0 || corner == 3 ? x + r : x + w - r, cy = corner < 2 ? y + r : y + h - r;
        const int steps = r > 0.5f ? 8 : 0;
        for (int k = 0; k <= steps; k++) {
            const float a = (180.f + 90.f * static_cast<float>(corner) + (steps ? 90.f * static_cast<float>(k) / static_cast<float>(steps) : 0.f)) * 3.14159265f / 180;
            OverlayVertex v{};
            v.pos[0] = cx + r * std::cos(a);
            v.pos[1] = cy + r * std::sin(a);
            for (int i = 0; i < 3; i++) v.color[i] = static_cast<uint8_t>(c[static_cast<size_t>(i)] * c[3] / 255);
            v.color[3] = c[3];
            fan.push_back(v);
        }
    }
    add(o, -1, fan);
}

void HudPainter::reload() {
    for (const auto& [key, t] : textures_)
        if (t.handle >= 0) r_.releaseOverlayTexture(t.handle);
    textures_.clear();
    pictures_.clear();
}

void HudPainter::forget(const std::string& name) {
    std::erase_if(textures_, [&](const auto& t) {
        if (t.first.first != name) return false;
        if (t.second.handle >= 0) r_.releaseOverlayTexture(t.second.handle);
        return true;
    });
    pictures_.erase(name);
}

const std::optional<Picture>& HudPainter::picture(const std::string& name) {
    auto [pic, fresh] = pictures_.try_emplace(name);
    if (fresh) {
        pic->second.coming = std::async(std::launch::async, [load = files_(name), glyphs = name == "#"] {
            std::optional<Picture> p = load();
            if (!glyphs && p)
                for (size_t i = 0; i + 3 < p->rgba.size(); i += 4)
                    for (size_t k = 0; k < 3; k++) p->rgba[i + k] = static_cast<uint8_t>(p->rgba[i + k] * p->rgba[i + 3] / 255);
            return p;
        });
    }
    Entry& e = pic->second;
    if (e.coming.valid() && e.coming.wait_for(std::chrono::seconds(0)) == std::future_status::ready) e.picture = e.coming.get();
    return e.picture;
}

std::pair<uint32_t, uint32_t> HudPainter::size(const std::string& name) {
    const std::optional<Picture>& p = picture(name);
    return p ? std::pair{p->w, p->h} : std::pair{0u, 0u};
}

int HudPainter::texture(const std::string& name, uint32_t want) {
    const std::optional<Picture>& pic = picture(name);
    if (!pic || !pic->w || !pic->h) return -1;
    uint32_t level = want;  // a glyph has exactly the pixels it takes on screen; the rest is halved until it is near
    if (name != "#")
        for (level = 0; pic->w >> (level + 1) >= std::max(want, 1u) && pic->h >> (level + 1) >= 1; level++) {}
    const auto [it, made] = textures_.try_emplace({name, level});
    Scaled& t = it->second;
    if (!made && !t.coming.valid()) return t.handle;
    if (made) t.coming = std::async(std::launch::async, [&r = r_, &from = *pic, level, glyphs = name == "#"] {  // textures_ goes before pictures_, and waits
        if (glyphs) return r.stagePicture(charsetAt(from, static_cast<int>(level)));
        Picture p;
        const uint32_t n = 1u << level;
        p.w = from.w >> level;
        p.h = from.h >> level;
        p.rgba.resize(size_t{p.w} * p.h * 4);
        for (uint32_t y = 0; y < p.h; y++)
            for (uint32_t x = 0; x < p.w; x++)
                for (uint32_t c = 0; c < 4; c++) {
                    uint32_t sum = 0;
                    for (uint32_t j = 0; j < n; j++)
                        for (uint32_t i = 0; i < n; i++) sum += from.rgba[(size_t{y * n + j} * from.w + x * n + i) * 4 + c];
                    p.rgba[(size_t{y} * p.w + x) * 4 + c] = static_cast<uint8_t>((sum + n * n / 2) / (n * n));
                }
        return r.stagePicture(p);
    });
    if (t.coming.wait_for(std::chrono::seconds(0)) == std::future_status::ready) {
        const std::shared_ptr<Staged> p = t.coming.get();
        std::string err;
        return t.handle = p ? r_.createOverlayTexture(*p, err) : -1;
    }
    for (auto near = textures_.lower_bound({name, 0}); near != textures_.end() && near->first.first == name; ++near)
        if (near->second.handle >= 0) return near->second.handle;  // another size of it until then
    return -1;
}

void HudPainter::draw(Overlay& o, const std::vector<HudQuad>& quads, float scale) {
    for (const HudQuad& q : quads) {
        const float x = std::round(q.x * scale), y = std::round(q.y * scale), w = std::round((q.x + q.w) * scale) - x, h = std::round((q.y + q.h) * scale) - y;
        if (w <= 0 || h <= 0) continue;
        if (q.pic.empty()) {
            std::array<float, 4> r = q.radius;
            for (float& v : r) v *= scale;
            if (std::any_of(r.begin(), r.end(), [](float v) { return v > 0; })) rounded(o, x, y, w, h, q.rgba, r);
            else rect(o, -1, x, y, w, h, q.rgba, q.uv);
            continue;
        }
        const bool glyph = q.pic == "#";
        const float cell = std::clamp(std::round(q.w * scale), 1.f, 128.f);
        const int t = texture(q.pic, static_cast<uint32_t>(glyph ? cell : w / std::max(q.uv[2] - q.uv[0], 0.01f)));
        if (t < 0) continue;  // -1 would be a white square
        rect(o, t, x, y, glyph ? cell : w, glyph ? cell : h, q.rgba, q.uv);
    }
}

void drawHudEdit(Overlay& o, const EzHud& hud, const HudEdit& edit, float scale, int w, int h, int rgb) {
    static constexpr float kFull[4] = {0, 0, 1, 1};
    using C = std::array<uint8_t, 4>;
    const auto with = [&](uint8_t a) { return C{static_cast<uint8_t>(rgb >> 16), static_cast<uint8_t>(rgb >> 8), static_cast<uint8_t>(rgb), a}; };
    const C white{255, 255, 255, 255}, thin{255, 255, 255, 60}, line = with(255);
    const float u = std::max(static_cast<float>(h) / 1080, 0.6f);
    const auto outline = [&](const HudBox& b, const C& c, float t) {
        const float x = std::round(static_cast<float>(b.x) * scale), y = std::round(static_cast<float>(b.y) * scale), bw = std::round(static_cast<float>(b.w) * scale), bh = std::round(static_cast<float>(b.h) * scale);
        rect(o, -1, x - t, y - t, bw + 2 * t, t, c, kFull);
        rect(o, -1, x - t, y + bh, bw + 2 * t, t, c, kFull);
        rect(o, -1, x - t, y, t, bh, c, kFull);
        rect(o, -1, x + bw, y, t, bh, c, kFull);
    };
    for (const HudPiece& p : hudPieces()) {
        const HudBox b = HudEdit::box(hud, p.id);
        if (!b.w) continue;
        if (edit.has(p.id)) outline(b, line, std::max(1.f, 2 * u));
        else outline(b, p.id == edit.hover ? white : thin, 1);
    }
    for (const float x : edit.guideX) rect(o, -1, std::min(std::round(x * scale), static_cast<float>(w - 1)), 0, 1, static_cast<float>(h), line, kFull);
    for (const float y : edit.guideY) rect(o, -1, 0, std::min(std::round(y * scale), static_cast<float>(h - 1)), static_cast<float>(w), 1, line, kFull);
    if (const HudBox b = edit.box(hud); b.w && edit.act != HudEdit::Act::Area) {
        const float s = std::round(10 * u);
        for (int k = 0; k < 4; k++) {
            const float x = std::round(static_cast<float>(b.x + (k & 1 ? b.w : 0)) * scale - s / 2), y = std::round(static_cast<float>(b.y + (k & 2 ? b.h : 0)) * scale - s / 2);
            rect(o, -1, x - 1, y - 1, s + 2, s + 2, line, kFull);
            rect(o, -1, x + 1, y + 1, s - 2, s - 2, white, kFull);
        }
    }
    if (edit.act == HudEdit::Act::Area && edit.area.w + edit.area.h > 2) {
        rect(o, -1, static_cast<float>(edit.area.x) * scale, static_cast<float>(edit.area.y) * scale, static_cast<float>(edit.area.w) * scale, static_cast<float>(edit.area.h) * scale, with(50), kFull);
        outline(edit.area, line, 1);
    }
}

}  // namespace qw
