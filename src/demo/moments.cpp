#include "demo/moments.h"

#include <algorithm>

#include "client/scene.h"
#include "client/script.h"
#include "demo/item_clock.h"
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

void MomentFinder::death(double t, const Obituary& how) {
    found_.deaths.push_back({t, how});
    const std::string& killer = how.killer;
    if (killer.empty() || how.suicide || how.teamkill) return;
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

void MomentFinder::items(double t, const std::string& who, int health, int armor, int items) {
    auto h = std::find_if(had_.begin(), had_.end(), [&](const Had& x) { return x.who == who; });
    if (h == had_.end()) h = had_.insert(h, Had{who});
    if (h->health > 0 && health > 0)  // what they are born with is not taken
        for (int k = 0; k < 13; k++) {
            const int bit = kItemKinds[k].bit;
            const bool worn = bit == 8192 || bit == 16384 || bit == 32768;
            if (worn ? (items & bit) && armor > h->armor : (bit == 65536 || bit == 32 || bit == 64) && (items & ~h->items & bit)) found_.taken.push_back({t, who, k});
        }
    *h = {who, health, armor, items};
}

void MomentFinder::place(const std::string& who, const float at[3]) {
    auto n = std::find(found_.names.begin(), found_.names.end(), who);
    if (n == found_.names.end()) n = found_.names.insert(n, who);
    if (n - found_.names.begin() <= UINT16_MAX) found_.places.push_back({static_cast<uint16_t>(n - found_.names.begin()), {at[0], at[1], at[2]}});
}

DemoMoments MomentFinder::finish() {
    for (const Run& r : runs_) close(r);
    runs_.clear();
    held_.clear();
    std::stable_sort(found_.moments.begin(), found_.moments.end(), [](const DemoMoment& a, const DemoMoment& b) { return a.time < b.time; });
    return std::move(found_);
}

PlayerTally tallyOf(const DemoMoments& all, const std::string& who, double now) {
    PlayerTally t;
    for (const DemoTaken& k : all.taken)
        if (k.time <= now && k.who == who && k.item >= 0 && k.item < static_cast<int>(t.took.size())) t.took[static_cast<size_t>(k.item)]++;
    for (const DemoMoment& m : all.moments)
        if (m.time <= now && m.who == who) t.quads += m.kind == 'q', t.pents += m.kind == 'p', t.rings += m.kind == 'r';
    double born = 0;
    for (const DemoDeath& d : all.deaths) {
        if (d.time > now) break;
        if (d.how.killer == who && !d.how.suicide && !d.how.teamkill && d.how.victim != who) t.frags++, t.lifeFrags++;
        if (d.how.victim == who) t.deaths++, t.lifeFrags = 0, born = d.time;
    }
    t.life = std::max(now - born, 0.0);
    if (t.deaths) t.usualLife = born / t.deaths, t.usualFrags = static_cast<double>(t.frags - t.lifeFrags) / t.deaths;
    return t;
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
                if (const auto o = readObituary(plainText(line.text), names)) find.death(d.time(), *o);
        for (size_t i = 0; i < names.size(); i++) {
            if (names[i].empty() || (!ps.mvd && (ps.spectator || i != static_cast<size_t>(ps.playernum)))) continue;  // a player's own recording tells only of that one
            const auto& stats = ps.mvd ? ps.playerStats[i] : ps.stats;
            find.powerups(d.time(), names[i], stats[0] > 0 ? stats[15] : 0);  // STAT_HEALTH, STAT_ITEMS
            find.items(d.time(), names[i], stats[0], stats[4], stats[15]);
            if (stats[0] > 0 && playerCurrent(ps, static_cast<int>(i))) find.place(names[i], ps.playerStates[i].origin);
        }
        for (; marks < d.marks(); marks++) find.mark(d.time());
    }
    return stop ? DemoMoments{} : find.finish();
}

}  // namespace qw
