// Which team holds the map (hud_teamholdbar, hud_teamholdinfo): each piece of it is of the team that was there last.
#pragma once
#include <array>
#include <cstdint>
#include <string>
#include <unordered_map>
#include <vector>

namespace qw {

class MapControl {
public:
    struct Body {  // a living player
        int side = 0;  // 0 or 1
        std::array<float, 3> at{};
    };
    // GAME changes with the map, the sides or the server; then, and when the time jumps back, all is free again.
    void update(const std::string& game, const std::vector<Body>& bodies, double now);
    std::array<int, 2> held() const { return held_; }                     // pieces of each side
    std::array<int, 2> around(const std::array<float, 3>& at) const;      // the same, near a point

private:
    struct Piece { int side; double when; float away; };
    std::unordered_map<uint64_t, Piece> pieces_;
    std::array<int, 2> held_{};
    std::string game_;
    double last_ = -1;
};
// The first side's part of 100, or -1 if nobody holds any.
int heldShare(const std::array<int, 2>& held);

}  // namespace qw
