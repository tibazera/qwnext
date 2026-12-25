// The match strip at the top of our HUD: the two sides that matter, and the time that is left.
#pragma once
#include <algorithm>
#include <cstdio>
#include <string>
#include <vector>

namespace qw {

struct MatchSide {
    std::string name;
    int frags = 0, colors = 0;  // colorPair
    bool mine = false;          // of the player who is shown
};

// everyone: the players, `mine` on the one who is shown. With teams their frags are added up. The shown side and the best of the
// others, or the two best. Playing: ours first. Watching: by name, so that they stay in place when the camera goes to another player.
inline std::vector<MatchSide> matchSides(const std::vector<std::pair<std::string, MatchSide>>& everyone, bool teams, bool playing) {
    std::vector<MatchSide> all;
    for (const auto& [team, p] : everyone) {
        const auto it = teams ? std::find_if(all.begin(), all.end(), [&team = team](const MatchSide& s) { return s.name == team; }) : all.end();
        if (it == all.end()) all.push_back({teams ? team : p.name, p.frags, p.colors, p.mine});
        else it->frags += p.frags, it->mine |= p.mine;
    }
    std::stable_sort(all.begin(), all.end(), [](const MatchSide& a, const MatchSide& b) { return a.mine != b.mine ? a.mine : a.frags > b.frags; });
    if (all.size() > 2) all.resize(2);
    if (!playing) std::sort(all.begin(), all.end(), [](const MatchSide& a, const MatchSide& b) { return a.name < b.name; });
    return all;
}

// limit 0: the time that went by. Past the limit: "+0:12".
inline std::string matchTime(int limit, int gone) {
    const int left = limit > 0 ? limit - gone : gone, s = left < 0 ? -left : left;
    char t[24];
    std::snprintf(t, sizeof t, "%s%d:%02d", left < 0 ? "+" : "", s / 60, s % 60);
    return t;
}

}  // namespace qw
