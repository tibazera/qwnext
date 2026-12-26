#include "demo/moments.h"

#include <algorithm>

#include "client/obituary.h"
#include "client/scene.h"
#include "client/script.h"
#include "demo/player.h"
#include "proto/qwchar.h"

namespace qw {
namespace {
constexpr double kGap = 5;      // seconds from one frag to the next of the same run
constexpr int kRun = 3;         // frags that make one worth a mention
constexpr std::pair<int, char> kPowerups[] = {{4194304, 'q'}, {1048576, 'p'}, {524288, 'r'}};  // IT_QUAD, IT_INVULNERABILITY, IT_INVISIBILITY
}

void MomentFinder::close(const Run& r) {
    if (r.frags >= kRun) found_.moments.push_back({r.from, 's', r.who, r.frags});
}

void MomentFinder::frag(double t, const std::string& killer) {
    found_.frags.push_back(static_cast<float>(t));
    if (killer.empty()) return;
    for (const Held& h : held_) if (h.who == killer) found_.moments[h.at].frags++;
    if (std::any_of(held_.begin(), held_.end(), [&](const Held& h) { return h.who == killer; })) return;  // told by the powerup
    auto r = std::find_if(runs_.begin(), runs_.end(), [&](const Run& x) { return x.who == killer; });
    if (r == runs_.end()) r = runs_.insert(r, Run{killer, t, t, 0});
    if (t - r->last > kGap) { close(*r); *r = Run{killer, t, t, 0}; }
    r->last = t;
    r->frags++;
}

void MomentFinder::powerups(double t, const std::string& who, int items) {
    for (const auto& [bit, kind] : kPowerups) {
        const auto h = std::find_if(held_.begin(), held_.end(), [&, k = kind](const Held& x) { return x.who == who && x.kind == k; });
        if ((items & bit) && h == held_.end()) {
            found_.moments.push_back({t, kind, who, 0});
            held_.push_back({who, kind, found_.moments.size() - 1});
        } else if (!(items & bit) && h != held_.end()) held_.erase(h);
    }
}

DemoMoments MomentFinder::finish() {
    for (const Run& r : runs_) close(r);
    runs_.clear();
    held_.clear();
    std::stable_sort(found_.moments.begin(), found_.moments.end(), [](const DemoMoment& a, const DemoMoment& b) { return a.time < b.time; });
    return std::move(found_);
}

DemoMoments demoMoments(const std::string& path, const std::atomic<bool>& stop) {
    DemoPlayer d(path);
    MomentFinder find;
    int marks = 0;
    while (!stop && !d.finished() && d.advance(0.25)) {
        const SvcParser& ps = d.parser();
        std::vector<std::string> names;
        for (const PlayerInfo& p : ps.players) names.push_back(p.userinfo.empty() ? "" : qwReadable(infoStr(p.userinfo, "name")));
        for (const ServerPrint& line : d.takePrints())
            if (line.level != 3)
                if (const auto o = readObituary(plainText(line.text), names)) find.frag(d.time(), o->suicide || o->teamkill ? "" : o->killer);
        for (size_t i = 0; i < names.size(); i++) {
            if (names[i].empty() || (!ps.mvd && (ps.spectator || i != static_cast<size_t>(ps.playernum)))) continue;  // a player's own recording tells only of that one
            const auto& stats = ps.mvd ? ps.playerStats[i] : ps.stats;
            find.powerups(d.time(), names[i], stats[0] > 0 ? stats[15] : 0);  // STAT_HEALTH, STAT_ITEMS
        }
        for (; marks < d.marks(); marks++) find.mark(d.time());
    }
    return stop ? DemoMoments{} : find.finish();
}

}  // namespace qw
