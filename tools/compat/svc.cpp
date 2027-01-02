// Headless adapter of the actual C++ SvcParser for differential tests.
#include "proto/svc.h"
#include <iostream>
#include <sstream>
#include <cstring>
#include <iomanip>

static uint32_t bits(float value) { uint32_t out; std::memcpy(&out, &value, 4); return out; }
int main() {
    for (std::string line; std::getline(std::cin, line);) {
        std::istringstream input(line); uint32_t fte, fte2, mvd1; int mvd; std::string hex;
        if (!(input >> fte >> fte2 >> mvd1 >> mvd >> hex)) return 2;
        std::vector<uint8_t> bytes;
        if (hex != "-") for (size_t i = 0; i < hex.size(); i += 2) bytes.push_back(static_cast<uint8_t>(std::stoul(hex.substr(i, 2), nullptr, 16)));
        qw::SvcParser p({}); p.ext = p.announced = {fte, fte2, mvd1}; p.mvd = mvd != 0;
        qw::MsgReader r(bytes.data(), bytes.size());
        try { p.parse(r, 1, 1); }
        catch (const std::exception&) { std::cout << "error\n"; continue; }
        const auto& entities = p.frames[1].entities;
        std::cout << "ok " << p.stats[0] << ' ' << p.players[0].frags << ' ' << p.paused << ' '
            << p.models.size() << ' ' << p.allModels << ' ' << p.sounds.size() << ' ' << p.servercount << ' '
            << p.validSequence << ' ' << entities.size() << ' '
            << (entities.empty() ? 0 : entities[0].modelindex) << ' '
            << (entities.empty() ? 0 : bits(entities[0].origin[0])) << ' '
            << p.playerModel << ' ' << bits(p.playerStates[0].origin[0]) << ' '
            << p.rdLive() << ' ' << p.soundEventCount << ' ' << p.tempEventCount << ' '
            << p.players[0].userid << ' ' << p.statics.size() << ' ' << p.damageCount << ' '
            << p.setAngleCount << ' ' << p.centerprintCount << '\n';
    }
}
