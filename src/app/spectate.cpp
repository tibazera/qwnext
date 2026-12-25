// qwnext-spectate: M1 headless spectator (docs/05-especificacao-m1.md). The session lives in src/client/live.cpp.
#include <array>
#include <chrono>
#include <algorithm>
#include <cmath>
#include <map>
#include <cstdio>
#include <optional>
#include <string>
#include <vector>

#include "client/live.h"
#include "fs/vfs.h"
#include "net/browser.h"

using qw::LiveOptions;

namespace {

void usage() {
    std::fprintf(stderr,
                 "usage: qwnext-spectate --browse [master:port...]  (list servers from QuakeWorld masters)\n"
                 "       qwnext-spectate <host:port> [--duration seconds] [--record file.qwd [--record-late: from half the duration on]]\n"
                 "                       [--basedir dir] [--name name] [--skin name] [--no-chunked] [--csqc]\n"
                 "                       [--play]  (join as a player and walk forward: prints how far we moved)\n");
}

std::optional<LiveOptions> parseArgs(int argc, char** argv) {
    LiveOptions o;
    for (int i = 1; i < argc; ++i) {
        std::string a = argv[i];
        auto next = [&]() -> std::optional<std::string> {
            if (i + 1 >= argc) return std::nullopt;
            return std::string(argv[++i]);
        };
        if (a == "--duration") { auto v = next(); if (!v) return std::nullopt; o.duration = std::stod(*v); }
        else if (a == "--record") { auto v = next(); if (!v) return std::nullopt; o.record = *v; }
        else if (a == "--basedir") { auto v = next(); if (!v) return std::nullopt; o.basedir = *v; }
        else if (a == "--name") { auto v = next(); if (!v) return std::nullopt; o.name = *v; }
        else if (a == "--skin") { auto v = next(); if (!v) return std::nullopt; o.skin = *v; }
        else if (a == "--no-chunked") o.chunked = false;
        else if (a == "--csqc") o.csqc = true;
        else if (a == "--record-late") o.recordLate = true;
        else if (a == "--play") o.spectator = false;
        else if (!a.empty() && a[0] != '-' && o.server.empty()) o.server = a;
        else return std::nullopt;
    }
    if (o.server.empty()) return std::nullopt;
    return o;
}

}  // namespace

int browse(int argc, char** argv) {
    std::vector<std::string> masters(argv + 2, argv + argc);
    if (masters.empty()) masters = qw::kDefaultMasters;
    qw::ServerBrowser b;
    b.refresh(masters);
    const auto t0 = std::chrono::steady_clock::now();
    while (b.busy()) b.poll(std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count());
    int up = 0;
    for (const qw::ServerInfo& si : b.servers()) {
        if (si.pingMs < 0) continue;
        ++up;
        std::printf("%-22s %4d ms %2d/%-2d %-5s %-10s %s | %s\n", si.addr.str().c_str(), si.pingMs, si.players, si.maxPlayers,
                    si.mode.c_str(), si.map.c_str(), si.name.c_str(), si.matchStatus.c_str());
    }
    std::printf("browse: %d of %zu servers answered\n", up, b.servers().size());
    return up > 0 ? 0 : 1;
}

