// qwnext: the windowed client (M2). For now it plays a QWD in a window; live spectating comes next.
// Usage: qwnext --basedir DIR [--game qw] --demo FILE.qwd [--track SLOT] [--size WxH] [--validation]
//               [--selftest SECONDS]
// Keys: Space pause/resume, Tab next player, Esc quit. The window title is the interim HUD (map, source, state,
// demo time) until the RmlUi HUD lands (M2-D3).
// --selftest runs the demo for SECONDS of wall time at 4x speed, pausing once and resizing the window once, and
// exits non-zero if a frame fails, validation reports anything or the demo clock misbehaves.
#include <SDL3/SDL.h>
#include <SDL3/SDL_vulkan.h>
#include <vulkan/vulkan.h>

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

#include "client/assets.h"
#include "client/scene.h"
#include "demo/player.h"
#include "fs/vfs.h"
#include "render/renderer.h"

namespace {

int usage() {
    std::fprintf(stderr, "usage: qwnext --basedir DIR [--game qw] --demo FILE.qwd [--track SLOT] [--size WxH] [--validation] "
                         "[--selftest SECONDS]\n");
    return 2;
}

int fail(const std::string& what) {
    std::fprintf(stderr, "qwnext: %s\n", what.c_str());
    return 1;
}

std::string clockText(double t) {
    char b[32];
    std::snprintf(b, sizeof b, "%d:%04.1f", static_cast<int>(t) / 60, t - 60 * (static_cast<int>(t) / 60));
    return b;
}

}  // namespace

