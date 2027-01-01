#include "client/figure.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <map>

#include "client/assets.h"
#include "client/colors.h"
#include "client/scene.h"
#include "client/textures.h"

namespace qw {

namespace {
void halve(Picture& p) {
    Picture q{p.w / 2, p.h / 2, std::vector<uint8_t>(static_cast<size_t>(p.w / 2) * (p.h / 2) * 4)};
    for (uint32_t y = 0; y < q.h; y++)
        for (uint32_t x = 0; x < q.w; x++)
            for (uint32_t k = 0; k < 4; k++) {
                const auto at = [&](uint32_t dx, uint32_t dy) { return static_cast<int>(p.rgba[(static_cast<size_t>(y * 2 + dy) * p.w + x * 2 + dx) * 4 + k]); };
                q.rgba[(static_cast<size_t>(y) * q.w + x) * 4 + k] = static_cast<uint8_t>((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4);
            }
    p = std::move(q);
}
}  // namespace

std::string figureWeapon(const std::string& word) {
    static const std::map<std::string, std::string> kHeld = {{"axe", "w_axe"}, {"sg", "w_shot"}, {"ssg", "w_shot2"}, {"ng", "w_nail"}, {"sng", "w_nail2"}, {"gl", "w_rock"}, {"lg", "w_light"}};
    const auto it = kHeld.find(word);
    return it == kHeld.end() ? "w_rock2" : it->second;
}

namespace {
std::optional<FigureBody> loadLogo(const Vfs& vfs, const std::string& name) {
    std::string skin;
    const auto bytes = vfs.read("progs/" + name + ".md3");
    auto m = bytes ? loadMd3(*bytes, skin) : std::nullopt;
    auto picture = loadPicture(vfs, {"textures/models/" + name + "_0", "progs/" + name + "_0"}, true);
    if (!m || !picture || !m->vertsPerPose || m->poses.size() < m->vertsPerPose) return std::nullopt;
    m->poses.resize(m->vertsPerPose);
    m->frameFirstPose.assign(1, 0);
    m->frameNumPoses.assign(1, 1);
    m->frameTimes.clear();
    weld(*m);
    while (picture->w > 256 && picture->h > 256) halve(*picture);  // drawn small, and the overlay has no smaller copies to pick from
    for (size_t i = 0; i + 3 < picture->rgba.size(); i += 4) {  // no bloom here: what shines is made lighter, and the rest a little
        uint8_t* c = &picture->rgba[i];
        for (int k = 0; k < 3; k++) c[k] = static_cast<uint8_t>(std::min(255.0f, 255 * std::pow(static_cast<float>(c[k]) / 255, 0.7f) + 0.35f * static_cast<float>(c[3])));
        c[3] = 255;
    }
    FigureBody b;
    b.dark = 0.72f;
    b.low = b.high = m->poses[0].pos[2];
    b.reach = 0;
    for (const MdlVertex& v : m->poses) b.low = std::min(b.low, v.pos[2]), b.high = std::max(b.high, v.pos[2]), b.reach = std::max(b.reach, std::hypot(v.pos[0], v.pos[1]));
    b.parts.push_back({std::move(*m), std::move(*picture)});
    return b;
}
}  // namespace

std::optional<FigureBody> loadFigure(const Vfs& vfs, Renderer& r, const FigureLook& look) {
    if (!look.model.empty()) return loadLogo(vfs, look.model);
    const auto pal = vfs.read("gfx/palette.lmp");
    if (!pal || pal->size() < 768) return std::nullopt;
    std::array<uint8_t, 768> palette;
    std::copy_n(pal->begin(), 768, palette.begin());
    Assets files(vfs, r);  // reads as the game does: packs, our art, the skins of the Arsenal
    files.art = look.art;
    FigureBody b;
    const bool axe = look.weapon == "w_axe";
    const size_t first = axe ? 17 : 12;  // player.mdl: axstnd1 to 6, stand1 to 5
    b.stands = axe ? 6 : 5;
    const auto add = [&](Assets::Loaded&& l, Picture&& picture) {
        MdlModel& m = *l.mdl;
        const size_t frames = m.frameFirstPose.size(), one = m.vertsPerPose;
        if (!one || !frames) return false;
        std::vector<MdlVertex> stand;
        for (size_t i = 0; i < b.stands; i++) {
            const size_t from = m.frameFirstPose[frames > first + i ? first + i : 0] * one;
            if (from + one > m.poses.size()) return false;
            stand.insert(stand.end(), m.poses.begin() + static_cast<std::ptrdiff_t>(from), m.poses.begin() + static_cast<std::ptrdiff_t>(from + one));
        }
        m.poses = std::move(stand);
        m.frameFirstPose.resize(1);
        m.frameNumPoses.resize(1);
        m.frameTimes.clear();
        weld(m);
        while (picture.w > 1024 && picture.h > 1024) halve(picture);
        for (size_t i = 3; i < picture.rgba.size(); i += 4) picture.rgba[i] = 255;
        b.parts.push_back({std::move(m), std::move(picture)});
        return true;
    };
    Assets::Loaded held = files.readModel("progs/" + look.weapon + ".mdl"), body;
    if (!look.art.body.empty()) held = {};  // carries his own
    if (held.mdl) body = files.readModel("progs/vwplayer.mdl");
    if (!body.mdl) held = {}, body = files.readModel("progs/player.mdl");  // no such files: the one who carries his gun himself
    if (!body.mdl) return std::nullopt;
    Picture picture;
    if (body.skins.size() == 3 && body.skins[0]) picture = dressBody(std::move(*body.skins[0]), body.skins[1], body.skins[2], look.colors, palette);
    else {
        std::vector<uint8_t> skin = body.mdl->skin;
        std::optional<Picture> own;
        if (!look.skin.empty()) {
            own = loadPicture(vfs, {"skins/" + look.skin}, false);
            if (const auto pcx = vfs.read("skins/" + look.skin + ".pcx"); !own && pcx)
                if (auto s = loadPcxSkin(*pcx, body.mdl->skinWidth, body.mdl->skinHeight)) padSkin(*body.mdl, skin = std::move(*s));
        }
        picture = own ? std::move(*own) : Picture{body.mdl->skinWidth, body.mdl->skinHeight, paletteToRgba(skin, playerPalette(palette, look.colors))};
    }
    if (!add(std::move(body), std::move(picture))) return std::nullopt;
    b.low = b.high = b.parts[0].model.poses[0].pos[2];
    for (const MdlVertex& v : b.parts[0].model.poses) b.low = std::min(b.low, v.pos[2]), b.high = std::max(b.high, v.pos[2]);
    if (held.mdl) {
        Picture p = !held.skins.empty() && held.skins[0] ? std::move(*held.skins[0]) : Picture{held.mdl->skinWidth, held.mdl->skinHeight, paletteToRgba(held.mdl->skin, palette)};
        add(std::move(held), std::move(p));
    }
    b.reach = 0;
    for (const FigurePart& part : b.parts)
        for (const MdlVertex& v : part.model.poses) b.reach = std::max(b.reach, std::hypot(v.pos[0], v.pos[1]));
    return b;
}

void drawFigure(Overlay& out, const FigureBody& b, const std::vector<int>& textures, float x, float y, float w, float h, float turn, double time, const Gaze& gaze) {
    const double at = std::fmod(std::max(time, 0.0) * 5, static_cast<double>(b.stands));
    const size_t f = std::min(static_cast<size_t>(at), b.stands - 1), g = (f + 1) % b.stands;
    const float mix = static_cast<float>(at - static_cast<double>(f)), a = turn * 3.14159265f / 180, c = std::cos(a), s = std::sin(a);
    const float tall = std::max(b.high - b.low, 1.0f), wide = std::max(b.reach, 1.0f);
    const float eye = tall * 4 + wide;  // how far the viewer stands
    const float scale = std::min(h / tall, w / (1.7f * wide)) * 0.9f, mid = (b.low + b.high) / 2;
    std::vector<OverlayDraw> draws;
    for (size_t part = 0; part < b.parts.size() && part < textures.size(); part++) {
        const MdlModel& m = b.parts[part].model;
        const size_t n = m.vertsPerPose;
        const uint32_t first = static_cast<uint32_t>(out.vertices.size());
        for (size_t i = 0; i < n; i++) {
            const MdlVertex& p = m.poses[f * n + i], &q = m.poses[g * n + i];
            float at3[3], k[3];
            for (int e = 0; e < 3; e++) at3[e] = p.pos[e] + (q.pos[e] - p.pos[e]) * mix;
            unpackNormal(p.normal, k);
            if (!part && (gaze.left != 0 || gaze.down != 0)) turnHead(gaze, at3, k);
            const float px = at3[0], py = at3[1], pz = at3[2];
            const float near = px * c - py * s, side = px * s + py * c, size = scale * eye / (eye - near);
            const float nx = k[0] * c - k[1] * s, ny = k[0] * s + k[1] * c, nz = k[2];
            // A warm lamp in front, above and to the left; a cold one behind, for the edge; a little from everywhere.
            const float warm = std::max(0.0f, nx * 0.62f - ny * 0.45f + nz * 0.64f), cold = std::max(0.0f, -nx * 0.55f + ny * 0.75f + nz * 0.35f);
            const float light[3] = {b.dark + 0.95f * warm + 0.16f * cold, b.dark + 0.88f * warm + 0.24f * cold, b.dark + 0.03f + 0.76f * warm + 0.40f * cold};
            OverlayVertex v{};
            v.pos[0] = x + w / 2 + side * size;
            v.pos[1] = y + h / 2 - (pz - mid) * size;
            v.z = std::clamp(0.5f - near / (4 * wide), 0.0f, 1.0f);
            for (int e = 0; e < 3; e++) v.color[e] = static_cast<uint8_t>(std::lround(255 * std::min(light[e], 1.0f)));
            v.color[3] = 255;
            v.uv[0] = p.st[0] / static_cast<float>(std::max(m.skinWidth, 1u));
            v.uv[1] = p.st[1] / static_cast<float>(std::max(m.skinHeight, 1u));
            out.vertices.push_back(v);
        }
        OverlayDraw d;
        d.firstIndex = static_cast<uint32_t>(out.indices.size());
        d.indexCount = static_cast<uint32_t>(m.indices.size());
        d.texture = textures[part];
        d.depth = part ? OverlayDraw::With : OverlayDraw::First;
        d.scissor = true;
        d.clip[0] = static_cast<int>(x - w / 4), d.clip[1] = static_cast<int>(y), d.clip[2] = static_cast<int>(w * 1.5f), d.clip[3] = static_cast<int>(h);
        for (const uint32_t i : m.indices) out.indices.push_back(first + i);
        draws.push_back(d);
    }
    // The overlay has one sample per pixel. Smooth edges: thin passes a part of a pixel apart, which leave the outline
    // half covered, then one in the middle, solid, and three more averaged into it.
    static constexpr float kAt[8][3] = {{-0.4f, -0.4f, 0.3f}, {0.4f, -0.4f, 0.3f}, {-0.4f, 0.4f, 0.3f}, {0.4f, 0.4f, 0.3f}, {0, 0, 1}, {0.3f, -0.15f, 0.5f}, {-0.3f, -0.15f, 0.33f}, {0, 0.35f, 0.25f}};
    for (const auto& pass : kAt)
        for (const bool seen : {false, true})  // depth alone first: nothing behind may shine through a thin pass
            for (OverlayDraw d : draws) {
                d.translate[0] = pass[0], d.translate[1] = pass[1], d.alpha = seen ? pass[2] : 0;
                if (seen) d.depth = OverlayDraw::With;
                out.draws.push_back(d);
            }
}

void Figure::draw(Overlay& out, const Vfs& vfs, Renderer& r, const FigureLook& look, float x, float y, float w, float h, bool turning, double time) {
    if (coming_.valid() && coming_.wait_for(std::chrono::seconds(0)) == std::future_status::ready)
        if (auto b = coming_.get()) {
            for (const int t : textures_) r.releaseOverlayTexture(t);
            textures_.clear();
            std::string err;
            for (FigurePart& p : b->parts) {
                textures_.push_back(r.createOverlayTexture(p.picture.rgba.data(), p.picture.w, p.picture.h, err));
                p.picture = {};
            }
            body_ = std::move(b);
        }
    if (!coming_.valid() && !(look_ == look)) {
        look_ = look;
        coming_ = std::async(std::launch::async, [vfs, &r, look] { return loadFigure(vfs, r, look); });  // a copy: the game's folder may change
    }
    const bool logo = !look.model.empty();
    const float passed = static_cast<float>(std::clamp(time - last_, 0.0, 0.1));
    angle_ = turning ? std::fmod(angle_ + std::clamp(time - last_, 0.0, 0.1) * (logo ? 45 : 24), 360.0) : logo ? 0 : 25;
    last_ = time;
    if (target_ && !logo) {
        const float headX = x + w / 2, headY = y + h * 0.16f, away = h * 0.45f;  // how far before him the glass is
        if (std::hypot((*target_)[0] - seen_[0], (*target_)[1] - seen_[1]) > 1) seen_ = *target_, still_ = time;
        const bool idle = time - still_ > 6;  // nobody moves it: back to looking ahead
        const float right = idle ? 0 : std::clamp(std::atan2((*target_)[0] - headX, away) * 57.29578f, -46.0f, 52.0f);
        const float down = idle ? 0 : std::clamp(std::atan2((*target_)[1] - headY, away) * 57.29578f, -28.0f, 30.0f);
        const auto ease = [&](float& v, float to, float speed) { v += (to - v) * (1 - std::exp(-speed * passed)); };
        const float body = kRest + right * (right < 0 ? 0.6f : 0.3f);  // he stands turned to the right: to the left the body helps more
        ease(yaw_, right, 9), ease(pitch_, down, 9), ease(body_yaw_, body, 3.5f);
        arrived_ = body_ && std::abs(yaw_ - right) + std::abs(pitch_ - down) + std::abs(body_yaw_ - body) < 1;
        if (body_) drawFigure(out, *body_, textures_, x, y, w, h, body_yaw_, time, {std::clamp(yaw_ - body_yaw_, -70.0f, 70.0f), pitch_});
        return;
    }
    if (body_) drawFigure(out, *body_, textures_, x, y, w, h, logo ? logoTurn(static_cast<float>(angle_)) : static_cast<float>(angle_), time);
}

}  // namespace qw
