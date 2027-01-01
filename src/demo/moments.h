// What is worth seeing in a demo, found by playing it through once beside the one on screen: the timeline of the Demos page.
#pragma once
#include <array>
#include <atomic>
#include <string>
#include <vector>

#include "client/obituary.h"

namespace qw {

struct DemoMoment {
    double time = 0;      // when it begins, on the demo's clock
    char kind = 0;        // 'q' quad, 'p' pentagram, 'r' ring, 's' frags in a row, 'm' marked in the recording
    std::string who;      // "" for a mark
    int frags = 0;        // made during it
    bool operator==(const DemoMoment&) const = default;
};

struct DemoDeath {
    double time = 0;
    Obituary how;
};

struct DemoTaken {  // an armor, a mega health, or a rocket launcher or lightning gun they did not have
    double time = 0;
    std::string who;
    int item = 0;  // index in kItemKinds
    bool operator==(const DemoTaken&) const = default;
};

struct DemoMoments {
    std::vector<DemoTaken> taken;                                   // by time
    std::vector<std::string> names;                                 // whom `places` tells of
    std::vector<std::pair<uint16_t, std::array<float, 3>>> places;  // where they were, alive, four times a second
    std::vector<DemoDeath> deaths;     // all of them, by time
    std::vector<DemoMoment> moments;   // by time
};

// Puts frags and powerups together; apart from the demo, so that a test can feed it.
class MomentFinder {
public:
    void death(double t, const Obituary& how);
    void powerups(double t, const std::string& who, int items);  // STAT_ITEMS of a player, 0 when dead
    void items(double t, const std::string& who, int health, int armor, int items);  // every time, dead or alive
    void place(const std::string& who, const float at[3]);
    void mark(double t) { found_.moments.push_back({t, 'm', "", 0}); }
    DemoMoments finish();
private:
    struct Run { std::string who; double from = 0, last = 0; int frags = 0; };
    void close(const Run& r);
    struct Had { std::string who; int health = 0, armor = 0, items = 0; };
    std::vector<Had> had_;
    DemoMoments found_;
    std::vector<Run> runs_;                                // frags with no more than kGap between them
    struct Held { std::string who; char kind; size_t at; };  // a powerup now worn: its moment in found_
    std::vector<Held> held_;
};

// What a player did up to a moment of the demo (mvd_status).
struct PlayerTally {
    std::array<int, 13> took{};  // by kItemKinds
    int quads = 0, pents = 0, rings = 0;
    int deaths = 0, frags = 0, lifeFrags = 0;
    double life = 0, usualLife = 0, usualFrags = 0;  // seconds alive now; of the lives that ended, on average
};
PlayerTally tallyOf(const DemoMoments& all, const std::string& who, double now);

// Reads the whole file; seconds of work for a long match, so on another thread. Leaves early when `stop` turns true.
DemoMoments demoMoments(const std::string& path, const std::atomic<bool>& stop);

}  // namespace qw
