// What is worth seeing in a demo, found by playing it through once beside the one on screen: the timeline of the Demos page.
#pragma once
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

struct DemoMoments {
    std::vector<DemoDeath> deaths;     // all of them, by time
    std::vector<DemoMoment> moments;   // by time
};

// Puts frags and powerups together; apart from the demo, so that a test can feed it.
class MomentFinder {
public:
    void death(double t, const Obituary& how);
    void powerups(double t, const std::string& who, int items);  // STAT_ITEMS of a player, 0 when dead
    void mark(double t) { found_.moments.push_back({t, 'm', "", 0}); }
    DemoMoments finish();
private:
    struct Run { std::string who; double from = 0, last = 0; int frags = 0; };
    void close(const Run& r);
    DemoMoments found_;
    std::vector<Run> runs_;                                // frags with no more than kGap between them
    struct Held { std::string who; char kind; size_t at; };  // a powerup now worn: its moment in found_
    std::vector<Held> held_;
};

// Reads the whole file; seconds of work for a long match, so on another thread. Leaves early when `stop` turns true.
DemoMoments demoMoments(const std::string& path, const std::atomic<bool>& stop);

}  // namespace qw
