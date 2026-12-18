// qwnext-spectate: M1 headless spectator (docs/05-especificacao-m1.md). The session lives in src/client/live.cpp.
#include <chrono>
#include <cstdio>
#include <optional>
#include <string>

#include "client/live.h"

using qw::LiveOptions;

namespace {

void usage() {
    std::fprintf(stderr,
                 "usage: qwnext-spectate <host:port> [--duration seconds] [--record file.qwd]\n"
                 "                       [--basedir dir] [--name name] [--no-chunked]\n");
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
        else if (a == "--no-chunked") o.chunked = false;
        else if (!a.empty() && a[0] != '-' && o.server.empty()) o.server = a;
        else return std::nullopt;
    }
    if (o.server.empty()) return std::nullopt;
    return o;
}

}  // namespace

int main(int argc, char** argv) {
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
