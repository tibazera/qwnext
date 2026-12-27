// Live spectator session: connects as a spectator, runs the signon (with map download), keeps the
// stream flowing and optionally records a QWD. Used by qwnext-spectate (headless) and the qwnext window.
#pragma once
#include "client/nettrace.h"
#include "client/chatfilter.h"
#include <array>
#include <functional>
#include <memory>
#include <string>
#include "proto/msg.h"
#include "proto/svc.h"
#include "world/pmove.h"

namespace qw {

void writeDeltaUsercmd(MsgWriter& w, const Usercmd& from, const Usercmd& to, uint8_t msec);  // MSG_WriteDeltaUsercmd

// What blocks a player (CL_SetSolidEntities): the world first (number 0), then the brush models of the newest packet.
struct Solids {
    std::vector<Collision::Physent> ents;
    std::vector<int> numbers;  // entity number of each
};
Solids solidsOf(const SvcParser& p);
Movevars movevars(const SvcParser& p);
PmoveCmd pmoveCmd(const Usercmd& u, float msec);
PmoveState pmoveState(const SvcParser& p, const PlayerState& s);  // where a move of this player starts

struct PendingMoves {
    std::vector<Usercmd> cmds;  // the command the newest server frame answers, then every one sent after it (msec each)
    Usercmd held;               // the one being typed: it goes with the next send
    int msec = 13, sequence = 0;  // of the newest one sent
    float ms = 0;               // how long ago that one was due
};

// CL_PredictMove: our own player from the newest server state, moved by the commands it has not answered. waterjump keeps,
// by command, how long a jump out of the water still lasts: the server does not say.
using WaterJumps = std::array<float, kUpdateBackup>;
PmoveState predictOwn(const SvcParser& p, const Collision& c, const Solids& solids, const PendingMoves& in, WaterJumps& waterjump);

struct LiveOptions {
    std::string server;
    std::string basedir = ".";
    std::string name = "qwnext-m1";
    std::string record;
    bool recordLate = false;  // qwnext-spectate: startRecord in the middle of the session instead
    bool findRoute = false;  // cl_portpingprobe_enable: try other ports of ours first and keep the one with the lowest ping
    int port = 0;  // cl_net_clientport: the UDP port of ours, 0 = any; with one there is no other to try (findRoute)
    bool bestProxies = false;  // cl_bestroute: go through qwfwd proxies where that is shorter
    std::string proxies;  // cl_proxyaddr: always through these, "FIRST@SECOND"
    int timeout = 15;       // cl_timeout: seconds without a packet before it gives up
    bool spectator = true;  // false: join as a player (userinfo spectator 0)
    std::string password;   // of the server: a player sends it in "password", a spectator in "spectator"
    std::string team;  // userinfo "team", cleaned like a name (4 chars max)
    int topColor = 0, bottomColor = 0;  // userinfo topcolor/bottomcolor, 0..kLastColor
    bool newPlayers = false;  // r_newart_players: progs/player.mdl may come from a pack (its checksum goes in the userinfo)
    std::string info;  // more of the userinfo, "\\key\\value" pairs (setinfo)
    std::string skin;  // userinfo "skin", safe names only (playerSkinName rules); empty = none
    bool skinDownloads = true;  // ask the server for missing skins/NAME.pcx at the "skins" stage
    bool ezcsqc = false;  // announce MVD_PEXT1_EZCSQC and predict weapons and projectiles ourselves (EzPredictor)
    bool csqc = false;  // announce FTE_PEXT_CSQC, fetch the server's module and run it
    std::function<std::string(const std::string&)> cvar;  // a setting as the module reads it (cvar, autocvar_*), "" = none
    bool chunked = true;  // --no-chunked: do not announce FTE chunked downloads (tests the classic path)
    double duration = 1800;
    int rate = 25000;
    int msec = 13;  // ~77 packets per second
};

// The names by which a server may call an alias of the player (ezQuake's cl_remote_capabilities): on_enter, on_spec_enter_ffa...
bool serverEvent(const std::string& name);

class Session;
class GameSide;
struct NetTimes {  // of the last second or so, in ms
    float average = 0, least = 0, most = 0, deviation = 0;
    int loss = 0;        // % of the packets from the server
    bool stuck = false;  // it answered nothing for a while
    float quiet = 0;     // seconds since its last packet
    int patience = 0;    // seconds of that until the game gives up
};

class LiveSession {
public:
    explicit LiveSession(LiveOptions o);
    ~LiveSession();
    // Resolve, handshake, ask for the signon; false with error(). wait = false returns at once: step() goes on with it.
    bool start(bool wait = true);
    bool step(int maxWaitMs);  // send due moves, wait up to maxWaitMs for one packet and process it; false once ended
    double untilSend() const;  // seconds until the next move is due, below 0 = late
    double sendWait() const;   // milliseconds a move waited past its time, on average
    bool idle() const;         // the last step found no packet waiting
    void finish();             // drop the connection and close the demo
    int summary();             // prints the M1 summary; returns the process exit code
    const SvcParser& parser() const;
    bool active() const;       // signon done and world frames flowing
    std::string progress() const;  // what the signon is doing, for the screen; empty once active
    const std::string& error() const;
    int mapChanges() const;
    std::vector<std::string> takeArrivedSkins();
    void setCmd(const Usercmd& c);  // the command sent with every move from now on; an impulse or a tapped button goes out once
    void setSafeStrafe(int least);  // cl_safestrafe: commands without a strafe between two of them; the server may ask for more
    void setDelay(int add, int to);  // cl_delay_packet, cl_delay_packet_target: ms more on the ping (0 to 150), or a ping to reach (0 to 155)
    void setCopies(int more);  // cl_c2sdupe: each move goes out again this many times (0 to 3), against loss
    // A console line for the server (say, say_team, KTX commands): sent reliably once the signon is done, else dropped.
    void forward(const std::string& line);
    void follow(const float* origin);  // spectating: where the followed player is, so that the server keeps us there; null = nobody
    bool startRecord(const std::string& path);  // from now on, in the middle of a map too; false if already recording, not in yet, or no such file
    bool stopRecord();                          // false if not recording or the write failed
    bool recording() const;
    void rcon(const std::string& password, const std::string& command, bool hashed);  // the answer comes as a print
    PendingMoves pending() const;  // for the prediction
    GameSide* csqc() const;  // the server's module while it runs, else null; a new map brings another
    NetTimes net() const;
    const NetTrace& trace() const;  // packet by packet, for r_netgraph
    int acknowledged() const;  // the newest outgoing sequence the server answered
    double clock() const;      // seconds of this session: SvcParser::now's clock, read now
    std::vector<std::pair<std::string, std::string>> takeAliases();  // server "alias NAME COMMANDS" since the last call
    std::vector<std::string> takeRaceLines();  // "//ktx race ..." since the last call
    std::vector<std::string> takeEvents();  // names of serverEvent the server called since the last call
    std::vector<ServerPrint> takePrints();  // server prints since the last call (chat, frag messages), readable ASCII  // skins/NAME.pcx downloaded since the last call (names only)

private:
    std::unique_ptr<Session> s_;
};

}  // namespace qw
