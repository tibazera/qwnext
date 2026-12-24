// Quake's status bar: which pictures of gfx.wad go where, on a field of 320x48 units, for the HUD styles simples and original.
#pragma once
#include <array>
#include <string>
#include <vector>

namespace qw {

struct SbarPiece {
    std::string pic;  // a name of gfx.wad (sbar, num_0, face1...) or digit_0..9, the small gold ones; textures/wad/NAME in packs, as in ezQuake
    int x = 0, y = 0, w = 0, h = 0;
};

struct SbarState {
    int health = 0, armor = 0, ammo = 0, items = 0, active = 0;
    std::array<int, 4> counts{};       // shells, nails, rockets, cells
    std::array<double, 7> since{};     // seconds each weapon has been held: it flashes for the first one
    bool pain = false;                 // hurt in the last 0.2 s
};

std::vector<SbarPiece> classicBar(const SbarState& s);

}  // namespace qw
