// The match being played, as ezQuake's match tools see it: what kind it is and the name its files get
// (match_format_*). Pure: the client gives the players and the server's info. See docs/modulos/client.md.
#pragma once
#include <ctime>
#include <functional>
#include <map>
#include <string>

#include "proto/svc.h"

namespace qw {

struct MatchName {
    std::string type;  // "duel", "4on4", "ffa"... as ezQuake's $matchtype
    std::string name;  // may hold folders ("4on4/..."); safe to join to a base folder
};

// cvar: the value of match_format_TYPE and match_name_*. me: our slot; map without folder and extension.
MatchName matchName(const SvcParser& p, const std::string& map, const std::tm& when, const std::function<std::string(const std::string&)>& cvar);

// A relative path made safe: no drive, no "..", no characters Windows refuses. Empty when nothing is left.
std::string safeRelative(const std::string& path);

}  // namespace qw
