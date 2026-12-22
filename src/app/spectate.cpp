// qwnext-spectate: M1 headless spectator (docs/05-especificacao-m1.md). The session lives in src/client/live.cpp.
#include <chrono>
#include <cstdio>
#include <optional>
#include <string>
#include <vector>

#include "client/live.h"
#include "net/browser.h"

using qw::LiveOptions;

namespace {

void usage() {
    std::fprintf(stderr,
                 "usage: qwnext-spectate --browse [master:port...]  (list servers from QuakeWorld masters)\n"
                 "       qwnext-spectate <host:port> [--duration seconds] [--record file.qwd]\n"
                 "                       [--basedir dir] [--name name] [--skin name] [--no-chunked]\n");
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
    qw::LiveSession s(*o);
    if (!s.start()) {
        std::fprintf(stderr, "FAIL: %s\n", s.error().c_str());
        return 1;
    }
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::duration<double>(duration);
    while (std::chrono::steady_clock::now() < deadline && s.step(1000)) {
    }
    s.finish();
    return s.summary();
}
