#include "client/league.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <ctime>
#include <filesystem>
#include <fstream>
#include <sstream>

#include "proto/qwchar.h"
#include "client/updater.h"
#include "demo/qwd.h"

namespace qw {
namespace fs = std::filesystem;
namespace {
constexpr uintmax_t kMost = 2u << 20;
const char* const kSite = "https://qwleague.com/";

struct Json {
    enum Kind { Null, Bool, Number, Text, List, Object } kind = Null;
    double number = 0;
    std::string text;  // UTF-8
    std::vector<Json> items;
    std::vector<std::string> keys;  // of an object, one for each item

    const Json& operator[](const char* key) const {
        static const Json none;
        for (size_t i = 0; i < keys.size(); ++i) if (keys[i] == key) return items[i];
        return none;
    }
    std::string str() const { return kind == Text ? text : ""; }
    int num() const { return kind == Number && std::abs(number) < 1e9 ? static_cast<int>(std::lround(number)) : 0; }
    bool yes() const { return kind == Bool && number != 0; }
};

class Reader {
public:
    explicit Reader(const std::string& s) : s_(s) {}
    std::optional<Json> whole() {
        Json j;
        if (!value(j, 0)) return std::nullopt;
        space();
        return at_ == s_.size() ? std::optional<Json>(std::move(j)) : std::nullopt;
    }
private:
    void space() { while (at_ < s_.size() && (s_[at_] == ' ' || s_[at_] == '\n' || s_[at_] == '\r' || s_[at_] == '\t')) ++at_; }
    bool take(char c) { space(); return at_ < s_.size() && s_[at_] == c ? ++at_, true : false; }
    bool word(const char* w) { const std::string_view v(w); return s_.compare(at_, v.size(), v) == 0 ? at_ += v.size(), true : false; }
    bool unit(unsigned& out) {  // the four digits of a \u
        if (at_ + 4 > s_.size()) return false;
        out = 0;
        for (int i = 0; i < 4; ++i) {
            const char c = s_[at_++];
            const int d = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1;
            if (d < 0) return false;
            out = out * 16 + static_cast<unsigned>(d);
        }
        return true;
    }
    static void put(std::string& o, unsigned c) {
        if (c < 0x80) o += static_cast<char>(c);
        else if (c < 0x800) o += static_cast<char>(0xC0 | c >> 6), o += static_cast<char>(0x80 | (c & 63));
        else if (c < 0x10000) o += static_cast<char>(0xE0 | c >> 12), o += static_cast<char>(0x80 | (c >> 6 & 63)), o += static_cast<char>(0x80 | (c & 63));
        else o += static_cast<char>(0xF0 | c >> 18), o += static_cast<char>(0x80 | (c >> 12 & 63)), o += static_cast<char>(0x80 | (c >> 6 & 63)), o += static_cast<char>(0x80 | (c & 63));
    }
    bool string(std::string& out) {
        if (!take('"')) return false;
        while (at_ < s_.size()) {
            const char c = s_[at_++];
            if (c == '"') return true;
            if (c != '\\') { out += c; continue; }
            if (at_ >= s_.size()) return false;
            const char e = s_[at_++];
            if (e == 'u') {
                unsigned a = 0, b = 0;
                if (!unit(a)) return false;
                if (a >= 0xD800 && a < 0xDC00 && word("\\u")) {
                    if (!unit(b)) return false;
                    a = b >= 0xDC00 && b < 0xE000 ? 0x10000 + ((a - 0xD800) << 10) + (b - 0xDC00) : '?';
                }
                put(out, a >= 0xD800 && a < 0xE000 ? '?' : a);
            } else out += e == 'n' || e == 't' || e == 'r' || e == 'b' || e == 'f' ? ' ' : e;
        }
        return false;
    }
    bool value(Json& j, int depth) {
        if (depth > 24) return false;
        space();
        if (at_ >= s_.size()) return false;
        const char c = s_[at_];
        if (c == '"') return j.kind = Json::Text, string(j.text);
        if (c == '{' || c == '[') {
            const bool object = c == '{';
            const char end = object ? '}' : ']';
            j.kind = object ? Json::Object : Json::List;
            ++at_;
            if (take(end)) return true;
            do {
                if (object) {
                    j.keys.emplace_back();
                    if (!string(j.keys.back()) || !take(':')) return false;
                }
                j.items.emplace_back();
                if (!value(j.items.back(), depth + 1)) return false;
            } while (take(','));
            return take(end);
        }
        if (word("null")) return true;
        if (word("true")) return j.kind = Json::Bool, j.number = 1, true;
        if (word("false")) return j.kind = Json::Bool, true;
        const size_t end = std::min(s_.find_first_not_of("+-.0123456789eE", at_), s_.size());
        if (end == at_ || end - at_ > 40) return false;
        const std::string digits = s_.substr(at_, end - at_);
        char* stop = nullptr;
        j.number = std::strtod(digits.c_str(), &stop);
        at_ = end;
        return j.kind = Json::Number, *stop == '\0' && std::isfinite(j.number);
    }
    const std::string& s_;
    size_t at_ = 0;
};

const std::vector<Json>& itemsOf(const std::optional<Json>& j) {
    static const std::vector<Json> none;
    return j && (*j)["items"].kind == Json::List ? (*j)["items"].items : none;
}
std::string cut(std::string s, size_t most) {  // never in the middle of a character
    if (s.size() <= most) return s;
    while (most && (static_cast<unsigned char>(s[most]) & 0xC0) == 0x80) --most;
    return s.substr(0, most) + "...";
}
// A name as the game sends it: the site keeps each of its bytes as one character, U+0000 to U+00FF.
std::string gameName(const std::string& utf) {
    std::string raw;
    for (size_t i = 0; i < utf.size(); ++i) {
        const auto c = static_cast<unsigned char>(utf[i]);
        if (c < 0x80) raw += utf[i];
        else if ((c == 0xC2 || c == 0xC3) && i + 1 < utf.size()) raw += static_cast<char>((c & 3) << 6 | (static_cast<unsigned char>(utf[++i]) & 63));
        else return utf;
    }
    return qwReadable(plainName(raw));
}
std::string localDate(double t) {
    if (t <= 0 || t > 4e9) return "";
    const auto when = static_cast<std::time_t>(t);
    char b[32] = "";
    if (const std::tm* l = std::localtime(&when)) std::strftime(b, sizeof b, "%m-%d %H:%M", l);
    return b;
}
std::string utf8(const fs::path& p) { const auto u = p.u8string(); return {u.begin(), u.end()}; }
double seconds() { return std::chrono::duration<double>(std::chrono::steady_clock::now().time_since_epoch()).count(); }
bool plain(const std::string& s, const char* also, size_t most) {
    return s.size() <= most && std::all_of(s.begin(), s.end(), [&](unsigned char c) { return c < 128 && c && (std::isalnum(c) || std::string_view(also).find(static_cast<char>(c)) != std::string_view::npos); });
}
}  // namespace

bool leagueMode(const std::string& m) { return m == "1on1" || m == "aim" || m == "2on2" || m == "4on4" || m == "4on4x"; }
bool leagueRegion(const std::string& r) { return r == "eu" || r == "na" || r == "sa" || r == "oce"; }

std::vector<LeaguePlayer> parseLadder(const std::string& json) {
    const auto all = Reader(json).whole();
    std::vector<LeaguePlayer> out;
    for (const Json& i : itemsOf(all)) {
        if (i["username"].str().empty() || out.size() == 50) continue;
        const int won = i["wins"].num(), lost = i["losses"].num();
        LeaguePlayer p{std::to_string(out.size() + 1), cut(i["username"].text, 32), cut(i["country"].str(), 3), i["elo"].num() > 0 ? std::to_string(i["elo"].num()) : "-",
                       std::to_string(won) + " - " + std::to_string(lost), won + lost > 0 ? std::to_string((won * 100 + (won + lost) / 2) / (won + lost)) + "%" : "", {}};
        for (const Json& f : i["form"].items) if ((f.text == "W" || f.text == "L") && p.form.size() < 5) p.form.push_back(f.text);
        out.push_back(std::move(p));
    }
    return out;
}

std::vector<LeagueGame> parseLeagueGames(const std::string& json) {
    const auto all = Reader(json).whole();
    std::vector<LeagueGame> out;
    for (const Json& i : itemsOf(all)) {
        if (i["id"].num() <= 0 || out.size() == 30) continue;
        LeagueGame g;
        g.id = std::to_string(i["id"].num());
        g.mode = cut(i["mode"].str(), 8);
        g.maps = cut(i["map"].str(), 24);
        g.date = localDate(i["received_at"].number);
        g.demo = i["has_demo"].yes();
        int frags[2] = {};
        for (const Json& p : i["players"].items) {
            const int team = p["team"].num();
            if (team != 1 && team != 2) continue;
            std::string& side = team == 1 ? g.left : g.right;
            side += (side.empty() ? "" : ", ") + (p["username"].str().empty() ? gameName(p["name"].str()) : p["username"].text);
            frags[team - 1] += p["frags"].num();
        }
        if (g.left.empty() || g.right.empty()) continue;
        g.left = cut(g.left, 48), g.right = cut(g.right, 48);
        const Json& series = i["series"];
        if (const Json& s = series["score"]; s.items.size() == 2) {
            g.score = std::to_string(s.items[0].num()) + " - " + std::to_string(s.items[1].num());
            g.won = series["winner_team"].num();
            std::string maps;
            for (const Json& m : series["maps"].items) maps += (maps.empty() ? "" : ", ") + m["map"].str();
            if (!maps.empty()) g.maps = cut(maps, 60);
        } else {
            g.score = std::to_string(frags[0]) + " - " + std::to_string(frags[1]);
            g.won = frags[0] == frags[1] ? 0 : frags[0] > frags[1] ? 1 : 2;
        }
        out.push_back(std::move(g));
    }
    return out;
}

std::vector<LeagueCup> parseCups(const std::string& json) {
    const auto all = Reader(json).whole();
    std::vector<LeagueCup> out;
    for (const Json& i : itemsOf(all)) {
        const std::string state = i["status"].str();
        if (i["name"].str().empty() || out.size() == 6 || state == "draft") continue;
        out.push_back({cut(i["name"].text, 48), cut(i["mode"].str(), 8), state == "signup" ? "Sign up" : state == "completed" ? "Finished" : "Live", std::to_string(i["team_count"].num())});
    }
    std::stable_sort(out.begin(), out.end(), [](const LeagueCup& a, const LeagueCup& b) { return (a.state == "Finished") < (b.state == "Finished"); });
    return out;
}

bool parseQueues(const std::string& json, LeagueNews& to) {
    const auto all = Reader(json).whole();
    if (!all || (*all)["by_mode"].kind != Json::Object) return false;
    to.open = (*all)["matchmaking_enabled"].yes();
    to.queues.clear();
    const Json &ranked = (*all)["by_mode"], &quick = (*all)["quick_play"]["by_mode"];
    for (const auto& [mode, title] : {std::pair{"1on1", "1on1"}, {"aim", "Aim"}, {"2on2", "2on2"}, {"4on4", "4on4"}, {"4on4x", "4on4 X"}})
        to.queues.push_back({mode, title, std::max(0, ranked[mode].num()) + std::max(0, quick[mode].num())});
    return true;
}

std::string parseSeason(const std::string& json) {
    const auto all = Reader(json).whole();
    return all ? cut((*all)["season"]["name"].str(), 40) : "";
}

HubDemo leagueDemo(const LeagueGame& g) {
    const std::string file = "qwleague_" + g.id + ".mvd";
    return {file, std::string(kSite) + "api/matches/" + g.id + "/demo", g.left + " vs " + g.right, g.mode + ", " + g.maps, g.date};
}

std::optional<LeagueJoin> parseLeagueJoin(const std::string& line) {
    if (line.size() > 600) return std::nullopt;
    LeagueJoin j;
    std::istringstream parts(line);
    for (std::string part; std::getline(parts, part, ';');) {
        std::erase_if(part, [](char c) { return c == '"' || c == '\r' || c == '\n'; });
        std::istringstream in(part);
        std::vector<std::string> w;
        for (std::string one; in >> one;) w.push_back(one);
        if (w.empty()) continue;
        if (w[0][0] == '/') w[0].erase(0, 1);
        if (w[0] == "setinfo" && w.size() == 3 && w[1] == "qwleague_token") j.token = w[2];
        else if (w[0] == "spectator" && w.size() == 2) j.spectator = w[1] != "0";
        else if (w[0] == "cl_proxyaddr" && w.size() <= 2) j.proxy = w.size() == 2 ? w[1] : "";
        else if (w[0] == "connect" && w.size() == 2) j.server = w[1];
        else return std::nullopt;
    }
    if (j.token.empty() || j.server.empty() || j.server[0] == '-' || !plain(j.token, "._-+=/", 200) || !plain(j.server, ".:-_", 120) || !plain(j.proxy, ".:-_@", 200)) return std::nullopt;
    j.byLine = true;
    return j;
}

std::string leaguePage(const std::string& page) {
    for (const char* p : {"play", "ladder", "tournaments", "clans", "clips", "recent", "schedule", "settings"}) if (page == p) return kSite + page;
    return page.empty() ? kSite : "";
}

void League::refresh(const std::string& mode, const std::string& region, const std::string& folder) {
    if (busy() || !leagueMode(mode) || !leagueRegion(region)) return;
    const std::string what = mode + ' ' + region;
    if (what == asked_ && seconds() - when_ < 60) return;
    asked_ = what;
    when_ = seconds();
    coming_ = std::async(std::launch::async, [run = run_, mode, region, folder]() -> std::optional<LeagueNews> {
        const std::string api = std::string(kSite) + "api/";
        const std::string urls[] = {api + "leaderboard?mode=" + mode + "&region=" + region + "&limit=50", api + "matches?limit=20&offset=0", api + "tournaments?limit=6&offset=0",
                                    api + "queue/stats", api + "season"};
        std::error_code ec;
        fs::create_directories(utf8Path(folder), ec);
        const auto file = [&](size_t i) { return utf8Path(folder) / ("league" + std::to_string(i) + ".part"); };
        std::vector<std::string> args = downloadArgs(urls[0], file(0), "15", kMost);
        for (size_t i = 0; i < std::size(urls); ++i) fs::remove(file(i), ec);
        args.insert(args.end() - 1, {"-A", "QWNext"});
        for (size_t i = 1; i < std::size(urls); ++i) args.insert(args.end(), {"-o", utf8(file(i)), urls[i]});  // one program, one connection
        run(args);  // one answer missing does not spoil the others
        std::string text[std::size(urls)];
        bool any = false;
        for (size_t i = 0; i < std::size(urls); ++i) {
            { std::ifstream f(file(i), std::ios::binary); text[i].assign(std::istreambuf_iterator<char>(f), {}); }
            any = any || !text[i].empty();
            fs::remove(file(i), ec);
        }
        if (!any) return std::nullopt;
        LeagueNews n;
        n.ladder = parseLadder(text[0]), n.games = parseLeagueGames(text[1]), n.cups = parseCups(text[2]), n.season = parseSeason(text[4]);
        parseQueues(text[3], n);
        return n;
    });
}

bool League::poll() {
    if (!coming_.valid() || coming_.wait_for(std::chrono::seconds(0)) != std::future_status::ready) return false;
    std::optional<LeagueNews> n = coming_.get();
    failed_ = !n;
    if (n) news_ = std::move(*n);
    else when_ = seconds() - 50;  // again in ten seconds
    return true;
}

}  // namespace qw
