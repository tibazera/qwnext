// qwnext-view: renders a map from a camera position offscreen and writes a PPM (M2 capture tool).
// Usage: qwnext-view --basedir DIR [--game qw] (--map maps/dm2.bsp --pos X Y Z [--angles P Y R] |
//                    --demo FILE.qwd --time SECONDS [--track SLOT]) [--size WxH] [--fov DEG] --out FILE.ppm [--validation]
// With --demo the map comes from the demo and the camera is the tracked player's eye (origin + 22, view angles);
// without --track the first player with a position is used.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

#include "demo/qwd.h"
#include "fs/vfs.h"
#include "proto/svc.h"
#include "render/renderer.h"
#include "world/bsp.h"
#include "world/lightmap.h"

// Plays the demo up to `time` and fills the map name and the tracked player's eye. False on a bad demo.
static bool demoCamera(const std::string& path, float time, int track, std::string& map, qw::Camera& cam, std::string& err) {
    qw::QwdReader rd(path);
    if (!rd.ok()) { err = "cannot open " + path; return false; }
    qw::SvcParser parser{qw::SvcEvents{}};
    qw::QwdRecord rec;
    int outgoing = 0;
    float start = -1;
    while (rd.next(rec)) {
        if (start < 0) start = rec.time;
        if (rec.time - start > time) break;
        if (rec.type == 0) { ++outgoing; continue; }
        if (rec.type == 2) { outgoing = rec.outgoing; continue; }
        if (rec.data.size() < 8) continue;
        int32_t seq;
        std::memcpy(&seq, rec.data.data(), 4);
        if (seq == -1) continue;  // connectionless (the EndOfDemo disconnect)
        qw::MsgReader r(rec.data.data() + 8, rec.data.size() - 8);
        try {
            parser.parse(r, seq & 0x7fffffff, outgoing);
        } catch (const std::exception& e) {
            err = std::string("demo parse: ") + e.what();
            return false;
        }
    }
    if (!rd.error().empty()) { err = rd.error(); return false; }
    if (parser.models.size() < 2) { err = "demo has no map"; return false; }
    map = parser.models[1];
    for (int i = 0; i < qw::kMaxClients; i++) {
        if (track >= 0 && i != track) continue;
        const qw::PlayerState& p = parser.playerStates[i];
        if (track < 0 && p.origin[0] == 0 && p.origin[1] == 0 && p.origin[2] == 0) continue;
        for (int k = 0; k < 3; k++) cam.origin[k] = p.origin[k];
        cam.origin[2] += 22;  // DEFAULT_VIEWHEIGHT
        for (int k = 0; k < 3; k++) cam.angles[k] = p.viewangles[k];
        std::printf("view: demo t=%.1f map %s, tracking slot %d (%s) at %.0f %.0f %.0f\n", time, map.c_str(), i,
                    parser.players[i].userinfo.c_str(), p.origin[0], p.origin[1], p.origin[2]);
        return true;
    }
    err = "no player to track";
    return false;
}

static int usage() {
    std::fprintf(stderr, "usage: qwnext-view --basedir DIR [--game qw] --map maps/X.bsp --pos X Y Z [--angles P Y R] "
                         "[--size WxH] [--fov DEG] --out FILE.ppm [--validation]\n");
    return 2;
}

int main(int argc, char** argv) {
    std::string basedir, game = "qw", map, out, demo;
    float demoTime = 0;
    int track = -1;
    qw::Camera cam;
    uint32_t w = 640, h = 480;
    bool havePos = false;
    qw::RendererOptions opt;
    for (int i = 1; i < argc; i++) {
        auto need = [&](int n) { return i + n < argc; };
        if (!std::strcmp(argv[i], "--basedir") && need(1)) basedir = argv[++i];
        else if (!std::strcmp(argv[i], "--game") && need(1)) game = argv[++i];
        else if (!std::strcmp(argv[i], "--map") && need(1)) map = argv[++i];
        else if (!std::strcmp(argv[i], "--out") && need(1)) out = argv[++i];
        else if (!std::strcmp(argv[i], "--pos") && need(3)) { for (float& v : cam.origin) v = std::strtof(argv[++i], nullptr); havePos = true; }
        else if (!std::strcmp(argv[i], "--angles") && need(3)) { for (float& v : cam.angles) v = std::strtof(argv[++i], nullptr); }
        else if (!std::strcmp(argv[i], "--fov") && need(1)) cam.fovX = std::strtof(argv[++i], nullptr);
        else if (!std::strcmp(argv[i], "--size") && need(1)) { if (std::sscanf(argv[++i], "%ux%u", &w, &h) != 2) return usage(); }
        else if (!std::strcmp(argv[i], "--validation")) opt.validation = true;
        else if (!std::strcmp(argv[i], "--demo") && need(1)) demo = argv[++i];
        else if (!std::strcmp(argv[i], "--time") && need(1)) demoTime = std::strtof(argv[++i], nullptr);
        else if (!std::strcmp(argv[i], "--track") && need(1)) track = std::atoi(argv[++i]);
        else return usage();
    }
    if (!demo.empty()) {
        std::string err;
        if (!demoCamera(demo, demoTime, track, map, cam, err)) { std::fprintf(stderr, "view: %s\n", err.c_str()); return 1; }
        havePos = true;
    }
    if (basedir.empty() || map.empty() || out.empty() || !havePos) return usage();

    qw::Vfs vfs(basedir, game);
    auto bsp = vfs.read(map);
    auto pal = vfs.read("gfx/palette.lmp");
    if (!bsp || !pal || pal->size() < 768) { std::fprintf(stderr, "view: cannot read %s or gfx/palette.lmp\n", map.c_str()); return 1; }
    auto world = qw::loadBspWorld(*bsp);
    if (!world) { std::fprintf(stderr, "view: %s is not a loadable BSP\n", map.c_str()); return 1; }
    std::array<float, 64> styles;
    styles.fill(1.0f);
    auto atlas = qw::buildLightmapAtlas(*world, styles);
    std::array<uint8_t, 768> palette;
    std::memcpy(palette.data(), pal->data(), 768);

    std::string err;
    auto r = qw::Renderer::create(opt, err);
    std::vector<uint8_t> rgba;
    if (!r || !r->loadWorld(*world, atlas, palette, err) || !r->renderOffscreen(cam, w, h, rgba, err)) {
        std::fprintf(stderr, "view: %s\n", err.c_str());
        return 1;
    }
    FILE* f = std::fopen(out.c_str(), "wb");
    if (!f) { std::perror(out.c_str()); return 1; }
    std::fprintf(f, "P6\n%u %u\n255\n", w, h);
    for (size_t i = 0; i < size_t(w) * h; i++) std::fwrite(&rgba[i * 4], 1, 3, f);
    if (std::fclose(f) != 0) { std::perror(out.c_str()); return 1; }
    std::printf("view: %s %ux%u, %zu faces, atlas %u, validation messages %u\n", map.c_str(), w, h, world->faces.size(), atlas.size,
                r->validationMessages());
    return opt.validation && r->validationMessages() ? 1 : 0;
}
