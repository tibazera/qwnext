// autotrack: chooses whom to follow while watching, like the auto director of unezQuake's broadcast mode (PR 54).
#pragma once
#include <array>
#include <vector>

#include "proto/svc.h"

namespace qw {

struct Watched {  // what is known of a player now
    int slot = 0, health = 0, armor = 0, items = 0, frags = 0;
};

class Director {
public:
    // Whom to follow at `now` (seconds). A cut holds for 4 s, unless the player died or left, and needs a clear lead.
    int pick(double now, int current, const std::vector<Watched>& players);
    void reset() { *this = Director{}; }

private:
    struct Past { bool known = false; int stack = 0, frags = 0; double hurt = -1e9, scored = -1e9; int damage = 0, kills = 0; };
    std::array<Past, kMaxClients> past_{};
    double cut_ = -1e9, last_ = -1e9;
};

}  // namespace qw
