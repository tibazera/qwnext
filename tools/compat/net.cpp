#include "net/netchan.h"
#include "net/browser.h"
#include "net/qtv.h"
#include "net/route.h"
#include <iostream>
#include <iomanip>
#include <string>
static void hex(const std::vector<uint8_t>& bytes) { for (auto b : bytes) std::cout << std::hex << std::setw(2) << std::setfill('0') << unsigned(b); std::cout << std::dec << '\n'; }
int main() {
    for (const char* text : {"4@host", "4@proxy@host:28000", "@bad", "bad;host", "host:28000"}) {
        auto a = qw::QtvAddress::parse(text); std::cout << "address " << (a ? a->stream + "|" + a->host : "invalid") << '\n';
    }
    for (const std::string& packet : {std::string("QTVSV 1\nBEGIN: game\n\n") + char(255), std::string("QTVSV 1\nAUTH: SHA3_512\nCHALLENGE: 12345678\n\n"), std::string("QTVSV 1.2\nBEGIN: x\n\n"), std::string("QTVSV 2\n\n"), std::string("QTVSV 1\nPERROR: missing\n\n")}) {
        for (size_t n = 0; n <= packet.size(); ++n) {
            std::vector<uint8_t> bytes(packet.begin(), packet.begin() + n); auto a = qw::QtvAnswer::read(bytes);
            std::cout << "answer " << n << ' ';
            if (!a) std::cout << "pending\n";
            else std::cout << a->rest << '|' << a->error << '|' << a->auth << '|' << a->challenge << '|' << a->reply("example") << '\n';
        }
    }
    for (const std::vector<float>& means : {std::vector<float>{20,18.9f,18.5f}, {20,19.5f,19.2f}, {0,25}, {20,19,19}, {}}) std::cout << "route " << qw::Routes::choose(means) << '\n';
    qw::Netchan channel(12345); channel.queueReliable({'c','m','d'}); hex(channel.transmit({1,2}));
    qw::MsgWriter reply; reply.s32(static_cast<int32_t>(0x80000005u)); reply.s32(static_cast<int32_t>(0x80000002u)); size_t offset = 0;
    std::cout << "process " << channel.process(reply.buf.data(), reply.buf.size(), offset) << ' ' << offset << ' ' << channel.dropped() << '\n';
    std::cout << "duplicate " << channel.process(reply.buf.data(), reply.buf.size(), offset) << '\n'; hex(channel.transmit({3}));
    for (const std::string& body : {std::string("\\hostname\\local\\map\\dm6\\maxclients\\4\\teamplay\\2\n1 12 10 15 \"&cf00player&r\" \"skin\" 4 13 \"red\"\n2 S 5 20 \"\\s\\&cfa0\" \"skin\" 0 0\n"), std::string("\\hostname\\") + char(0xe1) + char(0xe2) + char(0xe3) + "\\maxclients\\4\n"}) {
        std::string wire = "\xff\xff\xff\xffn" + body; qw::ServerInfo s;
        const bool ok = qw::parseStatusReply(reinterpret_cast<const uint8_t*>(wire.data()), wire.size(), s);
        std::cout << "status " << ok << '|' << s.name << '|' << s.map << '|' << s.mode << '|' << s.players << '|' << s.maxPlayers << '|' << s.roster << '|' << s.pingMs << '\n';
        for (const auto& p : s.people) std::cout << "person " << p.name << '|' << p.team << '|' << p.frags << '|' << p.ping << '|' << p.top << '|' << p.bottom << '|' << p.spectator << '\n';
    }
    std::cout << "search " << qw::wordsMatch("São Paulo DM6", "sao dm6") << ' ' << qw::wordsMatch("São Paulo", "rio") << '\n';
    auto target = qw::Addr::resolve("1.2.3.4:27500"), proxy = qw::Addr::resolve("5.6.7.8:30000");
    if (!target || !proxy) return 2;
    auto route = qw::shortestRoute(*target, 80, {{*proxy, 15, {{*target, 20}}}});
    std::cout << "proxy " << route.via.size() << ' ' << route.direct << ' ' << route.best << '\n';
}
