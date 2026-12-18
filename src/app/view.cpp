// qwnext-view: renders a map from a camera position offscreen and writes a PPM (M2 capture tool).
// Usage: qwnext-view --basedir DIR [--game qw] --map maps/dm2.bsp --pos X Y Z [--angles P Y R] [--size WxH]
//                    [--fov DEG] --out FILE.ppm [--validation]
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

#include "fs/vfs.h"
#include "render/renderer.h"
#include "world/bsp.h"
#include "world/lightmap.h"

static int usage() {
    std::fprintf(stderr, "usage: qwnext-view --basedir DIR [--game qw] --map maps/X.bsp --pos X Y Z [--angles P Y R] "
                         "[--size WxH] [--fov DEG] --out FILE.ppm [--validation]\n");
    return 2;
}

int main(int argc, char** argv) {
    std::string basedir, game = "qw", map, out;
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
        else return usage();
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
