// qwnext: the windowed client (M2): plays a QWD or spectates a server live, in a window.
// Usage: qwnext --basedir DIR [--game qw] (--demo FILE.qwd | --connect HOST:PORT) [--track SLOT] [--size WxH]
//               [--validation] [--selftest SECONDS]
// Live mode is POSIX-only for now (the map download code); Windows builds play demos.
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
#include <memory>
#include <string>

#include "client/assets.h"
#ifndef _WIN32
#include "client/live.h"
#endif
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
    std::string basedir, game = "qw", demoPath, server;
    int track = -1, w = 1280, h = 720;
    double selftest = 0;
    qw::RendererOptions opt;
    for (int i = 1; i < argc; i++) {
        auto need = [&](int n) { return i + n < argc; };
        if (!std::strcmp(argv[i], "--basedir") && need(1)) basedir = argv[++i];
        else if (!std::strcmp(argv[i], "--game") && need(1)) game = argv[++i];
        else if (!std::strcmp(argv[i], "--demo") && need(1)) demoPath = argv[++i];
        else if (!std::strcmp(argv[i], "--connect") && need(1)) server = argv[++i];
        else if (!std::strcmp(argv[i], "--track") && need(1)) track = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--size") && need(1)) { if (std::sscanf(argv[++i], "%dx%d", &w, &h) != 2) return usage(); }
        else if (!std::strcmp(argv[i], "--validation")) opt.validation = true;
        else if (!std::strcmp(argv[i], "--selftest") && need(1)) selftest = std::atof(argv[++i]);
        else return usage();
    }
    if (basedir.empty() || demoPath.empty() == server.empty() || w <= 0 || h <= 0) return usage();
#ifdef _WIN32
    if (!server.empty()) return fail("live mode is not available on Windows yet; use --demo");
#endif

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
    const bool live = !server.empty();
    qw::DemoPlayer demo(live ? std::string() : demoPath);
    if (!live && !demo.ok()) return fail(demo.error());
#ifndef _WIN32
    std::unique_ptr<qw::LiveSession> session;
    if (live) {
        qw::LiveOptions lo;
        lo.server = server;
        lo.basedir = basedir;
        lo.name = "qwnext";
        session = std::make_unique<qw::LiveSession>(lo);
        if (!session->start()) return fail(session->error());
    }
    auto parser = [&]() -> const qw::SvcParser& { return session ? session->parser() : demo.parser(); };
#else
    auto parser = [&]() -> const qw::SvcParser& { return demo.parser(); };
#endif
    std::string mapKey;  // map name + servercount of what is loaded

    qw::Camera cam;
    qw::Scene scene;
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
                if (ev.key.key == SDLK_SPACE && !live) demo.setPaused(!demo.paused());
                if (ev.key.key == SDLK_TAB) {  // next current player
                    for (int k = 1; k <= qw::kMaxClients; k++) {
                        int s = (scene.tracked + k) % qw::kMaxClients;
                        if (qw::playerCurrent(parser(), s)) { track = s; break; }
                    }
                }
            }
        }
        const Uint64 now = SDL_GetTicksNS();
        const double dt = (now - last) / 1e9;
        last = now;
        const double wall = (now - started) / 1e9;

        if (selftest > 0 && !live) {  // scripted checks: pause at 25% for a while, resize at 50%, stop at 100%
            if (!pausedOnce && wall > selftest * 0.25) { demo.setPaused(true); pausedAt = demo.time(); pausedOnce = true; }
            if (pausedOnce && !pauseChecked && wall > selftest * 0.35) {
                if (demo.time() != pausedAt) return fail("selftest: demo clock moved while paused");
                demo.setPaused(false);
                pauseChecked = true;
            }
            if (!resized && wall > selftest * 0.5) { SDL_SetWindowSize(win, w * 3 / 4, h * 3 / 4); resized = true; }
            if (wall > selftest) quit = true;
        }

        bool ready = true;  // the protocol state describes a complete scene
#ifndef _WIN32
        if (session) {
            // ponytail: a fixed number of non-blocking steps per frame drains the socket at any sane packet rate.
            for (int k = 0; k < 64; k++)
                if (!session->step(0)) return fail("live: " + session->error());
            ready = session->active();
            if (selftest > 0 && wall > selftest) quit = true;
        } else
#endif
        if (!demo.advance(dt * speed)) return fail(demo.error());
        const qw::SvcParser& ps = parser();
        if (ready && ps.models.size() >= 2) {  // first map or a map change
            const std::string key = ps.models[1] + "#" + std::to_string(ps.servercount);
            if (key != mapKey) {
                mapKey = key;
                if (!assets.loadMap(ps.models[1], err)) return fail(err);
            }
        }
        qw::buildScene(ps, track, scene);
        if (scene.tracked >= 0)
            for (int k = 0; k < 3; k++) { cam.origin[k] = scene.eye[k]; cam.angles[k] = scene.angles[k]; }
        // else: keep the last camera (free camera fallback, M2-D4)

        int pw = 0, ph = 0;
        SDL_GetWindowSizeInPixels(win, &pw, &ph);
        if (!assets.map().empty()) {
            const auto draw = assets.resolve(scene, live ? wall : demo.time());
            if (!r->present(cam, draw, static_cast<uint32_t>(pw), static_cast<uint32_t>(ph), err)) return fail(err);
            ++frames;
        }
        std::string t = live ? "QWNext - live " + server + " " + assets.map() + " - " + (ready ? "spectating" : "connecting")
                             : "QWNext - demo " + assets.map() + " - " + (demo.finished() ? "end" : demo.paused() ? "paused" : "playing") +
                                   " " + clockText(demo.time());
        if (scene.tracked >= 0) {
            const std::string& ui = parser().players[scene.tracked].userinfo;
            size_t n = ui.find("\\name\\");
            if (n != std::string::npos) t += " - " + ui.substr(n + 6, ui.find('\\', n + 6) - (n + 6));
        }
        if (t != title) { SDL_SetWindowTitle(win, t.c_str()); title = t; }
        if (!live && demo.finished() && selftest <= 0) SDL_Delay(16);  // idle at the end; Esc closes
    }
#ifndef _WIN32
    if (session) session->finish();
#endif

    if (live) std::printf("qwnext: %u frames, live %s, validation messages %u\n", frames, assets.map().c_str(), r->validationMessages());
    else std::printf("qwnext: %u frames, demo %s at %s%s, validation messages %u\n", frames, assets.map().c_str(),
                     clockText(demo.time()).c_str(), demo.finished() ? " (end)" : "", r->validationMessages());
    if (selftest > 0) {
        if (!frames || (!live && (!pauseChecked || !resized))) return fail("selftest: did not render, pause or resize");
        if (opt.validation && r->validationMessages()) return fail("selftest: validation messages");
        std::printf("CLIENT SELFTEST: PASS\n");
    }
    return 0;
}