int main(int argc, char** argv) {
    std::string basedir, game = "qw", demoPath;
    int track = -1, w = 1280, h = 720;
    double selftest = 0;
    qw::RendererOptions opt;
    for (int i = 1; i < argc; i++) {
        auto need = [&](int n) { return i + n < argc; };
        if (!std::strcmp(argv[i], "--basedir") && need(1)) basedir = argv[++i];
        else if (!std::strcmp(argv[i], "--game") && need(1)) game = argv[++i];
        else if (!std::strcmp(argv[i], "--demo") && need(1)) demoPath = argv[++i];
        else if (!std::strcmp(argv[i], "--track") && need(1)) track = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--size") && need(1)) { if (std::sscanf(argv[++i], "%dx%d", &w, &h) != 2) return usage(); }
        else if (!std::strcmp(argv[i], "--validation")) opt.validation = true;
        else if (!std::strcmp(argv[i], "--selftest") && need(1)) selftest = std::atof(argv[++i]);
        else return usage();
    }
    if (basedir.empty() || demoPath.empty() || w <= 0 || h <= 0) return usage();

    if (!SDL_Init(SDL_INIT_VIDEO)) return fail(std::string("SDL_Init: ") + SDL_GetError());
    struct SdlQuit { ~SdlQuit() { SDL_Quit(); } } sdlQuit;
    SDL_Window* win = SDL_CreateWindow("QWNext", w, h, SDL_WINDOW_VULKAN | SDL_WINDOW_RESIZABLE);
    if (!win) return fail(std::string("SDL_CreateWindow: ") + SDL_GetError());
    struct WinClose { SDL_Window* w; ~WinClose() { SDL_DestroyWindow(w); } } winClose{win};

    Uint32 extCount = 0;
    const char* const* exts = SDL_Vulkan_GetInstanceExtensions(&extCount);
    if (!exts) return fail(std::string("SDL_Vulkan_GetInstanceExtensions: ") + SDL_GetError());
    for (Uint32 i = 0; i < extCount; i++) opt.instanceExtensions.push_back(exts[i]);

    std::string err;
    auto r = qw::Renderer::create(opt, err);
    if (!r) return fail(err);
    VkSurfaceKHR surface = VK_NULL_HANDLE;
    if (!SDL_Vulkan_CreateSurface(win, static_cast<VkInstance>(r->vkInstance()), nullptr, &surface))
        return fail(std::string("SDL_Vulkan_CreateSurface: ") + SDL_GetError());
    if (!r->attachSurface(reinterpret_cast<uint64_t>(surface), err)) return fail(err);

    qw::Vfs vfs(basedir, game);
    qw::Assets assets(vfs, *r);
    if (!assets.loadPalette(err)) return fail(err);
    qw::DemoPlayer demo(demoPath);
    if (!demo.ok()) return fail(demo.error());

    qw::Camera cam;
    qw::Scene scene;
    int serverdatas = -1;
    std::string title;
    Uint64 last = SDL_GetTicksNS(), started = last;
    bool quit = false, resized = false, pausedOnce = false, pauseChecked = false;
    double pausedAt = 0;
    unsigned frames = 0;
    const double speed = selftest > 0 ? 4.0 : 1.0;

    while (!quit) {
        SDL_Event ev;
        while (SDL_PollEvent(&ev)) {
            if (ev.type == SDL_EVENT_QUIT) quit = true;
            if (ev.type == SDL_EVENT_KEY_DOWN) {
                if (ev.key.key == SDLK_ESCAPE) quit = true;
                if (ev.key.key == SDLK_SPACE) demo.setPaused(!demo.paused());
                if (ev.key.key == SDLK_TAB) {  // next current player
                    for (int k = 1; k <= qw::kMaxClients; k++) {
                        int s = (scene.tracked + k) % qw::kMaxClients;
                        if (qw::playerCurrent(demo.parser(), s)) { track = s; break; }
                    }
                }
            }
        }
        const Uint64 now = SDL_GetTicksNS();
        const double dt = (now - last) / 1e9;
        last = now;
        const double wall = (now - started) / 1e9;

        if (selftest > 0) {  // scripted checks: pause at 25% for a while, resize at 50%, stop at 100%
            if (!pausedOnce && wall > selftest * 0.25) { demo.setPaused(true); pausedAt = demo.time(); pausedOnce = true; }
            if (pausedOnce && !pauseChecked && wall > selftest * 0.35) {
                if (demo.time() != pausedAt) return fail("selftest: demo clock moved while paused");
                demo.setPaused(false);
                pauseChecked = true;
            }
            if (!resized && wall > selftest * 0.5) { SDL_SetWindowSize(win, w * 3 / 4, h * 3 / 4); resized = true; }
            if (wall > selftest) quit = true;
        }

        if (!demo.advance(dt * speed)) return fail(demo.error());
        if (demo.serverdataCount() != serverdatas && demo.parser().models.size() >= 2) {  // first map or a map change
            serverdatas = demo.serverdataCount();
            if (!assets.loadMap(demo.parser().models[1], err)) return fail(err);
        }
        qw::buildScene(demo.parser(), track, scene);
        if (scene.tracked >= 0)
            for (int k = 0; k < 3; k++) { cam.origin[k] = scene.eye[k]; cam.angles[k] = scene.angles[k]; }
        // else: keep the last camera (free camera fallback, M2-D4)

        int pw = 0, ph = 0;
        SDL_GetWindowSizeInPixels(win, &pw, &ph);
        if (!assets.map().empty()) {
            const auto draw = assets.resolve(scene, demo.time());
            if (!r->present(cam, draw, static_cast<uint32_t>(pw), static_cast<uint32_t>(ph), err)) return fail(err);
            ++frames;
        }
        std::string t = "QWNext - demo " + assets.map() + " - " + (demo.finished() ? "end" : demo.paused() ? "paused" : "playing") +
                        " " + clockText(demo.time());
        if (scene.tracked >= 0) {
            const std::string& ui = demo.parser().players[scene.tracked].userinfo;
            size_t n = ui.find("\\name\\");
            if (n != std::string::npos) t += " - " + ui.substr(n + 6, ui.find('\\', n + 6) - (n + 6));
        }
        if (t != title) { SDL_SetWindowTitle(win, t.c_str()); title = t; }
        if (demo.finished() && selftest <= 0) SDL_Delay(16);  // idle at the end; Esc closes
    }

    std::printf("qwnext: %u frames, demo %s at %s%s, validation messages %u\n", frames, assets.map().c_str(),
                clockText(demo.time()).c_str(), demo.finished() ? " (end)" : "", r->validationMessages());
    if (selftest > 0) {
        if (!frames || !pauseChecked || !resized) return fail("selftest: did not render, pause or resize");
        if (opt.validation && r->validationMessages()) return fail("selftest: validation messages");
        std::printf("CLIENT SELFTEST: PASS\n");
    }
    return 0;
}
