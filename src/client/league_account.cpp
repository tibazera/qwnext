#include "client/league_account.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <ctime>
#include <deque>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <random>
#include <thread>

#include "client/json.h"
#include "demo/qwd.h"
#include "net/signin.h"
#include "net/udp.h"

#ifdef _WIN32
#include <windows.h>
#include <dpapi.h>
#undef min
#undef max
#else
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#endif

namespace qw {
namespace fs = std::filesystem;
namespace {
constexpr double kSearching = 3, kIdle = 8, kForming = 1, kPlaying = 3, kAgain = 15, kPingsGood = 3600, kBrowser = 300;
constexpr int kProbes = 8;    // of each server; the first is not counted
constexpr size_t kLeast = 4;  // fewer answers: not reachable
constexpr size_t kPings = 32;
constexpr int kCapLeast = 10, kCapMost = 250, kCapUsual = 38;

bool made(const std::string& s, const char* also, size_t most) {
    return !s.empty() && s.size() <= most && std::all_of(s.begin(), s.end(), [&](unsigned char c) { return c && c < 128 && (std::isalnum(c) || std::strchr(also, c)); });
}
std::string brief(const std::string& s, size_t most) {  // never in the middle of a character
    if (s.size() <= most) return s;
    while (most && (static_cast<unsigned char>(s[most]) & 0xC0) == 0x80) --most;
    return s.substr(0, most);
}
std::string hostPort(const std::string& host, int port) { return made(host, ".-", 100) && host[0] != '-' && port > 0 && port < 65536 ? host + ":" + std::to_string(port) : ""; }
double when(const Json& j, const char* key, double now) {  // a time of the site on our clock, by the hour it says it is there
    const double v = j[key].number, there = j["now"].number > 0 ? j["now"].number : static_cast<double>(std::time(nullptr));
    return j[key].kind == Json::Number && v > 0 ? now + (v - there) : 0;
}
std::string browserFault(const std::string& code) {  // the site's words for a sign-in that did not go through
    if (code == "access_denied") return "The sign-in was cancelled.";
    if (code == "banned") return "This account has been suspended.";
    if (code == "timeout") return "The browser took too long. Try again.";
    return "The sign-in did not go through. Try again.";
}
}  // namespace

double leagueClock() { return std::chrono::duration<double>(std::chrono::steady_clock::now().time_since_epoch()).count(); }

std::optional<LeagueMe> parseLeagueMe(const std::string& json) {
    const auto j = readJson(json);
    if (!j || (*j)["username"].str().empty()) return std::nullopt;
    LeagueMe me{brief((*j)["username"].text, 32), (*j)["pref_continent"].str(), (*j)["ping_cap_ms"].num(), (*j)["elo"].num()};
    me.chosen = leagueRegion(me.home);
    if (!me.chosen) me.home = (*j)["suggested_continent"].str();
    if (!leagueRegion(me.home)) me.home.clear();
    if (me.cap < kCapLeast || me.cap > kCapMost) me.cap = kCapUsual;
    return me;
}

bool parseLeagueMatch(const std::string& json, LeagueMatch& m, double now) {
    const auto all = readJson(json);
    if (!all || (*all)["id"].num() <= 0 || (*all)["status"].kind != Json::Text) return false;
    const Json& j = *all;
    static const std::pair<const char*, LeagueMatch::Stage> stages[] = {{"ready_check", LeagueMatch::Ready}, {"banning", LeagueMatch::Maps}, {"spawning", LeagueMatch::Server},
                                                                       {"active", LeagueMatch::On}, {"finished", LeagueMatch::Over}, {"aborted", LeagueMatch::Off}};
    LeagueMatch::Stage stage = LeagueMatch::None;
    for (const auto& [name, s] : stages) if (j["status"].text == name) stage = s;
    if (m.id != j["id"].num()) m = {}, m.id = j["id"].num();
    m.stage = stage;
    if (stage == LeagueMatch::Ready || stage == LeagueMatch::Maps) m.seenEarly = true;
    m.mode = brief(j["mode"].str(), 8);
    m.quick = j["quick_play"].yes();
    if (j["my_lobby_state"].kind == Json::Text) m.arranged = (j["tournament_fixture_id"].num() > 0 || j["prac_id"].num() > 0) && j["my_lobby_state"].text != "joined";
    if (const int t = j["my_team"].num(); t == 1 || t == 2) m.myTeam = t;
    m.picks = std::clamp(j["picks_per_player"].num(), 0, 20), m.bans = std::clamp(j["bans_per_player"].num(), 0, 20);
    m.until = when(j, stage == LeagueMatch::Ready ? "ready_deadline" : stage == LeagueMatch::Maps ? "vote_deadline" : stage == LeagueMatch::On ? "connect_deadline" : "", now);

    const int myId = j["my_user_id"].num();
    std::string mine;  // only some answers say who we are
    for (const LeagueSeat& s : m.seats) if (s.me) mine = s.name;
    m.seats.clear();
    for (const Json& p : j["players"].items) {
        if (m.seats.size() == 16) break;
        LeagueSeat s{brief(p["username"].str(), 32), p["ranked"].yes() && p["elo"].num() > 0 ? std::to_string(p["elo"].num()) : "", p["team"].num(), p["ready"].yes(), false};
        s.me = myId > 0 ? p["user_id"].num() == myId : !mine.empty() && s.name == mine;
        m.seats.push_back(std::move(s));
    }
    std::stable_sort(m.seats.begin(), m.seats.end(), [](const LeagueSeat& a, const LeagueSeat& b) { return a.team < b.team; });

    const std::vector<LeagueMap> before = std::move(m.pool);
    m.pool.clear();
    for (const Json& p : j["pool"].items) {
        if (!made(p.str(), "_-.", 32) || m.pool.size() == 24) continue;
        const Json& votes = j["vote_counts"][p.text.c_str()];
        LeagueMap map{p.text, std::max(0, votes["picks"].num()), std::max(0, votes["bans"].num()), 0};
        if (j["my_votes"].kind == Json::List) {
            for (const Json& v : j["my_votes"].items) if (v["map"].str() == map.name) map.mine = v["kind"].str() == "ban" ? -1 : 1;
        } else for (const LeagueMap& b : before) if (b.name == map.name) map.mine = b.mine;
        m.pool.push_back(std::move(map));
    }
    m.maps.clear();
    for (const Json& s : j["series_maps"].items) if (made(s["map"].str(), "_-.", 32) && m.maps.size() < 9) m.maps.push_back(s["map"].text);

    m.join.server = stage == LeagueMatch::On ? hostPort(j["server_host"].str(), j["server_port"].num()) : "";
    if (const Json& t = j["my_match_token"]; t.kind == Json::Text) m.join.token = made(t.text, "-_", 200) ? t.text : "";
    if (j["my_routes"].kind == Json::List) {
        m.join.proxy.clear();
        if (const std::string chosen = j["my_route"].str(); !chosen.empty())
            for (const Json& r : j["my_routes"].items) if (r["key"].str() == chosen) m.join.proxy = hostPort(r["host"].str(), r["port"].num());
    }
    m.join.byLine = true;  // the way in is the league's, not the player's own proxies
    const std::string title = j["my_end_title"].str(), body = j["my_end_body"].str();
    m.why = brief(title + (title.empty() || body.empty() ? "" : ". ") + body, 200);
    return true;
}

std::vector<LeaguePing> parsePingTargets(const std::string& json) {
    const auto all = readJson(json);
    std::vector<LeaguePing> out;
    if (!all) return out;
    for (const bool proxies : {false, true})
        for (const Json& t : (*all)[proxies ? "proxies" : "targets"].items) {
            LeaguePing p{hostPort(t["host"].str(), t["port"].num()), proxies ? "" : t["region"].str(), proxies ? t["proxy_id"].num() : 0, 0, -1};
            if (out.size() < kPings && !p.host.empty() && (proxies ? p.proxy > 0 : made(p.region, "_-", 32))) out.push_back(std::move(p));
        }
    return out;
}

std::string pingsBody(const std::vector<LeaguePing>& pings) {
    std::string lists[2];
    for (const LeaguePing& p : pings) {
        std::string& o = lists[p.proxy > 0];
        std::string ms = "null";
        if (p.ms >= 0) {
            const int tenths = static_cast<int>(p.ms * 10 + 0.5);  // no decimal comma, whatever the computer's language
            ms = std::to_string(tenths / 10) + "." + std::to_string(tenths % 10);
        }
        o += (o.empty() ? "{" : ",{") + (p.proxy > 0 ? "\"proxy_id\":" + std::to_string(p.proxy) : "\"region\":" + jsonText(p.region)) + ",\"median_ms\":" + ms +
             ",\"replies\":" + std::to_string(p.replies) + ",\"probes\":" + std::to_string(kProbes - 1) + "}";
    }
    return "{\"results\":[" + lists[0] + "],\"proxies\":[" + lists[1] + "]}";
}

std::string leagueFault(int status, const std::string& body) {
    if (status <= 0) return "QWLeague did not answer. Check your connection.";
    if (status == 426) return "QWLeague asks for a newer version. Update the client.";
    if (status < 500 || status == 503)
        if (const auto j = readJson(body); j && !(*j)["detail"].str().empty()) return brief((*j)["detail"].text, 160);
    if (status == 401) return "Your session has expired. Sign in again.";
    if (status == 429) return "Too many requests. Wait a moment and try again.";
    return status >= 500 ? "QWLeague has a problem right now. Try again in a moment." : "QWLeague refused it.";
}

void measurePings(std::vector<LeaguePing>& targets, const std::function<bool()>& stop) {
    try {
        UdpSocket sock;
        std::random_device random;
        uint8_t nonce[10];
        for (uint8_t& b : nonce) b = static_cast<uint8_t>(random());
        std::vector<std::optional<Addr>> to;
        for (const LeaguePing& t : targets) to.push_back(stop() ? std::nullopt : Addr::resolve(t.host));
        std::vector<std::vector<double>> times(targets.size());
        for (int round = 0; round < kProbes && !stop(); ++round) {
            std::vector<double> sent(targets.size(), 0);
            size_t waiting = 0;
            for (size_t i = 0; i < to.size(); ++i) {
                if (!to[i]) continue;
                uint8_t ask[20] = {0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42};  // a STUN Binding request (RFC 5389)
                std::memcpy(ask + 8, nonce, 10), ask[18] = static_cast<uint8_t>(round), ask[19] = static_cast<uint8_t>(i);
                sent[i] = leagueClock(), ++waiting;
                sock.send(*to[i], ask, sizeof ask);
            }
            std::vector<uint8_t> got;
            Addr from;
            for (const double end = leagueClock() + 1; waiting && !stop();) {
                const double left = end - leagueClock();
                if (left <= 0) break;
                if (!sock.recv(got, from, std::clamp(static_cast<int>(left * 1000), 1, 200))) continue;
                const double now = leagueClock();
                static const uint8_t kGood[] = {1, 1}, kCookie[] = {0x21, 0x12, 0xa4, 0x42};
                if (got.size() < 20 || std::memcmp(got.data(), kGood, 2) != 0 || std::memcmp(got.data() + 4, kCookie, 4) != 0 || std::memcmp(got.data() + 8, nonce, 10) != 0) continue;
                const size_t i = got[19];
                if (got[18] != round || i >= to.size() || !to[i] || !(from == *to[i]) || sent[i] <= 0) continue;
                if (round) times[i].push_back((now - sent[i]) * 1000);  // the first round only opens the way
                sent[i] = 0, --waiting;
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(50));
        }
        for (size_t i = 0; i < targets.size(); ++i) {
            std::vector<double>& t = times[i];
            targets[i].replies = static_cast<int>(t.size());
            if (t.size() < kLeast) continue;
            std::sort(t.begin(), t.end());
            targets[i].ms = t.size() % 2 ? t[t.size() / 2] : (t[t.size() / 2 - 1] + t[t.size() / 2]) / 2;
        }
    } catch (const std::exception&) {}  // no network: nobody answered
}

bool keepSecret(const std::string& file, const std::string& secret) {
    if (file.empty()) return false;
    std::error_code ec;
    const fs::path to = utf8Path(file);
    if (secret.empty()) { fs::remove(to, ec); return !fs::exists(to, ec); }
#ifdef _WIN32
    DATA_BLOB in{static_cast<DWORD>(secret.size()), reinterpret_cast<BYTE*>(const_cast<char*>(secret.data()))}, out{};
    if (!CryptProtectData(&in, L"QWNext", nullptr, nullptr, nullptr, CRYPTPROTECT_UI_FORBIDDEN, &out)) return false;
    std::ofstream f(to, std::ios::binary | std::ios::trunc);
    f.write(reinterpret_cast<const char*>(out.pbData), out.cbData);
    LocalFree(out.pbData);
    return static_cast<bool>(f.flush());
#else
    fs::remove(to, ec);  // made again, so that nobody else can have it open or read it
    const int f = open(to.c_str(), O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (f < 0) return false;
    const bool good = write(f, secret.data(), secret.size()) == static_cast<ssize_t>(secret.size());
    return close(f) == 0 && good;
#endif
}

std::string keptSecret(const std::string& file) {
    if (file.empty()) return "";
    std::ifstream f(utf8Path(file), std::ios::binary);
    std::string s(4096, '\0');
    f.read(s.data(), static_cast<std::streamsize>(s.size()));
    s.resize(static_cast<size_t>(std::max<std::streamsize>(0, f.gcount())));
#ifdef _WIN32
    DATA_BLOB in{static_cast<DWORD>(s.size()), reinterpret_cast<BYTE*>(s.data())}, out{};
    if (s.empty() || !CryptUnprotectData(&in, nullptr, nullptr, nullptr, nullptr, CRYPTPROTECT_UI_FORBIDDEN, &out)) return "";
    s.assign(reinterpret_cast<const char*>(out.pbData), out.cbData);
    SecureZeroMemory(out.pbData, out.cbData);
    LocalFree(out.pbData);
#endif
    return s;
}

// What the game's thread and the asking one share. st, orders, url, seen, ended: under `m`; the rest belongs to the asking thread.
struct LeagueAccount::Shared {
    struct Order { std::string what, body; int about = 0; };
    mutable std::mutex m;
    std::condition_variable wake;
    std::deque<Order> orders;
    LeagueState st;
    std::string url;  // for the game to open in the browser
    std::atomic<unsigned> changes{1};
    std::atomic<bool> leaving{false}, dead{false};  // the game closes; and did not wait any longer
    bool seen = false, ended = false;

    Web web;
    std::string site, file, session, csrf;
    Measure measure;
    double nextMe = 0, lastBeat = 0, lastMatch = 0, pinged = -1e9;  // 0: now
    std::string pingedFor;
    int refused = 0, over = 0;  // matches: declined, and ended; the queue may still speak of them for a while

    template <class F> void tell(F f) {
        { const std::lock_guard l(m); f(st); }
        ++changes;
    }
    LeagueState now() const { const std::lock_guard l(m); return st; }

    WebAnswer ask(const char* method, const std::string& path, std::string body = "") {
        WebAsk a{method, path, std::move(body), session, csrf};
        WebAnswer r = web(a);
        wipe(a.body), wipe(a.session), wipe(a.csrf);
        if (r.status == 200 && !r.session.empty() && !r.csrf.empty()) session = r.session, csrf = r.csrf, keepSecret(file, session + "\n" + csrf);
        tell([&](LeagueState& s) { s.away = r.status <= 0; });
        return r;
    }
    void forget(const std::string& note) {
        wipe(session), wipe(csrf);
        keepSecret(file, "");
        pinged = -1e9, refused = over = 0;
        tell([&](LeagueState& s) { const bool away = s.away; s = {}; s.note = note, s.away = away; });
    }
    void who() {  // the session: still good? whose?
        const WebAnswer r = ask("GET", "/api/me");
        nextMe = leagueClock() + kAgain;
        if (r.status == 401) return forget("Your session has expired. Sign in again.");
        const auto me = r.status == 200 ? parseLeagueMe(r.body) : std::nullopt;
        tell([&](LeagueState& s) { if (me) s.me = *me, s.known = true; else s.note = leagueFault(r.status == 200 ? 500 : r.status, r.body); });
    }
    bool fault(const WebAnswer& r) {  // false: it went well
        if (r.status == 200) return false;
        if (r.status == 401) who();
        else tell([&](LeagueState& s) { s.note = leagueFault(r.status, r.body); });
        return true;
    }
    void beat() {
        const WebAnswer r = ask("POST", "/api/queue/heartbeat", "{}");
        const double at = leagueClock();
        lastBeat = at;
        if (r.status == 401) return who();
        const auto j = r.status == 200 ? readJson(r.body) : std::nullopt;
        if (!j) return;
        const std::string status = (*j)["status"].str();
        const int id = (*j)["session_id"].num();
        const bool matched = status == "matched" && id > 0;
        tell([&](LeagueState& s) {
            if (matched && id != refused && id != over) {
                if (s.phase != LeagueState::Found || s.match.id != id) {
                    const bool searched = s.phase == LeagueState::Searching;
                    s.match = {}, s.match.id = id, s.match.seenEarly = searched, s.note.clear();
                    lastMatch = 0;
                }
                s.phase = LeagueState::Found;
            } else if (status == "waiting") {
                s.phase = LeagueState::Searching, s.since = when(*j, "joined_at", at);
                if (s.since <= 0) s.since = at;
                s.quick = (*j)["quick_play"].yes(), s.modes.clear();
                for (const Json& mode : (*j)["modes"].items) if (leagueMode(mode.str())) s.modes.push_back(mode.text);
            } else s.phase = LeagueState::Idle;
        });
        if (matched && id == over) ask("POST", "/api/queue/leave", "{}");  // as the site's Close: else its row keeps the match that is over
    }
    void take(const std::string& json) {  // the match, as it stands now
        LeagueMatch got = now().match;
        if (!parseLeagueMatch(json, got, leagueClock())) return;
        const bool ended = got.stage == LeagueMatch::Over || got.stage == LeagueMatch::Off;
        if (ended) over = got.id, lastBeat = 0;  // searching again, or not: the queue says
        tell([&](LeagueState& s) {
            if (ended || got.arranged) s.phase = LeagueState::Idle;
            if (ended) s.note = got.why;
            s.match = std::move(got);
        });
    }
    void match() {
        const WebAnswer r = ask("GET", "/api/session/" + std::to_string(now().match.id));
        lastMatch = leagueClock();
        if (r.status == 200) take(r.body);
        else if (r.status == 401) who();
        else if (r.status == 404) tell([](LeagueState& s) { s.phase = LeagueState::Idle, s.match = {}; });
    }
    bool given(std::initializer_list<const char*> what) const {  // an order that makes the one on its way useless
        const std::lock_guard l(m);
        return std::any_of(orders.begin(), orders.end(), [&](const Order& o) { return std::any_of(what.begin(), what.end(), [&](const char* w) { return o.what == w; }); });
    }
    bool pings() {  // the league pairs by them: without pings of the last hour nobody is ever found
        const std::string home = now().me.home;
        const auto wrong = [&](const std::string& why) { tell([&](LeagueState& s) { s.note = why; }); return false; };
        if (home.empty()) return wrong("Choose where you play from first.");
        if (pingedFor == home && leagueClock() - pinged < kPingsGood) {
            const auto j = readJson(ask("GET", "/api/pings/fresh?continent=" + home).body);
            if (!j || (*j)["fresh"].kind != Json::Bool || (*j)["fresh"].yes()) return true;
        }
        const WebAnswer r = ask("GET", "/api/pings/targets?continent=" + home);
        if (fault(r)) return false;
        std::vector<LeaguePing> list = parsePingTargets(r.body);
        if (std::none_of(list.begin(), list.end(), [](const LeaguePing& p) { return !p.proxy; })) return wrong("No server of the league is up where you play from.");
        tell([](LeagueState& s) { s.busy = "pings"; });
        const auto stop = [this] { return leaving || given({"leave", "signout"}); };
        measure(list, stop);
        if (stop()) return false;
        if (std::none_of(list.begin(), list.end(), [](const LeaguePing& p) { return !p.proxy && p.replies > 0; })) return wrong("No server of the league answered your ping.");
        if (fault(ask("POST", "/api/pings", pingsBody(list)))) return false;
        pinged = leagueClock(), pingedFor = home;
        return true;
    }
    void enter(const WebAnswer& r, const std::string& wrong) {  // the answer to a sign-in
        const auto me = r.status == 200 && !session.empty() ? parseLeagueMe(r.body) : std::nullopt;
        if (!me) {
            const auto j = r.status == 401 ? readJson(r.body) : std::nullopt;
            return forget(r.status == 401 && (!j || (*j)["detail"].str().empty()) ? wrong : leagueFault(r.status == 200 ? 500 : r.status, r.body));
        }
        tell([&](LeagueState& s) { const std::string busy = s.busy; s = {}; s.signedIn = s.known = true, s.me = *me, s.busy = busy; });
        lastBeat = 0;
    }
    void browser(const std::string& provider) {  // Google or Discord: they only take a password in the browser
        SignInDoor door;
        const std::string state = randomText();
        std::string verifier = randomText();
        if (!door.port() || state.empty() || verifier.empty()) return tell([](LeagueState& s) { s.note = "The sign-in could not start on this computer."; });
        {
            const std::lock_guard l(m);
            url = site + "/api/auth/" + provider + "/login?client=" + std::to_string(door.port()) + "&state=" + state + "&challenge=" + challengeOf(verifier);
            st.busy = "browser";
        }
        ++changes;
        SignInDoor::Result r = door.wait(state, [this] { return leaving || given({"cancel", "signin", "browser"}); }, kBrowser);
        if (r.code.empty()) return tell([&](LeagueState& s) { if (!r.error.empty()) s.note = browserFault(r.error); });
        tell([](LeagueState& s) { s.busy = "signin"; });
        std::string body = "{\"code\":" + jsonText(r.code) + ",\"verifier\":" + jsonText(verifier) + "}";
        wipe(r.code), wipe(verifier);
        enter(ask("POST", "/api/auth/client/exchange", std::move(body)), browserFault("token_exchange"));
    }
    void run(Order& o) {
        if (o.what == "cancel") return;
        if (o.what == "signin") return enter(ask("POST", "/api/login", std::move(o.body)), "Wrong name or password.");
        if (o.what == "browser") return browser(o.body);
        if (session.empty()) return;
        if (o.what == "signout") {
            if (now().phase == LeagueState::Searching) ask("POST", "/api/queue/leave", "{}");
            ask("POST", "/api/logout", "{}");
            forget("");
        } else if (o.what == "home") {
            const WebAnswer r = ask("POST", "/api/me/matchmaking", o.body);
            if (const auto me = r.status == 200 ? parseLeagueMe(r.body) : std::nullopt) tell([&](LeagueState& s) { s.me = *me; });
            else { fault(r); nextMe = 0; tell([](LeagueState& s) { s.known = false; }); }  // what the site has is what counts
        } else if (o.what == "join") {
            const LeagueMe me = now().me;
            if (!me.home.empty() && !me.chosen && fault(ask("POST", "/api/me/matchmaking", homeBody(me.home, me.cap)))) return;  // the site's guess, seen on the page: now it is the choice
            if (!pings() || leaving || given({"leave", "signout"})) return;
            fault(ask("POST", "/api/queue/join", o.body));
            lastBeat = 0;
        } else if (o.what == "leave") {
            fault(ask("POST", "/api/queue/leave", "{}"));
            lastBeat = 0;
        } else {  // about the match: ready, decline, vote
            const std::string path = "/api/session/" + std::to_string(o.about) + "/" + o.what, body = o.body.empty() ? "{}" : o.body;
            WebAnswer r = ask("POST", path, body);
            for (int again = 0; again < 2 && o.what == "ready" && (r.status <= 0 || r.status >= 500) && !leaving; ++again) {  // lost on the way: a match is at stake
                std::this_thread::sleep_for(std::chrono::milliseconds(750));
                r = ask("POST", path, body);
            }
            const bool good = !fault(r);
            if (good && o.what == "decline") refused = o.about, tell([](LeagueState& s) { s.phase = LeagueState::Idle, s.match = {}; });
            else if (good) take(r.body);
            lastBeat = lastMatch = 0;
        }
    }
    static std::string homeBody(const std::string& continent, int cap) {
        return "{\"continent\":" + jsonText(continent) + ",\"ping_cap_ms\":" + std::to_string(std::clamp(cap, kCapLeast, kCapMost)) + "}";
    }
    void work() {
        if (std::string kept = keptSecret(file); kept.find('\n') != std::string::npos) {
            session = kept.substr(0, kept.find('\n')), csrf = kept.substr(kept.find('\n') + 1);
            wipe(kept);
            tell([](LeagueState& s) { s.signedIn = true; });
        }
        std::unique_lock l(m);
        while (!leaving) {
            if (!orders.empty()) {
                Order o = std::move(orders.front());
                orders.pop_front();
                l.unlock();
                run(o);
                wipe(o.body);
                l.lock();
                if (orders.empty()) st.busy.clear(), ++changes;
                continue;
            }
            const double at = leagueClock();
            double next = at + 3600;
            void (Shared::*what)() = nullptr;
            const auto due = [&](double t, void (Shared::*f)()) { if (t < next) next = t, what = f; };
            if (!session.empty() && !st.known) due(nextMe, &Shared::who);
            else if (!session.empty()) {
                const bool draw = st.match.stage == LeagueMatch::Maps && st.match.until > 0 && std::abs(at - st.match.until) < 5;
                if (st.phase == LeagueState::Found) due(lastMatch + (st.match.stage == LeagueMatch::On ? kPlaying : draw ? kForming / 2 : kForming), &Shared::match);
                if (st.phase != LeagueState::Idle) due(lastBeat + kSearching, &Shared::beat);
                else if (seen || lastBeat == 0) due(lastBeat + kIdle, &Shared::beat);
            }
            if (next > at) { wake.wait_for(l, std::chrono::duration<double>(next - at)); continue; }
            l.unlock();
            (this->*what)();
            l.lock();
        }
        const bool searching = st.phase == LeagueState::Searching;
        l.unlock();
        if (searching && !session.empty()) ask("POST", "/api/queue/leave", "{}");
        l.lock();
        ended = true;
        wake.notify_all();
    }
};

LeagueAccount::LeagueAccount(std::string site, std::function<Web(std::function<bool()>)> web, std::string file, Measure measure) : s_(std::make_shared<Shared>()), web_(std::move(web)) {
    s_->site = std::move(site), s_->file = std::move(file), s_->measure = std::move(measure);
}

void LeagueAccount::start() {
    if (std::exchange(started_, true)) return;
    Shared* const p = s_.get();
    s_->web = web_([p] { return p->dead.load(); });
    std::thread([s = s_] { s->work(); }).detach();  // detached: a question without an answer must not hold the game's end
}

LeagueAccount::~LeagueAccount() {
    if (!started_) return;
    std::unique_lock l(s_->m);
    s_->leaving = true;
    s_->wake.notify_all();
    if (s_->st.phase == LeagueState::Searching) s_->wake.wait_for(l, std::chrono::milliseconds(1500), [&] { return s_->ended; });
    s_->dead = true;
}

void LeagueAccount::order(std::string what, std::string body, int about) {
    start();
    {
        const std::lock_guard l(s_->m);
        if (s_->orders.size() >= 16) { wipe(body); return; }
        s_->st.busy = what, s_->st.note.clear();
        s_->orders.push_back({std::move(what), std::move(body), about});
    }
    ++s_->changes;
    s_->wake.notify_all();
}

void LeagueAccount::watch(bool seen) {
    if (!started_) return;
    const std::lock_guard l(s_->m);
    if (std::exchange(s_->seen, seen) != seen && seen) s_->wake.notify_all();
}
void LeagueAccount::signIn(const std::string& who, std::string& password) {
    std::string text = jsonText(password), body;
    body.reserve(who.size() * 2 + text.size() + 64);  // never moved: no copy of the password left behind
    body += "{\"identifier\":" + jsonText(who) + ",\"password\":";
    body += text, body += '}';
    wipe(text), wipe(password);
    order("signin", std::move(body));
}
void LeagueAccount::signInBy(const std::string& provider) { if (provider == "google" || provider == "discord") order("browser", provider); }
void LeagueAccount::cancel() { order("cancel"); }
std::string LeagueAccount::takeUrl() { const std::lock_guard l(s_->m); return std::exchange(s_->url, {}); }
void LeagueAccount::signOut() { order("signout"); }
void LeagueAccount::home(const std::string& continent, int cap) { if (leagueRegion(continent)) order("home", Shared::homeBody(continent, cap)); }
void LeagueAccount::search(const std::vector<std::string>& modes, bool quick) {
    std::string list;
    for (const std::string& m : modes) if (leagueMode(m) && (!quick || leagueQuick(m))) list += (list.empty() ? "" : ",") + jsonText(m);
    if (!list.empty()) order("join", "{\"modes\":[" + list + "],\"quick_play\":" + (quick ? "true" : "false") + "}");
}
void LeagueAccount::leave() { order("leave"); }
void LeagueAccount::ready() { if (const LeagueState s = state(); s.match.stage == LeagueMatch::Ready) order("ready", "", s.match.id); }
void LeagueAccount::decline() { if (const LeagueState s = state(); s.match.stage == LeagueMatch::Ready) order("decline", "", s.match.id); }
void LeagueAccount::vote(const std::string& map, bool pick) {
    const LeagueState s = state();
    if (s.match.stage == LeagueMatch::Maps && std::any_of(s.match.pool.begin(), s.match.pool.end(), [&](const LeagueMap& m) { return m.name == map; }))
        order("vote", "{\"map\":" + jsonText(map) + ",\"kind\":\"" + (pick ? "pick" : "ban") + "\"}", s.match.id);
}
LeagueState LeagueAccount::state() const { return s_->now(); }
unsigned LeagueAccount::changes() const { return s_->changes; }
bool leagueQuick(const std::string& mode) { return mode == "1on1" || mode == "2on2" || mode == "4on4"; }

}  // namespace qw
