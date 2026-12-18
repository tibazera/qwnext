#include "net/browser.h"

#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <string_view>
#include <utility>

namespace qw {

namespace {
constexpr double kTimeoutMs = 2500;  // after the last query, the refresh ends
constexpr size_t kMaxServers = 1024;
constexpr int kQueriesPerPoll = 16;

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
std::string printable(std::string s) {  // QW high-bit "red" text to plain, control bytes dropped
    std::string o;
    for (unsigned char c : s) {
        c &= 0x7f;
        if (c >= 32 && c < 127) o += static_cast<char>(c);
    }
    return o;
}
}  // namespace

std::vector<Addr> parseMasterReply(const uint8_t* d, size_t len) {
    std::vector<Addr> out;
    if (!header(d, len, 'd')) return out;
    size_t i = 5;
    if (i < len && d[i] == '\n') ++i;
    for (; i + 6 <= len; i += 6) {
        Addr a;
        std::memcpy(&a.ip, d + i, 4);      // already network order
        std::memcpy(&a.port, d + i + 4, 2);
        if (a.ip && a.port) out.push_back(a);
    }
    return out;
}

bool parseStatusReply(const uint8_t* d, size_t len, ServerInfo& out) {
    if (!header(d, len, 'n')) return false;
    std::string_view s(reinterpret_cast<const char*>(d) + 5, len - 5);
    const size_t nl = s.find('\n');
    const std::string_view info = s.substr(0, nl);
    out.name = printable(value(info, "hostname"));
    out.map = printable(value(info, "map"));
    out.matchStatus = printable(value(info, "status"));
    out.maxPlayers = std::atoi(value(info, "maxclients").c_str());
    const int teamplay = std::atoi(value(info, "teamplay").c_str());
    out.mode = out.maxPlayers == 2 ? "1on1" : !teamplay ? "ffa" : out.maxPlayers == 4 ? "2on2" : out.maxPlayers == 8 ? "4on4" : "team";
    out.players = 0;
    if (nl == std::string_view::npos) return true;
    // Player lines: id frags time ping "name" "skin" top bottom. Spectators carry a "\s\" name prefix.
    for (size_t i = nl + 1; i < s.size();) {
        size_t e = s.find('\n', i);
        if (e == std::string_view::npos) e = s.size();
        const std::string_view line = s.substr(i, e - i);
        const size_t q = line.find('"');
        if (q != std::string_view::npos && line.substr(q + 1, 3) != "\\s\\") ++out.players;
        i = e + 1;
    }
    return true;
}

void ServerBrowser::refresh(const std::vector<std::string>& masters) {
    servers_.clear();
    sentAt_.clear();
    masters_.clear();
    startedAt_ = -1;
    for (const std::string& m : masters)
        if (auto a = Addr::resolve(m)) masters_.push_back(*a);
    static const uint8_t query[] = {'c', '\n'};
    for (const Addr& a : masters_) sock_.send(a, query, sizeof query);
    busy_ = !masters_.empty();
}

void ServerBrowser::poll(double nowMs) {
    if (!busy_) return;
    if (startedAt_ < 0) startedAt_ = nowMs;
    std::vector<uint8_t> buf;
    Addr from;
    while (sock_.recv(buf, from, 0)) {
        if (std::find(masters_.begin(), masters_.end(), from) != masters_.end()) {
            for (const Addr& a : parseMasterReply(buf.data(), buf.size())) {
                if (servers_.size() >= kMaxServers) break;
                if (std::none_of(servers_.begin(), servers_.end(), [&](const ServerInfo& s) { return s.addr == a; })) {
                    ServerInfo s;
                    s.addr = a;
                    servers_.push_back(std::move(s));
                    sentAt_.push_back(0);
                }
            }
            continue;
        }
        for (size_t i = 0; i < servers_.size(); ++i)
            if (servers_[i].addr == from && sentAt_[i] > 0 && servers_[i].pingMs < 0 && parseStatusReply(buf.data(), buf.size(), servers_[i]))
                servers_[i].pingMs = std::max(1, static_cast<int>(nowMs - sentAt_[i]));
    }
    static const uint8_t status[] = {0xff, 0xff, 0xff, 0xff, 's', 't', 'a', 't', 'u', 's', '\n'};
    int sent = 0;
    double last = startedAt_;
    for (size_t i = 0; i < servers_.size(); ++i) {
        if (sentAt_[i] == 0 && sent < kQueriesPerPoll) {
            sock_.send(servers_[i].addr, status, sizeof status);
            sentAt_[i] = nowMs;
            ++sent;
        }
        if (sentAt_[i] == 0) last = nowMs;  // still queued
        else last = std::max(last, sentAt_[i]);
    }
    if (nowMs - last > kTimeoutMs) busy_ = false;
}

}  // namespace qw
