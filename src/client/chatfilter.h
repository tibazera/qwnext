// What to do with a line of the server before it is shown: leave out the chat of ignored players (ignore, ignore_team,
// ignore_opponents, ignore_spec, ignore_flood) and find the aliases that msg_trigger ties to it. No UI, no network.
#pragma once
#include <algorithm>
#include <deque>
#include <functional>
#include <set>
#include <string>
#include <utility>
#include <vector>

namespace qw {

// cl_floodprot: at most `most` messages in `span` seconds, so that the server does not silence the player.
class FloodGuard {
public:
    double wait(double now, int most, double span) const {  // seconds until the next one may go; 0: now
        if (most <= 0 || span <= 0 || sent_.size() < static_cast<size_t>(most)) return 0;
        return std::max(0.0, sent_[sent_.size() - static_cast<size_t>(most)] + span * 1.02 - now);
    }
    void sent(double now) {
        sent_.push_back(now);
        if (sent_.size() > 32) sent_.pop_front();
    }

private:
    std::deque<double> sent_;
};

// cl_sayfilter_coloredtext: a message without its colours ("&cf00", "&r" and the "{ }" of white letters).
inline std::string withoutColors(const std::string& s) {
    std::string out;
    for (size_t i = 0; i < s.size(); i++) {
        if (s[i] == '{' || s[i] == '}') continue;
        if (s[i] == '&' && i + 4 < s.size() && s[i + 1] == 'c' && s.find_first_not_of("0123456789abcdefABCDEF", i + 2) >= i + 5) { i += 4; continue; }
        if (s[i] == '&' && i + 1 < s.size() && s[i + 1] == 'r') { i++; continue; }
        out += s[i];
    }
    return out;
}

// cl_sayfilter_sendboth: the message with one of ezQuake's marks at its end, "#c" with colours and "#u" without.
inline std::string withMark(const std::string& s, char mark) {
    const size_t at = s.rfind('#');
    return s + (at != std::string::npos && at && s[at - 1] == ' ' && at + 1 < s.size() && s.find(' ', at) == std::string::npos ? "" : " #") + mark;
}

struct ServerPrint {
    int level = 2;  // 0 pickups, 1 deaths, 2 important, 3 chat
    std::string text;
};

// "#0:qtv_say:#12:bob: hi", how a QTV passes on the chat of who watches: "[QTV] bob: hi", or "[QTV to the game] bob: hi".
// Anything else comes back as it was.
std::string qtvChat(const std::string& text);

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
