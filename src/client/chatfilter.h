// What to do with a line of the server before it is shown: leave out the chat of ignored players (ignore, ignore_team,
// ignore_opponents, ignore_spec, ignore_flood) and find the aliases that msg_trigger ties to it. No UI, no network.
#pragma once
#include <deque>
#include <functional>
#include <set>
#include <string>
#include <utility>
#include <vector>

namespace qw {

struct ServerPrint {
    int level = 2;  // 0 pickups, 1 deaths, 2 important, 3 chat
    std::string text;
};

struct ChatLine {
    enum Kind { kNone, kAll, kTeam, kSpec } kind = kNone;
    int slot = -1;
    std::string text;
};
// "name: text", "(name): text" and "[SPEC] name: text". Of two names that fit, the longer one.
ChatLine readChat(const std::string& plain, const std::vector<std::string>& names);
// The s_* setting that rings for a chat line ("s_mm1", "s_mm2", "s_spec", "s_otherchat"; "" for silence), as CL_ParsePrint
// does it. custom is s_chat_custom: 0 never, 1 always, 2 team messages only.
const char* chatSound(ChatLine::Kind kind, bool fromSpectator, int custom);

struct ChatFilter {
    std::set<std::string> players, teams;  // ignored, by name
    std::deque<std::pair<double, std::string>> recent;  // for ignore_flood

    // me: our slot, -1 for a spectator or a demo.
    bool hides(const std::string& plain, const std::vector<std::string>& names, const std::vector<std::string>& teamOf, int me, bool teamGame,
               double now, const std::function<double(const char*)>& var);
};

struct MsgTrigger {
    std::string alias, text;
    int level = 2;
};
// The aliases to run for a line, in the order they were made. Chat that asks for an f_ reply never triggers: it could fake one.
std::vector<std::string> triggered(const std::vector<MsgTrigger>& triggers, const ServerPrint& p);

}  // namespace qw