int main(int argc, char** argv) {
    if (argc >= 2 && std::string(argv[1]) == "--browse") return browse(argc, argv);
    auto o = parseArgs(argc, argv);
    if (!o) {
        usage();
        return 2;
    }
    const double duration = o->duration;
    std::string recordAt = o->recordLate ? std::exchange(o->record, {}) : std::string();
    qw::LiveSession s(*o);
    if (!s.start()) {
        std::fprintf(stderr, "FAIL: %s\n", s.error().c_str());
        return 1;
    }
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::duration<double>(duration);
    // --play: walk forward while turning, and measure our own origin (playerinfo of our slot) from the first frame.
    std::optional<std::array<float, 3>> first;
    std::array<float, 3> last{};
    const auto t0 = std::chrono::steady_clock::now();
    float farthest = 0;  // the path turns, so it may end near where it started
    // Prediction check: what we predicted for each sent sequence, against the server state that answers it.
    std::optional<qw::Collision> col;
    std::map<int, std::array<float, 3>> predicted;
    qw::WaterJumps waterjump{};
    double errSum = 0, errMax = 0;
    int compared = 0, exact = 0, lastAck = -1;
    while (std::chrono::steady_clock::now() < deadline && s.step(o->spectator ? 1000 : 10)) {
        if (!recordAt.empty() && std::chrono::steady_clock::now() > t0 + std::chrono::duration<double>(duration / 2))
            std::printf("record in the middle: %s\n", s.startRecord(std::exchange(recordAt, {})) ? "ok" : "FAIL");
        if (o->spectator || !s.active() || s.parser().spectator) continue;
        const qw::PlayerState& me = s.parser().playerStates[s.parser().playernum];
        if (!me.sequence) continue;
        last = {me.origin[0], me.origin[1], me.origin[2]};
        if (!first) first = last;
        farthest = std::max(farthest, std::hypot(last[0] - (*first)[0], last[1] - (*first)[1]));
        if (!col) {
            qw::Vfs vfs(o->basedir, s.parser().gamedir);
            if (auto b = vfs.read(s.parser().models.size() > 1 ? s.parser().models[1] : std::string())) col = qw::Collision::load(*b);
            if (!col) { std::printf("PREDICT FAIL: cannot load the map hulls\n"); return 1; }
        }
        const int ack = s.acknowledged();
        if (ack != lastAck) {  // a new server answer: compare it with what we predicted for that sequence
            lastAck = ack;
            if (auto it = predicted.find(ack); it != predicted.end()) {
                const float e = std::hypot(it->second[0] - me.origin[0], it->second[1] - me.origin[1], it->second[2] - me.origin[2]);
                errSum += e;
                errMax = std::max<double>(errMax, e);
                ++compared;
                exact += e < 0.25f;
                if (e > 2)
                    std::printf("PREDICT miss %.2f at %.2f s: predicted %.1f %.1f %.1f, server %.1f %.1f %.1f velocity %.0f %.0f %.0f flags %x\n", e,
                                std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count(), it->second[0], it->second[1], it->second[2],
                                me.origin[0], me.origin[1], me.origin[2], me.velocity[0], me.velocity[1], me.velocity[2], static_cast<unsigned>(me.flags));
            }
            predicted.erase(predicted.begin(), predicted.upper_bound(ack));
        }
        const qw::PendingMoves moves = s.pending();
        if (moves.cmds.size() > 1) {  // the newest prediction of the last sent sequence, before its answer comes
            const qw::PmoveState st = qw::predictOwn(s.parser(), *col, qw::solidsOf(s.parser()), moves, waterjump);
            predicted[moves.sequence] = {st.origin[0], st.origin[1], st.origin[2]};
        }
        qw::Usercmd c;
        const double t = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
        // A new direction now and then, so walls do not stop the test, and turning, strafing and jumps on the way.
        c.angles[1] = static_cast<float>(static_cast<int>(t / 1.5) * 90 % 360 + 25 * std::sin(t * 3));
        c.forward = 400;
        const double sway = std::sin(t * 2.2), beat = std::fmod(t, 2.0);
        c.side = sway > 0.4 ? 400 : sway < -0.4 ? -400 : 0;
        if (beat < 0.1 || (beat > 0.3 && beat < 0.9)) c.buttons = 2;  // the second press comes in the air and waits for the floor
        s.setCmd(c);
    }
    s.finish();
    int rc = s.summary();
    if (!o->spectator) {
        const float d = farthest;
        std::printf("PLAY %s: moved %.0f units (%s)\n", d > 64 ? "PASS" : "FAIL", d, first ? "own playerinfo seen" : "no own playerinfo");
        if (d <= 64 && rc == 0) rc = 1;
        const double mean = compared ? errSum / compared : 1e9;
        // A teleporter or a moving lift cannot be known ahead; everything else must land where the server says.
        const bool good = compared > 50 && exact * 5 >= compared * 4;
        std::printf("PREDICT %s: %d answers compared, %.1f%% within a quarter unit, mean error %.2f, max %.2f units\n", good ? "PASS" : "FAIL",
                    compared, compared ? exact * 100.0 / compared : 0.0, compared ? mean : 0.0, errMax);
        if (!good && rc == 0) rc = 1;
    }
    return rc;
}
