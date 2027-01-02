// qwnext: the windowed client (M2): plays a QWD or spectates a server live, in a window.
// Usage: qwnext [--basedir DIR] [--game qw] [--demo FILE.qwd | --connect HOST:PORT] [--track SLOT] [--size WxH]
//               [--font FILE.ttf] [--validation] [--selftest SECONDS] [--timedemo]
// Without a source it opens on the menu (docs/modulos/app-client.md).
// Keys: Esc menu, Space pause/resume (demo), Tab next player. HUD bar at the bottom: state, source, player, map, time.
// --selftest runs the source for SECONDS of wall time (demo at 4x, pausing once and resizing once), opens and
// closes the menu, and exits non-zero if a frame fails, validation reports anything or the demo clock misbehaves.
// --timedemo plays --demo as fast as it can, one frame per distinct record time (ezQuake's and FTE's rule), then prints
// the frame rate and the slowest frames and exits. --selftest is no benchmark: it resizes the window half way.
#include <SDL3/SDL.h>
#include "client/share.h"
#include <SDL3/SDL_main.h>  // UTF-8 argv on Windows
#include <SDL3/SDL_vulkan.h>
#ifndef _WIN32
#include <unistd.h>
#endif

#include "app/win_keys.h"
#include "app/frame_wait.h"
#include "app/freeze.h"
#include <vulkan/vulkan.h>

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cmath>
#include <map>
#include <mutex>
#include <set>
#include <sstream>
#include <utility>
#include <cstdio>
#include <ctime>
#include <filesystem>
#include <future>
#include <functional>
#include <fstream>
#include <iterator>
#include <deque>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <optional>
#include <random>
#include <string>
#include <unordered_map>
#include <vector>

#include "app/local_server.h"
#include "client/number.h"
#include "client/crosshair.h"
#include "client/minimap.h"
#include "client/ezhud.h"
#include "ui/hud_draw.h"
#include "ui/netgraph.h"
#include "ui/pointer.h"
#include "ui/race_view.h"
#include "client/arsenal.h"
#include "client/matchstrip.h"
#include "client/assets.h"
#include "client/live.h"
#include "client/scene.h"
#include "client/console.h"
#include "client/cfgimport.h"
#include "client/particles.h"
#include "client/effects.h"
#include "client/control.h"
#include "client/director.h"
#include "client/gallery.h"
#include "client/race.h"
#include "client/video_test.h"
#include "client/figure.h"
#include "client/viewkick.h"
#include "client/fchecks.h"
#include "client/csqc_host.h"
#include "client/motion.h"
#include "client/mouse.h"
#include "app/smooth.h"
#include <stb_image_write.h>
#include "client/obituary.h"
#include "client/pacing.h"
#include "client/script.h"
#include "client/updater.h"
#include "client/hub.h"
#include "client/league.h"
#include "client/video.h"
#include "client/settings.h"
#include "client/teamplay.h"
#include "client/texcache.h"
#include "client/textures.h"
#include "client/sound.h"
#include "client/match.h"
#include "world/pmove.h"
#include "proto/qwchar.h"
#include "app/startup.h"
#include "demo/moments.h"
#include "demo/mvdz.h"
#include "demo/player.h"
#include "demo/qwd.h"
#include "fs/vfs.h"
#include "render/renderer.h"
#include "ui/font.h"
#include "ui/hud.h"
#include "ui/menu.h"
#include "ui/screens.h"

namespace {

// The Demos page: *.qwd and *.mvd in basedir/<game>/ and basedir/<game>/demos/, newest first.
// A test drives the window with events of its own; the keys and the mouse of whoever is at the PC are not for it.
thread_local bool pushing = false;
bool pushOwn(SDL_Event& e) {
    pushing = true;
    const bool ok = SDL_PushEvent(&e);
    pushing = false;
    return ok;
}
bool SDLCALL onlyOwn(void*, SDL_Event* e) { return pushing || e->type < SDL_EVENT_KEY_DOWN || e->type >= SDL_EVENT_JOYSTICK_AXIS_MOTION; }

bool gMessageBox = false;  // a person started us (no selftest): errors also go to a dialog, stderr may be invisible

int usage() {
    std::fprintf(stderr, "usage: qwnext [--basedir DIR] [--game qw] [--demo FILE.qwd | --connect HOST:PORT] [--track SLOT] [--size WxH]\n"
                         "              [--font FILE.ttf] [--validation] [--selftest SECONDS] [--timedemo]\n");
    return 2;
}

int fail(const std::string& what) {
    std::fprintf(stderr, "qwnext: %s\n", what.c_str());
    if (gMessageBox) SDL_ShowSimpleMessageBox(SDL_MESSAGEBOX_ERROR, "QWNext", (what.find("returned -4") == std::string::npos && what.find("stopped answering") == std::string::npos ? what : "The graphics card stopped answering and Windows restarted its driver. Open QWNext again.\n\n" + what).c_str(), nullptr);  // -4: VK_ERROR_DEVICE_LOST
    return 1;
}

std::string clockText(double t) {
    char b[32];
    std::snprintf(b, sizeof b, "%d:%04.1f", static_cast<int>(t) / 60, t - 60 * (static_cast<int>(t) / 60));
    return b;
}

}  // namespace

// Quake counts the buttons left, right, middle (mouse1-3); SDL left, middle, right.
static std::string quakeMouseName(int b) {
    return "mouse" + std::to_string(b == SDL_BUTTON_RIGHT ? 2 : b == SDL_BUTTON_MIDDLE ? 3 : b);
}

// The Quake name of a key (Settings::keyName spelling), empty if it has none.
static std::string quakeKeyName(SDL_Keycode k) {
    switch (k) {
        case SDLK_TAB: return "tab"; case SDLK_RETURN: return "enter"; case SDLK_ESCAPE: return "escape"; case SDLK_SPACE: return "space";
        case SDLK_BACKSPACE: return "backspace"; case SDLK_UP: return "uparrow"; case SDLK_DOWN: return "downarrow";
        case SDLK_LEFT: return "leftarrow"; case SDLK_RIGHT: return "rightarrow"; case SDLK_LALT: case SDLK_RALT: return "alt";
        case SDLK_LCTRL: case SDLK_RCTRL: return "ctrl"; case SDLK_LSHIFT: case SDLK_RSHIFT: return "shift";
        case SDLK_INSERT: return "ins"; case SDLK_DELETE: return "del"; case SDLK_PAGEDOWN: return "pgdn"; case SDLK_PAGEUP: return "pgup";
        case SDLK_HOME: return "home"; case SDLK_END: return "end"; case SDLK_PAUSE: return "pause"; case SDLK_CAPSLOCK: return "capslock";
        case SDLK_KP_7: return "kp_home"; case SDLK_KP_8: return "kp_uparrow"; case SDLK_KP_9: return "kp_pgup";
        case SDLK_KP_4: return "kp_leftarrow"; case SDLK_KP_5: return "kp_5"; case SDLK_KP_6: return "kp_rightarrow";
        case SDLK_KP_1: return "kp_end"; case SDLK_KP_2: return "kp_downarrow"; case SDLK_KP_3: return "kp_pgdn";
        case SDLK_KP_ENTER: return "kp_enter"; case SDLK_KP_0: return "kp_ins"; case SDLK_KP_PERIOD: return "kp_del";
        case SDLK_KP_DIVIDE: return "kp_slash"; case SDLK_KP_MINUS: return "kp_minus"; case SDLK_KP_PLUS: return "kp_plus";
        case SDLK_KP_MULTIPLY: return "kp_star";
        default: break;
    }
    if (k >= SDLK_F1 && k <= SDLK_F12) return "f" + std::to_string(k - SDLK_F1 + 1);
    if (k > ' ' && k < 127 && k != '"' && k != ';' && k != '`') return std::string(1, static_cast<char>(std::tolower(static_cast<int>(k))));
    return {};
}

// A program with its arguments, no window; waits for it. For the updater, on its own thread. Closing the client ends it.
std::atomic<bool> leaving{false};
bool runProcess(const std::vector<std::string>& args, const std::atomic<bool>* pause) {
#ifdef _WIN32  // no terminal may show up over the game
    void* p = qw::startHidden(args);
    if (!p) return false;
    int code = 1;
    while (!qw::hiddenEnded(p, code)) {
        if (leaving || (pause && *pause)) { qw::killHidden(p); return false; }
        SDL_Delay(20);
    }
    return code == 0;
#else
    std::vector<const char*> a;
    for (const std::string& s : args) a.push_back(s.c_str());
    a.push_back(nullptr);
    SDL_Process* p = SDL_CreateProcess(a.data(), false);
    if (!p) return false;
    int code = 1;
    while (!SDL_WaitProcess(p, false, &code)) {
        if (leaving || (pause && *pause)) { SDL_KillProcess(p, true); SDL_WaitProcess(p, true, nullptr); code = 1; break; }
        SDL_Delay(20);
    }
    SDL_DestroyProcess(p);
    return code == 0;
#endif
}
bool runHidden(const std::vector<std::string>& args) { return runProcess(args, nullptr); }

int main(int argc, char** argv) {
    struct Relaunch {  // after an update: the last thing this program does is to start the new one
        std::vector<std::string> args;
        ~Relaunch() {
            if (args.empty()) return;
            std::vector<const char*> a;
            for (const std::string& s : args) a.push_back(s.c_str());
            a.push_back(nullptr);
#ifndef _WIN32  // in place of this one: Steam, or the script that started it, still sees the same program running
            std::fflush(nullptr);
            execv(a[0], const_cast<char* const*>(a.data()));
#endif
            if (SDL_Process* p = SDL_CreateProcess(a.data(), false)) SDL_DestroyProcess(p);
            else std::fprintf(stderr, "qwnext: updated, but could not start again: %s\n", SDL_GetError());
        }
    } relaunch;
    Options options;
    if (!options.parse(argc, argv)) return usage();
    auto& [updateUrl, updatedTo, basedir, game, demoPath, server, track, w, h, sized, selftest, timedemo, capped, selftestEof, selftestScores, selftestDo, uiDir, uiFont, configPath, captureOut, captureFirst, pageName, pageOut, pageQuery, uiSource, selftestBad, validation, startLines] = options;
    qw::RendererOptions opt;
    opt.validation = validation;
    std::vector<float> frameMs;  // --timedemo, --selftest: milliseconds of every frame with a map
    std::vector<float> delayMs;  // and from the input to the finished picture
    qw::Smooth smoothEye, smoothPlayers, smoothEntities;  // --selftest, playing
    bool firstFrameOfMap = false;
    gMessageBox = selftest <= 0 && !timedemo && pageName.empty() && uiSource.empty();
    if (basedir.empty()) basedir = findBasedir();
    if (basedir.empty())
        return fail("id1/pak0.pak not found. Put QWNext in the Quake folder (the one with id1/) or use --basedir FOLDER.");

    if (!SDL_Init(SDL_INIT_VIDEO)) return fail(std::string("SDL_Init: ") + SDL_GetError());
    // A device that never went idle keeps its surface (the renderer leaves it to process exit): then the window and
    // SDL video stay too, so the surface never outlives what it presents to.
    bool keepWindow = false;
    struct SdlQuit { bool& keep; ~SdlQuit() { if (!keep) SDL_Quit(); } } sdlQuit{keepWindow};
    std::filesystem::path selftestDir;  // settings selftest: a directory it created itself, so it owns everything inside
    if (pageName == "settings" || pageName == "console") {
        selftestDir = qw::utf8Path(pageOut + ".selftest-" + std::to_string(SDL_GetTicksNS()));
        std::error_code ec;
        if (!std::filesystem::create_directory(selftestDir, ec))  // atomic: false when the path already exists
            return fail("selftest-page: cannot create a new directory " + utf8(selftestDir));
        if (!configPath.empty() && !std::filesystem::copy_file(qw::utf8Path(configPath), selftestDir / "qwnext.cfg", ec))  // --config: a copy of it, for its theme
            return fail("selftest-page: cannot copy " + configPath);
        if (!configPath.empty()) std::filesystem::copy_file(qw::utf8Path(configPath), selftestDir / qw::utf8Path("saved.cfg"), ec);  // something for My configs to list
        configPath = utf8(selftestDir / "qwnext.cfg");
    }
    if (configPath.empty()) configPath = settingsFile(basedir);
    std::string settingsPath = configPath;  // cfg_folder moves it
    std::optional<qw::Updater> updater;
    const auto ownFolder = qw::anyCase(qw::utf8Path(basedir), qw::kOwnFolder);
    qw::TextureCache::get().open(ownFolder / "cache" / "textures");
    qw::ArtDownload artDownload(ownFolder, std::string("https://github.com/tibazera/qwnext/releases/download/") + qw::kArtFolder + "/",
        [](const auto& args, const auto& pause) { return runProcess(args, &pause); });
    using ArtState = qw::ArtDownload::State;
    const auto artChoice = ownFolder / "art-download.txt";
    bool artDialog = false, artWanted = false, artReady = false, repairing = false;  // repairing: what is installed is read again too
    qw::Hub hub(runHidden);
    qw::DemoPacker packer;
    qw::League league(runHidden);
    qw::LeagueJoin leagueMatch, leagueFound;  // the match being played: its token goes to its server only, and never to a file; and the one copied from the site
    bool leagueAsked = false;                 // the address was copied from here: a match line may come by the clipboard
    std::string leagueNote;
    // The account. A test may put a site of its own at 127.0.0.1 in its place; the session of the player is not touched then.
    const char* const leagueTest = selftest > 0 || !pageName.empty() ? std::getenv("QWNEXT_LEAGUE_TEST") : nullptr;
    const std::string leagueSite = leagueTest ? leagueTest : "https://qwleague.com";
    const auto leagueFile = [&]() -> std::string {  // outside the game's folder: people give copies of that one
        if (leagueTest) return configPath + ".league";
        char* p = SDL_GetPrefPath(nullptr, "qwnext");
        const std::string at = p ? std::string(p) + "league.session" : "";
        SDL_free(p);
        return at;
    };
    qw::LeagueAccount account(leagueSite, [leagueSite](std::function<bool()> stop) { return qw::webSite(leagueSite, std::move(stop)); }, leagueFile(), qw::measurePings);
    std::string leagueWho, leaguePass;  // typed on the page
    // Hardware and fps, if the player agrees. Nothing is offered while there is no service to send it to.
    const char* const shareTest = selftest > 0 || !pageName.empty() ? std::getenv("QWNEXT_CLOUD_TEST") : nullptr;
    const std::string shareSite = shareTest ? shareTest : selftest > 0 || timedemo || !pageName.empty() ? "" : QWNEXT_CLOUD;
    qw::Sharing sharing(shareTest ? configPath + ".share" : std::filesystem::path(leagueFile()).replace_filename("share.txt").string(), [shareSite](std::function<bool()> stop) { return qw::webSite(shareSite, std::move(stop)); });
    qw::SpeedMeter speedMeter;
    std::string speedMap;
    int leagueField = 1;
    unsigned accountSeen = 0;
    qw::LeagueState accountNow;
    struct { int id = 0, told = 0, tries = 0; double at = 0; } leagueEnter;  // the match entered, and the one told of
    struct Leave { ~Leave() { leaving = true; } } leave;  // goes before the updater, which waits for its thread
    bool updateAsked = false, updateHidden = false, updateNow = false, updateFailed = false;  // hidden: Later; now: Restart now
    qw::Updater::State updateSeen = qw::Updater::State::Idle;
    qw::Settings settings = qw::Settings::load(settingsPath);
    if (const auto it = settings.vars.find("cfg_backup"); selftest <= 0 && !timedemo && pageOut.empty() && (it == settings.vars.end() || it->second != "0")) {
        std::error_code ec;  // as it was when the game opened, once a day at most: a bad evening does not replace the good copy
        const auto file = qw::utf8Path(settingsPath), copy = qw::utf8Path(settingsPath + ".bak");
        const auto old = std::filesystem::last_write_time(copy, ec);
        const bool due = ec || std::filesystem::file_time_type::clock::now() - old > std::chrono::hours(24);
        if (due && std::filesystem::file_size(file, ec) > 0 && !ec && std::filesystem::copy_file(file, copy, std::filesystem::copy_options::overwrite_existing, ec))
            std::filesystem::last_write_time(copy, std::filesystem::file_time_type::clock::now(), ec);
    }
    if (settings.vars.contains("rate") && !qw::validRate(settings.vars.at("rate"))) settings.vars.erase("rate");
    for (auto it = settings.info.begin(); it != settings.info.end();) {
        if (qw::lowerName(it->first) == "rate") {
            if (!settings.vars.contains("rate") && qw::validRate(it->second)) settings.vars["rate"] = it->second;
            it = settings.info.erase(it);
        } else ++it;
    }
    if (std::error_code ec; !sized && gMessageBox && !std::filesystem::exists(qw::utf8Path(settingsPath), ec))
        settings.fullscreen = true;  // first run: the desktop's own resolution, not a small window
    const bool unattended = SDL_getenv("QWNEXT_UNATTENDED") != nullptr;  // a script records: a key of whoever uses the PC would pause the demo
    if (selftest > 0 || !pageOut.empty() || timedemo || unattended) SDL_SetHint(SDL_HINT_WINDOW_ACTIVATE_WHEN_SHOWN, "0");  // a test must not take the keyboard from whoever uses the PC
    const bool keepsPlace = !sized && selftest <= 0 && pageOut.empty() && !timedemo;  // the window comes back where and as large as it was
    const auto winVar = [&](const char* n) {
        const auto it = settings.vars.find(n);
        return it == settings.vars.end() ? qw::scriptDefaults().at(n) : it->second;
    };
    if (keepsPlace && winVar("vid_win_save_size") != "0")
        if (const int sw = std::atoi(winVar("vid_win_width").c_str()), sh = std::atoi(winVar("vid_win_height").c_str()); sw >= 320 && sh >= 200 && sw <= 16384 && sh <= 16384) w = sw, h = sh;
    // QWNEXT_TEST_AT "X,Y": where a test puts its window, which then never takes the focus
    int testX = 0, testY = 0;
    const char* where = std::getenv("QWNEXT_TEST_AT");
    const bool testAt = (selftest > 0 || !pageOut.empty() || timedemo) && where && std::sscanf(where, "%d,%d", &testX, &testY) == 2;
    SDL_Window* win = SDL_CreateWindow("QWNext", w, h, SDL_WINDOW_VULKAN | SDL_WINDOW_RESIZABLE | (settings.fullscreen ? SDL_WINDOW_FULLSCREEN : 0) | (testAt ? SDL_WINDOW_HIDDEN | SDL_WINDOW_NOT_FOCUSABLE : 0));
    if (!win) return fail(std::string("SDL_CreateWindow: ") + SDL_GetError());
    if (testAt) SDL_SetWindowPosition(win, testX, testY), SDL_ShowWindow(win);
    if (selftest > 0 || !pageOut.empty() || timedemo || unattended) SDL_SetEventFilter(onlyOwn, nullptr);
    if (keepsPlace && winVar("vid_win_save_pos") != "0" && !winVar("vid_xpos").empty() && !winVar("vid_ypos").empty()) {
        const SDL_Point at{std::atoi(winVar("vid_xpos").c_str()), std::atoi(winVar("vid_ypos").c_str())}, title{at.x + 100, at.y + 20};
        int n = 0;
        SDL_DisplayID* ids = SDL_GetDisplays(&n);
        for (int i = 0; ids && i < n; i++)  // only while the monitor it was on is there
            if (SDL_Rect area; SDL_GetDisplayBounds(ids[i], &area) && SDL_PointInRect(&title, &area)) { SDL_SetWindowPosition(win, at.x, at.y); break; }
        SDL_free(ids);
    }
    struct WinClose { SDL_Window* w; bool& keep; ~WinClose() { if (!keep) SDL_DestroyWindow(w); } } winClose{win, keepWindow};

    Uint32 extCount = 0;
    const char* const* exts = SDL_Vulkan_GetInstanceExtensions(&extCount);
    if (!exts) return fail(std::string("SDL_Vulkan_GetInstanceExtensions: ") + SDL_GetError());
    for (Uint32 i = 0; i < extCount; i++) opt.instanceExtensions.push_back(exts[i]);

    std::string err;
    opt.device = std::atoi(winVar("vid_vulkan_device").c_str());
    auto r = qw::Renderer::create(opt, err);
    if (!r) return fail(err);
    struct Settle { qw::Renderer* r; bool& keep; ~Settle() { if (!r->settle()) keep = true; } } settle{r.get(), keepWindow};  // before r goes
    VkSurfaceKHR surface = VK_NULL_HANDLE;
    if (!SDL_Vulkan_CreateSurface(win, static_cast<VkInstance>(r->vkInstance()), nullptr, &surface))
        return fail(std::string("SDL_Vulkan_CreateSurface: ") + SDL_GetError());
    if (!r->attachSurface(reinterpret_cast<uint64_t>(surface), err)) return fail(err);
    const auto drawAsSet = [&] {  // at the start and whenever a whole config comes in: the same, so nothing of the last one stays
        r->setVsync(settings.vsync);
        r->setLowLatency(timedemo ? 0 : settings.lowLatency);
        r->setRenderScale(settings.renderScale);
        r->setFsr(settings.fsr);
        r->setGamma(settings.gamma);
    };
    drawAsSet();
    // Menu and HUD as RmlUi documents (D3). The folder comes from --ui, else ui/ next to the working dir or the exe, else qwnext/ui by the exe or in the Quake folder.
    if (uiDir.empty())
        for (std::string c : {std::string("ui"), std::string("../ui"), std::string(SDL_GetBasePath() ? SDL_GetBasePath() : "") + "ui", std::string(SDL_GetBasePath() ? SDL_GetBasePath() : "") + qw::kOwnFolder + "/ui", basedir + "/" + qw::kOwnFolder + "/ui"})
            if (FILE* f = std::fopen((c + "/rml/menu.rml").c_str(), "rb")) { std::fclose(f); uiDir = c; break; }
    if (uiDir.empty()) return fail("UI documents not found (ui/rml/menu.rml); pass --ui DIR");
    std::unique_ptr<qw::Screens> screens;
    {
        int iw = 0, ih = 0;
        SDL_GetWindowSizeInPixels(win, &iw, &ih);
        screens = qw::Screens::create(*r, uiDir, uiFont, iw, ih, err);
        if (!screens) return fail(err);
        if (!screens->setLanguage(settings.language)) std::fprintf(stderr, "qwnext: language '%s' not found\n", settings.language.c_str());
        if (!screens->setFont(settings.uiFont)) std::fprintf(stderr, "qwnext: font '%s' not found\n", settings.uiFont.c_str());
        if (!screens->setTheme(settings.menuTheme)) std::fprintf(stderr, "qwnext: menu theme '%s' not found, using classico\n", settings.menuTheme.c_str());
    }
    int uiW = 0, uiH = 0;

    auto vfs = std::make_unique<qw::Vfs>(basedir, game);
    std::string vfsGame = game;  // live: follows the server's gamedir
    std::unique_ptr<qw::Assets> assets;
    std::unique_ptr<qw::DemoPlayer> demo;
    std::unique_ptr<qw::LiveSession> session;
    std::string sourceLabel, mapKey, camMap;  // mapKey: map + servercount loaded; camMap: map the camera was placed for
    qw::Menu menu;
    qw::Camera cam;
    qw::Scene scene;
    // Playing (spectator 0): the QW +buttons held and the look angles; the session sends them with every move.
    struct PlayInput {
        bool forward = false, back = false, moveleft = false, moveright = false, moveup = false, movedown = false;
        bool jump = false, attack = false;
        uint8_t tapped = 0;  // jump or attack pressed since the last frame, even if already released (a wheel notch)
        bool walk = false, strafe = false;  // +speed: the other pace; +strafe: turning goes sideways
        float slide = 0;                    // the mouse, with +strafe
        float pace = 0;                     // the mouse up and down, with freelook 0
        bool left = false, right = false, lookup = false, lookdown = false;  // turning with keys
        uint8_t impulse = 0, after = 0;  // after: the impulse of the next frame
        bool swimUp = false;  // jump, held under water
        bool rightLast = false;  // of moveleft and moveright, the last one pressed (cl_socd)
        float angles[3] = {0, 0, 0};
        uint64_t setSeen = 0;  // svc_setangle messages already applied
    } play;
    bool grabbed = false;  // relative mouse mode is on
    bool ownPointer = false;    // scr_cursor_sensitivity: in the menu we move and draw the pointer ourselves
    float pointX = 0, pointY = 0;
    uint64_t hitAt = 0;         // the last click, in SDL_GetTicks, for the look of the arrow
    bool funTyping = false;     // con_funchars_mode 1, after Ctrl+Y
    std::optional<qw::Collision> collision;  // the map's clipping hulls, for prediction (live play only)
    std::future<std::optional<qw::Collision>> hulls;  // the same, being read
    qw::Motion motion;  // everything between packets
    qw::Mouse mouse;
    std::vector<qw::WeaponSkin> bodies;  // r_playermodel: progs/players
    std::vector<std::string> vwep;  // of this map, those with a file
    qw::OwnView own;    // our own player, predicted
    std::unique_ptr<qw::RaceView> raceView;  // a run being seen again
    std::unique_ptr<qw::Font> raceFont, raceBig;
    int raceFontSize = 0;
    struct { std::string map, which; } raceWatch;  // race_watch: until its map is here
    struct { std::vector<qw::RaceJump> jumps, best; bool known = false; double next = 0, until = 0; } raceLive;  // race_speeds; known: best was looked for
    std::unique_ptr<qw::RaceGuide> raceGuide;  // race_guide: the way of the best run, on the floor
    std::future<std::optional<qw::RaceRun>> guideComing;
    std::string guideName;     // its course, when we chose one
    bool guideKnown = false;   // looked for since the start, found or not
    bool raceLined = false;  // we stood in the line-up before the replay
    std::string raceMap;    // where the run going on began
    double raceSeen = -1;  // when the last one ended: for a while Esc opens its page
    qw::RaceRecorder racing;  // the speed jump run going on
    struct { std::string map; int route = 1, now = 0, tries = 0; double next = 0; } jumpTo;  // speedjump MAP [N]: until we stand in the line-up; now: the route the server has, -1 not in race mode, 0 not known
    std::pair<int, int> ptracked{-1, -1};  // the server and the player it was last told we follow
    double ptrackedAt = 0;                 // when
    bool autoTrack = false;    // autotrack: the director chooses whom to follow
    int autoViews = 0;         // viewer_auto: with autoTrack, how many views the director wants; 0 = that is up to cl_multiview
    int mapTurn = 0, mapLean = 0;  // viewer_map left, right, up and down: degrees
    std::string splitKind;     // viewer_split: a, b, mix or 2; for the buttons
    double viewerAt = -1e9;    // when the mouse last moved over the game: the buttons of the viewer show for a while
    bool viewerShown = false;
    qw::Director director;
    struct { std::string name; bool follow = false, asked = false; std::string follower; } sought;  // find, find_and_follow
    bool flying = false;       // watching with the camera free, following nobody
    bool meetFirst = false;    // free only because nobody plays: whoever comes first is followed (viewer_follow)
    float flySpeed[3] = {0, 0, 0};
    auto playing = [&] { return session && session->active() && !session->parser().spectator; };
    std::vector<qw::WeaponSkin> skins = qw::findSkins(*vfs);  // those found in the game dirs
    std::string fragsPath = utf8(qw::utf8Path(settingsPath).parent_path() / "arsenal.txt");
    std::map<std::string, int> frags = qw::loadFrags(fragsPath), counted = frags;  // with each weapon, the count that opens skins; counted: as of the last time we did not play
    screens->setArsenal(skins, frags);
    auto useCharset = [&] { screens->setCharset(settings.charset == "off" ? std::nullopt : qw::loadCharset(*vfs, settings.charset)); };
    for (const char* name : {"21_remaster", "21", "original"})  // of the Classic menu; the first one there is
        if (auto p = qw::loadCharset(*vfs, name)) { screens->setMenuCharset(std::move(*p)); break; }
    std::map<std::string, qw::Picture> mapPictures;  // the small map of the broadcast HUD, until the interface has taken it
    screens->setPictures([&vfs, &mapPictures](const std::string& name, bool packed) -> std::optional<qw::Picture> {
        if (name == "@cone") return qw::miniMapCone(128);
        if (name == "@glow") return qw::miniMapCone(128, 180);
        if (const auto it = mapPictures.find(name); it != mapPictures.end()) return it->second;
        if (auto p = qw::vectorCross(name)) return p;
        if (name.rfind("remaster/", 0) == 0) return qw::loadWadPicture(*vfs, name.substr(9), packed, "hud_remaster");
        return qw::loadWadPicture(*vfs, name, packed);
    });
    std::vector<qw::TexturePack> packs;
    const auto refreshArt = [&] {
        screens->setFiles([&vfs](const std::string& path) { return vfs->read(path); });
        screens->setCharsets(qw::charsetNames(*vfs));
        std::vector<std::string> sets{"wad", "original"};
        for (const std::string& f : vfs->folders("textures")) if (f.rfind("hud_", 0) == 0) sets.push_back(f);
        screens->setHudPictures(std::move(sets));
        std::vector<std::string> cross = qw::pictureNames(*vfs, "crosshairs");
        cross.insert(cross.begin(), "");
        screens->setCrosshairs(std::move(cross));
        const std::vector<std::string> maps = vfs->folders("maps", true);
        screens->setMuseum(std::find(maps.begin(), maps.end(), "museum.bsp") != maps.end());
        screens->setCamquake(!vfs->folders("camquake/progs", true).empty());
        screens->setCompetitive(!vfs->folders("competitive/textures").empty());
        screens->setFaithful(!vfs->folders("faithful/textures/models", true).empty());
        screens->setBodies(bodies = qw::Assets::ownBodies(*vfs));
        screens->setSkins(qw::pictureNames(*vfs, "skins"));
        screens->setSkies(qw::skyNames(*vfs));
        packs = qw::texturePacks(*vfs);
        screens->setTexturePacks(packs);
    };
    refreshArt();
    useCharset();
    auto skinOf = [&](const std::string& weapon, const std::string& id) -> const qw::WeaponSkin* {
        for (const qw::WeaponSkin& s : skins)
            if (s.weapon == weapon && s.id == id) return &s;
        return nullptr;
    };
    auto fxMode = [&] { return playing() && qw::rulesetOf(settings.ruleset).classicParticles ? 1 : settings.particles; };
    qw::Particles particles;  // r_particles 1
    qw::Effects effects;      // r_particles 2
    // Sound: the mixer plays on SDL's audio thread; the WAV cache must outlive every voice (clear the mixer first).
    std::map<std::string, std::optional<qw::Wav>> menuWavs;  // ui/sounds: no map change unloads them
    qw::Mixer mixer;
    mixer.setVolume(settings.volume);
    std::map<std::string, std::optional<qw::Wav>> wavs;
    uint64_t soundSeen = 0, tempSeen = 0;
    unsigned chatSounds = 0, soundsStarted = 0, soundsMissing = 0, impactSounds = 0;  // reported at exit (the selftest cannot listen)
    std::string staticsKey;
    auto wav = [&](const std::string& name) -> const qw::Wav* {
        if (name.empty()) return nullptr;
        auto [it, fresh] = wavs.try_emplace(name);
        if (fresh)
            if (auto bytes = vfs->read("sound/" + name)) it->second = qw::loadWav(*bytes);
        return it->second ? &*it->second : nullptr;
    };
    const auto menuSound = [&](const std::string& name) {  // menu_sounds 0: none. False when it could not be played
        const auto set = settings.vars.find("menu_sounds");
        const float loud = std::clamp(set == settings.vars.end() ? 0.5f : static_cast<float>(qw::numberOf(set->second.c_str())), 0.0f, 1.0f);
        auto [it, fresh] = menuWavs.try_emplace(name);
        if (std::ifstream in(qw::utf8Path(uiDir + "/sounds/" + name + ".wav"), std::ios::binary); fresh && in) it->second = qw::loadWav({std::istreambuf_iterator<char>(in), {}});
        static constexpr float here[3] = {0, 0, 0};
        if (it->second && loud > 0) mixer.start(-1, 0, &*it->second, loud, 0, here);
        return it->second && loud > 0;
    };
    bool arrived = false;  // in the game of this source: its sound was played
    uint64_t hitBeeps = 0, damageShown = 0;  // for the selftest
    auto resetSound = [&] { mixer.clear(); wavs.clear(); soundSeen = tempSeen = 0; staticsKey.clear(); };
    SDL_AudioStream* audio = nullptr;
    static std::atomic<int> soundRate{44100};
    std::string soundFor;  // the s_khz and s_desiredsamples in use
    const auto openSound = [&] {  // s_khz, and s_desiredsamples: how much sound the card asks for at a time, which is how late it is heard
        if (audio) SDL_DestroyAudioStream(audio);
        const auto own = [&](const char* n) { const auto it = settings.vars.find(n); return it == settings.vars.end() ? 0 : std::atoi(it->second.c_str()); };
        const int khz = own("s_khz"), block = own("s_desiredsamples");
        soundRate = khz >= 96 ? 96000 : khz >= 48 ? 48000 : 44100;
        if (block > 0) SDL_SetHint(SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES, std::to_string(std::clamp(block, 64, 8192)).c_str());
        else SDL_ResetHint(SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES);
        const SDL_AudioSpec spec{SDL_AUDIO_F32, 2, soundRate};
        audio = SDL_OpenAudioDeviceStream(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec,
            [](void* user, SDL_AudioStream* s, int additional, int) {
                static thread_local std::vector<float> buf;
                const int frames = additional / 8;
                if (frames <= 0) return;
                buf.assign(static_cast<size_t>(frames) * 2, 0.0f);
                static_cast<qw::Mixer*>(user)->mix(buf.data(), frames, soundRate);
                SDL_PutAudioStreamData(s, buf.data(), frames * 8);
            }, &mixer);
        if (audio) SDL_ResumeAudioStreamDevice(audio);
    };
    if (SDL_InitSubSystem(SDL_INIT_AUDIO)) openSound();
    if (!audio) std::fprintf(stderr, "qwnext: no sound: %s\n", SDL_GetError());
    struct AudioClose { SDL_AudioStream*& a; ~AudioClose() { if (a) SDL_DestroyAudioStream(a); } } audioClose{audio};  // stops the callback before mixer goes
    // demo_capture: the game's clock goes one frame of the video at a time, however long each takes, and the sound is mixed to match.
    std::unique_ptr<qw::VideoFile> film;
    double filmFor = 0, clockAhead = 0;  // seconds asked for (0: to the end of the demo); how far the game's clock is from the real one
    std::string filmPath;
    const auto stopFilm = [&] {
        if (!film) return std::string();
        const bool good = film->finish();
        const std::string told = !good ? "demo_capture: could not write " + filmPath : "video saved: " + filmPath + " (" + std::to_string(film->frames() / film->fps) + " s" + (film->files() > 1 ? ", " + std::to_string(film->files()) + " files)" : ")");
        film.reset();
        if (audio) SDL_ResumeAudioStreamDevice(audio);
        return told;
    };
    bool menuSeen = false, menuDrawn = false;
    std::string lookRack;  // of a self-test: the rack the camera stands at
    int galleryAt = -1;  // the piece of the museum in the crosshair, no wall between
    std::vector<qw::GalleryPiece> galleryAll;  // built once for each map
    std::vector<qw::GalleryPlate> gallerySignsOf;
    bool gallerySignsEnglish = false;
    bool galleryTake = false, galleryHeld = false;
    qw::Figure figure;  // the player on the Home page
    qw::Figure logo;    // the Quad that is the Q of the logo
    unsigned sourceFrames = 0;
    int uiStep = 0;
    double uiClock = 0;
    qw::HudState lastHud;  // the HUD of the last frame (UI selftest checks its fields)
    double uiPausedAt = 0;  // frames presented with a map from a source  // selftest: the menu was opened and closed over a running source

    // The moments of the open demo (moments.h), looked for the first time they are wanted.
    struct Seeker {
        std::string file;
        std::atomic<bool> stop{false};
        std::future<qw::DemoMoments> coming;
        std::optional<qw::DemoMoments> found;
        ~Seeker() { stop = true; }
        const qw::DemoMoments* of(const std::string& demo) {
            if (demo != file) {
                stop = true;
                coming = {};  // waits for it to leave
                stop = false;
                found.reset();
                file = demo;
                coming = std::async(std::launch::async, [this, demo] { return qw::demoMoments(demo, stop); });
            }
            if (coming.valid() && coming.wait_for(std::chrono::seconds(0)) == std::future_status::ready) found = coming.get();
            return found ? &*found : nullptr;
        }
    } seeker;
    bool passwordAsked = false, joinedAsSpectator = false;  // the last server wants a password; how we went to it
    std::string joinPassword, liveServer, demoFile;  // demoFile: the open demo's path (demo_jump back reopens it)
    std::map<std::string, std::string> qtvPasswords;  // by address, as typed in qtvplay
    double demoSpeed = 1;                          // cl_demospeed  // record: the QWD the next connect writes; the server of the live session
    qw::LocalServer localServer;  // of the console command map
    std::optional<qw::VideoTest> trial;  // video_test is running
    qw::MouseRate mouseRate;             // fed while the mouse is held, when Windows gives each report
    Uint64 mouseTestEnd = 0;             // mouse_test is running until then
    qw::Settings trialBefore;
    static struct PickedCfg { std::mutex lock; std::string path; } pickedCfg;  // cfg_import: what the player chose
    bool joinBestRoute = false;  // connectbr
    std::optional<bool> joinAsSpectator;  // the role of the next connect only (join / observe ADDRESS), instead of the setting
    bool weaponStatsAsked = false;  // hud_weaponstats: this server was told to send //wps
    // Replaces the current source with a demo path or a server address. Errors go to the menu, not exit.
    bool castNext = false, casting = false;  // the next source, and this one: opened as a broadcast (the page of that name), not just watched
    std::optional<bool> castAsked;           // viewer_broadcast: on or off for this source only
    auto openSource = [&](const std::string& what) -> bool {
        casting = std::exchange(castNext, false);
        castAsked.reset();
        particles.reset();
        effects.reset();
        resetSound();
        arrived = false;
        demo.reset();
        if (session) { session->finish(); session.reset(); }
        if (what != localServer.address()) localServer.stop();
        hulls = {};
        qw::Assets::Kept kept;
        if (assets) kept = assets->takeModels();
        assets.reset();
        r->unloadWorld();  // nothing of the old source stays on screen
        assets = std::make_unique<qw::Assets>(*vfs, *r);
        assets->keep(std::move(kept));
        mapKey.clear();
        scene = qw::Scene{};
        cam = qw::Camera{};
        play = PlayInput{};
        flying = false;
        collision.reset();
        if (!assets->loadPalette(err)) { menu.status = err; return false; }
        if (what.rfind("qtv:", 0) == 0) {
            const auto to = qw::QtvAddress::parse(what.substr(4));
            if (!to) { menu.status = "QTV: [STREAM@]HOST[:PORT]"; return false; }
            const auto kept = settings.vars.find("qtv_buffertime");
            demo = std::make_unique<qw::DemoPlayer>(std::make_unique<qw::QtvStream>(*to, settings.sendName(), qtvPasswords[what.substr(4)]), std::clamp(kept == settings.vars.end() ? 1.0 : qw::numberOf(kept->second.c_str()), 0.5, 10.0));
            sourceLabel = "qtv " + what.substr(4);
            demoFile = what;
            demoSpeed = 1;
            return true;
        }
        const bool isDemo = isQwd(what);
        if (isDemo) {
            demo = std::make_unique<qw::DemoPlayer>(what);
            if (!demo->ok()) { menu.status = demo->error(); demo.reset(); return false; }
            sourceLabel = "demo " + what.substr(what.find_last_of("/\\") == std::string::npos ? 0 : what.find_last_of("/\\") + 1);
            demoFile = what;
            demoSpeed = 1;
            return true;
        }
        qw::LiveOptions lo;
        lo.server = what;
        lo.basedir = basedir;
        lo.name = settings.sendName();
        if (settings.vars.contains("rate")) lo.rate = std::atoi(settings.vars.at("rate").c_str());
        lo.spectator = std::exchange(joinAsSpectator, std::nullopt).value_or(settings.spectator);
        lo.team = settings.team;
        lo.skin = settings.skin;
        joinedAsSpectator = lo.spectator;
        passwordAsked = false;
        lo.password = joinPassword;
        if (!joinPassword.empty()) lo.info += "\\password\\" + joinPassword;
        if (!settings.info.contains("qul")) lo.info += "\\qul\\1";  // MVDSV tells who watches over QTV
        weaponStatsAsked = false;
        if (!settings.info.contains("ti")) lo.info += "\\ti\\1";  // KTX sends //tinfo to clients that ask for it
        for (const auto& [k, v] : settings.info) if (k != "qwleague_token") lo.info += "\\" + k + "\\" + v;
        if (leagueMatch.server.empty()) leagueMatch.server = what;  // setinfo typed by hand: the next server is the one
        const bool ofLeague = !leagueMatch.token.empty() && what == leagueMatch.server;
        if (!ofLeague) leagueMatch = {};
        else lo.info += "\\qwleague_token\\" + leagueMatch.token;
        lo.newPlayers = settings.newPlayers && !qw::rulesetOf(settings.ruleset).ownPlayer;
        lo.topColor = settings.topColor;
        lo.bottomColor = settings.bottomColor;
        lo.skinDownloads = !settings.noSkins;  // noskins: the skins would not be shown anyway
        lo.csqc = settings.module["cl_csqc"] != "0";
        lo.ezcsqc = settings.module["cl_pext_ezcsqc"] != "0";
        lo.cvar = [&](const std::string& name) { return settings.moduleCvar(name); };
        const auto probe = settings.vars.find("cl_portpingprobe_enable");
        lo.findRoute = probe != settings.vars.end() && probe->second != "0";
        const auto own = [&](const char* n) { const auto it = settings.vars.find(n); return it == settings.vars.end() ? std::string() : it->second; };
        lo.proxies = own("cl_proxyaddr");
        lo.port = std::atoi(own("cl_net_clientport").c_str());
        lo.bestProxies = std::exchange(joinBestRoute, false) || std::atoi(own("cl_bestroute").c_str()) != 0;
        if (ofLeague && leagueMatch.byLine) lo.proxies = leagueMatch.proxy, lo.bestProxies = false;  // the way the league measured, for this match only
        const auto patience = settings.vars.find("cl_timeout");
        const int seconds = patience != settings.vars.end() ? std::atoi(patience->second.c_str()) : 0;
        lo.timeout = seconds > 0 ? std::min(seconds, 86400) : 60;
        session = std::make_unique<qw::LiveSession>(lo);
        if (!session->start(false)) { menu.status = qw::translatedParts(session->error(), [&](const std::string& part) { return screens->translated(part); }); session.reset(); return false; }
        sourceLabel = "live " + what;
        liveServer = what;
        return true;
    };
    auto hasSource = [&] { return session || demo; };
    auto parser = [&]() -> const qw::SvcParser* {
        if (session) return &session->parser();
        return demo ? &demo->parser() : nullptr;
    };

    // A demo or a server where we do not play. Attack frees the camera and takes it back; jump goes to the next player.
    auto watching = [&] { return (demo || (session && session->active())) && !playing(); };
    auto steering = [&] { return playing() || (watching() && (flying || (session && !casting))); };  // the mouse is the view, not a pointer
    auto followNext = [&](int step) {
        const int from = track >= 0 ? track : scene.tracked;
        for (int k = 1; k <= qw::kMaxClients; k++) {
            const int s = ((from + k * step) % qw::kMaxClients + qw::kMaxClients) % qw::kMaxClients;
            // Live, a player out of sight is a choice too: the server starts sending them once we ask (ptrack).
            if (session ? qw::playerPresent(*parser(), s) : qw::playerCurrent(*parser(), s)) { track = s; flying = false; return true; }
        }
        return false;
    };

    double directedAt = 0;
    std::string lastKiller;  // who last killed the player shown (trackkiller)
    double killedAt = -1;    // when, until cl_track_killer went there; -1 = nothing to do
    bool muted = false;      // mutesound
    auto followName = [&](const std::string& who) {
        for (int k = 0; !who.empty() && k < qw::kMaxClients; k++)
            if (qw::playerPresent(*parser(), k) && qw::qwReadable(qw::infoStr(parser()->players[static_cast<size_t>(k)].userinfo, "name")) == who) { track = k; flying = false; return true; }
        return false;
    };
    // Everyone who plays in what we watch. Without what they carry (KTX's //tinfo not sent), health is -1000.
    auto watchedNow = [&] {
        std::vector<qw::Watched> out;
        const qw::SvcParser& ps = *parser();
        const auto tp = ps.serverinfo.find("teamplay");
        const bool sides = tp != ps.serverinfo.end() && std::atoi(tp->second.c_str()) > 0;
        for (int k = 0; k < qw::kMaxClients; k++) {
            const auto at = static_cast<size_t>(k);
            if (!qw::playerPresent(ps, k)) continue;
            qw::Watched p{k, -1000, 0, 0, ps.players[at].frags};
            if (sides) p.team = qw::infoStr(ps.players[at].userinfo, "team");
            if (ps.mvd) { const auto& x = ps.playerStats[at]; p.health = x[0]; p.armor = x[4]; p.items = x[15]; }
            else if (const auto& i = ps.teamInfo[at]; ps.now - i.when < 5) { p.health = i.health; p.armor = i.armor; p.items = i.items; }
            else if (k == (demo ? ps.playernum : track)) { p.health = ps.stats[0]; p.armor = ps.stats[4]; p.items = ps.stats[15]; }
            out.push_back(p);
        }
        return out;
    };

    // hud_broadcast: the teams as viewers see them. Teams by name and players by slot, so that a number (viewer_cam) keeps its player.
    auto castTeams = [&] {
        std::map<std::string, std::vector<qw::Watched>> teams;
        for (const qw::Watched& w : watchedNow()) teams[w.team].push_back(w);
        return teams;
    };

    // A7 in one process: each bad source goes through the menu path, must leave a message and no source,
    // and the good source opened next must work in the same client.
    // A7 in one process: bad sources go through the frame loop like a user's, one after the other; each must end
    // in the menu with a message and no source. The source named on the command line opens after them.
    std::deque<std::string> badQueue(selftestBad.begin(), selftestBad.end());
    std::string badCurrent;  // the bad source being played, empty when none
    double badSince = 0;
    bool goodPending = !demoPath.empty() || !server.empty();
    auto closeSource = [&](const std::string& why) {  // a source failed: back to the menu, the message says why
        menu.status = qw::translatedParts(why, [&](const std::string& part) { return screens->translated(part); });
        if (session) { session->finish(); session.reset(); }
        localServer.stop();
        demo.reset();
        resetSound();
        menu.open = true;
    };
    SDL_StartTextInput(win);
    std::function<void(bool)> endTrial;  // video_test: true = stopped before its end
    qw::Console console;
    console.print("QWNext: console. Type help for the commands.");
    std::filesystem::path historyFile = qw::utf8Path(settingsPath).parent_path() / "console_history.txt";
    const bool keepsHistory = selftest <= 0 && !timedemo && pageOut.empty();
    if (std::ifstream in(historyFile, std::ios::binary); keepsHistory && in) console.remember({std::istreambuf_iterator<char>(in), {}});
    std::string lastStatus;

    Uint64 last = SDL_GetTicksNS(), started = last;
    bool quit = false, resized = false, pausedOnce = false, pauseChecked = false;
    bool resumeChecked = false, finishedBeforeDeadline = false;
    double pausedAt = 0, resumedAt = 0;
    unsigned frames = 0;
    const double speed = selftest > 0 ? (selftestEof ? 16.0 : 4.0) : 1.0;
    float mouseScale = 1;  // window points to pixels

    qw::ServerBrowser browser;
    std::future<std::string> mapComing;  // a map that a demo needs, on its way
    std::string mapAsked, mapFor;        // the last map asked for; the demo that waits for it
    bool hubShown = false, hubListed = false;  // the Demos page: the hub's list is wanted; it is the one there now
    bool browsed = false, demosListed = false, mapsListed = false, pageChecked = false, consoleRan = false;
    // ponytail: DNS for the masters blocks the frame once per refresh; resolve on a thread if it ever stalls.
    // The file is the player's: it changes when asked (cfg_save), or at every change with cfg_autosave 1. Where the window
    // stands is no change of theirs, so it does not count as one.
    const auto asText = [&] {
        qw::Settings s = settings;
        for (const char* k : {"vid_xpos", "vid_ypos", "vid_win_width", "vid_win_height", "cfg_current", "cfg_folder"}) s.vars.erase(k);
        return s.serialize();
    };
    std::string savedText = asText();
    const auto cfgPlace = [&] {  // where they are, not what the file says: it may have come from elsewhere
        std::error_code ec;
        const auto home = homeConfigs();
        if (!home.empty() && std::filesystem::equivalent(qw::utf8Path(settingsPath).parent_path(), home, ec)) settings.vars["cfg_folder"] = "home";
        else settings.vars.erase("cfg_folder");
    };
    cfgPlace();
    // The named config in use ("" = none): kept in qwnext.cfg, which is what the next start reads. Saving writes both.
    const auto cfgNow = [&] { const auto it = settings.vars.find("cfg_current"); return it == settings.vars.end() || it->second == "." ? std::string() : it->second; };  // ".": its file was deleted
    const auto cfgFile = [&](const std::string& name) { return utf8(qw::utf8Path(settingsPath).parent_path() / qw::utf8Path(name + ".cfg")); };
    const auto useCfg = [&](const std::string& name) { if (name.empty()) settings.vars.erase("cfg_current"); else settings.vars["cfg_current"] = name; };
    auto writeSettings = [&](bool named = true) {
        if (named && settings.vars.contains("cfg_current") && cfgNow().empty()) settings.vars.erase("cfg_current");
        const std::string now = cfgNow();
        if (named && qw::Settings::cfgName(now) && !settings.save(cfgFile(now))) { menu.status = "could not save " + cfgFile(now); return false; }
        if (settings.save(settingsPath)) { savedText = asText(); return true; }
        menu.status = "could not save " + settingsPath;
        return false;
    };
    const auto cfgNames = [&] {
        std::vector<std::string> names;
        std::error_code ec;
        for (std::filesystem::directory_iterator it(qw::utf8Path(settingsPath).parent_path(), ec), end; !ec && it != end; it.increment(ec))
            if (const std::string n = utf8(it->path().stem()); it->path().extension() == ".cfg" && n != "autoexec" && n != "hud-mine" && qw::Settings::cfgName(n)) names.push_back(n);
        std::sort(names.begin(), names.end());
        return names;
    };
    auto saveSettings = [&] {
        const auto own = settings.vars.find("cfg_autosave");
        std::error_code ec;
        if ((own == settings.vars.end() || own->second == "0") && std::filesystem::exists(qw::utf8Path(settingsPath), ec)) return true;
        return writeSettings();
    };
    Uint64 quitAskedAt = 0, unsavedAt = 0;
    const auto hubFolder = [&] {  // inside the folder of the demos, so that they are in the list of our own too
        const auto own = settings.vars.find("demo_dir");
        const std::string dir = own == settings.vars.end() ? "" : qw::safeRelative(own->second);
        return basedir + "/" + (dir.empty() ? "qwnext/demos" : dir) + "/hub";
    };
    auto act = [&](qw::Menu::Action a) {
        if (a == qw::Menu::Action::Quit) {  // cl_confirmquit: 1 asks every time, 2 only during a match of ours
            const auto own = settings.vars.find("cl_confirmquit");
            const int ask = std::atoi((own == settings.vars.end() ? qw::scriptDefaults().at("cl_confirmquit") : own->second).c_str());
            bool match = false;
            if (ask == 2 && playing()) {
                const auto st = parser()->serverinfo.find("status");
                match = st != parser()->serverinfo.end() && qw::lowerName(st->second) != "standby";
            }
            if (!menu.quitAsked && (ask == 1 || match)) menu.quitAsked = true, quitAskedAt = SDL_GetTicks();
            else quit = true;
        }
        if (a == qw::Menu::Action::ToggleFullscreen) {
            // request the opposite of what the window is now; the setting follows the confirmed SDL events below
            const bool now = (SDL_GetWindowFlags(win) & SDL_WINDOW_FULLSCREEN) != 0;
            if (!SDL_SetWindowFullscreen(win, !now)) menu.status = std::string("fullscreen refused: ") + SDL_GetError();
        }
        if (a == qw::Menu::Action::FovDown || a == qw::Menu::Action::FovUp) {
            settings.fov = std::clamp(settings.fov + (a == qw::Menu::Action::FovUp ? 5 : -5), qw::Settings::kFovMin, qw::Settings::kFovMax);
            saveSettings();
        }
        if (a == qw::Menu::Action::ScaleDown || a == qw::Menu::Action::ScaleUp) {
            settings.renderScale = std::clamp(settings.renderScale + (a == qw::Menu::Action::ScaleUp ? 5 : -5), qw::Settings::kScaleMin, qw::Settings::kScaleMax);
            r->setRenderScale(settings.renderScale);
            saveSettings();
        }
        if (a == qw::Menu::Action::TeamColor || a == qw::Menu::Action::EnemyColor) {
            int& c = a == qw::Menu::Action::TeamColor ? settings.teamColor : settings.enemyColor;
            c = c < 0 ? 0 : qw::bottomOf(c) >= qw::kLastColor ? -1 : qw::colorPair(qw::bottomOf(c) + 1, qw::bottomOf(c) + 1);  // off, 0 0, 1 1 and so on, off
            saveSettings();
        }
        if (a == qw::Menu::Action::ToggleVsync) {
            settings.vsync = !settings.vsync;
            r->setVsync(settings.vsync);
            saveSettings();
        }
        if (a == qw::Menu::Action::ToggleHud) {
            settings.showHud = !settings.showHud;
            saveSettings();
        }
        if (a == qw::Menu::Action::Refresh) { browser.refresh(qw::kDefaultMasters, settings.favourites); browsed = true; }
        if (std::string addr = screens->takeChosen(); a == qw::Menu::Action::Open && !addr.empty()) menu.input = addr;
        if (a == qw::Menu::Action::Resume && hasSource()) menu.open = false;
        if (a == qw::Menu::Action::Open && menu.input.rfind("hub:", 0) == 0) {  // a row of the hub's list: fetched first, played by the loop
            for (const qw::HubDemo& d : hub.demos())
                if (d.file == menu.input.substr(4)) hub.fetch(d, hubFolder(), settings.vars.contains("demo_mvdz") && settings.vars.at("demo_mvdz") != "0"), menu.status = "Downloading " + d.players + "...";
            menu.input.clear();
            return;
        }
        if (a == qw::Menu::Action::Open && !menu.input.empty() && openSource(menu.input)) { menu.status.clear(); menu.open = false; }
    };

    bool showScores = selftestScores;  // Tab held (+showscores)
    bool captureCast = false;  // the key is for bind_broadcast
    std::string captureCmd;  // Controles: the command waiting for a key, from the "capture" line
    // Console commands. ponytail: a fixed table, a command registry when cvars arrive (docs/decisoes-pendentes.md)
    static const std::map<std::string, std::string> kSameHere = {
        {"gl_externaltextures_world", "r_newart_world"}, {"gl_loadlitfiles", "r_colorlights"}, {"gl_anisotropy", "r_anisotropy"},
        {"gl_part_explosions", "fx_explosions"}, {"gl_part_trails", "fx_trails"}, {"gl_part_gunshots", "fx_impacts"},
        {"gl_part_blood", "fx_blood"}, {"gl_part_telesplash", "fx_teleports"}, {"gl_lightning", "fx_lightning"}};
    static const std::vector<std::string> kCommands = {
        "share", "share_forget", "league", "league_open", "league_list", "league_demo", "league_join", "league_login", "league_logout", "league_field", "league_want", "league_pool", "league_home", "league_cap", "league_search", "league_leave", "league_accept", "league_decline", "league_vote", "league_enter",
        "ready", "notready", "break", "kill",
        "qtvplay", "qtvreconnect", "set_alias_str", "set_bind_str", "ignore_id", "unignore_id", "broadcast", "demo_capture", "viewer_auto", "viewer_split", "viewer_hud", "viewer_pause", "demo_viewer_next", "demo_viewer_prev", "unignoreall", "unignoreall_team", "aliasedit", "bindedit", "cvaredit", "togglehud", "move", "hud_fps_min_reset", "cfg_save", "cfg_load", "cfg_import", "describe", "serverexec", "demo_jump_status", "demo_jump_mark", "macrolist", "find", "find_and_follow", "cam_pos", "cam_angles", "eval", "set_eval", "clipboard", "cmdlist_re", "cvarlist_re", "unalias_re", "unset_re", "cvar_reset_re", "sizeup", "sizedown", "dns", "connectbr", "observebr",
        "play", "playvol", "stopsound", "mutesound", "trackkiller", "trackteam", "set_ex", "set_ex2", "centerview", "user", "version", "cvarlist", "vid_restart", "s_restart", "menu_main", "menu_slist", "menu_demos", "menu_options", "menu_quit",
        "unaliasall", "aliaslist", "bindlist", "cmdlist", "cvar_reset", "cvar_in", "cvar_out", "alias_in", "alias_out", "rotate", "togglespec", "calc_fov", "demo_jump_end", "demo_jump_moment", "demo_jump_kill",
        "demo_hub", "demo_pack", "demo_unpack", "demo_next", "demo_prev", "demo_playlist_next", "demo_playlist_prev", "showskins", "allskins", "update", "repair", "art_download", "loadsky", "texturepack", "rate", "cl_safeswitch", "easyrecord", "match_save", "match_forcestart", "demo_setspeed", "toggle_re", "tempalias", "userinfo", "place",
        "say_game", "messagemodeqtvtogame", "qtvusers", "bind_broadcast", "unbind_broadcast", "ignore", "unignore", "ignorelist", "ignore_team", "unignore_team", "msg_trigger", "+showteamscores", "loadloc", "tp_msgcoming", "tp_msgenemypwr", "tp_msggetpent", "tp_msggetquad", "tp_msghelp", "tp_msgitemsoon", "tp_msgkillme", "tp_msglost", "tp_msgneed", "tp_msgnocancel", "tp_msgpoint", "tp_msgquaddead", "tp_msgreplace", "tp_msgreport", "tp_msgsafe", "tp_msgslipped", "tp_msgtook", "tp_msgtrick", "tp_msgutake", "tp_msgwaiting", "tp_msgyesok", "tp_pickup", "tp_point", "tp_took", "+attack", "+back", "+fire", "alias", "echo", "exec", "if", "inc", "reconnect", "say", "say_team", "serverinfo", "set", "set_calc", "setinfo", "toggle", "toggleconsole", "track", "autotrack", "pause", "demo_viewer", "broadcast_viewer", "password", "rcon", "screenshot", "togglemenu", "unalias", "users", "viewalias", "wait", "weapon", "w_switch", "b_switch", "+left", "+lookdown", "+lookup", "+right", "-left", "-lookdown", "-lookup", "-right", "cl_fakeshaft", "cl_nolerp", "cl_csqc", "cl_nopred_weapon", "cl_predict_beam", "cl_predict_buffer", "cl_predict_hook", "cl_predict_knockback", "cl_predict_projectiles", "cl_predict_smoothview", "cl_predict_sound", "cl_predict_teleport", "cl_predict_weaponsound", "cl_r2g", "cl_gunx", "cl_guny", "cl_gunz", "cl_gunanglex", "cl_gunangley", "cl_gunanglez", "+showscores", "-showscores", "+zoom", "-zoom", "+speed", "-speed", "+strafe", "-strafe", "+forward", "+jump", "+movedown", "+moveleft", "+moveright", "+moveup", "-attack", "-back", "-forward",
        "hud_editor", "hud_edit", "cfg_reset", "-jump", "-movedown", "-moveleft", "-moveright", "-moveup", "bind", "capture", "clear", "connect", "disconnect", "enemycolor", "enemyskin", "fov", "fullscreen", "help", "hud", "importcfg", "impulse", "name",
        "topcolor", "bottomcolor", "video_test", "mouse_test", "cfg_folder", "cfg_discard", "cfg_new", "cfg_rename", "cfg_delete", "cfg_next", "cfg_menu", "races", "qwurl", "register_qwurl_protocol", "vid_gfxinfo", "vid_modelist", "vid_displaylist", "addserver", "sb_refresh", "race_pick", "menu_jump", "race_watch", "speedjump", "model_art", "hud_preset", "noskins", "playdemo", "quit", "gamma", "gl_gamma", "language", "menu_theme", "ui_font", "show_speed", "crosshaircolor", "show_ping", "crosshairsize", "r_fastturb", "r_bloom", "r_msaa", "r_anisotropy", "r_lowlatency", "r_fsr", "map", "join", "observe", "fav_server", "weapon_skin", "ruleset", "gl_consolefont", "hud_style", "gl_simpleitems", "gl_simpleitems_size", "r_wateralpha", "r_watercolor", "r_slimecolor", "r_lavacolor", "r_telecolor", "r_skycolor", "r_underwatercolor", "v_contentblend", "r_colorlights", "r_sky3d", "r_newart", "r_newart_world", "r_newart_weapons", "r_newart_items", "r_newart_players", "gfx_preset", "r_drawflat", "r_fastsky", "con_notifytime", "_con_notifylines", "m_yaw", "cl_chasecam", "scr_autoid", "cl_demospeed", "demo_jump", "record", "stop", "exec", "alias", "cmd", "say", "say_team", "messagemode", "messagemode2", "sys_inactivesound", "cl_run", "r_dynamic", "r_fullbright", "r_particles", "cl_bob", "scr_clock", "scr_consize", "scr_conalpha", "r_drawviewmodel", "team", "skin", "color", "edit", "show_fps", "cl_maxfps", "invertmouse", "m_pitch", "crosshair", "renderscale", "sensitivity", "servers", "spectator", "teamcolor", "teamskin", "unbind", "vid_framebuffer_scale",
        "vid_fullscreen", "vid_vsync", "volume", "vsync"};
    auto shotKind = [&] {  // sshot_format
        const auto it = settings.vars.find("sshot_format");
        const std::string k = it == settings.vars.end() ? "png" : qw::lowerName(it->second);
        return std::string(k == "jpg" || k == "jpeg" ? "jpg" : k == "tga" ? "tga" : "png");
    };
    std::string shotPath;       // screenshot: the file for the frame being made
    std::future<bool> shotDone;  // written by another thread, so the game does not stop
    double hurt = 0, bonus = 0, hurtAt = 0;  // the red and the gold over the view, in 255ths
    double painUntil = 0;  // the face on the status bar
    uint64_t hurtSeen = 0, bonusSeen = 0;
    qw::ViewKick viewKick;
    uint64_t kickHurt = 0, kickShot = 0;
    double kickAt = 0;
    bool swallowText = false, rawPressed = false;  // the text event of the console key itself
    std::deque<std::pair<double, std::string>> notifyLines;
    uint64_t centerSeen = 0;
    std::string centerText;
    std::string votedMap;           // hud_mapvote: the map somebody asks for, for 10 s
    double votedUntil = 0;
    double centerUntil = 0;  // con_notifytime: server prints shown 4 s, at most 4
    bool zoomed = false;
    std::map<std::string, std::string> temporary;
    std::map<std::string, std::string> aliases;  // alias NAME COMMANDS from the server's stufftext; the player's own are in settings
    // Quake's command buffer: what still has to run. "wait" leaves the rest for the next frame.
    std::deque<std::string> commands;
    bool running = false, waiting = false, scriptsChanged = false;
    // The element HUD (hud_style ezquake) and hud_editor.
    qw::EzHud ezHud;
    qw::EzHudState ezState;
    qw::HudPickups pickups;
    std::string ownFrag;
    double fragAt = -1;
    int fragSlot = -1;
    struct Tally { int kills = 0, deaths = 0, mates = 0, self = 0, streak = 0, taken = 0, dropped = 0, captured = 0; };
    std::map<std::string, Tally> tally;  // by name, out of the death messages: of this match, or since we came
    struct { int server = -1; double now = 0; bool standby = false; } tallied;
    std::string hudFolder, crossNow[2];  // the drawn crosshair and its outline, by the names of their pictures
    qw::HudPainter hudPainter(*r, [&](const std::string& name) -> qw::HudPainter::Load {
        return [&files = *vfs, name, charset = settings.charset, folder = hudFolder]() -> std::optional<qw::Picture> {
            if (name == "#") {
                if (charset != "off")
                    if (auto p = qw::loadCharset(files, charset)) return p;
                return qw::loadCharset(files, "original");
            }
            if (auto p = qw::vectorCross(name)) return p;
            if (name.rfind("crosshairs/", 0) == 0) return qw::loadCrosshair(files, name.substr(11));
            return qw::loadWadPicture(files, name, folder != "original", folder.find("..") == std::string::npos ? folder : "wad");
        };
    });
    bool hudDragStart = false, hudStale = true, hudEditing = false, hudWasEditing = false;
    qw::HudEdit hudEdit;
    std::unique_ptr<qw::Font> netFont;
    int netFontSize = 0;
    qw::NetGraphExtra netExtra;
    using HudVars = std::map<std::string, std::string>;  // of the elements, those that are not at their defaults
    std::vector<HudVars> hudUndo, hudRedo;               // the whole HUD before each step
    struct { HudVars vars; std::string style, ready; } hudBefore;  // the editor was opened on this one
    bool hudStarts = false, hudLeft = true;              // the ready HUDs are offered; the side of the list
    const auto elementVars = [&] {
        HudVars out;
        for (const auto& [k, v] : settings.vars) if (qw::hudElementKey(k)) out[k] = v;
        return out;
    };
    const auto setElementVars = [&](const HudVars& vars) {
        settings.vars.eraseIf([](const auto& kv) { return qw::hudElementKey(kv.first); });
        for (const auto& [k, v] : vars) settings.vars[k] = v;
        hudStale = scriptsChanged = true;
    };
    const auto changeHud = [&](const qw::HudEdit::Changes& list, bool step = true) {  // step: Undo comes back to here
        if (list.empty()) return;
        if (step) hudUndo.push_back(elementVars()), hudRedo.clear();
        for (const auto& [n, v] : list) {
            if (const auto d = qw::scriptDefaults().find(n); d != qw::scriptDefaults().end() && d->second == v) settings.vars.erase(n);
            else settings.vars[n] = v;
        }
        hudStale = scriptsChanged = true;
    };
    float mouseX = 0, mouseY = 0, hudScale = 1;             // the pointer in pixels; pixels of a 2D unit
    if (const char* at = std::getenv("QWNEXT_TEST_POINTER")) std::sscanf(at, "%f,%f", &mouseX, &mouseY);  // a test window has no mouse of its own
    struct { int slot = -2, sequence = -1, health = 0, armor = 0, items = 0; double lostHealthUntil = 0, lostArmorUntil = 0, at = -1, frameTime = 0, slowest = 0; std::array<double, 7> since{}; std::string status; double matchStart = 0, connected = 0; int fps = 0, minFps = 0; } ezSeen;
    qw::WeaponOrder weaponOrder{2, 1};  // the last `weapon` list
    auto stats = [&]() -> const std::array<int, 32>& { static const std::array<int, 32> none{}; return session ? session->parser().stats : none; };
    // A frame reads some 200 of them and a cfg with a HUD has 2000: what was read once is kept, as text and as a number, until one changes.
    struct Known { std::optional<std::string> text; int whole; float real; };
    struct ByName { using is_transparent = void; size_t operator()(std::string_view n) const { return std::hash<std::string_view>{}(n); } };
    std::unordered_map<std::string, Known, ByName, std::equal_to<>> known;
    uint64_t knownOf = settings.vars.version();
    const auto read = [&](std::string_view n) -> const Known& {
        if (std::exchange(knownOf, settings.vars.version()) != settings.vars.version()) known.clear();
        if (const auto it = known.find(n); it != known.end()) return it->second;
        const std::string name(n);
        Known k{std::nullopt, 0, 0};
        if (const auto it = settings.vars.find(name); it != settings.vars.end()) k.text = it->second;
        else if (const auto d = qw::scriptDefaults().find(name); d != qw::scriptDefaults().end()) k.text = d->second;
        if (k.text) k.whole = std::atoi(k.text->c_str()), k.real = qw::realOf(k.text->c_str());
        return known.emplace(name, std::move(k)).first->second;
    };
    auto cvar = [&](std::string_view n) { return read(n).text; };
    auto cvarInt = [&](std::string_view n) { return read(n).whole; };
    const auto galleryUsed = [&](const qw::GalleryPiece& p) {  // what the game shows now
        return p.art == (p.model.rfind("progs/bolt", 0) == 0 ? (cvarInt("r_shaftlook") ? qw::kArtNew : assets->lookOf(p.model) == qw::kArtFaithful ? qw::kArtFaithful : qw::kArtQuake) : assets->lookOf(p.model));
    };
    const auto layHud = [&] {  // at once: the next event and the next step look at where things are
        if (!hudStale) return;
        ezHud.configure([&](const std::string& n) { return cvar(n); });
        ezHud.build(ezState, hudEditing);
    };
    auto cvarFloat = [&](std::string_view n) { return read(n).real; };
    // cl_multiview: how many players share the screen. Only where everyone is known: demos of the server and QTV.
    auto splitCount = [&] {
        const int n = autoTrack && autoViews ? autoViews : cvarInt("cl_multiview");
        return n > 1 && watching() && !flying && parser() && parser()->mvd && !parser()->intermission ? n > 2 ? 4 : 2 : 1;
    };
    // r_viewmodelsize, r_viewmodeloffset and r_drawviewmodel, for a weapon already at the eye.
    auto holdGun = [&](qw::SceneEntity& gun, const qw::Camera& from) {
        float off[3] = {0, 0, 0}, fw[3], rt[3], up[3];
        std::sscanf(cvar("r_viewmodeloffset").value_or("").c_str(), "%f %f %f", &off[0], &off[1], &off[2]);
        for (float& v : off) v = v > -50 && v < 50 ? v : 0;
        qw::angleVectors(from.angles, fw, rt, up);
        gun.alpha = std::min(gun.alpha, settings.drawViewModel);
        gun.length = 0.5f + std::clamp(cvarFloat("r_viewmodelsize"), 0.0f, 1.0f) / 2;
        for (int k = 0; k < 3; k++) gun.origin[k] += rt[k] * off[0] - up[k] * off[1] + fw[k] * off[2];
    };
    std::vector<int> split;  // the slots of the other views, with cl_multiview
    auto splitLook = [&] {  // cl_mvinset
        const int how = cvarInt("cl_mvinset");
        const std::string corner = cvar("cl_mvinset_corner").value_or("");
        return qw::SplitLook{how == 1 ? qw::SplitLook::Small : how == 2 ? qw::SplitLook::Above : qw::SplitLook::Beside, corner.ends_with("left"), corner.starts_with("top"), std::clamp(cvarFloat("cl_mvinset_size"), 0.1f, 0.5f)};
    };
    auto castHud = [&] { return castAsked.value_or(demo && !demo->live() ? cvarInt("hud_broadcast") >= 2 : casting && cvarInt("hud_broadcast") >= 1); };
    auto castWanted = [&] { return watching() && parser() && settings.showHud && (castHud() || splitCount() > 1); };
    auto powerSkin = [&](const char* n) { return qw::safeSkinName(cvar(n).value_or("")); };
    auto fullSkins = [&] {  // r_fullbrightSkins, up to what the server allows (fbskins; none in Team Fortress)
        float most = 1;
        if (session && !session->parser().spectator) {
            const auto& info = session->parser().serverinfo;
            if (const auto it = info.find("fbskins"); it != info.end() && !it->second.empty()) most = std::clamp(qw::realOf(it->second.c_str()), 0.0f, 1.0f);
            else if (const auto dir = info.find("*gamedir"); dir != info.end() && dir->second == "fortress") most = 0;
        }
        return std::clamp(qw::realOf(cvar("r_fullbrightskins").value_or("1").c_str()), 0.0f, most);
    };
    // The server's fpd: what it asks clients not to do. ezQuake's cap on turning by keys and scripts.
    // How far up and down one can look: 70 and 80 degrees, or what the server says (sv_minpitch, sv_maxpitch).
    auto pitchLimit = [&](const char* key, float usual) {
        if (!playing()) return usual;
        const auto at = session->parser().serverinfo.find(key);
        if (at == session->parser().serverinfo.end() || at->second.empty()) return usual;
        const float v = std::strtof(at->second.c_str(), nullptr);
        return usual < 0 ? std::clamp(std::isfinite(v) ? v : usual, -90.0f, 0.0f) : std::clamp(std::isfinite(v) ? v : usual, 0.0f, 90.0f);
    };
    auto fpd = [&] {
        if (!session) return 0;
        const auto& info = session->parser().serverinfo;
        const auto it = info.find("fpd");
        return it == info.end() ? 0 : std::atoi(it->second.c_str());
    };
    auto yawLimited = [&] { return cvarInt("allow_scripts") < 2 || (fpd() & 1 << 15); };
    // vid_usedesktopres 0: vid_width x vid_height at vid_displayfrequency in fullscreen, or the nearest the screen can do.
    int viewIn = 0;  // what the eyes are in
    std::string screenAsked = "1";
    auto applyScreen = [&] {
        std::string asked = cvar("vid_usedesktopres").value_or("1");
        if (std::atoi(asked.c_str()) == 0) asked = *cvar("vid_width") + "x" + *cvar("vid_height") + "@" + *cvar("vid_displayfrequency");
        else asked = "1";
        if (asked == screenAsked) return;
        screenAsked = asked;
        SDL_DisplayMode closest{};
        const bool own = asked != "1" && SDL_GetClosestFullscreenDisplayMode(SDL_GetDisplayForWindow(win), cvarInt("vid_width"), cvarInt("vid_height"), cvarFloat("vid_displayfrequency"), false, &closest);
        if (asked != "1" && !own) console.print("no such screen mode: " + asked + "; the desktop's stays");
        if (!SDL_SetWindowFullscreenMode(win, own ? &closest : nullptr)) console.print(std::string("screen mode refused: ") + SDL_GetError());
    };
    // vid_displaynumber: the monitor, 0 the first; -1 leaves it to the system. vid_win_borderless: a window without frame.
    int monitorAsked = -1;
    bool bare = false;
    auto applyWindow = [&] {
        static std::string minimize;  // vid_minimize_on_focus_loss: empty = as SDL sees fit
        if (const std::string want = cvar("vid_minimize_on_focus_loss").value_or(""); want != minimize) SDL_SetHint(SDL_HINT_VIDEO_MINIMIZE_ON_FOCUS_LOSS, (minimize = want).empty() ? "auto" : want.c_str());
        if (const int want = cvarInt("vid_displaynumber"); want != monitorAsked) {
            monitorAsked = want;
            int n = 0;
            SDL_DisplayID* ids = SDL_GetDisplays(&n);
            if (want >= n) console.print("vid_displaynumber: this PC has " + std::to_string(n) + (n == 1 ? " monitor" : " monitors"));
            else if (ids && want >= 0 && SDL_GetDisplayForWindow(win) != ids[want]) {
                const int middle = static_cast<int>(SDL_WINDOWPOS_CENTERED_DISPLAY(ids[want]));
                if (!SDL_SetWindowPosition(win, middle, middle)) console.print(std::string("the window did not move: ") + SDL_GetError());
                screenAsked = "1";  // that monitor has modes of its own
            }
            SDL_free(ids);
        }
        if (const bool want = cvarInt("vid_win_borderless") != 0; want != bare) SDL_SetWindowBordered(win, !(bare = want));
    };
    Uint64 windowMoved = 0;
    auto keepWindowPlace = [&] {  // a second after the last change, so that dragging it does not write the file all the time
        if (!windowMoved || SDL_GetTicks() - windowMoved < 1000) return;
        windowMoved = 0;
        if (SDL_GetWindowFlags(win) & (SDL_WINDOW_FULLSCREEN | SDL_WINDOW_MAXIMIZED | SDL_WINDOW_MINIMIZED)) return;
        int x = 0, y = 0, ww = 0, wh = 0;
        if (cvarInt("vid_win_save_pos") && SDL_GetWindowPosition(win, &x, &y)) settings.vars["vid_xpos"] = std::to_string(x), settings.vars["vid_ypos"] = std::to_string(y);
        if (cvarInt("vid_win_save_size") && SDL_GetWindowSize(win, &ww, &wh)) settings.vars["vid_win_width"] = std::to_string(ww), settings.vars["vid_win_height"] = std::to_string(wh);
        saveSettings();
    };
    auto callBack = [&] {  // vid_flashonactivity: the button on the taskbar flashes when the game needs the player, who is elsewhere
        if (cvarInt("vid_flashonactivity") && !(SDL_GetWindowFlags(win) & SDL_WINDOW_INPUT_FOCUS)) SDL_FlashWindow(win, SDL_FLASH_UNTIL_FOCUSED);
    };
    auto lookAtDisplay = [&] {
        qw::Display d;
        int screens = 0;
        SDL_DisplayID* ids = SDL_GetDisplays(&screens);
        for (int i = 0; ids && i < screens; i++) {
            const char* name = SDL_GetDisplayName(ids[i]);
            d.screens.push_back(name && *name ? name : "");
        }
        SDL_free(ids);
        const SDL_DisplayID id = SDL_GetDisplayForWindow(win);
        if (const SDL_DisplayMode* m = SDL_GetCurrentDisplayMode(id)) d.now = {m->w, m->h, m->refresh_rate};
        int n = 0;
        if (SDL_DisplayMode** list = SDL_GetFullscreenDisplayModes(id, &n)) {
            for (int i = 0; i < n; i++) d.modes.push_back({list[i]->w, list[i]->h, list[i]->refresh_rate});
            SDL_free(list);
        }
        d.tearFree = r->tearFreeAvailable();
        d.cards = r->gpuNames();
        d.dlss = r->dlssAvailable();
        return d;
    };
    auto outlines = [&] { return playing() && qw::rulesetOf(settings.ruleset).noOutline ? 0 : cvarInt("gl_outline"); };
    auto trailFlags = [&](uint32_t f) {  // r_rockettrail and r_grenadetrail
        if (!(f & 3)) return f;
        const int kind = cvarInt(f & 1 ? "r_rockettrail" : "r_grenadetrail");
        const bool own = fxMode() == 2 && cvarInt("fx_trails") == qw::Effects::New && kind != 0 && kind != 8 && kind != 10;  // the new look: off, blue, green or its own
        return qw::trailOf(f, own ? 1 : kind);
    };
    // Chat and deaths: the console, a few seconds on screen, the frag list and the arsenal's count.
    std::deque<std::pair<double, qw::HudState::Kill>> kills;
    qw::ChatFilter chatFilter;
    std::map<std::string, double> fAnswered;  // when each f_ question was last answered
    std::vector<std::string> firedTriggers;  // aliases of msg_trigger, run once the lines are shown
    static const char* kColor[14] = {"#e8e8e8", "#8f6a3a", "#7f9fd3", "#3f8f3f", "#d33f3f", "#c99a2e", "#e3a07b", "#cdb49a",
                                     "#9c6fc1", "#d36fbf", "#b8a07a", "#3f9f8f", "#e5d24a", "#3f5fd3"};
    const auto colorCss = [](int c) {
        char css[8];
        std::snprintf(css, sizeof css, "#%06x", static_cast<unsigned>(qw::kPlayerColors[std::clamp(c, 0, qw::kLastColor)].rgb));
        return c >= 0 && c < 14 ? std::string(kColor[c]) : std::string(css);
    };
    // Speed jump. Each run is a file: qwnext/races/MAP/DATE.run
    bool jumpsListed = false;
    std::pair<std::string, std::string> jumpPick;  // map and name of the course chosen in the Speed Jump page
    const auto raceFolder = [&](const std::string& map) { return qw::utf8Path(basedir + "/" + qw::kOwnFolder + "/races") / qw::utf8Path(map); };
    const auto racesOf = [&](const std::string& map) {  // the best time first
        std::vector<qw::RaceRun> runs;
        std::error_code ec;
        for (std::filesystem::directory_iterator it(raceFolder(map), ec), end; !ec && it != end; it.increment(ec)) {
            if (it->path().extension() != ".run") continue;
            std::ifstream in(it->path(), std::ios::binary);
            if (auto run = qw::RaceRun::parse({std::istreambuf_iterator<char>(in), {}})) runs.push_back(std::move(*run));
        }
        std::stable_sort(runs.begin(), runs.end(), [](const qw::RaceRun& a, const qw::RaceRun& b) { return a.before(b); });
        return runs;
    };
    const auto routesOf = [&](const std::string& map) {
        for (const std::string& dir : {basedir + "/qwnext-ktx", basedir + "/" + qw::kOwnFolder + "/server/qwnext-ktx"})
            if (std::ifstream in(qw::utf8Path(dir + "/race/routes/" + map + ".route"), std::ios::binary); in) return qw::raceRoutes({std::istreambuf_iterator<char>(in), {}});
        return std::vector<qw::RaceRoute>();
    };
    // The best run of a course, read beside the frames. ROUTE "": the course that starts where we stand.
    const auto findGuide = [&](const std::string& map, const std::string& route, const float* at) {
        if (guideComing.valid()) return;
        qw::RaceRun here;
        here.steps.emplace_back();
        if (at) std::copy_n(at, 3, here.steps[0].at);
        guideKnown = true;
        guideComing = std::async(std::launch::async, [racesOf, routesOf, map, route, here]() -> std::optional<qw::RaceRun> {
            auto runs = racesOf(map);
            std::string name = route;
            if (name.empty()) {
                const auto routes = routesOf(map);
                const qw::RaceRoute* r = qw::raceRouteOf(routes, here);
                name = r ? r->name : qw::ownRoute(runs, here, map);
            }
            for (qw::RaceRun& r : runs) if (r.finished() && r.route == name) return std::move(r);  // the best is the first
            return std::nullopt;
        });
    };
    const auto raceDone = [&](qw::RaceRun run) {
        if (!assets || run.steps.size() < 2 || !cvarInt("race_save")) return;
        run.map = raceMap.empty() ? utf8(qw::utf8Path(assets->map()).stem()) : raceMap;
        run.player = qw::plainName(settings.name);
        const auto routes = routesOf(run.map);
        const qw::RaceRoute* route = qw::raceRouteOf(routes, run);
        const auto known = racesOf(run.map);
        run.route = route ? route->name : qw::ownRoute(known, run, run.map);
        if (run.date.size() != 14 || run.date.find_first_not_of("0123456789") != std::string::npos) run.date = std::to_string(SDL_GetTicksNS());
        float best = 0;
        for (const qw::RaceRun& r : known) if (r.finished() && r.route == run.route && (!best || r.time < best)) best = r.time;
        char text[160];
        if (!run.finished()) std::snprintf(text, sizeof text, "%.1f s, did not finish", static_cast<double>(run.length()));
        else if (!best) std::snprintf(text, sizeof text, "%.3f, the first time here", static_cast<double>(run.time));
        else std::snprintf(text, sizeof text, "%.3f, %s by %.3f", static_cast<double>(run.time), run.time < best ? "your new record" : "behind your record", static_cast<double>(std::fabs(run.time - best)));
        console.print(run.route + ": " + text);
        std::string speeds;
        for (const qw::RaceJump& j : run.jumps()) speeds += (speeds.empty() ? "" : " ") + std::to_string(static_cast<int>(j.speed + 0.5f));
        if (!speeds.empty()) console.print("speed at each jump: " + speeds);
        std::error_code ec;
        const auto dir = raceFolder(run.map);
        std::filesystem::create_directories(dir, ec);
        std::ofstream out(dir / qw::utf8Path(run.date + ".run"), std::ios::binary);
        if (!(out << run.text())) { console.print("the run could not be saved in " + utf8(dir)); return; }
        size_t tries = !run.finished();  // of those that did not finish, the last five of a course stay
        for (const qw::RaceRun& r : known)
            if (!r.finished() && r.route == run.route && r.date != run.date && ++tries > 5 && r.date.find_first_not_of("0123456789") == std::string::npos) std::filesystem::remove(dir / qw::utf8Path(r.date + ".run"), ec);
        jumpPick = {run.map, run.route}, jumpsListed = false;
        if (run.finished() && (!best || run.time < best)) raceGuide.reset(), guideKnown = false, guideName = run.route;  // the next try follows this one
        raceSeen = SDL_GetTicksNS() / 1e9;
        char took[48];
        std::snprintf(took, sizeof took, run.finished() ? "%.3f" : "%.1f s", static_cast<double>(run.length()));
        notifyLines.push_back({(SDL_GetTicksNS() - started) / 1e9, (run.finished() ? "" : screens->translated("Did not finish") + ": ") + took + ". " + screens->translated("Esc: see this run again")});
    };
    const auto leaveReplay = [&] {
        if (raceView && raceLined) firedTriggers.push_back("race_ready");
        raceView.reset();
        raceWatch = {};
    };
    static constexpr const char* kJumpMaps[] = {"ztricks", "zjumps", "slide", "race", "hoppa", "escape", "speedrush", "rawspeed", "rampcity", "dungeonsurf", "subslide", "slstart", "2bfree", "shifter", "rj3"};
    const auto listJumps = [&] {
        std::map<std::string, std::vector<qw::RaceRoute>> maps;  // those with courses, and those with times
        std::error_code ec;
        for (const std::string& dir : {basedir + "/qwnext-ktx", basedir + "/" + qw::kOwnFolder + "/server/qwnext-ktx"})
            for (std::filesystem::directory_iterator it(qw::utf8Path(dir + "/race/routes"), ec), end; !ec && it != end; it.increment(ec))
                if (it->path().extension() == ".route") maps[utf8(it->path().stem())];
        std::map<std::string, std::vector<qw::RaceRun>> times;
        for (std::filesystem::directory_iterator it(raceFolder(""), ec), end; !ec && it != end; it.increment(ec))
            if (it->is_directory(ec)) maps[utf8(it->path().filename())];
        const auto here = vfs->folders("maps", true);
        std::vector<qw::JumpCourse> rows;
        for (auto& [map, routes] : maps) {
            if (!qw::LocalServer::safeMap(map)) continue;
            routes = routesOf(map);
            const auto& runs = times[map] = racesOf(map);
            for (const qw::RaceRun& r : runs)  // a course of another server
                if (std::none_of(routes.begin(), routes.end(), [&](const qw::RaceRoute& known) { return known.name == r.route; })) routes.push_back({r.route, {}, 0});
            const bool missing = std::find(here.begin(), here.end(), map + ".bsp") == here.end() && std::find(here.begin(), here.end(), map) == here.end();
            for (size_t i = 0; i < routes.size(); ++i) {
                qw::JumpCourse row{map, routes[i].name, "", "", "race_pick " + map + " \"" + routes[i].name + "\"", missing || routes[i].nodes.empty() ? "" : "speedjump " + map + " " + std::to_string(i + 1), "", "", "", missing, false};
                int count = 0;
                std::string newest;
                for (const qw::RaceRun& r : runs) {
                    if (r.route != row.name) continue;
                    if (const std::string see = missing ? "" : "race_watch " + map + " " + r.date; r.date > newest) newest = r.date, row.last = see;
                    if (count++ || !r.finished()) continue;
                    char best[32];
                    std::snprintf(best, sizeof best, "%.3f", static_cast<double>(r.time));
                    row.best = best, row.watch = missing ? "" : "race_watch " + map + " " + r.date;
                    for (const qw::RaceJump& j : r.jumps()) row.speeds += (row.speeds.empty() ? "" : "  ") + std::to_string(static_cast<int>(j.speed + 0.5f));
                }
                if (row.last == row.watch) row.last.clear();
                if (count) row.runs = std::to_string(count);
                rows.push_back(std::move(row));
            }
        }
        // First where there are times, then the maps made for this, then those of matches, then what is missing.
        const auto rank = [](const qw::JumpCourse& j) {
            const bool made = std::any_of(std::begin(kJumpMaps), std::end(kJumpMaps), [&](const char* n) { return j.map.rfind(n, 0) == 0; });
            return j.missing ? 3 : !j.runs.empty() ? 0 : made ? 1 : 2;
        };
        std::stable_sort(rows.begin(), rows.end(), [&](const qw::JumpCourse& a, const qw::JumpCourse& b) { return rank(a) < rank(b); });
        auto at = std::find_if(rows.begin(), rows.end(), [&](const qw::JumpCourse& j) { return j.map == jumpPick.first && j.name == jumpPick.second; });
        if (at == rows.end()) at = rows.begin();
        std::vector<qw::JumpRun> list;
        if (at != rows.end()) {
            at->sel = true;
            float best = 0;
            for (const qw::RaceRun& r : times[at->map]) {
                if (r.route != at->name || list.size() >= 100) continue;
                char time[32], gap[32] = "";
                std::snprintf(time, sizeof time, r.finished() ? "%.3f" : "%.1f s", static_cast<double>(r.length()));
                if (!r.finished()) std::snprintf(gap, sizeof gap, "%s", screens->translated("not finished").c_str());
                else if (best > 0) std::snprintf(gap, sizeof gap, "+%.3f", static_cast<double>(r.time - best));
                else best = r.time;
                const std::string& d = r.date;  // 20261226200159
                list.push_back({r.finished() ? std::to_string(list.size() + 1) : "-", time, gap, d.size() == 14 ? d.substr(0, 4) + "-" + d.substr(4, 2) + "-" + d.substr(6, 2) + " " + d.substr(8, 2) + ":" + d.substr(10, 2) : "",
                                std::to_string(static_cast<int>(r.topSpeed() + 0.5f)), at->missing ? "" : "race_watch " + at->map + " " + d});
            }
        }
        screens->setJumps(std::move(rows), std::move(list));
    };
    const auto raceNamed = [](std::vector<qw::RaceRun> runs, const std::string& which) -> std::optional<qw::RaceRun> {  // its date, or its place in the list
        const size_t place = which.size() < 6 ? static_cast<size_t>(std::max(std::atoi(which.c_str()), 0)) : 0;
        for (size_t i = 0; i < runs.size(); ++i) if (i + 1 == place || runs[i].date == which) return std::move(runs[i]);
        return std::nullopt;
    };
    auto showPrints = [&](const std::vector<qw::ServerPrint>& lines, const qw::SvcParser& ps, double wall) {
        if (lines.empty()) return;
        std::vector<std::string> names, teams;
        for (const qw::PlayerInfo& p : ps.players) {
            names.push_back(qw::qwReadable(qw::infoStr(p.userinfo, "name")));
            teams.push_back(qw::infoStr(p.userinfo, "team"));
        }
        const auto tp = ps.serverinfo.find("teamplay");
        const bool teamGame = tp != ps.serverinfo.end() && std::atoi(tp->second.c_str()) > 0;
        const int me = playing() ? ps.playernum : scene.tracked;
        const std::string myName = me >= 0 ? names[static_cast<size_t>(me)] : "", myTeam = me >= 0 ? teams[static_cast<size_t>(me)] : "";
        const auto ours = [&](const std::string& n) {  // us, or our team
            if (n.empty() || myName.empty()) return false;
            const auto at = static_cast<size_t>(std::find(names.begin(), names.end(), n) - names.begin());
            return n == myName || (teamGame && at < teams.size() && teams[at] == myTeam);
        };
        const bool triggers = cvarInt("tp_msgtriggers") && (playing() ? !qw::rulesetOf(settings.ruleset).noTriggers : !cvarInt("cl_restrictions"));
        {
            const auto st = ps.serverinfo.find("status");
            const std::string status = st == ps.serverinfo.end() ? "" : qw::lowerName(st->second);
            const bool standby = status == "standby" || status == "countdown";
            // another map, the match begins, or a demo went back. ponytail: after going back it counts from there on
            if (ps.servercount != tallied.server || (tallied.standby && !standby) || ps.now < tallied.now - 1) tally.clear();
            tallied = {ps.servercount, ps.now, standby};
        }
        for (qw::ServerPrint print : lines) {
            if (print.level == 3) {
                const std::string own = qw::qtvChat(print.text);
                if (own != print.text && cvarInt("ignore_qtv")) continue;
                print.text = own;
            }
            const std::string plain = qw::plainText(print.text);
            if (int course = 0; std::sscanf(plain.c_str(), "route %d [tl:", &course) == 1) jumpTo.now = course;
            else if (plain.rfind("Command only available in race mode", 0) == 0) jumpTo.now = -1;
            std::string line = cvarInt("scr_coloredtext") ? print.text : plain;
            if (print.level == 3 && chatFilter.hides(plain, names, teams, playing() ? me : -1, teamGame, wall, [&](const char* n) { return static_cast<double>(cvarFloat(n)); })) continue;
            if (print.level == 3) {
                const qw::ChatLine said = qw::readChat(plain, names);
                if (said.kind != qw::ChatLine::kNone && said.slot != me) callBack();
                const bool watcher = said.slot >= 0 && qw::infoStr(ps.players[static_cast<size_t>(said.slot)].userinfo, "*spectator") == "1";
                if (const std::string kind = qw::chatSound(said.kind, watcher, cvarInt("s_chat_custom")); !kind.empty()) {
                    static const float here[3] = {0, 0, 0};
                    // a player hears Quake's own sound, whatever the file chosen: as ezQuake does
                    const qw::Wav* w = wav(playing() ? "misc/talk.wav" : cvar(kind + "_file").value_or(""));
                    if (const float loud = std::clamp(cvarFloat(kind + "_volume"), 0.0f, 1.0f); w && loud > 0) mixer.start(-1, 0, w, loud, 0, here), ++chatSounds;
                }
                if (const int mode = cvarInt("con_timestamps")) {  // 2: with the seconds, but not during a match of ours
                    const std::time_t t = std::time(nullptr);
                    char at[16];
                    std::strftime(at, sizeof at, mode == 2 && (!playing() || tallied.standby) ? "%H:%M:%S " : "%H:%M ", std::localtime(&t));
                    line = at + line;
                }
            }
            if (print.level == 3 && playing() && session)  // f_version and the like, asked aloud: one answer to each in 20 s
                if (const qw::ChatLine said = qw::readChat(plain, names); said.kind == qw::ChatLine::kAll || said.kind == qw::ChatLine::kSpec)
                    if (const std::string f = qw::fRequest(said.text); !f.empty() && (f != "f_system" || cvarInt("allow_f_system")) && (!fAnswered.contains(f) || wall - fAnswered[f] >= 20)) {
                        fAnswered[f] = wall;
                        qw::FFacts facts{__DATE__, SDL_GetPlatform(), qw::cpuName(), r->gpuName(), SDL_GetSystemRAM()};
                        facts.weapons = settings.newWeapons != 0;
                        facts.items = settings.newItems != 0 || settings.simpleItems;
                        facts.players = settings.newPlayers != 0;
                        facts.world = settings.newWorld != 0;
                        facts.skins = settings.newWeapons != 0 && std::any_of(settings.weaponSkins.begin(), settings.weaponSkins.end(), [](const auto& w) { return w.second != "quake"; });
                        facts.version = QWNEXT_VERSION;
                        facts.ruleset = settings.ruleset;
                        facts.server = liveServer;
                        if (const std::string text = qw::fReply(f, facts); !text.empty()) firedTriggers.push_back("say " + text);
                    }
            if (triggers)
                for (const std::string& a : qw::triggered(settings.triggers, {print.level, plain})) {
                    if (settings.aliases.contains(qw::lowerName(a))) firedTriggers.push_back(a);
                    else console.print("trigger \"" + a + "\" has no matching alias");
                }
            if (print.level != 3)
                if (const std::string m = qw::votedMap(plain); !m.empty()) votedMap = m, votedUntil = wall + 10;
            const auto o = qw::readObituary(plain, names);
            if (!o && ((plain.starts_with("no weapon") && cvarInt("ignore_no_weapon")) || (plain.starts_with("not enough ammo") && cvarInt("ignore_not_enough_ammo")))) continue;
            if (const int how = cvarInt("scr_coloredfrags"); o && how) {  // 1: the shirt of each; 2: our side and the other
                const auto css = [&](const std::string& n) -> std::string {
                    const auto at = static_cast<size_t>(std::find(names.begin(), names.end(), n) - names.begin());
                    if (n.empty() || at >= names.size()) return "";
                    const std::string own = qw::trackerRgb(cvar(ours(n) ? "scr_coloredfrags_team" : "scr_coloredfrags_enemy").value_or(""));
                    return !own.empty() ? own : how == 2 ? (ours(n) ? "#66dd88" : "#ff7766") : colorCss(qw::topOf(qw::playerColors(ps.players[at].userinfo)));
                };
                line = qw::colourNames(line, o->killer, css(o->killer), o->victim, css(o->victim));
            }
            const int where = o ? cvarInt("con_fragmessages") : 1;  // 2: only in the console
            if (where) console.print(line);
            if (where == 1) notifyLines.push_back({wall, line});
            if (!o) {
                if (const auto f = cvarInt("r_tracker") && cvarInt("r_tracker_flags") && print.level != 3 ? qw::readFlag(plain, names) : std::nullopt) {
                    Tally& t = tally[f->player];
                    const int n = ++(f->what == 't' ? t.taken : f->what == 'd' ? t.dropped : t.captured);
                    const std::string what = f->what == 't' ? "taken" : f->what == 'd' ? "dropped" : "captured";
                    if (f->player == myName) kills.push_back({wall, {"You've " + what + " the flag", "flags " + what + ": " + std::to_string(n), "", "streak us"}});
                }
                continue;
            }
            if (!o->suicide && !o->killer.empty() && !o->victim.empty() && o->victim == myName) lastKiller = o->killer, killedAt = wall;
            if (!o->victim.empty()) tally[o->victim].deaths++;
            if (o->suicide) tally[o->victim.empty() ? o->killer : o->victim].self++;
            else if (!o->killer.empty()) (o->teamkill ? tally[o->killer].mates : tally[o->killer].kills)++;
            const bool mine = !myName.empty() && (o->killer == myName || o->victim == myName);
            if (mine && o->killer == myName && !o->victim.empty() && !ours(o->victim) && !o->teamkill && !o->suicide) {
                ownFrag = cvar("r_tracker_own_frag_prefix").value_or("") + o->victim;
                fragAt = wall;
                fragSlot = me;
            }
            if (cvarInt("r_tracker") && (cvarInt("r_tracker_frags") == 2 || (cvarInt("r_tracker_frags") == 1 && mine))) {
                const bool friends = o->teamkill || (!o->killer.empty() && !o->victim.empty() && ours(o->killer) && ours(o->victim));
                const char* look = friends ? "team" : ours(o->victim) ? "bad" : ours(o->killer) ? "good" : "";
                kills.push_back({wall, {o->killer, o->weapon, o->victim.empty() ? "teammate" : o->victim, look}});
                if (o->killer.empty() && o->teamkill) kills.back().second.killer = "teammate";
                if (o->suicide) kills.back().second.look = ours(o->victim) ? "bad self" : "self";
                const bool killerUs = !myName.empty() && o->killer == myName, victimUs = !myName.empty() && o->victim == myName;
                const std::string others = cvar("r_tracker_positive_enemy_vs_enemy").value_or("");  // "" leaves a frag among enemies uncoloured
                if (const std::string css = qw::trackerRgb(cvar(others == "0" ? "r_tracker_color_bad" : "r_tracker_color_good").value_or(""));
                    !others.empty() && !css.empty() && !o->suicide && !o->teamkill && !ours(o->killer) && !ours(o->victim))
                    kills.back().second.left = kills.back().second.right = css;
                if (const std::string kind = qw::trackerColor(*o, ours(o->killer), ours(o->victim), killerUs, victimUs, !cvarInt("r_tracker_positive_enemy_suicide")); !kind.empty())
                    if (const std::string css = qw::trackerRgb(cvar("r_tracker_color_" + kind).value_or("")); !css.empty()) kills.back().second.left = kills.back().second.right = css;
                const auto quad = [&](const std::string& n) {
                    const auto at = static_cast<size_t>(std::find(names.begin(), names.end(), n) - names.begin());
                    if (n.empty() || at >= names.size()) return false;
                    if (playing() && static_cast<int>(at) == ps.playernum) return (ps.stats[15] & (1 << 22)) != 0;
                    if (ps.mvd) return (ps.playerStats[at][15] & (1 << 22)) != 0;
                    return std::any_of(scene.entities.begin(), scene.entities.end(), [&](const qw::SceneEntity& e) { return e.slot == static_cast<int>(at) && (e.effects & 64); });
                };
                if (const std::string css = qw::trackerRgb(cvar("r_tracker_color_quadfrag").value_or("")); !css.empty() && quad(o->killer)) {
                    kills.back().second.left = css;
                    if (cvarInt("r_tracker_color_quadfrag_colorfix")) kills.back().second.right = css;
                }
                const std::string mate = cvar("r_tracker_string_teammate").value_or("teammate");
                for (std::string* n : {&kills.back().second.killer, &kills.back().second.victim})
                    if (*n == "teammate") *n = mate;
                    else if (const int most = std::abs(cvarInt("r_tracker_name_width")); most) n->resize(std::min(n->size(), static_cast<size_t>(most)));
                if (o->suicide || (o->killer.empty() && !o->teamkill)) {
                    qw::HudState::Kill& k = kills.back().second;
                    if (const std::string how = cvar(o->suicide ? "r_tracker_string_suicides" : "r_tracker_string_died").value_or(""); !how.empty() && k.killer.empty())
                        k.killer = std::exchange(k.victim, how), k.look = ours(o->victim) ? "bad" : "";
                }
                if (const int to = cvarInt("r_tracker_inconsole")) {  // 1 there and not on the list, 2 both, 3 both but not among the notify lines
                    const qw::HudState::Kill k = kills.back().second;
                    std::string text = cvar("r_tracker_string_inconsole_prefix").value_or("");
                    for (const std::string& part : {k.killer, k.weapon, k.victim})
                        if (!part.empty()) text += (text.empty() || text.back() == ' ' ? "" : " ") + part;
                    console.print(text);
                    if (to != 3) notifyLines.push_back({wall, text});
                    if (to == 1) kills.pop_back();
                }
            }
            // r_tracker_streaks: frags in a row without dying, told at 5, 10, 15, 20, 50 and 100 and when they end
            const std::string dead = o->victim.empty() && o->suicide ? o->killer : o->victim;
            const auto tell = [&](const std::string& who, const std::string& what, const std::string& by) {
                if (cvarInt("r_tracker") && cvarInt("r_tracker_streaks")) kills.push_back({wall, {who, what, by, ours(who) ? "streak us" : "streak"}});
            };
            if (!o->suicide && !o->teamkill && !o->killer.empty())
                if (const int n = ++tally[o->killer].streak; !qw::streakName(n, true).empty()) tell(o->killer, "is " + qw::streakName(n, true) + " (" + std::to_string(n) + " kills)", "");
            if (!dead.empty())
                if (const int n = std::exchange(tally[dead].streak, 0); !qw::streakName(n, false).empty())
                    tell(dead, "streak of " + std::to_string(n) + (o->suicide ? " ended" : " ended by"), o->suicide ? "" : o->killer.empty() ? "teammate" : o->killer);
            if (!playing() || o->killer != myName || o->victim == myName) continue;
            if (std::none_of(qw::weapons().begin(), qw::weapons().end(), [&](const auto& w) { return o->weapon == w.id; })) continue;
            const int now = ++frags[o->weapon];
            qw::saveFrags(fragsPath, frags);
            for (const qw::WeaponSkin& s : skins)
                if (s.weapon == o->weapon && s.frags == now) notifyLines.push_back({wall, screens->translated("Unlocked") + ": " + s.name});
            const int all = qw::fragsFor(frags, "player");
            if (qw::playerLevel(all) > qw::playerLevel(all - 1)) notifyLines.push_back({wall, screens->translated("Level") + " " + std::to_string(qw::playerLevel(all))});
            for (const qw::WeaponSkin& b : bodies)
                if (b.frags == all) notifyLines.push_back({wall, screens->translated("Unlocked") + ": " + b.name});
            screens->setArsenal(skins, frags);
        }
    };
    // 0 off, 1 on; the modes from `duel` on count only in deathmatch 1.
    auto weaponMode = [&](const std::string& n, int duel) {
        const int m = cvarInt(n);
        if (m < duel) return m;
        const auto dm = session ? session->parser().serverinfo.find("deathmatch") : decltype(session->parser().serverinfo.end()){};
        return session && dm != session->parser().serverinfo.end() && dm->second == "1" ? m - duel + 1 : 0;
    };
    auto pickWeapon = [&] {
        const int best = qw::bestWeapon(weaponOrder, stats(), cvarInt("cl_safeswitch") ? 0 : weaponOrder[0]);
        if (!best) return 0;
        if (cvarInt("cl_weaponforgetorder")) weaponOrder = {best, best == 2 || cvarInt("cl_weaponhide_axe") ? 1 : 2, best == 2 || cvarInt("cl_weaponhide_axe") ? 0 : 1};
        return best;
    };
    // Statements to run: before what is waiting (an alias in place of its name) or after it (a key, the console).
    auto queueText = [&](const std::string& text, bool first) {
        std::vector<std::string> all;
        std::istringstream lines(text);
        for (std::string l; std::getline(lines, l);) {
            if (!l.empty() && l.back() == '\r') l.pop_back();
            for (std::string& st : qw::Console::statements(l))
                if (!blank(st)) all.push_back(std::move(st));
        }
        commands.insert(first ? commands.begin() : commands.end(), all.begin(), all.end());
    };
    std::function<void()> runCommands;
    qw::Teamplay team(cvar);
    qw::FloodGuard flood;
    uint64_t teamSounds = 0;
    int teamSequence = -1;
    auto macro = [&](const std::string& n) -> std::optional<std::string> {
        if (n == "weaponnum") return std::to_string(cvarInt("cl_weaponpreselect") ? qw::bestWeapon(weaponOrder, stats(), qw::heldWeapon(stats())) : qw::heldWeapon(stats()));
        if (n == "mapname") return scene.map.size() > 9 ? std::filesystem::path(scene.map).stem().string() : "";
        if (n == "gamedir") return vfsGame;
        if (n == "serverip") return liveServer;
        if (n == "ping" || n == "latency") return std::to_string(session ? session->parser().players[session->parser().playernum].ping : 0);
        return team.macro(n);
    };
    auto runTriggers = [&] { for (const std::string& a : std::exchange(firedTriggers, {})) queueText(a, false); };
    auto runText = [&](const std::string& text) { queueText(text, running); if (!running && !waiting) runCommands(); };
    std::pair<int, int> lastFired{-1, 0};  // r_viewmodellastfired: player, weapon model
    // The match tools of ezQuake: a match (KTX's "status") is recorded, photographed and logged by itself.
    struct { bool standby = false, over = false, running = false, recording = false, ownDemo = false, ready = false, force = false; int map = 0; double start = 0, end = 0; std::string name, log; } match;
    const auto gameFolder = [&](const char* var, const char* fallback) {  // a folder inside the basedir, whatever the cfg says
        const std::string dir = qw::safeRelative(cvar(var).value_or(""));
        return dir.empty() ? std::string(fallback) : dir;
    };
    const auto matchTemp = [&] { return basedir + "/" + gameFolder("demo_dir", "qwnext/demos") + "/temp/_!_temp_!_.qwd"; };
    const auto matchFile = [&](const std::string& dir, const char* ext) {  // the first free NAME_000.ext, its folder made
        const std::string base = basedir + "/" + dir + "/" + match.name;
        std::error_code ec;
        std::filesystem::create_directories(qw::utf8Path(base).parent_path(), ec);
        for (int n = 0; n < 1000; n++) {
            char tail[16];
            std::snprintf(tail, sizeof tail, "_%03d.", n);
            if (!std::filesystem::exists(qw::utf8Path(base + tail + ext), ec)) return base + tail + ext;
        }
        return std::string();
    };
    const auto saveMatchDemo = [&] {
        match.ready = false;
        const std::string to = matchFile(gameFolder("demo_dir", "qwnext/demos"), "qwd");
        std::error_code ec;
        if (!to.empty()) std::filesystem::rename(qw::utf8Path(matchTemp()), qw::utf8Path(to), ec);
        console.print(to.empty() || ec ? "match demo: could not save " + match.name : "match demo saved: " + to);
        demosListed = false;
    };
    const auto endMatch = [&](bool cancelled) {
        const double lasted = SDL_GetTicksNS() / 1e9 - match.start;
        const bool keep = !cancelled || lasted > cvarFloat("match_auto_minlength");
        match.running = false;
        match.end = 0;
        if (match.ownDemo) {
            if (session && session->recording()) session->stopRecord();
            match.recording = match.ownDemo = false;
            match.ready = true;
        }
        if (match.ready) {
            if (cvarInt("match_auto_record") == 2 && keep) saveMatchDemo();
            else if (cvarInt("match_auto_record") == 1) console.print("match demo recorded: match_save keeps it");
        }
        if (console.log) {
            console.log = nullptr;
            if (const std::string to = keep ? matchFile(gameFolder("log_dir", "qwnext/logs"), "log") : ""; !to.empty()) {
                std::ofstream out(qw::utf8Path(to), std::ios::binary);
                if (!cvarInt("log_readable")) out << match.log;
                else {  // without the color codes and the letters that only Quake has
                    std::istringstream all(match.log);
                    for (std::string l; std::getline(all, l);) out << qw::plainText(l) << '\n';
                }
            }
        }
    };
    const auto matchFrame = [&] {
        const double wall = SDL_GetTicksNS() / 1e9;
        const bool on = session && session->active();
        if ((match.running || match.end) && (!on || session->mapChanges() != match.map)) endMatch(!match.end);
        if (match.end && wall > match.end) endMatch(false);
        if (!on) { match.standby = match.over = false; return; }
        const auto& ps = session->parser();
        match.map = session->mapChanges();
        const auto it = ps.serverinfo.find("status");
        const std::string status = it == ps.serverinfo.end() ? "" : qw::lowerName(qw::qwReadable(it->second));
        const bool standby = status == "standby" || status == "countdown";
        const auto name = [&] {
            const std::time_t now = std::time(nullptr);
            const std::string map = ps.models.size() > 1 ? std::filesystem::path(ps.models[1]).stem().string() : "";
            match.name = qw::matchName(ps, map, *std::localtime(&now), [&](const std::string& n) { return cvar(n).value_or(""); }).name;
        };
        const bool ours = !ps.spectator || cvarInt("match_auto_spectating");
        if ((match.standby && !standby && !ps.intermission && ours) || std::exchange(match.force, false)) {
            if (match.running || match.end) endMatch(!match.end);
            name();
            match.running = true;
            callBack();
            match.ready = false;
            match.start = wall;
            if (cvarInt("match_auto_record")) {
                std::error_code ec;
                std::filesystem::create_directories(qw::utf8Path(matchTemp()).parent_path(), ec);
                if (session->recording()) console.print("match demo: skipped, already recording");
                else if (session->startRecord(matchTemp())) match.recording = match.ownDemo = true, console.print("recording this match");
                else console.print("match demo: cannot create " + matchTemp());
            }
            if (cvarInt("match_auto_logconsole")) { match.log.clear(); console.log = &match.log; }
        }
        if (!match.over && ps.intermission) {
            if (match.running) match.running = false, match.end = wall + 4;  // MT_SCOREBOARD_SHOWIME: the scoreboard is in the demo
            else if (ours) name();
            size_t others = 0;
            for (size_t i = 0; i < ps.players.size(); i++) others += static_cast<int>(i) != ps.playernum && !ps.players[i].userinfo.empty() && qw::infoStr(ps.players[i].userinfo, "*spectator").empty();
            if (cvarInt("match_auto_sshot") && ours && others) shotPath = matchFile(gameFolder("sshot_dir", "qwnext/screenshots"), shotKind().c_str());
        } else if (match.running && !match.standby && standby) endMatch(true);
        match.standby = standby;
        match.over = ps.intermission;
    };
    std::function<void(const std::vector<std::string>&)> runCommand;
    const auto joinLeague = [&](const qw::LeagueJoin& j) {
        leagueMatch = j;
        joinAsSpectator = j.spectator;
        console.print("QWLeague: joining " + j.server);
        runCommand({"connect", j.server});
        joinAsSpectator.reset();
    };
    const auto enterLeague = [&] {  // the match that the account says is ours
        const qw::LeagueMatch& m = accountNow.match;
        if (m.stage != qw::LeagueMatch::On || m.join.server.empty() || m.join.token.empty()) return;
        if (leagueEnter.id != m.id) leagueEnter.id = m.id, leagueEnter.tries = 0;
        qw::LeagueJoin j = m.join;
        if (leagueEnter.tries++ > 0) j.proxy.clear();  // the proxy may be what is down
        leagueEnter.at = qw::leagueClock();
        menu.open = false;
        joinLeague(j);
    };
    const auto leagueFrame = [&] {  // whatever is on the screen: a match found does not wait
        if (const std::string url = account.takeUrl(); !url.empty() && !leagueTest && !SDL_OpenURL(url.c_str())) leagueNote = "The browser did not open.";  // Google and Discord take a password nowhere else; only after the player's click
        else if (!url.empty() && leagueTest) {  // the site of the test plays the browser's part too
            static std::future<bool> browser;
            browser = std::async(std::launch::async, [url] { return runHidden({"curl", "-s", "-m", "20", url}); });
        }
        if (accountSeen != account.changes()) accountSeen = account.changes(), accountNow = account.state();
        const qw::LeagueMatch& m = accountNow.match;
        if (accountNow.phase != qw::LeagueState::Found) return;
        if (m.stage == qw::LeagueMatch::Ready && leagueEnter.told != m.id) {
            leagueEnter.told = m.id;
            console.print("QWLeague: a match was found. Accept it on the QWLeague page.");
            if (cvarInt("league_alert")) {
                static const float here[3] = {0, 0, 0};
                if (menuSound("found")) {}
                else if (const qw::Wav* w = wav("misc/talk.wav")) mixer.start(-1, 0, w, 1, 0, here);  // the menu is silent, this one is not
                SDL_FlashWindow(win, SDL_FLASH_UNTIL_FOCUSED);
                console.open = false, menu.open = true;
                screens->setPage("league");
            }
        }
        // in by itself when it was accepted here; again when the way failed, a few times
        if (m.stage == qw::LeagueMatch::On && m.seenEarly && !session && (leagueEnter.id != m.id || (leagueEnter.tries < 3 && qw::leagueClock() - leagueEnter.at > 10))) enterLeague();
        else if (m.stage == qw::LeagueMatch::On && m.seenEarly && leagueEnter.id != m.id) enterLeague();
    };
    const auto leagueShown = [&](qw::LeagueView& v) {  // the account's part of the page
        const qw::LeagueState& s = accountNow;
        const qw::LeagueMatch& m = s.match;
        const bool found = s.phase == qw::LeagueState::Found;
        v.step = !s.signedIn ? "out" : s.phase == qw::LeagueState::Searching ? "search" : !found ? "idle" : m.stage == qw::LeagueMatch::Ready ? "ready" : m.stage == qw::LeagueMatch::Maps ? "maps"
               : m.stage == qw::LeagueMatch::On ? "play" : "server";
        v.busy = s.busy;
        if (v.note.empty()) v.note = s.note;
        if (v.note.empty() && s.away && s.signedIn) v.note = "QWLeague did not answer. It is asked again in a few seconds.";
        v.who = leagueWho, v.field = leagueField;
        for (const char c : leaguePass) if ((static_cast<unsigned char>(c) & 0xC0) != 0x80) v.pass += "\xe2\x80\xa2";
        v.me = s.me.name, v.rating = s.me.rating > 0 ? std::to_string(s.me.rating) : "", v.home = s.me.home, v.cap = std::to_string(s.me.cap);
        v.quick = cvarInt("league_quick") != 0;
        const std::string on = ' ' + cvar("league_modes").value_or("") + ' ';
        for (const auto& [id, title] : {std::pair{"1on1", "1on1"}, {"aim", "Aim"}, {"2on2", "2on2"}, {"4on4", "4on4"}, {"4on4x", "4on4 X"}})
            if (!v.quick || qw::leagueQuick(id)) v.modes.push_back({id, title, on.find(std::string(" ") + id + ' ') != std::string::npos});
        const double t = s.phase == qw::LeagueState::Searching ? qw::leagueClock() - s.since : m.until > 0 ? m.until - qw::leagueClock() : -1;
        if (t >= 0) {
            char b[16];
            std::snprintf(b, sizeof b, "%d:%02d", static_cast<int>(t) / 60 % 1000, static_cast<int>(t) % 60);
            v.clock = b;
        }
        if (s.phase == qw::LeagueState::Searching) for (const std::string& mode : s.modes) v.what += (v.what.empty() ? "" : ", ") + mode;
        else if (m.stage == qw::LeagueMatch::On || m.stage == qw::LeagueMatch::Server) for (const std::string& map : m.maps) v.what += (v.what.empty() ? "" : ", ") + map;
        else v.what = m.mode;
        if (!found) return;
        int picked = 0, banned = 0;
        for (const qw::LeagueMap& p : m.pool) {
            v.pool.push_back({p.name, std::to_string(p.picks), std::to_string(p.bans), "", p.mine});
            picked += p.mine > 0, banned += p.mine < 0;
        }
        v.left = std::to_string(std::max(0, m.picks - picked)) + " / " + std::to_string(std::max(0, m.bans - banned));
        v.seats = m.seats;
        for (const qw::LeagueSeat& p : m.seats) v.accepted = v.accepted || (p.me && p.ready);
    };
    const auto leagueSignIn = [&] {
        if (leagueWho.empty() || leaguePass.empty()) { leagueField = leagueWho.empty() ? 1 : 2; return; }
        account.signIn(leagueWho, leaguePass);
    };
    runCommand = [&](const std::vector<std::string>& w) {
        if (w.empty()) return;
        auto rest = [&] {
            std::string r;
            for (size_t i = 1; i < w.size(); ++i) r += (i > 1 ? " " : "") + w[i];
            return r;
        };
        // ezQuake names with a QWNext equivalent (docs/estudos/nomes-comandos.md)
        const std::string c = w[0] == "vid_vsync" ? "vsync" : w[0] == "vid_fullscreen" ? "fullscreen" : w[0];
        if (demo && demo->live() && (c.rfind("demo_jump", 0) == 0 || c == "demo_capture" || c == "cl_demospeed" || c == "demo_setspeed")) {
            console.print(c + ": not over QTV, the game is going on");
            return;
        }
        // on/off commands: no argument toggles, 0 or 1 sets; false = bad argument (already reported)
        auto toggleWanted = [&](bool now) {
            const std::string v = rest();
            if (blank(v)) return true;
            if (v != "0" && v != "1") { console.print(c + ": use 0 or 1"); return false; }
            return (v == "1") != now;
        };
        auto held = [&](const std::string& n) -> bool* {  // +forward / -forward and friends
            const std::string b = n.size() > 1 && (n[0] == '+' || n[0] == '-') ? n.substr(1) : std::string();
            return b == "forward" ? &play.forward : b == "back" ? &play.back : b == "moveleft" ? &play.moveleft
                 : b == "moveright" ? &play.moveright : b == "moveup" ? &play.moveup : b == "movedown" ? &play.movedown
                 : b == "jump" ? &play.jump : b == "attack" ? &play.attack : b == "left" ? &play.left : b == "right" ? &play.right
                 : b == "lookup" ? &play.lookup : b == "lookdown" ? &play.lookdown
                 : b == "speed" ? &play.walk : b == "strafe" ? &play.strafe : nullptr;
        };
        if (watching() && (c == "+attack" || c == "+fire" || c == "+fire_ar")) {
            if (!flying) flying = true;
            else if (track >= 0 && (session ? qw::playerPresent(*parser(), track) : qw::playerCurrent(*parser(), track))) flying = false;
            else if (!followNext(1)) console.print("nobody to follow");
            return;
        }
        if (watching() && !flying && (c == "+jump" || c == "+movedown")) { autoTrack = false; followNext(c == "+jump" ? 1 : -1); return; }
        if (c == "track") {  // track NAME or its number in "users"; track off: the free camera
            if (!watching()) { console.print("track: only while watching"); return; }
            const std::string who = rest();
            autoTrack = false;  // whoever chooses a camera takes it from the director
            if (who == "off") { flying = true, meetFirst = false; return; }
            if (who == "next" || who == "prev") { followNext(who == "next" ? 1 : -1); return; }
            for (int k = 0; !who.empty() && k < qw::kMaxClients; k++)
                if (const auto& p = parser()->players[k]; qw::playerPresent(*parser(), k) && (std::to_string(p.userid) == who || qw::qwReadable(qw::infoStr(p.userinfo, "name")) == who)) {
                    track = k;
                    flying = false;
                    return;
                }
            console.print("track NAME, track NUMBER (see users), track next, track prev or track off");
            return;
        }
        if (c == "trackkiller") {
            if (!watching()) console.print("trackkiller: only while watching");
            else if (autoTrack = false, killedAt = -1; !followName(lastKiller)) console.print("trackkiller: nobody killed this player yet");
            return;
        }
        if (c == "trackteam") {  // the next player of a team; no name: of the same one
            if (!watching()) { console.print("trackteam: only while watching"); return; }
            const int from = track >= 0 ? track : scene.tracked;
            const auto teamOf = [&](int k) { return qw::qwReadable(qw::infoStr(parser()->players[static_cast<size_t>(k)].userinfo, "team")); };
            const std::string wanted = w.size() > 1 ? rest() : from >= 0 ? teamOf(from) : "";
            autoTrack = false;
            for (int k = 1; k <= qw::kMaxClients; k++)
                if (const int s = (from + k + qw::kMaxClients) % qw::kMaxClients; qw::playerPresent(*parser(), s) && teamOf(s) == wanted) { track = s; flying = false; return; }
            console.print("trackteam: nobody plays for \"" + wanted + "\"");
            return;
        }
        if (c == "play" || c == "playvol") {  // play FILE...; playvol FILE VOLUME...
            const size_t step = c == "play" ? 1 : 2;
            if (w.size() < 1 + step) { console.print(step == 1 ? "usage: play SOUND..." : "usage: playvol SOUND VOLUME..."); return; }
            const float here[3] = {0, 0, 0};
            for (size_t i = 1; i + step <= w.size(); i += step) {
                std::string file = w[i];
                if (const size_t slash = file.find_last_of('/'); file.find('.', slash == std::string::npos ? 0 : slash) == std::string::npos) file += ".wav";
                const float loud = step == 1 ? 1 : std::clamp(static_cast<float>(qw::numberOf(w[i + 1].c_str())), 0.0f, 1.0f);
                if (const qw::Wav* s = vfs ? wav(file) : nullptr) mixer.start(-1, 0, s, loud, 0, here), ++soundsStarted;
                else console.print(c + ": cannot play sound/" + file);
            }
            return;
        }
        if (c == "stopsound") { mixer.clear(); staticsKey.clear(); return; }  // the map's own ones come back
        if (c == "mutesound") { muted = !muted; console.print(muted ? "sound muted" : "sound on"); return; }
        if (c == "centerview") { if (playing() || flying) play.angles[0] = 0; return; }
        if (c == "version") { console.print(std::string("QWNext " QWNEXT_VERSION ", ") + __DATE__ + " " + __TIME__); return; }
        if (c == "user") {  // user NUMBER|NAME: everything the server says of a player
            const std::string who = rest();
            if (parser())
                for (const auto& p : parser()->players)
                    if (!who.empty() && !p.userinfo.empty() && (std::to_string(p.userid) == who || qw::qwReadable(qw::infoStr(p.userinfo, "name")) == who)) {
                        std::string at = p.userinfo, key;
                        for (size_t from = 1, n = 0; from <= at.size(); n++) {
                            const size_t to = std::min(at.find('\\', from), at.size());
                            const std::string part = qw::qwReadable(at.substr(from, to - from));
                            if (n % 2) console.print(key + "  " + part);
                            else key = part;
                            from = to + 1;
                        }
                        return;
                    }
            console.print("usage: user NUMBER or NAME (see users)");
            return;
        }
        if (c == "cfg_folder") {
            std::error_code ec;
            const auto now = qw::utf8Path(settingsPath).parent_path(), game = gameConfigs(basedir), home = homeConfigs(), mark = game / "in-home.txt";
            const std::string want = w.size() > 1 ? w[1] : "";
            const auto say = [&](const std::string& s) { if (menu.open) menu.status = s; console.print(s); };
            if (want != "game" && want != "home") { console.print("cfg_folder game|home: " + utf8(now)); return; }
            const auto to = want == "home" ? home : game;
            if (to.empty() || (!std::filesystem::equivalent(now, game, ec) && (home.empty() || !std::filesystem::equivalent(now, home, ec)))) { say(screens->translated("This QWNext was told where its config is, so it stays there.")); return; }
            if (std::filesystem::equivalent(now, to, ec)) return;
            bool good = copyConfigs(now, to);
            if (good && want == "home") good = static_cast<bool>(std::ofstream(mark) << "The configs of this QWNext are in the folder of the user (cfg_folder home).\n" << std::flush);
            if (good && want == "game") std::filesystem::remove(mark, ec), good = !std::filesystem::exists(mark, ec);
            if (!good) { say(screens->translated("The configs could not be copied, so they stay where they were.")); return; }
            settingsPath = utf8(to / "qwnext.cfg");
            fragsPath = utf8(to / "arsenal.txt");
            historyFile = to / "console_history.txt";
            cfgPlace();
            say(screens->translated("Your configs are now in") + " " + utf8(to));
            return;
        }
        if (c == "cvarlist") {  // cvarlist [TEXT]: the script variables, with that in the name
            auto vars = qw::scriptDefaults();
            for (const auto& [n, v] : settings.vars) vars[n] = v;
            for (const auto& [n, v] : vars) if (n.find(qw::lowerName(rest())) != std::string::npos) console.print(n + " \"" + v + "\"");
            return;
        }
        if (c == "vid_restart" || c == "s_restart") { console.print(c + ": not needed, every option here takes effect at once"); return; }
        if (c == "menu_main" || c == "menu_slist" || c == "menu_demos" || c == "menu_jump" || c == "menu_options") {
            menu.open = true;
            screens->setPage(c == "menu_main" ? "home" : c == "menu_slist" ? "servers" : c == "menu_demos" ? "demos" : c == "menu_jump" ? "jump" : "settings");
            return;
        }
        if (c == "menu_quit") { runCommand({"quit"}); return; }
        if (c == "autotrack") {
            autoTrack = w.size() > 1 ? w[1] != "0" : !autoTrack;
            autoViews = 0;
            if (autoTrack) director.reset(), flying = false;
            console.print(autoTrack ? "automatic camera on" : "automatic camera off");
            return;
        }
        if (c == "viewer_auto") {  // unezQuake's: autotrack, which also chooses how many views there are
            const bool on = w.size() > 1 ? w[1] != "0" : !(autoTrack && autoViews);
            runCommand({"autotrack", on ? "1" : "0"});
            autoViews = on;
            return;
        }
        if (c == "viewer_split") {  // unezQuake's: four of a team, two of each, or one view; 2: the best of each side
            const std::string how = w.size() > 1 ? w[1] : "";
            if (how != "a" && how != "b" && how != "mix" && how != "2" && how != "off") { console.print("viewer_split a, b, mix, 2 or off: whose views share the screen (demos .mvd and QTV)"); return; }
            if (how != "off" && !(watching() && parser() && parser()->mvd)) { console.print("viewer_split: only in .mvd demos and QTV, where everyone is known"); return; }
            autoTrack = false;
            autoViews = 0;
            splitKind = how;
            if (how == "off") { runCommand({"set", "cl_multiview", "0"}); return; }
            flying = false;
            std::vector<std::vector<qw::Watched>> sides;
            for (const auto& [name, players] : castTeams()) sides.push_back(players);
            std::vector<int> slots;
            const size_t most = how == "2" ? 2 : 4;
            if (sides.size() < 2) {  // no teams: the most frags
                if (sides.empty()) return;
                std::stable_sort(sides[0].begin(), sides[0].end(), [](const auto& x, const auto& y) { return x.frags > y.frags; });
                for (const qw::Watched& p : sides[0]) slots.push_back(p.slot);
            } else if (how == "a" || how == "b") for (const qw::Watched& p : sides[how == "b"]) slots.push_back(p.slot);
            else for (size_t k = 0; k < std::max(sides[0].size(), sides[1].size()); k++)
                for (size_t side = 0; side < 2; side++)
                    if (k < sides[side].size()) slots.push_back(sides[side][k].slot);
            if (slots.size() > most) slots.resize(most);
            if (slots.empty()) return;
            track = slots[0];
            split.assign(slots.begin() + 1, slots.end());
            runCommand({"set", "cl_multiview", slots.size() > 2 ? "4" : slots.size() == 2 ? "2" : "0"});
            return;
        }
        if (c == "viewer_hud") {  // unezQuake's: one piece of the screen for viewers, on or off
            static const std::vector<std::string> kPieces = {"score", "clock", "feed", "team", "stats", "weapons", "ammo", "powerup", "pov", "map"};
            const std::string piece = w.size() > 1 ? w[1] : "";
            if (piece == "heat") { runCommand({"set", "viewer_heat", (w.size() > 2 ? w[2] != "0" : !cvarInt("viewer_heat")) ? "1" : "0"}); return; }
            std::set<std::string> off;
            for (auto [in, one] = std::pair{std::istringstream(cvar("viewer_hud_off").value_or("")), std::string()}; in >> one;) off.insert(one);
            if (piece == "all") off.clear();
            else if (piece == "none") off.insert(kPieces.begin(), kPieces.end());
            else if (std::find(kPieces.begin(), kPieces.end(), piece) == kPieces.end()) {
                console.print("viewer_hud PIECE [0|1]: score clock feed team stats weapons ammo powerup pov map heat, all or none");
                return;
            } else if (w.size() > 2 ? w[2] != "0" : off.contains(piece)) off.erase(piece);
            else off.insert(piece);
            std::string list;
            for (const std::string& p : off) list += (list.empty() ? "" : " ") + p;
            runCommand({"set", "viewer_hud_off", list});
            return;
        }
        if (c == "viewer_map" && w.size() == 2 && (w[1] == "left" || w[1] == "right" || w[1] == "up" || w[1] == "down" || w[1] == "reset")) {  // unezQuake's: turns the model
            if (w[1] == "reset") mapTurn = mapLean = 0;
            else if (w[1] == "left" || w[1] == "right") mapTurn = (mapTurn + (w[1] == "left" ? 15 : 345)) % 360;
            else mapLean = std::clamp(mapLean + (w[1] == "up" ? 8 : -8), -32, 32);
            return;
        }
        if (c == "demo_hub") {  // the Demos page: the latest demos of hub.quakeworld.nu, or our own
            hubShown = w.size() < 2 ? !hubShown : w[1] == "on" || w[1] == "1";
            demosListed = false;
            menu.status.clear();
            return;
        }
        if (c == "demo_pack" || c == "demo_unpack") {  // the .mvd demos of the folder of the demos into .mvdz, and back
            const bool back = c == "demo_unpack";
            if (packer.busy()) { menu.status = "Still working on the demos."; console.print(c + ": still at work, " + std::to_string(packer.done()) + " done"); return; }
            std::vector<std::string> files;
            std::error_code ec;
            const std::string want = w.size() > 1 && w[1] != "all" ? w[1] : "";
            for (std::filesystem::recursive_directory_iterator it(qw::utf8Path(basedir + "/" + gameFolder("demo_dir", "qwnext/demos")), ec), end; !ec && it != end; it.increment(ec)) {
                std::error_code fec;
                const std::string path = utf8(it->path()), name = utf8(it->path().filename());
                if (!it->is_regular_file(fec) || it->path().extension() != (back ? ".mvdz" : ".mvd")) continue;
                if (!want.empty() && name != want && utf8(it->path().stem()) != want) continue;
                if (!demoFile.empty() && demo && std::filesystem::equivalent(it->path(), qw::utf8Path(demoFile), fec)) continue;  // playing
                files.push_back(path);
            }
            if (files.empty()) { menu.status = back ? "No packed demo here." : "No .mvd demo to make smaller."; console.print(c + " [NAME|all]: nothing to do in the folder of the demos"); return; }
            menu.status = "Working on the demos: " + std::to_string(files.size());
            packer.start(std::move(files), back);
            return;
        }
        if (c == "demo_capture") {  // ezQuake's: start [SECONDS] [NAME] | stop
            if (w.size() == 2 && w[1] == "stop") { console.print(film ? stopFilm() : "demo_capture: not capturing"); return; }
            const bool timed = w.size() > 2;
            const double length = timed ? qw::numberOf(w[2].c_str()) : 0;
            const std::string name = w.size() > 3 ? w[3] : "";
            if (w.size() < 2 || w.size() > 4 || w[1] != "start" || (timed && !(length > 0)) || name.find_first_of("/\\:*?\"<>|") != std::string::npos) {
                console.print("demo_capture start [SECONDS] [NAME] | stop: a video of the demo, demo_capture_fps frames a second, into demo_capture_dir");
                return;
            }
            if (film || !demo || timedemo || demo->arriving()) { console.print(film ? "demo_capture: already capturing" : "demo_capture: open a demo first"); return; }
            const std::string dir = basedir + "/" + gameFolder("demo_capture_dir", "qwnext/capture"), stem = name.empty() ? qw::utf8Path(demoFile).stem().string() : name.ends_with(".avi") ? name.substr(0, name.size() - 4) : name;
            std::error_code ec;
            std::filesystem::create_directories(qw::utf8Path(dir), ec);
            filmPath = dir + "/" + stem + ".avi";
            for (int n = 1; std::filesystem::exists(qw::utf8Path(filmPath), ec); n++) filmPath = dir + "/" + stem + "-" + std::to_string(n) + ".avi";  // never over another
            int wide = 0, high = 0;
            SDL_GetWindowSizeInPixels(win, &wide, &high);
            film = std::make_unique<qw::VideoFile>(filmPath, static_cast<uint32_t>(wide), static_cast<uint32_t>(high), static_cast<uint32_t>(std::clamp(cvarInt("demo_capture_fps"), 10, 480)), 44100u, std::clamp(cvarInt("demo_capture_quality"), 30, 100));
            filmFor = length;
            if (unattended) std::printf("capture from %.3f%s\n", demo->time(), demo->paused() ? " PAUSED" : ""), std::fflush(stdout);
            if (audio) SDL_PauseAudioStreamDevice(audio);
            viewerShown = false;
            console.print("capturing to " + filmPath + " (Esc stops)");
            menu.open = console.open = false;
            return;
        }
        if (c == "viewer_pause") { if (demo) runCommand({"pause"}); return; }
        if (c == "demo_viewer_next" || c == "demo_viewer_prev") { runCommand({c == "demo_viewer_next" ? "demo_next" : "demo_prev"}); return; }
        if (c == "pause") {
            if (demo) demo->setPaused(!demo->paused());
            else if (session) session->forward("pause");
            return;
        }
        if (c == "+fire" || c == "-fire" || c == "+fire_ar" || c == "-fire_ar") {  // +fire W1 W2...: the best of these, and attack
            // ponytail: +fire_ar (two fire keys held at once) is the same as +fire
            if (c[0] == '+' && !qw::readWeapons(w, stats(), weaponOrder)) { console.print("usage: +fire WEAPON [WEAPON...]"); return; }
            if (c[0] == '+') play.impulse = static_cast<uint8_t>(pickWeapon());
            play.attack = c[0] == '+';
            if (play.attack) play.tapped |= 1;
            else if (weaponMode("cl_weaponhide", 2)) play.after = static_cast<uint8_t>(cvarInt("cl_weaponhide_axe") ? 1 : qw::bestWeapon({2}, stats(), 1));
            return;
        }
        if (bool* b = held(c)) {
            if (b == &play.jump) {  // cl_smartjump: up while swimming
                if (c[0] == '-') play.swimUp = false;
                else if (cvarInt("cl_smartjump") && stats()[0] > 0 && own.waterlevel() >= 2) { play.swimUp = true; return; }
            }
            if (b == &play.attack && c[0] == '+' && cvarInt("cl_weaponpreselect")) play.impulse = static_cast<uint8_t>(pickWeapon());
            if (b == &play.attack && c[0] == '-' && play.attack && weaponMode("cl_weaponhide", 2))  // the shot first, then the weapon away
                play.after = static_cast<uint8_t>(cvarInt("cl_weaponhide_axe") ? 1 : qw::bestWeapon({2}, stats(), 1));
            if (c[0] == '+' && !*b && (b == &play.moveleft || b == &play.moveright)) play.rightLast = b == &play.moveright;
            *b = c[0] == '+';
            if (*b) play.tapped |= b == &play.attack ? 1 : b == &play.jump ? 2 : 0;
            return;
        }
        if (c == "impulse") {
            int n = 0;
            if (w.size() == 2 && parseIntIn(w[1], 1, 255, n)) play.impulse = static_cast<uint8_t>(n);
            else if (w.size() > 2 && qw::readWeapons(w, stats(), weaponOrder)) play.impulse = static_cast<uint8_t>(pickWeapon());
            else console.print("impulse: use a number from 1 to 255");
            return;
        }
        if (c == "weapon") {
            if (!qw::readWeapons(w, stats(), weaponOrder)) { console.print("usage: weapon WEAPON [WEAPON...] (1 to 8; 10 next, 12 previous)"); return; }
            const int mode = weaponMode("cl_weaponpreselect", 3), best = pickWeapon();
            if (!mode || (mode == 2 && play.attack)) play.impulse = static_cast<uint8_t>(best);
            return;
        }
        // Scripts. A name that is a setting goes through its own command, which checks the value.
        auto valueOf = [&](const std::string& n) -> std::optional<std::string> {
            if (auto v = cvar(n)) return v;
            const auto all = settings.cvars();
            const auto it = all.find(n);
            return it == all.end() ? std::nullopt : std::optional(it->second);
        };
        auto setVar = [&](const std::string& n, const std::string& v) {
            if (!qw::Settings::scriptName(n) || v.find_first_of("\"\r\n") != std::string::npos || v.size() > 1024) { console.print(c + ": invalid name or value"); return; }
            if (n == "rate" && !qw::validRate(v)) { console.print("rate: 500-300000"); return; }
            if (n == "cl_idrive") { runCommand({"set", "cl_socd", v}); return; }  // its older name
            if (n == "cl_socd") {  // a help to strafe: as in ezQuake the others are told, and it stays as it is during a match
                if (v != "0" && v != "1" && v != "2" && v != "3") { console.print("cl_socd: 0 to 3"); return; }
                if (playing() && v != cvar(n).value_or("0")) {
                    const auto st = parser()->serverinfo.find("status");
                    const std::string status = st == parser()->serverinfo.end() ? "" : qw::lowerName(st->second);
                    if (status != "standby") { console.print("cl_socd: not during the match"); return; }
                    runCommand({"say", "side", "step", "aid", "(strafescript):", v == "0" ? "off" : "on"});
                }
            }
            if (n == "cl_delay_packet" || n == "cl_delay_packet_target") {  // two players with the same ping: said aloud, and never during a match
                const bool to = n == "cl_delay_packet_target";
                const int ms = std::atoi(v.c_str());
                if (v.empty() || v.find_first_not_of("0123456789") != std::string::npos || v.size() > 3 || ms > (to ? 155 : 150)) { console.print(n + ": 0 to " + (to ? "155" : "150")); return; }
                if (playing() && v != cvar(n).value_or("0")) {
                    const auto st = parser()->serverinfo.find("status");
                    if (st == parser()->serverinfo.end() || qw::lowerName(st->second) != "standby") { console.print(n + ": not during the match"); return; }
                    runCommand({"say", "delay", "packet:", !ms ? "off" : (to ? "target ping " : "adding ") + v + " ms"});
                }
            }
            if (!cvar(n) && settings.cvars().contains(n)) { runCommand({n, v}); return; }
            if (settings.vars.size() >= 4096 && !settings.vars.contains(n)) { console.print("set: too many variables"); return; }
            if (const auto d = qw::scriptDefaults().find(n); d != qw::scriptDefaults().end() && d->second == v) settings.vars.erase(n);  // the default needs no line in the file
            else settings.vars[n] = v;
            if (n == "rate" && session) session->forward("setinfo rate " + v);
            if (n == "r_fullbrightskins" && playing()) {  // the others are told, as in ezQuake
                const int part = static_cast<int>(fullSkins() * 100);
                runCommand(part > 0 ? std::vector<std::string>{"say", "all", "skins", std::to_string(part) + "%", "fullbright"} : std::vector<std::string>{"say", "not", "using", "fullbright", "skins"});
            }
            scriptsChanged = hudStale = true;
        };
        if (c == "userinfo") {
            auto info = settings.info;
            info["name"] = settings.sendName();
            info["team"] = settings.team;
            info["skin"] = settings.skin;
            info["rate"] = *cvar("rate");
            info["spectator"] = (session ? session->parser().spectator : settings.spectator) ? "1" : "0";
            info["topcolor"] = std::to_string(settings.topColor);
            info["bottomcolor"] = std::to_string(settings.bottomColor);
            if (!info.contains("ti")) info["ti"] = "1";
            if (!info.contains("msg")) info["msg"] = "1";
            for (const auto& [k, v] : info) if (qw::lowerName(k) != "password") console.print(k + " " + v);
            return;
        }
        if (c == "place") {
            if (w.size() != 3 || !qw::validPlace(w[1], w[2], cvar)) console.print("usage: place ELEMENT AREA");
            else setVar("hud_" + qw::lowerName(w[1]) + "_place", qw::lowerName(w[2]));
            return;
        }
        if (c == "find" || c == "find_and_follow") {  // where somebody plays or watches; the answer may need the server list first
            sought = {qw::lowerName(rest()), c != "find", true};
            if (sought.name.empty()) { sought = {}; console.print("usage: " + c + " NAME"); return; }
            if (!browsed && !browser.busy()) { browser.refresh(qw::kDefaultMasters, settings.favourites); browsed = true; }
            if (browser.busy()) console.print(c + ": asking the servers...");
            return;
        }
        if (c == "cam_pos" || c == "cam_angles") {
            float* const now = c == "cam_pos" ? cam.origin : cam.angles;
            std::istringstream given(rest());
            const std::vector<std::string> to{std::istream_iterator<std::string>(given), {}};
            if (to.empty()) { console.print("\"" + qw::numberText(now[0]) + " " + qw::numberText(now[1]) + " " + qw::numberText(now[2]) + "\""); return; }
            float v[3];
            bool good = to.size() == 3;
            for (size_t k = 0; good && k < 3; k++) {
                char* end = nullptr;
                v[k] = std::strtof(to[k].c_str(), &end);
                good = !*end && std::fabs(v[k]) <= 65536;
            }
            if (!good) { console.print("usage: " + c + " or " + c + " X Y Z"); return; }
            if (!watching()) { console.print(c + ": only while watching"); return; }
            autoTrack = false;
            flying = true;
            for (int k = 0; k < 3; k++) { now[k] = v[k]; if (c == "cam_angles") play.angles[k] = v[k]; flySpeed[k] = 0; }
            return;
        }
        if (c == "eval" || (c == "set_eval" && w.size() >= 3 && qw::Settings::scriptName(w[1]))) {
            std::string text;
            for (size_t k = c == "eval" ? 1 : 2; k < w.size(); k++) text += w[k] + " ";
            const auto v = qw::evaluate(text, valueOf);
            if (!v) console.print(c + ": not understood: " + text);
            else if (c == "eval") console.print(*v);
            else setVar(qw::lowerName(w[1]), *v);
            return;
        }
        if (c == "art_download") {
            if (w.size() == 1) {
                artDialog = true;
                menu.open = true;
                console.open = false;
                return;
            }
            if (!artDialog || !menu.open || hasSource()) return;
            if (w[1] == "later") {
                artDialog = false;
                if (!artReady && !artWanted && artDownload.poll() == ArtState::Idle)
                    std::ofstream(artChoice) << "later\n";
            } else if (w[1] == "pause") {
                artWanted = false;
                artDownload.pause();
                std::ofstream(artChoice) << "pause\n";
            } else if (w[1] == "start" && !artReady) {
                artWanted = true;
                std::ofstream(artChoice) << "download\n";
                artDownload.start(repairing);
            }
            return;
        }
        if (c == "repair") {  // reads the art again, gets what is missing or damaged, then puts the files of this version back
            if (hasSource()) { console.print("repair: leave the game first (disconnect)"); return; }
            if (artDownload.poll() == ArtState::Downloading) { runCommand({"art_download"}); return; }
            if (artDownload.some()) {
                repairing = artWanted = true, artReady = false;
                std::ofstream(artChoice) << "download\n";
                runCommand({"art_download"});
                artDownload.start(true);
            } else runCommand({"update", "again"});
            return;
        }
        if (c == "update") {  // looks now, and installs what it finds; "update later": not now; "update again": our own version too
            if (w.size() > 1 && w[1] == "again" && updater) updater->again();
            if (w.size() > 1 && w[1] == "later") { updateHidden = true; return; }
            if (selftest > 0 && w.size() > 2 && w[1] == "show") { screens->setUpdate(w[2], "9.9.9", "What is new in it, in one line that is long enough to need a second one", w.size() > 3 ? std::atoi(w[3].c_str()) : -1); return; }
            updateAsked = true, updateHidden = false;
            const auto state = updater ? updater->poll() : qw::Updater::State::Idle;
            if (!updater) console.print("update: this copy was not installed from a package (qwnext/ui beside the program), so it is updated from its source");
            else if (hasSource()) console.print("update: leave the game first (disconnect)"), updateAsked = false;
            else if (state == qw::Updater::State::Found) updater->fetch();
            else if (state == qw::Updater::State::Ready) updateNow = true;
            else updater->check();
            return;
        }
        if (c == "texturepack") {  // texturepack NAME|off|default [MAP|all]
            std::string map = w.size() > 2 ? qw::lowerName(w[2]) : hasSource() && parser()->models.size() > 1 ? qw::lowerName(std::filesystem::path(parser()->models[1]).stem().string()) : "";
            if (w.size() > 1 && w[1] == "refresh") { packs = qw::texturePacks(*vfs); screens->setTexturePacks(packs); }
            else if (w.size() > 1 && !map.empty()) {
                const std::string name = qw::lowerName(w[1]);
                const auto has = [&](const qw::TexturePack& p) { return p.name == name && (map == "all" || p.map == map || p.map == "all"); };  // for every map: each one's own folder of that name
                if (name != "off" && name != "default" && std::none_of(packs.begin(), packs.end(), has)) console.print("texturepack: there is no textures/packs/" + map + "/" + name);
                else setVar("r_texturepack_" + map, name == "default" ? "" : name);
            } else {
                console.print("usage: texturepack NAME|off|default [MAP|all]   (texturepack refresh looks for new ones)");
                console.print("A pack is a folder of pictures named as the textures: qwnext/textures/packs/MAP/NAME, or packs/all/NAME for every map.");
                for (const qw::TexturePack& p : packs) console.print("  " + p.map + ": " + p.name);
            }
            return;
        }
        if (c == "loadsky") {  // loadsky [NAME|none]
            if (w.size() == 2) runText("r_skyname " + std::string(w[1] == "none" ? "off" : w[1]));
            else {
                std::string names;
                for (const std::string& n : qw::skyNames(*vfs)) names += " " + n;
                console.print("usage: loadsky NAME|none   there are:" + (names.empty() ? " none" : names));
            }
            return;
        }
        if (c == "clipboard") { SDL_SetClipboardText(rest().c_str()); return; }
        if (c == "cmdlist_re" || c == "cvarlist_re" || c == "unalias_re" || c == "unset_re" || c == "cvar_reset_re") {
            auto names = c == "unalias_re" ? settings.aliases : c == "unset_re" ? settings.vars : qw::scriptDefaults();
            if (c == "cvarlist_re") for (const auto& [n, v] : settings.vars) names[n] = v;
            if (c == "cmdlist_re") { names.clear(); for (const std::string& n : kCommands) names[n]; }
            const auto matches = qw::matchingNames(w.size() == 2 ? w[1] : "", names);
            if (!matches) { console.print("usage: " + c + " PATTERN"); return; }
            for (const auto& n : *matches) {
                if (c == "cmdlist_re") console.print(n);
                else if (c == "cvarlist_re") console.print(n + " \"" + names.at(n) + "\"");
                else runCommand({c.substr(0, c.size() - 3), n});
            }
            return;
        }
        if (c == "sizeup" || c == "sizedown") {
            setVar("scr_viewsize", qw::numberText(std::clamp(cvarFloat("scr_viewsize") + (c == "sizeup" ? 10.0f : -10.0f), 30.0f, 120.0f)));
            return;
        }
        if (c == "dns") {
            const auto a = w.size() == 2 ? qw::Addr::resolve(w[1].find(':') == std::string::npos ? w[1] + ":27500" : w[1]) : std::nullopt;
            console.print(a ? w[1] + ": " + a->str() : w.size() == 2 ? "dns: " + w[1] + " was not found" : "usage: dns NAME");
            return;
        }
        if (c == "toggle_re") {
            auto vars = qw::scriptDefaults();
            for (const auto& [n, v] : settings.vars) vars[n] = v;
            const auto matches = qw::matchingNames(w.size() == 2 ? w[1] : "", vars);
            if (!matches) console.print("usage: toggle_re PATTERN");
            else for (const auto& n : *matches) setVar(n, qw::numberOf(vars.at(n).c_str()) != 0 ? "0" : "1");
            return;
        }
        if (c == "demo_setspeed") {
            if (const auto speed = qw::demoMultiplier(w.size() == 2 ? w[1] : "")) runCommand({"cl_demospeed", qw::numberText(*speed)});
            else console.print("demo_setspeed: 10-1600%");
            return;
        }
        if (c == "wait") { waiting = true; return; }
        if (c == "echo") { 
            const std::string text = rest();  // UTF-8 text is not Quake's characters
            const bool utf8Text = std::any_of(text.begin(), text.end(), [](char ch) { return static_cast<unsigned char>(ch) >= 0x80; });
            const std::string shown = utf8Text ? text : qw::qwReadable(qw::funChars(text, false));
            console.print(cvarInt("scr_coloredtext") ? shown : qw::plainText(shown));
            return; }
        if (c == "if") {
            const auto then = qw::ifCommand(w);
            if (!then) console.print("usage: if A OPERATOR B then COMMAND [else COMMAND] (= != > < >= <= isin !isin =~ !~)");
            else queueText(*then, true);
            return;
        }
        if (c == "if_exists" && w.size() >= 4) {
            const std::string n = qw::lowerName(w[2]);
            const bool yes = w[1] == "alias" ? temporary.contains(n) || settings.aliases.contains(n) || aliases.contains(n) : w[1] == "cvar" && valueOf(n);
            if (yes) queueText(w[3], true);
            else if (w.size() > 4) queueText(w[4], true);
            return;
        }
        if (c == "set" || c == "seta" || c == "set_tp") {
            if (w.size() < 2) for (const auto& [n, v] : settings.vars) console.print(n + " \"" + v + "\"");
            else if (w.size() == 2) console.print(w[1] + " \"" + valueOf(qw::lowerName(w[1])).value_or("") + "\"");
            else { std::string v; for (size_t i = 2; i < w.size(); ++i) v += (i > 2 ? " " : "") + w[i]; setVar(qw::lowerName(w[1]), v); }
            return;
        }
        if (c == "set_ex" || c == "set_ex2") {  // set, with the $names and %h of the messages worked out; set_ex: and $x8d
            if (w.size() != 3) { console.print("usage: " + c + " NAME VALUE"); return; }
            const std::string v = team.letters(w[2]);
            setVar(qw::lowerName(w[1]), c == "set_ex" ? qw::funChars(v, false) : v);
            return;
        }
        if (c == "set_alias_str" || c == "set_bind_str") {  // the text of an alias or of a key, into a variable
            if (w.size() != 3) { console.print("usage: " + c + (c == "set_bind_str" ? " NAME KEY" : " NAME ALIAS")); return; }
            std::string k = c == "set_bind_str" ? w[2] : qw::lowerName(w[2]);
            if (c == "set_bind_str" && !qw::Settings::keyName(k)) { console.print(c + ": unknown key: " + w[2]); return; }
            const auto& list = c == "set_bind_str" ? settings.binds : temporary.contains(k) ? temporary : settings.aliases;
            const auto it = list.find(k);
            if (it == list.end() && c == "set_alias_str") console.print(c + ": there is no " + w[2]);
            else setVar(qw::lowerName(w[1]), it == list.end() ? "" : it->second);
            return;
        }
        if (c == "aliasedit" || c == "bindedit" || c == "cvaredit") {  // the console with the line typed, ready to change
            if (w.size() != 2) { console.print("usage: " + c + (c[0] == 'a' ? " ALIAS" : c[0] == 'b' ? " KEY" : " NAME")); return; }
            std::string k = c[0] == 'b' ? w[1] : qw::lowerName(w[1]), now;
            if (c[0] == 'b' && !qw::Settings::keyName(k)) { console.print(c + ": unknown key: " + w[1]); return; }
            if (c[0] == 'c') now = valueOf(k).value_or("");
            else if (const auto& list = c[0] == 'a' ? settings.aliases : settings.binds; list.contains(k)) now = list.at(k);
            console.open = true;
            console.write((c[0] == 'a' ? "alias " : c[0] == 'b' ? "bind " : "set ") + k + " \"" + now + "\"");
            return;
        }
        if (c == "togglehud" || c == "move") {  // an element of the HUD by its name; togglehud: or any variable
            const std::string n = w.size() > 1 ? qw::lowerName(w[1]) : "", h = "hud_" + n;
            const bool element = !n.empty() && valueOf(h + "_show").has_value();
            if (c == "togglehud") {
                if (w.size() != 2 || (!element && !valueOf(n))) console.print(w.size() == 2 ? "togglehud: there is no " + w[1] : "usage: togglehud ELEMENT");
                else setVar(element ? h + "_show" : n, qw::numberOf(valueOf(element ? h + "_show" : n)->c_str()) != 0 ? "0" : "1");
            } else if (!element || (w.size() != 2 && w.size() != 4)) console.print(n.empty() || element ? "usage: move ELEMENT [X Y]" : "move: there is no " + w[1]);
            else if (w.size() == 2) console.print(n + " " + valueOf(h + "_pos_x").value_or("0") + " " + valueOf(h + "_pos_y").value_or("0"));
            else setVar(h + "_pos_x", qw::numberText(qw::numberOf(w[2].c_str()))), setVar(h + "_pos_y", qw::numberText(qw::numberOf(w[3].c_str())));
            return;
        }
        if (c == "hud_fps_min_reset") { ezSeen.minFps = 0; return; }
        if (c == "describe") {
            if (w.size() != 2) { console.print("usage: describe NAME"); return; }
            const std::string n = qw::lowerName(w[1]), about = screens->hint(n);
            const auto value = valueOf(n);
            const auto usual = qw::scriptDefaults().find(n);
            const bool command = std::find(kCommands.begin(), kCommands.end(), n) != kCommands.end();
            if (value) console.print(n + " \"" + *value + "\"" + (usual != qw::scriptDefaults().end() ? ", default \"" + usual->second + "\"" : ""));
            else if (settings.aliases.contains(n)) console.print(n + ": your alias, \"" + settings.aliases.at(n) + "\"");
            else if (command) console.print(n + ": a command");
            else console.print("describe: there is no " + w[1]);
            if (!about.empty()) console.print(about);
            return;
        }
        if (c == "demo_jump_status") {  // on to the next time the watched player is so
            std::string wrong;
            const auto search = qw::StatusSearch::parse(w, wrong);
            if (!search) {
                console.print(w.size() < 2 ? "usage: demo_jump_status CONDITION... (rl ya quad: held; +rl: in hand; h<1 a>100 r=0; !X: not; A or B)" : "demo_jump_status: not understood: " + wrong);
                return;
            }
            const int who = scene.tracked;
            if (!demo || (demo->parser().mvd && who < 0)) { console.print("demo_jump_status: during a demo, watching a player"); return; }
            const auto now = [&] { const qw::SvcParser& ps = demo->parser(); return search->holds(ps.mvd ? ps.playerStats[static_cast<size_t>(who)] : ps.stats); };
            const double from = demo->time();
            const bool paused = demo->paused();
            demo->setPaused(false);
            bool other = !now(), found = false;  // being so already does not count
            while (!found && !demo->finished() && demo->advance(0.05)) {
                const bool is = now();
                found = is && other;
                other |= !is;
            }
            demo->setPaused(paused);
            runCommand({"demo_jump", found ? "+0" : qw::numberText(from)});  // +0: forget the sounds and effects on the way
            console.print(found ? "" : "demo_jump_status: not until the end");
            return;
        }
        if (c == "unset" && w.size() == 2 && qw::lowerName(w[1]) == "rate") { setVar("rate", qw::scriptDefaults().at("rate")); return; }
        if (c == "unset") { if (w.size() == 2) scriptsChanged |= settings.vars.erase(qw::lowerName(w[1])) > 0, hudStale = true; return; }
        if ((c == "set_calc" && w.size() >= 3) || (c == "inc" && (w.size() == 2 || w.size() == 3)) || (c == "toggle" && w.size() == 2)) {
            const std::string n = qw::lowerName(w[1]);
            std::vector<std::string> sum(w.begin() + 2, w.end());
            if (c != "set_calc") {
                const std::string now = valueOf(n).value_or("0");
                sum = c == "inc" ? std::vector<std::string>{now, "+", w.size() == 3 ? w[2] : "1"} : std::vector<std::string>{qw::numberOf(now.c_str()) != 0 ? "0" : "1"};
            }
            if (const auto v = qw::calculate(sum, valueOf)) setVar(n, *v);
            else console.print(c + ": invalid sum");
            return;
        }
        if (c == "ignorelist") {
            for (const std::string& n : chatFilter.players) console.print("player  " + n);
            for (const std::string& n : chatFilter.teams) console.print("team  " + n);
            if (chatFilter.players.empty() && chatFilter.teams.empty()) console.print("nobody is ignored");
            return;
        }
        if (c == "ignore_id" || c == "unignore_id") { runCommand({c == "ignore_id" ? "ignore" : "unignore", rest()}); return; }  // ours take both
        if (c == "unignoreall" || c == "unignoreall_team") { runCommand({c == "unignoreall" ? "unignore" : "unignore_team", "all"}); return; }
        if (c == "ignore" || c == "unignore" || c == "ignore_team" || c == "unignore_team") {  // by name, or a player's userid; "unignore all"
            const bool team = c.ends_with("_team"), off = c[0] == 'u';
            std::string who = rest();
            if (who.empty()) { console.print("usage: " + c + (team ? " TEAM" : " PLAYER") + (off ? " | all" : "")); return; }
            auto& set = team ? chatFilter.teams : chatFilter.players;
            if (off && who == "all") { set.clear(); console.print("nobody is ignored"); return; }
            if (!team && parser() && !set.contains(who))
                for (const auto& p : parser()->players)
                    if (!p.userinfo.empty() && std::to_string(p.userid) == who) { who = qw::qwReadable(qw::infoStr(p.userinfo, "name")); break; }
            if (off) console.print(set.erase(who) ? who + " is heard again" : who + " was not ignored");
            else if (set.size() < 64) set.insert(who), console.print(who + " is ignored");
            return;
        }
        if (c == "msg_trigger") {
            if (w.size() > 2) { if (settings.setTrigger(w)) scriptsChanged = true; else console.print("usage: msg_trigger ALIAS \"TEXT\" [-l LEVEL 0-3]"); return; }
            for (const qw::MsgTrigger& t : settings.triggers)
                if (w.size() == 1 || t.alias == w[1]) console.print(t.alias + " : \"" + t.text + "\" level " + std::to_string(t.level));
            return;
        }
        if (c == "unaliasall") { temporary.clear(); settings.aliases.clear(); scriptsChanged = true; return; }
        if (c == "aliaslist" || c == "bindlist" || c == "cmdlist") {
            if (c == "aliaslist") for (const auto& [k, v] : settings.aliases) console.print(k + " : " + v);
            else if (c == "bindlist") for (const auto& [k, v] : settings.binds) console.print(k + " \"" + v + "\"");
            else for (const std::string& k : kCommands) console.print(k);
            return;
        }
        if (c == "cvar_reset") {
            const std::string n = w.size() == 2 ? qw::lowerName(w[1]) : "";
            if (const auto it = qw::scriptDefaults().find(n); it != qw::scriptDefaults().end()) setVar(n, it->second);
            else console.print(n.empty() ? "usage: cvar_reset NAME" : "cvar_reset: " + n + " has no default");
            return;
        }
        if (c == "cvar_in" || c == "cvar_out" || c == "alias_in" || c == "alias_out") {
            const bool in = c.ends_with("_in"), alias = c[0] == 'a';
            const int options = w.size() == 4 ? std::atoi(w[3].c_str()) : 0;
            if (w.size() < 3 || w.size() > 4 || !qw::Settings::scriptName(w[1])) { console.print("usage: " + c + (alias ? " ALIAS" : " CVAR") + " CVAR [OPTIONS]"); return; }
            const std::string n = qw::lowerName(w[1]);
            const auto a = settings.aliases.find(n);
            std::optional<std::string> text = !alias ? valueOf(n) : a != settings.aliases.end() ? std::optional(a->second) : std::nullopt;
            if (!text && in && options & 8) text = "";
            const auto piece = valueOf(qw::lowerName(w[2]));
            if (!text || !piece) { console.print(c + ": unknown " + (!text ? w[1] : w[2])); return; }
            const auto now = qw::spliced(*text, *piece, options, in);
            if (!now) { if (in ? options & 4 : !(options & 2)) console.print(c + (in ? ": already there" : ": not found")); }
            else if (!alias) setVar(n, *now);
            else if (now->size() < 1024) settings.aliases[n] = *now, scriptsChanged = true;
            return;
        }
        if (c == "rotate") {  // turns the view, where scripts and the server (fpd) allow it
            if (w.size() != 2) console.print("usage: rotate DEGREES");
            else if (const float by = static_cast<float>(qw::numberOf(w[1].c_str())); std::isfinite(by) && !yawLimited()) play.angles[1] = std::fmod(play.angles[1] + by, 360.0f);
            return;
        }
        if (c == "togglespec") {
            if (session) runCommand({session->parser().spectator ? "join" : "observe"});
            return;
        }
        if (c == "calc_fov") {
            const double old = w.size() == 2 ? qw::numberOf(w[1].c_str()) : 0;
            char b[48];
            std::snprintf(b, sizeof b, "use fov %.0f", std::atan(std::tan(old / 2 * 3.14159265358979 / 180) / 1.2) * 360 / 3.14159265358979);
            console.print(old > 0 && old < 180 ? b : "usage: calc_fov OLD_FOV");
            return;
        }
        if (c == "macrolist") {  // macrolist [TEXT]: what a $name says now
            std::vector<std::string> names = qw::Teamplay::macroNames();
            for (const char* own : {"weaponnum", "mapname", "gamedir", "serverip", "ping", "latency"}) names.push_back(own);
            std::sort(names.begin(), names.end());
            for (const std::string& n : names)
                if (w.size() < 2 || n.find(qw::lowerName(w[1])) != std::string::npos) console.print("$" + n + "  " + (parser() ? macro(n).value_or("") : ""));
            return;
        }
        if (c == "demo_next" || c == "demo_prev" || c == "demo_playlist_next" || c == "demo_playlist_prev") {  // the other demos of the folder
            if (!demo) { console.print(c + ": during a demo"); return; }
            const std::string to = demoBeside(demoFile, c.ends_with("next") ? 1 : -1);
            if (to.empty()) { console.print(c + ": no other demo in the folder"); return; }
            if (openSource(to)) console.print("demo: " + utf8(qw::utf8Path(to).filename()));
            return;
        }
        if (c == "showskins") {
            const qw::SvcParser* ps = parser();
            if (!ps) { console.print("showskins: during a game or a demo"); return; }
            for (const qw::PlayerInfo& p : ps->players)
                if (!p.userinfo.empty() && qw::infoStr(p.userinfo, "*spectator") != "1") {
                    const std::string skin = qw::infoStr(p.userinfo, "skin");
                    console.print(qw::qwReadable(qw::infoStr(p.userinfo, "name")) + ": " + (skin.empty() ? "base" : skin));
                }
            return;
        }
        if (c == "allskins") {  // one skin on everybody: both sides of teamskin and enemyskin
            if (w.size() < 2) { console.print("usage: allskins NAME, or allskins off"); return; }
            runCommand({"teamskin", w[1]});
            runCommand({"enemyskin", w[1]});
            return;
        }
        if (c == "demo_jump_mark") {  // demo_jump_mark [back]: to the next moment marked in the recording (KTX: the command demomark), or the one before
            if (!demo) { console.print("demo_jump_mark: during a demo"); return; }
            const bool back = w.size() > 1 && qw::lowerName(w[1]) == "back";
            const double from = demo->time();
            const bool paused = demo->paused();
            double at = -1;
            if (back && !openSource(demoFile)) return;
            int seen = demo->marks();
            demo->setPaused(false);
            while (!demo->finished() && (!back || demo->time() < from - 2) && demo->advance(0.05))  // 2 s: from just after a mark to the one before it
                if (demo->marks() != seen) {
                    seen = demo->marks(), at = demo->time();
                    if (!back) break;
                }
            demo->setPaused(paused);
            runCommand({"demo_jump", at < 0 ? qw::numberText(from) : back ? qw::numberText(at) : "+0"});
            console.print(at < 0 ? back ? "demo_jump_mark: no mark before this" : "demo_jump_mark: no more marks" : "Mark at " + qw::numberText(std::round(at * 10) / 10) + " s");
            return;
        }
        if (c == "demo_jump_moment" || c == "demo_jump_kill") {  // [back|NUMBER]: 3 s before the next powerup, run of frags or mark, and to who did it; or kill of the player on camera
            if (!demo) { console.print(c + ": during a demo"); return; }
            const qw::DemoMoments* all = seeker.of(demoFile);
            if (!all) { console.print(c + ": still reading the demo, try again"); return; }
            const bool back = w.size() > 1 && qw::lowerName(w[1]) == "back";
            struct Stop { double time; std::string who; };
            std::vector<Stop> stops;
            const bool counted = w.size() > 1 && !back;  // from the list of the Demos page
            if (c == "demo_jump_moment") for (const qw::DemoMoment& e : all->moments) stops.push_back({e.time, e.who});
            else {
                const std::string me = scene.tracked < 0 ? "" : qw::qwReadable(qw::infoStr(demo->parser().players[static_cast<size_t>(scene.tracked)].userinfo, "name"));
                for (const qw::DemoDeath& e : all->deaths)
                    if (counted || (e.how.killer == me && !e.how.suicide && !e.how.teamkill)) stops.push_back({e.time, e.how.killer.empty() ? e.how.victim : e.how.killer});
            }
            const Stop* to = nullptr;
            if (const size_t n = counted ? std::strtoul(w[1].c_str(), nullptr, 10) : 0; counted && n < stops.size()) to = &stops[n];
            for (const Stop& e : stops) {
                if (counted) break;
                const double at = std::max(e.time - 3, 0.0);
                if (back ? at < demo->time() - 2 : at > demo->time() + 0.5) { to = &e; if (!back) break; }
            }
            if (!to) { console.print(c + (back ? ": nothing before this" : ": nothing more")); return; }
            runCommand({"demo_jump", qw::numberText(std::max(to->time - 3, 0.0))});
            if (!to->who.empty()) runCommand({"track", to->who});
            return;
        }
        if (c == "demo_jump_end") {
            if (demo && demo->length() - demo->time() > 2) runCommand({"demo_jump", qw::numberText(std::ceil(demo->length()) - 2)});
            else console.print(demo ? "demo_jump_end: too close to the end" : "demo_jump_end: during a demo");
            return;
        }
        if (c == "unalias") { if (w.size() == 2 && !temporary.erase(qw::lowerName(w[1]))) scriptsChanged |= settings.aliases.erase(qw::lowerName(w[1])) > 0; return; }
        if (c == "viewalias" && w.size() == 2) {
            const auto& list = temporary.contains(qw::lowerName(w[1])) ? temporary : settings.aliases;
            const auto it = list.find(qw::lowerName(w[1]));
            console.print(it == list.end() ? "viewalias: there is no " + w[1] : it->first + " : \"" + it->second + "\"");
            return;
        }
        if (c == "setinfo") {
            if (w.size() == 1) for (const auto& [k, v] : settings.info) console.print(k + " " + v);
            else if (w[1] == "qwleague_token") {  // of one match: for the next server only, and not kept with the settings
                leagueMatch = {};
                if (w.size() == 3 && qw::Settings::infoText(w[2])) leagueMatch.token = w[2];
            }
            else if (w.size() > 3 || !qw::Settings::scriptName(w[1]) || w[1][0] == '*' || (w.size() == 3 && !qw::Settings::infoText(w[2]))) console.print("usage: setinfo KEY \"VALUE\"");
            else if (qw::lowerName(w[1]) == "rate") setVar("rate", w.size() == 3 && !w[2].empty() ? w[2] : qw::scriptDefaults().at("rate"));
            else if (w[1] == "name" || w[1] == "team" || w[1] == "skin") runCommand({w[1], w.size() == 3 ? w[2] : ""});
            else {
                const std::string v = w.size() == 3 ? w[2] : "";
                if (v.empty()) settings.info.erase(w[1]);
                else if (settings.info.size() < 32 || settings.info.contains(w[1])) settings.info[w[1]] = v;
                scriptsChanged = true;
                if (session) session->forward("setinfo \"" + w[1] + "\" \"" + v + "\"");
            }
            return;
        }
        if (c == "w_switch" || c == "b_switch") {  // up to which weapon the server may switch to, on a weapon or a pack
            if (w.size() == 2) runCommand({"setinfo", c, w[1]});
            else console.print(c + " " + (settings.info.contains(c) ? settings.info[c] : "8"));
            return;
        }
        if (c == "reconnect") {
            if (liveServer.empty()) console.print("reconnect: no server yet");
            else {  // as we were: a broadcast, a spectator or a player
                castNext = casting;
                joinAsSpectator = session && session->active() ? session->parser().spectator : joinedAsSpectator;
                runCommand({"connect", liveServer});
                castNext = false;
                joinAsSpectator.reset();
            }
            return;
        }
        if (c == "tp_point" || c == "tp_took" || c == "tp_pickup") {  // which things count
            if (w.size() > 1) setVar(c, qw::editItemList(cvar(c).value_or("default"), {w.begin() + 1, w.end()}));
            else console.print(c + ": " + qw::itemNames(cvar(c).value_or("default"), c == "tp_point"));
            return;
        }
        if (c.rfind("tp_msg", 0) == 0) {  // ezQuake's ready-made messages to the team
            const auto text = team.message(c);
            if (!text) console.print("unknown command: " + c);
            else if (!text->empty()) queueText("say_team " + *text, true);
            return;
        }
        if (c == "loadloc") {
            const auto text = w.size() == 2 && w[1].find("..") == std::string::npos ? vfs->read("locs/" + w[1] + (w[1].ends_with(".loc") ? "" : ".loc")) : std::nullopt;
            if (text) team.locs = qw::readLocs(std::string(text->begin(), text->end()));
            console.print(text ? "loadloc: " + std::to_string(team.locs.size()) + " places" : "usage: loadloc MAP (qw/locs/MAP.loc)");
            return;
        }
        if (c == "password") {  // for this run only; "none" or nothing takes it away
            joinPassword = rest() == "none" || !qw::Settings::infoText(rest()) ? std::string() : rest();
            console.print(joinPassword.empty() ? "password: none" : "password: kept until the game closes (used from the next connection)");
            if (passwordAsked && !joinPassword.empty()) console.open = false, runCommand({"reconnect"});  // it was refused for this alone
            return;
        }
        if (c == "rcon") {
            const std::string pass = cvar("rcon_password").value_or("");
            if (!session || w.size() < 2) console.print("usage: rcon COMMAND (connected, with rcon_password set)");
            else if (pass.empty()) console.print("rcon: set rcon_password first");
            else session->rcon(pass, rest(), cvarInt("cl_crypt_rcon") != 0);
            return;
        }
        if (c == "hud_editor") {
            if (hudEditing) { runCommand({"hud_edit", "done"}); return; }
            if (!hasSource()) { console.print("hud_editor: join a server or open a demo first, to see the HUD in place"); return; }
            hudBefore = {elementVars(), settings.hudStyle, cvar("hud_ready").value_or("")};
            hudUndo.clear(), hudRedo.clear();
            hudEdit = {};
            hudStarts = settings.hudStyle != "ezquake";  // that look has no pieces to move: a beginning to choose
            if (hudStarts) runCommand({"hud_preset", "corners"});
            hudEditing = settings.showHud = true;
            menu.open = console.open = false;
            screens->showConsole(console);
            return;
        }
        if (c == "hud_edit") {  // the buttons of the editor
            if (!hudEditing || w.size() < 2) { if (!hudEditing) console.print("hud_edit: open hud_editor first"); return; }
            const int by = w.size() > 2 ? std::atoi(w[2].c_str()) : 0;
            const auto uncover = [&] {  // under the list: the list goes to the other side
                const qw::HudBox b = hudEdit.box(ezHud);
                const float list = 300 * static_cast<float>(ezState.height) / 1080;
                const float mid = static_cast<float>(b.x) + static_cast<float>(b.w) / 2;
                if (b.w && (hudLeft ? mid < list : mid > static_cast<float>(ezState.width) - list)) hudLeft = !hudLeft;
            };
            if (w[1] == "select" && w.size() > 2) hudEdit.selected = {w[2]}, uncover();
            else if (w[1] == "toggle" && w.size() > 2) {
                const bool on = !qw::HudEdit::shown(ezHud, w[2]);
                changeHud(hudEdit.show(ezHud, w[2], on, ezState.width, ezState.height));
                if (on) hudEdit.selected = {w[2]}, layHud(), uncover();
                else std::erase(hudEdit.selected, w[2]);
            } else if (w[1] == "hide") {
                for (const std::string& id : std::exchange(hudEdit.selected, {})) changeHud(hudEdit.show(ezHud, id, false, ezState.width, ezState.height)), layHud();
            } else if (w[1] == "size") changeHud(hudEdit.resize(ezHud, by > 0 ? 1.1 : 1 / 1.1));
            else if (w[1] == "look" || w[1] == "back" || w[1] == "round" || w[1] == "clear") changeHud(hudEdit.cycle(ezHud, w[1], by));
            else if (w[1] == "put" && w.size() > 3) {
                changeHud(hudEdit.put(ezHud, by, std::atoi(w[3].c_str()), ezState.width, ezState.height));
                layHud();
                hudEdit.settle();
                changeHud(hudEdit.release(ezHud, ezState.width, ezState.height), false);
            } else if (w[1] == "reset") changeHud(hudEdit.reset(ezHud));
            else if (w[1] == "starts") hudStarts = !hudStarts;
            else if (w[1] == "side") hudLeft = !hudLeft;
            else if (w[1] == "undo" || w[1] == "redo") {
                auto &from = w[1] == "undo" ? hudUndo : hudRedo, &to = w[1] == "undo" ? hudRedo : hudUndo;
                if (from.empty()) return;
                to.push_back(elementVars());
                setElementVars(from.back());
                from.pop_back();
            } else if (w[1] == "start" && w.size() > 2) {
                std::map<std::string, std::string> next = qw::hudPreset(w[2]);
                if (w[2] == "nothing")
                    for (const auto& [k, v] : qw::hudDefaults()) if (qw::hudElementKey(k) && k.ends_with("_show") && v != "0") next[k] = "0";
                hudUndo.push_back(elementVars()), hudRedo.clear();
                setElementVars(next);
                hudEdit.selected.clear();
                hudStarts = false;
            } else if (w[1] == "done") {
                if (!hudUndo.empty()) settings.vars.erase("hud_ready");  // changed: from now on it is the player's own
                hudEditing = false;
                hudStale = true;
                saveSettings();
            } else if (w[1] == "cancel") {
                setElementVars(hudBefore.vars);
                settings.hudStyle = hudBefore.style;
                if (hudBefore.ready.empty()) settings.vars.erase("hud_ready");
                else settings.vars["hud_ready"] = hudBefore.ready;
                hudEditing = false;
                saveSettings();
            }
            layHud();
            return;
        }
        if (c == "match_save" || c == "match_forcestart") {
            if (c == "match_forcestart") { if (session) match.force = true; else console.print("match_forcestart: only while connected to a server"); }
            else if (match.ready) saveMatchDemo();
            else console.print(match.recording ? "match_save: the match is still being recorded" : "match_save: nothing to save");
            return;
        }
        if (c == "screenshot") {  // screenshot [NAME]: qwnext/screenshots/NAME.png
            std::string mapPart;  // sshot_autoname
            if (cvarInt("sshot_autoname") && hasSource() && parser()->models.size() > 1) mapPart = std::filesystem::path(parser()->models[1]).stem().string() + "_";
            std::string n = w.size() == 2 ? w[1] : mapPart + *team.macro("dateiso") + "_" + std::to_string(SDL_GetTicks() % 100000);
            if (n.find_first_of("/\\:.*?\"<>|") != std::string::npos) { console.print("usage: screenshot [NAME] (no folder or extension)"); return; }
            shotPath = basedir + "/" + gameFolder("sshot_dir", "qwnext/screenshots") + "/" + n + "." + shotKind();
            return;
        }
        if (c == "toggleconsole") { console.open = !console.open; swallowText = console.open; return; }
        if (c == "demo_viewer" || c == "broadcast_viewer") {  // unezQuake's names: the menu on that page, or back to the game
            const std::string page = c[0] == 'd' ? "demos" : "cast";
            menu.open = !menu.open || screens->page() != page;
            if (menu.open) screens->setPage(page);
            return;
        }
        if (c == "viewer_broadcast") {  // unezQuake's: the HUD for viewers, on and off
            if (!watching()) console.print("viewer_broadcast: only while watching");
            else castAsked = w.size() > 1 ? w[1] != "0" : !castHud();
            return;
        }
        if (c == "viewer_cam") {  // unezQuake's: the player with that number in the broadcast HUD
            int n = w.size() > 1 ? std::atoi(w[1].c_str()) : 0;
            if (n < 1 || !watching() || !parser()) { console.print("viewer_cam N: the camera of player N of the broadcast HUD, while watching"); return; }
            for (const auto& [name, players] : castTeams())
                for (const qw::Watched& p : players)
                    if (--n == 0) { if (splitCount() > 1) runCommand({"viewer_split", "off"}); runCommand({"track", std::to_string(parser()->players[static_cast<size_t>(p.slot)].userid)}); return; }
            return;
        }
        if (c == "togglemenu") { menu.open = !menu.open; return; }
        if (c == "serverinfo" || c == "users") {
            if (!session) console.print(c + ": no server");
            else if (c == "serverinfo") for (const auto& [k, v] : session->parser().serverinfo) console.print(k + "  " + qw::qwReadable(v));
            else for (const auto& p : session->parser().players)
                if (!p.userinfo.empty()) console.print(std::to_string(p.userid) + "  " + qw::qwReadable(qw::infoStr(p.userinfo, "name")) + "  " + qw::qwReadable(qw::infoStr(p.userinfo, "team")));
            return;
        }
        if (c == "qwurl") {
            if (const std::string go = w.size() == 2 ? qw::linkCommand(w[1]) : ""; !go.empty()) runText(go);
            else console.print("usage: qwurl qw://HOST[:PORT][/join, /observe or /qtv]");
            return;
        }
        if (c == "register_qwurl_protocol") {
            const std::string why = qw::takeLinks();
            console.print(why.empty() ? "qw:// links now open QWNext" : c + ": " + why);
            return;
        }
        if (c == "vid_gfxinfo") {
            int pw = 0, ph = 0;
            SDL_GetWindowSizeInPixels(win, &pw, &ph);
            const SDL_DisplayMode* mode = SDL_GetCurrentDisplayMode(SDL_GetDisplayForWindow(win));
            console.print("card      " + r->gpuName() + ", " + std::to_string(r->videoMemory() >> 20) + " MB, Vulkan");
            console.print("picture   " + std::to_string(pw) + "x" + std::to_string(ph) + (settings.fullscreen ? ", fullscreen" : ", window"));
            if (mode) console.print("monitor   " + std::to_string(mode->w) + "x" + std::to_string(mode->h) + "@" + qw::numberText(mode->refresh_rate));
            return;
        }
        if (c == "vid_displaylist") {
            int n = 0;
            SDL_DisplayID* ids = SDL_GetDisplays(&n);
            for (int i = 0; ids && i < n; ++i) {
                const char* name = SDL_GetDisplayName(ids[i]);
                console.print(std::to_string(i) + "  " + (name ? name : "?") + (ids[i] == SDL_GetDisplayForWindow(win) ? "  (this one)" : ""));
            }
            SDL_free(ids);
            return;
        }
        if (c == "vid_modelist") {
            int n = 0;
            SDL_DisplayMode** modes = SDL_GetFullscreenDisplayModes(SDL_GetDisplayForWindow(win), &n);
            std::vector<std::string> seen;
            for (int i = 0; modes && i < n; ++i) {
                const std::string text = std::to_string(modes[i]->w) + "x" + std::to_string(modes[i]->h) + "@" + qw::numberText(modes[i]->refresh_rate);
                if (std::find(seen.begin(), seen.end(), text) == seen.end()) seen.push_back(text), console.print(text);
            }
            if (seen.empty()) console.print("no modes known for this monitor");
            SDL_free(modes);
            return;
        }
        if (c == "sb_refresh") { act(qw::Menu::Action::Refresh); return; }
        if (c == "addserver") {  // ezQuake's: here it is kept, among the favourites
            auto& f = settings.favourites;
            const std::string at = w.size() != 2 ? "" : w[1].find(':') == std::string::npos ? w[1] + ":27500" : w[1];
            if (!qw::Settings::address(at)) console.print("usage: addserver HOST[:PORT]");
            else if (std::find(f.begin(), f.end(), at) != f.end()) console.print(at + " is a favourite already");
            else if (f.size() < 128) f.push_back(at), saveSettings(), browsed = false, console.print(at + " is among the favourites");
            return;
        }
        if (c == "spectator") {
            if (toggleWanted(settings.spectator)) { settings.spectator = !settings.spectator; saveSettings(); }
            console.print(std::string("spectator ") + (settings.spectator ? "1" : "0") + " (from the next connection)");
            return;
        }
        if (c == "+showscores" || c == "-showscores" || c == "+showteamscores" || c == "-showteamscores") { showScores = c[0] == '+'; return; }
        if (c == "+zoom" || c == "-zoom") { zoomed = c[0] == '+'; return; }  // held: fov 50 (common QW zoom script)
        if (c == "capture" || c == "capture_broadcast") {  // menu only: the next key or mouse button gets bound to the rest of the line
            captureCmd = rest();
            captureCast = c != "capture";
            screens->setCapture((captureCast ? "broadcast " : "") + captureCmd);
            return;
        }
        if (c == "ui_font") {
            const std::string v = rest();
            if (!blank(v)) {
                if (screens->setFont(v)) { settings.uiFont = v; saveSettings(); }
                else {
                    std::string list;
                    for (const std::string& f : screens->fonts()) list += (list.empty() ? "" : ", ") + f;
                    console.print("ui_font: fonts available: " + list);
                }
            }
            console.print("ui_font " + settings.uiFont);
            return;
        }
        if (c == "language") {
            const std::string v = rest();
            if (!blank(v)) {
                if ((v == "en" || v == "pt-BR") && screens->setLanguage(v)) { settings.language = v; saveSettings(); }
                else console.print("language: en or pt-BR");
            }
            console.print("language " + settings.language);
            return;
        }
        if (c == "menu_theme") {
            const std::string v = rest();
            if (!blank(v)) {
                std::string t;
                if (qw::Settings::parseTheme(v, t) && screens->setTheme(t)) { settings.menuTheme = t; saveSettings(); }
                else console.print("menu_theme: no such theme (cinematica, esports, industrial, qwleague, classico)");
            }
            console.print("menu_theme " + settings.menuTheme);
            return;
        }
        if (c == "gamma" || c == "gl_gamma") {
            const std::string v = rest();
            if (!blank(v)) {
                if (qw::Settings::parseGamma(v, settings.gamma)) { r->setGamma(settings.gamma); saveSettings(); }
                else console.print("gamma: use a number from 0.3 (bright) to 1 (original)");
            }
            char b[32];
            std::snprintf(b, sizeof b, "gamma %g", settings.gamma);
            console.print(b);
            return;
        }
        if (c == "sensitivity") {
            const std::string v = rest();
            if (!blank(v)) {
                if (qw::Settings::parseSensitivity(v, settings.sensitivity)) saveSettings();
                else console.print("sensitivity: use a number from 0.1 to 50");
            }
            char b[32];
            std::snprintf(b, sizeof b, "sensitivity %g", settings.sensitivity);
            console.print(b);
            return;
        }
        if (c == "help") console.print("commands: map NAME, connect HOST:PORT, playdemo FILE.qwd/.mvd/.mvdz, disconnect, name NAME, fullscreen/hud/vsync [0|1], fov [60-140], renderscale [25-100], teamcolor/enemycolor [off|T B], teamskin/enemyskin [off|NAME], noskins [0|1], importcfg FILE [apply], bind KEY [COMMAND], unbind KEY, volume [0-1], spectator [0|1], sensitivity N, gamma [0.3-1], observe HOST:PORT, track NAME, autotrack, pause, servers, clear, quit");
        else if (c == "speedjump") {  // a course on this computer, timed: speedjump MAP [NUMBER OF THE COURSE]
            const int route = w.size() > 2 ? std::atoi(w[2].c_str()) : 1;
            const std::string map = w.size() > 1 ? w[1] : "";
            const auto routes = qw::LocalServer::safeMap(map) ? routesOf(map) : std::vector<qw::RaceRoute>();
            if (routes.empty() || route < 1 || route > static_cast<int>(routes.size())) {
                console.print(routes.empty() ? "usage: speedjump MAP [COURSE]" : map + " has these courses:");
                for (size_t i = 0; i < routes.size(); ++i) console.print("  " + std::to_string(i + 1) + "  " + routes[i].name);
                return;
            }
            const bool here = playing() && assets && assets->map() == "maps/" + map + ".bsp" && !localServer.address().empty();
            if (!here) runCommand({"map", map});
            else if (jumpTo.now != route) runText("race_break");  // the course only changes with nobody in the line-up
            menu.open = console.open = false;
            raceView.reset();
            jumpTo.map = map, jumpTo.route = route, jumpTo.tries = 0, jumpTo.next = 0;
            if (!here) jumpTo.now = 0;
        }
        else if (c == "league") {
            menu.open = true;
            screens->setPage("league");
        }
        else if (c == "league_open") {  // league_open [PAGE]: copies the address; the client opens nothing outside itself
            const std::string url = qw::leaguePage(w.size() > 1 ? w[1] : "");
            if (url.empty()) { console.print("usage: league_open [play, ladder, tournaments, clans, clips, recent, schedule, settings]"); return; }
            leagueAsked = true;
            leagueNote = SDL_SetClipboardText(url.c_str()) ? "Address copied. Paste it in your browser." : "Could not copy the address.";
        }
        else if (c == "league_login") {  // league_login [google|discord|stop]: with what is typed on the page, or in the browser
            leagueNote.clear();
            if (w.size() == 1) leagueSignIn();
            else if (w[1] == "stop") account.cancel();
            else account.signInBy(w[1]);
        }
        else if (c == "league_logout") account.signOut();
        else if (c == "share" && !shareSite.empty()) {  // share 0|1
            if (w.size() == 2) sharing.answer(w[1] == "1"), screens->setShare(static_cast<int>(sharing.said()));
            else console.print(sharing.said() == qw::Sharing::Say::Yes ? "Your hardware and fps are sent. \"share 0\" stops it, \"share_forget\" deletes it." : "Nothing is sent.");
        }
        else if (c == "share_forget" && !shareSite.empty()) sharing.forget(), screens->setShare(static_cast<int>(sharing.said()));
        else if (c == "league_field") leagueField = w.size() == 2 && w[1] == "2" ? 2 : 1;
        else if (c == "league_want") {  // league_want MODE: in or out of the search; one at least
            std::istringstream in(cvar("league_modes").value_or(""));
            std::vector<std::string> on;
            for (std::string one; in >> one;) if (qw::leagueMode(one)) on.push_back(one);
            if (w.size() != 2 || !qw::leagueMode(w[1])) { console.print("usage: league_want 1on1|aim|2on2|4on4|4on4x"); return; }
            if (const auto it = std::find(on.begin(), on.end(), w[1]); it == on.end()) on.push_back(w[1]);
            else if (on.size() > 1) on.erase(it);
            std::string all;
            for (const std::string& one : on) all += (all.empty() ? "" : " ") + one;
            settings.vars["league_modes"] = all;
            scriptsChanged = true;
        }
        else if (c == "league_pool") settings.vars["league_quick"] = w.size() == 2 && w[1] == "quick" ? "1" : "0", scriptsChanged = true;
        else if (c == "league_home") { if (w.size() == 2) account.home(w[1], accountNow.me.cap); }
        else if (c == "league_cap") { if (w.size() == 2) account.home(accountNow.me.home, accountNow.me.cap + (w[1] == "-" ? -5 : 5)); }
        else if (c == "league_search") {
            std::istringstream in(cvar("league_modes").value_or(""));
            const bool quick = cvarInt("league_quick") != 0;
            std::vector<std::string> on;
            for (std::string one; in >> one;) if (qw::leagueMode(one) && (!quick || qw::leagueQuick(one))) on.push_back(one);
            if (!accountNow.signedIn) leagueNote = "Sign in first.";
            else if (on.empty()) leagueNote = "Choose what to play first.";
            else leagueNote.clear(), account.search(on, quick);
        }
        else if (c == "league_leave") account.leave();
        else if (c == "league_accept") account.ready();
        else if (c == "league_decline") account.decline();
        else if (c == "league_vote") { if (w.size() == 3) account.vote(w[1], w[2] != "ban"); }
        else if (c == "league_enter") leagueEnter.tries = 0, enterLeague();
        else if (c == "league_list") {  // league_list MODE REGION: the ladder shown
            if (w.size() != 3 || !qw::leagueMode(w[1]) || !qw::leagueRegion(w[2])) { console.print("usage: league_list 1on1|aim|2on2|4on4|4on4x eu|na|sa|oce"); return; }
            settings.vars["league_mode"] = w[1], settings.vars["league_region"] = w[2];
            scriptsChanged = true;
        }
        else if (c == "league_demo") {  // league_demo ID: a match of the list, fetched and played
            for (const qw::LeagueGame& g : league.news().games)
                if (w.size() == 2 && g.id == w[1] && g.demo) hub.fetch(qw::leagueDemo(g), hubFolder(), cvarInt("demo_mvdz") != 0), leagueNote = "Downloading the demo...";
        }
        else if (c == "league_join") {  // the line that the site copies, from the clipboard
            if (w.size() > 1) leagueFound = qw::parseLeagueJoin(w[1]).value_or(qw::LeagueJoin{});  // or between quotes
            else if (char* text = SDL_GetClipboardText()) {
                if (const auto found = qw::parseLeagueJoin(text)) leagueFound = *found;
                SDL_free(text);
            }
            if (leagueFound.token.empty()) { leagueNote = "No match line copied yet. On the site, use the button that copies the command."; return; }
            leagueNote.clear();
            joinLeague(std::exchange(leagueFound, {}));
        }
        else if (c == "race_pick") {  // the Speed Jump page: the course whose times are shown
            if (w.size() == 3) jumpPick = {w[1], w[2]}, jumpsListed = false;
        }
        else if (c == "race_watch") {  // race_watch MAP [PLACE IN races, OR DATE]: sees a run again; race_watch off
            if (w.size() == 2 && w[1] == "off") { leaveReplay(); return; }
            const std::string map = w.size() > 1 ? w[1] : assets ? utf8(qw::utf8Path(assets->map()).stem()) : "";
            const std::string which = w.size() > 2 ? w[2] : "1";
            if (!qw::LocalServer::safeMap(map) || !raceNamed(racesOf(map), which)) { console.print("usage: race_watch MAP [PLACE]; races MAP lists them"); return; }
            if (!hasSource() || !assets || assets->map() != "maps/" + map + ".bsp") runCommand({"map", map});
            raceWatch = {map, which};
            menu.open = console.open = false;
        }
        else if (c == "races") {  // the times of a map: races [MAP]
            const std::string map = w.size() > 1 ? w[1] : assets ? utf8(qw::utf8Path(assets->map()).stem()) : "";
            if (!qw::LocalServer::safeMap(map)) { console.print("usage: races MAP"); return; }
            const auto runs = racesOf(map);
            for (size_t i = 0; i < runs.size(); ++i) {
                const qw::RaceRun& r = runs[i];
                char line[96];
                std::snprintf(line, sizeof line, "%3zu %9.3f%s  top speed %4.0f  %zu jumps  ", i + 1, static_cast<double>(r.length()), r.finished() ? "" : " (not finished)", static_cast<double>(r.topSpeed()), r.jumps().size());
                console.print(line + r.route);
            }
            if (runs.empty()) console.print("no times on " + map + " yet");
        }
        else if (c == "map") {  // as in Quake: a game on this computer
            const std::string map = w.size() >= 2 ? w[1] : std::string();
            if (!qw::LocalServer::safeMap(map)) { console.print("map NAME: opens the map on this computer (e.g. map dm3)"); return; }
            if (!vfs->read("maps/" + map + ".bsp")) { std::fprintf(stderr, "qwnext: map: no maps/%s.bsp\n", map.c_str()); console.print("map: cannot find maps/" + map + ".bsp"); return; }
            std::string why;
            const char* dir = SDL_GetBasePath();
            std::error_code ec;
            const std::string own = basedir + "/" + qw::kOwnFolder + "/";  // the package keeps server/ there
            const std::string address = localServer.start(std::filesystem::is_directory(qw::utf8Path(own + "server"), ec) ? own : dir ? dir : "", basedir, map, why);
            if (address.empty()) { console.print("map: " + why); std::fprintf(stderr, "qwnext: map: %s\n", why.c_str()); return; }
            joinAsSpectator = false;
            menu.input = address;
            act(qw::Menu::Action::Open);
            joinAsSpectator.reset();
            if (!hasSource()) menu.open = true;
        }
        else if (c == "connectbr" || c == "observebr") {  // connect, by proxies where that is shorter
            if (w.size() != 2 || !qw::Settings::address(w[1])) { console.print("usage: " + c + " HOST:PORT"); return; }
            joinBestRoute = true;
            runCommand({c == "connectbr" ? "connect" : "observe", w[1]});
            joinBestRoute = false;
        }
        else if (c == "qtvplay" || c == "qtvreconnect") {  // ezQuake's: a game over QTV
            const std::string to = c == "qtvplay" ? (w.size() > 1 ? w[1] : "") : demoFile.rfind("qtv:", 0) == 0 ? demoFile.substr(4) : "";
            if (!qw::QtvAddress::parse(to)) { console.print(c == "qtvplay" ? "usage: qtvplay [STREAM@]HOST[:PORT] [PASSWORD]" : "qtvreconnect: no QTV yet"); return; }
            if (c == "qtvplay" && w.size() > 2) qtvPasswords[to] = w[2];  // kept until the client closes, never in the cfg
            menu.input = "qtv:" + to;
            act(qw::Menu::Action::Open);
            menu.input.clear();
            if (!hasSource()) menu.open = true;
        }
        else if (c == "broadcast") {  // observe, with the screen made for viewers
            const bool qtv = w.size() == 2 && w[1].find('@') != std::string::npos;
            if (w.size() != 2 || (qtv ? !qw::QtvAddress::parse(w[1]) : !qw::Settings::address(w[1]))) { console.print("usage: broadcast HOST:PORT, or STREAM@HOST:PORT over QTV"); return; }
            castNext = true;
            runCommand({qtv ? "qtvplay" : "observe", w[1]});
            castNext = false;
        }
        else if ((c == "join" || c == "observe") && w.size() == 2 && qw::Settings::address(w[1])) {  // ezQuake's join / observe ADDRESS
            joinAsSpectator = c == "observe";
            menu.input = w[1];
            act(qw::Menu::Action::Open);
            joinAsSpectator.reset();  // a source refused before it was read
            if (!hasSource()) menu.open = true;
        } else if (c == "fav_server" && w.size() == 2 && qw::Settings::address(w[1])) {  // on and off
            auto& f = settings.favourites;
            if (const auto it = std::find(f.begin(), f.end(), w[1]); it != f.end()) f.erase(it);
            else if (f.size() < 128) f.push_back(w[1]);
            saveSettings();
        } else if ((c == "connect" || c == "playdemo") && w.size() >= 2) {
            const std::string what = rest();
            if (blank(what)) {
                console.print(c + ": where to?");
                return;
            }
            if (isQwd(what) != (c == "playdemo")) {  // checked before the current source is touched
                console.print(c == "playdemo" ? "playdemo: needs a .qwd, .mvd or .mvdz file" : "connect: use playdemo for demos");
                return;
            }
            if (SDL_getenv("QWNEXT_TIMES")) std::printf("qwnext: opening %s\n", what.c_str()), std::fflush(stdout);
            menu.input = what;
            act(qw::Menu::Action::Open);
            if (hasSource() && !menu.open) console.print("opening " + what);
            else menu.open = true;  // the old source is gone either way: the menu shows the error and stays reachable
        } else if (c == "disconnect") {
            if (hasSource()) closeSource(""), console.print(screens->translated("disconnected"));
            else console.print("nothing is open");
        } else if (c == "name") {
            if (w.size() >= 2) {
                settings.name = qw::Settings::cleanName(rest());
                saveSettings();
                if (session) session->forward("setinfo \"name\" \"" + settings.sendName() + "\"");
            }
            console.print("name: " + settings.sendName());
        } else if (c == "team" || c == "skin") {
            if (w.size() >= 2) {
                const std::string v = blank(rest()) || rest() == "off" ? std::string() : rest();
                if (c == "team") settings.team = qw::Settings::cleanName(v).substr(0, 4);
                else settings.skin = qw::safeSkinName(v);
                saveSettings();
                if (session) session->forward("setinfo \"" + c + "\" \"" + (c == "team" ? settings.team : settings.skin) + "\"");
            }
            console.print(c + ": " + (c == "team" ? settings.team : settings.skin));
        } else if (c == "color" || c == "topcolor" || c == "bottomcolor") {  // Quake: color TOP [BOTTOM], 0..kLastColor; the other two are ezQuake's
            int col;
            const std::string both = c == "color" ? rest() : c == "topcolor" ? rest() + " " + std::to_string(settings.bottomColor) : std::to_string(settings.topColor) + " " + rest();
            if (w.size() >= 2 && qw::Settings::parseColors(both, col) && col >= 0) { settings.topColor = qw::topOf(col); settings.bottomColor = qw::bottomOf(col); saveSettings();
                if (session) for (const auto& [k, v] : {std::pair{"topcolor", settings.topColor}, std::pair{"bottomcolor", settings.bottomColor}})
                    session->forward(std::string("setinfo \"") + k + "\" \"" + std::to_string(v) + "\""); }
            console.print("color " + std::to_string(settings.topColor) + " " + std::to_string(settings.bottomColor));
        } else if (c == "alias" || c == "tempalias") {
            auto& list = c == "alias" ? settings.aliases : temporary;
            if (w.size() == 1) for (const auto& [n, b] : list) console.print(n + " : " + b);
            else {
                std::string b;
                for (size_t i = 2; i < w.size(); ++i) b += (i > 2 ? " " : "") + w[i];
                if (!qw::Settings::scriptName(w[1]) || b.find_first_of("\r\n") != std::string::npos || b.size() > 4096 || list.size() >= 4096) console.print("alias: invalid name or commands");
                else {
                    list[qw::lowerName(w[1])] = b;
                    if (c == "alias") temporary.erase(qw::lowerName(w[1])), scriptsChanged = true;
                }
            }
        } else if (temporary.contains(c)) {
            queueText(qw::aliasArguments(temporary.at(c), w), true);
        } else if (const auto mine = settings.aliases.find(c), theirs = aliases.find(c); mine != settings.aliases.end() || theirs != aliases.end()) {
            // KTX writes "cmd 317 %0" only for ezQuake, and "cmd 317" for everyone else: what was typed after the name goes along.
            const bool bare = mine == settings.aliases.end() && w.size() > 1 && theirs->second.rfind("cmd ", 0) == 0 && theirs->second.find('%') == std::string::npos;
            queueText(qw::aliasArguments(mine != settings.aliases.end() ? mine->second : bare ? theirs->second + " %0" : theirs->second, w), true);
        } else if ((c[0] == '+' || c[0] == '-') && c.size() > 1) {  // a "+" alias without its "-", or the reverse: nothing to release
        } else if (const auto var = cvar(c)) {
            if (w.size() > 1) setVar(c, rest());
            else console.print(c + " \"" + *var + "\"");
        } else if (c == "easyrecord") {
            char date[32] = "demo";
            const auto now = std::time(nullptr);
            if (const auto* t = std::localtime(&now)) std::strftime(date, sizeof date, "%Y%m%d-%H%M%S", t);
            std::vector<std::string> players;
            if (session) for (const auto& p : session->parser().players) {
                const auto name = qw::infoStr(p.userinfo, "name");
                if (!name.empty() && qw::infoStr(p.userinfo, "*spectator") != "1") players.push_back(qw::qwReadable(name.substr(0, 24)));
            }
            const auto map = scene.map.substr(scene.map.find_last_of("/\\") + 1);
            runCommand({"record", qw::easyRecordName(date, map.substr(0, map.find_last_of('.')), players)});
        } else if (c == "record") {  // record NAME: demo_dir/NAME.qwd, from this moment on
            if (!session) console.print("record: only while connected to a server");
            else if (w.size() != 2 || !qw::recordName(w[1])) console.print("usage: record NAME (no extension or folder)");
            else {
                std::error_code ec;
                const std::string dir = basedir + "/" + gameFolder("demo_dir", "qwnext/demos"), path = dir + "/" + w[1] + ".qwd";
                std::filesystem::create_directories(qw::utf8Path(dir), ec);
                if (session->recording()) console.print("record: already recording (stop ends it)");
                else console.print(session->startRecord(path) ? "recording " + path : "record: cannot create " + path);
            }
        } else if (c == "stop") {
            match.recording = false;  // a match being recorded by itself: what there is stays to be saved
            if (match.ownDemo) { match.ownDemo = false; match.ready = true; }
            if (session && session->recording()) console.print(session->stopRecord() ? "demo recorded" : "stop: error writing the demo");
            else console.print("stop: nothing is being recorded");
        } else if (c == "con_notifytime" || c == "_con_notifylines" || c == "m_yaw") {  // settings parse validates the value
            if (w.size() == 2) {
                qw::Settings t = qw::Settings::parse(c + " " + w[1]);
                const qw::Settings d;
                if (c == "m_yaw" ? t.mYaw != d.mYaw || w[1] == "0.022" : c == "con_notifytime" ? t.notifyTime != d.notifyTime || w[1] == "4" : t.notifyLines != d.notifyLines || w[1] == "4") {
                    if (c == "m_yaw") settings.mYaw = t.mYaw; else if (c == "con_notifytime") settings.notifyTime = t.notifyTime; else settings.notifyLines = t.notifyLines;
                    saveSettings();
                } else console.print(c + ": value out of range");
            }
            char b[48];
            if (c == "m_yaw") std::snprintf(b, sizeof b, "m_yaw %g", settings.mYaw);
            else std::snprintf(b, sizeof b, "%s %d", c.c_str(), c == "con_notifytime" ? settings.notifyTime : settings.notifyLines);
            console.print(b);
        } else if (c == "mouse_test") {  // how many reports a second arrive; the end is in the main loop
            mouseRate.reset();
            mouseTestEnd = SDL_GetTicksNS() + 5000000000ull;
            menu.status = screens->translated("Testing the mouse: move it in quick circles");
        } else if (c == "video_test") {  // which preset this PC carries (video_test.h)
            std::error_code ec;
            const auto note = qw::utf8Path(settingsPath).parent_path() / "video-test.txt";
            if (w.size() == 2 && w[1] == "no") {  // the question of the Home page, answered
                std::ofstream(note, std::ios::app) << "not wanted\n";
                screens->setTestOffer(false);
                return;
            }
            if (w.size() != 1) { console.print("usage: video_test"); return; }
            if (trial) return;
            if (hasSource() && localServer.address().empty()) { menu.status = screens->translated("Leave the server or the demo first"); console.print(menu.status); return; }
            const char* const kMaps[] = {"dm3", "dm2", "dm4", "dm6", "e1m2", "start"};
            const auto map = std::find_if(std::begin(kMaps), std::end(kMaps), [&](const char* n) { return vfs->read(std::string("maps/") + n + ".bsp").has_value(); });
            if (map == std::end(kMaps)) { console.print("video_test: no map to test on"); return; }
            const qw::Settings before = settings;
            runCommand({"map", *map});
            if (!hasSource()) return;  // it has said why
            const SDL_DisplayMode* mode = SDL_GetCurrentDisplayMode(SDL_GetDisplayForWindow(win));
            trialBefore = before;
            trial.emplace().start(mode ? mode->refresh_rate : 60, SDL_GetTicksNS() / 1e9);
            menu.open = console.open = false;
            screens->setTestOffer(false);
            runCommand({"gfx_preset", trial->preset()});
            r->setVsync(false);
        } else if (c == "gfx_preset") {  // a set of the visual options at once (the menu's "Predefinição")
            static const std::map<std::string, const char*> presets = {
                {"competitivo", "r_msaa 0; r_shadows 0; gl_caustics 0; r_refraction 0; gl_coronas 0; r_anisotropy 1; r_newart 0; r_fastsky 1; r_drawflat 0; r_fastturb 1; r_dynamic 0; r_particles 1; r_bloom 0; r_colorlights 0; r_sky3d 0; r_wateralpha 1; r_drawviewmodel 1; r_fullbright 0; cl_muzzleflash 1; r_explosionlight 1; r_rocketlight 1"},
                {"classico", "r_msaa 0; r_shadows 0; gl_caustics 0; r_refraction 0; gl_coronas 0; r_anisotropy 1; r_newart 0; r_fastsky 0; r_drawflat 0; r_fastturb 0; r_dynamic 1; r_particles 1; r_bloom 0; r_colorlights 0; r_sky3d 0; r_wateralpha 1; r_drawviewmodel 1; r_fullbright 0; cl_muzzleflash 1; r_explosionlight 1; r_rocketlight 1"},
                {"qwnext", "r_msaa 0; r_shadows 0; gl_caustics 0; r_refraction 0; gl_coronas 0; r_anisotropy 16; r_newart 1; r_fastsky 0; r_drawflat 0; r_fastturb 0; r_dynamic 1; r_particles 2; r_bloom 1; r_colorlights 1; r_sky3d 1; r_wateralpha 0.6; r_drawviewmodel 1; r_fullbright 0; cl_muzzleflash 1; r_explosionlight 1; r_rocketlight 1; fx_explosions 1; fx_trails 1; fx_impacts 1; fx_blood 1; fx_teleports 1; fx_lightning 1; r_shaftglow 0.3"},
                {"medio", "r_msaa 0; r_shadows 0; gl_caustics 0; r_refraction 0; gl_coronas 0; r_anisotropy 4; r_newart 1; r_fastsky 0; r_drawflat 0; r_fastturb 0; r_dynamic 1; r_particles 2; r_bloom 0; r_colorlights 0; r_sky3d 0; r_wateralpha 0.6; r_drawviewmodel 1; r_fullbright 0; renderscale 100; cl_muzzleflash 1; r_explosionlight 1; r_rocketlight 1; fx_explosions 1; fx_trails 1; fx_impacts 1; fx_blood 1; fx_teleports 1; fx_lightning 1; r_shaftglow 0.3"},
                {"alto", "r_msaa 4; r_shadows 1; gl_caustics 1; r_refraction 1; gl_coronas 1; r_anisotropy 16; r_newart 1; r_fastsky 0; r_drawflat 0; r_fastturb 0; r_dynamic 1; r_particles 2; r_bloom 1; r_colorlights 1; r_sky3d 1; r_wateralpha 0.6; r_drawviewmodel 1; r_fullbright 0; renderscale 100; cl_muzzleflash 1; r_explosionlight 1; r_rocketlight 1; fx_explosions 1; fx_trails 1; fx_impacts 1; fx_blood 1; fx_teleports 1; fx_lightning 1; r_shaftglow 0.3"},
                // Remastered art with classic lighting for competitive play; avoid effects that obscure opponents.
                {"limpo", "r_msaa 0; r_shadows 0; gl_caustics 0; r_refraction 0; gl_coronas 0; r_anisotropy 16; r_newart 1; r_fastsky 0; r_drawflat 0; r_fastturb 0; r_dynamic 0; r_particles 1; r_bloom 0; r_colorlights 0; r_sky3d 0; r_wateralpha 1; r_drawviewmodel 1; r_fullbright 0; renderscale 100; gl_powerupshells 0; gl_weather_rain 0; r_fx_fog 0; cl_muzzleflash 0; r_explosionlight 0; r_rocketlight 0; fx_explosions 0; fx_trails 0; fx_impacts 0; fx_blood 0; fx_teleports 0; fx_lightning 0; r_shaftglow 0; r_shaftalpha 0.6"},
                // One ladder, each step with all of the one before (the menu numbers it). Fire and smoke instead of plasma is a choice apart: fx_*.
                {"eyecandy", "r_msaa 0; r_shadows 0; gl_caustics 0; r_refraction 1; gl_coronas 0; r_anisotropy 16; r_newart 1; r_fastsky 0; r_drawflat 0; r_fastturb 0; r_dynamic 1; r_particles 2; r_bloom 1; r_colorlights 1; r_sky3d 1; r_wateralpha 0.6; r_drawviewmodel 1; r_fullbright 0; gl_powerupshells 1; cl_muzzleflash 1; r_explosionlight 1; r_rocketlight 1; fx_explosions 1; fx_trails 1; fx_impacts 1; fx_blood 1; fx_teleports 1; fx_lightning 1; r_shaftglow 0.3"},
                {"higheyecandy", "r_msaa 4; r_shadows 1; gl_caustics 1; r_refraction 2; gl_coronas 1; r_anisotropy 16; r_newart 1; r_fastsky 0; r_drawflat 0; r_fastturb 0; r_dynamic 1; r_particles 2; r_bloom 1; r_colorlights 1; r_sky3d 1; r_wateralpha 0.6; r_drawviewmodel 1; r_fullbright 0; renderscale 100; gl_powerupshells 1; cl_muzzleflash 1; r_explosionlight 1; r_rocketlight 1; fx_explosions 1; fx_trails 1; fx_impacts 1; fx_blood 1; fx_teleports 1; fx_lightning 1; r_shaftglow 0.6"},
                {"maximo", "r_msaa 8; r_shadows 1; gl_caustics 1; r_refraction 2; gl_coronas 1; r_anisotropy 16; r_newart 1; r_fastsky 0; r_drawflat 0; r_fastturb 0; r_dynamic 1; r_particles 2; r_bloom 1; r_colorlights 1; r_sky3d 1; r_wateralpha 0.6; r_drawviewmodel 1; r_fullbright 0; renderscale 100; gl_powerupshells 1; cl_muzzleflash 1; r_explosionlight 1; r_rocketlight 1; fx_explosions 1; fx_trails 1; fx_impacts 1; fx_blood 1; fx_teleports 1; fx_lightning 1; r_shaftglow 0.6"},
                {"minimo", "r_msaa 0; r_shadows 0; gl_caustics 0; r_refraction 0; gl_coronas 0; r_anisotropy 1; r_newart 0; r_fastsky 1; r_drawflat 1; r_fastturb 1; r_dynamic 0; r_particles 0; r_bloom 0; r_colorlights 0; r_sky3d 0; r_wateralpha 1; r_drawviewmodel 0; r_fullbright 1; cl_muzzleflash 1; r_explosionlight 1; r_rocketlight 1"}};
            static const std::map<std::string, const char*> english = {{"minimum", "minimo"}, {"competitive", "limpo"}, {"medium", "medio"}, {"optimized", "qwnext"}, {"high", "alto"}, {"maximum", "maximo"}, {"classic", "classico"}, {"fastest", "minimo"}, {"faithful", "classico"}, {"clear", "limpo"}, {"fast", "competitivo"}};
            const auto en = w.size() == 2 ? english.find(w[1]) : english.end();
            const auto it = w.size() == 2 ? presets.find(en == english.end() ? w[1] : en->second) : presets.end();
            if (it == presets.end()) { console.print("usage: gfx_preset fastest | fast | competitive | faithful | clear | medium | eyecandy | higheyecandy | maximum"); return; }
            for (const char* st : {"fx_amount 1", "fx_size 1", "fx_time 1", "r_shaftalpha 1", "gl_powerupshells 0"}) runCommand(qw::Console::split(st));  // what only some of them change
            for (const std::string& st : qw::Console::statements(it->second)) {
                if (st.find("r_newart 1") != std::string::npos) {  // with new art: whichever is worn stays
                    if (!(settings.newWorld | settings.newWeapons | settings.newItems | settings.newPlayers)) runCommand({"r_newart", "1"});
                } else runCommand(qw::Console::split(st));
            }
            if (settings.renderScale > 100) runCommand({"renderscale", "100"});  // drawing larger than the window is a choice apart: no preset inherits it
            settings.gfxPreset = it->first;
            saveSettings();
        } else if (c == "cfg_save" || (c == "cfg_load" && w.size() != 2)) {  // under a name, beside qwnext.cfg; with a part (hud, video...), only that part
            const auto folder = qw::utf8Path(settingsPath).parent_path();
            std::error_code ec;
            if (w.size() == 1) {
                if (c == "cfg_save" && writeSettings()) console.print("settings saved in " + (cfgNow().empty() ? settingsPath : cfgFile(cfgNow())));
                std::string names;
                for (std::filesystem::directory_iterator it(folder, ec), end; !ec && it != end; it.increment(ec))
                    if (it->path().extension() == ".cfg" && it->path().filename() != "qwnext.cfg") names += (names.empty() ? "" : " ") + utf8(it->path().stem());
                console.print("usage: " + c + (c == "cfg_save" ? " NAME [PART]" : " NAME") + (names.empty() ? "" : "   saved: " + names));
                std::string parts;
                for (const auto& [word, title] : qw::Settings::cfgParts()) parts += " " + word;
                if (c == "cfg_save") console.print("parts:" + parts);
            } else if (c != "cfg_save" || w.size() > 3 || !qw::Settings::cfgName(qw::lowerName(w[1])))
                console.print("cfg_save: letters, digits, - and _ in the name, and not qwnext, which is the file in use");
            else if (w.size() == 3) {
                const std::string text = settings.partOf(qw::lowerName(w[2]));
                std::ofstream f(folder / qw::utf8Path(qw::lowerName(w[1]) + ".cfg"), std::ios::binary);
                if (!text.empty()) f << text;
                f.close();
                console.print(text.empty() ? "cfg_save: there is no part " + w[2] + " (cfg_save alone lists them)" : f ? w[2] + " settings saved as " + qw::lowerName(w[1]) : "cfg_save: could not write the file");
            }
            else {
                std::filesystem::create_directories(folder, ec);
                const std::string before = cfgNow(), name = qw::lowerName(w[1]);
                useCfg(name);
                if (writeSettings()) console.print("settings saved as " + name + ", the config in use now");
                else useCfg(before), console.print("cfg_save: could not write " + cfgFile(name));
            }
        } else if (c == "cfg_new" || c == "cfg_rename" || c == "cfg_delete") {  // what the menu's buttons run
            const std::string name = w.size() > 1 ? qw::lowerName(w[1]) : "", to = w.size() > 2 ? qw::lowerName(w[2]) : name;
            const auto say = [&](const std::string& text) { console.print(c + ": " + text); if (menu.open) menu.status = screens->translated(text); };
            std::error_code ec;
            if (w.size() != (c == "cfg_rename" ? 3u : 2u)) console.print(c == "cfg_rename" ? "usage: cfg_rename NAME NEWNAME" : "usage: " + c + " NAME");
            else if (!qw::Settings::cfgName(name) || !qw::Settings::cfgName(to)) say("This name is taken by QWNext. Choose another");
            else if (c != "cfg_new" && !std::filesystem::exists(qw::utf8Path(cfgFile(name)), ec)) say("There is no config with this name");
            else if (c != "cfg_delete" && std::filesystem::exists(qw::utf8Path(cfgFile(to)), ec)) say("There is already a config with this name");
            else if (c == "cfg_new") menu.status.clear(), runCommand({"cfg_save", name});
            else {
                const std::string moved = c == "cfg_rename" ? cfgFile(to) : cfgFile(name) + ".deleted";  // nothing is lost: the file is only out of the list
                if (c == "cfg_delete") std::filesystem::remove(qw::utf8Path(moved), ec);
                std::filesystem::rename(qw::utf8Path(cfgFile(name)), qw::utf8Path(moved), ec);
                if (ec) { say("Could not change the file"); return; }
                menu.status.clear();
                console.print(c == "cfg_rename" ? name + " is " + to + " now" : name + " deleted; its file stays as " + name + ".cfg.deleted");
                if (cfgNow() == name) {  // qwnext.cfg must say so too, and only that
                    qw::Settings kept = qw::Settings::load(settingsPath);
                    if (c == "cfg_rename") kept.vars["cfg_current"] = to; else kept.vars["cfg_current"] = ".";
                    kept.save(settingsPath);
                    useCfg(c == "cfg_rename" ? to : ".");
                }
            }
        } else if (c == "cfg_next") {  // for a key: the next of the list
            const std::vector<std::string> all = cfgNames();
            if (all.empty()) { console.print("cfg_next: no config saved under a name yet"); return; }
            const auto at = std::upper_bound(all.begin(), all.end(), cfgNow());
            runCommand({"cfg_load", at == all.end() ? all.front() : *at});
        } else if (c == "cfg_menu") {
            menu.open = true;
            console.open = false;
            screens->showSettings(w.size() > 1 ? w[1] : "cfgs");
        } else if (c == "cfg_import") {  // the system's window to choose a file; the answer comes later, from any thread
            static const SDL_DialogFileFilter kCfg[] = {{"Quake config", "cfg"}};
            SDL_ShowOpenFileDialog([](void* to, const char* const* files, int) {
                if (!files || !*files) return;  // closed without a choice
                auto& at = *static_cast<PickedCfg*>(to);
                const std::lock_guard hold(at.lock);
                at.path = *files;
            }, &pickedCfg, win, kCfg, 1, nullptr, false);
        } else if (c == "cfg_reset" || c == "cfg_load" || c == "cfg_discard") {  // everything back to our defaults but the player's name; "undo" brings the last file back
            const std::string kept = settingsPath + ".before-reset";
            const bool undo = w.size() == 2 && w[1] == "undo";
            std::error_code ec;
            const std::string named = c != "cfg_load" || !qw::Settings::scriptName(w[1]) ? "" : utf8(qw::utf8Path(settingsPath).parent_path() / qw::utf8Path(qw::lowerName(w[1]) + ".cfg"));
            if (c == "cfg_load") {
                if (named.empty() || !std::filesystem::exists(qw::utf8Path(named), ec)) { console.print("cfg_load: there is no " + w[1]); return; }
            } else if (c == "cfg_discard" ? w.size() != 1 : w.size() > 2 || (w.size() == 2 && !undo)) { console.print(c == "cfg_discard" ? "usage: cfg_discard" : "usage: cfg_reset [undo]"); return; }
            if (named.empty() && undo && !std::filesystem::exists(qw::utf8Path(kept), ec)) { console.print("cfg_reset: nothing to undo"); return; }
            qw::Settings fresh;
            fresh.name = settings.name;
            fresh.fullscreen = settings.fullscreen;
            const std::string wanted = named.empty() ? "" : qw::lowerName(w[1]);
            const bool whole = !named.empty() && wanted != "unsaved" && !qw::Settings::isPart(named);  // a part, or what was not saved, goes over the config in use
            bool stashed = false;
            if (!named.empty()) {
                if (wanted != "unsaved" && asText() != savedText) stashed = settings.save(cfgFile("unsaved"));
                if (whole && !settings.vars.contains("cfg_current") && std::filesystem::exists(qw::utf8Path(settingsPath), ec)) {  // qwnext.cfg is about to change and is under no name yet
                    std::string first = "mine";
                    for (int k = 2; std::filesystem::exists(qw::utf8Path(cfgFile(first)), ec); k++) first = "mine" + std::to_string(k);
                    if (!qw::Settings::load(settingsPath).save(cfgFile(first))) { console.print("cfg_load: could not keep your config, nothing changed"); return; }
                    console.print("what you had is saved as " + first);
                }
                fresh = qw::Settings::load(named, settings), fresh.fullscreen = settings.fullscreen;
                if (!settings.save(kept)) { console.print("cfg_load: could not keep a copy of your settings, nothing changed"); return; }
            } else if (c == "cfg_discard") fresh = qw::Settings::load(settingsPath), fresh.fullscreen = settings.fullscreen;
            else if (undo) fresh = qw::Settings::load(kept), fresh.fullscreen = settings.fullscreen;
            else if (settings.serialize() == fresh.serialize()) { console.print("cfg_reset: already at the defaults"); return; }  // and the kept file stays good
            else if (!settings.save(kept)) { console.print("cfg_reset: could not keep a copy of your settings, nothing changed"); return; }
            const std::string before = cfgNow();
            settings = fresh;
            if (!named.empty()) useCfg(whole ? wanted : before);
            else if (c == "cfg_reset" && !undo) useCfg("");  // the defaults must not go into the config that was in use
            drawAsSet();
            mixer.setVolume(settings.volume);
            screens->setLanguage(settings.language);
            screens->setFont(settings.uiFont);
            screens->setTheme(settings.menuTheme);
            useCharset();
            hudPainter.reload();
            hudStale = true;
            if (whole) writeSettings(false);  // the next start opens with it
            else saveSettings();
            const std::string told = named.empty() ? "" : wanted + ": " + screens->translated("this config is in use now") + (stashed ? ". " + screens->translated("Changes you had not saved are kept in \"unsaved\"") : "");
            if (menu.open) menu.status = told;
            else if (!told.empty()) notifyLines.push_back({(SDL_GetTicksNS() - started) / 1e9, told});
            console.print(!named.empty() ? "settings of " + qw::lowerName(w[1]) + " (cfg_reset undo brings the last ones back)" : c == "cfg_discard" ? "back to what your cfg says" : undo ? "your settings are back" : "all settings at their defaults (cfg_reset undo brings yours back)");
        } else if (c == "cl_demospeed") {
            if (w.size() == 2) { const double v = qw::numberOf(w[1].c_str()); if (v >= 0.1 && v <= 16) demoSpeed = v; else console.print("cl_demospeed: 0.1-16"); }
            char b[40];
            std::snprintf(b, sizeof b, "cl_demospeed %g", demoSpeed);
            console.print(b);
        } else if (c == "demo_jump") {  // demo_jump +S / -S (relative) or S (absolute seconds)
            if (!demo || w.size() != 2) { console.print("usage: demo_jump [+|-]SECONDS (during a demo)"); return; }
            const double v = qw::numberOf(w[1].c_str());
            double target = w[1][0] == '+' || w[1][0] == '-' ? demo->time() + v : v;
            if (target < 0) target = 0;
            if (target < demo->time()) {  // back: reopen and run forward
                const double keep = demoSpeed;
                const bool paused = demo->paused();
                if (!openSource(demoFile)) return;
                demoSpeed = keep;
                demo->setPaused(paused);
            }
            const bool paused = demo->paused();
            demo->setPaused(false);
            while (demo->time() < target - 1e-3 && !demo->finished())
                if (!demo->advance(std::min(1.0, target - demo->time()))) break;
            demo->setPaused(paused);
            particles.reset();
            effects.reset();
            soundSeen = demo->parser().soundEventCount;  // no burst of the skipped sounds
            pickups = {};
            ownFrag.clear();
            tempSeen = demo->parser().tempEventCount;
            demo->takePrints();
        } else if (c == "qtvusers") {  // who is watching over QTV
            const qw::SvcParser* ps = session ? &session->parser() : demo ? &demo->parser() : nullptr;
            console.print("QTV viewers: " + std::to_string(ps ? ps->qtvUsers.size() : 0));
            if (ps) for (const auto& [id, who] : ps->qtvUsers) console.print("  " + qw::qwReadable(who));
        } else if (demo && demo->live() && (c == "say" || c == "say_team" || c == "say_game")) {  // the proxy passes it on
            if (blank(rest())) return;
            if (c == "say_team") console.print("There is no team on a QTV: say (who watches) or say_game (who plays too)");
            else demo->tell(c + " \"" + qw::funChars(rest(), true) + "\"");
        } else if (c == "cmd") {  // cmd ARGS: straight to the server
            if (session && session->active() && w.size() > 1) session->forward(rest());
        } else if (c == "messagemode" || c == "messagemode2" || c == "messagemodeqtvtogame") {  // chat line: the console opens with say / say_team typed
            console.open = true;
            console.write(c == "messagemodeqtvtogame" ? "say_game " : c == "messagemode" || (demo && demo->live()) ? "say " : "say_team ");
            swallowText = true;  // the key's own character
        } else if (c == "edit") {  // menu rows for text values: open the console with the command and its value typed
            console.open = true;
            console.write(rest() + (w.size() == 2 ? " " : ""));
        } else if (c == "fullscreen") { if (toggleWanted(settings.fullscreen)) act(qw::Menu::Action::ToggleFullscreen); }
        else if (c == "hud") { if (toggleWanted(settings.showHud)) act(qw::Menu::Action::ToggleHud); }
        else if (c == "vid_framebuffer_scale") {  // ezQuake: a factor (0.25 .. 2); QWNext keeps 25 .. 200 percent
            const std::string v = rest();
            char* end = nullptr;
            const double f = std::strtod(v.c_str(), &end);
            if (blank(v) || *end || !(f > 0)) console.print("vid_framebuffer_scale: use a factor such as 0.5");
            else {
                settings.renderScale = std::clamp(static_cast<int>(f * 100 + 0.5), qw::Settings::kScaleMin, qw::Settings::kScaleMax);
                r->setRenderScale(settings.renderScale);
                saveSettings();
                console.print("renderscale " + std::to_string(settings.renderScale));
            }
        }
        else if (c == "fov") {
            const std::string v = rest();
            if (!blank(v)) {
                if (qw::Settings::parseFov(v, settings.fov)) {
                    saveSettings();
                } else console.print("fov: use a number from 60 to 140");
            }
            console.print("fov " + std::to_string(settings.fov));
        }
        else if (c == "renderscale") {
            const std::string v = rest();
            if (!blank(v)) {
                if (qw::Settings::parseScale(v, settings.renderScale)) {
                    r->setRenderScale(settings.renderScale);
                    saveSettings();
                } else console.print("renderscale: use a number from 25 to 200");
            }
            console.print("renderscale " + std::to_string(settings.renderScale));
        }
        else if (c == "exec" || c == "serverexec") {  // a QWNext-syntax .cfg: each line runs as typed (qwnext/configs/, qwnext/, qw/, id1/ or the base folder)
            std::string text;
            bool found = false;
            if (w.size() == 2)
                for (const std::string& dir : {std::string(), utf8(qw::utf8Path(settingsPath).parent_path()) + "/", basedir + "/qwnext/configs/", basedir + "/qwnext/", basedir + "/qw/", basedir + "/id1/", basedir + "/"}) {
                    std::ifstream f(qw::utf8Path(dir + w[1]), std::ios::binary);
                    if (f) { text.assign(std::istreambuf_iterator<char>(f), {}); found = text.size() <= (1u << 20); break; }
                }
            if (!found && !cvarInt("cl_warnexec")) return;
            if (!found) console.print("exec: cannot read " + (w.size() > 1 ? w[1] : std::string("(file)")));
            else queueText(text, true);
        } else if (c == "importcfg") {  // ezQuake config.cfg: report first, "apply" runs the translated lines
            const bool apply = w.size() > 2 && w[2] == "apply";
            std::ifstream f(qw::utf8Path(w.size() > 1 ? w[1] : std::string()), std::ios::binary);
            std::string text;
            if (f) text.assign(std::istreambuf_iterator<char>(f), {});
            if (w.size() < 2 || w.size() > 3 || (w.size() == 3 && !apply)) console.print("usage: importcfg FILE [apply]");
            else if (!f || text.size() > (4u << 20)) console.print("importcfg: cannot read " + w[1] + " (up to 4 MiB)");
            else {
                const qw::CfgImport im = qw::importEzCfg(text, kCommands);
                for (const std::string& n : im.notes) console.print("  converted: " + n);
                std::string ign;
                for (size_t i = 0; i < im.ignored.size() && i < 12; ++i) ign += (i ? ", " : "") + im.ignored[i];
                console.print(std::to_string(im.commands.size()) + (apply ? " applied" : " to apply") + ", " + std::to_string(im.binds) + " binds to commands only the server may know, " +
                              std::to_string(im.execs) + " exec not read, " + std::to_string(im.aliases) + " aliases, " +
                              std::to_string(im.ignored.size()) + " variables ignored" + (ign.empty() ? "" : " (" + ign + (im.ignored.size() > 12 ? "...)" : ")")));
                for (const std::string& cmd : im.commands) {
                    if (apply) runCommand(qw::Console::split(cmd));
                    else console.print("  " + cmd);
                }
                if (!apply && !im.commands.empty()) console.print("nothing has changed yet: importcfg " + w[1] + " apply does it");
            }
        }
        else if (c == "volume" || c == "s_volume") {
            const std::string v = rest();
            if (!blank(v)) {
                if (qw::Settings::parseVolume(v, settings.volume)) { mixer.setVolume(settings.volume); saveSettings(); }
                else console.print("volume: use a number from 0 to 1");
            }
            char b[32];
            std::snprintf(b, sizeof b, "volume %.2f", settings.volume);
            console.print(b);
        }
        else if (c == "bind_broadcast" || c == "unbind_broadcast") {  // the keys while a broadcast is on screen; unbind: back to the first choice
            std::string k = w.size() > 1 ? w[1] : std::string();
            if (w.size() < 2) {
                for (const auto& a : qw::Settings::castActions()) console.print(settings.castKeys(a.cmd) + "  " + a.cmd);
                console.print("usage: bind_broadcast KEY [COMMAND] / unbind_broadcast KEY");
            } else if (!qw::Settings::keyName(k)) console.print(c + ": unknown key: " + w[1]);
            else if (c[0] == 'u') { settings.castBinds.erase(k); saveSettings(); }
            else if (w.size() == 2) console.print("bind_broadcast " + k + " \"" + settings.castLine(k) + "\"");
            else {
                std::string line;
                for (size_t i = 2; i < w.size(); ++i) line += (i > 2 ? " " : "") + w[i];
                settings.castBinds[k] = line;
                saveSettings();
            }
        }
        else if (c == "bind" || c == "unbind") {  // bind KEY [LINE]: no line shows the bind; LINE may hold "a; b"
            std::string k = w.size() > 1 ? w[1] : std::string();
            if (w.size() < 2 || (c == "unbind" && w.size() > 2)) console.print("usage: bind KEY [COMMAND] / unbind KEY");
            else if (!qw::Settings::keyName(k)) console.print(c + ": unknown key: " + w[1]);
            else if (c == "unbind") { settings.binds.erase(k); saveSettings(); }
            else if (w.size() == 2) {
                auto it = settings.binds.find(k);
                console.print(it == settings.binds.end() ? k + " is not bound" : "bind " + k + " \"" + it->second + "\"");
            } else {
                std::string line;
                for (size_t i = 2; i < w.size(); ++i) line += (i > 2 ? " " : "") + w[i];
                settings.binds[k] = line;
                saveSettings();
            }
        }
        else if (c == "scr_consize" || c == "scr_conalpha") {
            const std::string v = rest();
            if (!blank(v)) { if (qw::Settings::parseConsole(c, v, settings)) saveSettings(); else console.print(c + ": 0-1 (consize 0.1-1)"); }
            char b[48];
            std::snprintf(b, sizeof b, "%s %.2f", c.c_str(), (c == "scr_consize" ? settings.conSize : settings.conAlpha) / 100.0);
            console.print(b);
        } else if (settings.module.contains(c)) {
            const std::string v = rest();
            if (!blank(v)) { if (settings.setModule(c, v)) saveSettings(); else console.print(c + ": a number"); }
            console.print(c + " " + settings.module[c]);
        } else if (c == "scr_autoid") {
            const std::string v = rest();
            if (v.size() == 1 && v[0] >= '0' && v[0] <= '6') { settings.autoId = v[0] - '0'; saveSettings(); }
            else if (!blank(v)) console.print(c + ": 0 nothing, 1 names, 2 bars, 3 armor, 4 rocket launchers, 5 best weapon");
            console.print(c + " " + std::to_string(settings.autoId));
        } else if (c == "r_drawviewmodel") {
            if (w.size() > 1) { settings.drawViewModel = std::clamp(qw::realOf(w[1].c_str()), 0.0f, 1.0f); saveSettings(); }
            console.print("r_drawviewmodel " + qw::bobText(settings.drawViewModel));
        } else if (c == "cl_bob") {
            if (w.size() > 1) { settings.viewBob = qw::bobSize(w[1]); saveSettings(); }
            console.print("cl_bob " + qw::bobText(settings.viewBob));
        } else if (c == "show_fps" || c == "invertmouse" || c == "scr_clock" || c == "gl_simpleitems" || c == "cl_nolerp" || c == "r_dynamic" || c == "r_fullbright" || c == "r_bloom" || c == "r_colorlights" || c == "r_sky3d" || c == "sys_inactivesound" || c == "cl_run" || c == "cl_chasecam" || c == "r_fastsky" || c == "r_fastturb" || c == "show_speed" || c == "show_ping") {
            bool& b = c == "show_fps" ? settings.showFps : c == "invertmouse" ? settings.invertMouse : c == "scr_clock" ? settings.showClock
                    : c == "gl_simpleitems" ? settings.simpleItems : c == "cl_nolerp" ? settings.noLerp : c == "r_dynamic" ? settings.dynamicLights : c == "r_fullbright" ? settings.fullbright
                    : c == "r_bloom" ? settings.bloom : c == "r_colorlights" ? settings.colorLights : c == "r_sky3d" ? settings.sky3d : c == "sys_inactivesound" ? settings.inactiveSound
                    : c == "cl_run" ? settings.alwaysRun
                    : c == "cl_chasecam" ? settings.chaseCam
                    : c == "r_fastsky" ? settings.fastSky
                    : c == "r_fastturb" ? settings.fastTurb
                    : c == "show_speed" ? settings.showSpeed
                    : settings.showPing;
            if (toggleWanted(b)) { b = !b; saveSettings(); }
            console.print(c + (b ? " 1" : " 0"));
        } else if (c == "r_newart" || settings.newArt(c)) {  // all four at once, or one
            const std::string v = rest();
            bool set = false;
            for (const char* k : {"r_newart_world", "r_newart_weapons", "r_newart_items", "r_newart_players"})
                if (c == "r_newart" || c == k) set = settings.setNewArt(k, v) || set;
            if (set) saveSettings();
            else if (!blank(v)) console.print(c + ": 0 (Quake's art), 1 (QWNext), 3 (nQuake), 4 (camQuake) 5 (remaster: Quake's own models with new pictures) or, r_newart_world only, 6 (competitive)");
            for (const char* k : {"r_newart_world", "r_newart_weapons", "r_newart_items", "r_newart_players"}) console.print(k + (" " + std::to_string(*settings.newArt(k))));
        } else if (c == "weapon_skin") {  // weapon_skin rl moderno
            const std::string v = rest();
            if (!blank(v)) {
                if (settings.setWeaponSkin(v)) saveSettings();
                else console.print("weapon_skin WEAPON SKIN: axe, sg, ssg, ng, sng, gl, rl or lg; qwnext = ours, quake = the original");
            }
            for (const qw::WeaponSet& w : qw::weapons()) {
                std::string line = std::string(w.id) + " " + (settings.weaponSkins.contains(w.id) ? settings.weaponSkins.at(w.id) : "qwnext") + "  (qwnext quake";
                for (const qw::WeaponSkin& s : skins)
                    if (s.weapon == w.id) line += " " + s.id;
                console.print(line + ")");
            }
        } else if (c == "model_art") {  // what the museum writes: one model with a look of its own
            const std::string v = rest();
            if (v == "off" ? (settings.modelArt.clear(), true) : settings.setModelArt(v)) saveSettings();
            else console.print("model_art MODEL quake | faithful | nquake | camquake | remastered | off   (v_axe, s_spike, armor...); model_art off forgets them all");
            for (const auto& [n, a] : settings.modelArt) console.print("  " + n + (a == 0 ? " quake" : a == 1 ? " remastered" : a == 4 ? " camquake" : a == 5 ? " faithful" : " nquake"));
        } else if (c == "gl_simpleitems_size") {
            const float v = qw::realOf(rest().c_str());
            if (v >= 1 && std::isfinite(v)) { settings.simpleSize = std::min(v, 16.0f); saveSettings(); }
            console.print("gl_simpleitems_size " + std::to_string(static_cast<int>(settings.simpleSize)));
        } else if (c == "hud_preset") {  // a ready HUD; the player's own one is kept beside the cfg and comes back with "mine"
            const std::string v = qw::lowerName(rest()), now = cvar("hud_ready").value_or("");
            const auto file = qw::utf8Path(settingsPath).parent_path() / "hud-mine.cfg";
            const auto ready = qw::hudPreset(v);
            std::error_code ec;
            const auto clear = [&] { settings.vars.eraseIf([](const auto& kv) { return qw::hudElementKey(kv.first); }); };
            if (v == "mine") {
                if (now.empty() || !std::filesystem::exists(file, ec)) { console.print("hud_preset: this is already your own HUD"); return; }
                clear();
                settings = qw::Settings::load(utf8(file), settings);
                settings.vars.erase("hud_ready");
            } else if (const std::string style = qw::hudPresetStyle(v); !style.empty()) {
                if (now.empty()) {
                    std::filesystem::rename(file, std::filesystem::path(file).replace_filename("hud-mine-before.cfg"), ec);  // one made in the editor comes over it
                    std::ofstream f(file, std::ios::binary);
                    f << settings.partOf("hud") << "hud_style " << settings.hudStyle << "\n";
                    f.close();
                    if (!f) { console.print("hud_preset: could not keep a copy of your HUD, nothing changed"); return; }
                }
                if (style == "ezquake") {  // "ezquake" itself: every element where ezQuake puts it
                    clear();
                    for (const auto& [k, x] : ready) settings.vars[k] = x;
                }
                settings.hudStyle = style;
                settings.vars["hud_ready"] = v;
            } else {
                console.print("hud_preset arena | edge | core | corners | strip | focus | league | plates | bar | remaster | original | ezquake | mine" + (now.empty() ? std::string() : "   now: " + now));
                return;
            }
            hudStale = true;
            settings.showHud = true;
            saveSettings();
        } else if (c == "hud_style") {
            if (const std::string v = rest(); qw::Settings::bareHud(v) || v == "placas" || v == "league" || v == "simples" || v == "remaster" || v == "original" || v == "ezquake") { settings.hudStyle = v; saveSettings(); }
            else if (!blank(v)) console.print("hud_style: arena, edge or core (numbers, bars and the names of the weapons), placas (plates), league (flat panels), simples (simple), remaster (Quake's bar repainted), original or ezquake");
            console.print("hud_style " + settings.hudStyle);
        } else if (c == "gl_consolefont") {
            const std::string v = rest();
            if (!blank(v)) {
                if (v == "off" || qw::loadCharset(*vfs, v)) { settings.charset = v; saveSettings(); useCharset(); hudPainter.reload(); }
                else console.print("gl_consolefont: cannot find textures/charsets/" + v);
            }
            console.print("gl_consolefont " + settings.charset);
        } else if (c == "ruleset") {
            const std::string v = rest();
            if (!blank(v)) {
                if (session) console.print("ruleset: changes only while off a server");  // as in ezQuake
                else if (std::count(qw::rulesetNames().begin(), qw::rulesetNames().end(), v)) { settings.ruleset = v; saveSettings(); }
                else console.print("ruleset: default, smackdown, smackdrive, thunderdome, qcon or mtfl");
            }
            console.print("ruleset " + settings.ruleset);
        } else if (c == "cl_fakeshaft") {
            const std::string v = rest();
            if (!blank(v)) {
                char* e = nullptr;
                const float f = std::strtof(v.c_str(), &e);
                if (e != v.c_str() && !*e && f >= 0 && f <= 1) { settings.fakeShaft = f; saveSettings(); }
                else console.print("cl_fakeshaft: 0 (beam where the server says) to 1 (beam follows the crosshair)");
            }
            char b[32];
            std::snprintf(b, sizeof b, "cl_fakeshaft %g", settings.fakeShaft);
            console.print(b);
        } else if (c == "m_pitch") {  // negative = inverted look
            const std::string v = rest();
            if (!blank(v)) {
                const float f = qw::realOf(v.c_str());
                if (std::fabs(f) >= 0.0001f && std::fabs(f) <= 1) { settings.invertMouse = f < 0; settings.mPitch = std::fabs(f); saveSettings(); }
                else console.print(c + ": value out of range");
            }
            char b[32];
            std::snprintf(b, sizeof b, "m_pitch %g", settings.invertMouse ? -settings.mPitch : settings.mPitch);
            console.print(b);
        } else if (c == "r_fsr") {
            const std::string v = rest();
            if (v == "0" || v == "1" || v == "2" || v == "3") {
                settings.fsr = v[0] - '0';
                r->setFsr(settings.fsr);
                saveSettings();
            } else if (!blank(v)) console.print("r_fsr: 0 = off, 1 = FSR 1, 2 = FSR 2, 3 = DLSS");
            console.print("r_fsr " + std::to_string(settings.fsr) + (settings.renderScale < 100 || settings.fsr != 1 ? "" : " (only acts with renderscale below 100)") + (settings.fsr == 3 && !r->dlssAvailable() ? ": this card or this build has no DLSS, FSR 2 takes its place" : ""));
        } else if (c == "r_lowlatency") {
            const std::string v = rest();
            if (v == "0" || v == "1" || v == "2") {
                settings.lowLatency = v[0] - '0';
                r->setLowLatency(timedemo ? 0 : settings.lowLatency);
                saveSettings();
            } else if (!blank(v)) console.print("r_lowlatency: 0 = off, 1 = less delay, with no measurable loss of frames, 2 = the least delay for many of them");
            console.print("r_lowlatency " + std::to_string(settings.lowLatency) + (settings.lowLatency && r->lowLatencyAvailable() ? " (with AMD Anti-Lag 2)" : ""));
        } else if (c == "r_msaa" || c == "r_anisotropy") {
            const bool ms = c == "r_msaa";
            int& now = ms ? settings.msaa : settings.anisotropy;
            const std::string v = rest();
            if (!blank(v)) { if (qw::Settings::parsePower(v, ms ? 8 : 16, now)) saveSettings(); else console.print(ms ? "r_msaa: 0, 2, 4, 8" : "r_anisotropy: 1, 2, 4, 8, 16"); }
            console.print(c + " " + std::to_string(now));
        } else if (int* rgb = settings.mapColor(c)) {
            const std::string v = rest();
            if (!blank(v)) { if (qw::Settings::parseRgb(v, *rgb)) saveSettings(); else console.print(c + ": R G B (0-255) or off"); }
            console.print(c + " " + qw::Settings::rgbText(*rgb));
        } else if (c == "v_contentblend") {
            const std::string v = rest();
            char* e = nullptr;
            const float f = std::strtof(v.c_str(), &e);
            if (!blank(v)) { if (!*e && f >= 0 && f <= 1) { settings.contentBlend = static_cast<int>(f * 100 + 0.5f); saveSettings(); } else console.print("v_contentblend: 0-1"); }
            char b[32];
            std::snprintf(b, sizeof b, "v_contentblend %.2f", settings.contentBlend / 100.0);
            console.print(b);
        } else if (c == "r_wateralpha") {
            const std::string v = rest();
            if (!blank(v)) { if (qw::Settings::parseWaterAlpha(v, settings.waterAlpha)) saveSettings(); else console.print("r_wateralpha: 0.1-1"); }
            char b[32];
            std::snprintf(b, sizeof b, "r_wateralpha %.2f", settings.waterAlpha / 100.0);
            console.print(b);
        } else if (c == "r_particles") {  // 0 off, 1 Quake's squares, 2 QWNext effects
            const std::string v = rest();
            if (v.size() == 1 && v[0] >= '0' && v[0] <= '2') { settings.particles = v[0] - '0'; saveSettings(); }
            else if (!blank(v)) console.print("r_particles: 0-2");
            console.print("r_particles " + std::to_string(settings.particles));
        } else if (c == "crosshairsize") {  // times its own size
            const std::string v = rest();
            if (const float f = qw::realOf(v.c_str()); f >= 0.1f && f <= 20) { settings.crossSize = f; saveSettings(); }
            else if (!blank(v)) console.print("crosshairsize: 0.1-20");
            char b[32];
            std::snprintf(b, sizeof b, "crosshairsize %g", settings.crossSize);
            console.print(b);
        } else if (c == "crosshaircolor") {  // 0 white, 1 red, 2 green, 3 yellow, 4 cyan, 5 pink
            const std::string v = rest();
            if (const int n = qw::Settings::crossColorOf(v); n >= 0) { settings.crossColor = n; saveSettings(); }
            else if (!blank(v)) console.print("crosshaircolor: 0-5, R G B (0-255)");
            console.print("crosshaircolor " + qw::Settings::crossColorText(settings.crossColor));
        } else if (c == "cl_maxfps" || c == "crosshair") {
            const std::string v = rest();
            int& n = c == "cl_maxfps" ? settings.maxFps : settings.crosshair;
            if (!blank(v)) {
                int t = n;
                const bool ok = c == "cl_maxfps" ? qw::Settings::parseMaxFps(v, t) : (v.size() == 1 && v[0] >= '0' && v[0] <= '3' && (t = v[0] - '0', true));
                if (ok) { n = t; saveSettings(); }
                else console.print(c == "cl_maxfps" ? "cl_maxfps: 0 (no limit) or 30-10000" : "crosshair: 0-3");
            }
            console.print(c + " " + std::to_string(n));
        } else if (c == "noskins") {
            if (toggleWanted(settings.noSkins)) { settings.noSkins = !settings.noSkins; saveSettings(); }
            console.print(std::string("noskins ") + (settings.noSkins ? "1" : "0"));
        }
        else if (c == "teamskin" || c == "enemyskin") {
            std::string& v = c == "teamskin" ? settings.teamSkin : settings.enemySkin;
            if (w.size() > 1) {
                const std::string n = w[1] == "off" ? std::string() : qw::safeSkinName(w[1]);
                if (n.empty() && w[1] != "off" && !w[1].empty()) console.print(c + ": invalid name (letters, digits, - _ .)");
                else { v = n; saveSettings(); }
            }
            console.print(c + " " + (v.empty() ? "off" : v));
        }
        else if (c == "teamcolor" || c == "enemycolor") {
            int& v = c == "teamcolor" ? settings.teamColor : settings.enemyColor;
            const std::string a = rest();
            if (!blank(a)) {
                if (qw::Settings::parseColors(a, v)) saveSettings();
                else console.print(c + ": use off or TOP BOTTOM (0 to 34)");
            }
            console.print(c + " " + qw::Settings::colorsText(v));
        }
        else if (c == "vsync") {
            if (toggleWanted(settings.vsync)) act(qw::Menu::Action::ToggleVsync);
            console.print(std::string("vsync ") + (settings.vsync ? "1" : "0"));
        }
        else if (c == "servers") {
            menu.open = true;
            screens->setPage("servers");
            console.open = false;
            screens->showConsole(console);
        } else if (c == "clear") console.clear();
        else if (c == "quit") quit = true;
        else if (c == "gl_picmip" && !blank(rest())) runCommand({"gl_miptexlevel", std::to_string(std::clamp(std::atoi(rest().c_str()), 0, 3))});
        else if (const auto same = kSameHere.find(c); same != kSameHere.end()) {  // an ezQuake graphics name in the player's own aliases
            const std::string v = rest(), now = valueOf(same->second).value_or("");
            if (blank(v)) console.print(c + ": here it is " + same->second + " " + now);
            else if (const bool on = qw::numberOf(v.c_str()) != 0; same->second == "r_anisotropy") {
                int n = 1;
                while (n * 2 <= std::min(std::atoi(v.c_str()), 16)) n *= 2;
                runCommand({"r_anisotropy", std::to_string(n)});
            } else if (on != (now != "0")) runCommand({same->second, on ? "1" : "0"});  // the look chosen here stays when it is on already
        } else if (qw::graphicsName(c)) {
            // ezQuake's, with no use here: not a word for the server, where a handful at once counts as flooding
            if (w.size() < 2) console.print(c + ": a setting of ezQuake that QWNext does not have");
        } else if (session && session->active()) {  // Cmd_ForwardToServer: say, say_team, ready, join... go to the server
            std::string r = rest();  // chat goes quoted, as ezQuake sends it; the server strips the quotes
            if (c == "say" || c == "say_team") {
                if (const std::string fake = cvar("cl_fakename").value_or(""); c == "say_team" && !fake.empty()) r = "$\\" + fake + cvar("cl_fakename_suffix").value_or("") + r;
                r = qw::funChars(team.letters(r), true);
                if (c == "say_team" && team.silent) return;  // nothing taken, nothing in sight: nothing to say
                if (cvarInt("cl_floodprot")) {
                    const double now = static_cast<double>(SDL_GetTicks()) / 1000;
                    if (const double wait = flood.wait(now, cvarInt("cl_fp_messages"), cvarFloat("cl_fp_persecond")); wait > 0) {
                        console.print("Not sent, too many messages: wait " + qw::numberText(std::ceil(wait)) + " s");
                        return;
                    }
                    flood.sent(now);
                }
                if (const std::string plain = qw::withoutColors(r); c == "say_team" && cvarInt("cl_sayfilter_sendboth") && plain != r) {  // once for each filter
                    session->forward(c + " \"" + qw::withMark(r, 'c') + "\"");
                    flood.sent(static_cast<double>(SDL_GetTicks()) / 1000);
                    r = qw::withMark(plain, 'u');
                } else if (cvarInt("cl_sayfilter_coloredtext")) r = plain;
            }
            session->forward(blank(r) ? w[0] : (c == "say" || c == "say_team") ? w[0] + " \"" + r + "\"" : w[0] + " " + r);
        } else console.print("unknown command: " + c + " (help lists the commands)");
    };
    auto wantedScale = [&](int ph) {
        const double wanted = qw::numberOf(cvar("vid_conscale").value_or("0").c_str());
        return wanted > 0 ? std::clamp(wanted, 0.5, 20.0) : std::max(ph / 432.0, 0.5);
    };
    // hud_style ezquake: what the elements show, then their quads, under the menus.
    const auto walking = [&](const qw::SvcParser& ps, int who) {  // the velocity of who is watched
        const auto& state = ps.playerStates[static_cast<size_t>(who)];
        const auto pose = motion.player(who, state);  // MVD carries positions instead of velocity
        const float* v = playing() ? own.velocity : ps.mvd ? pose.velocity : state.velocity;
        return std::array<float, 3>{v[0], v[1], v[2]};
    };
    struct MatchClock {
        int limit = 0, gone = 0;  // seconds
        std::string status;       // KTX's, in small letters
        bool waiting() const { return status == "standby" || status == "countdown"; }
    };
    // From KTX's "status": set again by every change of it, so it is right to the second from then on.
    const auto matchClock = [&](const qw::SvcParser& ps) {
        const auto info = [&](const char* k) { const auto it = ps.serverinfo.find(k); return it == ps.serverinfo.end() ? std::string() : qw::qwReadable(it->second); };
        MatchClock m;
        m.status = qw::lowerName(info("status"));
        m.limit = std::max(std::atoi(info("timelimit").c_str()), 0) * 60;
        if (m.status != ezSeen.status || ps.now < ezSeen.matchStart) {
            if (const int left = std::atoi(m.status.c_str()); m.status.find("min left") != std::string::npos) ezSeen.matchStart = ps.now - std::max(m.limit - left * 60, 0);
            else ezSeen.matchStart = m.status.empty() ? 0 : ps.now;
            ezSeen.status = m.status;
        }
        m.gone = static_cast<int>((session ? session->clock() : ps.now) - ezSeen.matchStart);
        return m;
    };
    // hud_teamholdbar, hud_teamholdinfo: who holds the map and its items. Empty unless everybody is known and there are two sides.
    qw::MapControl mapControl;
    struct Holding {
        std::vector<qw::EzHudState::Hold> rows;  // the map, then the items
        std::array<std::string, 2> names;
        std::array<int, 2> colors{};             // Quake's
        std::vector<std::string> css;            // of each row
    };
    auto holding = [&](bool items) {
        Holding h;
        if (!parser() || !parser()->mvd || playing()) return h;
        const qw::SvcParser& ps = *parser();
        std::vector<std::vector<qw::Watched>> sides;
        for (auto& [name, players] : castTeams()) sides.push_back(std::move(players));
        const bool duel = sides.size() == 1 && sides[0].size() == 2;
        if (duel) sides = {{sides[0][0]}, {sides[0][1]}};
        if (sides.size() != 2) return h;
        if (duel && sides[0][0].slot > sides[1][0].slot) std::swap(sides[0], sides[1]);
        std::vector<qw::MapControl::Body> bodies;
        for (size_t k = 0; k < 2; k++) {
            const auto slot = static_cast<size_t>(sides[k][0].slot);
            h.names[k] = duel ? qw::infoStr(ps.players[slot].userinfo, "name") : sides[k][0].team;
            h.colors[k] = qw::topOf(qw::playerColors(ps.players[slot].userinfo));
            for (const qw::Watched& w : sides[k]) {
                const auto at = static_cast<size_t>(w.slot);
                const auto& o = ps.playerStates[at].origin;
                if (ps.playerStats[at][0] > 0 && qw::playerCurrent(ps, w.slot)) bodies.push_back({static_cast<int>(k), {o[0], o[1], o[2]}});
            }
        }
        mapControl.update(std::to_string(ps.servercount) + (assets ? assets->map() : "") + "\n" + h.names[0] + "\n" + h.names[1], bodies, ps.now);
        h.rows.push_back({"", qw::heldShare(mapControl.held())});
        h.css.emplace_back();
        if (!items) return h;
        // Each kind asked for, in that order; two of the same kind are two rows.
        std::istringstream in(qw::lowerName(cvar("hud_teamholdinfo_itemfilter").value_or("")));
        std::set<std::string> done;
        for (std::string key; in >> key;) {
            if (key == "mega") key = "mh";
            if (!done.insert(key).second) continue;
            for (const qw::ItemKind& kind : qw::kItemKinds) {
                if (key != kind.key || !kind.model) continue;
                for (const auto& b : ps.baselines) {
                    if (b.modelindex < 1 || static_cast<size_t>(b.modelindex) >= ps.models.size() || b.skinnum != kind.skin || ps.models[static_cast<size_t>(b.modelindex)] != kind.model || h.rows.size() > 16) continue;
                    std::string name = key;
                    for (char& c : name) if (c >= 'a' && c <= 'z') c = static_cast<char>(c - 32);
                    h.rows.push_back({name, qw::heldShare(mapControl.around({b.origin[0], b.origin[1], b.origin[2]}))});
                    h.css.emplace_back(kind.css);
                }
            }
        }
        return h;
    };

    auto drawEzHud = [&](qw::Overlay& overlay, qw::HudState& hs, double wall, int pw, int ph) {
        if (settings.hudStyle != "ezquake" || !settings.showHud || hs.cast.on) { pickups = {}; return; }
        const std::string folder = cvar("hud_pictures").value_or("wad");
        if (hudStale) {
            ezHud.configure(cvar);
            if (folder != hudFolder) hudPainter.reload();
            hudFolder = folder;
        }
        hudScale = static_cast<float>(wantedScale(ph));
        const qw::SvcParser& ps = *parser();
        const int who = playing() ? ps.playernum : scene.tracked;
        if (const bool ask = ezHud.shown("weaponstats"); session && session->active() && ask != weaponStatsAsked && !settings.info.contains("wpsx")) {
            weaponStatsAsked = ask;
            session->forward(std::string("setinfo \"wpsx\" \"") + (ask ? "1\"" : "\""));
        }
        const int conLine = console.open ? static_cast<int>(static_cast<float>(ph) * static_cast<float>(settings.conSize) / 100 / hudScale) : 0;
        const bool late = wall - ezSeen.at > 0.02 || wall < ezSeen.at;
        if (hudStale || hudEditing != hudWasEditing || late || who != ezSeen.slot || ps.spectator != ezState.spectator || (demo != nullptr) != ezState.demo ||
            ps.lastSequence != ezSeen.sequence || conLine != ezState.console || hs.scores != ezState.hidden) {
            if (who != ezSeen.slot || !ezState.player) {  // somebody else: nothing was lost or just taken
                ezSeen.slot = who;
                ezSeen.health = ps.stats[0]; ezSeen.armor = ps.stats[4]; ezSeen.items = ps.stats[15];
                ezSeen.lostHealthUntil = ezSeen.lostArmorUntil = 0;
                ezSeen.since.fill(-9);
            }
            qw::EzHudState s;
            s.width = static_cast<int>(static_cast<float>(pw) / hudScale);
            s.height = static_cast<int>(static_cast<float>(ph) / hudScale);
            s.console = conLine;
            s.hidden = hs.scores;
            s.ourTeam = cvarInt("hud_team") != 3;
            const auto& st = ps.stats;
            s.player = playing() || (who >= 0 && (st[0] != 0 || st[15] != 0));
            s.health = st[0]; s.armor = st[4]; s.ammo = st[3]; s.items = st[15]; s.active = st[10];
            s.counts = {st[6], st[7], st[8], st[9]};
            s.pain = hs.pain;
            const auto lose = [&](int now, int& before, int& lost, int& fade, double& until, const char* element) {
                const double keep = 2 * std::clamp(qw::numberOf(cvar(std::string("hud_") + element + "_duration").value_or("0.8").c_str()), 0.05, 30.0);
                if (until > wall + keep) until = 0;
                if (now < before && before > 0) { lost = (until > wall ? lost : 0) + before - std::max(now, 0); until = wall + keep; }
                before = now;
                fade = static_cast<int>(std::clamp(until - wall, 0.0, 1.0) * 16 + 0.99);
            };
            s.lostHealth = ezState.lostHealth; s.lostArmor = ezState.lostArmor;
            lose(st[0], ezSeen.health, s.lostHealth, s.healthFade, ezSeen.lostHealthUntil, "healthdamage");
            lose(st[4], ezSeen.armor, s.lostArmor, s.armorFade, ezSeen.lostArmorUntil, "armordamage");
            for (size_t k = 0; k < 7; k++) {
                if (st[15] & ~ezSeen.items & 1 << k) ezSeen.since[k] = wall;
                if (const double t = wall - ezSeen.since[k]; t >= 0 && t < 1) s.flash[k] = static_cast<int>(t * 10) % 5;
            }
            ezSeen.items = st[15];
            const auto info = [&](const char* k) { const auto it = ps.serverinfo.find(k); return it == ps.serverinfo.end() ? std::string() : qw::qwReadable(it->second); };
            const MatchClock match = matchClock(ps);
            s.timeLimit = match.limit;
            s.standby = match.waiting();
            s.keys = playing() ? play.attack | play.forward << 1 | play.jump << 2 | play.moveleft << 3 | play.back << 4 | play.moveright << 5 : -1;
            const double moment = session ? session->clock() : ps.now;
            s.gameTime = match.gone;
            s.demoTime = demo ? static_cast<int>(demo->time()) : -1;
            s.connected = static_cast<int>(moment);
            s.uptime = static_cast<int>(wall);
            s.clock = static_cast<long long>(std::time(nullptr));
            s.blink = std::fmod(wall, 1.0) >= 0.5;
            s.fps = ezSeen.fps; s.minFps = ezSeen.minFps;
            if (ezHud.shown("frametime")) s.frameTime = ezSeen.frameTime, s.slowestFrame = ezSeen.slowest;
            if (wall < centerUntil && ezHud.shown("centerprint")) s.center = ps.centerprint;
            if (s.standby && wall < votedUntil && (ps.models.size() < 2 || ps.models[1] != "maps/" + votedMap + ".bsp")) s.mapVote = votedMap;  // not once we are there
            if (who >= 0 && ezHud.shown("weaponstats"))
                for (size_t k = 0; k < s.weapons.size(); k++) {
                    const auto& x = ps.weaponStats[static_cast<size_t>(who)][k];
                    s.weapons[k] = {x.attacks, x.hits};
                }
            s.demo = demo != nullptr;
            s.spectator = ps.spectator;
            s.network = session && session->active();
            if (ezHud.shown("speed") && who >= 0 && (playing() || qw::playerCurrent(ps, who))) {
                const auto v = walking(ps, who);
                s.speed = static_cast<int>(std::hypot(v[0], v[1]) + .5f);
                s.speed3d = static_cast<int>(std::hypot(v[0], v[1], v[2]) + .5f);
            }
            const bool observing = !playing() && (s.demo || s.spectator);
            const bool hasStats = observing && who >= 0 && (ps.mvd || who == ps.playernum || (session && ps.spectator));
            s.elapsed = pickups.update(hasStats ? who : -1, ps.mvd && hasStats ? ps.playerStats[static_cast<size_t>(who)][15] : st[15], ps.servercount, ps.now);
            if (fragSlot != who || wall < fragAt) ownFrag.clear();
            if (!ownFrag.empty() && wall - fragAt < cvarFloat("hud_ownfrags_timeout")) s.ownFrag = ownFrag;
            if (ezHud.shown("tracker"))
                for (const auto& k : hs.kills) {
                    s.tracker.push_back(k.killer + (k.weapon.empty() ? " > " : " [" + k.weapon + "] ") + k.victim);
                }
            if (ezHud.shown("notify")) s.notify = hs.notify;
            if (session) {
                const qw::NetTimes n = session->net();
                static double read = -1;  // once a second, or nobody could read it
                static qw::NetTimes shown;
                if (wall - read >= 1 || wall < read) read = wall, shown = n;
                s.ping = static_cast<int>(shown.average + 0.5f); s.minPing = static_cast<int>(shown.least + 0.5f); s.maxPing = static_cast<int>(shown.most + 0.5f);
                s.jitter = static_cast<int>(shown.deviation * 10 + 0.5f);
                s.loss = shown.loss;
                s.netProblem = n.stuck;
            }
            if (demo && demo->items().takenCount && ezHud.shown("itemsclock")) {
                s.dueKnown = true;
                const std::string style = cvar("hud_itemsclock_style").value_or("0"), filter = " " + qw::lowerName(cvar("hud_itemsclock_filter").value_or("")) + " ";
                for (const auto& e : demo->items().due(ps.now, cvarFloat("hud_itemsclock_timelimit"))) {
                    const qw::ItemKind& kind = qw::kItemKinds[e.kind];
                    if (filter.find(std::string(" ") + kind.key + " ") != std::string::npos || (e.pack && !cvarInt("hud_itemsclock_backpacks"))) continue;
                    qw::EzHudState::Due d{kind.name, qw::funChars(team.location(e.at), false)};
                    if (style == "1" || style == "4") {
                        d.name = cvar(std::string("tp_name_") + kind.key).value_or(kind.key);
                        std::erase_if(d.name, [](char c) { return c == '{' || c == '}'; });
                    }
                    if (e.from >= 0) d.by = qw::infoStr(ps.players[static_cast<size_t>(e.from)].userinfo, "name");
                    d.pack = e.pack;
                    d.left = static_cast<int>(std::floor(e.due - ps.now)) + 1;
                    s.due.push_back(std::move(d));
                }
            }
            const std::string mine = who >= 0 ? qw::infoStr(ps.players[static_cast<size_t>(who)].userinfo, "team") : std::string();
            s.tracking = !playing() && who >= 0;
            if (who >= 0) s.name = qw::infoStr(ps.players[static_cast<size_t>(who)].userinfo, "name");
            s.team = mine;
            const std::string tp = info("teamplay");
            const bool radar = observing && ezHud.shown("radar");
            for (int k = 0; k < qw::kMaxClients; k++) {
                const qw::PlayerInfo& pi = ps.players[static_cast<size_t>(k)];
                const std::string name = qw::infoStr(pi.userinfo, "name");
                if (name.empty() || pi.userinfo.find("\\*spectator\\1") != std::string::npos) continue;
                const int c = qw::playerColors(pi.userinfo);
                const auto rgb = [&](int n) { return static_cast<uint32_t>(std::strtoul(colorCss(n).c_str() + 1, nullptr, 16)); };
                const std::string on = qw::infoStr(pi.userinfo, "team");
                s.players.push_back({name, pi.frags, k == who, rgb(qw::topOf(c)), rgb(qw::bottomOf(c)), on});
                const bool told = ps.mvd && !playing();
                const auto& own = ps.playerStats[static_cast<size_t>(k)];
                if (told) s.players.back().items = own[15], s.players.back().health = own[0], s.players.back().armor = own[4];
                const int launcher = told && own[0] > 0 && own[15] & 32;
                if (radar && qw::playerCurrent(ps, k)) {
                    const auto& p = ps.playerStates[static_cast<size_t>(k)];
                    s.radar.push_back({p.origin[0], p.origin[1], rgb(qw::bottomOf(c)), k == who});
                }
                auto t = std::find_if(s.teams.begin(), s.teams.end(), [&](const auto& x) { return x.name == on; });
                if (t == s.teams.end()) s.teams.push_back({on, pi.frags, on == mine && who >= 0, rgb(qw::topOf(c)), rgb(qw::bottomOf(c)), on, 0, 0, 0, launcher});
                else t->frags += pi.frags, t->launchers += launcher;
                const qw::SvcParser::TeamInfo& live = ps.teamInfo[static_cast<size_t>(k)];
                qw::EzHudState::Mate m{name, on};
                m.enemy = on != mine;
                m.self = k == who;
                if (ps.mvd) {
                    const auto& x = ps.playerStats[static_cast<size_t>(k)];
                    m.items = x[15]; m.health = x[0]; m.armor = x[4];
                    m.counts = {x[6], x[7], x[8], x[9]};
                    m.place = qw::funChars(team.location(ps.playerStates[static_cast<size_t>(k)].origin), false);
                } else if (ps.now - live.when < 5) {
                    if (!live.nick.empty()) m.name = live.nick;
                    m.items = live.items; m.health = live.health; m.armor = live.armor;
                    m.counts = live.counts;
                    m.place = qw::funChars(team.location(live.at), false);
                } else continue;
                s.mates.push_back(std::move(m));
            }
            s.teamplay = !tp.empty() && tp != "0" && s.teams.size() >= 2;
            const auto best = [](const auto& a, const auto& b) { return a.frags > b.frags; };
            std::stable_sort(s.players.begin(), s.players.end(), best);
            std::stable_sort(s.teams.begin(), s.teams.end(), best);
            s.watching = ps.mvd && !playing();
            if (const bool items = ezHud.shown("teamholdinfo"); items || ezHud.shown("teamholdbar")) {
                Holding h = holding(items);
                s.hold = std::move(h.rows);
                s.holdNames = h.names;
                for (size_t k = 0; k < 2; k++) s.holdColours[k] = static_cast<uint32_t>(std::strtoul(colorCss(h.colors[k]).c_str() + 1, nullptr, 16));
            }
            if (hudStale || hudEditing != hudWasEditing || !(s == ezState)) ezHud.build(s, hudEditing);
            ezState = std::move(s);
            ezSeen.sequence = ps.lastSequence;
            ezSeen.at = wall;
            hudStale = false;
            hudWasEditing = hudEditing;
        }
        if (ezHud.box("speed")) hs.speed.clear();
        if (ezHud.box("centerprint") && hs.center == centerText) hs.center.clear();
        if (ezHud.box("tracker")) hs.kills.clear();
        if (ezHud.shown("notify")) hs.notify.clear();
        hudPainter.draw(overlay, ezHud.quads, hudScale);
        if (hudEditing && !menu.open) qw::drawHudEdit(overlay, ezHud, hudEdit, hudScale, pw, ph, screens->color());
    };
    // Cbuf_Execute: until the buffer is empty or a "wait".
    runCommands = [&] {
        running = true;
        for (int left = 50000; !commands.empty() && !waiting; --left) {
            if (!left || commands.size() > 100000) {
                console.print("too many commands at once: does an alias call itself?");
                commands.clear();
                break;
            }
            std::string line = std::move(commands.front());
            commands.pop_front();
            team.silent = false;
            if (line.find('$') != std::string::npos) {
                std::optional<std::map<std::string, std::string>> all;
                line = qw::expandNames(line, [&](const std::string& n) -> std::optional<std::string> {
                    if (auto v = macro(n)) return v;
                    if (auto v = cvar(n)) return v;
                    if (!all) all = settings.cvars();
                    const auto it = all->find(n);
                    return it == all->end() ? std::nullopt : std::optional(it->second);
                });
            }
            std::vector<std::string> w = qw::Console::split(line);
            if (w.empty()) continue;
            w[0] = qw::lowerName(w[0]);
            runCommand(w);
        }
        running = false;
    };
    // The line a key runs: the user's bind, else (only while playing) the QW default keys.
    // A release counts even while a map signs on (a portal walked into with W held), else the button would stay down.
    // A broadcast has keys of its own (viewer_keys), so that nobody changes configs to go from playing to showing. What a
    // press ran is kept: its release belongs to it, whichever side is on screen by then.
    std::map<std::string, std::string> castHeld;
    auto castKeys = [&] { return watching() && (casting || castAsked || castHud()) && cvarInt("viewer_keys") != 0; };
    std::function<const std::string*(const std::string&, bool)> bindFor;
    auto gameBind = [&](const std::string& key, bool release) -> const std::string* {
        if (auto b = settings.binds.find(key); b != settings.binds.end()) return &b->second;
        const auto& kPlayKeys = qw::Settings::defaultBinds();
        if (!playing() && !release && (!watching() || (demo && !demo->live() && key == "space"))) return nullptr;  // Space pauses a demo; on QTV it is the next player
        auto d = kPlayKeys.find(key);
        if (d == kPlayKeys.end()) return nullptr;
        for (const auto& [k, line] : settings.binds)  // a command the user moved to another key leaves its default key
            if (line == d->second) return nullptr;
        return &d->second;
    };
    std::string castNow;
    bindFor = [&](const std::string& key, bool release) -> const std::string* {
        if (key.empty()) return nullptr;
        if (release) {
            const auto held = castHeld.find(key);
            if (held == castHeld.end()) return gameBind(key, true);
            castNow = held->second;
            castHeld.erase(held);
            return &castNow;
        }
        if (!castKeys()) return gameBind(key, false);
        if (const std::string* l = flying ? gameBind(key, false) : nullptr; l && (*l)[0] == '+') return l;  // the free camera flies with the keys of the game
        castNow = settings.castLine(key);
        if (castNow.empty() && !settings.castBinds.contains(key) && (key == "mouse1" || (key == "space" && !(demo && !demo->live())))) castNow = "track next";
        castHeld[key] = castNow;
        return castNow.empty() ? nullptr : &castNow;  // nothing: Space and the arrows still serve a demo
    };
    auto runBind = [&](const std::string& line, bool down) {  // a press runs the line, a release the "-" of each "+"
        for (const std::string& st : qw::Console::statements(line)) {
            const size_t at = st.find_first_not_of(" \t");
            if (at == std::string::npos || (!down && st[at] != '+')) continue;
            runText(down ? st : "-" + st.substr(at + 1));
        }
    };
    const bool settingsLook = pageName == "settings" && !pageQuery.empty();  // only a capture: of a search, or of the section "tab-NAME"
    int settled = 0;  // frames since the search or the section was asked for
    bool settingsTabbed = false, settingsRebind = false;  // page selftest steps
    int configStep = 0;  // page selftest: how far the check of My configs is
    int settingsRebindWait = 0;  // page selftest: the Vídeo tab was clicked

    // --selftest: where a frame's time goes (main loop, UI, present), printed at the end.
    using Clock = std::chrono::steady_clock;
    double tLoop = 0, tUi = 0, tPresent = 0;
    for (const std::string& dir : {utf8(qw::utf8Path(settingsPath).parent_path()) + "/", basedir + "/qwnext/configs/", basedir + "/qwnext/", basedir + "/qw/", basedir + "/"})  // autoexec.cfg, as Quake runs it after the config
        if (std::ifstream(qw::utf8Path(dir + "autoexec.cfg"))) { runText("exec \"" + dir + "autoexec.cfg\""); break; }
    if (!startLines.empty()) runText(startLines);
    if (const std::string first = qw::lowerName(cvar("cl_onload").value_or("menu")); !goodPending && !hasSource() && pageOut.empty() && first != "menu") {  // where the client opens
        if (first == "browser") screens->setPage("servers");
        else if (first == "demos") screens->setPage("demos");
        else if (first == "console") menu.open = false, console.open = true;
    }
#if defined(_WIN32) || (defined(__linux__) && defined(__x86_64__))  // the packages there are
    if (const auto program = qw::utf8Path(SDL_GetBasePath() ? SDL_GetBasePath() : ""); std::filesystem::exists(program / "qwnext" / "ui" / "rml" / "menu.rml")) {
        qw::removeOld(program);
        updater.emplace(program, updateUrl.empty() ? "https://github.com/tibazera/qwnext/releases/latest/download/" : updateUrl, QWNEXT_VERSION, runHidden);
        if (updatedTo.empty() && cvarInt("cl_update") && selftest <= 0 && !timedemo && pageOut.empty()) updater->check();
    }
#endif
    screens->setVersion(QWNEXT_VERSION, "", updater ? "" : "source");
    artReady = artDownload.installed() || (std::filesystem::is_regular_file(ownFolder / "textures/hud/painel.png") &&
        std::filesystem::is_regular_file(ownFolder / "textures/models/armor_0.png") &&
        std::filesystem::is_regular_file(ownFolder / "textures/undertow/fc_wall.png"));
    if (!artReady && selftest <= 0 && !timedemo && pageOut.empty()) {
        std::string choice;
        std::ifstream(artChoice) >> choice;
        artWanted = choice == "download";
        artDialog = choice.empty();
    }
    const auto followArt = [&] {
        const auto state = artDownload.poll();
        if (state == ArtState::Ready && !artReady && !hasSource()) {
            artReady = true;
            artWanted = false;
            assets.reset();
            hudPainter.reload();
            vfs = std::make_unique<qw::Vfs>(basedir, vfsGame);
            skins = qw::findSkins(*vfs);
            screens->setArsenal(skins, frags);
            refreshArt();
            figure.refresh();
            logo.refresh();
            mapsListed = false;
            menu.status = screens->translated("The new art is available on the next map.");
            if (std::exchange(repairing, false)) artDialog = false, runCommand({"update", "again"});
        }
        if (state == ArtState::Failed && artWanted) {
            artWanted = false;
            std::ofstream(artChoice) << "pause\n";
            artDialog = true;
        }
        if (hasSource() && state == ArtState::Downloading) artDownload.pause();
        if (!hasSource() && artWanted && (state == ArtState::Idle || state == ArtState::Paused)) artDownload.start(repairing);
        const bool busy = artWanted || state == ArtState::Downloading;
        int percent = 0;
        if (!artReady && (busy || artDialog)) percent = artDownload.progress();
        const char* label = artReady ? "ready" : busy ? "busy" : state == ArtState::Failed ? "failed" :
                            state == ArtState::Paused || percent > 0 ? "paused" : artDownload.some() ? "part" : "offer";
        char size[16] = "";
        if (artDialog && !artReady) std::snprintf(size, sizeof size, "%.2f GB", static_cast<double>(artDownload.missing()) / 1e9);
        screens->setArtDownload(label, percent, artDialog && !hasSource(), size);
    };
    if (!updatedTo.empty()) menu.status = "Updated to QWNext " + updatedTo;
    // A new version: found when the client opens or by the command "update", fetched beside the menu, and put in place when
    // the player says so, or when they close the client.
    const auto installUpdate = [&](std::string& err) {
        localServer.stop();  // its program is replaced too
        return updater->install(err);
    };
    auto followUpdate = [&] {
        using S = qw::Updater::State;
        const S now = updater->poll();
        const bool go = updateAsked || cvarInt("cl_update") == 1;
        const qw::Release& next = updater->release();
        const std::string name = "QWNext " + next.version;
        if (now != updateSeen) {
            updateSeen = now;
            const std::string what = now == S::Found ? name + " is out" + (next.notes.empty() ? "" : ": " + next.notes) : now == S::Fetching ? "Downloading " + name + "..."
                                   : now == S::Ready ? name + " is ready: Restart now in the menu, or it is put in place when you close the client"
                                   : now == S::Failed && updateAsked ? "Update: " + updater->error() : now == S::Current && updateAsked ? "QWNext " QWNEXT_VERSION " is the last version" : "";
            if (!what.empty()) console.print(what);
            if (!what.empty() && hasSource()) notifyLines.push_back({(SDL_GetTicksNS() - started) / 1e9, what});
            else if (now == S::Current && updateAsked) menu.status = what;
            if (now == S::Ready) updateHidden = false;
            updateFailed = now == S::Failed && updateAsked;
            if (now == S::Current || now == S::Failed) updateAsked = false;
            const bool fresh = now == S::Found || now == S::Fetching || now == S::Ready;
            screens->setVersion(QWNEXT_VERSION, fresh ? next.version : "", now == S::Checking || now == S::Fetching ? "busy" : now == S::Current ? "last" : now == S::Ready ? "ready" : "");
        }
        static int percent = -1;
        static Uint64 measured = 0;
        if (const Uint64 t = SDL_GetTicksNS(); t - measured > 100000000) measured = t, percent = now == S::Fetching ? updater->progress() : now == S::Ready ? 100 : -1;
        const char* box = hasSource() || updateHidden ? "" : now == S::Found && !go ? "found" : now == S::Fetching ? "busy" : now == S::Ready ? "ready" : updateFailed && now == S::Failed ? "failed" : "";
        screens->setUpdate(box, next.version, now == S::Failed ? updater->error() : next.notes, percent);
        static Uint64 looked = SDL_GetTicksNS();  // a client that stays open looks again every half an hour
        if (const Uint64 t = SDL_GetTicksNS(); t - looked > 1800ull * 1000000000 && cvarInt("cl_update") && (now == S::Current || now == S::Failed || now == S::Idle)) looked = t, updater->check();
        if (hasSource()) { updateNow = false; return; }
        if (now == S::Found && go) updater->fetch();
        if (now != S::Ready || !std::exchange(updateNow, false)) return;
        std::string err;
        if (!installUpdate(err)) { menu.status = "Update: " + err + ". The version you had is still in place"; return; }
        relaunch.args = {utf8(qw::utf8Path(SDL_GetBasePath()) / qw::kProgram)};
        for (int i = 1; i < argc; i++)
            if (!std::strcmp(argv[i], "--updated")) i++;
            else relaunch.args.push_back(argv[i]);
        relaunch.args.insert(relaunch.args.end(), {"--updated", next.version});
        quit = true;
    };
    endTrial = [&](bool stopped) {
        const qw::VideoTest t = *std::exchange(trial, std::nullopt);
        const std::string why = stopped && !hasSource() ? menu.status : "";
        if (stopped) settings = trialBefore, drawAsSet(), saveSettings();
        else runCommand({"gfx_preset", t.chosen});
        r->setVsync(settings.vsync);
        std::string told = screens->translated("Test stopped: everything is as it was");
        if (!stopped) {
            int pw = 0, ph = 0, fps = 0;
            SDL_GetWindowSizeInPixels(win, &pw, &ph);
            const std::string size = std::to_string(pw) + "x" + std::to_string(ph);
            std::ofstream note(qw::utf8Path(settingsPath).parent_path() / "video-test.txt", std::ios::app);
            note << size << ", goal " << static_cast<int>(t.goal) << ':';
            for (const auto& [preset, got] : t.results) { note << ' ' << preset << ' ' << got; if (preset == t.chosen) fps = got; }
            note << ", chosen " << t.chosen << '\n';
            told = screens->translated("Best for this PC") + ": " + screens->presetName(t.chosen) + ", " + std::to_string(fps) + " FPS, " + size + ". " + screens->translated("To keep it: Save");
        }
        closeSource("");
        menu.status = why.empty() ? told : why;
        screens->showSettings("video");
        console.print(menu.status);
    };
    {
        std::error_code ec;
        screens->setTestOffer(!std::filesystem::exists(qw::utf8Path(settingsPath).parent_path() / "video-test.txt", ec));
    }
    if (!shareSite.empty()) screens->setShare(static_cast<int>(sharing.said()));
    std::optional<qw::FreezeWatch> freeze;
    if (selftest <= 0 && !timedemo && pageOut.empty()) freeze.emplace(qw::utf8Path(settingsPath).parent_path() / "freeze.txt");
    while (!quit) {
        const auto loopBegin = Clock::now();
        if (freeze) freeze->beat();
        qw::gDoing = "the start of a frame";
        followArt();
        if (updater) followUpdate();
        int most = settings.maxFps;
        bool sendOnly = false;  // this round reads the input and talks to the server, and draws nothing
        // Nothing moving fast: spare the processor and the card, with cl_maxfps_menu or as many frames as the screen shows.
        // Never while a live session runs with the menu closed: this is a match.
        if (!hasSource() || (demo && demo->finished()) || menu.open) {
            const SDL_DisplayMode* mode = SDL_GetCurrentDisplayMode(SDL_GetDisplayForWindow(win));
            most = cvarInt("cl_maxfps_menu") >= 30 ? cvarInt("cl_maxfps_menu") : mode && mode->refresh_rate >= 30 ? static_cast<int>(mode->refresh_rate + 0.5f) : 60;
        }
        if (trial) most = 0;
        if (most && (selftest <= 0 || capped) && !timedemo && !film) {  // cl_maxfps: wait before reading the input, so the wait is no aiming delay
            static Uint64 next = 0;
            const Uint64 now = SDL_GetTicksNS(), slice = 1000000000ull / most;
            if (next > now && next - now <= slice) {
                // A move due before the frame goes at its own time with the input of that moment, and only then the wait goes on:
                // the server hears from us at even steps whatever the limit is. A fifth of a millisecond is not worth a round.
                const double send = playing() && session->active() && cvarInt("cl_steadysend") ? session->untilSend() * 1e9 : -1;
                sendOnly = send > 0 && send + 200000 < static_cast<double>(next - now);
                qw::waitFrameUntil(sendOnly ? now + static_cast<Uint64>(send) : next);
            }
            if (!sendOnly) next = qw::nextDue(next, now, slice);
        }
        if (selftest <= 0 && !timedemo && pageOut.empty() && !film && !trial && cvarInt("sys_inactivesleep")) {  // nobody looks: leave the processor and the card to others
            const SDL_WindowFlags seen = SDL_GetWindowFlags(win);
            if (seen & SDL_WINDOW_MINIMIZED) SDL_Delay(50);
            else if (!(seen & SDL_WINDOW_INPUT_FOCUS)) SDL_Delay(20);
        }
        const auto f0 = Clock::now();
        waiting = false;
        qw::gDoing = "console commands";
        if (!commands.empty()) runCommands();
        if (menu.status != lastStatus) {  // messages for the user also land in the console
            if (!menu.status.empty()) console.print(menu.status);
            lastStatus = menu.status;
        }
        // top of the loop: a minimized window skips the drawing below, the deadline must still hold
        if (!pageOut.empty() && (SDL_GetTicksNS() - started) / 1e9 > 60) return fail("selftest-page: list not complete after 60 s");
        if (!badCurrent.empty() && !hasSource()) {  // the bad source ended: it must have left a message
            if (menu.status.empty()) return fail("selftest: bad source left no message: " + badCurrent);
            std::printf("qwnext: selftest bad source refused: %s: %s\n", badCurrent.c_str(), menu.status.c_str());
            badCurrent.clear();
        }
        if (badCurrent.empty() && !badQueue.empty()) {
            menu.input = badQueue.front();
            badQueue.pop_front();
            menu.status.clear();
            if (openSource(menu.input)) { badCurrent = menu.input; badSince = (SDL_GetTicksNS() - started) / 1e9; }
            else std::printf("qwnext: selftest bad source refused: %s: %s\n", menu.input.c_str(), menu.status.c_str());
        } else if (!badCurrent.empty() && (SDL_GetTicksNS() - started) / 1e9 > badSince + 14) {
            return fail("selftest: bad source played: " + badCurrent);
        } else if (badCurrent.empty() && goodPending) {
            goodPending = false;
            menu.input = demoPath.empty() ? server : demoPath;
            if (!openSource(menu.input)) return fail(menu.status);  // a source named on the command line must work
            menu.open = false;
            started = SDL_GetTicksNS();  // the scripted checks time the good source only
        }
        if (!sendOnly) r->inputPoint();
        float movedX = 0, movedY = 0;  // the mouse, in this frame
        qw::gDoing = "keys, mouse and window";
        SDL_Event ev;
        while (SDL_PollEvent(&ev)) {
            if (ownPointer && ev.type == SDL_EVENT_MOUSE_MOTION) {
                int ww = 0, wh = 0;
                SDL_GetWindowSize(win, &ww, &wh);
                const float by = std::clamp(cvarFloat("scr_cursor_sensitivity"), 0.1f, 5.0f);
                pointX = std::clamp(pointX + ev.motion.xrel * by, 0.0f, static_cast<float>(std::max(ww - 1, 0)));
                pointY = std::clamp(pointY + ev.motion.yrel * by, 0.0f, static_cast<float>(std::max(wh - 1, 0)));
                ev.motion.x = pointX, ev.motion.y = pointY;
            }
            if (ownPointer && (ev.type == SDL_EVENT_MOUSE_BUTTON_DOWN || ev.type == SDL_EVENT_MOUSE_BUTTON_UP)) ev.button.x = pointX, ev.button.y = pointY;
            if (ev.type == SDL_EVENT_MOUSE_BUTTON_DOWN && ev.button.button == SDL_BUTTON_LEFT) hitAt = SDL_GetTicks();
            if (ev.type == SDL_EVENT_MOUSE_MOTION && grabbed) mouseRate.add(ev.motion.timestamp, ev.motion.xrel, ev.motion.yrel);
            if (ev.type == SDL_EVENT_WINDOW_FOCUS_GAINED && leagueAsked)  // back from the site: did a match line come along?
                if (char* text = SDL_GetClipboardText()) {
                    if (const auto found = qw::parseLeagueJoin(text); found && found->token != leagueMatch.token) leagueFound = *found, leagueNote.clear();
                    SDL_free(text);
                }
            if (ev.type == SDL_EVENT_QUIT) quit = true;
            if (keepsPlace && (ev.type == SDL_EVENT_WINDOW_MOVED || ev.type == SDL_EVENT_WINDOW_RESIZED)) windowMoved = SDL_GetTicks();
            if ((ev.type == SDL_EVENT_WINDOW_ENTER_FULLSCREEN || ev.type == SDL_EVENT_WINDOW_LEAVE_FULLSCREEN) &&
                settings.fullscreen != (ev.type == SDL_EVENT_WINDOW_ENTER_FULLSCREEN)) {  // the window really changed: save it
                settings.fullscreen = ev.type == SDL_EVENT_WINDOW_ENTER_FULLSCREEN;
                saveSettings();
            }
            if (ev.type == SDL_EVENT_KEY_DOWN && ev.key.scancode != SDL_SCANCODE_GRAVE) swallowText = false;  // dead-key layouts
            if (ev.type == SDL_EVENT_KEY_DOWN && ev.key.key == SDLK_RETURN && (ev.key.mod & SDL_KMOD_ALT) && !cvarInt("sys_disable_alt_enter")) {
                if (!ev.key.repeat) act(qw::Menu::Action::ToggleFullscreen);
                continue;
            }
            if (ev.type == SDL_EVENT_KEY_DOWN && ev.key.scancode == SDL_SCANCODE_GRAVE) {
                if (!ev.key.repeat) {  // the key left of 1, whatever the layout prints on it
                    console.open = !console.open;
                    screens->showConsole(console);
                }
                swallowText = true;  // also for auto-repeat: its text never lands anywhere
                // A dead-key layout leaves an accent pending. Restarting text input resets the IME and, on Windows, the
                // pending dead key in most layouts. ponytail: a layout that still composes leaks one accent into the next
                // letter; a raw-keyboard text path would close it.
                SDL_ClearComposition(win);
                SDL_StopTextInput(win);
                SDL_StartTextInput(win);
                continue;
            }
            if (ev.type == SDL_EVENT_KEY_UP && ev.key.key == SDLK_TAB) showScores = false;
            // A release always runs the "-" half of a "+" bind, whatever is open now, so no button stays held.
            if (ev.type == SDL_EVENT_KEY_UP)
                if (const std::string* l = bindFor(quakeKeyName(ev.key.key), true)) runBind(*l, false);
            if (ev.type == SDL_EVENT_MOUSE_BUTTON_UP && ev.button.button <= 5)
                if (const std::string* l = bindFor(quakeMouseName(ev.button.button), true)) runBind(*l, false);
            if (raceView && !menu.open && !console.open && ev.type >= SDL_EVENT_KEY_DOWN && ev.type <= SDL_EVENT_MOUSE_WHEEL && ev.type != SDL_EVENT_KEY_UP && ev.type != SDL_EVENT_MOUSE_BUTTON_UP) {
                if (ev.type == SDL_EVENT_KEY_DOWN) switch (ev.key.key) {
                    case SDLK_ESCAPE: leaveReplay(); break;
                    case SDLK_SPACE: if (ev.key.repeat) break; if (raceView->t >= raceView->length()) raceView->seek(0), raceView->paused = false; else raceView->paused = !raceView->paused; break;
                    case SDLK_LEFT: raceView->seek(raceView->t - 0.25f); break;
                    case SDLK_RIGHT: raceView->seek(raceView->t + 0.25f); break;
                    case SDLK_UP: raceView->jump(1); break;
                    case SDLK_DOWN: raceView->jump(-1); break;
                    case SDLK_1: raceView->rate = 1; break;
                    case SDLK_2: raceView->rate = 0.5f; break;
                    case SDLK_3: raceView->rate = 0.25f; break;
                    case SDLK_R: raceView->seek(0), raceView->paused = false; break;
                    default: break;
                }
                continue;
            }
            if (const bool over = watching() && !flying && !menu.open && !console.open && !hudEditing && !grabbed; over && ev.type >= SDL_EVENT_MOUSE_MOTION && ev.type <= SDL_EVENT_MOUSE_WHEEL) {
                // the buttons of the viewer, over the game: what is on them does not reach the binds
                const bool wheel = ev.type == SDL_EVENT_MOUSE_WHEEL, move = ev.type == SDL_EVENT_MOUSE_MOTION;
                const float x = (wheel ? ev.wheel.mouse_x : move ? ev.motion.x : ev.button.x) * mouseScale, y = (wheel ? ev.wheel.mouse_y : move ? ev.motion.y : ev.button.y) * mouseScale;
                viewerAt = static_cast<double>(SDL_GetTicksNS() - started) / 1e9 + clockAhead;
                if (viewerShown && screens->overViewer(x, y)) {
                    if (wheel) screens->wheel(ev.wheel.y);
                    if (ev.type == SDL_EVENT_MOUSE_BUTTON_DOWN && ev.button.button == SDL_BUTTON_LEFT) screens->click(x, y);
                    continue;
                }
            }
            if (!menu.open && !console.open && !hudEditing && (playing() || watching())) {
                if (ev.type == SDL_EVENT_MOUSE_BUTTON_DOWN && ev.button.button <= 5)
                    if (const std::string* l = bindFor(quakeMouseName(ev.button.button), false)) runBind(std::string(*l), true);
                if (ev.type == SDL_EVENT_MOUSE_WHEEL && ev.wheel.y != 0)
                    if (const std::string key = ev.wheel.y > 0 ? "mwheelup" : "mwheeldown"; const std::string* l = bindFor(key, false)) { const std::string line = *l; castHeld.erase(key); runBind(line, true); runBind(line, false); }
                if (ev.type == SDL_EVENT_MOUSE_MOTION && steering()) {
                    movedX += ev.motion.xrel;
                    movedY += ev.motion.yrel;
                }
            }
            if (console.open && ev.type == SDL_EVENT_KEY_DOWN) {
                if (ev.key.key == SDLK_ESCAPE) {
                    console.open = false;
                    screens->showConsole(console);
                }
                const bool ctrl = (ev.key.mod & (SDL_KMOD_CTRL | SDL_KMOD_GUI)) && !(ev.key.mod & SDL_KMOD_ALT);
                if (ev.key.key == SDLK_BACKSPACE) console.erase(false);
                if (ev.key.key == SDLK_DELETE) console.erase(true);
                if (ev.key.key == SDLK_LEFT) console.move(-1);
                if (ev.key.key == SDLK_RIGHT) console.move(1);
                if (ev.key.key == SDLK_HOME) console.move(-2);
                if (ev.key.key == SDLK_END) console.move(2);
                if (ev.key.key == SDLK_PAGEUP) screens->scrollConsole(-1);
                if (ev.key.key == SDLK_PAGEDOWN) screens->scrollConsole(1);
                if (ctrl && ev.key.key == SDLK_U) console.write("");
                if (ctrl && cvarInt("con_funchars_mode")) {
                    if (ev.key.key == SDLK_Y && !ev.key.repeat) funTyping = !funTyping, console.print(screens->translated(funTyping ? "Colored symbols: on" : "Colored symbols: off"));
                } else if (ctrl && ev.key.key != SDLK_C && ev.key.key != SDLK_V && ev.key.key != SDLK_U)
                    if (const SDL_Keycode k = SDL_GetKeyFromScancode(ev.key.scancode, static_cast<SDL_Keymod>(ev.key.mod & (SDL_KMOD_SHIFT | SDL_KMOD_CAPS)), false); k > 32 && k < 127) console.insert(qw::funKey(static_cast<char>(k)));
                if (ctrl && ev.key.key == SDLK_C && !console.input.empty()) SDL_SetClipboardText(console.input.c_str());
                if ((ctrl && ev.key.key == SDLK_V) || ((ev.key.mod & SDL_KMOD_SHIFT) && ev.key.key == SDLK_INSERT))
                    if (char* text = SDL_GetClipboardText()) { console.insert(text); SDL_free(text); }
                if (ev.key.key == SDLK_RETURN || ev.key.key == SDLK_KP_ENTER) {
                    std::string line = console.submit();
                    const bool connected = (session && session->active()) || (demo && demo->live());
                    const auto known = [&](const std::string& n) {
                        return std::find(kCommands.begin(), kCommands.end(), n) != kCommands.end() || kSameHere.contains(n) ||
                               settings.aliases.contains(n) || aliases.contains(n) || cvar(n).has_value() || settings.cvars().contains(n);
                    };
                    if (connected && !blank(line) && (ctrl || qw::Console::isChat(line, cvarInt("cl_chatmode"), known))) runCommand({ctrl ? "say_team" : "say", line});
                    else {
                        const size_t first = line.find_first_not_of(" \t");
                        if (const auto found = qw::parseLeagueJoin(line)) { joinLeague(*found); continue; }
                        if (first != std::string::npos && (line[first] == '/' || line[first] == '\\') && line.compare(first, 2, "//")) line.erase(first, 1);
                        runText(line);
                    }
                }
                if (ev.key.key == SDLK_UP) console.historyUp();
                if (ev.key.key == SDLK_DOWN) console.historyDown();
                if (ev.key.key == SDLK_TAB) {  // the first word: commands, variables and aliases; then what that command takes
                    const auto w = qw::Console::split(console.input);
                    std::vector<std::string> names;
                    const std::string first = w.empty() ? "" : w[0];
                    const bool one = console.input.find(' ') == std::string::npos;
                    if (one) names = kCommands;
                    if (one || first == "set" || first == "toggle" || first == "describe" || first == "cvar_reset" || first == "inc" || first == "cvaredit") {
                        for (const auto& [n, v] : qw::scriptDefaults()) names.push_back(n);
                        for (const auto& [n, v] : settings.vars) names.push_back(n);
                    }
                    if (one || first == "unalias" || first == "aliasedit") for (const auto& [n, v] : settings.aliases) names.push_back(n);
                    if (first == "cfg_load" || first == "cfg_delete" || first == "cfg_rename") names = cfgNames();
                    if (first == "map" && !one && vfs)
                        for (const std::string& f : vfs->folders("maps", true))
                            if (f.size() > 4 && f.ends_with(".bsp") && f.rfind("b_", 0) != 0) names.push_back(f.substr(0, f.size() - 4));
                    std::sort(names.begin(), names.end());
                    names.erase(std::unique(names.begin(), names.end()), names.end());
                    const int format = cvarInt("con_completion_format");  // 1 value and default, 2 value, 3 default, 4 the default of a changed one, 5 no values
                    if (!format) { console.complete(names); continue; }
                    console.complete(names, [&](const std::string& n) {
                        const auto value = cvar(n);
                        const auto it = qw::scriptDefaults().find(n);
                        const bool known = it != qw::scriptDefaults().end(), changed = value && known && *value != it->second;
                        std::string line = (changed ? "&cfb4" : "&c8cf") + n + "&r";
                        if (!value || format == 5 || n.find("password") != std::string::npos) return line;
                        if (format != 3) line += "  \"" + *value + "\"";
                        if (known && (format == 1 || format == 3 || (format == 4 && changed))) line += "  (" + it->second + ")";
                        return line;
                    });
                }
                continue;
            }
            if (console.open && ev.type == SDL_EVENT_TEXT_INPUT) {
                const std::string typed = ev.text.text, fun = funTyping && cvarInt("con_funchars_mode") && typed.size() == 1 ? qw::funKey(typed[0]) : "";
                if (!swallowText) console.insert(fun.empty() ? typed : fun);
                swallowText = false;
                continue;
            }
            if (ev.type == SDL_EVENT_MOUSE_MOTION) mouseX = ev.motion.x * mouseScale, mouseY = ev.motion.y * mouseScale;
            if (hudEditing && !menu.open && !console.open) {
                const float ux = mouseX / hudScale, uy = mouseY / hudScale;
                const SDL_Keymod mod = ev.type == SDL_EVENT_KEY_DOWN ? ev.key.mod : SDL_GetModState();
                const int hw = ezState.width, hh = ezState.height;
                if (ev.type == SDL_EVENT_MOUSE_MOTION) {
                    if (hudEdit.act != qw::HudEdit::Act::None) {
                        if (const auto list = hudEdit.drag(ezHud, ux, uy, hw, hh, (mod & SDL_KMOD_CTRL) != 0); !list.empty()) changeHud(list, std::exchange(hudDragStart, false)), layHud();
                    } else hudEdit.hover = screens->overHudEdit(mouseX, mouseY) ? "" : hudEdit.at(ezHud, ux, uy);
                }
                if (ev.type == SDL_EVENT_MOUSE_BUTTON_DOWN && ev.button.button == SDL_BUTTON_LEFT) {
                    mouseX = ev.button.x * mouseScale, mouseY = ev.button.y * mouseScale;
                    if (screens->overHudEdit(mouseX, mouseY)) screens->click(mouseX, mouseY);
                    else {
                        hudEdit.press(ezHud, mouseX / hudScale, mouseY / hudScale, (mod & SDL_KMOD_SHIFT) != 0, 9 * static_cast<float>(uiH) / 1080 / hudScale);
                        hudDragStart = true;
                    }
                }
                if (ev.type == SDL_EVENT_MOUSE_BUTTON_UP && ev.button.button == SDL_BUTTON_LEFT) changeHud(hudEdit.release(ezHud, hw, hh), false), layHud();
                if (ev.type == SDL_EVENT_MOUSE_WHEEL && ev.wheel.y != 0) {
                    if (screens->overHudEdit(mouseX, mouseY)) screens->wheel(ev.wheel.y);
                    else changeHud(hudEdit.resize(ezHud, ev.wheel.y > 0 ? 1.1 : 1 / 1.1)), layHud();
                }
                if (ev.type == SDL_EVENT_KEY_DOWN && hudEdit.act == qw::HudEdit::Act::None) {
                    const SDL_Keycode k = ev.key.key;
                    const int step = mod & SDL_KMOD_SHIFT ? 10 : 1;
                    if (k == SDLK_ESCAPE) {
                        if (!hudEdit.selected.empty()) hudEdit.selected.clear();
                        else runCommand({"hud_edit", "done"});
                    } else if (k == SDLK_TAB) hudLeft = !hudLeft;
                    else if (k == SDLK_A && (mod & SDL_KMOD_CTRL)) {
                        hudEdit.selected.clear();
                        for (const qw::HudPiece& p : qw::hudPieces()) if (qw::HudEdit::shown(ezHud, p.id)) hudEdit.selected.push_back(p.id);
                    } else if ((k == SDLK_Z || k == SDLK_Y) && (mod & SDL_KMOD_CTRL)) runCommand({"hud_edit", k == SDLK_Y || (mod & SDL_KMOD_SHIFT) ? "redo" : "undo"});
                    else if (k == SDLK_DELETE || k == SDLK_BACKSPACE) runCommand({"hud_edit", "hide"});
                    else if (k == SDLK_LEFT || k == SDLK_RIGHT || k == SDLK_UP || k == SDLK_DOWN)
                        changeHud(hudEdit.nudge(ezHud, k == SDLK_LEFT ? -step : k == SDLK_RIGHT ? step : 0, k == SDLK_UP ? -step : k == SDLK_DOWN ? step : 0), !ev.key.repeat), layHud();
                }
                continue;
            }
            if (ev.type == SDL_EVENT_TEXT_INPUT && swallowText) { swallowText = false; continue; }
            if (!captureCmd.empty() && (ev.type == SDL_EVENT_KEY_DOWN || ev.type == SDL_EVENT_MOUSE_BUTTON_DOWN || ev.type == SDL_EVENT_MOUSE_WHEEL)) {
                std::string key = ev.type == SDL_EVENT_KEY_DOWN ? quakeKeyName(ev.key.key)
                                : ev.type == SDL_EVENT_MOUSE_WHEEL ? (ev.wheel.y > 0 ? "mwheelup" : "mwheeldown")
                                : ev.button.button <= 5 ? quakeMouseName(ev.button.button) : "";
                if (ev.type == SDL_EVENT_KEY_DOWN && ev.key.key == SDLK_ESCAPE) key.clear();  // cancel
                else if (key.empty()) continue;  // a key with no Quake name: keep waiting
                const bool clear = key == "backspace";  // no key for this action; its default key does nothing then
                if (captureCast) {
                    if (!key.empty()) settings.bindCast(captureCmd, clear ? "" : key), saveSettings();
                    key.clear();
                } else if (clear)
                    for (const auto& [k, line] : qw::Settings::defaultBinds())
                        if (line == captureCmd && !settings.binds.contains(k)) settings.binds[k] = "";
                if (!key.empty()) {
                    for (auto it = settings.binds.begin(); it != settings.binds.end();)  // one key per action, like ezQuake's menu
                        it = it->second == captureCmd ? settings.binds.erase(it) : std::next(it);
                    if (!clear) settings.binds[key] = captureCmd;
                    saveSettings();
                }
                captureCmd.clear();
                screens->setCapture("");
                swallowText = ev.type == SDL_EVENT_KEY_DOWN;
                continue;
            }
            if (ev.type == SDL_EVENT_KEY_DOWN) {
                if (artDialog && !hasSource() && menu.open && !console.open) {
                    if (!ev.key.repeat && ev.key.key == SDLK_ESCAPE) runCommand({"art_download", "later"});
                    if (!ev.key.repeat && (ev.key.key == SDLK_RETURN || ev.key.key == SDLK_KP_ENTER))
                        runCommand({"art_download", artReady ? "later" : "start"});
                    continue;
                }
                const bool list = menu.open && screens->page() == "servers", options = menu.open && screens->page() == "settings", demoList = menu.open && screens->page() == "demos", jumpList = menu.open && screens->page() == "jump";
                if (ev.key.key == SDLK_ESCAPE && trial) endTrial(true);
                else if (ev.key.key == SDLK_ESCAPE && film && !menu.open && !console.open) console.print(stopFilm());
                else if (ev.key.key == SDLK_ESCAPE) {
                    const bool cleared = !ev.key.repeat && (list || options || demoList || jumpList) && screens->searchBack(true);
                    if (!ev.key.repeat && !cleared && menu.open && screens->mainMenu()) menuSound("back");
                    else if (!ev.key.repeat && !cleared && hasSource()) {
                        menu.open = !menu.open;
                        if (menu.open) screens->mainMenu();
                        if (menu.open && raceSeen >= 0 && SDL_GetTicksNS() / 1e9 - raceSeen < 30) screens->setPage("jump");
                        raceSeen = -1;
                    }
                } else if (list) {
                    if (ev.key.key == SDLK_BACKSPACE) screens->searchBack((ev.key.mod & SDL_KMOD_CTRL) != 0);
                    if (ev.key.key == SDLK_DOWN || ev.key.key == SDLK_UP) screens->moveServer(ev.key.key == SDLK_DOWN ? 1 : -1);
                    if (ev.key.key == SDLK_PAGEDOWN || ev.key.key == SDLK_PAGEUP) screens->moveServer(ev.key.key == SDLK_PAGEDOWN ? 12 : -12);
                    if (ev.key.key == SDLK_F5 && !browser.busy()) act(qw::Menu::Action::Refresh);
                    if ((ev.key.key == SDLK_RETURN || ev.key.key == SDLK_KP_ENTER) && !ev.key.repeat && !screens->selectedServer().empty())
                        runBind(((ev.key.mod & SDL_KMOD_SHIFT) ? "observe " : "join ") + screens->selectedServer(), true);
                } else if (options && (ev.key.key == SDLK_RETURN || ev.key.key == SDLK_KP_ENTER) && !screens->nameLine().empty()) {
                    if (!ev.key.repeat) runBind(screens->nameLine(), true);
                } else if (options) {
                    if (ev.key.key == SDLK_BACKSPACE) screens->searchBack((ev.key.mod & SDL_KMOD_CTRL) != 0);
                    if (ev.key.key == SDLK_DOWN || ev.key.key == SDLK_UP) screens->moveOption(ev.key.key == SDLK_DOWN ? 1 : -1);
                    if (ev.key.key == SDLK_LEFT || ev.key.key == SDLK_RIGHT || ev.key.key == SDLK_RETURN || ev.key.key == SDLK_KP_ENTER)
                        if (const std::string line = screens->optionLine(ev.key.key == SDLK_LEFT ? -1 : 1); !line.empty()) runBind(line, true);
                } else if (demoList) {
                    if (ev.key.key == SDLK_BACKSPACE) screens->searchBack((ev.key.mod & SDL_KMOD_CTRL) != 0);
                    if (ev.key.key == SDLK_DOWN || ev.key.key == SDLK_UP) screens->moveDemo(ev.key.key == SDLK_DOWN ? 1 : -1);
                    if (ev.key.key == SDLK_PAGEDOWN || ev.key.key == SDLK_PAGEUP) screens->moveDemo(ev.key.key == SDLK_PAGEDOWN ? 12 : -12);
                    if (ev.key.key == SDLK_F5) demosListed = false;
                    if ((ev.key.key == SDLK_RETURN || ev.key.key == SDLK_KP_ENTER) && !ev.key.repeat && !screens->selectedDemo().empty())
                        openSource(screens->selectedDemo());
                } else if (jumpList) {
                    if (ev.key.key == SDLK_BACKSPACE) screens->searchBack((ev.key.mod & SDL_KMOD_CTRL) != 0);
                    if (ev.key.key == SDLK_F5) jumpsListed = false;
                } else if (menu.open && screens->page() == "league" && !accountNow.signedIn) {  // the two boxes of the sign-in
                    std::string& to = leagueField == 2 ? leaguePass : leagueWho;
                    const bool ctrl = (ev.key.mod & SDL_KMOD_CTRL) != 0;
                    if (ev.key.key == SDLK_BACKSPACE && ctrl) qw::wipe(to);
                    else if (ev.key.key == SDLK_BACKSPACE) { while (!to.empty() && (static_cast<unsigned char>(to.back()) & 0xC0) == 0x80) to.pop_back(); if (!to.empty()) to.pop_back(); }
                    else if (ev.key.key == SDLK_TAB || ev.key.key == SDLK_UP || ev.key.key == SDLK_DOWN) leagueField = 3 - leagueField;
                    else if ((ev.key.key == SDLK_RETURN || ev.key.key == SDLK_KP_ENTER) && !ev.key.repeat) leagueSignIn();
                    else if (ev.key.key == SDLK_V && ctrl)
                        if (char* text = SDL_GetClipboardText()) {
                            leaguePass.reserve(256);
                            for (const char* p = text; *p && to.size() < 200; ++p) if (static_cast<unsigned char>(*p) >= 0x20) to += *p;
                            SDL_free(text);
                        }
                } else if (menu.open) {
                    if (ev.key.key == SDLK_BACKSPACE && screens->page() == "home") menu.backspace();
                    if (ev.key.key == SDLK_DOWN || ev.key.key == SDLK_UP) screens->moveWord(ev.key.key == SDLK_DOWN ? 1 : -1);
                    else if ((ev.key.key == SDLK_RETURN || ev.key.key == SDLK_KP_ENTER) && !ev.key.repeat && screens->pressWord()) {}
                    else if ((ev.key.key == SDLK_RETURN || ev.key.key == SDLK_KP_ENTER) && screens->page() == "home") {
                        if (const std::string map = screens->firstMap(); !map.empty()) menu.input.clear(), runBind("map " + map, true);
                        else act(qw::Menu::Action::Open);
                    }
                } else if (const std::string* l = bindFor(quakeKeyName(ev.key.key), false)) {
                    if (!ev.key.repeat) runBind(std::string(*l), true);
                } else {
                    if (ev.key.key == SDLK_SPACE && demo && !demo->live()) demo->setPaused(!demo->paused());
                    if (demo && (ev.key.key == SDLK_RIGHT || ev.key.key == SDLK_LEFT))  // unbound arrows: 10 s jumps, x2 / /2 speed
                        runBind(ev.key.key == SDLK_RIGHT ? "demo_jump +10" : "demo_jump -10", true);
                    if (demo && (ev.key.key == SDLK_UP || ev.key.key == SDLK_DOWN)) {
                        char b[40];
                        std::snprintf(b, sizeof b, "cl_demospeed %g", std::clamp(ev.key.key == SDLK_UP ? demoSpeed * 2 : demoSpeed / 2, 0.125, 16.0));
                        runBind(b, true);
                    }
                    if (ev.key.key == SDLK_TAB) showScores = true;  // held: the scoreboard (QW +showscores)
                }
            }
            if (ev.type == SDL_EVENT_TEXT_INPUT && menu.open && screens->page() == "league" && !accountNow.signedIn) {
                std::string& to = leagueField == 2 ? leaguePass : leagueWho;
                leaguePass.reserve(256);  // never moved: no copy of it left behind
                if (const std::string typed = ev.text.text; to.size() + typed.size() <= 200) to += typed;
            }
            if (ev.type == SDL_EVENT_TEXT_INPUT && menu.open) {
                if (screens->page() == "servers" || screens->page() == "settings" || screens->page() == "demos" || screens->page() == "jump") screens->search(ev.text.text);
                else if (screens->page() == "home") menu.typed(ev.text.text);
            }
            if (ev.type == SDL_EVENT_MOUSE_WHEEL && (menu.open || console.open)) {
                screens->hover(ev.wheel.mouse_x * mouseScale, ev.wheel.mouse_y * mouseScale);  // RmlUi scrolls what is under it
                screens->wheel(ev.wheel.y);
            }
            if (ev.type == SDL_EVENT_MOUSE_MOTION && (menu.open || console.open)) screens->hover(ev.motion.x * mouseScale, ev.motion.y * mouseScale);
            // While the console is open it owns the left button (raw down/up, so its scrollbar drags); a release always
            // follows a forwarded press, even if the console closed in between.
            if (ev.type == SDL_EVENT_MOUSE_BUTTON_DOWN && ev.button.button == SDL_BUTTON_LEFT) {
                if (console.open) {
                    screens->button(ev.button.x * mouseScale, ev.button.y * mouseScale, true);
                    rawPressed = true;
                } else if (menu.open) act(screens->click(ev.button.x * mouseScale, ev.button.y * mouseScale));
            }
            if (ev.type == SDL_EVENT_MOUSE_BUTTON_UP && ev.button.button == SDL_BUTTON_LEFT) screens->release();
            if (ev.type == SDL_EVENT_MOUSE_BUTTON_UP && ev.button.button == SDL_BUTTON_LEFT && rawPressed) {
                screens->button(ev.button.x * mouseScale, ev.button.y * mouseScale, false);
                rawPressed = false;
            }
        }
        const Uint64 now = SDL_GetTicksNS();
        const double passed = (now - last) / 1e9;
        const bool filmHeld = menu.open || console.open || (SDL_GetWindowFlags(win) & SDL_WINDOW_MINIMIZED) || (assets && assets->loading());  // nothing to see: the demo waits too
        const double dt = !film ? passed : filmHeld ? 0 : 1.0 / film->fps;
        clockAhead += dt - passed;
        last = now;
        const double wall = (now - started) / 1e9 + clockAhead;
        {  // every frame, still or not: m_filter and the acceleration count the time between two movements
            const qw::Mouse::Move d = mouse.step(movedX, movedY, dt, settings.sensitivity, [&](const char* n) { return cvar(n).value_or("0"); });
            // a move is sent some 77 times a second, not every frame: what the mouse did since the last one counts
            play.slide = play.strafe ? play.slide * static_cast<float>(std::max(0.0, 1 - dt * 77)) + d.x * cvarFloat("m_side") : 0;
            if (d.x != 0 && !play.strafe) play.angles[1] = std::fmod(play.angles[1] - d.x * settings.mYaw, 360.0f);
            const bool walks = !cvarInt("freelook") && playing();  // up and down walks, as the first mice did
            play.pace = walks ? play.pace * static_cast<float>(std::max(0.0, 1 - dt * 77)) - d.y * cvarFloat("m_forward") : 0;
            if (d.y != 0 && !walks) play.angles[0] = std::clamp(play.angles[0] + d.y * (settings.invertMouse ? -settings.mPitch : settings.mPitch), pitchLimit("minpitch", -70), pitchLimit("maxpitch", 80));  // cl_minpitch / cl_maxpitch
        }

        if (selftest > 0 && badQueue.empty() && badCurrent.empty() && !goodPending) {  // scripted checks (good source)
            if (demo && uiSource.empty()) {  // pause at 25% for a while, resize at 50%
                if (!pausedOnce && wall > selftest * 0.25 && !(assets && assets->loading())) { demo->setPaused(true); pausedAt = demo->time(); pausedOnce = true; }
                if (pausedOnce && !pauseChecked && wall > selftest * 0.35) {
                    if (demo->time() != pausedAt) return fail("selftest: demo clock moved while paused");
                    demo->setPaused(false);
                    resumedAt = demo->time();
                    pauseChecked = true;
                } else if (pauseChecked && !resumeChecked && wall > selftest * 0.4) {
                    if (demo->time() <= resumedAt) return fail("selftest: demo clock did not advance after resume");
                    resumeChecked = true;
                }
                if (!resized && wall > selftest * 0.5) { SDL_SetWindowSize(win, w * 3 / 4, h * 3 / 4); resized = true; }
                if (selftestEof && wall <= selftest && demo->finished()) finishedBeforeDeadline = true;
            }
            for (; !selftestDo.empty() && wall >= selftestDo.front().first; selftestDo.pop_front()) {
                const std::string& line = selftestDo.front().second;
                if (line.size() == 5 && (line.rfind("key+", 0) == 0 || line.rfind("key-", 0) == 0)) {  // key+w, key-w: the key itself, through SDL
                    SDL_Event e{};
                    e.type = line[3] == '+' ? SDL_EVENT_KEY_DOWN : SDL_EVENT_KEY_UP;
                    e.key.key = static_cast<SDL_Keycode>(line[4]);
                    e.key.down = line[3] == '+';
                    e.key.windowID = SDL_GetWindowID(win);
                    pushOwn(e);
                } else if (int x = 0, y = 0, n = 1; std::sscanf(line.c_str(), "mouse %d %d %d", &x, &y, &n) >= 2) {  // N movements ending there: a fast mouse
                    for (int k = n; k-- > 0;) {
                        SDL_Event e{};
                        e.type = SDL_EVENT_MOUSE_MOTION;
                        e.motion.x = static_cast<float>(x - k % 200) / mouseScale;
                        e.motion.y = static_cast<float>(y + k % 50) / mouseScale;
                        e.motion.xrel = 1;
                        e.motion.windowID = SDL_GetWindowID(win);
                        pushOwn(e);
                    }
                } else if (line == "mouse+" || line == "mouse-" || std::sscanf(line.c_str(), "click %d %d", &x, &y) == 2) {  // the left button
                    const float mx = mouseX / mouseScale, my = mouseY / mouseScale;
                    SDL_Event e{};
                    e.button.button = SDL_BUTTON_LEFT;
                    e.button.x = x ? x / mouseScale : mx;
                    e.button.y = y ? y / mouseScale : my;
                    e.button.windowID = SDL_GetWindowID(win);
                    if (line != "mouse-") { e.type = SDL_EVENT_MOUSE_BUTTON_DOWN; e.button.down = true; pushOwn(e); }
                    if (line != "mouse+") { e.type = SDL_EVENT_MOUSE_BUTTON_UP; e.button.down = false; pushOwn(e); }
                } else if (line.rfind("look ", 0) == 0) {  // look RACK: from in front of it, in the museum; look X Y Z YAW: from there
                    lookRack = line.substr(5);
                } else if (line.rfind("type ", 0) == 0) {  // type TEXT: as the keyboard would
                    static std::deque<std::string> typed;  // SDL keeps the pointer only
                    typed.push_back(line.substr(5));
                    SDL_Event e{};
                    e.type = SDL_EVENT_TEXT_INPUT;
                    e.text.text = typed.back().c_str();
                    e.text.windowID = SDL_GetWindowID(win);
                    pushOwn(e);
                } else if (line.rfind("key ", 0) == 0) {  // key [Ctrl+|Shift+]NAME, as SDL names it
                    std::string name = line.substr(4);
                    SDL_Event e{};
                    if (name.rfind("Ctrl+", 0) == 0) e.key.mod = SDL_KMOD_LCTRL, name.erase(0, 5);
                    else if (name.rfind("Shift+", 0) == 0) e.key.mod = SDL_KMOD_LSHIFT, name.erase(0, 6);
                    e.key.key = SDL_GetKeyFromName(name.c_str());
                    e.key.scancode = SDL_GetScancodeFromName(name.c_str());
                    e.key.windowID = SDL_GetWindowID(win);
                    e.type = SDL_EVENT_KEY_DOWN; e.key.down = true; pushOwn(e);
                    e.type = SDL_EVENT_KEY_UP; e.key.down = false; pushOwn(e);
                } else if (std::sscanf(line.c_str(), "wheel %d", &n) == 1) {
                    SDL_Event e{};
                    e.type = SDL_EVENT_MOUSE_WHEEL;
                    e.wheel.y = static_cast<float>(n);
                    e.wheel.mouse_x = mouseX / mouseScale, e.wheel.mouse_y = mouseY / mouseScale;  // over what is under the mouse
#if SDL_VERSION_ATLEAST(3, 2, 12)
                    e.wheel.integer_y = n;
#endif
                    e.wheel.windowID = SDL_GetWindowID(win);
                    pushOwn(e);
                } else runBind(line, true);
            }
            // Menu over a running source: open once frames flow, resume only after it was drawn.
            if (uiSource.empty() && !menuSeen && sourceFrames && wall > selftest * 0.6) { menu.open = true; menuSeen = true; }
            if (static bool closed = false; !closed && menuSeen && menuDrawn && menu.open && wall > selftest * 0.7) closed = true, act(qw::Menu::Action::Resume);  // once: a line of --selftest-do may open it again
            if (!uiSource.empty()) {
                // A5 through the real event path: type the source, Enter; Esc + click Voltar; Space pause (demo);
                // Esc + click Sair ends the run (quit must come from the button, not the deadline).
                auto key = [&](SDL_Keycode k) { SDL_Event e{}; e.type = SDL_EVENT_KEY_DOWN; e.key.key = k; e.key.down = true; e.key.windowID = SDL_GetWindowID(win); pushOwn(e); };
                auto click = [&](qw::Menu::Action a) {
                    float x, y;
                    if (!screens->buttonCentre(a, x, y)) return false;
                    SDL_Event e{}; e.type = SDL_EVENT_MOUSE_BUTTON_DOWN; e.button.button = SDL_BUTTON_LEFT; e.button.down = true;
                    e.button.x = x / mouseScale; e.button.y = y / mouseScale; e.button.windowID = SDL_GetWindowID(win);
                    return pushOwn(e);
                };
                if (uiStep == 0 && frames > 5) {
                    SDL_Event e{}; e.type = SDL_EVENT_TEXT_INPUT; e.text.windowID = SDL_GetWindowID(win);
                    static std::string text; text = uiSource; e.text.text = text.c_str();
                    pushOwn(e); key(SDLK_RETURN); uiStep = 1;
                } else if (uiStep == 1 && hasSource() && !menu.open && sourceFrames > 10) { key(SDLK_ESCAPE); uiStep = 2; }
                else if (uiStep == 2 && menu.open && click(qw::Menu::Action::Resume)) uiStep = 3;
                else if (uiStep == 3 && !menu.open) {
                    if (demo) { key(SDLK_SPACE); uiPausedAt = wall; }
                    uiStep = 4;
                } else if (uiStep == 4 && wall > uiPausedAt + 0.5) {
                    if (demo) {  // paused: the clock holds; Space again resumes and it moves
                        if (!demo->paused()) return fail("selftest-ui: Space did not pause");
                        uiClock = demo->time();
                        std::printf("qwnext: ui hud: state=%s source=%s map=%s clock=%s player=%s\n", lastHud.state.c_str(), lastHud.source.c_str(),
                                    lastHud.map.c_str(), lastHud.clock.c_str(), lastHud.player.c_str());
                        if (lastHud.state != "paused" || lastHud.map.empty() || lastHud.clock.empty() || lastHud.source.empty())
                            return fail("selftest-ui: HUD fields wrong while paused");
                        key(SDLK_SPACE);
                        uiPausedAt = wall;
                        uiStep = 7;
                    } else {
                        std::printf("qwnext: ui hud: state=%s source=%s map=%s\n", lastHud.state.c_str(), lastHud.source.c_str(), lastHud.map.c_str());
                        if (lastHud.state != "live" || lastHud.map.empty() || lastHud.source.empty()) return fail("selftest-ui: HUD fields wrong live");
                        key(SDLK_ESCAPE); uiStep = 5;
                    }
                } else if (uiStep == 7 && wall > uiPausedAt + 0.5) {
                    if (demo->paused() || demo->time() <= uiClock) return fail("selftest-ui: Space did not resume the clock");
                    if (lastHud.state != "playing") return fail("selftest-ui: HUD state not 'playing' after resume");
                    std::printf("qwnext: ui resumed: clock %.2f -> %.2f, hud state=%s\n", uiClock, demo->time(), lastHud.state.c_str());
                    key(SDLK_ESCAPE); uiStep = 5;
                } else if (uiStep == 5 && menu.open && click(qw::Menu::Action::Quit)) uiStep = 6;
                if (wall > selftest + 20) return fail("selftest-ui: stuck at step " + std::to_string(uiStep));
            } else if (wall > selftest) quit = true;
        }

        bool ready = false;  // the protocol state describes a complete scene
        // Our own player: look where the mouse says, send what the keys hold. Before the session's step, so what it sends is
        // this frame's; again after it, because the server may have turned us (svc_setangle).
        auto keys = [&](qw::Usercmd& c) {
            // cl_forwardspeed/sidespeed/upspeed: 400 with cl_run (always run), else 200
            const auto speed = [&](const char* n) { return std::clamp(cvarInt(n), 0, 4000) / (settings.alwaysRun != play.walk ? 1 : 2); };
            c.forward = static_cast<int16_t>(std::clamp(static_cast<float>((play.forward ? speed("cl_forwardspeed") : 0) - (play.back ? speed("cl_backspeed") : 0)) + play.pace, -32000.f, 32000.f));
            c.side = static_cast<int16_t>(std::clamp(static_cast<float>(qw::sideOf(play.moveleft || (play.strafe && play.left), play.moveright || (play.strafe && play.right), play.rightLast, cvarInt("cl_socd")) * speed("cl_sidespeed")) + play.slide, -4000.0f, 4000.0f));
            c.up = static_cast<int16_t>(((play.moveup || play.swimUp || (flying && play.jump)) - play.movedown) * speed("cl_upspeed"));
        };
        auto drive = [&] {
            if (!playing()) return;
            const qw::SvcParser& ps = session->parser();
            if (ps.setAngleCount != play.setSeen) {
                play.setSeen = ps.setAngleCount;
                for (int k = 0; k < 3; k++) play.angles[k] = ps.setAngles[k];
            }
            track = ps.playernum;
            qw::Usercmd c;
            for (int k = 0; k < 3; k++) c.angles[k] = play.angles[k];
            if (!menu.open && !console.open && !hudEditing && !raceView) {
                keys(c);
                c.buttons = static_cast<uint8_t>((play.attack ? 1 : 0) | (play.jump ? 2 : 0) | play.tapped);
                galleryTake |= c.buttons & 1 && !galleryHeld && stats()[0] > 0;  // the museum: what the shot meets is chosen
                galleryHeld = c.buttons & 1;
                if (c.buttons & 1 && stats()[0] <= 0 && cvarInt("cl_smartspawn")) {  // dead: the attack key brings back without shooting
                    c.buttons = 2;
                    play.attack = false;  // still held on arrival: press again to shoot
                }
            }
            play.tapped = 0;
            c.impulse = std::exchange(play.impulse, std::exchange(play.after, uint8_t{0}));
            session->setCopies(cvarInt("cl_c2sdupe"));
            session->setDelay(cvarInt("cl_delay_packet"), cvarInt("cl_delay_packet_target"));
            session->setSafeStrafe(cvarInt("cl_safestrafe"));
            session->setCmd(c);
        };
        if ((playing() || flying) && !menu.open && !console.open && !hudEditing && !raceView) {  // CL_AdjustAngles: cl_yawspeed 140, cl_pitchspeed 150
            const int turn = yawLimited() ? std::clamp(cvarInt("cl_yawspeed"), -900, 900) : cvarInt("cl_yawspeed");
            const int tilt = cvarInt("allow_scripts") == 0 || fpd() & 1 << 14 ? std::clamp(cvarInt("cl_pitchspeed"), -700, 700) : cvarInt("cl_pitchspeed");
            if (!play.strafe) play.angles[1] = std::fmod(play.angles[1] + static_cast<float>(dt * turn) * (play.left - play.right), 360.0f);
            if (play.lookup != play.lookdown)
                play.angles[0] = std::clamp(play.angles[0] + static_cast<float>(dt * tilt) * (play.lookdown - play.lookup), pitchLimit("minpitch", -70), pitchLimit("maxpitch", 80));
        }
        static bool watched = false;  // a spectator starts behind a player, so that there is a HUD; with viewer_follow 0 the camera is free, as in ezQuake
        if (const bool live = session && watching(); live != watched) {
            watched = live;
            meetFirst = live && track < 0 && cvarInt("viewer_follow");
            if (live && track < 0) flying = true;
        }
        if (meetFirst && !(flying && watched)) meetFirst = false;
        if (meetFirst && followNext(1)) meetFirst = false;
        if (killedAt >= 0 && wall - killedAt >= 1) {  // cl_track_killer: a second to see the death, then on with whoever did it
            if (cvarInt("cl_track_killer") && !autoTrack && !flying && watching() && parser()) followName(lastKiller);
            killedAt = -1;
        }
        if (autoTrack && watching() && parser() && wall - directedAt >= 0.25) {
            directedAt = wall;
            const auto candidates = [&] {  // mvd_autotrack_lockteam: only the team of who is on camera
                auto all = watchedNow();
                const int now = track >= 0 ? track : scene.tracked;
                const auto at = std::find_if(all.begin(), all.end(), [&](const qw::Watched& p) { return p.slot == now; });
                if (!cvarInt("mvd_autotrack_lockteam") || at == all.end() || at->team.empty()) return all;
                const std::string side = at->team;
                std::erase_if(all, [&](const qw::Watched& p) { return p.team != side; });
                return all;
            };
            if (const double at = demo ? demo->time() : wall; autoViews && parser()->mvd) {
                const auto players = candidates();
                autoViews = director.layout(at, players);
                if (autoViews > 1 && scene.tracked >= 0 && !split.empty()) {
                    std::vector<int> all = split;
                    all.insert(all.begin(), track >= 0 ? track : scene.tracked);
                    director.spread(at, all, players);
                    track = all[0];
                    split.assign(all.begin() + 1, all.end());
                } else if (const int to = director.pick(at, track >= 0 ? track : scene.tracked, players); to >= 0) track = to;
            } else if (const int to = director.pick(demo ? demo->time() : wall, track >= 0 ? track : scene.tracked, candidates()); to >= 0) track = to;
        }
        if (session) {
            qw::gDoing = "the network and the game";
            drive();
            // Until the socket is empty; 64 packets are more than any sane rate brings in a frame.
            for (int k = 0; k < 64 && session; k++) {
                if (!session->step(0)) {
                    const std::string why = session->error();
                    const bool locked = why.find("requires a") != std::string::npos && why.find("password") != std::string::npos;
                    if (selftest > 0 && badCurrent.empty() && !locked) return fail("live: " + why);
                    closeSource(locked ? why.substr(why.rfind(": ") + 2) + ". Type it and press Enter" : "connection closed: " + why);
                    if (locked) {  // only the password is left to type
                        passwordAsked = true;
                        runCommand({"edit", "password", ""});
                    }
                } else if (session->idle()) break;
            }
            ready = session && session->active();
            if (session) {  // closed above when the server drops us
                for (const std::string& name : session->takeArrivedSkins())
                    if (assets) assets->skinArrived(name);
                for (auto& [name, body] : session->takeAliases()) aliases[name] = body;
                for (const std::string& line : session->takeRaceLines()) racing.line(line, wall);
                if (!jumpTo.map.empty() && playing() && assets && assets->map() == "maps/" + jumpTo.map + ".bsp" && wall > jumpTo.next && aliases.contains("race_ready")) {
                    // One step at a time, each after the answer to the last: race mode, the course, the line-up.
                    jumpTo.next = wall + 0.4;
                    if (++jumpTo.tries > 40) { console.print("speedjump: the server does not start the course"); jumpTo.map.clear(); }
                    else if (jumpTo.now < 0) {
                        jumpTo.next = wall + 1.5;  // it loads the map again
                        jumpTo.now = 0;
                        runText("botcmd disable; race");
                    } else if (!jumpTo.now) runText("race_show_route");
                    else if (jumpTo.now != jumpTo.route) runText("race_route_switch");
                    else {
                        runText("race_ready");
                        raceLined = true;
                        const auto routes = routesOf(jumpTo.map);
                        guideName = jumpTo.route >= 1 && jumpTo.route <= static_cast<int>(routes.size()) ? routes[static_cast<size_t>(jumpTo.route) - 1].name : "";
                        raceGuide.reset();
                        if (cvarInt("race_guide")) findGuide(jumpTo.map, guideName, nullptr);
                        jumpTo.map.clear();
                    }
                }
                if (racing.running() && cvarInt("race_speeds") && wall > raceLive.next) {
                    if (racing.run().steps.size() < 3) raceLive = {};
                    raceLive.next = wall + 0.05, raceLive.until = wall + 6;  // it stays a little after the end
                    raceLive.jumps = racing.run().jumps();
                    if (!raceLive.known && assets && !raceLive.jumps.empty()) {  // at the first jump: reading the files is not for the start
                        raceLive.known = true;
                        const std::string map = utf8(qw::utf8Path(assets->map()).stem());
                        const auto routes = routesOf(map);
                        const qw::RaceRoute* route = qw::raceRouteOf(routes, racing.run());
                        const auto known = racesOf(map);
                        const std::string name = route ? route->name : qw::ownRoute(known, racing.run(), map);
                        for (const qw::RaceRun& r : known) if (r.finished() && r.route == name) { raceLive.best = r.jumps(); break; }
                    }
                }
                if (racing.running() && racing.run().steps.size() < 3 && assets) raceMap = utf8(qw::utf8Path(assets->map()).stem());
                if (auto run = racing.take()) raceDone(std::move(*run));
                for (const std::string& name : session->takeEvents()) if (settings.aliases.contains(name)) firedTriggers.push_back(name);
                showPrints(session->takePrints(), session->parser(), wall);
                runTriggers();
            }
            drive();
            if (ready && session && !playing()) {  // Cam_Lock: whom we follow decides what the server sends (stats, sounds, what is in sight)
                const qw::SvcParser& ps = session->parser();
                if (!qw::playerPresent(ps, track)) {
                    track = -1;
                    for (int k = 0; k < qw::kMaxClients && track < 0; k++) if (qw::playerPresent(ps, k)) track = k;
                }
                const int whom = flying ? -1 : track;
                const auto key = std::make_pair(ps.servercount, whom);
                // The server refuses whoever is still loading the map ("Invalid client to track") and then sends nothing of them: ask again.
                const bool silent = whom >= 0 && ps.stats[0] == 0 && ps.stats[15] == 0;  // STAT_HEALTH, STAT_ITEMS
                if (key != ptracked || (silent && wall - ptrackedAt >= 1)) {
                    if (const char* seen = whom < 0 ? "f_freeflyspectate" : "f_trackspectate"; key != ptracked && settings.aliases.contains(seen)) firedTriggers.push_back(seen);
                    ptracked = key;
                    ptrackedAt = wall;
                    session->forward(whom < 0 ? "ptrack" : "ptrack " + std::to_string(whom));
                }
                const float here[3] = {cam.origin[0], cam.origin[1], cam.origin[2] - 22};
                session->follow(flying && camMap == mapKey ? here : qw::playerCurrent(ps, whom) ? ps.playerStates[whom].origin : nullptr);
            } else ptracked = {-1, -1};
        }
        static double undrawn = 0;  // the time of the rounds without a picture belongs to the next one
        const double frameTime = dt + undrawn;
        undrawn = sendOnly ? frameTime : 0;
        if (sendOnly) continue;
        if (hudEditing && !hasSource()) hudEditing = false;
        if (!hasSource()) raceView.reset(), raceLined = false, racing.drop(), raceLive = {}, raceGuide.reset(), guideKnown = false, guideName.clear();
        if (auto run = racing.take()) raceDone(std::move(*run));  // left in the middle of it
        if (!raceWatch.map.empty() && hasSource() && ready && assets && assets->world() && assets->map() == "maps/" + raceWatch.map + ".bsp") {
            const auto runs = racesOf(raceWatch.map);
            if (auto run = raceNamed(runs, raceWatch.which)) {
                std::optional<qw::RaceRun> best;  // the record of the same course, unless it is the run itself: then the one after it
                for (const qw::RaceRun& r : runs) if (!best && r.finished() && r.route == run->route && r.date != run->date) best = r;
                raceView = std::make_unique<qw::RaceView>(std::move(*run), std::move(best), qw::miniMapShape(*assets->world()));
                if (raceLined) runText("race_break");  // or the countdown goes on under the replay
            }
            raceWatch = {};
        }
        if (mouseTestEnd && SDL_GetTicksNS() > mouseTestEnd) {
            mouseTestEnd = 0;
            const auto got = mouseRate.result();
            if (!got.hz) menu.status = screens->translated("The mouse hardly moved. Test again, in quick circles.");
            else {
                char gap[16];
                std::snprintf(gap, sizeof gap, "%.1f", got.gap);
                menu.status = std::to_string(got.hz) + " Hz (" + std::to_string(got.reached) + "), " + std::to_string(got.full) + "% " + screens->translated("of the time at the full rate, longest gap") + " " + gap + " ms.";
                if (got.hz < cvarInt("m_hz")) menu.status += " " + screens->translated("The mouse sends less than you set. Check its own program, and use a USB port of the motherboard.");
                else if (got.full < 80) menu.status += " " + screens->translated("Reports are missing. Try a USB port of the motherboard, without a hub, with the receiver close to the mouse.");
            }
        }
        if (const bool grab = mouseTestEnd || (steering() && !menu.open && !console.open && !hudEditing && !raceView); true) {
            const float speed = cvarFloat("scr_cursor_sensitivity");
            const bool point = !grab && menu.open && speed > 0 && speed != 1 && (SDL_GetWindowFlags(win) & SDL_WINDOW_INPUT_FOCUS);
            if (grab != grabbed || point != ownPointer) {
                if (point && !ownPointer) {
                    SDL_GetMouseState(&pointX, &pointY);
                    int ww = 0, wh = 0;
                    if (grabbed && SDL_GetWindowSize(win, &ww, &wh)) pointX = static_cast<float>(ww) / 2, pointY = static_cast<float>(wh) / 2;  // it was held: the middle
                }
                if ((grab || point) != (grabbed || ownPointer)) SDL_SetWindowRelativeMouseMode(win, grab || point);
                if (ownPointer && !point && !grab) SDL_WarpMouseInWindow(win, pointX, pointY);
                grabbed = grab;
                ownPointer = point;
            }
        }
        static bool keysHeld = false;
        static int priority = 0;
        if (const bool hold = grabbed && cvarInt("sys_disablewinkeys") && (SDL_GetWindowFlags(win) & SDL_WINDOW_INPUT_FOCUS); hold != keysHeld) qw::holdWindowsKeys(keysHeld = hold);
        if (const int level = cvarInt("sys_highpriority"); level != priority) qw::setPriority(priority = level);
        if (demo) {
            if (timedemo && demo->finished()) quit = true;
            if (demo->live() && demo->finished()) {
                closeSource(screens->translated("The QTV match has ended."));
                screens->setPage("servers");
                continue;
            }
            static double endedAt = -1;  // demo_autoplay: 1 the next of the folder, 2 this one again, some seconds after the final score
            if (!demo->finished() || menu.open || console.open || timedemo) endedAt = -1;
            else if (endedAt < 0) endedAt = wall;
            else if (const int then = demo->live() ? 0 : cvarInt("demo_autoplay"); then && wall - endedAt > 5) {
                endedAt = -1;
                if (then == 2) openSource(std::string(demoFile));
                else runCommand({"demo_next"});
                continue;
            }
            qw::gDoing = "the demo and the game";
            const bool held = !timedemo && assets && assets->loading();  // it waits for its map, or it would play on unseen
            // A recording starts with its player connecting, and each map with its models named in several messages: that wait is
            // not worth seeing again, so the clock goes from record to record until all are known. At most 5 s, and once for each map.
            if (!timedemo && !film && !held && !demo->live() && !demo->arriving() && !demo->paused()) {
                static int told = -1;  // the map whose models are known
                const qw::SvcParser& ps = demo->parser();
                if (demo->time() == 0) told = -1;
                for (const double from = demo->time(); demo->ok() && !demo->finished() && !ps.allModels && ps.servercount != told && demo->time() < from + 5;)
                    if (!demo->advance(std::max(0.0, demo->nextTime() - demo->time()))) break;
                if (ps.models.size() >= 2) told = ps.servercount;
            }
            if (!demo->arriving() && !demo->advance(timedemo ? demo->nextTime() - demo->time() : held ? 0 : demo->live() ? dt : dt * speed * demoSpeed)) {
                const std::string why = (demo->live() ? "" : sourceLabel.substr(5) + ": ") + demo->error();  // the menu names the file (A7)
                const std::string locked = demo->live() && (why.find("asks for a password") != std::string::npos || why.find("Bad password") != std::string::npos) ? demoFile.substr(4) : "";
                if (timedemo || (selftest > 0 && locked.empty() && badCurrent.empty())) return fail(why);
                closeSource(why);
                if (!locked.empty()) {  // only the password is left to type
                    qtvPasswords.erase(locked);
                    runCommand({"edit", "qtvplay", locked, ""});
                    console.print("type the password after the address");
                }
            } else {
                ready = !demo->live() || demo->serverdataCount() > 0;
                if (const auto lines = demo->takePrints(); !timedemo) showPrints(lines, demo->parser(), wall), runTriggers();
                static uint64_t itemsSeen = 0;
                const qw::ItemClock& items = demo->items();
                const qw::SvcParser& ps = demo->parser();
                if (items.takenCount < itemsSeen) itemsSeen = 0;
                if (cvarInt("r_tracker") && cvarInt("r_tracker_pickups"))  // who took what, in the frag list
                    for (size_t i = items.taken.size() - static_cast<size_t>(std::min<uint64_t>(items.takenCount - itemsSeen, items.taken.size())); i < items.taken.size(); ++i) {
                        const auto& t = items.taken[i];
                        if (ps.now - t.when > 0.5) continue;  // the demo jumped over it
                        const auto team = [&](int slot) { return qw::infoStr(ps.players[static_cast<size_t>(slot)].userinfo, "team"); };
                        const auto tp = ps.serverinfo.find("teamplay");
                        const bool us = scene.tracked >= 0 && (t.player == scene.tracked || (tp != ps.serverinfo.end() && tp->second != "0" && team(t.player) == team(scene.tracked)));
                        const qw::ItemKind& kind = qw::kItemKinds[t.kind];
                        const std::string name = qw::plainText(kind.name) + (t.pack ? " pack" : "");
                        kills.push_back({wall, {qw::qwReadable(qw::infoStr(ps.players[static_cast<size_t>(t.player)].userinfo, "name")), "took", name, us ? "good" : "", "", kind.css}});
                    }
                itemsSeen = items.takenCount;
            }
        }
        // Between a new serverdata and its first world frame (live signon, or the gap inside a demo), the old map
        // must not stay on screen: drop it and show only the HUD until the new one is complete (A4).
        const qw::Ruleset rules = qw::rulesetOf(settings.ruleset);
        qw::Assets::NewArt art{settings.newWorld, settings.newWeapons, settings.newItems, rules.ownPlayer ? 0 : settings.newPlayers, !rules.ownPack, settings.weaponSkins,
                                 qw::textureLimit(cvarInt("gl_max_size"), r->videoMemory()), {}, settings.modelArt};
        art.colorLight = cvarInt("gl_loadlitfiles") != 0;
        art.lumas = cvarInt("gl_lumatextures") != 0;
        art.cached = cvarInt("r_texturecache") != 0 && r->readsBc7();
        art.playerMip = std::clamp(cvarInt("gl_playermip"), 0, 8);
        if (rules.ownPlayer) std::erase_if(art.models, [](const auto& m) { return qw::isBody("progs/" + m.first + ".mdl"); });
        if (rules.ownPack) art.models.erase("backpack");
        if (hasSource() && !packs.empty() && parser()->models.size() > 1) {
            const std::string map = qw::lowerName(std::filesystem::path(parser()->models[1]).stem().string());
            art.texturePack = qw::packFolder(packs, map, cvar("r_texturepack_" + map).value_or(""), cvar("r_texturepack_all").value_or(""));
        }
        if (!playing()) counted = frags;  // a skin earned in a match shows after it: the change loads the map again
        if (const std::string own = cvar("r_playermodel").value_or(""); !rules.ownPlayer)
            for (const qw::WeaponSkin& b : bodies)
                if (b.id == own && qw::fragsFor(counted, "player") >= b.frags) art.body = own;
        std::erase_if(art.skins, [&](const auto& worn) {  // not here, or not earned yet: our own
            const qw::WeaponSkin* s = skinOf(worn.first, worn.second);
            return worn.second != "quake" && (!s || (counted.contains(worn.first) ? counted.at(worn.first) : 0) < s->frags);
        });
        const bool artChanged = assets && !(assets->art == art) && !assets->wear(art);  // switched while playing: the same map again, from the other files
        if (assets && !mapKey.empty() && (artChanged || !hasSource() || !ready || parser()->models.size() < 2)) {
            auto kept = assets->takeModels();
            r->unloadWorld();
            assets = std::make_unique<qw::Assets>(*vfs, *r);
            assets->keep(std::move(kept));
            if (!assets->loadPalette(err)) return fail(err);
            mapKey.clear();
            camMap.clear();
            scene = qw::Scene{};
            std::printf(artChanged ? "qwnext: loading the map again with the other art\n" : "qwnext: map dropped while the next one signs on\n");
        }
        if (assets && !(assets->art == art)) assets->art = art;  // never while a map loads: its threads read it
        if (ready) {
            const qw::SvcParser& ps = *parser();
            if (ps.models.size() >= 2) {  // first map or a map change
                const std::string key = ps.models[1] + "#" + std::to_string(ps.servercount);
                if (key != mapKey) {
                    mapKey = key;
                    pickups = {};
                    ownFrag.clear();
                    hudStale = true;
                    effects.reset();  // particles and trails of the old map
                    motion.reset();
                    own.reset();
                    if (!ps.gamedir.empty() && ps.gamedir != vfsGame) {  // the files live in the gamedir the server (or the recording) names
                        vfsGame = ps.gamedir;
                        hulls = {};  // waits for its thread, which reads from the old one
                        resetSound();  // the cached sounds came from the old gamedir
                        assets.reset();
                        hudPainter.reload();  // its threads read from the old one
                        vfs = std::make_unique<qw::Vfs>(basedir, vfsGame);
                        skins = qw::findSkins(*vfs);
                        screens->setArsenal(skins, frags);
                        assets = std::make_unique<qw::Assets>(*vfs, *r);
                        assets->art = art;
                        if (!assets->loadPalette(err)) return fail(err);
                    }
                    firstFrameOfMap = true;
                    collision.reset();
                    hulls = std::async(std::launch::async, [&files = *vfs, map = ps.models[1]] {  // prediction, autoid sight
                        const auto bytes = files.read(map);
                        return bytes ? qw::Collision::load(*bytes) : std::nullopt;
                    });
                    const auto locs = vfs->read("locs/" + std::filesystem::path(ps.models[1]).stem().string() + ".loc");
                    team.locs = locs ? qw::readLocs(std::string(locs->begin(), locs->end())) : std::vector<qw::LocPoint>();
                    assets->gallery = {};
                    galleryAll.clear(), gallerySignsOf.clear();
                    for (const qw::WeaponSkin& s : skins) assets->gallery.skins[s.weapon].push_back(s);
                    if (!bodies.empty()) assets->gallery.skins["player"] = bodies;
                    vwep = assets->vwepFiles(ps.vwep);
                    std::vector<std::string> names = ps.models;
                    names.insert(names.end(), vwep.begin(), vwep.end());
                    assets->beginMap(ps.models[1], names);
                }
            }
            if (hulls.valid() && (timedemo || hulls.wait_for(std::chrono::seconds(0)) == std::future_status::ready)) collision = hulls.get();
            // The map loads beside the frames; only a benchmark stops for it.
            do {
                if (assets->step(err, timedemo)) continue;  // the source is unusable without its map
                if (const std::string need = ps.models.size() > 1 ? ps.models[1] : ""; demo && !timedemo && err.rfind("cannot read " + need, 0) == 0 && need != mapAsked && qw::plainMapName(need) && cvarInt("demo_getmaps") && !mapComing.valid()) {
                    mapAsked = need;  // once for each map; the demo starts again when it is here
                    mapFor = demoFile;
                    mapComing = std::async(std::launch::async, [need, basedir] { return qw::fetchMap(runHidden, need, basedir); });
                    closeSource("Downloading the map " + need.substr(5) + "...");
                    ready = false;
                    continue;
                }
                if (selftest > 0 && badCurrent.empty()) return fail(err);
                closeSource(err);
                ready = false;
            } while (ready && timedemo && assets->loading());
        }
        if (ready && hasSource()) {  // the source may have just been closed above (its map failed): ps is gone then
            const qw::SvcParser& ps = *parser();
            if (!assets->map().empty() && !assets->animateLights(ps.lightstyles, demo ? demo->time() : wall, settings.fullbright && (!playing() || session->parser().serverinfo.contains("*cheats")), err)) return fail(err);
            // Everything moves on every frame, not only when a packet comes.
            const auto number = [&](const char* name) { return qw::realOf(settings.module[name].c_str()); };
            motion.frame(ps, demo ? std::max(demo->time(), ps.now) : session->clock(), {playing(), collision ? &*collision : nullptr, settings.noLerp,
                                  number("cl_predict_players") != 0, number("cl_predict_half") != 0, number("cl_predict_scale") != 0, static_cast<int>(number("cl_predict_lerp")), number("_cl_predict_lerp_time") / 1000,
                                  playing() && session->active() && session->csqc() ? session->csqc()->lifts() : std::vector<qw::Collision::Physent>{}});
            if (playing()) {
                qw::Motion::Pose me = motion.player(ps.playernum, ps.playerStates[ps.playernum]);
                if (collision && ps.stats[0] > 0) {
                    own.smooth = number("cl_predict_smoothview");
                    own.predict = number("cl_nopred") == 0;
                    own.frame(ps, *collision, session->pending(), motion);
                    for (int k = 0; k < 3; k++) me.origin[k] = own.origin[k];
                    racing.frame(wall, own.origin, own.velocity, play.angles[1], play.angles[0],
                                 static_cast<uint8_t>((play.forward ? qw::kRaceForward : 0) | (play.back ? qw::kRaceBack : 0) | (play.moveleft ? qw::kRaceLeft : 0) |
                                                      (play.moveright ? qw::kRaceRight : 0) | (play.jump ? qw::kRaceJump : 0)));
                } else own.reset();
                for (int k = 0; k < 3; k++) me.angles[k] = play.angles[k];
                motion.place(ps.playernum, me);
                if (selftest > 0) {
                    for (int j = 0; j < qw::kMaxClients; j++)
                        if (j != ps.playernum && qw::playerCurrent(ps, j)) {
                            const qw::Motion::Pose p = motion.player(j, ps.playerStates[j]);
                            smoothPlayers.step(j, p.origin, p.velocity, motion.now());
                        }
                    if (ps.validSequence)
                        for (const qw::EntityState& e : ps.frames[ps.validSequence & qw::kUpdateMask].entities) {
                            const qw::Motion::Pose p = motion.entity(e.number, e.origin, e.angles);
                            smoothEntities.step(e.number, p.origin, p.velocity, motion.now());
                        }
                }
            } else own.reset();
            qw::GameSide* const module = session && session->active() ? session->csqc() : nullptr;
            static const qw::CsqcView kNoView;
            const qw::CsqcView* view = &kNoView;
            if (module && !ps.intermission) {
                qw::CsqcFrame f;
                f.motion = &motion;
                // A spectator's module still draws what only it is told of (rockets, spikes, doors), from the last frame's eye.
                const int who = playing() ? ps.playernum : scene.tracked;
                const qw::Motion::Pose me = who >= 0 ? motion.player(who, ps.playerStates[who]) : qw::Motion::Pose{};
                for (int k = 0; k < 3; k++) {
                    f.origin[k] = who >= 0 ? me.origin[k] : cam.origin[k];
                    f.velocity[k] = playing() ? own.velocity[k] : me.velocity[k];
                    f.angles[k] = playing() ? play.angles[k] : cam.angles[k];
                }
                f.origin[2] -= own.crouch();
                f.onground = own.onground;
                f.track = who;
                SDL_GetWindowSizeInPixels(win, &f.width, &f.height);
                f.game = !menu.open && !console.open && !hudEditing && !raceView;
                view = &module->frame(f, session->pending());
                if (playing() && view->drawn && view->moved && ps.stats[0] > 0) {
                    qw::Motion::Pose at = me;
                    for (int k = 0; k < 3; k++) { at.origin[k] = view->origin[k]; own.velocity[k] = view->velocity[k]; }
                    motion.place(ps.playernum, at);
                }
            }
            if (selftest > 0 && playing() && collision && ps.stats[0] > 0)
                smoothEye.step(0, motion.player(ps.playernum, ps.playerStates[ps.playernum]).origin, own.velocity, motion.now());
            float shaft = settings.fakeShaft;
            for (const char* key : {"truelightning", "fakeshaft"})  // the server may limit it
                if (const auto it = ps.serverinfo.find(key); it != ps.serverinfo.end() && !it->second.empty()) shaft = std::min(shaft, std::clamp(qw::realOf(it->second.c_str()), 0.0f, 1.0f));
            qw::buildScene(ps, flying ? qw::kNobody : track, scene, {(settings.chaseCam && !playing()) || splitCount() > 1, &motion, collision ? &*collision : nullptr, shaft,
                                                                              cvarInt("cl_muzzleflash"), cvarInt("r_powerupglow"), cvarFloat("r_explosionlight"),
                                                                              cvarInt("r_drawvweps") && !cvarInt("cl_novweps") && !(assets && !assets->art.body.empty()) ? &vwep : nullptr, [&] { const int k = cvarInt("r_explosiontype"); return k == 0 || k == 1 || k == 7 || k == 8; }(), cvarInt("r_explosiontype") == 8, std::clamp(cvarFloat("cl_muzzleflash_scale"), 0.0f, 1.0f), std::clamp(cvarFloat("r_powerupglow_scale"), 0.0f, 1.0f)});
            if (!playing() && !flying && !settings.chaseCam && splitCount() == 1) qw::hideTrackedEyes(scene);
            if (demo) demo->watch(scene.tracked);
            static int followed = -1;
            qw::pickViews(ps, scene.tracked, static_cast<size_t>(splitCount() - 1), split, followed);
            const bool newPacket = playing() && ps.lastSequence != teamSequence;
            if (newPacket) {
                teamSequence = ps.lastSequence;
                std::vector<std::string> mine;  // the sounds that our player made since the last packet
                if (ps.soundEventCount < teamSounds) teamSounds = 0;
                for (size_t i = ps.soundEvents.size() - static_cast<size_t>(std::min<uint64_t>(ps.soundEventCount - teamSounds, ps.soundEvents.size())); i < ps.soundEvents.size(); ++i)
                    if (const auto& e = ps.soundEvents[i]; e.entity == ps.playernum + 1 && e.sound >= 0 && static_cast<size_t>(e.sound) < ps.sounds.size()) mine.push_back(ps.sounds[e.sound]);
                teamSounds = ps.soundEventCount;
                for (const std::string& f : team.frame(ps, scene, motion.player(ps.playernum, ps.playerStates[ps.playernum]).origin, play.angles, collision ? &*collision : nullptr, mine, session->clock()))
                    if (temporary.contains(f) || settings.aliases.contains(f)) runText(f);
            }
            if (const int show = cvarInt("cl_autoshownick"); show && newPacket && !ps.spectator && ps.stats[0] > 0) {  // the server writes name, health and armour of who is in the crosshair
                static double next = 0;
                if (const double t = session->clock(); t >= next || next > t + 6) {
                    next = t + 0.05;
                    if (!aliases.contains("shownick")) next = t + 5;  // a server without it
                    else if (team.mateAhead(tallied.standby)) session->forward(show == 1 ? "shownick" : "shownick 1"), next = t + 0.5;
                }
            }
            const float shaftGlow = std::clamp(cvarFloat("r_shaftglow"), 0.0f, 1.0f);
            for (qw::SceneLight& l : scene.lights) if (l.extra) for (float& c : l.color) c *= shaftGlow;  // where a bolt lands
            if (view->drawn) {
                if (!view->engineEntities) scene.entities.clear();
                scene.entities.insert(scene.entities.end(), view->entities.begin(), view->entities.end());
                scene.lights.insert(scene.lights.end(), view->lights.begin(), view->lights.end());
                for (const auto& t : view->trails)
                    for (const float* at : {t.from, t.to}) {
                        if (fxMode() == 2) effects.trail(t.key, t.flags, at, scene.now);
                        else particles.trail(t.key, t.flags, at, scene.now);
                    }
            }
            qw::filterScene({cvarInt("cl_deadbodyfilter"), cvarInt("cl_gibfilter") != 0, cvarInt("cl_backpackfilter") != 0, cvarInt("r_drawflame") == 0, cvarInt("cl_hidenails") != 0, cvarInt("cl_hiderockets") != 0}, scene);
            {
                const auto flies = [&](const std::string& what) {
                    int rgb = -1;
                    return qw::ProjectileColor{qw::Settings::parseRgb(cvar("gl_custom_" + what + "_color").value_or(""), rgb) ? rgb : -1, cvarInt("gl_custom_" + what + "_fullbright") != 0};
                };
                qw::colorProjectiles({flies("lg"), flies("rocket"), flies("grenade"), flies("spike")}, scene);
                if (const auto it = settings.module.find("cl_r2g"); it != settings.module.end() && it->second != "0" && parser() && std::find(parser()->models.begin(), parser()->models.end(), "progs/grenade.mdl") != parser()->models.end())
                    qw::rocketsAsGrenades(scene);
            }
            if (assets && !assets->art.body.empty())  // its layout is not that of the skins
                for (qw::SceneEntity& e : scene.entities) if (qw::isBody(e.model)) e.skin.clear();
            if (assets && assets->map() == qw::kGalleryMap) {
                std::erase_if(scene.entities, [](const qw::SceneEntity& e) { return e.model.ends_with("_key.mdl"); });  // KTX marks the spawn points with keys
                if (galleryAll.empty()) galleryAll = qw::galleryPieces(assets->gallery);
                assets->gallery.sight.look(cam.origin);
                std::vector<qw::SceneEntity> shown = qw::galleryEntities(wall, assets->gallery, galleryAt, galleryUsed, &galleryAll);
                std::move(shown.begin(), shown.end(), std::back_inserter(scene.entities));
                if (const bool english = settings.language == "en"; gallerySignsOf.empty() || english != gallerySignsEnglish) gallerySignsOf = qw::gallerySigns(assets->gallery, english), gallerySignsEnglish = english;
                assets->plateFont = uiDir + "/fonts/SairaCondensed-Bold.ttf";
                for (const qw::GalleryPlate& p : gallerySignsOf) {
                    constexpr float kHalf[3] = {24, 24, 24};
                    if (!assets->gallery.sight.sees(p.at, kHalf)) continue;
                    qw::SceneEntity e;
                    e.plate = p.text;
                    std::copy_n(p.at, 3, e.origin);
                    e.angles[1] = p.yaw, e.hang[0] = p.wide, e.hang[1] = p.high;
                    scene.entities.push_back(std::move(e));
                }
            }
            const auto rgb = [&](const char* name, int other) { int c = -1; return qw::Settings::parseRgb(cvar(name).value_or(""), c) && c >= 0 ? c : other; };
            effects.blasts = cvarInt("fx_explosions"), effects.trails = cvarInt("fx_trails"), effects.impacts = cvarInt("fx_impacts");
            effects.gore = cvarInt("fx_blood"), effects.gates = cvarInt("fx_teleports"), effects.bolts = cvarInt("fx_lightning");
            effects.marks = cvarInt("fx_marks") != 0;
            effects.boltGlow = shaftGlow;
            effects.amount = std::clamp(cvarFloat("fx_amount"), 0.0f, 3.0f), effects.size = std::clamp(cvarFloat("fx_size"), 0.2f, 3.0f), effects.time = std::clamp(cvarFloat("fx_time"), 0.2f, 3.0f), effects.alpha = std::clamp(cvarFloat("fx_alpha"), 0.0f, 1.0f), effects.blastAlpha = std::clamp(cvarFloat("fx_explosions_alpha"), 0.0f, 1.0f);
            effects.blastColor = rgb("fx_explosion_color", -1), effects.trailColor = rgb("fx_trail_color", -1), effects.bloodColor = rgb("fx_blood_color", -1);
            effects.blood = std::clamp(cvarFloat("r_blood"), 0.0f, 3.0f);
            effects.explosions = particles.explosions = cvarInt("r_explosiontype");
            effects.teleports = particles.teleports = cvarInt("r_telesplash") != 0;
            if (fxMode() == 2) {
                effects.feed(ps, collision ? &*collision : nullptr, &scene);
                std::erase_if(scene.entities, [](const qw::SceneEntity& se) { return se.model == "progs/s_explod.spr"; });  // ours replaces it
            } else particles.feed(ps, scene.now);
            {  // sounds: the map's loops once per map, then every event since the last frame
                auto name = [&](int i) { return i > 0 && static_cast<size_t>(i) < ps.sounds.size() ? ps.sounds[i] : std::string(); };
                if (const bool wanted = cvarInt("cl_staticsounds") != 0; staticsKey != mapKey + (wanted ? "" : "-")) {
                    staticsKey = mapKey + (wanted ? "" : "-");
                    std::vector<qw::Mixer::Static> st;
                    if (wanted) for (const auto& s : ps.staticSounds) st.push_back({wav(name(s.sound)), s.volume, s.attenuation, {s.pos[0], s.pos[1], s.pos[2]}});
                    mixer.setStatics(std::move(st));
                }
                if (ps.soundEventCount < soundSeen) soundSeen = 0;
                const bool quietRace = cvarInt("s_silent_racing") != 0;
                const size_t fresh = static_cast<size_t>(std::min<uint64_t>(ps.soundEventCount - soundSeen, ps.soundEvents.size()));
                for (size_t i = ps.soundEvents.size() - fresh; i < ps.soundEvents.size(); ++i) {
                    const auto& e = ps.soundEvents[i];
                    if (e.local) {
                        if (const auto* sound = wav(e.local)) mixer.start(-1, 0, sound, 1, 0, e.pos), ++soundsStarted;
                        else ++soundsMissing;
                    } else if (e.sound < 0) mixer.stop(e.entity, e.channel);
                    else if (quietRace && qw::otherRacer(ps, flying ? qw::kNobody : track, e.entity)) continue;
                    else if (module && module->heard(e.entity, e.channel, name(e.sound), e.volume, e.attenuation, e.pos)) continue;  // it played already
                    else if (const qw::Wav* w = wav(name(e.sound))) { mixer.start(e.entity, e.channel, w, e.volume, e.attenuation, e.pos); ++soundsStarted; }
                    else ++soundsMissing;
                }
                soundSeen = ps.soundEventCount;
                if (module)
                    for (const qw::CsqcSound& s : module->takeSounds()) {
                        if (s.name.empty()) mixer.stop(s.entity, s.channel);
                        else if (const qw::Wav* w = wav(s.name)) { mixer.start(s.entity, s.channel, w, s.volume, s.attenuation, s.pos); ++soundsStarted; }
                        else ++soundsMissing;
                    }
                if (ps.tempEventCount < tempSeen) tempSeen = 0;
                static std::minstd_rand dice;
                for (size_t i = ps.tempEvents.size() - static_cast<size_t>(std::min<uint64_t>(ps.tempEventCount - tempSeen, ps.tempEvents.size()));
                     i < ps.tempEvents.size(); ++i)  // explosions, nails on walls: the client's own sounds
                    if (const char* f = qw::tempEventSound(ps.tempEvents[i].type, dice())) {
                        if (const qw::Wav* w = wav(f)) { mixer.start(-1, 0, w, 1, 1, ps.tempEvents[i].pos); ++soundsStarted; ++impactSounds; }
                        else ++soundsMissing;
                    }
                tempSeen = ps.tempEventCount;
            }
            const bool disguises = ps.serverinfo.contains("*gamedir") && ps.serverinfo.at("*gamedir") == "fortress";  // no colours of ours there
            qw::forceLooks(ps, scene.tracked >= 0 ? scene.tracked : ps.spectator ? -1 : ps.playernum,
                           qw::allowedLooks({settings.teamColor, settings.enemyColor, settings.teamSkin, settings.enemySkin, settings.noSkins, cvarInt("teamforceskins"), cvarInt("enemyforceskins"),
                            {powerSkin("teamquadskin"), powerSkin("teampentskin"), powerSkin("teambothskin")}, {powerSkin("enemyquadskin"), powerSkin("enemypentskin"), powerSkin("enemybothskin")},
                            disguises ? -1 : rgb("r_teamskincolor", -1), disguises ? -1 : rgb("r_enemyskincolor", -1), cvarInt("r_skincolormode"), cvarInt("r_skincolormodedead")}, demo || ps.spectator ? 0 : std::atoi(ps.serverinfo.contains("fpd") ? ps.serverinfo.at("fpd").c_str() : "0")), scene);
            if (cvarInt("gl_powerupshells")) qw::powerupShells(scene);
            if (outlines() & 1) {
                qw::outlineModels(ps, scene.tracked >= 0 ? scene.tracked : ps.spectator ? -1 : ps.playernum, rgb("gl_outline_color_model", 0), rgb("gl_outline_color_team", -1),
                                  rgb("gl_outline_color_enemy", -1), cvarInt("gl_outline_use_player_color") != 0, scene);
            }
            if (ps.intermission) {
                for (int k = 0; k < 3; k++) { cam.origin[k] = ps.intermissionOrigin[k]; cam.angles[k] = ps.intermissionAngles[k]; }
                camMap = mapKey;
            } else if (scene.tracked >= 0) {
                for (int k = 0; k < 3; k++) { cam.origin[k] = scene.eye[k]; cam.angles[k] = playing() && view->drawn && view->turned ? view->angles[k] : scene.angles[k]; }
                camMap = mapKey;
                // V_CalcBob (cl_bob, cl_bobcycle, cl_bobup): view and weapon rise and fall with the walking speed
                static float bob = 0;
                if (settings.viewBob <= 0 || cvarFloat("cl_bobcycle") <= 0) bob = 0;
                else if (playing() && !own.onground) cam.origin[2] += bob;  // in the air and swimming it stays as it was
                else {
                    const auto v = walking(ps, scene.tracked);
                    const double t = wall, kCycle = cvarFloat("cl_bobcycle"), kUp = std::clamp(cvarFloat("cl_bobup"), 0.01f, 0.99f);
                    double c = std::fmod(t, kCycle) / kCycle;
                    c = c < kUp ? 3.14159265 * c / kUp : 3.14159265 + 3.14159265 * (c - kUp) / (1 - kUp);
                    const double b = std::sqrt(v[0] * v[0] + v[1] * v[1]) * settings.viewBob;
                    bob = static_cast<float>(std::clamp(b * 0.3 + b * 0.7 * std::sin(c), -7.0, 4.0));
                    cam.origin[2] += bob;
                }
                if (const float h = cvarFloat("v_viewheight"); h != 0) cam.origin[2] += std::clamp(h, -7.0f, 4.0f) - bob, bob = std::clamp(h, -7.0f, 4.0f);  // in place of the bob
                {
                    qw::ViewKick::Vars k{cvarFloat("cl_rollangle"), cvarFloat("cl_rollspeed"), cvarFloat("cl_rollalpha"), cvarFloat("v_kicktime"), cvarFloat("v_kickroll"), cvarFloat("v_kickpitch"), cvarInt("v_gunkick") != 0};
                    if (playing() && settings.ruleset != "default") k.rollAngle = std::clamp(k.rollAngle, 0.0f, 5.0f);
                    float fw[3], rt[3], up[3];
                    qw::angleVectors(cam.angles, fw, rt, up);
                    if (ps.damageCount != kickHurt && !ps.mvd) {
                        float d[3], len = 0;
                        for (int a = 0; a < 3; a++) d[a] = ps.damageFrom[a] - cam.origin[a], len += d[a] * d[a];
                        len = std::max(std::sqrt(len), 1.0f);
                        if (ps.damageCount > kickHurt) viewKick.hurt(std::max(10.0f, static_cast<float>(ps.damageArmor + ps.damageBlood) * 0.5f), (d[0] * rt[0] + d[1] * rt[1] + d[2] * rt[2]) / len, (d[0] * fw[0] + d[1] * fw[1] + d[2] * fw[2]) / len, k);
                    }
                    if (ps.kickCount > kickShot && !ps.mvd) viewKick.shot(ps.kickBig);
                    kickHurt = ps.damageCount;
                    kickShot = ps.kickCount;
                    const auto v = walking(ps, scene.tracked);
                    const qw::ViewKick::Out o = viewKick.step(v[0] * rt[0] + v[1] * rt[1] + v[2] * rt[2], static_cast<float>(std::clamp(wall - kickAt, 0.0, 0.1)), k);
                    kickAt = wall;
                    if (o.pitch != 0 || o.roll != 0 || o.forward != 0) {
                        cam.angles[0] += o.pitch;
                        cam.angles[2] += o.roll;
                        for (int a = 0; a < 3; a++) cam.origin[a] += fw[a] * o.forward;
                    }
                }
                if (settings.chaseCam && !playing()) {  // cl_chasecam: 100 units behind and 16 above, pulled in by walls
                    const float y = cam.angles[1] * 3.14159265f / 180, pi = cam.angles[0] * 3.14159265f / 180;
                    const float back[3] = {cam.origin[0] - std::cos(pi) * std::cos(y) * 100, cam.origin[1] - std::cos(pi) * std::sin(y) * 100,
                                           cam.origin[2] + std::sin(pi) * 100 + 16};
                    float end[3] = {back[0], back[1], back[2]};
                    if (collision) {
                        const qw::Collision::Trace t = collision->trace({qw::Collision::Physent{}}, cam.origin, back);
                        for (int k = 0; k < 3; k++) end[k] = cam.origin[k] + (back[k] - cam.origin[k]) * std::max(0.f, t.fraction - 0.05f);
                    }
                    const float room = std::hypot(end[0] - cam.origin[0], end[1] - cam.origin[1], end[2] - cam.origin[2]);
                    for (int k = 0; k < 3; k++) cam.origin[k] = end[k];
                    if (room < 48)  // back to a wall: the body would fill the view
                        std::erase_if(scene.entities, [&](const qw::SceneEntity& e) { return scene.tracked >= 0 && !e.number && (e.slot == scene.tracked || e.holder == scene.tracked); });
                }
                // the weapon in hand: ours, or the tracked player's while spectating live (the server sends their stats)
                const bool ownStats = scene.tracked == ps.playernum || ps.mvd || (session && session->active() && ps.spectator);
                int wm = ps.stats[2];  // STAT_WEAPON: model index of the view weapon
                int gunFrame = scene.tracked >= 0 ? ps.playerStates[scene.tracked].weaponframe : 0;
                if (view->weaponModel) wm = view->weaponModel, gunFrame = view->weaponFrame;
                if (demo && cvarInt("r_viewmodellastfired")) {  // demos: the weapon the watched player shot last, not the one it waits with
                    if (!wm || ps.playerStates[scene.tracked].weaponframe || lastFired.first != scene.tracked || !lastFired.second) lastFired = {scene.tracked, wm};
                    else wm = lastFired.second;
                }
                if (playing() && cvarInt("r_viewpreselgun") && cvarInt("cl_weaponpreselect") && !ps.playerStates[scene.tracked].weaponframe) {  // the one that the next shot would use
                    static const char* const kViews[] = {"", "progs/v_axe.mdl", "progs/v_shot.mdl", "progs/v_shot2.mdl", "progs/v_nail.mdl", "progs/v_nail2.mdl", "progs/v_rock.mdl", "progs/v_rock2.mdl", "progs/v_light.mdl"};
                    const int best = qw::bestWeapon(weaponOrder, stats(), qw::heldWeapon(stats()));
                    if (const auto it = std::find(ps.models.begin(), ps.models.end(), kViews[std::clamp(best, 0, 8)]); best && it != ps.models.end()) wm = static_cast<int>(it - ps.models.begin());
                }
                const int held = ownStats && cvarInt("gl_powerupshells") && cvarInt("gl_powerupshells_weapon") ? ps.stats[15] >> 20 & 5 : 0;  // STAT_ITEMS: 1 = pentagram, 4 = quad
                const int handShell = held == 4 ? 0x3070ff : held == 1 ? 0xff2818 : held ? 0xd040ff : -1;
                if (settings.drawViewModel > 0 && !(settings.chaseCam && !playing()) && ownStats && wm > 0 && static_cast<size_t>(wm) < ps.models.size() && ps.stats[0] > 0 && (!view->drawn || view->engineWeapon))  // STAT_HEALTH: none when dead
                {
                    const float yaw = cam.angles[1] * 3.14159265f / 180, pitch = cam.angles[0] * 3.14159265f / 180, f = bob * 0.4f;
                    scene.entities.push_back({ps.models[wm], gunFrame,
                                              {cam.origin[0] + std::cos(yaw) * std::cos(pitch) * f, cam.origin[1] + std::sin(yaw) * std::cos(pitch) * f,
                                               cam.origin[2] - std::sin(pitch) * f},
                                              {-cam.angles[0], cam.angles[1], cam.angles[2]}});
                    scene.entities.back().inHand = true;
                    scene.entities.back().shell = handShell;
                }
                for (qw::SceneEntity gun : view->weapons) {  // the module's own: placed from the eye, bobbing with it
                    float fw[3], rt[3], up[3];
                    qw::angleVectors(cam.angles, fw, rt, up);
                    const float o[3] = {gun.origin[0] + bob * 0.4f, gun.origin[1], gun.origin[2]};
                    for (int k = 0; k < 3; k++) gun.origin[k] = cam.origin[k] + fw[k] * o[0] - rt[k] * o[1] + up[k] * o[2];
                    gun.angles[0] -= cam.angles[0];
                    gun.angles[1] += cam.angles[1];
                    gun.angles[2] += cam.angles[2];
                    gun.inHand = true;
                    if (gun.shell < 0) gun.shell = handShell;
                    scene.entities.push_back(std::move(gun));
                }
                if (const float shaft = qw::boltAlpha(cvarFloat("r_shaftalpha")); shaft < 1)
                    for (qw::SceneEntity& e : scene.entities) if (e.model.rfind("progs/bolt", 0) == 0) e.alpha = shaft;
                {  // ezQuake's r_viewmodelsize (0 to 1: half to all of its length) and r_viewmodeloffset (right, down, forward)
                    for (qw::SceneEntity& gun : scene.entities) if (gun.inHand) holdGun(gun, cam);
                }
            } else if (camMap != mapKey && !assets->map().empty() && mapKey.rfind(assets->map() + "#", 0) == 0) {  // nobody to follow on a new map: its spawn point (M2-D4), else keep the camera. Its models may still be coming
                if (const auto& sp = assets->spawn()) {
                    cam = qw::Camera{};
                    for (int k = 0; k < 3; k++) cam.origin[k] = sp->origin[k];
                    cam.origin[2] += 22;  // DEFAULT_VIEWHEIGHT
                    cam.angles[1] = sp->yaw;
                }
                camMap = mapKey;
                for (int k = 0; k < 3; k++) { play.angles[k] = cam.angles[k]; flySpeed[k] = 0; }
            } else if (flying) {
                qw::Usercmd c;
                if (!menu.open && !console.open && !hudEditing && !raceView) keys(c);
                qw::PmoveCmd move;
                for (int k = 0; k < 3; k++) move.angles[k] = cam.angles[k] = play.angles[k];
                move.forward = c.forward; move.side = c.side; move.up = c.up;
                move.msec = static_cast<float>(std::min(frameTime, 0.1) * 1000);
                qw::spectatorMove(qw::movevars(ps), move, cam.origin, flySpeed);
            }
            if (!playing() && !flying)  // the free camera starts looking where this one looks
                for (int k = 0; k < 3; k++) { play.angles[k] = k < 2 ? cam.angles[k] : 0; flySpeed[k] = 0; }
        }

        if (raceView) {  // through the eyes of who ran
            if (!menu.open && !console.open) raceView->advance(static_cast<float>(std::min(frameTime, 0.1)));
            const qw::RaceStep s = raceView->run().at(raceView->t);
            for (int k = 0; k < 3; k++) cam.origin[k] = s.at[k] + (k == 2 ? 22.0f : 0.0f);
            cam.angles[0] = s.pitch, cam.angles[1] = s.yaw, cam.angles[2] = 0;
        }
        if (float at[4]; std::sscanf(lookRack.c_str(), "%f %f %f %f", at, at + 1, at + 2, at + 3) == 4) {
            std::copy(at, at + 3, cam.origin);
            cam.angles[0] = 0, cam.angles[1] = at[3], cam.angles[2] = 0;
        } else if (!lookRack.empty() && assets) for (const qw::GalleryRack& k : assets->gallery.racks) if (k.id == lookRack) {
            const float yaw = k.yaw * 3.14159265f / 180;
            cam.origin[0] = k.at[0] + 290 * std::cos(yaw), cam.origin[1] = k.at[1] + 290 * std::sin(yaw), cam.origin[2] = k.at[2] + 115;
            cam.angles[0] = 0, cam.angles[1] = k.yaw + 180, cam.angles[2] = 0;
        }
        int pw = 0, ph = 0, ww = 0, wh = 0;
        SDL_GetWindowSizeInPixels(win, &pw, &ph);
        SDL_GetWindowSize(win, &ww, &wh);
        mouseScale = ww > 0 ? static_cast<float>(pw) / ww : 1;
        if (pw <= 0 || ph <= 0) { SDL_Delay(16); continue; }  // minimized

        qw::Overlay overlay;
        if (pw != uiW || ph != uiH) { screens->resize(pw, ph); uiW = pw; uiH = ph; }
        const bool hudDue = screens->due(menu, console, film || !pageOut.empty());  // else what only the documents show is left out
        qw::HudState hs;
        if (hasSource()) {
            hs.map = assets ? assets->map() : "";
            hs.source = sourceLabel;
            if (demo) {
                hs.state = demo->live() && !ready ? "connecting" : demo->finished() ? "end" : demo->paused() ? "paused" : "playing";
                hs.clock = clockText(demo->time());
            } else {
                hs.state = ready ? "live" : "connecting";
            }
            if (ready && scene.tracked >= 0) {
                const std::string& ui = parser()->players[scene.tracked].userinfo;
                hs.player = qw::qwReadable(qw::infoStr(ui, "name"));
            }
            if (parser() && parser()->centerprintCount != centerSeen) {  // scr_centertime 2: shown from now for 2 s
                centerSeen = parser()->centerprintCount;
                centerText.clear();  // readable per line: qwReadable drops the line breaks
                const std::string& raw = parser()->centerprint;
                for (size_t a = 0, e; a <= raw.size(); a = e + 1) {
                    e = raw.find('\n', a);
                    if (e == std::string::npos) e = raw.size();
                    const std::string part = qw::qwReadable(std::string_view(raw).substr(a, e - a));
                    centerText += (a ? "\n" : "") + (cvarInt("scr_coloredtext") ? part : qw::plainText(part));
                }
                centerUntil = wall + 2;
            }
            if (wall < centerUntil) hs.center = centerText;
            if (trial) hs.center = screens->translated("Testing this PC") + "\n" + std::to_string(trial->step + 1) + " / " + std::to_string(qw::VideoTest::ladder().size()) + "\n" + screens->translated("Esc: stop");
            if (session && !session->active()) hs.center = session->progress();
            else if (hasSource() && assets && assets->loading() && assets->map().empty()) hs.center = "Loading the map...";
            if (settings.showSpeed && parser() && scene.tracked >= 0) {  // show_speed: units per second, ground plane
                const auto v = walking(*parser(), scene.tracked);
                hs.speed = std::to_string(static_cast<int>(std::sqrt(v[0] * v[0] + v[1] * v[1]) + 0.5f));
            }
            const bool customNotify = settings.hudStyle == "ezquake" && settings.showHud && cvarInt("hud_notify_show") == 1;
            const int rows = customNotify ? std::clamp(cvarInt("hud_notify_rows"), 1, 32) : settings.notifyLines;
            const double duration = customNotify ? cvarFloat("hud_notify_time") : settings.notifyTime;
            while (!notifyLines.empty() && (notifyLines.size() > static_cast<size_t>(rows) || wall - notifyLines.front().first > duration || wall < notifyLines.front().first))
                notifyLines.pop_front();
            for (const auto& [t, l] : notifyLines) hs.notify.push_back(l);
            const int most = std::clamp(cvarInt("r_tracker_messages"), 0, 30);
            const double keep = qw::numberOf(cvar("r_tracker_time").value_or("4").c_str());
            while (!kills.empty() && (kills.size() > static_cast<size_t>(most) || wall - kills.front().first > keep || wall < kills.front().first)) kills.pop_front();
            for (const auto& [t, k] : kills) {
                hs.kills.push_back(k);
                const auto has = [&look = k.look](const char* w) { return look.find(w) != std::string::npos; };
                auto& row = hs.kills.back();
                const char* a = has("team") ? "#f2d15c" : has("bad") ? "#ff8f7d" : has("good") || has("us") ? "#7cf07c" : "#e8edf4";
                if (row.left.empty()) row.left = a;
                if (row.right.empty()) row.right = has("team") || has("bad") ? a : "#e8edf4";
            }
            if (cvarInt("r_tracker_reverse")) std::reverse(hs.kills.begin(), hs.kills.end());
            hs.killsScale = std::clamp(cvarFloat("r_tracker_scale"), 0.5f, 3.0f);
            hs.killsGap = std::clamp(cvarFloat("r_tracker_row_spacing"), -8.0f, 32.0f) / 8;
            hs.killsIcons = std::clamp(cvarFloat("r_tracker_images_scale"), 0.3f, 3.0f);
            hs.killsRight = cvarInt("r_tracker_align_right") != 0;
            hs.killsWeaponFirst = cvarInt("r_tracker_weapon_first") != 0;
            hs.killsNamed = !cvarInt("r_tracker_images");
            hs.swapped = cvarInt("cl_hudswap") != 0;
            if (const int who = scene.tracked; cvarInt("mvd_status") && ready && demo && !demoFile.empty() && parser()->mvd && settings.showHud && !flying && !parser()->intermission && who >= 0)
                if (const qw::DemoMoments* all = seeker.of(demoFile)) {
                    hs.took[0] = qw::qwReadable(qw::infoStr(parser()->players[static_cast<size_t>(who)].userinfo, "name"));
                    const qw::PlayerTally t = qw::tallyOf(*all, hs.took[0], demo->time());
                    for (const int k : {11, 10, 9, 12, 4, 5}) {
                        std::string name = qw::kItemKinds[k].key;
                        for (char& ch : name) ch = static_cast<char>(ch - 32);
                        if (t.took[static_cast<size_t>(k)] || k != 9) hs.took[1] += (hs.took[1].empty() ? "" : ", ") + name + " " + std::to_string(t.took[static_cast<size_t>(k)]);
                    }
                    for (const auto& [name, n] : {std::pair{"quad", t.quads}, {"pent", t.pents}, {"ring", t.rings}})
                        if (n) hs.took[1] += std::string(", ") + name + " " + std::to_string(n);
                    char b[160];
                    const auto word = [&](const char* s) { return screens->translated(s); };
                    std::snprintf(b, sizeof b, "%s: %d. %s %d s, %d %s.", word("Deaths").c_str(), t.deaths, word("Alive for").c_str(), static_cast<int>(t.life), t.lifeFrags, word("frags").c_str());
                    hs.took[2] = b;
                    if (t.deaths) std::snprintf(b, sizeof b, " %s: %d s, %.1f %s.", word("Usual life").c_str(), static_cast<int>(t.usualLife), t.usualFrags, word("frags").c_str()), hs.took[2] += b;
                }
            hs.cast.on = ready && !parser()->intermission && castWanted();
            hs.cast.off.clear();
            for (auto [in, piece] = std::pair{std::istringstream(cvar("viewer_hud_off").value_or("")), std::string()}; in >> piece;) hs.cast.off += "no-" + piece + " ";
            if (hs.cast.on) {
                const qw::SvcParser& ps = *parser();
                qw::HudState::Cast& cast = hs.cast;
                if (hs.kills.size() > 5) hs.kills.erase(hs.kills.begin(), hs.kills.end() - 5);  // the team list starts below
                const int who = scene.tracked;
                const auto shown = [&](const std::string& s) { return qw::qwReadable(s); };
                const auto armorLook = [](int items) { return std::string(items & 32768 ? "red" : items & 16384 ? "yellow" : items & 8192 ? "green" : ""); };
                // When each powerup was taken: seen from the change of the player's items, so it is not known of one already held.
                static constexpr int kPower[] = {4194304, 1048576, 524288};
                static constexpr const char* kPowerName[] = {"QUAD", "PENT", "RING"};
                static std::array<std::array<double, 3>, qw::kMaxClients> since;
                static std::array<int, qw::kMaxClients> held;
                static double seenAt = -1;
                const bool fresh = seenAt < 0 || ps.now < seenAt || ps.now - seenAt > 2;  // another game, or a jump in the demo
                seenAt = ps.now;
                int number = 0;
                const auto teams = castTeams();
                // The small map: its picture is drawn on another thread, once per map and view.
                struct MapJob { qw::MiniMapView view; qw::Picture picture; };
                static std::future<MapJob> mapJob;
                static std::string mapDrawn, mapAsked;  // names of pictures
                static qw::MiniMapView mapView;
                const int mapKind = std::clamp(cvarInt("viewer_map"), 0, 2);
                const std::string mapName = assets && assets->world() && !assets->map().empty() ? "@" + std::filesystem::path(assets->map()).stem().string() + "-" + std::to_string(mapKind) + (mapKind == 2 ? "-" + std::to_string(mapTurn) + "-" + std::to_string(mapLean) : "") : "";
                static int pictures = 0;  // every picture has a name of its own, so that the interface can let go of the old one
                static std::string mapPicture;
                if (mapJob.valid() && mapJob.wait_for(std::chrono::seconds(0)) == std::future_status::ready) {
                    MapJob done = mapJob.get();
                    mapView = done.view;
                    mapDrawn = mapAsked;
                    if (!mapPicture.empty()) mapPictures.erase(mapPicture), screens->dropPicture(mapPicture);
                    mapPicture = "@map" + std::to_string(++pictures);
                    mapPictures[mapPicture] = std::move(done.picture);
                }
                if (mapKind && !mapName.empty() && mapName != mapDrawn && !mapJob.valid()) {
                    mapAsked = mapName;
                    mapJob = std::async(std::launch::async, [shape = qw::miniMapShape(*assets->world()), tilted = mapKind == 2, turn = static_cast<float>(mapTurn), lean = static_cast<float>(mapLean)] {
                        const qw::MiniMapView v = qw::miniMapView(shape, tilted, turn, lean);
                        return MapJob{v, qw::drawMiniMap(shape, v, 768)};
                    });
                }
                const bool mapped = mapKind && !mapName.empty() && mapDrawn.substr(0, mapDrawn.find('-')) == mapName.substr(0, mapName.find('-'));  // while the view turns, the one before stays
                static std::vector<qw::HudState::Cast::Mark> marks;
                static double marksAt = -1;
                const bool remark = mapped && (wall < marksAt || wall - marksAt >= 1.0 / 60);  // the eye asks no more of it
                std::vector<qw::HudState::Cast::Mark> people;
                struct Fallen { std::array<float, 3> at; double when; std::string color; };
                static std::deque<Fallen> fallen;
                static std::array<bool, qw::kMaxClients> wasDead;
                if (fresh) fallen.clear(), wasDead.fill(true);
                const auto mark = [&](const float at[3], std::string kind, std::string text, const std::string& color) {
                    const auto xy = mapView.at(at);
                    char l[16], t[16];
                    std::snprintf(l, sizeof l, "%.1f%%", static_cast<double>(xy[0]) * 100);
                    std::snprintf(t, sizeof t, "%.1f%%", static_cast<double>(xy[1]) * 100);
                    return qw::HudState::Cast::Mark{std::move(kind), std::move(text), l, t, color, "none"};
                };
                std::vector<qw::HudState::Frags> sides;
                std::array<qw::HudState::Cast::Player, qw::kMaxClients> rows;
                for (const auto& [name, players] : teams) {
                    qw::HudState::Cast::Team t{shown(name), "", {}};
                    int sum = 0;
                    for (const qw::Watched& p : players) {
                        const auto at = static_cast<size_t>(p.slot);
                        const std::string& info = ps.players[at].userinfo;
                        const std::string color = colorCss(qw::topOf(qw::playerColors(info)));
                        if (t.color.empty()) t.color = color;
                        sum += p.frags;
                        const bool known = p.health > -1000;
                        qw::HudState::Cast::Player row;
                        row.tag = std::to_string(++number);
                        for (size_t k = 0; k < 3; k++) {
                            if (fresh) since[at][k] = -1;
                            else if (known && p.items & ~held[at] & kPower[k]) since[at][k] = ps.now;
                            if (known && p.items & kPower[k] && row.tag.size() < 3) row.tag = kPowerName[k];
                        }
                        held[at] = p.items;
                        const bool gone = known && p.health <= 0;
                        float place[3] = {}, yaw = 0;
                        bool placed = false;
                        if (p.slot == who && !flying) std::copy_n(scene.eye, 3, place), yaw = scene.angles[1], placed = true;
                        else for (const qw::SceneEntity& e : scene.entities)
                            if (e.slot == p.slot && e.holder < 0 && !e.inHand) { std::copy_n(e.origin, 3, place), yaw = e.angles[1], placed = true; break; }
                        if (placed && gone && !wasDead[at]) fallen.push_back({{place[0], place[1], place[2]}, ps.now, color});
                        if (placed || !gone) wasDead[at] = gone;
                        if (remark && placed && !gone) {
                            std::string kind = p.slot == who ? "pl me" : "pl";
                            if (p.items & 4194304) kind += " quad";
                            else if (p.items & 1048576) kind += " pent";
                            else if (p.items & 524288) kind += " ring";
                            auto k = mark(place, kind, std::to_string(number), color);
                            k.turn = "rotate(" + std::to_string(std::lround(mapView.turn(yaw))) + "deg)";
                            people.push_back(std::move(k));
                        }
                        row.name = shown(qw::infoStr(info, "name"));
                        row.me = p.slot == who;
                        if (known) {
                            row.dead = p.health <= 0;
                            row.health = std::to_string(std::max(p.health, 0));
                            row.healthLook = p.health <= 25 ? "low" : p.health <= 50 ? "mid2" : "";
                            row.armor = std::to_string(p.armor);
                            row.armorLook = p.armor > 0 ? armorLook(p.items) : "";
                            if (!row.dead) row.guns = p.items & 32 ? p.items & 64 ? "RL LG" : "RL" : p.items & 64 ? "LG" : "";
                        }
                        if (teams.size() == 1 && players.size() == 2) sides.push_back({std::to_string(p.frags), color, "", row.name});  // a duel
                        rows[at] = row;
                        t.players.push_back(std::move(row));
                    }
                    if (teams.size() > 1) sides.push_back({std::to_string(sum), t.color, "", t.name});
                    if (t.name.empty()) t.name = "PLAYERS", t.color.clear();
                    if (number <= 16) cast.teams.push_back(std::move(t));  // more would run out of the screen
                }
                if (sides.size() == 2) cast.a = sides[0], cast.b = sides[1];
                if (const bool whole = cvarInt("hud_teamholdbar_show") != 0, items = cvarInt("hud_teamholdinfo_show") != 0; whole || items) {
                    const Holding h = holding(items);
                    for (size_t k = whole ? 0 : 1; k < h.rows.size(); k++) {
                        const int part = h.rows[k].share;
                        cast.hold.push_back({std::string(k ? "" : "all") + (part < 0 ? " free" : ""), h.rows[k].name, std::to_string(std::max(part, 0)) + "%", std::to_string(part < 0 ? 0 : 100 - part) + "%", colorCss(h.colors[0]), colorCss(h.colors[1])});
                    }
                }
                while (!fallen.empty() && ps.now - fallen.front().when > 4) fallen.pop_front();
                if (remark) {  // items below, then the fallen, then the players, the one on camera last
                    struct Spot { std::array<float, 3> at; int kind; bool up; };
                    static std::vector<Spot> spots;  // where items were seen
                    static std::string spotsOf;
                    if (spotsOf != assets->map()) spotsOf = assets->map(), spots.clear();
                    for (Spot& s : spots) s.up = !ps.mvd;  // a live spectator is not told of what is out of sight
                    for (const qw::SceneEntity& e : scene.entities) {
                        if (e.slot >= 0 || e.holder >= 0 || e.inHand) continue;
                        for (int k = 0; k < 13; k++) {
                            const qw::ItemKind& kind = qw::kItemKinds[k];
                            if (!kind.model || e.model != kind.model || (e.model == "progs/armor.mdl" && e.skinnum != kind.skin)) continue;
                            const auto it = std::find_if(spots.begin(), spots.end(), [&](const Spot& s) { return s.kind == k && std::fabs(s.at[0] - e.origin[0]) + std::fabs(s.at[1] - e.origin[1]) < 32; });
                            if (it != spots.end()) it->up = true;
                            else if (spots.size() < 64) spots.push_back({{e.origin[0], e.origin[1], e.origin[2]}, k, true});
                        }
                    }
                    const auto due = demo ? demo->items().due(ps.now, 60) : std::vector<qw::ItemClock::Entry>{};
                    marks.clear();
                    for (const Spot& s : spots) {
                        const qw::ItemKind& kind = qw::kItemKinds[s.kind];
                        std::string text = kind.key, look = s.up ? "it" : "it out";
                        for (char& ch : text) if (ch >= 'a' && ch <= 'z') ch = static_cast<char>(ch - 32);
                        if (!s.up)
                            for (const auto& e : due)
                                if (e.kind == s.kind && !e.pack && e.due > ps.now && std::fabs(e.at[0] - s.at[0]) + std::fabs(e.at[1] - s.at[1]) < 64) { text += " " + std::to_string(static_cast<int>(std::ceil(e.due - ps.now))), look = e.due - ps.now <= 5 ? "it soon" : "it wait"; break; }
                        marks.push_back(mark(s.at.data(), look, text, kind.css));
                    }
                    for (const Fallen& f : fallen) marks.push_back(mark(f.at.data(), "dead", "X", f.color));
                    std::stable_sort(people.begin(), people.end(), [](const auto& a, const auto& b) { return (a.kind.rfind("pl me", 0) == 0) < (b.kind.rfind("pl me", 0) == 0); });
                    marks.insert(marks.end(), people.begin(), people.end());
                    marksAt = wall;
                }
                if (mapped) cast.mapImage = "wad:" + mapPicture, cast.marks = marks;
                // The heat map (viewer_heat): where whoever is on camera, their team or everyone was in the whole demo.
                static std::string heatOf, heatPicture;
                std::string heatWanted;
                std::set<std::string> heatNames;
                const int heatKind = mapped && demo && split.empty() ? std::clamp(cvarInt("viewer_heat"), 0, 3) : 0;
                const qw::DemoMoments* told = heatKind ? seeker.of(demoFile) : nullptr;
                if (told && (heatKind == 3 || who >= 0)) {
                    std::string side;
                    for (const auto& [name, players] : teams) for (const qw::Watched& p : players) if (p.slot == who) side = name;
                    for (const auto& [name, players] : teams)
                        for (const qw::Watched& p : players)
                            if (heatKind == 3 || p.slot == who || (heatKind == 2 && !side.empty() && name == side)) heatNames.insert(qw::qwReadable(qw::infoStr(ps.players[static_cast<size_t>(p.slot)].userinfo, "name")));
                    heatWanted = demoFile + mapPicture + std::to_string(heatKind);
                    for (const std::string& n : heatNames) heatWanted += "\n" + n;
                }
                if (heatWanted != heatOf) {
                    heatOf = heatWanted;
                    if (!heatPicture.empty()) mapPictures.erase(heatPicture), screens->dropPicture(heatPicture), heatPicture.clear();
                    if (!heatWanted.empty()) {
                        std::vector<std::array<float, 3>> places;
                        for (const auto& [n, at] : told->places) if (heatNames.contains(told->names[n])) places.push_back(at);
                        heatPicture = "@heat" + std::to_string(++pictures);
                        mapPictures[heatPicture] = qw::heatMap(mapView, places, 192);
                    }
                }
                if (!heatPicture.empty()) cast.heatImage = "wad:" + heatPicture;
                if (!split.empty() && who >= 0) {  // a caption for each view; what tells of one player gives way
                    std::vector<int> seen = split;
                    seen.insert(seen.begin(), who);
                    for (size_t k = 0; k < seen.size(); k++) {
                        const auto at = static_cast<size_t>(seen[k]);
                        const qw::SplitLook how = splitLook();
                        const auto wide = static_cast<uint32_t>(std::max(pw, 1)), high = static_cast<uint32_t>(std::max(ph, 1));
                        const auto part = qw::viewPart(k, split.size() + 1, wide, high, how);
                        const bool small = k && how.kind == qw::SplitLook::Small;
                        const int caption = small && !cvarInt("cl_mvinsethud") ? 0 : cvarInt("cl_mvdisplayhud");
                        const std::string look = std::string(small ? "small " : "") + (!caption ? "bare " : caption == 2 && (k || how.kind == qw::SplitLook::Beside) ? "high " : "") + (cvarInt("cl_mvinsetcrosshair") ? "aim" : "");
                        const auto share = [](uint32_t v, uint32_t all) { return std::to_string(v * 100.0 / all) + "%"; };
                        static constexpr std::pair<int, const char*> kGuns[] = {{4096, "AXE"}, {1, "SG"}, {2, "SSG"}, {4, "NG"}, {8, "SNG"}, {16, "GL"}, {32, "RL"}, {64, "LG"}};
                        std::string gun;
                        for (const auto& [bit, name] : kGuns) if (ps.playerStats[at][10] == bit) gun = name;  // STAT_ACTIVEWEAPON
                        cast.views.push_back({rows[at], gun, colorCss(qw::topOf(qw::playerColors(ps.players[at].userinfo))), share(part[0], wide), share(part[1], high), share(part[2], wide), share(part[3], high), look});
                    }
                    if (const qw::SplitLook how = splitLook(); how.kind == qw::SplitLook::Small && !how.left) cast.off += "windows-right ";  // the frags give way
                    cast.teams.clear();
                    cast.mapImage.clear();
                    cast.heatImage.clear();
                }
                const MatchClock clock = matchClock(ps);
                cast.time = clock.status == "standby" ? "WARMUP" : clock.status == "countdown" ? "GET READY" : qw::matchTime(clock.limit, clock.gone);
                cast.ending = !clock.waiting() && clock.limit && clock.limit - clock.gone <= 60;
                cast.map = std::filesystem::path(hs.map).stem().string();
                for (char& ch : cast.map) if (ch >= 'a' && ch <= 'z') ch = static_cast<char>(ch - 32);
                if (who >= 0 && !flying && split.empty()) {
                    cast.pov = hs.player;
                    const auto at = static_cast<size_t>(who);
                    for (size_t k = 0; k < 3; k++)
                        if (held[at] & kPower[k]) {
                            const int left = since[at][k] < 0 ? 0 : static_cast<int>(std::ceil(30 - (ps.now - since[at][k])));
                            cast.powers.push_back({left > 0 ? std::to_string(left) : "", "", "", kPowerName[k]});
                        }
                }
                hs.player.clear();
            }
            if (const int panel = hs.cast.on ? 0 : cvarInt("hud_team"); hudDue && ready && settings.showHud && (panel == 1 || panel == 2) && !parser()->intermission) {
                const qw::SvcParser& ps = *parser();
                const int who = playing() ? ps.playernum : scene.tracked;
                const auto tp = ps.serverinfo.find("teamplay");
                const std::string mine = who >= 0 ? qw::infoStr(ps.players[static_cast<size_t>(who)].userinfo, "team") : "";
                hs.teamRight = panel == 2;
                if (!mine.empty() && tp != ps.serverinfo.end() && std::atoi(tp->second.c_str()) > 0)
                    for (const qw::Watched& w : watchedNow()) {
                        const auto at = static_cast<size_t>(w.slot);
                        const std::string& info = ps.players[at].userinfo;
                        if (w.slot == who || w.health == -1000 || qw::infoStr(info, "team") != mine) continue;
                        const std::string& nick = ps.teamInfo[at].nick;
                        const std::string name = ps.mvd || nick.empty() ? qw::infoStr(info, "name") : nick;
                        const float* pos = ps.mvd ? ps.playerStates[at].origin : ps.teamInfo[at].at;
                        const std::string place = team.location(pos), painted = team.coloredLocation(place);
                        const size_t c = painted.find("&c");
                        hs.team.push_back({settings.charset == "off" ? qw::qwReadable(name) : qw::qwGlyphs(name), qw::qwReadable(qw::funChars(place, false)),
                                           colorCss(qw::topOf(qw::playerColors(info))), w.health, w.armor, w.items, c == std::string::npos ? "" : "#" + painted.substr(c + 2, 3)});
                    }
            }
            if (const int strip = hs.cast.on ? 0 : cvarInt("hud_match"); hudDue && ready && !parser()->intermission && (strip == 2 || (strip && settings.hudStyle != "ezquake"))) {
                const qw::SvcParser& ps = *parser();
                const int who = playing() ? ps.playernum : scene.tracked;
                std::vector<std::pair<std::string, qw::MatchSide>> everyone;
                std::set<std::string> teams;
                for (int k = 0; k < qw::kMaxClients; k++) {
                    const qw::PlayerInfo& pi = ps.players[k];
                    const std::string name = qw::infoStr(pi.userinfo, "name");
                    if (name.empty() || pi.userinfo.find("\\*spectator\\1") != std::string::npos) continue;
                    everyone.push_back({qw::infoStr(pi.userinfo, "team"), {name, pi.frags, qw::playerColors(pi.userinfo), k == who}});
                    teams.insert(everyone.back().first);
                }
                const auto tp = ps.serverinfo.find("teamplay");
                const auto sides = qw::matchSides(everyone, teams.size() > 1 && tp != ps.serverinfo.end() && std::atoi(tp->second.c_str()) > 0, playing());
                const auto show = [&](const qw::MatchSide& s) {
                    return qw::HudState::Frags{std::to_string(s.frags), colorCss(qw::topOf(s.colors)), colorCss(qw::bottomOf(s.colors)), settings.charset == "off" ? qw::qwReadable(s.name) : qw::qwGlyphs(s.name)};
                };
                hs.match = !sides.empty();
                if (sides.size() > 0) hs.sideA = show(sides[0]);
                if (sides.size() > 1) hs.sideB = show(sides[1]);
                const MatchClock clock = matchClock(ps);
                hs.matchTime = clock.waiting() ? "" : qw::matchTime(clock.limit, clock.gone);
                hs.matchNote = clock.status == "standby" ? "Warmup" : clock.status == "countdown" ? "Get ready" : clock.limit && clock.gone > clock.limit ? "Overtime" : "";
                hs.matchEnding = !clock.waiting() && clock.limit && clock.limit - clock.gone <= 60;
                if (!playing() && who >= 0) hs.watching = hs.player;
                hs.player.clear();
            }
            hs.freeCamera = ready && session && flying && watching() && !hs.cast.on && settings.showHud;
            if (ready) {  // the status bar and the scoreboard
                const auto& st = parser()->stats;
                // a spectator's own stats are all zero (free-flying recorder of a .qwd): no status bar then
                const bool own = playing() || (scene.tracked >= 0 && (st[0] != 0 || st[15] != 0));
                if (own) {
                    hs.health = st[0]; hs.ammo = st[3]; hs.armor = st[4]; hs.shells = st[6]; hs.nails = st[7];
                    hs.rockets = st[8]; hs.cells = st[9]; hs.active = st[10]; hs.items = st[15];
                }
                if (!parser()->mvd && parser()->damageCount > hurtSeen) painUntil = wall + 0.2;
                hs.pain = wall < painUntil;
                hs.now = wall;
                if (own) {  // Sbar_DrawFrags: the four best
                    std::vector<std::pair<int, int>> order;
                    for (int n = 0; n < qw::kMaxClients; n++)
                        if (const std::string& ui = parser()->players[n].userinfo; !qw::infoStr(ui, "name").empty() && ui.find("\\*spectator\\1") == std::string::npos)
                            order.push_back({-parser()->players[n].frags, n});
                    std::sort(order.begin(), order.end());
                    if (order.size() > 4) order.resize(4);
                    for (const auto& [f, n] : order) {
                        const int c = qw::playerColors(parser()->players[n].userinfo);
                        const bool mine = n == (playing() ? parser()->playernum : scene.tracked);
                        hs.best.push_back({(mine ? "[" : "") + std::to_string(-f) + (mine ? "]" : ""), colorCss(qw::topOf(c)), colorCss(qw::bottomOf(c))});
                    }
                }
                hs.scores = showScores || parser()->intermission;
                if (hs.scores) {
                    const int me = playing() ? parser()->playernum : scene.tracked;
                    const qw::SvcParser& ps = *parser();
                    const auto shownName = [&](const std::string& s) { return settings.charset == "off" ? qw::qwReadable(s) : qw::qwGlyphs(s); };
                    auto info = [&](const char* k) { const auto it = ps.serverinfo.find(k); return it == ps.serverinfo.end() ? std::string() : shownName(it->second); };
                    hs.scoreTitle = info("hostname");
                    hs.scoreInfo = ps.models.size() > 1 && ps.models[1].size() > 9 ? ps.models[1].substr(5, ps.models[1].size() - 9) : "";
                    for (const std::string& more : {info("mode"), info("status")}) if (!more.empty()) hs.scoreInfo += ", " + more;
                    if (cvarInt("scr_scoreboard_showclock")) {
                        const std::time_t t = std::time(nullptr);
                        char clock[16];
                        std::strftime(clock, sizeof clock, "%H:%M:%S", std::localtime(&t));
                        hs.scoreInfo += (hs.scoreInfo.empty() ? "" : ", ") + std::string(clock);
                    }
                    hs.stats = !tally.empty() && cvarInt("scr_scoreboard_showfrags");
                    char fill[16];
                    std::snprintf(fill, sizeof fill, "#0a0d13%02x", static_cast<unsigned>(std::clamp(cvarFloat("scr_scoreboard_fillalpha"), 0.0f, 1.0f) * 255 + 0.5f));
                    hs.scoreFill = fill;
                    hs.scoreHead = cvarInt("scr_scoreboard_drawtitle");
                    hs.spectatorLabel = qw::plainText(cvar("scr_scoreboard_spectator_name").value_or(""));
                    hs.scoreBorder = !cvarInt("scr_scoreboard_borderless");
                    const bool middle = cvarInt("scr_scoreboard_centered");
                    const float size = cvarFloat("scr_scoreboard_scale"), unit = static_cast<float>(wantedScale(ph));  // positions in units of the 2D screen, as in ezQuake
                    hs.scoreLeft = middle ? "50%" : "0px";
                    hs.scoreMargin = !middle ? "0px" : hs.stats ? "-480dp" : "-360dp";
                    char move[96];
                    std::snprintf(move, sizeof move, "translate(%.0fpx, %.0fpx) scale(%.2f)", static_cast<double>(cvarFloat("scr_scoreboard_posx") * unit), static_cast<double>(cvarFloat("scr_scoreboard_posy") * unit),
                                  static_cast<double>(size > 0 ? std::clamp(size, 0.3f, 3.0f) : 1.0f));
                    hs.scoreMove = move;
                    if (const float dark = std::clamp(cvarFloat("scr_scoreboard_fadescreen"), 0.0f, 1.0f); dark > 0) {
                        std::snprintf(fill, sizeof fill, "#000000%02x", static_cast<unsigned>(dark * 255 + 0.5f));
                        hs.scoreFade = fill;
                    }
                    // scr_scoreboard_forcecolors: in the colours of teamcolor and enemycolor, where the server lets them be used
                    const qw::ForcedLooks forced = qw::allowedLooks({settings.teamColor, settings.enemyColor}, playing() && !ps.spectator ? std::atoi(info("fpd").c_str()) : 0);
                    const std::string myTeam = me >= 0 ? qw::infoStr(ps.players[me].userinfo, "team") : "";
                    struct Sum { int frags = 0, players = 0, ping = 0, pl = 0; std::string top, bottom; };
                    std::map<std::string, Sum> teams;
                    std::vector<std::pair<int, qw::HudState::Row>> rows;
                    for (int k = 0; k < qw::kMaxClients; k++) {
                        const qw::PlayerInfo& pi = ps.players[k];
                        const std::string own = qw::infoStr(pi.userinfo, "name");
                        std::string name = shownName(own);
                        if (name.empty()) continue;
                        const std::string account = shownName(qw::infoStr(pi.userinfo, "*auth"));  // logged in at the server
                        const bool byLogin = !account.empty() && cvarInt("scr_scoreboard_login_names");
                        if (byLogin) name = account;
                        if (const int chat = std::atoi(qw::infoStr(pi.userinfo, "chat").c_str()); chat && cvarInt("scr_scoreboard_afk") && !(chat & 2 && cvarInt("scr_scoreboard_afk_style") == 1 && pi.userinfo.find("\\*spectator\\1") == std::string::npos)) name += chat & 2 ? " (afk)" : " (chat)";
                        if (pi.userinfo.find("\\*spectator\\1") != std::string::npos) {
                            hs.spectators += (hs.spectators.empty() ? "" : ", ") + (account.empty() ? "" : qw::plainText(cvar("scr_scoreboard_login_indicator").value_or(""))) + name;
                            const int seen = !cvarInt("scr_scoreboard_showtracking") ? -1 : k == ps.playernum && ps.spectator ? scene.tracked : ps.following[k];  // the server tells of the others only
                            if (seen >= 0 && ps.players[seen].userinfo.find("\\*spectator\\1") == std::string::npos)
                                if (const std::string who = shownName(qw::infoStr(ps.players[seen].userinfo, "name")); !who.empty()) {
                                    std::string how = qw::plainText(cvar("scr_scoreboard_showtracking_format").value_or(""));
                                    if (const size_t at = how.find("%n"); at != std::string::npos) hs.spectators += how.replace(at, 2, who.substr(0, std::max(1, cvarInt("scr_scoreboard_showtracking_namewidth"))));
                                }
                            continue;
                        }
                        const bool mate = k == me || (!myTeam.empty() && qw::infoStr(pi.userinfo, "team") == myTeam);
                        const int look = !cvarInt("scr_scoreboard_forcecolors") ? -1 : mate ? forced.teamColors : forced.enemyColors, c = look >= 0 ? look : qw::playerColors(pi.userinfo);
                        qw::HudState::Row r{name, shownName(qw::infoStr(pi.userinfo, "team")), std::to_string(pi.frags), std::to_string(pi.ping), std::to_string(pi.pl),
                                            std::to_string(std::max(0, static_cast<int>((ps.now - pi.entered) / 60))), colorCss(qw::topOf(c)), colorCss(qw::bottomOf(c)), k == me};
                        if (cvarInt("scr_scoreboard_afk") && cvarInt("scr_scoreboard_afk_style") == 1 && std::atoi(qw::infoStr(pi.userinfo, "chat").c_str()) & 2) r.minutes = "afk";
                        if (!account.empty()) {
                            const qw::TextRun mark = qw::colorRuns(cvar("scr_scoreboard_login_indicator").value_or(""), r.nameColor)[0];
                            r.mark = mark.text, r.markColor = mark.css;
                        }
                        if (int rgb = 0; byLogin && qw::Settings::parseRgb(cvar("scr_scoreboard_login_color").value_or(""), rgb)) {
                            char css[8];
                            std::snprintf(css, sizeof css, "#%06x", static_cast<unsigned>(rgb) & 0xffffff);
                            r.nameColor = css;
                        }
                        r.lagging = pi.ping >= 100;
                        r.losing = pi.pl > 0;
                        if (const auto t = tally.find(qw::qwReadable(own)); hs.stats && t != tally.end())
                            r.kills = std::to_string(t->second.kills), r.deaths = std::to_string(t->second.deaths), r.mates = std::to_string(t->second.mates), r.self = std::to_string(t->second.self);
                        else if (hs.stats) r.kills = r.deaths = r.mates = r.self = "0";
                        const bool lit = r.me && cvarInt("scr_scoreboard_highlightself");
                        if (const int how = cvarInt("scr_scoreboard_fillcolored"); how && (how != 2 || cvarInt("scr_scoreboard_teamsort"))) r.fill = r.top + (lit ? "80" : "38");
                        else if (lit) r.fill = "#ff8c1a3c";
                        Sum& s = teams[r.team];
                        s.frags += pi.frags; s.players++; s.ping += pi.ping; s.pl += pi.pl;
                        if (s.players == 1) { s.top = r.top; s.bottom = r.bottom; }
                        rows.push_back({pi.frags, std::move(r)});
                    }
                    if (cvarInt("scr_scoreboard_showqtvusers"))
                        for (const auto& [id, who] : ps.qtvUsers) hs.spectators += (hs.spectators.empty() ? "" : ", ") + shownName(who) + " (qtv)";
                    const std::string tp = info("teamplay");
                    hs.grouped = cvarInt("scr_scoreboard_teamsort") && teams.size() >= 2 && !tp.empty() && tp != "0";
                    std::stable_sort(rows.begin(), rows.end(), [&](const auto& a, const auto& b) {
                        if (hs.grouped && a.second.team != b.second.team) {
                            const int x = teams[a.second.team].frags, y = teams[b.second.team].frags;
                            return x != y ? x > y : a.second.team < b.second.team;
                        }
                        return a.first > b.first;
                    });
                    for (auto& [f, r] : rows) {
                        if (hs.grouped && (hs.rows.empty() || hs.rows.back().team != r.team)) {
                            const Sum& s = teams[r.team];
                            qw::HudState::Row h{r.team.empty() ? "-" : r.team, r.team, std::to_string(s.frags), std::to_string(s.ping / s.players), std::to_string(s.pl / s.players), "", s.top, s.bottom};
                            h.head = true;
                            h.lagging = s.ping / s.players >= 100;
                            h.losing = s.pl / s.players > 0;
                            hs.rows.push_back(std::move(h));
                        }
                        hs.rows.push_back(std::move(r));
                    }
                }
            }
            if (selftest > 0 && hs.state != lastHud.state)  // A3: the order of states, for the tests
                std::printf("qwnext: state %s -> %s at %s\n", lastHud.state.empty() ? "-" : lastHud.state.c_str(), hs.state.c_str(), hs.clock.c_str());
            lastHud = hs;
        }
        menu.canResume = hasSource();
        menu.inServer = session && session->active();
        menu.watches = menu.inServer && !playing();
        if (menu.open && SDL_GetTicks() - unsavedAt > 250) unsavedAt = SDL_GetTicks(), menu.unsaved = asText() != savedText;
        // --selftest-page: the page's list is complete in this frame (servers: the refresh ended; demos: listed a frame ago)
        if (!pageOut.empty() && pageName != "console" && screens->page() != pageName) screens->setPage(pageName);
        if (float tx, ty; settingsLook && pageQuery.rfind("tab-", 0) == 0 && screens->firstCentre(("#" + pageQuery).c_str(), tx, ty)) {
            act(screens->click(tx, ty));
            pageQuery.clear();
        }
        static const bool wordsOnly = pageQuery == "words";  // home:words, a picture of the menu of words; home:local, of what is behind one of them
        if (pageName == "home" && (pageQuery == "local" || wordsOnly)) { if (!wordsOnly) screens->showLocal(); pageQuery.clear(); }
        if (!pageQuery.empty() && pageQuery.rfind("tab-", 0) != 0 && screens->page() == pageName) {  // typed like a user would, for the next frame
            static std::string typed;  // SDL keeps the pointer until the event is read
            typed = std::exchange(pageQuery, {});
            SDL_Event e{};
            e.type = SDL_EVENT_TEXT_INPUT;
            e.text.windowID = SDL_GetWindowID(win);
            e.text.text = typed.c_str();
            pushOwn(e);
        }
        if (pageName == "console" && !consoleRan && frames > 3) {  // through SDL like a user: console key, text, Enter
            const SDL_WindowID wid = SDL_GetWindowID(win);
            auto push = [&](SDL_Scancode sc, SDL_Keycode k) {
                SDL_Event e{};
                e.type = SDL_EVENT_KEY_DOWN;
                e.key.scancode = sc;
                e.key.key = k;
                e.key.down = true;
                e.key.windowID = wid;
                pushOwn(e);
            };
            static const char* const lines[] = {"`", "name console test", "help", "bogus"};  // "`": the toggle's own text
            push(SDL_SCANCODE_GRAVE, SDLK_GRAVE);
            for (const char* line : lines) {
                SDL_Event e{};
                e.type = SDL_EVENT_TEXT_INPUT;
                e.text.windowID = wid;
                e.text.text = line;
                pushOwn(e);
                if (line != lines[0]) push(SDL_SCANCODE_RETURN, SDLK_RETURN);
            }
            consoleRan = true;
        }
        const bool consoleDone = [&] {
            for (const std::string& l : console.lines())
                if (l.rfind("unknown command: bogus", 0) == 0) return true;
            return false;
        }();
        const bool pageDone = !pageOut.empty() && (pageName == "servers" || pageName == "cast" ? browsed && !browser.busy() : pageName == "league" ? browsed && !browser.busy() && !league.busy() && ++settled > 60 : pageName == "home" ? mapsListed && demosListed && !figure.loading() && figure.settled() && !logo.loading() && ++settled > 30 : pageName == "jump" ? jumpsListed && ++settled > 3 : pageName == "demos" ? demosListed && (!demo || (seeker.of(demoFile) && ++settled > 3))
                                                       : pageName == "console" ? consoleDone && screens->consoleShown() : screens->page() == "settings" && (!settingsLook || (pageQuery.empty() && ++settled > 30)));
        if (settingsLook && settled == 5) screens->moveOption(1);  // as the down arrow does: selects the first row  // the colours of buttons fade in
        if (menu.open && (screens->page() == "servers" || screens->page() == "cast" || screens->page() == "league") && !browsed) act(qw::Menu::Action::Refresh);
        if (menu.open && screens->page() == "home" && !mapsListed) {
            std::vector<std::string> here;
            for (const std::string& f : vfs->folders("maps", true))
                if (f.size() > 4 && f.ends_with(".bsp") && f.rfind("b_", 0) != 0 && qw::LocalServer::safeMap(f.substr(0, f.size() - 4))) here.push_back(f.substr(0, f.size() - 4));  // b_*: ammunition boxes
            screens->setMaps(std::move(here));
            mapsListed = true;
        }
        if (cvarInt("menu_league") && (leagueTest || (selftest <= 0 && !timedemo && pageName.empty()))) account.start();
        account.watch(menu.open && screens->page() == "league");
        leagueFrame();
        if (menu.open && screens->page() == "league") {
            const std::string mode = cvar("league_mode").value_or(""), region = cvar("league_region").value_or("");
            league.refresh(mode, region, hubFolder());
            league.poll();
            qw::LeagueView v{league.news(), mode, region, league.busy() ? "loading" : league.failed() ? "failed" : "", leagueFound.server, leagueNote};
            leagueShown(v);
            for (qw::LeaguePlayer& p : v.news.ladder) p.me = qw::lowerName(p.name) == qw::lowerName(qw::plainName(settings.name));
            screens->setLeague(std::move(v));
        }
        if (!menu.open || screens->page() != "home") mapsListed = false;  // a map put there meanwhile
        if (!menu.open || screens->page() != "jump") jumpsListed = false;
        else if (!jumpsListed) jumpsListed = true, listJumps();
        if (!menu.open || (screens->page() != "demos" && screens->page() != "home")) demosListed = false;
        else if (const bool wanted = hubShown && screens->page() == "demos"; !demosListed || wanted != hubListed) {
            demosListed = true;
            if ((hubListed = wanted)) {
                hub.refresh(hubFolder());
                std::vector<qw::DemoFile> rows;
                for (const qw::HubDemo& d : hub.demos()) rows.push_back({"hub:" + d.file, d.players, d.match, d.date, !qw::hubSaved(hubFolder(), d.file).empty() ? "saved" : ""});
                screens->setDemos(std::move(rows), true);
            } else screens->setDemos(listDemos(basedir, gameFolder("demo_dir", "qwnext/demos")));
        }
        if (mapComing.valid() && mapComing.wait_for(std::chrono::seconds(0)) == std::future_status::ready) {
            const std::string why = mapComing.get();
            menu.status = why;
            if (why.empty() && !hasSource() && openSource(std::string(mapFor))) menu.open = false;
        }
        if (qw::DemoPacker::Result r; packer.poll(r)) {
            demosListed = false;
            char b[160];
            std::snprintf(b, sizeof b, "Demos changed: %d, %.1f MB before, %.1f MB now.", r.files, r.before / 1048576.0, r.after / 1048576.0);
            menu.status = b;
            if (r.failed) menu.status += " Left as they were: " + std::to_string(r.failed) + " (" + r.error + ")";
            console.print(menu.status);
        }
        if (hub.poll()) {
            demosListed = false;
            menu.status = leagueNote = hub.error();
            if (const std::string file = hub.takeFile(); !file.empty()) {
                leagueNote.clear();
                if (menu.open && (screens->page() == "demos" || screens->page() == "league") && !playing()) {
                    if (openSource(file)) menu.open = false;
                } else console.print("demo saved: " + file);
            }
        }
        matchFrame();
        browser.poll(SDL_GetTicksNS() / 1e6);
        if (sought.asked && !browser.busy()) {
            sought.asked = false;
            int found = 0;
            std::string where, who;
            for (const qw::ServerInfo& s : browser.servers())
                for (const auto& person : s.people) {
                    const std::string name = qw::qwReadable(person.name);
                    if (qw::lowerName(name).find(sought.name) == std::string::npos) continue;
                    if (++found == 1) where = s.addr.str(), who = name;
                    if (found <= 20) console.print(name + (person.spectator ? " watches " : " plays ") + "on " + s.addr.str() + "  " + s.map + "  " + s.name);
                }
            if (!found) console.print("find: nobody called " + sought.name + " on the servers of the list (F5 on the Servers page asks again)");
            if (found && sought.follow) runCommand({"observe", where}), sought.follower = who;
        }
        if (!sought.follower.empty() && session && session->active() && watching() && followName(sought.follower)) sought.follower.clear(), autoTrack = false;
        {  // FPS counter, always on: frames and the mean frame time over the last half second
            static Uint64 fpsSince = SDL_GetTicksNS();
            static unsigned fpsFrames = 0;
            static double slowest = 0;
            slowest = std::max(slowest, frameTime);
            ++fpsFrames;
            const Uint64 t = SDL_GetTicksNS();
            if (t - fpsSince >= 500000000ull) {
                const double secs = (t - fpsSince) / 1e9;
                char b[64];
                std::snprintf(b, sizeof b, "%.0f fps  %.2f ms", fpsFrames / secs, secs * 1000 / fpsFrames);
                std::string line = settings.showFps && !film ? b : "";
                if (settings.showPing && playing() && parser()) {  // show_ping: our own ping from the scoreboard updates
                    const int pg = parser()->players[parser()->playernum % qw::kMaxClients].ping;
                    line += (line.empty() ? "" : "  ") + std::to_string(pg) + " ms ping";
                }
                ezSeen.fps = static_cast<int>(fpsFrames / secs + 0.5);
                ezSeen.minFps = slowest > 0 ? static_cast<int>(1 / slowest) : 0;
                ezSeen.frameTime = secs * 1000 / fpsFrames, ezSeen.slowest = slowest * 1000;
                netExtra.fps = static_cast<float>(fpsFrames / secs), netExtra.worstFrame = static_cast<float>(slowest * 1000);
                slowest = 0;
                screens->setFps(settings.hudStyle == "ezquake" && settings.showHud && ezHud.box("fps") ? "" : line);
                fpsSince = t;
                fpsFrames = 0;
            }
        }
        if (std::string c = screens->takeCommand(); !c.empty()) runBind(c, true);
        const auto f1 = Clock::now();
        qw::gDoing = "the menu and the HUD";
        const bool gallery = assets && assets->map() == qw::kGalleryMap;
        const qw::Wide bent(cvarInt("fov_natural") && split.empty() ? std::clamp(cvarFloat("fov_natural_scale"), 0.0f, 1.0f) : 0.0f, static_cast<float>(zoomed ? 50 : settings.fov));
        const auto project = [&, d2r = 3.14159265f / 180](const float at[3], float& sx, float& sy, float side = 0) {  // to pixels; SIDE: units to the right. The depth
            const float p = cam.angles[0] * d2r, y = cam.angles[1] * d2r;
            const float fw[3] = {std::cos(p) * std::cos(y), std::cos(p) * std::sin(y), -std::sin(p)};
            const float rt[3] = {std::sin(y), -std::cos(y), 0};
            const float up[3] = {rt[1] * fw[2] - rt[2] * fw[1], rt[2] * fw[0] - rt[0] * fw[2], rt[0] * fw[1] - rt[1] * fw[0]};
            const float d[3] = {at[0] - cam.origin[0] + rt[0] * side, at[1] - cam.origin[1] + rt[1] * side, at[2] - cam.origin[2]};
            const float z = d[0] * fw[0] + d[1] * fw[1] + d[2] * fw[2];
            float u = (d[0] * rt[0] + d[1] * rt[1] + d[2] * rt[2]) / z, v = (d[0] * up[0] + d[1] * up[1] + d[2] * up[2]) / z;
            bent.place(u, v);
            sx = pw / 2.f * (1 + u);
            sy = ph / 2.f - pw / 2.f * v;
            return z;
        };
        {  // scr_damage_floating, scr_damage_hitbeep: how much we took from whom
            struct Leap { double when; uint64_t turn; float nearness; float at[3]; std::string text; };
            static std::deque<Leap> leaps;
            static uint64_t seen = 0;
            const qw::SvcParser* ps = hasSource() ? parser() : nullptr;
            const bool numbers = cvarInt("scr_damage_floating") != 0, beep = cvarInt("scr_damage_hitbeep") != 0;
            if ((numbers || beep) && session && session->active() && !settings.info.contains("di")) runCommand({"setinfo", "di", "1"});  // KTX tells it only to who asks
            if (!ps || ps->damageDoneCount < seen) seen = ps ? ps->damageDoneCount : 0, leaps.clear();
            if (ps && ps->damageDoneCount > seen) {
                const size_t fresh = static_cast<size_t>(std::min<uint64_t>(ps->damageDoneCount - seen, ps->damageDone.size()));
                bool heard = false;
                for (size_t i = ps->damageDone.size() - fresh; i < ps->damageDone.size(); ++i) {
                    const auto& d = ps->damageDone[i];
                    if (ps->now - d.when > 0.5) continue;  // a demo jumped over it
                    heard = true;
                    if (!numbers) continue;
                    Leap l{wall, seen + i, std::clamp(std::hypot(d.at[0] - cam.origin[0], d.at[1] - cam.origin[1], d.at[2] - cam.origin[2]) / 300, 0.1f, 1.0f),
                           {d.at[0], d.at[1], d.at[2] + 28 + cvarFloat(playing() ? "scr_damage_offset_ingame" : "scr_damage_offset_spectator")},
                           (d.team ? "&cf55" : d.splash ? "&cff5" : "&c7f7") + std::to_string(d.damage)};
                    leaps.push_back(std::move(l));
                    if (leaps.size() > qw::SvcParser::kMaxDamageDone) leaps.pop_front();
                }
                seen = ps->damageDoneCount;
                static const float here[3] = {0, 0, 0};
                if (heard && beep) {
                    const qw::Wav* w = wav("dmg-notification.wav");
                    if (!w) w = wav("misc/menu2.wav");  // ezQuake brings no file of its own either
                    if (w) mixer.start(-1, 0, w, 1, 0, here), ++hitBeeps;
                }
            }
            while (!leaps.empty() && wall - leaps.front().when >= 1.5) leaps.pop_front();
            if (numbers && ps && !ps->intermission && !menu.open) {
                const float unit = static_cast<float>(wantedScale(ph));
                std::vector<qw::DamageTag> shown;
                for (const Leap& l : leaps) {
                    float move[2] = {0, 0}, sx = 0, sy = 0;
                    const float alpha = qw::damageLeap(static_cast<float>(wall - l.when), l.turn, l.nearness, move);
                    const float at[3] = {l.at[0], l.at[1], l.at[2] + move[1]};
                    if (alpha > 0 && project(at, sx, sy, move[0]) > 4) shown.push_back({sx / unit, sy / unit, l.text, alpha}), ++damageShown;
                }
                if (!shown.empty()) hudPainter.draw(overlay, qw::damageTags(shown, cvarFloat("scr_damage_scale")), unit);
            }
        }
        std::vector<qw::NameTag> tags;
        if ((settings.autoId || gallery) && split.empty() && hasSource() && parser() && !menu.open) {  // scr_autoid: names over the visible players
            float sx = 0, sy = 0;
            if (gallery) {
                if (galleryAll.empty()) galleryAll = qw::galleryPieces(assets->gallery);
                const bool english = settings.language == "en";
                const auto clear = [&](const float at[3]) { return !collision || collision->traceLine({qw::Collision::Physent{}}, cam.origin, at).fraction == 1; };
                float fw[3], rt[3], up[3];
                qw::angleVectors(cam.angles, fw, rt, up);
                galleryAt = qw::galleryAim(galleryAll, cam.origin, fw);
                if (galleryAt >= 0 && !clear(galleryAll[static_cast<size_t>(galleryAt)].at)) galleryAt = -1;
                const auto locked = [&](const qw::GalleryPiece& p) {  // frags still missing
                    if (p.art < qw::kArtSkin) return 0;
                    const qw::WeaponSkin& s = assets->gallery.skins.at(qw::isBody(p.model) ? "player" : qw::weaponOf(p.model)).at(static_cast<size_t>(p.art - qw::kArtSkin));
                    return std::max(0, s.frags - qw::fragsFor(frags, s.weapon));
                };
                if (std::exchange(galleryTake, false) && galleryAt >= 0) {
                    const qw::GalleryPiece& p = galleryAll[static_cast<size_t>(galleryAt)];
                    const bool closed = locked(p) > 0;
                    if (!closed && !galleryUsed(p)) {
                        for (const std::string& line : qw::Console::statements(qw::galleryCommand(p, assets->gallery))) runCommand(qw::Console::split(line));
                        static bool told = false;
                        if (!std::exchange(told, true)) notifyLines.push_back({wall, screens->translated("To keep it: Esc, Settings, Save")});
                    }
                    static const float here[3] = {0, 0, 0};
                    if (const qw::Wav* w = wav(closed ? "misc/talk.wav" : "misc/menu2.wav")) mixer.start(-1, 0, w, 1, 0, here);
                }
                if (galleryAt >= 0) {  // the walls say the rest; this line always stands at the same place, clear of the pieces
                    const qw::GalleryPiece& p = galleryAll[static_cast<size_t>(galleryAt)];
                    std::string text = std::string(english ? p.english : p.name) + ": " + qw::galleryArt(p, assets->gallery, english);
                    if (const int more = locked(p)) text += " (" + screens->translated("Locked") + ", " + std::to_string(more) + " frags)";
                    else if (galleryUsed(p)) text += " (" + screens->translated("in use") + ")";
                    hs.labels.push_back({text, std::to_string(pw / 2 - 200) + "px", std::to_string(ph * 84 / 100) + "px", "aim"});
                }
            }
            const bool mates = playing();  // then only a teammate whose //tinfo comes, and only if asked for
            const std::string mine = mates ? qw::infoStr(parser()->players[static_cast<size_t>(parser()->playernum)].userinfo, "team") : std::string();
            const float unit = static_cast<float>(wantedScale(ph));
            if (settings.autoId && (!mates || cvarInt("scr_autoid_ingame"))) for (const qw::SceneEntity& e : scene.entities) {
                // live players only: their bodies come from player states (number 0); corpses are packet entities
                if (e.slot < 0 || e.number || !qw::isBody(e.model) || e.slot == scene.tracked ||
                    e.slot >= static_cast<int>(parser()->players.size())) continue;
                const float head[3] = {e.origin[0], e.origin[1], e.origin[2] + 36};
                if (const float z = project(head, sx, sy); z < 16 || z > 2000) continue;
                if (collision) {
                    const qw::Collision::Trace t = collision->traceLine({qw::Collision::Physent{}}, cam.origin, head);
                    if (t.fraction < 1) continue;
                }
                const std::string& ui = parser()->players[e.slot].userinfo;
                const auto slot = static_cast<size_t>(e.slot);
                const auto& live = parser()->teamInfo[slot];
                const auto& x = parser()->playerStats[slot];
                qw::NameTag t{sx / unit, sy / unit, qw::infoStr(ui, "name")};
                if (t.name.empty()) continue;
                if (mates) {
                    if (parser()->now - live.when > 5 || mine.empty() || qw::infoStr(ui, "team") != mine) continue;
                    t.mate = true;
                    if (!live.nick.empty()) t.name = live.nick;
                    t.health = live.health; t.armor = live.armor; t.items = live.items;
                } else if (parser()->mvd) t.known = true, t.health = x[0], t.armor = x[4], t.items = x[15];
                tags.push_back(std::move(t));
            }
        }
        if (!tags.empty()) hudPainter.draw(overlay, qw::nameTags(tags, settings.autoId, cvar), static_cast<float>(wantedScale(ph)));
        if (hasSource() && ready && parser()) drawEzHud(overlay, hs, wall, pw, ph);
        if (!split.empty()) hs.crossDrawn = true;  // it would stand between the views
        const std::string image = cvar("crosshairimage").value_or("");
        if (const bool drawn = cvarInt("crosshairvec") != 0; hasSource() && ready && !menu.open && split.empty() && !raceView && (drawn || (settings.crosshair && !image.empty()))) {
            std::string pic = "crosshairs/" + image, rim;
            if (drawn) {  // as many pixels as it takes on screen, so its edges stay sharp
                const float wide = static_cast<float>(8 << std::clamp(cvarInt("crosshairscale"), 0, 5)) * (cvarInt("crosshairscalemethod") ? 1 : static_cast<float>(pw) / 320) * settings.crossSize;
                const auto read = [&](const std::string& n) { return cvar(n).value_or("0"); };
                const int pixels = static_cast<int>(std::clamp(wide + 0.5f, 8.0f, 512.0f));
                pic = qw::vectorCrossName(read, pixels, false);
                if (cvarFloat("crosshairvec_outline") > 0) rim = qw::vectorCrossName(read, pixels, true);
                if (pic != crossNow[0] || rim != crossNow[1]) {
                    for (const std::string& old : crossNow) if (!old.empty()) hudPainter.forget(old);
                    crossNow[0] = pic; crossNow[1] = rim;
                }
            }
            if (const auto [iw, ih] = hudPainter.size(pic); iw && ih) {  // pixel for pixel at 100%, in the middle of the view
                const float s = drawn ? 1 : settings.crossSize, wide = std::round(static_cast<float>(iw) * s), high = std::round(static_cast<float>(ih) * s);
                static constexpr int kPalette[] = {0xffffff, 0xff3b3b, 0x3bff6a, 0xffe23b, 0x3bd8ff, 0xff3bd8};  // the ones of the drawn crosshair
                const int rgb = settings.crossColor >= qw::Settings::kOwnColor ? settings.crossColor : kPalette[std::clamp(settings.crossColor, 0, 5)];
                const float a = std::clamp(cvarFloat("crosshairalpha"), 0.0f, 1.0f);
                qw::HudQuad q;
                q.pic = pic;
                q.x = std::round((static_cast<float>(pw) - wide) / 2 + cvarFloat("cl_crossx"));
                q.y = std::round((static_cast<float>(ph) - high) / 2 + cvarFloat("cl_crossy"));
                q.w = wide; q.h = high;
                for (size_t k = 0; k < 3; k++) q.rgba[k] = static_cast<uint8_t>(rgb >> (16 - 8 * k) & 255);
                q.rgba[3] = static_cast<uint8_t>(a * 255 + 0.5f);
                if (!rim.empty()) {
                    qw::HudQuad o = q;
                    o.pic = rim;
                    int c[4] = {0, 0, 0, 255};
                    std::sscanf(cvar("crosshairvec_outline_color").value_or("").c_str(), "%d %d %d %d", c, c + 1, c + 2, c + 3);
                    for (size_t k = 0; k < 4; k++) o.rgba[k] = static_cast<uint8_t>(static_cast<float>(std::clamp(c[k], 0, 255)) * (k == 3 ? a : 1));
                    hudPainter.draw(overlay, {o}, 1);
                }
                hudPainter.draw(overlay, {q}, 1);
                hs.crossDrawn = true;
            }
        }
        if (hudEditing) hs.notify.clear(), hs.center.clear(), hs.kills.clear();
        {  // the buttons over the game: always, while the mouse moves, or never (viewer_panel)
            const bool here = watching() && parser() && !flying && !menu.open && !console.open && !hudEditing && (demo || castHud()), awake = wall - viewerAt < 3;
            const int when = cvarInt("viewer_panel");
            viewerShown = !film && here && (when == 2 || (when == 1 && awake));
            static bool arrow = true;
            if (const bool want = !here || awake || when == 2; want != arrow) {
                if (want) SDL_ShowCursor();
                else SDL_HideCursor();
                arrow = want;
            }
        }
        static double watchSet = -1;
        if ((menu.open && (screens->page() == "demos" || screens->page() == "cast")) || (viewerShown && (wall < watchSet || wall - watchSet > 0.1))) {
            watchSet = wall;
            qw::WatchState ws;
            ws.split = splitKind;
            ws.hud = castHud();
            ws.heat = demo ? std::clamp(cvarInt("viewer_heat"), 0, 3) : -1;
            ws.map3d = cvarInt("viewer_map") == 2;
            ws.xray = demo || (parser() && parser()->mvd) ? cvarInt("gl_spec_xray") != 0 : -1;
            ws.hudOff = " " + cvar("viewer_hud_off").value_or("") + " ";
            if (watching() && parser()) {
                const qw::SvcParser& ps = *parser();
                ws.demo = demo && !demo->live();
                ws.live = !ws.demo;
                ws.title = ws.demo ? sourceLabel : qw::qwReadable([&] { const auto it = ps.serverinfo.find("hostname"); return it == ps.serverinfo.end() ? std::string() : it->second; }());
                ws.automatic = autoTrack && !autoViews;
                ws.director = autoTrack && autoViews;
                ws.free = flying;
                if (ws.demo) { ws.paused = demo->paused(); ws.time = demo->time(); ws.length = demo->arriving() ? 0 : demo->length(); ws.speed = demoSpeed; ws.moments = seeker.of(demoFile); }
                ws.canSplit = ps.mvd;
                ws.views = splitCount();
                std::vector<std::pair<std::string, std::vector<std::pair<int, qw::WatchState::Player>>>> teams;
                for (const qw::Watched& p : watchedNow()) {
                    const std::string& ui = ps.players[static_cast<size_t>(p.slot)].userinfo;
                    const std::string on = qw::qwReadable(qw::infoStr(ui, "team"));
                    qw::WatchState::Player row{qw::qwReadable(qw::infoStr(ui, "name")), "track " + std::to_string(ps.players[static_cast<size_t>(p.slot)].userid), std::to_string(p.frags)};
                    row.on = !flying && p.slot == (track >= 0 ? track : scene.tracked);
                    if (p.health > -1000) {
                        row.dead = p.health <= 0;
                        row.health = std::to_string(std::max(p.health, 0));
                        row.armor = std::to_string(p.armor);
                        for (const auto& [bit, name] : {std::pair{32, "RL"}, {64, "LG"}, {4194304, "Q"}, {1048576, "P"}, {524288, "R"}})
                            if (p.items & bit) row.arms += (row.arms.empty() ? "" : " ") + std::string(name);
                    }
                    auto t = std::find_if(teams.begin(), teams.end(), [&](const auto& x) { return x.first == on; });
                    if (t == teams.end()) t = teams.insert(teams.end(), {on, {}});
                    t->second.push_back({p.frags, std::move(row)});
                }
                const auto tpIt = ps.serverinfo.find("teamplay");
                const std::string tp = tpIt == ps.serverinfo.end() ? "" : tpIt->second;
                for (auto& [name, rows] : teams) {
                    std::stable_sort(rows.begin(), rows.end(), [](const auto& a, const auto& b) { return a.first > b.first; });
                    if (!tp.empty() && tp != "0" && teams.size() > 1) {
                        int sum = 0;
                        for (const auto& r2 : rows) sum += r2.first;
                        qw::WatchState::Player head{name, "", std::to_string(sum)};
                        head.head = true;
                        ws.players.push_back(std::move(head));
                    }
                    for (auto& r2 : rows) ws.players.push_back(std::move(r2.second));
                }
            }
            screens->setWatch(ws);
        }
        screens->showViewer(viewerShown);
        if (!hudEditing || menu.open || console.open) screens->showHudEdit(nullptr);
        else {
            qw::HudEditPage p;
            std::string group;
            for (const qw::HudPiece& x : qw::hudPieces()) {
                const bool on = qw::HudEdit::shown(ezHud, x.id);
                p.pieces.push_back({x.id, x.label, x.about, x.group == group ? "" : x.group, on, hudEdit.has(x.id)});
                group = x.group;
                if (on && hudEdit.selected.size() == 1 && hudEdit.has(x.id)) p.name = x.label;
            }
            const qw::HudBox b = hudEdit.box(ezHud);
            if (b.w && hudEdit.selected.size() > 1) p.name = "Several pieces";
            p.size = hudEdit.value(ezHud, "size"), p.back = hudEdit.value(ezHud, "back"), p.round = hudEdit.value(ezHud, "round"), p.clear = hudEdit.value(ezHud, "clear"), p.look = hudEdit.value(ezHud, "look");
            p.undo = !hudUndo.empty(), p.redo = !hudRedo.empty(), p.starts = hudStarts, p.left = hudLeft;
            p.busy = hudEdit.act != qw::HudEdit::Act::None;
            p.x = static_cast<float>(b.x) * hudScale, p.y = static_cast<float>(b.y) * hudScale, p.w = static_cast<float>(b.w) * hudScale, p.h = static_cast<float>(b.h) * hudScale;
            screens->showHudEdit(&p);
        }
        if (static double listedAt = -10; menu.open && (screens->page() == "settings" || screens->page() == "home") && (wall - listedAt > (screens->page() == "home" ? 2 : 0.25) || wall < listedAt)) {  // the files cfg_load can open
            listedAt = wall;
            std::vector<qw::Screens::Config> files;
            for (const std::string& n : cfgNames()) {
                std::error_code ec;
                const auto written = std::filesystem::last_write_time(qw::utf8Path(cfgFile(n)), ec);
                char day[32] = "";
                if (!ec) {
                    const std::time_t t = std::time(nullptr) - static_cast<std::time_t>(std::chrono::duration_cast<std::chrono::seconds>(std::filesystem::file_time_type::clock::now() - written).count());
                    if (const std::tm* at = std::localtime(&t)) std::strftime(day, sizeof day, "%Y-%m-%d  %H:%M", at);
                }
                files.push_back({n, day});
            }
            screens->setConfigs(std::move(files), cfgNow());
        }
        {
            std::string from;
            { const std::lock_guard hold(pickedCfg.lock); from.swap(pickedCfg.path); }
            if (!from.empty()) {
                if (!settings.save(settingsPath + ".before-reset")) menu.status = screens->translated("Could not keep a copy of your settings, so nothing was imported");
                else {
                    runCommand({"importcfg", from, "apply"});
                    menu.status = utf8(qw::utf8Path(from).filename()) + ": " + screens->translated("imported. The console tells what was left out");
                }
            }
        }
        if (static bool warm = false; !std::exchange(warm, true) && !menu.open) {  // laid out once unseen while the game starts: the first menu in a match took 60 ms
            qw::Menu unseen = menu;
            unseen.open = true;
            qw::Overlay nowhere;
            for (const qw::HudState* with : {static_cast<const qw::HudState*>(nullptr), static_cast<const qw::HudState*>(&hs)})
                screens->frame(unseen, with, browser.servers(), browser.busy(), settings, console, nowhere);
        }
        {  // cl_chatstatus: the others see (chat) while the console, the menu or a message is open here, (afk) while the window is not in use
            static const void* toldTo = nullptr;
            static int told = 0;
            const void* here = session && session->active() ? static_cast<const void*>(&*session) : nullptr;
            if (here != toldTo) toldTo = here, told = 0;
            const int now = !cvarInt("cl_chatstatus") ? 0 : (menu.open || console.open ? 1 : 0) | (SDL_GetWindowFlags(win) & SDL_WINDOW_INPUT_FOCUS ? 0 : 2);
            if (here && now != told) session->forward("setinfo \"chat\" \"" + (now ? std::to_string(now) : std::string()) + "\""), told = now;
        }
        if (static double titleAt = -1; wall - titleAt > 1 || wall < titleAt) {  // cl_window_caption: what the taskbar says while you are elsewhere
            titleAt = wall;
            std::string now = "QWNext";
            if (const qw::SvcParser* ps = parser(); ps && cvarInt("cl_window_caption") && ps->models.size() > 1) {
                const auto in = std::count_if(ps->players.begin(), ps->players.end(), [](const qw::PlayerInfo& p) { return !p.userinfo.empty() && qw::infoStr(p.userinfo, "*spectator") != "1"; });
                now = std::filesystem::path(ps->models[1]).stem().string() + "  " + std::to_string(in);
                if (const auto most = ps->serverinfo.find("maxclients"); most != ps->serverinfo.end()) now += "/" + most->second;
                now += " - QWNext";
            }
            if (static std::string title; title != now) SDL_SetWindowTitle(win, (title = now).c_str());
        }
        if (guideComing.valid() && guideComing.wait_for(std::chrono::seconds(0)) == std::future_status::ready) {
            if (auto run = guideComing.get(); run && hasSource() && assets && assets->map() == "maps/" + run->map + ".bsp") {
                char time[32];
                std::snprintf(time, sizeof time, "%.3f", static_cast<double>(run->time));
                notifyLines.push_back({(SDL_GetTicksNS() - started) / 1e9, screens->translated("Green line") + ": " + run->player + ", " + time});
                raceGuide = std::make_unique<qw::RaceGuide>(std::move(*run), [&](const float* at) {
                    if (!collision) return 0.0f;
                    constexpr float kDeep = 160;  // a jump goes 45 up; what is further down is a hole
                    const float down[3] = {at[0], at[1], at[2] - kDeep};
                    const auto t = collision->traceLine({qw::Collision::Physent{}}, at, down);
                    return t.fraction >= 1 ? -1.0f : std::max(t.fraction * kDeep - 2, 0.0f);
                });
            }
        }
        const bool guided = cvarInt("race_guide") && playing() && hasSource() && split.empty() && !raceView && !menu.open && (raceLined || racing.running());
        if (guided) {
            const float feet[3] = {cam.origin[0], cam.origin[1], cam.origin[2] - 22};
            if (racing.running() && racing.run().steps.size() < 3) {
                if (raceGuide && !raceGuide->startsAt(feet)) raceGuide.reset(), guideKnown = false, guideName.clear();
                if (raceGuide) raceGuide->restart();
                else if (!guideKnown && assets) findGuide(utf8(qw::utf8Path(assets->map()).stem()), guideName, feet);
            }
            if (!racing.running() && !guideComing.valid() && !raceGuide) guideKnown = false;
            if (raceGuide) raceGuide->follow(wall, feet, [&](const float* at) { return !collision || collision->traceLine({qw::Collision::Physent{}}, cam.origin, at).fraction == 1; });
        }
        const bool raceList = !raceView && cvarInt("race_speeds") && wall < raceLive.until && hasSource() && !raceLive.jumps.empty();
        const qw::NetTimes line = session && !raceView && cvarInt("scr_netwarning") ? session->net() : qw::NetTimes{};
        const bool quiet = line.quiet > 1.5f;  // a server says something many times a second, paused or not
        if ((raceView || raceList || quiet || (guided && raceGuide)) && !menu.open) {  // under the console, over all else
            if (raceView) overlay = {};
            const float unit = static_cast<float>(ph) / 1080;
            if (const int px = std::max(static_cast<int>(std::lround(17 * unit)), 9); px != raceFontSize)
                raceFont = std::make_unique<qw::Font>(*r, qw::uiFontPath(), px), raceBig = std::make_unique<qw::Font>(*r, qw::uiFontPath(), px * 2), raceFontSize = px;
            if (guided && raceGuide && raceBig->ok()) qw::drawRaceGuide(overlay, *raceBig, pw, ph, unit, *raceGuide, [&](const float* at, float& x, float& y) { return project(at, x, y); });
            if (raceList && raceFont->ok())
                qw::drawJumpSpeeds(overlay, *raceFont, static_cast<float>(pw) - 18 * unit, static_cast<float>(ph) * 0.2f, unit, raceLive.jumps, raceLive.best.empty() ? nullptr : &raceLive.best, "record", 1e9f,
                                   std::clamp<size_t>(raceLive.jumps.size(), 1, 12), [&](const std::string& text) { return screens->translated(text); });
            if (quiet && raceFont->ok())
                qw::drawNotice(overlay, *raceFont, static_cast<float>(pw) / 2, static_cast<float>(ph) * 0.12f, unit, screens->translated("The server does not answer") + ": " + std::to_string(static_cast<int>(line.quiet)) + " s. " +
                               screens->translated("The game gives up at") + " " + std::to_string(line.patience) + " s");
            if (raceView && raceFont->ok() && raceBig->ok()) raceView->draw(overlay, *raceFont, *raceBig, pw, ph, [&](const std::string& text) { return screens->translated(text); });
        }
        screens->frame(menu, hasSource() && !raceView ? &hs : nullptr, browser.servers(), browser.busy(), settings, console,
                       overlay);
        if (float x, y, w, h; menu.open && !console.open && cvarInt("menu_player") && screens->figureBox(x, y, w, h)) {
            qw::Assets::NewArt worn = art;
            if (const int who = cvarInt("menu_player_ours"); who > 0)  // one of ours, whatever body the matches show
                for (const char* ours : {std::array{"ranger-rune", "ranger-rune", "ranger-forge", "ranger-arena", "ranger-remaster"}[std::min(who, 4)], "ranger-rune"})
                    if (std::any_of(bodies.begin(), bodies.end(), [&](const qw::WeaponSkin& b) { return b.id == ours; })) {
                        worn.body = ours;
                        break;
                    }
            if (cvarInt("menu_player") == 3) figure.lookAt(ownPointer ? pointX * mouseScale : mouseX, ownPointer ? pointY * mouseScale : mouseY);
            else figure.lookAhead();
            figure.draw(overlay, *vfs, *r, {worn, qw::colorPair(settings.topColor, settings.bottomColor), worn.body.empty() ? settings.skin : std::string(), qw::figureWeapon(cvar("menu_player_weapon").value_or(""))},
                        x, y, w, h, cvarInt("menu_player") == 1, wall);
        }
        if (float x, y, side; menu.open && cvarInt("menu_logo") && screens->logoBox(x, y, side) && !console.open) {
            logo.draw(overlay, *vfs, *r, {.art = {}, .model = "quaddama"}, x, y, side, side, cvarInt("menu_logo") == 1, wall);
            screens->setLogoModel(logo.ready());  // without our art: the flat one
        } else if (!cvarInt("menu_logo")) screens->setLogoModel(false);
        const auto tintView = [&](int rgb, float a) {  // the whole view, under the HUD
            qw::OverlayVertex v{};
            for (int k = 0; k < 3; k++) v.color[k] = static_cast<uint8_t>((rgb >> (16 - 8 * k) & 255) * a + 0.5f);
            v.color[3] = static_cast<uint8_t>(a * 255 + 0.5f);
            const auto base = static_cast<uint32_t>(overlay.vertices.size());
            qw::OverlayDraw d;
            d.firstIndex = static_cast<uint32_t>(overlay.indices.size());
            d.indexCount = 6;
            for (int i = 0; i < 4; i++) {
                v.pos[0] = i & 1 ? 16384.0f : 0.0f;
                v.pos[1] = i & 2 ? 16384.0f : 0.0f;
                overlay.vertices.push_back(v);
            }
            for (uint32_t i : {0u, 1u, 2u, 2u, 1u, 3u}) overlay.indices.push_back(base + i);
            overlay.draws.insert(overlay.draws.begin(), d);
        };
        {  // menu_pointer: our arrow, or the system's
            const int kind = cvarInt("menu_pointer");
            const auto look = hitAt && SDL_GetTicks() - hitAt < 160 ? qw::PointerLook::Hit : menu.open && screens->overButton() ? qw::PointerLook::Over : qw::PointerLook::Still;
            const float k = std::max(static_cast<float>(ph) / 1080, 0.8f) * (kind == 2 ? 1.5f : 1);
            static std::tuple<int, int, int> worn{0, 0, 0};  // color, look, side; 0 = the system's
            static std::map<std::tuple<int, int, int>, SDL_Cursor*> made;  // the system keeps them until it has the next
            const int side = kind ? std::min(static_cast<int>(std::lround(k * qw::kPointerBox)), 256) : 0;
            const int tint = screens->color();
            if (const std::tuple<int, int, int> want{side ? tint : 0, side ? static_cast<int>(look) : 0, side}; !ownPointer && !grabbed && want != worn) {
                worn = want;
                if (!side) SDL_SetCursor(SDL_GetDefaultCursor());
                else {
                    if (made.size() > 24) {  // while a color is being mixed
                        SDL_SetCursor(SDL_GetDefaultCursor());
                        for (const auto& [_, old] : made) SDL_DestroyCursor(old);
                        made.clear();
                    }
                    SDL_Cursor*& c = made[want];
                    if (!c) {
                        std::vector<uint8_t> px = qw::pointerPicture(look, tint, side);
                        if (SDL_Surface* s = SDL_CreateSurfaceFrom(side, side, SDL_PIXELFORMAT_RGBA32, px.data(), side * 4)) {
                            c = SDL_CreateColorCursor(s, side * qw::kPointerTip / qw::kPointerBox, side * qw::kPointerTip / qw::kPointerBox);
                            SDL_DestroySurface(s);
                        }
                    }
                    SDL_SetCursor(c ? c : SDL_GetDefaultCursor());
                }
            }
            if (ownPointer) {  // moved by us, so drawn by us
                qw::OverlayDraw d;
                d.firstIndex = static_cast<uint32_t>(overlay.indices.size());
                for (const qw::PointerTriangle& three : qw::pointerShape(look, kind ? tint : 0xffffff))
                    for (const auto& p : three.at) {
                        qw::OverlayVertex v{};
                        v.pos[0] = pointX * mouseScale + p[0] * k, v.pos[1] = pointY * mouseScale + p[1] * k;
                        std::copy(three.color.begin(), three.color.end(), v.color);
                        v.color[3] = 255;
                        overlay.indices.push_back(static_cast<uint32_t>(overlay.vertices.size()));
                        overlay.vertices.push_back(v);
                    }
                d.indexCount = static_cast<uint32_t>(overlay.indices.size()) - d.firstIndex;
                overlay.draws.push_back(d);
            }
        }
        if (const int mode = cvarInt("r_netgraph"); mode > 0 && session && session->active() && !menu.open && !hudEditing && !raceView) {
            const float scale = static_cast<float>(ph) / 1080 * std::clamp(cvarFloat("r_netgraph_scale"), 0.5f, 3.0f);
            if (const int px = std::max(static_cast<int>(std::lround(15 * scale)), 9); px != netFontSize) netFont = std::make_unique<qw::Font>(*r, qw::uiFontPath(), px), netFontSize = px;
            static qw::NetSummary read;  // the numbers change four times a second, or nobody could read them; the bars at once
            static double readAt = -1;
            const double at = session->clock();
            if (at - readAt >= 0.25 || at < readAt) {
                readAt = at, read = session->trace().summary(at);
                const qw::SvcParser& ps = session->parser();
                netExtra.sendWait = static_cast<float>(session->sendWait());
                netExtra.serverLoss = ps.players[static_cast<size_t>(ps.playernum) % qw::kMaxClients].pl;
            }
            if (netFont->ok()) qw::drawNetGraph(overlay, *netFont, session->trace(), read, netExtra, mode, std::clamp(cvarInt("r_netgraph_corner"), 0, 3), scale, pw, ph,
                                                [&](const std::string& s) { return screens->translated(s); });
        }
        const float tints = cvarInt("gl_polyblend") && split.empty() ?  // they would colour every view
                            std::clamp(cvarFloat("gl_cshiftpercent"), 0.0f, 100.0f) / 100 : 0;
        if (const qw::SvcParser* ps = hasSource() ? parser() : nullptr; ps && !ps->mvd) {  // V_ParseDamage, V_BonusFlash_f, V_CalcPowerupCshift
            const auto strength = [&](const char* n) { return qw::numberOf(cvar(n).value_or("0").c_str()); };
            const double past = std::max(0.0, wall - hurtAt);
            hurtAt = wall;
            hurt = std::max(0.0, hurt - 150 * past);
            bonus = std::max(0.0, bonus - 100 * past);
            if (ps->damageCount > hurtSeen) hurt = std::min(150.0, hurt + 3 * std::max(10.0, (ps->damageArmor + ps->damageBlood) * 0.5)) * std::clamp(strength("v_damagecshift"), 0.0, 1.0);
            if (ps->bonusCount > bonusSeen && strength("cl_bonusflash") > 0) bonus = 50 * std::min(strength("cl_bonusflash"), 1.0);
            hurtSeen = ps->damageCount;
            bonusSeen = ps->bonusCount;
            const auto t = qw::screenTint(ps->stats[0] > 0 ? ps->stats[15] : 0, hurt, ps->damageArmor > 0, bonus, strength);
            if (const float a = t[3] * tints; a > 0) tintView(static_cast<int>(t[0] * 255) << 16 | static_cast<int>(t[1] * 255) << 8 | static_cast<int>(t[2] * 255), a);
        } else hurt = bonus = 0, hurtSeen = bonusSeen = 0;
        viewIn = collision && hasSource() ? collision->pointContents(cam.origin) : 0;
        cam.wet = viewIn == qw::kContentsWater;
        if (collision && hasSource() && settings.contentBlend > 0 && tints > 0) {  // V_SetContentsColor: the view inside a liquid, under the HUD
            const int in = viewIn;
            int tint = in == qw::kContentsWater ? 0x825032 : in == qw::kContentsSlime ? 0x001905 : in == qw::kContentsLava ? 0xff5000 : -1;
            if (in == qw::kContentsWater && settings.mapColors[5] >= 0) tint = settings.mapColors[5];
            if (tint >= 0) {
                tintView(tint, (in == qw::kContentsWater ? 128 : 150) * settings.contentBlend / 25500.0f * tints);
            }
        }
        if (menu.open && menuSeen) menuDrawn = true;
        const int simpleOurs = cvarInt("gl_simpleitems_ours");
        if (assets) assets->itemBob = cvarInt("cl_model_bobbing") != 0, assets->itemHeight = cvarFloat("cl_model_height"), assets->ownFire = fxMode() == 2, assets->simpleStands = std::array{1, 2, 0, 3}[static_cast<size_t>(std::clamp(cvarInt("gl_simpleitems_orientation"), 0, 3))], assets->simpleItems = settings.simpleItems ? settings.simpleSize : 0, assets->simpleOurs = simpleOurs, assets->skinLight = fullSkins();
        {  // every bolt, the ones a server's module draws too
            const float shine = std::clamp(cvarFloat("r_shaftglow"), 0.0f, 1.0f);
            const bool ours = cvarInt("r_shaftlook") != 0;
            const int turn = static_cast<int>(std::fmod(wall * 40, 3600.0)) * 211;  // 40 shapes a second, whatever the FPS
            int n = 0;
            for (qw::SceneEntity& e : scene.entities)
                if (e.model.rfind("progs/bolt", 0) == 0 && !e.art) {
                    e.glow = shine;
                    if (ours) e.model = qw::kOwnBolt, e.angles[2] = static_cast<float>((turn + 137 * n++) % 360);
                }
        }
        cam.reach = cvarFloat("r_farclip") >= 65536 ? 65536.0f : cvarFloat("r_farclip") >= 32768 ? 32768.0f : 16384.0f;  // only ever farther
        cam.fovX = static_cast<float>(zoomed ? 50 : settings.fov);
        cam.time = static_cast<float>(wall);  // ponytail: wall clock, so water keeps moving while a demo is paused
        std::vector<qw::Renderer::View> others;
        const bool xray = watching() && parser() && (demo || parser()->mvd) && cvarInt("gl_spec_xray") != 0;  // never for who plays, nor in a live server
        if (!split.empty() && assets && hasSource() && !assets->map().empty()) {
            const qw::SvcParser& ps = *parser();
            const auto without = [](qw::Scene& s, int slot) { std::erase_if(s.entities, [&](const qw::SceneEntity& e) { return !e.number && (e.slot == slot || e.holder == slot); }); };
            qw::Scene all = scene;
            std::erase_if(all.entities, [](const qw::SceneEntity& e) { return e.inHand; });
            for (const int slot : split) {
                qw::Scene eye, seen = all;
                qw::buildScene(ps, slot, eye, {false, &motion});  // only for where they look from
                qw::Camera from = cam;
                for (int k = 0; k < 3; k++) from.origin[k] = eye.eye[k], from.angles[k] = eye.angles[k];
                from.wet = collision && collision->pointContents(from.origin) == qw::kContentsWater;
                without(seen, slot);
                qw::leaveOutAround(from.origin, seen);
                const auto& has = ps.playerStats[static_cast<size_t>(slot)];
                if (const int wm = has[2]; has[0] > 0 && settings.drawViewModel > 0 && wm > 0 && static_cast<size_t>(wm) < ps.models.size()) {
                    qw::SceneEntity gun{ps.models[static_cast<size_t>(wm)], ps.playerStates[static_cast<size_t>(slot)].weaponframe,
                                        {from.origin[0], from.origin[1], from.origin[2]}, {-from.angles[0], from.angles[1], from.angles[2]}};
                    gun.inHand = true;
                    gun.holder = qw::kMaxClients + slot;  // two views with the same weapon move each on its own
                    holdGun(gun, from);
                    seen.entities.push_back(std::move(gun));
                }
                if (xray) qw::xrayPlayers(seen, from.origin, cvarFloat("gl_spec_xray_distance"));
                others.push_back({from, assets->resolve(seen, demo ? demo->time() : wall)});
            }
            if (!settings.chaseCam) without(scene, scene.tracked);
        }
        if (raceView) {  // the picture is the first of four parts; the overlay covers the others, which look at nothing
            std::erase_if(scene.entities, [&](const qw::SceneEntity& e) { return e.inHand || (!e.number && e.slot >= 0); });
            others.clear();
            qw::Camera nothing = cam;
            nothing.origin[2] = 100000, nothing.angles[0] = -89;
            for (int k = 0; k < 3; k++) others.push_back({nothing, {}});
        }
        r->setViews(std::move(others), raceView ? qw::SplitLook{} : splitLook());
        qw::leaveOutAround(cam.origin, scene);
        if (xray) qw::xrayPlayers(scene, cam.origin, cvarFloat("gl_spec_xray_distance"));
        const auto draw = assets && !assets->map().empty() ? assets->resolve(scene, demo ? demo->time() : wall) : std::vector<qw::DrawEntity>{};
        if (selftest > 0) {  // a hand once seen with a weapon is never empty while it should hold one
            static bool seen = false;
            static int empty = 0;
            const auto inHand = [](const auto& all) { return std::any_of(all.begin(), all.end(), [](const auto& e) { return e.inHand; }); };
            if (inHand(draw)) {
                if (empty) std::printf("qwnext: the hand was empty for %d frames\n", std::exchange(empty, 0));
                seen = true;
            } else if (seen && inHand(scene.entities)) empty++;
            else if (scene.entities.empty()) seen = false;
        }
        if (assets && hasSource())  // rocket, grenade and gib trails; model flags are known once resolve loaded the model
            for (const qw::SceneEntity& se : scene.entities)
                if (se.number)
                    if (const uint32_t f = trailFlags(assets->modelFlags(se.model))) {
                        if (fxMode() == 2) effects.trail(se.number, f, se.origin, scene.now);
                        else particles.trail(se.number, f, se.origin, scene.now);
                    }
        {
            std::vector<qw::DrawParticle> dp;
            if (hasSource() && fxMode() == 1)
                for (const qw::Particle& p : particles.live()) dp.push_back({{p.org[0], p.org[1], p.org[2]}, static_cast<uint8_t>(p.color)});
            r->setParticles(std::move(dp));
            const bool fxOn = hasSource() && fxMode() == 2;
            if (!fxOn) effects.reset();
            else {
                effects.flames(scene, cam.origin, scene.now);
                effects.coronas(assets->mapLamps(), cam.origin, scene.now, cvarFloat("gl_coronas"));
                if (collision) effects.rain(*collision, assets->skyFaces(), cam.origin, scene.now, cvarFloat("gl_weather_rain"));
            }
            bool fxClear = false;
            std::vector<qw::FxParticle> fresh = effects.take(fxClear, collision ? &*collision : nullptr);
            static float ballsAt = 0;
            if (const float clock = effects.clock(scene.now); fxOn && cvarInt("gl_flashblend") && settings.dynamicLights && (clock < ballsAt || clock - ballsAt >= 0.025f)) {  // a ball in the place of each light; each fades under the next
                ballsAt = clock;
                for (const qw::DrawLight& l : assets->lights(scene, settings.colorLights, std::clamp(cvarFloat("r_rocketlight"), 0.0f, 1.0f), cvarInt("r_rockettrail"), std::clamp(cvarFloat("r_dynamic_scale"), 0.0f, 1.0f))) {
                    qw::FxParticle p;
                    for (int k = 0; k < 3; k++) p.org[k] = l.origin[k], p.color0[k] = p.color1[k] = static_cast<uint8_t>(std::clamp(l.color[k], 0.0f, 1.0f) * 255);
                    p.born = clock, p.life = 0.08f;
                    p.size0 = p.size1 = l.radius * 0.35f;
                    p.color0[3] = 50, p.color1[3] = 0;
                    fresh.push_back(p);
                }
            }
            r->addFx(fresh, effects.clock(scene.now), fxClear);
            const float natural = cvarInt("fov_natural") ? std::clamp(cvarFloat("fov_natural_scale"), 0.0f, 1.0f) : 0.0f;
            r->setWide(natural, std::min(qw::Wide(natural, static_cast<float>(settings.fov)).zoom(), 1.6f));  // of the setting, not of +zoom: nothing is made anew when it is pressed
            r->setBloom(settings.bloom ? 0.55f * std::clamp(cvarFloat("r_bloom_scale"), 0.02f, 1.0f) : 0.0f, cvarInt("r_bloom_tonemap") != 0);
            float water = settings.waterAlpha < 100 ? settings.waterAlpha / 100.0f : 0.0f;
            if (water > 0 && playing()) {  // ezQuake's rule: a player sees through water only as far as the server's watervis allows
                const auto& si = parser()->serverinfo;
                const auto it = si.find("watervis");
                const float vis = it != si.end() ? qw::realOf(it->second.c_str()) : 0.0f;
                water = std::max(water, vis > 0 ? 1 - std::min(vis, 1.0f) : 1.0f);  // nan and negative count as 0
            }
            r->setWater(water);
            std::array<std::array<float, 3>, 5> own{};
            for (size_t i = 0; i < own.size(); i++)
                if (const int v = settings.mapColors[i]; v >= 0)  // black is 1/255, or it would read as "off"
                    for (int k = 0; k < 3; k++) own[i][k] = std::max(v >> (16 - 8 * k) & 255, 1) / 255.0f;
            r->setMapColors(own);
            {
                const float wide = static_cast<float>(ph) / 720;  // 1.5 pixels at 1080 lines
                int color = 0;
                if (!qw::Settings::parseRgb(cvar("gl_outline_color_world").value_or(""), color) || color < 0) color = 0;
                r->setOutline(outlines() & 1 ? wide * std::clamp(cvarFloat("gl_outline_scale_model"), 0.0f, 1.0f) : 0,
                              outlines() & 2 && !gallery ? wide * std::clamp(cvarFloat("gl_outline_scale_world"), 0.0f, 3.0f) : 0, color);
            }
            if (menu.quitAsked && (!menu.open || SDL_GetTicks() - quitAskedAt > 4000)) menu.quitAsked = false;
            r->setContrast(cvarFloat("v_contrast"));
            r->setFxaa(cvarInt("vid_framebuffer_fxaa") != 0);
            r->setMapLight(gallery ? 1 : std::max(cvarFloat("gl_modulate"), 0.5f));  // the museum is lit to be seen as it is
            {  // r_fx_fog: 1 always, 2 only with the eyes under water, slime or lava, which have colours of their own
                qw::Renderer::Fog fog;
                const int on = cvarInt("r_fx_fog");
                const bool under = viewIn == qw::kContentsWater || viewIn == qw::kContentsSlime || viewIn == qw::kContentsLava;
                if (on == 1 || (on == 2 && under)) {
                    const char* name = viewIn == qw::kContentsWater ? "r_fx_fog_color_water" : viewIn == qw::kContentsSlime ? "r_fx_fog_color_slime"
                                     : viewIn == qw::kContentsLava ? "r_fx_fog_color_lava" : "r_fx_fog_color_air";
                    fog = {std::clamp(cvarInt("r_fx_fog_model"), 0, 2), cvarFloat("r_fx_fog_start"), cvarFloat("r_fx_fog_end"), std::clamp(cvarFloat("r_fx_fog_density"), 0.0f, 64.0f) / 64, cvarFloat("r_fx_fog_sky"), 0};
                    if (!qw::Settings::parseRgb(cvar(name).value_or(""), fog.rgb) || fog.rgb < 0) fog.rgb = 0x998067;
                }
                r->setFog(fog);
            }
            r->setSmoothing(settings.msaa, settings.anisotropy, qw::lowerName(cvar("gl_texturemode").value_or("")).rfind("gl_nearest", 0) == 0, cvarInt("gl_miptexlevel"));
            static Uint64 looked = 0;
            if (const Uint64 now = SDL_GetTicks(); !looked || now - looked > 250) {  // the screen: a change in the menu or another monitor
                looked = now;
                r->setTearFree(cvarInt("vid_tearfree") != 0);
                applyWindow();
                applyScreen();
                keepWindowPlace();
                if (menu.open) {
                    qw::Display d = lookAtDisplay();
                    d.mouseHz = mouseRate.result().hz;
                    screens->setDisplay(std::move(d));
                }
            }
            r->setFastSky(settings.fastSky);
            r->setSky3d(settings.sky3d);
            {  // r_skyname: read beside the frames; nothing found = the clouds stay
                static std::string shown;
                static std::future<std::optional<qw::Skybox>> coming;
                std::string want = cvar("r_skyname").value_or("");
                if (want.empty() && assets) want = assets->sky();
                if (want == "off" || want == "none") want.clear();
                if (!coming.valid() && want != shown) {
                    shown = want;
                    if (want.empty()) r->setSkybox(nullptr, 0);
                    else coming = std::async(std::launch::async, [want, basedir, vfsGame] { return qw::loadSkybox(qw::Vfs(basedir, vfsGame), want); });
                }
                if (coming.valid() && (timedemo || coming.wait_for(std::chrono::seconds(0)) == std::future_status::ready)) {
                    const auto box = coming.get();
                    r->setSkybox(box ? box->faces.data() : nullptr, box ? box->size : 0);
                    if (!box && shown == cvar("r_skyname").value_or("")) console.print("r_skyname: no sky called " + shown + " (six pictures in env or gfx/env)");
                }
            }
            {
                int floors = -1, walls = -1;  // no colour: the texture's own
                if (!qw::Settings::parseRgb(cvar("r_floorcolor").value_or(""), floors)) floors = -1;
                if (!qw::Settings::parseRgb(cvar("r_wallcolor").value_or(""), walls)) walls = -1;
                const int flat = playing() && qw::rulesetOf(settings.ruleset).noDrawFlat ? 0 : cvarInt("r_drawflat");
                r->setDrawFlat(flat == 1 || flat == 2, flat == 1 || flat == 3, floors, walls, std::clamp(cvarInt("r_drawflat_mode"), 0, 2));
            }
            r->setFastTurb(settings.fastTurb);
            r->setShadows(hasSource() ? qw::shadowsOf(scene, cvarInt("r_shadows"), cam.origin) : std::vector<std::array<float, 4>>{}, std::clamp(cvarFloat("r_shadows_scale"), 0.0f, 1.0f));
            r->setRefraction(static_cast<int>(cvarFloat("r_refraction")));
            r->setModelShade(cvarInt("gl_smoothmodels") == 1 ? 1 : cvarInt("gl_smoothmodels") == 0 ? 2 : 0);
            r->setCaustics(settings.fastTurb ? 0.0f : cvarFloat("gl_caustics"));
            r->setLights(assets && hasSource() && settings.dynamicLights && !cvarInt("gl_flashblend") ? assets->lights(scene, settings.colorLights, std::clamp(cvarFloat("r_rocketlight"), 0.0f, 1.0f), cvarInt("r_rockettrail"), std::clamp(cvarFloat("r_dynamic_scale"), 0.0f, 1.0f)) : std::vector<qw::DrawLight>{});
        }
        {  // the listener is the camera: right vector from yaw (and pitch-free like Quake's AngleVectors right)
            const float yaw = cam.angles[1] * 3.14159265f / 180;
            const float right[3] = {std::sin(yaw), -std::cos(yaw), 0};
            if (const std::string want = cvar("s_khz").value_or("") + " " + cvar("s_desiredsamples").value_or(""); want != soundFor) {
                if (!std::exchange(soundFor, want).empty() && SDL_WasInit(SDL_INIT_AUDIO)) {
                    openSound();
                    int got = 0;
                    SDL_AudioSpec card{};
                    if (audio && SDL_GetAudioDeviceFormat(SDL_GetAudioStreamDevice(audio), &card, &got) && card.freq > 0) {
                        char b[96];
                        std::snprintf(b, sizeof b, "sound: %g kHz, %.1f ms at a time", soundRate / 1000.0, got * 1000.0 / card.freq);
                        console.print(b);
                    } else if (!audio) console.print(std::string("no sound: ") + SDL_GetError());
                }
            }
            screens->setLook(cvar("menu_color").value_or(""), cvarInt("menu_textsize"));
            if (const std::string cue = screens->takeCue(); !cue.empty()) menuSound(cue);
            if (!arrived && session && session->active() && assets && !assets->map().empty()) arrived = true, menuSound("enter");
            if (static bool was = menu.open; was != menu.open) {
                was = menu.open;
                if (arrived && hasSource()) menuSound(was ? "page" : "back");
            }
            {  // sys_inactivesound 0: silent while the window is not focused
                static float applied = -1;
                const float want = muted || (!film && !settings.inactiveSound && !(SDL_GetWindowFlags(win) & SDL_WINDOW_INPUT_FOCUS)) ? 0.f : settings.volume;
                if (want != applied) { mixer.setVolume(want); applied = want; }
            }
            {  // S_UpdateAmbientSounds
                static double before = wall;
                const float level = hasSource() && collision ? std::clamp(cvarFloat("s_ambientlevel"), 0.0f, 1.0f) : 0.0f;
                const std::array<uint8_t, 4> here = level > 0 ? collision->ambient(cam.origin) : std::array<uint8_t, 4>{};
                static const char* const kNames[qw::Mixer::kAmbients] = {"ambience/water1.wav", "ambience/wind2.wav"};
                for (size_t k = 0; k < qw::Mixer::kAmbients; k++)
                    mixer.setAmbient(k, level > 0 ? wav(kNames[k]) : nullptr, here[k] * level < 8 ? 0.0f : here[k] * level / 255, std::max(0.0f, cvarFloat("s_ambientfade")) / 255 * static_cast<float>(std::max(0.0, wall - before)));
                before = wall;
            }
            mixer.setListener(cam.origin, right, hasSource() && scene.tracked >= 0 ? scene.tracked + 1 : -1);
        }
        const auto f2 = Clock::now();
        qw::gDoing = "drawing";
        if (!r->present(cam, draw, static_cast<uint32_t>(pw), static_cast<uint32_t>(ph), err, &overlay)) return fail(err);
        const auto f3 = Clock::now();
        qw::gDoing = "the end of a frame";
        if (!shotPath.empty() && (!shotDone.valid() || shotDone.wait_for(std::chrono::seconds(0)) == std::future_status::ready)) {
            std::vector<uint8_t> rgba;
            std::error_code ec;
            std::filesystem::create_directories(qw::utf8Path(shotPath).parent_path(), ec);
            if (!r->renderOffscreen(cam, draw, static_cast<uint32_t>(pw), static_cast<uint32_t>(ph), rgba, err, &overlay)) return fail(err);
            for (size_t i = 3; i < rgba.size(); i += 4) rgba[i] = 255;
            shotDone = std::async(std::launch::async, [path = shotPath, rgba = std::move(rgba), pw, ph, quality = std::clamp(cvarInt("image_jpeg_quality_level"), 1, 100)] {
                std::ofstream f(qw::utf8Path(path), std::ios::binary);
                const auto put = [](void* to, void* data, int n) { static_cast<std::ofstream*>(to)->write(static_cast<char*>(data), n); };
                if (path.ends_with(".jpg")) stbi_write_jpg_to_func(put, &f, pw, ph, 4, rgba.data(), quality);
                else if (path.ends_with(".tga")) stbi_write_tga_to_func(put, &f, pw, ph, 4, rgba.data());
                else stbi_write_png_to_func(put, &f, pw, ph, 4, rgba.data(), pw * 4);
                return f.good();
            });
            console.print("screenshot: " + shotPath);
            shotPath.clear();
        }
        if (film && (!demo || demo->finished() || static_cast<uint32_t>(pw) != film->w || static_cast<uint32_t>(ph) != film->h || (filmFor > 0 && film->frames() >= filmFor * film->fps))) console.print(stopFilm());
        if (film && !filmHeld) {
            std::vector<uint8_t> rgba;
            if (!r->renderOffscreen(cam, draw, static_cast<uint32_t>(pw), static_cast<uint32_t>(ph), rgba, err, &overlay)) return fail(err);
            const uint64_t n = film->frames();
            const auto samples = static_cast<int>((n + 1) * film->rate / film->fps - n * film->rate / film->fps);
            std::vector<float> loud(static_cast<size_t>(samples) * 2);
            mixer.mix(loud.data(), samples, static_cast<int>(film->rate));
            std::vector<int16_t> stereo;
            for (const float v : loud) stereo.push_back(static_cast<int16_t>(std::clamp(v, -1.0f, 1.0f) * 32767));
            if (!film->add(std::move(rgba), std::move(stereo))) console.print(stopFilm());
        }
        tLoop += std::chrono::duration<double>(f1 - f0).count();
        tUi += std::chrono::duration<double>(f2 - f1).count();
        tPresent += std::chrono::duration<double>(f3 - f2).count();
        // Capture: the frame we are leaving on, or with --selftest-capture-first MAP the first frame of that map.
        // The first frame with the new world loaded, entities or not (a world-only frame counts too).
        const bool worldUp = assets && !assets->map().empty();
        const bool firstWanted = !captureFirst.empty() && firstFrameOfMap && worldUp && assets->map() == captureFirst;
        if (static const bool times = SDL_getenv("QWNEXT_TIMES") != nullptr; times) {  // for a script with a clock: the menu is up, the whole map is up
            static bool started = false, coming = false;
            if (!started) started = true, std::printf("qwnext: first frame\n"), std::fflush(stdout);
            if (worldUp && firstFrameOfMap) coming = true, std::printf("qwnext: first frame of %s\n", assets->map().c_str()), std::fflush(stdout);
            if (worldUp && coming && !assets->loading()) coming = false, std::printf("qwnext: all of %s\n", assets->map().c_str()), std::fflush(stdout);  // its models too
        }
        if (worldUp) firstFrameOfMap = false;
        if (!captureOut.empty() && ((captureFirst.empty() && quit && !draw.empty()) || firstWanted)) {
            std::vector<uint8_t> rgba;
            if (!r->renderOffscreen(cam, draw, static_cast<uint32_t>(pw), static_cast<uint32_t>(ph), rgba, err, &overlay)) return fail(err);
            FILE* f = std::fopen(captureOut.c_str(), "wb");
            if (!f) return fail("cannot write " + captureOut);
            std::fprintf(f, "P6\n%d %d\n255\n", pw, ph);
            for (size_t i = 0; i < static_cast<size_t>(pw) * ph; i++) std::fwrite(&rgba[i * 4], 1, 3, f);
            if (std::fclose(f) != 0) return fail("cannot write " + captureOut);
            std::printf("qwnext: camera %.0f %.0f %.0f yaw %.0f\n", cam.origin[0], cam.origin[1], cam.origin[2], cam.angles[1]);
            std::printf("qwnext: captured %dx%d to %s (map %s, %s frame, %zu entities)\n", pw, ph, captureOut.c_str(), assets->map().c_str(),
                        firstWanted ? "first" : "last", draw.size());
            if (firstWanted) captureFirst = "captured";
        }
        if (pageDone) {
            if (!configStep) {  // the picture is taken; what follows only clicks
            std::vector<uint8_t> rgba;
            if (!r->renderOffscreen(cam, draw, static_cast<uint32_t>(pw), static_cast<uint32_t>(ph), rgba, err, &overlay)) return fail(err);
            FILE* f = std::fopen(pageOut.c_str(), "wb");
            if (!f) return fail("cannot write " + pageOut);
            std::fprintf(f, "P6\n%d %d\n255\n", pw, ph);
            for (size_t i = 0; i < static_cast<size_t>(pw) * ph; i++) std::fwrite(&rgba[i * 4], 1, 3, f);
            if (std::fclose(f) != 0) return fail("cannot write " + pageOut);
            }
            size_t up = 0;
            for (const qw::ServerInfo& si : browser.servers()) up += si.pingMs >= 0;
            if (!configStep) std::printf("qwnext: page %s captured %dx%d to %s (%zu of %zu servers answered)\n", pageName.c_str(), pw, ph, pageOut.c_str(), up,
                        browser.servers().size());
            if (pageName == "servers" && !up) return fail("selftest-page: no server answered");
            float cx, cy;  // the first entry, clicked like a user would: it must open that source
            if (pageName == "console") {
                runCommand({"cfg_save"});  // the cfg only changes when the player asks
                bool help = false, unknown = false;
                for (const std::string& l : console.lines()) {
                    help |= l.rfind("commands:", 0) == 0;
                    unknown |= l.rfind("unknown command: bogus", 0) == 0;
                }
                if (!screens->consoleShown() || console.input != "" || settings.name != "console test" || qw::Settings::load(settingsPath).name != "console test" || !help || !unknown)
                    return fail("selftest-page: console commands did not run (name, help, unknown)");
                std::printf("qwnext: page console ran name/help/bogus, name saved as '%s'\n", settings.name.c_str());
                pageChecked = true;
                quit = true;
            } else if (pageName == "settings" && settingsRebind) {
                int& step = configStep;
                if (!step && settings.binds.count("j")) runCommand({"cfg_save"});
                if (step || (settings.binds.count("j") && settings.binds["j"] == "+jump" && captureCmd.empty() && qw::Settings::load(settingsPath).binds.count("j"))) {
                    // My configs, as a player does it: a new one typed by name, another put in use, the first deleted.
                    static int waited = 0;
                    const auto press = [&](const char* what) {
                        if (!screens->firstCentre(what, cx, cy)) return false;
                        act(screens->click(cx, cy));
                        if (std::string line = screens->takeCommand(); !line.empty()) runBind(line, true);
                        return true;
                    };
                    const auto there = [&](const char* name) { std::error_code none; return std::filesystem::exists(qw::utf8Path(cfgFile(name)), none); };
                    static double steppedAt = 0;
                    if (step && wall - steppedAt < 0.4) continue;  // the list of files is read again four times a second
                    steppedAt = wall;
                    if (step == 0) std::printf("qwnext: page settings rebind: j -> +jump saved\n"), step = 1;
                    else if (step == 1 && press("#tab-cfgs")) step = 2;
                    else if (step == 2 && press("#cf-new")) step = 3;
                    else if (step == 3) screens->search("Camp"), screens->search(" 1!"), step = 4;
                    else if (step == 4 && press("#cf-ok")) step = 5;
                    else if (step == 5 && there("camp-1") && cfgNow() == "camp-1" && press(".cf-load")) step = 6;  // "saved", the only one not in use
                    else if (step == 6 && cfgNow() == "saved" && press(".cf-del")) step = 7;
                    else if (step == 7 && there("camp-1") && press(".cf-del.asked")) step = 8;
                    else if (step == 8 && !there("camp-1") && there("saved")) {
                        std::printf("qwnext: page settings configs: saved, used and deleted\n");
                        pageChecked = true;
                        quit = true;
                    }
                    if (++waited > 25) return fail("selftest-page: My configs stopped at step " + std::to_string(step));
                } else if (++settingsRebindWait > 30) return fail("selftest-page: the Controles capture did not bind j to +jump");
            } else if (settingsLook) {
                if (!screens->optionsShown()) return fail("selftest-page: a settings row does not show its own value");
                if (screens->optionLine(1).empty()) return fail("selftest-page: the arrow keys select no settings row");
                pageChecked = true;
                quit = true;
            } else if (pageName == "settings" && !settingsTabbed && screens->firstCentre("#tab-hud", cx, cy)) {
                act(screens->click(cx, cy));  // themed menus: the HUD toggle sits on the HUD tab
                settingsTabbed = true;
            } else if (pageName == "settings") {  // the HUD toggle: flips the setting and writes qwnext.cfg
                const bool before = settings.showHud;
                if (!screens->firstCentre("#hud", cx, cy)) return fail("selftest-page: no HUD toggle shown");
                act(screens->click(cx, cy));
                if (std::string c = screens->takeCommand(); !c.empty()) runBind(c, true);  // option rows run console lines
                runCommand({"cfg_save"});  // the cfg only changes when the player asks
                std::ifstream saved(qw::utf8Path(settingsPath), std::ios::binary);
                const std::string text((std::istreambuf_iterator<char>(saved)), std::istreambuf_iterator<char>());
                if (settings.showHud == before || !menu.status.empty() || text != settings.serialize())
                    return fail("selftest-page: the HUD toggle did not change and save the setting");
                std::printf("qwnext: page settings HUD toggle clicked, saved hud %d to %s\n", settings.showHud, settingsPath.c_str());
                saved.close();  // Windows cannot delete an open file
                // Rebinding through the real event path: the capture line, then a key press, binds J to +jump.
                runCommand({"capture", "+jump"});
                SDL_Event e{};
                e.type = SDL_EVENT_KEY_DOWN; e.key.key = SDLK_J; e.key.down = true; e.key.windowID = SDL_GetWindowID(win);
                pushOwn(e);
                settingsRebind = true;
            } else {
            if (pageName == "home") {
                if (artDialog) {
                    if (!screens->firstCentre("#art-later", cx, cy)) return fail("selftest-page: missing art download choice");
                    screens->click(cx, cy);
                    if (screens->takeCommand() != "art_download later") return fail("selftest-page: art choice did not answer the click");
                    pageChecked = quit = true;
                    continue;
                }
                if (!screens->firstCentre("card.tile", cx, cy)) {
                    if (wordsOnly) { pageChecked = quit = true; continue; }
                    if (static bool asked = false; !std::exchange(asked, true)) { screens->showLocal(); continue; }
                    return fail("selftest-page: no map shown");
                }
                screens->click(cx, cy);
                if (screens->takeCue() != "click") return fail("selftest-page: a map made no sound");
                for (const char* name : {"hover", "click", "page", "back", "found", "enter"})
                    if (!menuSound(name)) return fail(std::string("selftest-page: cannot play ui/sounds/") + name + ".wav");
                if (screens->takeCommand().rfind("map ", 0) != 0) return fail("selftest-page: a map did not answer the click");
                if (!screens->firstCentre(".hm-demos demo", cx, cy)) { pageChecked = quit = true; continue; }  // no demos on this computer
            }
            if (!screens->firstCentre(pageName == "home" ? ".hm-demos demo" : pageName == "league" ? ".lg-pick chip" : "card", cx, cy)) return fail("selftest-page: no entry shown");
            menu.status.clear();  // nothing stale from an earlier source may count as this click's outcome
            if (pageName == "servers") {  // a click selects the row; the Assistir button opens it
                screens->click(cx, cy);
                if (!screens->firstCentre("#sv-watch", cx, cy)) {  // it takes no spectators: Play is somebody's game, so the click is all
                    if (!screens->firstCentre("#sv-play", cx, cy)) return fail("selftest-page: no Play button");
                    screens->click(cx, cy);
                    if (screens->takeCommand().rfind("join ", 0) != 0) return fail("selftest-page: Play did not answer the click");
                    pageChecked = quit = true;
                    continue;
                }
                screens->click(cx, cy);
                const std::string c = screens->takeCommand();
                if (c.rfind("observe ", 0) != 0) return fail("selftest-page: Watch did not answer the click");
                runBind(c, true);
            } else {
                const qw::Menu::Action clicked = screens->click(cx, cy);
                if (pageName == "cast") {
                    if (screens->takeCommand().rfind("broadcast ", 0) != 0) return fail("selftest-page: the live game did not answer the click");
                    pageChecked = quit = true;  // not joined: it is somebody's game
                    continue;
                }
                if (pageName == "league") {
                    if (screens->takeCommand().rfind("league_", 0) != 0) return fail("selftest-page: the ladder's modes did not answer the click");
                    pageChecked = quit = true;
                    continue;
                }
                if (pageName == "jump") {
                    if (screens->takeCommand().rfind("race_pick ", 0) != 0) return fail("selftest-page: the course did not answer the click");
                    pageChecked = quit = true;
                    continue;
                }
                if (clicked != qw::Menu::Action::Open) return fail("selftest-page: the first entry did not answer the click");
                act(clicked);
            }
            // a public server may refuse or ignore a spectator: for servers this click's own connect attempt is the pass
            const bool tried = pageName == "servers" && !menu.input.empty() && menu.status == "no answer from " + menu.input;
            if (!tried && (!hasSource() || menu.open)) return fail("selftest-page: clicking the first entry did not open it: " + menu.status);
            if (tried) std::printf("qwnext: page servers card click tried %s\n", menu.status.c_str() + 15);
            else std::printf("qwnext: page %s entry clicked, opened %s\n", pageName.c_str(), menu.input.c_str());
            pageChecked = true;
            quit = true;
            }
        }
        ++frames;
        if (trial) {
            using Now = qw::VideoTest::Now;
            const Now said = hasSource() ? trial->frame(SDL_GetTicksNS() / 1e9, worldUp && !assets->loading() && playing() && session->active()) : Now::Failed;
            if (said == Now::Try) runCommand({"gfx_preset", trial->preset()}), r->setVsync(false);
            else if (said != Now::Waiting) endTrial(said == Now::Failed);
        }
        if (!shareSite.empty()) {  // the speed of play, sent when it stops: with the menu open, or on another map
            static uint64_t last = 0;
            const uint64_t now = SDL_GetTicksNS();
            const bool live = sharing.said() == qw::Sharing::Say::Yes && worldUp && !menu.open && !timedemo && (selftest > 0 || SDL_GetWindowFlags(win) & SDL_WINDOW_INPUT_FOCUS);
            if (live && last && assets->map() == speedMap) speedMeter.frame(static_cast<double>(now - last) / 1e6);
            else if ((menu.open || !worldUp || assets->map() != speedMap) && speedMeter.worth()) {
                qw::SpeedReport s{QWNEXT_VERSION, SDL_GetPlatform(), qw::cpuName(), r->gpuName(), settings.gfxPreset, speedMap, SDL_GetSystemRAM(), pw, ph, settings.renderScale, settings.maxFps, settings.vsync};
                speedMeter.fill(s), speedMeter.clear(), speedMap.clear();
                if (s.fps) sharing.send(s);
            }
            if (live && assets->map() != speedMap) speedMeter.clear(), speedMap = assets->map();
            last = live ? now : 0;
            if (const std::string told = sharing.news(); !told.empty()) menu.status = screens->translated(told), console.print(menu.status);
        }
        if (selftest <= 0 || capped) {  // under 600 fps for five seconds of play: a line in configs/slow-fps.txt says where the time went
            static struct { double at = 0, loop = 0, ui = 0, present = 0; unsigned n = 0; int lines = 0; } seen;
            const double t = SDL_GetTicksNS() / 1e9;
            if (menu.open || !worldUp || timedemo || SDL_GetWindowFlags(win) & SDL_WINDOW_MINIMIZED || (selftest <= 0 && !(SDL_GetWindowFlags(win) & SDL_WINDOW_INPUT_FOCUS))) seen.at = 0;
            else if (seen.at == 0) seen.at = t, seen.loop = tLoop, seen.ui = tUi, seen.present = tPresent, seen.n = frames;
            else if (t - seen.at >= 5) {
                const double n = frames - seen.n, fps = n / (t - seen.at);
                if (fps < (settings.maxFps > 0 ? std::min(600.0, settings.maxFps * 0.9) : 600.0) && n > 0 && seen.lines < 40) {
                    ++seen.lines;
                    std::ofstream(qw::utf8Path(settingsPath).parent_path() / "slow-fps.txt", std::ios::app)
                        << static_cast<int>(fps) << " fps, map " << assets->map() << ", preset " << settings.gfxPreset << ", cl_maxfps " << settings.maxFps << ", vsync " << settings.vsync
                        << ", renderscale " << settings.renderScale << ", window " << pw << 'x' << ph << (settings.fullscreen ? " fullscreen" : "") << ", art " << settings.newWorld << settings.newWeapons << settings.newItems << settings.newPlayers
                        << "; us per frame: game " << static_cast<int>((tLoop - seen.loop) * 1e6 / n) << ", hud " << static_cast<int>((tUi - seen.ui) * 1e6 / n)
                        << ", present " << static_cast<int>((tPresent - seen.present) * 1e6 / n) << ", gpu " << static_cast<int>(r->gpuMicros()) << '\n';
                }
                seen.at = 0;
            }
        }
        if (const double ms = std::chrono::duration<double, std::milli>(Clock::now() - f0).count(); selftest > 0 && ms > 8)
            std::printf("qwnext: slow frame at %.2f s: %.0f ms (loop %.0f, ui %.0f, present %.0f), page %s\n", wall, ms, std::chrono::duration<double, std::milli>(f1 - f0).count(),
                        std::chrono::duration<double, std::milli>(f2 - f1).count(), std::chrono::duration<double, std::milli>(f3 - f2).count(), menu.open ? screens->page().c_str() : "-");
        if ((timedemo || selftest > 0) && worldUp && frameMs.size() == 1) r->measureDelay(&delayMs);
        if ((timedemo || selftest > 0) && worldUp && !(capped && menu.open)) frameMs.push_back(std::chrono::duration<float, std::milli>(Clock::now() - (capped ? loopBegin : f0)).count());
        if (!draw.empty() || (assets && !assets->map().empty())) ++sourceFrames;
    }
    freeze.reset();
    if (session) session->finish();
    if (std::string err; updater && updater->poll() == qw::Updater::State::Ready && !installUpdate(err)) std::fprintf(stderr, "qwnext: update: %s\n", err.c_str());  // the next start is the new one

    if (session && session->sendWait() > 0) std::printf("qwnext: moves sent %.3f ms after their time on average\n", session->sendWait());
    if (frames) std::printf("qwnext: frame time us: loop %.1f, ui %.1f, present %.1f, gpu %.1f\n", tLoop * 1e6 / frames, tUi * 1e6 / frames, tPresent * 1e6 / frames, r->gpuMicros());
    std::printf("qwnext: %u frames, %s, map %s%s, validation messages %u\n", frames, sourceLabel.empty() ? "no source" : sourceLabel.c_str(),
                assets ? assets->map().c_str() : "-", demo ? (" at " + clockText(demo->time()) + (demo->finished() ? " (end)" : "")).c_str() : "",
                r->validationMessages());
    if (!frameMs.empty()) frameMs.erase(frameMs.begin());  // the frame that loaded the map: the others do not count it either
    if (!frameMs.empty()) {
        double sum = 0;
        for (const float t : frameMs) sum += t;
        const size_t n = frameMs.size();
        std::sort(frameMs.begin(), frameMs.end());
        auto at = [&](double q) { return frameMs[std::min(n - 1, static_cast<size_t>(q * n))]; };
        std::printf("qwnext: %s %zu frames %.1f seconds %.1f fps, ms: average %.3f, median %.3f, 99%% %.3f, 99.9%% %.3f, worst %.3f\n", timedemo ? "timedemo" : "selftest", n, sum / 1000,
                    n * 1000 / sum, sum / n, at(0.5), at(0.99), at(0.999), frameMs.back());
    }
    r->measureDelay(nullptr);
    if (delayMs.size() > 100) {
        std::sort(delayMs.begin(), delayMs.end());
        auto at = [&](double q) { return delayMs[static_cast<size_t>(q * static_cast<double>(delayMs.size()))]; };
        std::printf("qwnext: input to finished picture, ms: median %.3f, 95%% %.3f, 99%% %.3f\n", at(0.5), at(0.95), at(0.99));
    }
    smoothEye.report("own view");
    if (scriptsChanged) saveSettings();
    if (selftest <= 0 && !timedemo && pageOut.empty() && asText() != savedText)  // nothing is lost: cfg_load unsaved
        settings.save(utf8(qw::utf8Path(settingsPath).parent_path() / "unsaved.cfg"));
    if (std::error_code ec; keepsHistory && !cvarInt("cl_savehistory")) std::filesystem::remove(historyFile, ec);
    else if (const std::string typed = console.history(); keepsHistory && !typed.empty()) std::ofstream(historyFile, std::ios::binary) << typed;
    smoothPlayers.report("other players");
    smoothEntities.report("entities");
    if (hitBeeps || damageShown) std::printf("qwnext: %llu hit sounds, %llu damage numbers drawn\n", static_cast<unsigned long long>(hitBeeps), static_cast<unsigned long long>(damageShown));
    std::printf("qwnext: sound %s, %u started (%u of impacts), %u of messages, %u missing or unreadable\n", audio ? "on" : "off", soundsStarted, impactSounds, chatSounds, soundsMissing);
    if (selftest > 0 && !captureFirst.empty() && captureFirst != "captured") return fail("selftest: no first frame of " + captureFirst);
    if (!pageOut.empty()) {
        if (!pageChecked) return fail("selftest-page: quit before the capture and the click");
        if (opt.validation && r->validationMessages()) return fail("selftest: validation messages");  // the test dir stays for a look
        std::error_code ec;
        if (!selftestDir.empty() && (std::filesystem::remove_all(selftestDir, ec) == static_cast<std::uintmax_t>(-1) || ec))
            return fail("selftest-page: cannot remove " + utf8(selftestDir));
        std::printf("CLIENT PAGE SELFTEST: PASS (%s)\n", pageName.c_str());
        return 0;
    }
    if (selftest > 0 && !uiSource.empty()) {
        if (uiStep != 6 || !sourceFrames) return fail("selftest-ui: flow ended at step " + std::to_string(uiStep));
        if (opt.validation && r->validationMessages()) return fail("selftest: validation messages");
        std::printf("CLIENT UI SELFTEST: PASS (typed source, Enter, Esc, Voltar, %sHUD fields, Esc, Sair)\n", demo ? "Space pause, Space resume, " : "");
        return 0;
    }
    if (selftest > 0) {
        if (!sourceFrames || !menuDrawn || menu.open || (demo && (!pauseChecked || !resized)))
            return fail("selftest: no source frames, or the pause, resize or menu check did not run");
        if (demo && !resumeChecked) return fail("selftest: demo resume check did not run");
        if (demo && selftestEof && !finishedBeforeDeadline) return fail("selftest: demo did not reach EOF before the deadline");
        if (opt.validation && r->validationMessages()) return fail("selftest: validation messages");
        std::printf("CLIENT SELFTEST: PASS\n");
    }
    return 0;
}

