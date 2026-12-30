// QTV streams opened and dropped in the middle, to run under ThreadSanitizer: qtv_thread PORT (see docs/modulos/testes.md)
#include "demo/player.h"
#include "net/qtv.h"
#include <chrono>
#include <cstdio>
#include <thread>
int main(int, char** v) {
    for (int round = 0; round < 6; round++) {  // the last ones leave in the middle, and without an answer
        qw::DemoPlayer p(std::make_unique<qw::QtvStream>(*qw::QtvAddress::parse(round == 5 ? "nowhere.invalid" : std::string("1@127.0.0.1:") + v[1]), "t"), 0.5);
        const int frames = round == 0 ? 1200 : round * 40;
        for (int i = 0; i < frames && !p.finished(); i++) { p.advance(0.01); std::this_thread::sleep_for(std::chrono::milliseconds(10)); }
        std::printf("round %d at %.1f of %.1f\n", round, p.length(), p.ahead());
    }
    std::this_thread::sleep_for(std::chrono::seconds(1));
}
