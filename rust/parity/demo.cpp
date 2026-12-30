// The C++ side of the comparison of demos: plays each one with DemoPlayer and prints a line for each step of it.
// examples/demo_state.rs prints the same for the Rust one; parity/demo.sh compares them.
#include "client/chatfilter.h"
#include "client/script.h"
#include "demo/player.h"
#include "state.h"

namespace qw {  // as client/script.cpp, which needs the whole client
std::string printLine(int level, const std::string& s) {
    std::string raw = s;
    if (level == 3) {
        if (raw.find("#inlay#") != std::string::npos) return {};
        if (const size_t cr = raw.rfind('\r'); cr != std::string::npos && raw.find_first_not_of("\r\n", cr) != std::string::npos) raw.erase(0, cr + 1);
        std::erase_if(raw, [](char c) { return c == '{' || c == '}'; });
    }
    return qwReadable(raw);
}
std::string lowerName(std::string) { return {}; }  // only for a live QTV
}  // namespace qw

int main(int argc, char** argv) {  // STEP SHOW FILE...
    const double pace = std::atof(argv[1]);
    const int show = std::atoi(argv[2]);
    int line = 0;
    for (int f = 3; f < argc; f++) {
        DemoPlayer d(argv[f]);
        if (!d.parser().mvd) {  // the recordings of clients with a client-side game, which only the Rust player takes
            auto& announced = const_cast<SvcParser&>(d.parser()).announced;
            announced.fte |= kFteCsqc;
            announced.mvd1 |= kMvdEzcsqc;
        }
        name("demo"); n(static_cast<long long>(d.length() * 1000));
        for (int step = 0;; step++, line++) {
            const bool good = d.ok() && d.advance(pace);
            name("step"); n(good); n(d.finished() || !good); n(d.marks()); n(d.serverdataCount());
            uint64_t clock;
            const double time = d.time();
            std::memcpy(&clock, &time, 8);
            out += std::to_string(clock);
            for (const auto& p : d.takePrints()) name("print"), n(p.level), s(p.text);
            state(d.parser());
            if (line == show) { std::puts(out.c_str()); return 0; }
            std::printf("%d %s %.3f %s %016llx\n", line, argv[f], d.time(), good ? "read" : "refused", static_cast<unsigned long long>(sumOf(out)));
            out.clear();
            if (!good || d.finished()) { line++; break; }
            if (step % 40 == 39) d.watch(step / 40 % 9 - 1);
        }
    }
}
