#include "net/browser.h"

#include "net/qtv.h"

#include "proto/qwchar.h"

#include <algorithm>
#include <charconv>
#include <cctype>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <string_view>
#include <thread>
#include <utility>

namespace qw {

namespace {
constexpr double kTimeoutMs = 2500;  // after the last query, the refresh ends
constexpr size_t kMaxServers = 1024;
constexpr int kQueriesPerPoll = 16;
constexpr int kRecvPerPoll = 256;  // a flood of datagrams cannot stall the frame
constexpr int kMasterRepliesPerPoll = 4;  // each master reply parses up to ~11k entries

bool header(const uint8_t* d, size_t len, char kind) {
    return len >= 5 && d[0] == 0xff && d[1] == 0xff && d[2] == 0xff && d[3] == 0xff && d[4] == static_cast<uint8_t>(kind);
}
std::string value(std::string_view info, std::string_view key) {
    // info: \k\v\k\v...
    size_t i = 0;
    while (i < info.size() && info[i] == '\\') {
        size_t ke = info.find('\\', i + 1);
        if (ke == std::string_view::npos) break;
        size_t ve = info.find('\\', ke + 1);
        if (ve == std::string_view::npos) ve = info.size();
        if (info.substr(i + 1, ke - i - 1) == key) return std::string(info.substr(ke + 1, ve - ke - 1));
        i = ve;
    }
    return {};
}
std::map<std::string, std::string> pairs(std::string_view info) {
    std::map<std::string, std::string> out;
    for (size_t i = 0; i < info.size() && info[i] == '\\' && out.size() < 128;) {
        const size_t ke = info.find('\\', i + 1);
        if (ke == std::string_view::npos) break;
        const size_t ve = std::min(info.find('\\', ke + 1), info.size());
        out.emplace(qwReadable(std::string(info.substr(i + 1, ke - i - 1))), qwReadable(std::string(info.substr(ke + 1, ve - ke - 1))));
        i = ve;
    }
    return out;
}
int number(const std::string& s, int lo, int hi) {  // whole field, range-checked; anything else is 0
    int v = 0;
    auto [p, ec] = std::from_chars(s.data(), s.data() + s.size(), v);
    return ec == std::errc() && p == s.data() + s.size() && v >= lo && v <= hi ? v : 0;
}
// A public master may only send us to public unicast IPv4 (no loopback, private, link-local, multicast, broadcast).
bool publicUnicast(const Addr& a) {
    const uint8_t* b = reinterpret_cast<const uint8_t*>(&a.ip);
    if (b[0] == 0 || b[0] == 10 || b[0] == 127 || b[0] >= 224) return false;
    if (b[0] == 169 && b[1] == 254) return false;
    if (b[0] == 172 && (b[1] & 0xf0) == 16) return false;
    if (b[0] == 192 && b[1] == 168) return false;
    if (b[0] == 100 && (b[1] & 0xc0) == 64) return false;
    if (b[0] == 198 && (b[1] & 0xfe) == 18) return false;
    if (b[0] == 192 && b[1] == 88 && b[2] == 99) return false;                     // 6to4 relay anycast                          // benchmarking 198.18/15
    if (b[0] == 192 && b[1] == 0 && (b[2] == 0 || b[2] == 2)) return false;        // 192.0.0/24, TEST-NET-1
    if ((b[0] == 198 && b[1] == 51 && b[2] == 100) || (b[0] == 203 && b[1] == 0 && b[2] == 113)) return false;  // TEST-NET-2/3
    return true;
}
std::string printable(const std::string& s) { return qwReadable(s); }
}  // namespace

std::vector<Addr> parseMasterReply(const uint8_t* d, size_t len) {
    std::vector<Addr> out;
    if (!header(d, len, 'd') || len < 6 || d[5] != '\n' || (len - 6) % 6) return out;
    for (size_t i = 6; i + 6 <= len; i += 6) {
        Addr a;
        std::memcpy(&a.ip, d + i, 4);      // already network order
        std::memcpy(&a.port, d + i + 4, 2);
        if (a.port && publicUnicast(a)) out.push_back(a);
    }
    return out;
}

bool parseStatusReply(const uint8_t* d, size_t len, ServerInfo& out) {
    if (!header(d, len, 'n')) return false;
    std::string_view s(reinterpret_cast<const char*>(d) + 5, len - 5);
    const size_t nl = s.find('\n');
    const std::string_view info = s.substr(0, nl);
    if (info.empty() || info[0] != '\\') return false;  // a print or empty packet is not a status reply
    out.name = printable(value(info, "hostname"));
    out.map = printable(value(info, "map"));
    out.matchStatus = printable(value(info, "status"));
    out.maxPlayers = number(value(info, "maxclients"), 1, 255);
    if (!out.maxPlayers) return false;
    const int teamplay = number(value(info, "teamplay"), 0, 1 << 20);
    out.mode = out.maxPlayers == 2 ? "1on1" : !teamplay ? "ffa" : out.maxPlayers == 4 ? "2on2" : out.maxPlayers == 8 ? "4on4" : "team";
    out.rules = pairs(info);
    if (const auto it = out.rules.find("mode"); it != out.rules.end() && !it->second.empty() && it->second.size() <= 12) out.mode = it->second;  // KTX says it
    out.people.clear();
    out.qtv.clear();
    out.players = 0;
    out.roster.clear();
    if (nl == std::string_view::npos) return true;
    std::vector<std::pair<int, std::string>> roster;
    // Player lines: id frags time ping "name" "skin" top bottom. Spectators carry a "\s\" name prefix.
    for (size_t i = nl + 1; i < s.size();) {
        size_t e = s.find('\n', i);
        if (e == std::string_view::npos) e = s.size();
        const std::string_view line = s.substr(i, e - i);
        if (line.rfind("qtv ", 0) == 0) {  // qtv NUMBER "NAME" "STREAM@HOST:PORT" WATCHERS, asked for with the 32
            const size_t b = line.rfind('"'), a = b == std::string_view::npos || !b ? b : line.rfind('"', b - 1);
            if (a != std::string_view::npos && a < b)
                if (const auto to = QtvAddress::parse(std::string(line.substr(a + 1, b - a - 1))); to && !to->stream.empty()) out.qtv = to->stream + "@" + to->host;
            i = e + 1;
            continue;
        }
        const size_t q = line.find('"');
        std::string colors;
        std::vector<std::string> quoted;  // name, skin and (asked for with the 16 of "status 55") team
        for (size_t a = q; a != std::string_view::npos && quoted.size() < 3;) {
            const size_t b = line.find('"', a + 1);
            if (b == std::string_view::npos) break;
            quoted.emplace_back(line.substr(a + 1, b - a - 1));
            if (quoted.size() == 2) colors = std::string(line.substr(b + 1, 16));  // after the skin
            a = line.find('"', b + 1);
        }
        if (q != 0 && !quoted.empty() && out.people.size() < 64) {
            ServerInfo::Person p;
            p.spectator = quoted[0].rfind("\\s\\", 0) == 0;
            p.name = printable(plainName(p.spectator ? quoted[0].substr(3) : quoted[0]));
            if (quoted.size() > 2) p.team = printable(quoted[2]);
            const std::string head(line.substr(0, q));
            std::sscanf(head.c_str(), "%*d %d %*d %d", &p.frags, &p.ping);  // a spectator's frags may be an "S": both stay 0
            if (std::sscanf(colors.c_str(), "%d %d", &p.top, &p.bottom) == 2) p.top = std::clamp(p.top, 0, 34), p.bottom = std::clamp(p.bottom, 0, 34);
            else p.top = p.bottom = 0;
            out.people.push_back(std::move(p));
        }
        // well-formed rows only: a quoted name after the numbers
        if (q != std::string_view::npos && q > 0 && line.find('"', q + 1) != std::string_view::npos && line.substr(q + 1, 3) != "\\s\\")
        {
            ++out.players;
            const size_t q2 = line.find('"', q + 1);
            int frags = 0;
            const std::string head(line.substr(0, q));
            std::sscanf(head.c_str(), "%*d %d", &frags);
            roster.push_back({frags, printable(std::string(line.substr(q + 1, q2 - q - 1)))});
        }
        if (out.players > out.maxPlayers) return false;  // more rows than slots: not a real server
        i = e + 1;
    }
    std::stable_sort(out.people.begin(), out.people.end(), [](const auto& a, const auto& b) {
        return a.spectator != b.spectator ? b.spectator : a.frags > b.frags;
    });
    std::stable_sort(roster.begin(), roster.end(), [](const auto& a, const auto& b) { return a.first > b.first; });
    for (const auto& [f, n] : roster) out.roster += (out.roster.empty() ? "" : " \u00b7 ") + n + " " + std::to_string(f);
    return true;
}

namespace {
std::string plain(const std::string& s) {  // lower case, and the accented Latin-1 letters (UTF-8 C3 80..BF) without the accent
    static const char base[] = "aaaaaaaceeeeiiiidnooooo*ouuuuypsaaaaaaaceeeeiiiidnooooo/ouuuuypy";
    std::string out;
    for (size_t i = 0; i < s.size(); i++) {
        const int c = static_cast<unsigned char>(s[i]), next = i + 1 < s.size() ? static_cast<unsigned char>(s[i + 1]) : 0;
        if (c == 0xC3 && next >= 0x80 && next <= 0xBF) { out += base[next - 0x80]; i++; }
        else out += static_cast<char>(std::tolower(c));
    }
    return out;
}
}  // namespace

bool wordsMatch(const std::string& text, const std::string& query) {
    const std::string all = plain(text);
    std::istringstream words(plain(query));
    for (std::string w; words >> w;)
        if (all.find(w) == std::string::npos) return false;
    return true;
}

bool serverMatches(const ServerInfo& s, const std::string& query) {
    std::string all = s.name + '\n' + s.map + '\n' + s.mode + '\n' + s.addr.str();
    if (const auto it = s.rules.find("hostport"); it != s.rules.end()) all += '\n' + it->second;
    for (const auto& p : s.people) all += '\n' + p.name + '\n' + p.team;
    return wordsMatch(all, query);
}

void ServerBrowser::refresh(const std::vector<std::string>& masters, const std::vector<std::string>& favourites) {
    servers_.clear();
    index_.clear();
    sentAt_.clear();
    masters_.clear();
    startedAt_ = -1;
    std::promise<Asked> answer;
    asked_ = answer.get_future();
    std::thread([masters, favourites, answer = std::move(answer)]() mutable {  // detached: a future of std::async would wait for it at exit
        Asked found;
        for (const std::string& m : masters)
            if (auto a = Addr::resolve(m)) found.masters.push_back(*a);
        for (const std::string& f : favourites)
            if (auto a = Addr::resolve(f)) {
                ServerInfo s;
                s.addr = *a;
                if (a->str() != f) s.named = f;
                found.favourites.push_back(std::move(s));
            }
        answer.set_value(std::move(found));
    }).detach();
    busy_ = true;
}

void ServerBrowser::ask() {
    Asked found = asked_.get();
    masters_ = std::move(found.masters);
    for (ServerInfo& s : found.favourites)
        if (index_.emplace(key(s.addr), servers_.size()).second) servers_.push_back(std::move(s)), sentAt_.push_back(0);
    busy_ = !masters_.empty() || !servers_.empty();
    if (!busy_) return;  // keep the old socket: an unbound one could be handed the old port later
    // Fresh port for each refresh, so late replies to an older one cannot land here. The first send binds the new
    // socket to an ephemeral port while the old socket still holds its own, so the OS cannot hand the old port back.
    auto fresh = std::make_unique<UdpSocket>();
    static const uint8_t query[] = {'c', '\n'};
    for (const Addr& a : masters_) fresh->send(a, query, sizeof query);
    sock_ = std::move(fresh);
}

void ServerBrowser::poll(double nowMs) {
    if (!busy_) return;
    if (asked_.valid()) {
        if (asked_.wait_for(std::chrono::seconds(0)) != std::future_status::ready) return;
        ask();
        if (!busy_) return;
    }
    if (startedAt_ < 0) startedAt_ = nowMs;
    std::vector<uint8_t> buf;
    Addr from;
    int masterReplies = 0, n = 0;  // the rest stay queued in the socket for the next poll
    for (; n < kRecvPerPoll && masterReplies < kMasterRepliesPerPoll && sock_->recv(buf, from, 0); ++n) {
        if (std::find(masters_.begin(), masters_.end(), from) != masters_.end()) {
            ++masterReplies;
            if (servers_.size() >= kMaxServers) continue;
            for (const Addr& a : parseMasterReply(buf.data(), buf.size())) {
                if (servers_.size() >= kMaxServers) break;
                if (index_.emplace(key(a), servers_.size()).second) {
                    ServerInfo s;
                    s.addr = a;
                    servers_.push_back(std::move(s));
                    sentAt_.push_back(0);
                }
            }
            continue;
        }
        if (auto it = index_.find(key(from)); it != index_.end())
            if (size_t i = it->second; sentAt_[i] > 0 && servers_[i].pingMs < 0 && parseStatusReply(buf.data(), buf.size(), servers_[i]))
                servers_[i].pingMs = std::max(1, static_cast<int>(nowMs - sentAt_[i]));
    }
    static const uint8_t status[] = {0xff, 0xff, 0xff, 0xff, 's', 't', 'a', 't', 'u', 's', ' ', '5', '5', '\n'};  // info, players, spectators, teams, QTV
    int sent = 0;
    double last = startedAt_;
    for (size_t i = 0; i < servers_.size(); ++i) {
        if (sentAt_[i] == 0 && sent < kQueriesPerPoll) {
            sock_->send(servers_[i].addr, status, sizeof status);
            sentAt_[i] = nowMs;
            ++sent;
        }
        if (sentAt_[i] == 0) last = nowMs;  // still queued
        else last = std::max(last, sentAt_[i]);
    }
    // a budget-capped poll may have left replies queued: the refresh ends only on a poll that drained the socket
    const bool capped = n >= kRecvPerPoll || masterReplies >= kMasterRepliesPerPoll;
    // a flood cannot keep it busy forever: hard stop 4x the timeout after the last query
    if ((!capped && nowMs - last > kTimeoutMs) || nowMs - last > 4 * kTimeoutMs) busy_ = false;
}

}  // namespace qw
