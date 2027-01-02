// qwnext-view: renders a map from a camera position offscreen and writes a PPM (M2 capture tool).
// Usage: qwnext-view --basedir DIR [--game qw] (--map maps/dm2.bsp --pos X Y Z [--angles P Y R] |
//                    --demo FILE.qwd --time SECONDS [--track SLOT]) [--size WxH] [--fov DEG] --out FILE.ppm [--validation] [--hud] [--menu] [--fx] [--bloom] [--sky3d] [--bench]
// --fsr N: r_fsr; --frames N: how many are drawn before the one kept (FSR 2 adds them up), --pan DEG: turning this much between them; --fx: QWNext effects in place of the classic particles; --bloom: r_bloom; --colorlights: r_colorlights; --water ALPHA: QWNext water, 1 = opaque (what a server without watervis leaves a player); --sky3d: r_sky3d; --sky NAME: r_skyname; --msaa N, --aniso N: r_msaa, r_anisotropy; --bench: also the mean GPU time of 2000 such frames.
// --fly FILE: a camera per line (X Y Z PITCH YAW ROLL), --fly-rate N a second; --out is then a command that takes RGBA frames, as ffmpeg does (tools/art/drone.py finds a way through a map).
// --te TYPE AGE: a temp entity (TE_* number, or 100 and 101 for a rocket's and a grenade's trail, 102 for lightning) AGE seconds old, at most 160 units ahead of the camera, on the wall if one is nearer.
// With --demo the map comes from the demo and the camera is the tracked player's eye (origin + 22, view angles);
// without --track the first player with a position is used.
#include <algorithm>
#include <array>
#include <cstdio>
#include <memory>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <map>
#include <optional>
#include <string>
#include <vector>

#include "client/number.h"
#include "client/assets.h"
#include "client/gallery.h"
#include "client/textures.h"
#include "ui/font.h"
#include "ui/rml.h"

#include <RmlUi/Core.h>
#include "ui/hud.h"
#include "ui/menu.h"
#include "client/particles.h"
#include "client/effects.h"
#include "world/pmove.h"
#include "client/scene.h"
#include "demo/player.h"
#include "fs/vfs.h"
#include "proto/svc.h"
#include "render/renderer.h"
#include "world/bsp.h"
#include "world/lightmap.h"

// Plays the demo up to `time` and returns its scene and lightstyles. False (with err) on a bad demo or nobody to track.
static bool demoScene(const std::string& path, float time, int track, qw::Scene& scene, std::vector<std::string>& styles, std::vector<std::string>& precache,
                      std::vector<qw::DrawParticle>& parts, qw::Effects* fx, int trail, const qw::Vfs& vfs, std::string& err) {
    qw::DemoPlayer demo(path);
    qw::Particles particles;
    std::optional<qw::Collision> hulls;
    std::string hullMap;
    for (bool first = true; (first || demo.time() < time) && !demo.finished(); first = false) {  // small steps: particles move with the demo clock. Once even at time 0: the first records
        if (!demo.advance(std::min(0.02, time - demo.time()))) { err = demo.error(); return false; }
        if (!fx) { particles.feed(demo.parser(), demo.parser().now); continue; }
        const qw::SvcParser& p = demo.parser();
        if (p.models.size() > 1 && p.models[1] != hullMap) {
            hullMap = p.models[1];
            hulls.reset();
            if (auto bytes = vfs.read(hullMap)) hulls = qw::Collision::load(*bytes);
        }
        // Nothing lives 4 seconds; feed skips the old events. The odd part of a second lets --time show each moment of a flame.
        if (time - demo.time() > 4 + time - std::floor(time)) continue;
        fx->feed(p, hulls ? &*hulls : nullptr);
        qw::buildScene(p, track, scene);
        for (const qw::SceneEntity& e : scene.entities)  // no models are loaded here: the two trails that matter, by name
            if (e.number && (e.model == "progs/missile.mdl" || e.model == "progs/grenade.mdl"))
                fx->trail(e.number, qw::trailOf(e.model == "progs/missile.mdl" ? 1 : 2, trail), e.origin, p.now);
    }
    for (const qw::Particle& p : particles.live()) parts.push_back({{p.org[0], p.org[1], p.org[2]}, static_cast<uint8_t>(p.color)});
    qw::buildScene(demo.parser(), track, scene);
    styles.assign(demo.parser().lightstyles.begin(), demo.parser().lightstyles.end());
    precache = demo.parser().models;
    if (scene.map.empty()) { err = "demo has no map"; return false; }
    int animated = 0;
    for (const auto& p : styles) animated += p.size() > 1;
    std::printf("view: demo t=%.1f map %s, %d animated lightstyles, tracking slot %d (%s)\n", time, scene.map.c_str(), animated, scene.tracked,
                scene.tracked >= 0 ? demo.parser().players[scene.tracked].userinfo.c_str() : "nobody");
    return true;
}

