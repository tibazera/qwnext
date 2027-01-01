// QWLeague (qwleague.com): what its public pages tell without an account, and the line its site gives to join a match.
// The account and its queue: league_account.h. See docs/modulos/liga.md.
#pragma once
#include <functional>
#include <future>
#include <optional>
#include <string>
#include <vector>

#include "client/hub.h"

namespace qw {

struct LeaguePlayer {
    std::string place, name, country, rating, record, rate;
    std::vector<std::string> form;  // "W" and "L", the newest last
    bool me = false;
    bool operator==(const LeaguePlayer&) const = default;
};
struct LeagueGame {
    std::string id, left, right, score, mode, maps, date;
    int won = 0;  // 1 left, 2 right
    bool demo = false;
    bool operator==(const LeagueGame&) const = default;
};
struct LeagueCup { std::string name, mode, state, teams; bool operator==(const LeagueCup&) const = default; };
struct LeagueQueue { std::string mode, title; int waiting = 0; bool operator==(const LeagueQueue&) const = default; };
struct LeagueNews {
    std::vector<LeaguePlayer> ladder;
    std::vector<LeagueGame> games;
    std::vector<LeagueCup> cups;
    std::vector<LeagueQueue> queues;
    std::string season;
    bool open = false;  // its matchmaking
};
// Each answer of the site on its own; what is not as expected is left out, never fatal.
std::vector<LeaguePlayer> parseLadder(const std::string& json);
std::vector<LeagueGame> parseLeagueGames(const std::string& json);
std::vector<LeagueCup> parseCups(const std::string& json);
bool parseQueues(const std::string& json, LeagueNews& to);
std::string parseSeason(const std::string& json);
bool leagueMode(const std::string& mode);      // one that has a ladder
bool leagueRegion(const std::string& region);  // eu, na, sa, oce
HubDemo leagueDemo(const LeagueGame& g);       // the file name is ours: safe to write

// "setinfo qwleague_token T; spectator 0; cl_proxyaddr P; connect S", as the site copies it. Anything else in the line: none.
struct LeagueJoin { std::string token, proxy, server; bool spectator = false, byLine = false; };
std::optional<LeagueJoin> parseLeagueJoin(const std::string& line);
// "https://qwleague.com/PAGE" for one of the pages the menu may open, "" for any other.
std::string leaguePage(const std::string& page);

class League {
public:
    explicit League(Hub::Run run) : run_(std::move(run)) {}
    void refresh(const std::string& mode, const std::string& region, const std::string& folder);  // the same again: once a minute
    bool poll();  // every frame: true when something came, or failed
    bool busy() const { return coming_.valid(); }
    bool failed() const { return failed_; }
    const LeagueNews& news() const { return news_; }
private:
    Hub::Run run_;
    std::future<std::optional<LeagueNews>> coming_;
    LeagueNews news_;
    std::string asked_;
    double when_ = -1e9;
    bool failed_ = false;
};

}  // namespace qw
