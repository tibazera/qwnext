#include "client/match.h"

#include <algorithm>
#include <cstdlib>
#include <vector>

#include "client/scene.h"
#include "client/script.h"
#include "proto/qwchar.h"

namespace qw {

namespace {
// MT_CleanString: readable characters only, and "_" for the ones a file name cannot have.
std::string clean(const std::string& raw, bool folders) {
    std::string out;
    for (char c : qwReadable(raw)) {
        if (static_cast<unsigned char>(c) < ' ' || std::string("?*:<>\"|").find(c) != std::string::npos || (!folders && (c == ' ' || c == '/' || c == '\\'))) c = '_';
        if (c != '_' || out.empty() || out.back() != '_') out += c;
    }
    return out;
}
}  // namespace

std::string safeRelative(const std::string& path) {
    std::string out;
    for (size_t i = 0; i <= path.size();) {
        const size_t e = std::min(path.find_first_of("/\\", i), path.size());
        std::string part = clean(path.substr(i, e - i), true);
        while (!part.empty() && (part.back() == ' ' || part.back() == '.')) part.pop_back();  // Windows drops them; ".." goes too
        part.erase(0, std::min(part.find_first_not_of(' '), part.size()));
        const std::string stem = lowerName(part.substr(0, part.find('.')));
        if (!stem.empty() && !recordName(stem) && recordName(stem + "_")) part = "_" + part;  // con, nul, com1...
        if (!part.empty()) out += (out.empty() ? "" : "/") + part;
        i = e + 1;
    }
    return out;
}

MatchName matchName(const SvcParser& p, const std::string& map, const std::tm& when, const std::function<std::string(const std::string&)>& cvar) {
    struct Who { std::string name, team; };
    std::vector<Who> all;
    std::vector<std::string> teams;
    const auto field = [&](size_t slot, const char* key) { return infoStr(p.players[slot].userinfo, key); };
    for (size_t i = 0; i < p.players.size(); i++) {
        if (field(i, "name").empty() || !field(i, "*spectator").empty()) continue;
        all.push_back({field(i, "name"), field(i, "team")});
        if (std::find(teams.begin(), teams.end(), all.back().team) == teams.end()) teams.push_back(all.back().team);
    }
    const auto number = [&](const char* key) {
        const auto it = p.serverinfo.find(key);
        return it == p.serverinfo.end() ? 0 : std::atoi(it->second.c_str());
    };
    const auto members = [&](const std::string& team) { return static_cast<int>(std::count_if(all.begin(), all.end(), [&](const Who& w) { return w.team == team; })); };
    const auto me = static_cast<size_t>(p.playernum);
    const std::string myName = field(me, "name");
    std::string player1 = myName, player2, team1 = field(me, "team"), team2;
    if (p.spectator) {
        player1 = !all.empty() ? all[0].name : "";
        player2 = all.size() > 1 ? all[1].name : "";
        team1 = !teams.empty() ? teams[0] : "";
        team2 = teams.size() > 1 ? teams[1] : "";
    } else {
        for (const Who& w : all) if (player2.empty() && w.name != myName) player2 = w.name;
        for (const Who& w : all) if (team2.empty() && w.team != team1) team2 = w.team;
    }
    const int teamplay = number("teamplay");
    int largest = 0;
    std::string counts, names;
    for (const std::string& t : teams) {
        const int n = members(t);
        if (!t.empty()) largest = std::max(largest, n);
        counts += (counts.empty() ? "" : cvar("match_name_on")) + std::to_string(n);
        names += (names.empty() ? "" : cvar("match_name_versus")) + clean(t, false);
    }
    const auto roster = [&](const std::string& team) {
        std::string out;
        for (const Who& w : all) if (w.team == team) out += (out.empty() ? "" : cvar("match_name_and")) + clean(w.name, false);
        return out;
    };

    MatchName m;  // MT_GetMatchType, without Team Fortress
    if (all.empty()) m.type = "empty";
    else if (all.size() == 1) m.type = "solo";
    else if (p.gamedir.find("arena") != std::string::npos) m.type = "arena";
    else if (!number("deathmatch")) m.type = "coop";
    else if (all.size() == 2) m.type = !teamplay || teams.size() == 2 ? "duel" : "unknown";
    else if (!teamplay || largest <= 1) m.type = "ffa";
    else if (teams.size() != 2) m.type = teams.size() > 2 ? "multiteam" : "unknown";
    else m.type = largest == 2 ? "2on2" : largest == 3 ? "3on3" : largest == 4 ? "4on4" : "tdm";

    const std::string format = m.type == "empty" ? "%n - [%M]" : m.type == "unknown" ? "%n - [%C players] - [%M]" : cvar("match_format_" + m.type);
    std::string out;
    for (size_t i = 0; i < format.size(); i++) {
        if (format[i] != '%' || i + 1 == format.size()) { out += format[i]; continue; }
        const auto stamp = [&](const char* f) { char b[8] = ""; return std::string(b, std::strftime(b, sizeof b, f, &when)); };
        switch (const char c = format[++i]) {
            case '%': out += '%'; break;
            case 'n': out += (cvar("match_name_nick").empty() ? clean(myName, false) : cvar("match_name_nick")) + (p.spectator ? cvar("match_name_spec") : ""); break;
            case 'p': out += clean(player1, false); break;
            case 't': out += clean(team1, false); break;
            case 'e': out += clean(all.size() == 2 ? player2 : team2, false); break;
            case 'k': out += roster(team1); break;
            case 'l': out += roster(team2); break;
            case 'O': out += std::to_string(teamplay ? members(team1) : 1); break;
            case 'E': out += std::to_string(teamplay ? members(team2) : static_cast<int>(all.size()) - 1); break;
            case 'C': out += std::to_string(all.size()); break;
            case 'a': out += counts; break;
            case 'b': out += names; break;
            case 'v': out += cvar("match_name_versus"); break;
            case 'T': out += std::to_string(number("timelimit")); break;
            case 'F': out += std::to_string(number("fraglimit")); break;
            case 'N': out += std::to_string(teamplay); break;
            case 'D': out += std::to_string(number("deathmatch")); break;
            case 'M': out += map; break;
            case 'G': out += p.gamedir; break;
            case 'd': out += stamp("%d"); break;
            case 'm': out += stamp("%m"); break;
            case 'y': out += stamp("%y"); break;
            case 'Y': out += stamp("%Y"); break;
            case 'H': out += stamp("%H"); break;
            case 'Q': out += stamp("%M"); break;
            case 'S': out += stamp("%S"); break;
            default: out += '%'; out += c;
        }
    }
    m.name = safeRelative(out);
    if (m.name.empty()) m.name = "match";
    if (m.type == "multiteam") m.type = "tdm";
    return m;
}

}  // namespace qw
