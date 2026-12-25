// Connecting through qwfwd proxies: relays around the world that pass QuakeWorld on. Where the internet provider takes a long
// way to a server, going by one or two of them can be shorter. Each proxy tells its own ping to every server ("pingstatus").
#pragma once
#include <atomic>
#include <string>
#include <vector>

#include "net/udp.h"

namespace qw {

struct ProxyPings {
    Addr proxy;
    float ping = -1;  // ours to it, ms; below 0 = it did not answer
    struct To { Addr to; float ms; };
    std::vector<To> reach;
};
struct ProxyRoute {
    std::vector<Addr> via;  // in the order that we pass them; empty = go directly
    float direct = -1, best = -1;  // ms; direct below 0 = the server does not answer us
};

// The reply to "pingstatus": ip, port and ping of each server, 8 bytes; those it cannot reach are left out.
std::vector<ProxyPings::To> parsePingStatus(const uint8_t* data, size_t len);
// The shortest way, with two proxies at most: each one is another machine that may fail. The direct way wins unless another
// gains `gain` ms, and each proxy counts `gain` more.
ProxyRoute shortestRoute(const Addr& target, float direct, const std::vector<ProxyPings>& proxies, float gain = 3);

// Asks and measures all of it; takes under three seconds. known: proxies found before; none = the masters are asked first.
ProxyRoute findProxyRoute(const Addr& target, std::vector<Addr>& known, const std::vector<std::string>& masters, const std::atomic<bool>& cancel);

}  // namespace qw
