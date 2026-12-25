#include "net/route.h"

#include <algorithm>
#include <chrono>
#include <cstring>
#include <limits>
#include <map>
#include <string_view>

#include "net/browser.h"

namespace qw {

std::vector<ProxyPings::To> parsePingStatus(const uint8_t* d, size_t len) {
    std::vector<ProxyPings::To> out;
    if (len < 5 || std::memcmp(d, "\xff\xff\xff\xffn", 5)) return out;
    for (size_t i = 5; i + 8 <= len; i += 8) {
        ProxyPings::To t;
        std::memcpy(&t.to.ip, d + i, 4);
        std::memcpy(&t.to.port, d + i + 4, 2);
        const int ms = d[i + 6] | d[i + 7] << 8;
        t.ms = static_cast<float>(ms);
        if (ms < 1000 && t.to.port) out.push_back(t);
    }
    return out;
}

static float pingTo(const ProxyPings& p, const Addr& to) {  // the very server, or another of the same machine; below 0 = unknown
    float same = -1;
    for (const auto& t : p.reach) {
        if (t.to == to) return t.ms;
        if (t.to.ip == to.ip && (same < 0 || t.ms < same)) same = t.ms;
    }
    return same;
}

ProxyRoute shortestRoute(const Addr& target, float direct, const std::vector<ProxyPings>& proxies, float gain) {
    ProxyRoute r;
    r.direct = r.best = direct;
    float cost = direct < 0 ? std::numeric_limits<float>::max() : direct;
    const auto consider = [&](float ms, std::vector<Addr> via) {
        const float c = ms + gain * static_cast<float>(via.size());
        if (c < cost) cost = c, r.best = ms, r.via = std::move(via);
    };
    for (const ProxyPings& a : proxies) {
        if (a.ping < 0) continue;
        if (const float last = pingTo(a, target); last >= 0) consider(a.ping + last, {a.proxy});
        for (const ProxyPings& b : proxies) {
            const float between = &a == &b ? -1 : pingTo(a, b.proxy), last = pingTo(b, target);
            if (between >= 0 && last >= 0) consider(a.ping + between + last, {a.proxy, b.proxy});
        }
    }
    return r;
}

ProxyRoute findProxyRoute(const Addr& target, std::vector<Addr>& known, const std::vector<std::string>& masters, const std::atomic<bool>& cancel) {
    using Clock = std::chrono::steady_clock;
    static const uint8_t kStatus[] = {0xff, 0xff, 0xff, 0xff, 's', 't', 'a', 't', 'u', 's', '\n'};
    static const char kPings[] = "\xff\xff\xff\xffpingstatus";
    UdpSocket sock;
    std::vector<uint8_t> buf;
    Addr from;
    // Waits for packets until the time is over or `got` says that there is nothing more to come.
    const auto listen = [&](int ms, const auto& got) {
        const auto until = Clock::now() + std::chrono::milliseconds(ms);
        for (;;) {
            const auto left = std::chrono::duration_cast<std::chrono::milliseconds>(until - Clock::now()).count();
            if (left <= 0 || cancel) return;
            if (sock.recv(buf, from, static_cast<int>(std::min<long long>(left, 50))) && got()) return;
        }
    };
    if (known.empty()) {
        std::vector<Addr> servers;
        size_t asked = 0, answered = 0;
        for (const std::string& m : masters)
            if (const auto a = Addr::resolve(m); a && !cancel) sock.send(*a, reinterpret_cast<const uint8_t*>("c\n"), 2), ++asked;
        listen(700, [&] {
            const auto more = parseMasterReply(buf.data(), buf.size());
            if (more.empty()) return false;
            for (const Addr& a : more) if (servers.size() < 1024 && std::find(servers.begin(), servers.end(), a) == servers.end()) servers.push_back(a);
            return ++answered == asked;
        });
        const auto isProxy = [&] {
            const std::string_view all(reinterpret_cast<const char*>(buf.data()), buf.size());
            if (all.find("\\*version\\qwfwd") != all.npos && known.size() < 128 && std::find(servers.begin(), servers.end(), from) != servers.end() &&
                std::find(known.begin(), known.end(), from) == known.end()) known.push_back(from);
            return false;
        };
        for (const Addr& a : servers) sock.send(a, kStatus, sizeof kStatus), listen(1, isProxy);
        listen(400, isProxy);
    }
    std::vector<ProxyPings> proxies;
    for (const Addr& a : known) proxies.push_back({a, -1, {}});
    float direct = -1;
    for (int round = 0; round < 3 && !cancel; round++) {  // the least of three
        std::vector<Clock::time_point> sent(proxies.size() + 1);
        size_t waiting = sent.size();
        std::vector<char> got(sent.size(), 0);
        const auto answer = [&] {
            const auto now = Clock::now();
            for (size_t i = 0; i < sent.size(); i++) {
                const bool server = i == proxies.size();
                if (!(from == (server ? target : proxies[i].proxy)) || sent[i] == Clock::time_point{}) continue;
                if (buf.size() < 5 || buf[4] != 'n') return false;
                if (buf.size() < 6 || buf[5] != '\\') {  // no serverinfo: the pings
                    if (!server) if (auto reach = parsePingStatus(buf.data(), buf.size()); !reach.empty()) proxies[i].reach = std::move(reach);
                    return false;
                }
                if (got[i]) return false;
                got[i] = 1, --waiting;
                float& ping = server ? direct : proxies[i].ping;
                const float ms = std::chrono::duration<float, std::milli>(now - sent[i]).count();
                if (ping < 0 || ms < ping) ping = ms;
                break;
            }
            return waiting == 0 && round == 2;
        };
        for (size_t i = 0; i < sent.size(); i++) {
            const Addr& to = i == proxies.size() ? target : proxies[i].proxy;
            if (round < 2 && i < proxies.size() && proxies[i].reach.empty()) sock.send(to, reinterpret_cast<const uint8_t*>(kPings), sizeof kPings - 1);
            sent[i] = Clock::now();
            sock.send(to, kStatus, sizeof kStatus);
            listen(1, answer);
        }
        listen(400, answer);
    }
    return shortestRoute(target, direct, proxies);
}

}  // namespace qw