static int usage() {
    std::fprintf(stderr, "usage: qwnext-view --basedir DIR [--game qw] --map maps/X.bsp --pos X Y Z [--angles P Y R] "
                         "[--size WxH] [--fov DEG] [--scale PERCENT] --out FILE.ppm [--validation]\n");
    return 2;
}

int main(int argc, char** argv) {
    std::vector<std::string> lightstyles, precache;  // from the demo; empty = all normal
    bool listEntities = false;  // --entities: print where each scene entity lands on screen (A2 regions)
    std::string rmlDoc;  // --rml FILE.rml: draw an RmlUi document over the frame
    bool hud = false, menu = false;  // --hud: draw the HUD overlay too; --menu: and the menu (A5 captures)
    std::string basedir, game = "qw", map, out, demo;
    float demoTime = 0;
    int track = -1, trail = 1, explosion = 0;  // --trail, --explosion: r_rockettrail and r_explosiontype
    qw::Scene scene;
    qw::Camera cam;
    uint32_t w = 640, h = 480;
    bool havePos = false;
    int scale = 100, fsr = 0, frames = 1;
    float pan = 0;
    int playerColor = -1;
    bool nova = false;
    float itemHeight = 0;
    std::string sky;
    bool fx = false, bloom = false, colored = false, bench = false, sky3d = false;
    int msaa = 0, aniso = 1;
    qw::Effects effects;
    int te = -1;
    float water = 0;
    std::array<std::array<float, 3>, 5> dyes{};  // --dye
    qw::Assets::NewArt art;
    float teAge = 0;
    std::vector<qw::DrawParticle> particles;
    qw::RendererOptions opt;
    float caustics = 0;
    int refraction = 0;
    int shadows = 0;
    std::string fly;  // --fly FILE: a camera per line (X Y Z PITCH YAW ROLL); --out is then a command that takes RGBA frames
    float flyRate = 60;
    float mapLight = 1, contrast = 1;
    for (int i = 1; i < argc; i++) {
        auto need = [&](int n) { return i + n < argc; };
        if (!std::strcmp(argv[i], "--basedir") && need(1)) basedir = argv[++i];
        else if (!std::strcmp(argv[i], "--game") && need(1)) game = argv[++i];
        else if (!std::strcmp(argv[i], "--map") && need(1)) map = argv[++i];
        else if (!std::strcmp(argv[i], "--out") && need(1)) out = argv[++i];
        else if (!std::strcmp(argv[i], "--refraction") && need(1)) refraction = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--caustics") && need(1)) caustics = qw::realOf(argv[++i]);
        else if (!std::strcmp(argv[i], "--shadows") && need(1)) shadows = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--pos") && need(3)) { for (float& v : cam.origin) v = qw::realOf(argv[++i]); havePos = true; }
        else if (!std::strcmp(argv[i], "--angles") && need(3)) { for (float& v : cam.angles) v = qw::realOf(argv[++i]); }
        else if (!std::strcmp(argv[i], "--fov") && need(1)) cam.fovX = qw::realOf(argv[++i]);
        else if (!std::strcmp(argv[i], "--size") && need(1)) { if (std::sscanf(argv[++i], "%ux%u", &w, &h) != 2) return usage(); }
        else if (!std::strcmp(argv[i], "--validation")) opt.validation = true;
        else if (!std::strcmp(argv[i], "--scale") && need(1)) scale = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--demo") && need(1)) demo = argv[++i];
        else if (!std::strcmp(argv[i], "--time") && need(1)) demoTime = qw::realOf(argv[++i]);
        else if (!std::strcmp(argv[i], "--track") && need(1)) track = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--hud")) hud = true;
        else if (!std::strcmp(argv[i], "--fx")) fx = true;
        else if (!std::strcmp(argv[i], "--te") && need(2)) { te = std::atoi(argv[++i]); teAge = qw::realOf(argv[++i]); }
        else if (!std::strcmp(argv[i], "--trail") && need(1)) trail = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--explosion") && need(1)) explosion = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--fsr") && need(1)) fsr = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--frames") && need(1)) frames = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--pan") && need(1)) pan = static_cast<float>(qw::numberOf(argv[++i]));
        else if (!std::strcmp(argv[i], "--fly") && need(1)) fly = argv[++i];
        else if (!std::strcmp(argv[i], "--map-light") && need(1)) mapLight = qw::realOf(argv[++i]);  // gl_modulate
        else if (!std::strcmp(argv[i], "--contrast") && need(1)) contrast = qw::realOf(argv[++i]);  // v_contrast
        else if (!std::strcmp(argv[i], "--fly-rate") && need(1)) flyRate = std::max(1.0f, qw::realOf(argv[++i]));
        else if (!std::strcmp(argv[i], "--bloom")) bloom = true;
        else if (!std::strcmp(argv[i], "--colorlights")) colored = true;
        else if (!std::strcmp(argv[i], "--water") && need(1)) water = qw::realOf(argv[++i]);
        else if (!std::strcmp(argv[i], "--dye") && need(4) && std::atoi(argv[i + 1]) >= 0 && std::atoi(argv[i + 1]) < 5) {  // 0 water, 1 slime, 2 lava, 3 teleporter, 4 sky, then R G B 0-255
            auto& d = dyes[std::atoi(argv[++i])];
            for (float& c : d) c = qw::numberOf(argv[++i]) / 255.0f;
        }
        else if (!std::strcmp(argv[i], "--sky3d")) sky3d = true;
        else if (!std::strcmp(argv[i], "--sky") && i + 1 < argc) sky = argv[++i];
        else if (!std::strcmp(argv[i], "--msaa") && need(1)) msaa = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--aniso") && need(1)) aniso = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--newart") && need(1)) {
            const std::string s = argv[++i];
            auto has = [&](const char* k) { return s == "all" || s.find(k) != std::string::npos; };
            art.world = has("competitive") ? 6 : has("world"), art.weapons = has("weapons"), art.items = has("items"), art.players = has("players");
        }
        else if (!std::strcmp(argv[i], "--skin") && need(2)) { art.skins[argv[i + 1]] = argv[i + 2]; i += 2; }  // WEAPON ID, after client/arsenal.h
        else if (!std::strcmp(argv[i], "--item-height") && need(1)) itemHeight = qw::realOf(argv[++i]);  // cl_model_height; below 0: cl_model_bobbing
        else if (!std::strcmp(argv[i], "--bench")) bench = true;
        else if (!std::strcmp(argv[i], "--nova")) nova = true;  // the new look (without it: fire and smoke)
        else if (!std::strcmp(argv[i], "--color") && need(1)) playerColor = std::clamp(std::atoi(argv[++i]), 0, qw::kLastColor);  // of the next --model progs/player.mdl
        else if (!std::strcmp(argv[i], "--model") && need(6)) {  // NAME X Y Z YAW FRAME: a model standing in the map, to look at new art
            qw::SceneEntity e;
            e.model = argv[++i];
            for (float& v : e.origin) v = qw::realOf(argv[++i]);
            e.angles[1] = qw::realOf(argv[++i]);
            e.frame = std::atoi(argv[++i]);
            if (e.model == "progs/player.mdl") {
                static constexpr int kSome[] = {4, 13, 22};
                const int c = playerColor >= 0 ? playerColor : kSome[scene.entities.size() % 3];
                e.colors = qw::colorPair(c, c), e.slot = static_cast<int>(scene.entities.size());
            }
            if (const size_t at = e.model.find('#'); at != std::string::npos) {  // NAME#SKIN
                e.skinnum = std::atoi(e.model.c_str() + at + 1);
                e.model.resize(at);
            }
            e.number = 900 + static_cast<int>(scene.entities.size());
            precache.push_back(e.model);
            scene.entities.push_back(e);
        }
        else if (!std::strcmp(argv[i], "--rml") && i + 1 < argc) rmlDoc = argv[++i];
        else if (!std::strcmp(argv[i], "--entities")) listEntities = true;
        else if (!std::strcmp(argv[i], "--menu")) hud = menu = true;
        else return usage();
    }
    effects.explosions = explosion;
    if (!nova) effects.blasts = effects.trails = effects.impacts = effects.gore = effects.gates = effects.bolts = qw::Effects::Fire;
    if (!demo.empty()) {
        std::string err;
        if (!demoScene(demo, demoTime, track, scene, lightstyles, precache, particles, fx ? &effects : nullptr, trail, qw::Vfs(basedir, game), err)) {
            std::fprintf(stderr, "view: %s: %s\n", demo.c_str(), err.c_str());
            return 1;
        }
        if (fx) std::erase_if(scene.entities, [](const qw::SceneEntity& e) { return e.model == "progs/s_explod.spr"; });
        map = scene.map;
        if (scene.tracked >= 0 && !havePos) {  // an explicit --pos wins over the followed player
            for (int k = 0; k < 3; k++) { cam.origin[k] = scene.eye[k]; cam.angles[k] = scene.angles[k]; }
            havePos = true;
        }  // else: --pos, or the map's spawn point once the map is loaded (M2-D4)
    }
    if (basedir.empty() || map.empty() || out.empty() || (!havePos && demo.empty())) return usage();

    qw::Vfs vfs(basedir, game);
    std::string err;
    auto r = qw::Renderer::create(opt, err);
    if (!r) { std::fprintf(stderr, "view: %s\n", err.c_str()); return 1; }
    qw::Assets assets(vfs, *r);
    assets.art = art;
    const bool museum = map == qw::kGalleryMap;
    if (museum) {  // as the client does: the skins before the map
        for (const qw::WeaponSkin& s : qw::findSkins(vfs)) assets.gallery.skins[s.weapon].push_back(s);
        if (const auto bodies = qw::Assets::ownBodies(vfs); !bodies.empty()) assets.gallery.skins["player"] = bodies;
        assets.plateFont = "ui/fonts/SairaCondensed-Bold.ttf";
    }
    if (!assets.loadPalette(err) || !assets.loadMap(map, err, precache)) { std::fprintf(stderr, "view: %s\n", err.c_str()); return 1; }
    if (!havePos) {  // a demo with nobody to follow: the spawn point, at eye height
        const auto& sp = assets.spawn();
        if (!sp) { std::fprintf(stderr, "view: %s has no player to track and %s no spawn point; pass --pos\n", demo.c_str(), map.c_str()); return 1; }
        for (int k = 0; k < 3; k++) cam.origin[k] = sp->origin[k];
        cam.origin[2] += 22;
        cam.angles[0] = cam.angles[2] = 0;
        cam.angles[1] = sp->yaw;
        std::printf("view: nobody to track; camera at the spawn point %.0f %.0f %.0f yaw %.0f\n", sp->origin[0], sp->origin[1], sp->origin[2], sp->yaw);
    }
    std::array<std::string, 64> styleArr;
    for (size_t i = 0; i < lightstyles.size() && i < styleArr.size(); i++) styleArr[i] = lightstyles[i];
    if (!lightstyles.empty() && !assets.animateLights(styleArr, demoTime, false, err)) { std::fprintf(stderr, "view: %s\n", err.c_str()); return 1; }
    assets.ownFire = fx;
    assets.itemBob = itemHeight < 0;
    assets.itemHeight = itemHeight;
    std::vector<qw::DrawEntity> draw = assets.resolve(scene, demoTime);
    if (listEntities) {
        const qw::Mat4 m = qw::viewProjection(cam, float(w) / float(h));
        for (const qw::SceneEntity& e : scene.entities) {
            float c[4];
            for (int i = 0; i < 4; i++) c[i] = m[0 * 4 + i] * e.origin[0] + m[1 * 4 + i] * e.origin[1] + m[2 * 4 + i] * e.origin[2] + m[12 + i];
            if (c[3] <= 1) continue;  // behind or at the camera
            const float px = (c[0] / c[3] + 1) * 0.5f * w, py = (c[1] / c[3] + 1) * 0.5f * h;
            if (px < 0 || py < 0 || px >= w || py >= h) continue;
            std::printf("entity %s origin %.0f %.0f %.0f screen %.0f %.0f depth %.0f\n", e.model.c_str(), e.origin[0], e.origin[1], e.origin[2], px, py, c[3]);
        }
    }
    std::vector<uint8_t> rgba;
    qw::Overlay overlay;
    std::unique_ptr<qw::Font> font;
    if (hud) {
        font = std::make_unique<qw::Font>(*r, qw::defaultFontPath(), 18);
        if (!font->ok()) { std::fprintf(stderr, "view: %s\n", font->error().c_str()); return 1; }
        qw::HudState hs{false, map, demo.empty() ? "camera livre" : "demo " + demo, demo.empty() ? "view" : "playing", "", ""};
        qw::buildHud(overlay, *font, hs, static_cast<int>(w), static_cast<int>(h));
        if (menu) {
            qw::Menu m;
            m.canResume = true;
            m.input = "qw.example.net:27500";
            m.status = "exemplo de aviso";
            m.build(overlay, *font, static_cast<int>(w), static_cast<int>(h));
        }
    }
    std::unique_ptr<qw::RmlUi> rml;
    if (!rmlDoc.empty()) {
        const std::string mainFont = qw::uiFontPath();
        rml = qw::RmlUi::create(*r, mainFont, static_cast<int>(w), static_cast<int>(h), err,
                                mainFont.substr(0, mainFont.find_last_of("/\\")));  // bundled faces sit next to it
        if (!rml) { std::fprintf(stderr, "view: %s\n", err.c_str()); return 1; }
        Rml::ElementDocument* doc = rml->context().LoadDocument(rmlDoc);
        if (!doc) { std::fprintf(stderr, "view: cannot load %s\n", rmlDoc.c_str()); return 1; }
        doc->Show();
        rml->render(overlay);
        std::printf("view: rml %s, %zu draws\n", rmlDoc.c_str(), overlay.draws.size());
    }
    r->setRenderScale(scale);
    r->setFsr(fsr);
    std::optional<qw::Collision> hulls;
    if (auto bytes = vfs.read(map)) hulls = qw::Collision::load(*bytes);
    if (te >= 0) {
        float f[3], right[3], up[3];
        qw::angleVectors(cam.angles, f, right, up);
        qw::TempEvent e{te, 4, {cam.origin[0] + f[0] * 160, cam.origin[1] + f[1] * 160, cam.origin[2] + f[2] * 160}, demoTime - teAge};
        if (hulls) {  // on the wall, if there is one before that
            const auto t = hulls->traceLine({{}}, cam.origin, e.pos);
            for (int k = 0; k < 3; k++) e.pos[k] = t.endpos[k] - (t.fraction < 1 ? f[k] * (te == 3 ? 8 : 1) : 0);
        }
        if (fx && te == 102) {  // a lightning beam swept over the wall, until AGE seconds ago
            for (int i = 0; i <= 12; i++) {
                const float s = (i - 12) * 5.0f, at[3] = {e.pos[0] + right[0] * s, e.pos[1] + right[1] * s, e.pos[2]};
                effects.bolt(at, hulls ? &*hulls : nullptr, e.time - (12 - i) * 0.04);
            }
        } else if (fx && te >= 100) {  // 100 a rocket, 101 a grenade: one that flew across the view until AGE seconds ago
            for (int i = 0; i <= 40; i++) {
                const float s = (i - 20) * 8.0f, at[3] = {e.pos[0] + right[0] * s, e.pos[1] + right[1] * s, e.pos[2] + s * 0.15f};
                effects.trail(1, te == 100 ? 1 : 2, at, e.time - (40 - i) * 0.01);
            }
        } else if (fx) effects.effect(e, hulls ? &*hulls : nullptr);
        else {
            qw::Particles one;
            one.effect(e);
            for (double t = e.time; t < demoTime; t += 0.02) one.run(t);
            for (const qw::Particle& q : one.live()) particles.push_back({{q.org[0], q.org[1], q.org[2]}, static_cast<uint8_t>(q.color)});
        }
    }
    r->setParticles(particles);
    if (fx) {
        bool clear = false;
        effects.flames(scene, cam.origin, demoTime);
        const std::vector<qw::FxParticle> fresh = effects.take(clear, hulls ? &*hulls : nullptr);
        r->addFx(fresh, effects.clock(demoTime), clear);
        std::printf("view: %zu effect particles emitted\n", fresh.size());
    }
    cam.wet = hulls && hulls->pointContents(cam.origin) == qw::kContentsWater;
    r->setWater(water);
    r->setRefraction(refraction);
    r->setMapColors(dyes);
    r->setSky3d(sky3d);
    if (!sky.empty()) {
        const auto box = qw::loadSkybox(vfs, sky);
        if (!box) { std::fprintf(stderr, "view: no sky %s\n", sky.c_str()); return 1; }
        r->setSkybox(box->faces.data(), box->size);
    }
    r->setSmoothing(msaa, aniso);
    if (bloom) r->setBloom(0.55f);
    r->setCaustics(caustics);
    r->setMapLight(mapLight);
    r->setContrast(contrast);
    r->setShadows(qw::shadowsOf(scene, shadows, cam.origin));
    r->setLights(assets.lights(scene, colored));
    if (!fly.empty()) {
        std::ifstream path(fly);
#ifdef _WIN32
        FILE* to = _popen(out.c_str(), "wb");
#else
        FILE* to = popen(out.c_str(), "w");
#endif
        if (!path || !to) { std::fprintf(stderr, "view: cannot fly %s\n", fly.c_str()); return 1; }
        int n = 0;
        bool good = true;
        for (qw::Camera& c = cam; good && path >> c.origin[0] >> c.origin[1] >> c.origin[2] >> c.angles[0] >> c.angles[1] >> c.angles[2]; n++) {
            const double t = demoTime + n / flyRate;
            c.time = static_cast<float>(t);
            c.wet = hulls && hulls->pointContents(c.origin) == qw::kContentsWater;
            if (museum) {
                assets.gallery.sight.look(c.origin);
                scene.entities = qw::galleryEntities(t, assets.gallery);
                for (const qw::GalleryPlate& p : qw::gallerySigns(assets.gallery, true)) {
                    qw::SceneEntity e;
                    e.plate = p.text;
                    std::copy_n(p.at, 3, e.origin);
                    e.angles[1] = p.yaw, e.hang[0] = p.wide, e.hang[1] = p.high;
                    scene.entities.push_back(std::move(e));
                }
            }
            draw = assets.resolve(scene, t);
            if (fx) {
                bool clear = false;
                effects.flames(scene, c.origin, t);
                const std::vector<qw::FxParticle> fresh = effects.take(clear, hulls ? &*hulls : nullptr);
                r->addFx(fresh, effects.clock(t), clear);
            }
            r->setShadows(qw::shadowsOf(scene, shadows, c.origin));
            good = r->renderOffscreen(c, draw, w, h, rgba, err, nullptr) && std::fwrite(rgba.data(), 4, size_t(w) * h, to) == size_t(w) * h;
        }
#ifdef _WIN32
        good = _pclose(to) == 0 && good;
#else
        good = pclose(to) == 0 && good;
#endif
        std::printf("view: flew %d frames%s\n", n, good ? "" : ", and failed");
        return good ? 0 : 1;
    }
    cam.time = demoTime;
    cam.angles[1] -= pan * static_cast<float>(frames - 1);  // the last frame looks where it was asked to
    for (; frames > 1; frames--, cam.angles[1] += pan)
        if (!r->renderOffscreen(cam, draw, w, h, rgba, err, nullptr)) { std::fprintf(stderr, "view: %s\n", err.c_str()); return 1; }
    if (!r->renderOffscreen(cam, draw, w, h, rgba, err, hud || rml ? &overlay : nullptr)) {
        std::fprintf(stderr, "view: %s\n", err.c_str());
        return 1;
    }
    if (bench) {
        for (int i = 0; i < 2000; i++)
            if (!r->renderOffscreen(cam, draw, w, h, rgba, err, nullptr)) { std::fprintf(stderr, "view: %s\n", err.c_str()); return 1; }
        std::printf("view: bench %.1f us of GPU per frame\n", r->gpuMicros());
    }
    FILE* f = std::fopen(out.c_str(), "wb");
    if (!f) { std::perror(out.c_str()); return 1; }
    std::fprintf(f, "P6\n%u %u\n255\n", w, h);
    for (size_t i = 0; i < size_t(w) * h; i++) std::fwrite(&rgba[i * 4], 1, 3, f);
    if (std::fclose(f) != 0) { std::perror(out.c_str()); return 1; }
    std::printf("view: %s %ux%u, %zu faces, atlas %u, %zu models drawn, validation messages %u\n", map.c_str(), w, h,
                assets.faces(), assets.atlasSize(), draw.size(), r->validationMessages());
    return opt.validation && r->validationMessages() ? 1 : 0;
}
