#include "client/sbar.h"

#include <algorithm>

namespace qw {

std::vector<SbarPiece> classicBar(const SbarState& s) {
    std::vector<SbarPiece> out{{"ibar", 0, 0, 320, 24}, {"sbar", 0, 24, 320, 24}};
    static const char* const kGuns[] = {"shotgun", "sshotgun", "nailgun", "snailgun", "rlaunch", "srlaunch", "lightng"};
    for (int i = 0; i < 7; i++) {
        if (!(s.items & 1 << i)) continue;
        const int flash = static_cast<int>(std::clamp(s.since[static_cast<size_t>(i)], 0.0, 1.0) * 10);
        const std::string state = flash < 10 ? "inva" + std::to_string(flash % 5 + 1) : s.active == 1 << i ? "inv2" : "inv";
        out.push_back({state + "_" + kGuns[i], i * 24, 8, i == 6 ? 48 : 24, 16});
    }
    const auto number = [&](int value, int x, int y, int size, bool red) {  // three digits, to the right
        const std::string t = std::to_string(std::clamp(value, -99, 999));
        int at = x + (3 - static_cast<int>(t.size())) * size;
        for (const char c : t) {
            out.push_back({std::string(size == 8 ? "digit_" : red ? "anum_" : "num_") + (c == '-' ? "minus" : std::string(1, c)), at, y, size, size});
            at += size;
        }
    };
    for (int i = 0; i < 4; i++) number(s.counts[static_cast<size_t>(i)], i * 48 + 6, 0, 8, false);
    static const char* const kItems[] = {"sb_key1", "sb_key2", "sb_invis", "sb_invuln", "sb_suit", "sb_quad"};
    for (int i = 0; i < 6; i++)
        if (s.items & 1 << (17 + i)) out.push_back({kItems[i], 192 + i * 16, 8, 16, 16});
    for (int i = 0; i < 4; i++)
        if (static_cast<unsigned>(s.items) & 1u << (28 + i)) out.push_back({"sb_sigil" + std::to_string(i + 1), 288 + i * 8, 8, 8, 16});

    const bool pent = s.items & 1048576, ring = s.items & 524288;
    if (pent) out.push_back({"disc", 0, 24, 24, 24});
    else if (s.items & 57344) out.push_back({s.items & 32768 ? "sb_armor3" : s.items & 16384 ? "sb_armor2" : "sb_armor1", 0, 24, 24, 24});
    number(pent ? 666 : s.armor, 24, 24, 24, pent || s.armor <= 25);
    const int state = 5 - std::clamp(s.health / 20, 0, 4);
    out.push_back({pent && ring ? "face_inv2" : s.items & 4194304 ? "face_quad" : ring ? "face_invis" : pent ? "face_invul2"
                   : (s.pain ? "face_p" : "face") + std::to_string(state), 112, 24, 24, 24});
    number(s.health, 136, 24, 24, s.health <= 25);
    static const char* const kAmmo[] = {"sb_shells", "sb_nails", "sb_rocket", "sb_cells"};
    for (int i = 0; i < 4; i++)
        if (s.items & 256 << i) { out.push_back({kAmmo[i], 224, 24, 24, 24}); break; }
    number(s.ammo, 248, 24, 24, s.ammo <= 10);
    return out;
}

}  // namespace qw
