// An account of QWLeague inside the client: signing in, the queue, the match found (accept, maps, server). One thread of its own
// asks the site; the game only reads what is known and leaves orders. See docs/modulos/liga.md.
#pragma once
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "client/league.h"
#include "net/https.h"

namespace qw {

struct LeagueMap { std::string name; int picks = 0, bans = 0, mine = 0; bool operator==(const LeagueMap&) const = default; };  // mine: 1 picked, -1 banned
struct LeagueSeat { std::string name, rating; int team = 0; bool ready = false, me = false; bool operator==(const LeagueSeat&) const = default; };
struct LeagueMatch {
    enum Stage { None, Ready, Maps, Server, On, Over, Off } stage = None;  // the site's ready_check, banning, spawning, active, finished, aborted
    int id = 0, myTeam = 0, picks = 0, bans = 0;  // picks, bans: how many each player has
    std::string mode, why;                        // why: how it ended, in the site's words
    bool quick = false, arranged = false;         // arranged: a custom game or a tournament's, whose lobby is on the site
    std::vector<LeagueSeat> seats;
    std::vector<LeagueMap> pool;
    std::vector<std::string> maps;                // what is played
    double until = 0;                             // of this stage, by leagueClock(); 0: not said
    LeagueJoin join;                              // server and token; empty until the server is up
    bool seenEarly = false;                       // found here, before it began: it is entered by itself
};
struct LeagueMe { std::string name, home; int cap = 0, rating = 0; bool chosen = false; };  // home: eu, na, sa, oce; not `chosen`: the site's guess
struct LeagueState {
    bool signedIn = false, known = false;  // known: the site answered for this session
    LeagueMe me;
    enum Phase { Idle, Searching, Found } phase = Idle;
    std::vector<std::string> modes;        // searched
    bool quick = false;
    double since = 0;                      // of the search, by leagueClock()
    LeagueMatch match;
    std::string busy, note;                // busy: "signin", "pings", "join"... on its way; note: what went wrong
    bool away = false;                     // the site does not answer
};

bool leagueQuick(const std::string& mode);  // one that quick play has
double leagueClock();  // seconds, never back
std::optional<LeagueMe> parseLeagueMe(const std::string& json);
// An answer of /api/session/N into `m`; what only some answers have stays as it was. False: not one.
bool parseLeagueMatch(const std::string& json, LeagueMatch& m, double now);
// GET /api/pings/targets, and what POST /api/pings takes. ms < 0: no answer.
struct LeaguePing { std::string host, region; int proxy = 0, replies = 0; double ms = -1; };
std::vector<LeaguePing> parsePingTargets(const std::string& json);
std::string pingsBody(const std::vector<LeaguePing>& pings);
std::string leagueFault(int status, const std::string& body);  // what to tell the player

class LeagueAccount {
public:
    using Measure = std::function<void(std::vector<LeaguePing>&, const std::function<bool()>& stop)>;
    // site: its address, for the browser; file: where the session is kept between runs ("" nowhere). Nothing is asked before
    // the first order or start().
    LeagueAccount(std::string site, std::function<Web(std::function<bool()> stop)> web, std::string file, Measure measure);
    ~LeagueAccount();  // leaves the queue: nobody waits for a player who is gone
    LeagueAccount(const LeagueAccount&) = delete;
    LeagueAccount& operator=(const LeagueAccount&) = delete;

    void start();                                            // once: takes the session of an earlier run
    void watch(bool seen);                                   // the page is open: a search begun on the site shows too
    void signIn(const std::string& who, std::string& password);  // takes the password away from the caller
    void signInBy(const std::string& provider);              // google or discord, in the browser: takeUrl() says where
    std::string takeUrl();
    void cancel();                                           // the browser is not waited for any longer
    void signOut();
    void home(const std::string& continent, int cap);
    void search(const std::vector<std::string>& modes, bool quick);
    void leave();
    void ready();
    void decline();
    void vote(const std::string& map, bool pick);
    LeagueState state() const;
    unsigned changes() const;  // another number when state() is another

    struct Shared;
private:
    void order(std::string what, std::string body = "", int about = 0);
    std::shared_ptr<Shared> s_;
    std::function<Web(std::function<bool()>)> web_;
    bool started_ = false;
};

void measurePings(std::vector<LeaguePing>& targets, const std::function<bool()>& stop);  // as the site's page does: STUN over UDP
bool keepSecret(const std::string& file, const std::string& secret);  // only this user of the computer can read it; "" removes it
std::string keptSecret(const std::string& file);

}  // namespace qw
