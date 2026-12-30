// autotrack: chooses whom to follow while watching, like the auto director of unezQuake's broadcast mode (PR 54).
#pragma once
#include <array>
#include <string>
#include <vector>

#include "proto/svc.h"

namespace qw {

struct Watched {  // what is known of a player now
    int slot = 0, health = 0, armor = 0, items = 0, frags = 0;
    std::string team = {};  // "" without teams
};

class Director {
public:
    // Whom to follow at `now` (seconds). A cut holds for 4 s, unless the player died or left, and needs a clear lead.
    int pick(double now, int current, const std::vector<Watched>& players);
    // Split screen: each of `views` keeps its team and goes to the best player of it that no view has, as pick does.
    void spread(double now, std::vector<int>& views, const std::vector<Watched>& players);
    // How many views what is going on deserves: 1, 2 or 4. An answer holds for 8 s.
    int layout(double now, const std::vector<Watched>& players);
    void reset() { *this = Director{}; }

private:
    struct Past { bool known = false; int stack = 0, frags = 0; double hurt = -1e9, scored = -1e9; int damage = 0, kills = 0; };
    std::array<double, kMaxClients> score_{};
    std::array<double, 4> cuts_{-1e9, -1e9, -1e9, -1e9};
    double laidOut_ = -1e9;
    int views_ = 1;
    void rate(double now, const std::vector<Watched>& players);  // fills score_
    std::array<Past, kMaxClients> past_{};
    double cut_ = -1e9, last_ = -1e9;
};

// Split screen (cl_multiview): the slots of the `others` views beside the one of `tracked`. Who has a view keeps it; following
// someone who has one makes the two change places; a free view goes to the team seen least and there to the most frags.
// before: whom the last call followed; -1 at the start.
void pickViews(const SvcParser& p, int tracked, size_t others, std::vector<int>& views, int& before);

}  // namespace qw
