#include "client/chatfilter.h"

#include <algorithm>

namespace qw {

const char* chatSound(ChatLine::Kind kind, bool fromSpectator, int custom) {
    if (!custom || (custom == 2 && kind != ChatLine::kTeam)) return "";
    if (kind == ChatLine::kNone) return "s_otherchat";
    if (fromSpectator || kind == ChatLine::kSpec) return "s_spec";
    return kind == ChatLine::kTeam ? "s_mm2" : "s_mm1";
}

std::string qtvChat(const std::string& text) {
    size_t at = 0, who = std::string::npos;
    bool game = false;
    while (at < text.size() && text[at] == '#') {
        const size_t id = text.find_first_not_of("0123456789", at + 1);
        if (id == at + 1 || id == std::string::npos || text[id] != ':') break;
        const size_t end = text.find(':', id + 1);
        if (end == std::string::npos) break;
        const std::string name = text.substr(id + 1, end - id - 1);
        if (name.starts_with("qtv_say")) game = name.ends_with("_game");
        else who = id + 1;
        at = end + 1;
        if (who != std::string::npos && text.compare(at, 2, " #") != 0) break;  // the name; more of them when proxies are chained
        at += at < text.size() && text[at] == ' ';
    }
    return who == std::string::npos ? text : (game ? "[QTV to the game] " : "[QTV] ") + text.substr(who);
}

ChatLine readChat(const std::string& plain, const std::vector<std::string>& names) {
    ChatLine best;
    size_t length = 0;
    for (size_t i = 0; i < names.size(); ++i) {
        if (names[i].empty() || names[i].size() <= length) continue;
        for (const auto& [kind, head] : {std::pair{ChatLine::kAll, names[i] + ": "}, std::pair{ChatLine::kTeam, "(" + names[i] + "): "}, std::pair{ChatLine::kSpec, "[SPEC] " + names[i] + ": "}})
            if (plain.rfind(head, 0) == 0) {
                best = {kind, static_cast<int>(i), plain.substr(head.size())};
                length = names[i].size();
            }
    }
    return best;
}

bool ChatFilter::hides(const std::string& plain, const std::vector<std::string>& names, const std::vector<std::string>& teamOf, int me, bool teamGame,
                       double now, const std::function<double(const char*)>& var) {
    const ChatLine c = readChat(plain, names);
    if (c.kind == ChatLine::kNone && var("ignore_qizmo_spec") != 0 && plain.starts_with("[") && plain.find("]: ") != std::string::npos) return true;  // who watches through a proxy
    if (c.kind == ChatLine::kNone || c.slot == me) return false;
    if (const int quiet = static_cast<int>(var("msg_filter")); quiet & (c.kind == ChatLine::kTeam ? 2 : 1)) return true;
    const auto slot = static_cast<size_t>(c.slot);
    const std::string team = slot < teamOf.size() ? teamOf[slot] : "";
    if (c.kind != ChatLine::kTeam || var("ignore_mode") != 0) {  // the team is heard unless ignore_mode says otherwise
        const int spec = static_cast<int>(var("ignore_spec"));
        if (c.kind == ChatLine::kSpec && (spec == 2 || (spec == 1 && me >= 0))) return true;
        if (players.contains(names[slot]) || (!team.empty() && teams.contains(team))) return true;
        const bool mate = teamGame && me >= 0 && static_cast<size_t>(me) < teamOf.size() && team == teamOf[static_cast<size_t>(me)];
        if (var("ignore_opponents") != 0 && me >= 0 && c.kind == ChatLine::kAll && !mate) return true;
    }
    const int flood = static_cast<int>(var("ignore_flood"));
    if (flood == 2 || (flood == 1 && c.kind != ChatLine::kTeam)) {  // the same line again within ignore_flood_duration seconds
        const double keep = var("ignore_flood_duration");
        std::erase_if(recent, [&](const auto& r) { return now < r.first || now - r.first >= keep; });
        if (std::any_of(recent.begin(), recent.end(), [&](const auto& r) { return r.second == plain; })) return true;
        recent.push_back({now, plain});
        if (recent.size() > 32) recent.pop_front();
    }
    return false;
}

std::vector<std::string> triggered(const std::vector<MsgTrigger>& triggers, const ServerPrint& p) {
    std::vector<std::string> out;
    if (p.level == 3)
        for (const char* f : {"f_version", "f_skins", "f_fakeshaft", "f_server", "f_scripts", "f_cmdline", "f_system", "f_speed", "f_modified"})
            if (p.text.find(f) != std::string::npos) return out;
    for (const MsgTrigger& t : triggers)
        if (t.level == p.level && !t.text.empty() && p.text.find(t.text) != std::string::npos) out.push_back(t.alias);
    return out;
}

}  // namespace qw
