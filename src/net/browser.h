// Server browser: asks QuakeWorld master servers for their list ("c\n", reply "\xff\xff\xff\xffd\n" + 6-byte
// ip:port entries), then sends each server a connectionless "status" and measures the round trip as its ping.
// Non-blocking: the client calls poll() once a frame. The menu's Servidores page shows servers().
#pragma once

#include <cstdint>
#include <future>
#include <map>
#include <memory>
#include <string>
#include <unordered_map>
#include <vector>

#include "net/udp.h"

namespace qw {

// Masters that answered in 2026-12 (qwmaster.ocrana.de no longer resolves).
inline const std::vector<std::string> kDefaultMasters = {"master.quakeworld.nu:27000", "qwmaster.fodquake.net:27000",
                                                         "master.quakeservers.net:27000"};

struct ServerInfo {
    Addr addr;
    std::string name, map, mode, matchStatus;
    struct Person {
        std::string name, team;
        int frags = 0, ping = 0, top = 0, bottom = 0;  // colours of shirt and trousers, 0 to 34 (client/colors.h)
        bool spectator = false;
    };
    std::vector<Person> people;                // players by frags, then spectators
    std::map<std::string, std::string> rules;  // the whole serverinfo, readable
    std::string roster;  // players by frags, "name 12 · other 7" (status reply rows, spectators left out)  // matchStatus: KTX "status" serverinfo, e.g. "Standby", "5 min left"
    int players = 0, maxPlayers = 0;
    std::string qtv;  // where its game is shown over QTV, "4@host:28000"; empty = nowhere
    std::string named;  // a favourite kept by name: "quake.example:27500"
    int pingMs = -1;  // -1 until the status reply arrives
};

// Pure parsers, unit tested.
std::vector<Addr> parseMasterReply(const uint8_t* data, size_t len);
bool parseStatusReply(const uint8_t* data, size_t len, ServerInfo& out);
// Every word of the query is in the name, map, mode, address or a player's name or team, whatever the case.
// Every word of the query is somewhere in the text; case and Portuguese accents do not count.
bool wordsMatch(const std::string& text, const std::string& query);
bool serverMatches(const ServerInfo& s, const std::string& query);

class ServerBrowser {
public:
    // Both as host:port; what does not resolve is skipped. FAVOURITES are asked whatever the masters say, so they may be in
    // the local network or in no master.
    void refresh(const std::vector<std::string>& masters, const std::vector<std::string>& favourites = {});
    // Drains replies, sends pending status queries. nowMs: a monotonic clock.
    void poll(double nowMs);
    const std::vector<ServerInfo>& servers() const { return servers_; }
    bool busy() const { return busy_; }

private:
    std::unique_ptr<UdpSocket> sock_;
    std::vector<Addr> masters_;
    std::vector<ServerInfo> servers_;
    std::unordered_map<uint64_t, size_t> index_;  // address to servers_ slot
    static uint64_t key(const Addr& a) { return uint64_t(a.ip) << 16 | a.port; }
    std::vector<double> sentAt_;  // per server, 0 = not sent yet
    double startedAt_ = -1;
    void ask();
    bool busy_ = false;
    struct Asked { std::vector<Addr> masters; std::vector<ServerInfo> favourites; };
    std::future<Asked> asked_;  // their addresses, from another thread: a slow DNS stopped the game
};

}  // namespace qw
