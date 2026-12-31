// Live spectator session (M1 signon, downloads, recording), driven step by step. See docs/modulos/app-spectate.md.
#include <mutex>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <cctype>
#include <charconv>
#include <chrono>
#include <cstdlib>
#include <cstdio>
#include <cstring>
#include <ctime>
#include <deque>
#include <future>
#include <memory>
#include <optional>
#include <random>
#include <string>
#include <utility>
#include <vector>

#include "net/browser.h"
#include "net/route.h"
#include "client/csqc_host.h"
#include "client/ezpredict.h"
#include "client/live.h"
#include "client/mouse.h"
#include "client/script.h"
#include "client/scene.h"  // playerSkinName
#include "demo/qwd.h"
#include "demo/stuff_filter.h"
#include "fs/download.h"
#include "fs/vfs.h"
#include "net/netchan.h"
#include "net/udp.h"
#include "proto/checksum.h"
#include "proto/protocol.h"
#include "proto/qwchar.h"
#include "proto/svc.h"

namespace qw {
using Clock = std::chrono::steady_clock;

namespace {

using Options = LiveOptions;
constexpr int kChunksPerPacket = 30;  // ezQuake's cl_chunksperframe default and maximum; the server drops what it cannot send

// Exactly "ip <slot> <nonce>" with decimal integers in range, nothing else.
bool realipProbe(const std::string& t) {
    if (t.rfind("ip ", 0) != 0) return false;
    const char* p = t.data() + 3;
    const char* end = t.data() + t.size();
    int slot = 0;
    long long nonce = 0;
    auto a = std::from_chars(p, end, slot);
    if (a.ec != std::errc() || a.ptr == p || slot < 0 || slot >= kMaxClients || a.ptr == end || *a.ptr != ' ') return false;
    auto b = std::from_chars(a.ptr + 1, end, nonce);
    return b.ec == std::errc() && b.ptr != a.ptr + 1 && b.ptr == end;
}

// Out-of-band text runs to the end of the datagram and may lack a NUL.
std::string oobText(const std::vector<uint8_t>& b, size_t from) {
    std::string t(b.begin() + static_cast<long>(std::min(from, b.size())), b.end());
    if (auto z = t.find('\0'); z != std::string::npos) t.resize(z);
    size_t b0 = t.find_first_not_of(" \t\r\n"), e0 = t.find_last_not_of(" \t\r\n");
    return b0 == std::string::npos ? std::string() : t.substr(b0, e0 - b0 + 1);
}

std::string hex(uint32_t v) {
    char b[16];
    std::snprintf(b, sizeof b, "0x%x", v);
    return b;
}

// Splits stuffed text into commands: by line, then by ';' outside quotes.
std::vector<std::string> splitCommands(const std::string& text) {
    std::vector<std::string> out;
    std::string cur;
    bool quoted = false;
    for (char c : text) {
        if (c == '"') quoted = !quoted;
        if (c == '\n' || (c == ';' && !quoted)) {
            if (!cur.empty()) out.push_back(cur);
            cur.clear();
            quoted = false;
            continue;
        }
        cur.push_back(c);
    }
    if (!cur.empty()) out.push_back(cur);
    return out;
}

std::string firstToken(const std::string& s, std::string* rest = nullptr) {
    size_t b = s.find_first_not_of(" \t");
    if (b == std::string::npos) return "";
    size_t e = s.find_first_of(" \t", b);
    if (rest) {
        size_t r = e == std::string::npos ? std::string::npos : s.find_first_not_of(" \t", e);
        *rest = r == std::string::npos ? "" : s.substr(r);
    }
    return s.substr(b, e == std::string::npos ? std::string::npos : e - b);
}

std::string lowerAscii(std::string s) {
    for (auto& ch : s) ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
    return s;
}

}  // namespace

class Session {
public:
    explicit Session(Options o) : opt_(std::move(o)) {}
    bool start(bool wait);      // resolve, handshake, ask for the signon; false with error(). !wait: step() goes on with it
    ~Session() { cancel_ = true; }  // joined_ goes first and waits for its thread
    bool finishStart(bool ok);
    bool step(int maxWaitMs);   // one pass: send due moves, wait up to maxWaitMs for one packet, process it
    bool idle() const { return idle_; }
    double untilSend() const { return std::chrono::duration<double>(nextSend_ - Clock::now()).count(); }
    double sendWait() const { return sends_ ? waited_ * 1000 / static_cast<double>(sends_) : 0; }
    void finish();              // drop the connection, close the demo
    int summary();              // M1 report on stdout; the exit code
    const SvcParser& parser() const { return *parser_; }
    bool active() const { return active_; }
    std::string progress() const {
        if (active_) return {};
        if (!downloading()) return haveServerdata_ ? "Joining the game..." : "Connecting to " + opt_.server + "...";
        std::string s = "Downloading " + dl_->name() + ": " + std::to_string(dl_->percent()) + "%";
        if (dl_->total() > 0) s += " of " + std::to_string(std::max<int64_t>(1, dl_->total() >> 20)) + " MB";
        return s;
    }
    const std::string& error() const { return error_; }
    int mapChanges() const { return mapChanges_; }
    std::vector<std::string> takeArrivedSkins() { return std::exchange(skinsArrived_, {}); }
    std::vector<ServerPrint> takePrints() { return std::exchange(prints_, {}); }
    std::vector<std::string> takeEvents() { return std::exchange(events_, {}); }
    std::vector<std::string> takeRaceLines() { return std::exchange(raceLines_, {}); }
    std::vector<std::pair<std::string, std::string>> takeAliases() { return std::exchange(aliases_, {}); }
    PendingMoves pending() const {
        PendingMoves m;
        m.held = cmd_;
        m.held.side = static_cast<int16_t>(SafeStrafe(strafe_).next(cmd_.side, strafeRest()));
        m.msec = opt_.msec;
        if (!chan_) return m;
        m.sequence = chan_->outgoingSequence() - 1;
        for (int q = std::max(chan_->incomingAcknowledged(), m.sequence - (kUpdateBackup - 2)); q <= m.sequence; ++q)
            m.cmds.push_back(sent_[q & kUpdateMask]);
        m.ms = std::max(0.0f, static_cast<float>(opt_.msec) + std::chrono::duration<float, std::milli>(Clock::now() - nextSend_).count());
        return m;
    }
    // kMvdLagTeleport: the server runs what we sent before we knew of the turn as if we had: so does our prediction.
    void turnSent() {
        const int ack = chan_->incomingAcknowledged(), last = chan_->outgoingSequence() - 1;
        if (last - ack >= kUpdateBackup) return;
        const float by = parser_->setAngles[1] - sent_[ack & kUpdateMask].angles[1], a = by * 3.14159265f / 180, s = std::sin(a), c = std::cos(a);
        for (int q = ack + 1; q <= last; q++) {
            Usercmd& u = sent_[q & kUpdateMask];
            if (parser_->turnKind == 2) {
                u.angles[1] = parser_->setAngles[1];
            } else {
                const float side = u.side, forward = u.forward;
                u.side = static_cast<int16_t>(side * c - forward * s);
                u.forward = static_cast<int16_t>(side * s + forward * c);
            }
            if (csqc_ && csqc_->ok()) csqc_->resent(q, u);
        }
        if (parser_->turnKind == 1) parser_->setAngles[1] = sent_[last & kUpdateMask].angles[1] + by;  // how far they turned since goes along
    }
    double clock() const { return std::chrono::duration<double>(Clock::now() - start_).count(); }
    GameSide* csqc() const { return csqc_ && csqc_->ok() ? csqc_.get() : nullptr; }
    const NetTrace& trace() const { return trace_; }
    int acknowledged() const { return chan_ ? chan_->incomingAcknowledged() : 0; }
    NetTimes net() const {
        NetTimes n;
        double sum = 0, squares = 0;
        int came = 0, lost = 0;
        for (size_t k = 0; k < std::min<size_t>(tripCount_, trips_.size()); k++) {
            if (trips_[k] < 0) { lost++; continue; }
            n.least = came ? std::min(n.least, trips_[k]) : trips_[k];
            n.most = std::max(n.most, trips_[k]);
            sum += trips_[k];
            squares += static_cast<double>(trips_[k]) * trips_[k];
            came++;
        }
        if (came) {
            n.average = static_cast<float>(sum / came);
            n.deviation = static_cast<float>(std::sqrt(std::max(0.0, squares / came - sum / came * (sum / came))));
        }
        if (came + lost) n.loss = 100 * lost / (came + lost);
        n.quiet = active_ ? std::chrono::duration<float>(Clock::now() - lastRecv_).count() : 0;
        n.patience = opt_.timeout;
        n.stuck = active_ && chan_ && chan_->outgoingSequence() - chan_->incomingAcknowledged() >= kUpdateBackup - 1;
        return n;
    }
    void setCmd(const Usercmd& c) {
        const uint8_t imp = cmd_.impulse ? cmd_.impulse : c.impulse;  // a pending impulse survives until sent
        if (cmd_.impulse && c.impulse) nextImpulse_ = c.impulse;  // and the newest one behind it: shoot, then hide the weapon
        tapped_ |= c.buttons & ~down_;  // and so does a button pressed between two sends, even if let go; one only held till now is not sent once more,
        down_ = c.buttons;               // or a short release between two jumps would never reach the server (ezQuake: in_jump.state & 3)
        cmd_ = c;
        cmd_.impulse = imp;
        cmd_.buttons |= tapped_;
    }
    uint8_t nextImpulse_ = 0;
    int copies_ = 0, safeStrafe_ = 0;
    // cl_delay_packet: what waits before it goes out or is read. In order, so a packet never passes the one before it.
    struct Waiting { Clock::time_point due; std::vector<uint8_t> bytes; };
    std::deque<Waiting> leaving_, held_;
    int delayAdd_ = 0, delayTo_ = 0;
    static void hold(std::deque<Waiting>& line, std::vector<uint8_t> bytes, double ms) {
        const auto due = Clock::now() + std::chrono::microseconds(static_cast<int64_t>(std::max(ms, 0.0) * 1000));
        line.push_back({line.empty() ? due : std::max(due, line.back().due), std::move(bytes)});
    }
    int dueIn(const std::deque<Waiting>& line, int wait) const {
        return line.empty() ? wait : std::min(wait, static_cast<int>(std::chrono::duration_cast<std::chrono::milliseconds>(line.front().due - Clock::now()).count()));
    }
    SafeStrafe strafe_;
    int strafeRest() const {
        if (!parser_ || parser_->spectator) return 0;
        const auto at = parser_->serverinfo.find("sv_safestrafe");
        return std::max(safeStrafe_, at == parser_->serverinfo.end() ? 0 : std::atoi(at->second.c_str()));
    }
    std::vector<ServerPrint> prints_;
    std::vector<std::string> events_, raceLines_;
    std::vector<std::pair<std::string, std::string>> aliases_;  // stufftext "alias NAME COMMANDS" not yet taken  // server prints (chat, frags), readable ASCII, not yet taken

    void forward(const std::string& s) { if (active_) stringCmd(s); }
    void rcon(const std::string& s) { sendOob(s); }
    void follow(const float* o) {
        following_ = o != nullptr;
        if (o) for (int k = 0; k < 3; k++) follow_[k] = o[k];
    }
    // record: a QWD from now on. A spawned client cannot ask for the signon again (the server ignores "new"), so the
    // packets of this map's signon are kept, and what changed since goes as messages made from the parser's state.
    bool startRecord(const std::string& path) {
        if (demo_ || joined_.valid()) return false;
        demo_ = std::make_unique<QwdWriter>(path);
        if (!demo_->ok()) { demo_.reset(); return false; }
        opt_.record = path;
        demoStarted_ = false;  // active: step() begins at the first frame that needs no older one (we stop asking for deltas)
        if (!active_ && haveServerdata_) {
            for (const auto& s : signon_) demo_->read(now(), s.data(), s.size());
            demoStarted_ = true;
        }
        return true;
    }
    bool stopRecord() {
        if (!demo_) return false;
        demo_->finish(now());
        const bool ok = demo_->ok();
        demo_.reset();
        demoStarted_ = false;
        return ok;
    }
    bool recording() const { return demo_ != nullptr; }

private:
    float now() const { return std::chrono::duration<float>(Clock::now() - start_).count(); }
    void log(const char* tag, const std::string& msg) { std::printf("[%8.3f] %-8s %s\n", now(), tag, msg.c_str()); std::fflush(stdout); }
    void sendOob(const std::string& s);
    void stringCmd(const std::string& s);
    bool handshake();
    void sendMove();
    void onStufftext(const std::string& text);
    void onModellistDone(int next);
    void fail(const std::string& why) { if (error_.empty()) error_ = why; }

    Options opt_;
    float follow_[3] = {0, 0, 0};
    bool following_ = false;
    Usercmd cmd_;                                // what the next move carries
    uint8_t tapped_ = 0, down_ = 0;              // buttons pressed since the last move; those down in the last frame
    std::array<double, kUpdateBackup> sentAt_{};   // when each of them left
    std::array<float, 77> trips_{};                // the last second: ms until each packet was answered, -1 = lost on its way here
    size_t tripCount_ = 0;
    std::array<Usercmd, kUpdateBackup> sent_{};  // by outgoing sequence: the three-command window of each move
    Clock::time_point start_ = Clock::now();
    UdpSocket sock_;
    Addr target_;        // the server itself; server_ is the first proxy when we go through one
    std::string prx_;    // what the proxies read: the rest of the way
    std::string route_;  // what findRoute found, for the console
    Addr server_{};
    uint16_t qport_ = 0;
    std::unique_ptr<Netchan> chan_;
    std::unique_ptr<SvcParser> parser_;
    std::unique_ptr<QwdWriter> demo_;
    Extensions offered_, announced_;
    bool active_ = false;
    bool demoStarted_ = false;
    // Downloads (only the map, during signon). chunkNumber_ is never reset, like ezQuake's
    // chunked_download_number: the server echoes it in OOB blocks so stale ones can be dropped.
    std::unique_ptr<Download> dl_;
    bool downloading() const {
        return dl_ && (dl_->state() == Download::State::Waiting || dl_->state() == Download::State::Active);
    }
    std::string downloaded_;  // last map fetched, to avoid a download loop
    std::vector<std::string> skinQueue_;
    bool csqcResolved_ = false;  // this signon knows whether it has the server's module
    std::optional<Vfs> csqcFiles_;  // what the running module reads
    std::optional<Collision> csqcWorld_;
    std::unique_ptr<GameSide> csqc_;
    void startCsqc(const std::vector<uint8_t>& module);
    bool csqcTried_ = false;  // one download per signon
    bool resolveCsqc();
    void startEzcsqc();
    void loadCsqcWorld();
    std::vector<std::string> skinsTried_;    // per map: names already queued (signon or later), so each is asked once
    std::vector<std::string> skinsArrived_;  // downloaded skins not yet taken by the client (LiveSession::takeArrivedSkins)
    // A player who joins (or changes skin) after the signon: ask for the missing skin while active, no new "begin".
    void lateSkins() {
        if (!active_ || dl_ || !opt_.skinDownloads) return;
        std::optional<Vfs> vfs;
        for (const PlayerInfo& pl : parser_->players) {
            const std::string s = playerSkinName(pl.userinfo);
            if (s.empty() || std::find(skinsTried_.begin(), skinsTried_.end(), s) != skinsTried_.end()) continue;
            skinsTried_.push_back(s);
            if (!vfs) vfs.emplace(opt_.basedir, parser_->gamedir);
            if (!vfs->read("skins/" + s + ".pcx")) skinQueue_.push_back(s);
        }
        if (!skinQueue_.empty()) nextSkin();
    }  // "skins" stage: missing skins/NAME.pcx still to ask for, then "begin"
    void nextSkin();
    bool settled_ = false;           // the session was in play when "changing" arrived
    bool reconnectPending_ = false;  // a reconnect arrived during a download (ezQuake defers it)
    bool idle_ = false;              // the last step found no packet
    bool newPending_ = false;        // "new" sent, its serverdata not yet received
    Clock::time_point reconnectDeadline_{};  // when a pending reconnect (not downloading) sends "new"
    // One "new" per signon: a second one makes the server queue two signons and drop us (overflowed).
    void requestNew() {
        if (newPending_) { log("signon", "new already requested"); return; }
        newPending_ = true;
        stringCmd("new");
    }
    int chunkNumber_ = 0;
    void onDownload(const DownloadMsg& m);
    void onOobChunk(const std::vector<uint8_t>& buf);
    bool changePending_ = false;
    bool begun_ = false;  // "begin" sent for the current serverdata
    // Leaving the active state (map change) opens one new signon window; repeats do not extend it.
    void leaveActive() {
        if (active_) {
            changePending_ = true;
            signonStart_ = Clock::now();
        }
        active_ = false;
        begun_ = false;
        haveServerdata_ = false;
    }
    bool haveServerdata_ = false;
    std::vector<std::vector<uint8_t>> signon_;  // this map's packets up to the first frame, as a demo keeps them
    bool catchUp(int sequence);
    StuffFilter stuffFilter_;  // keeps "packet" out of the demo, cbuf_svc-style
    Clock::time_point signonStart_ = Clock::now();
    std::string lastPrint_;
    bool disconnected_ = false;
    int mapChanges_ = 0;
    uint64_t packetsIn_ = 0, packetsOut_ = 0, dropsIn_ = 0;
    std::string error_;
    Clock::time_point nextSend_{}, lastRecv_{};
    double waited_ = 0;
    NetTrace trace_;
    uint64_t sends_ = 0;
    Clock::time_point nextPings_{};  // the server tells the pings only when asked
    std::vector<uint8_t> buf_;
    Addr from_{};
    std::atomic<bool> cancel_{false};
    std::future<bool> joined_;  // the handshake, on its own thread; last member, so it ends before what it uses
};

void Session::sendOob(const std::string& s) {
    std::vector<uint8_t> p{0xff, 0xff, 0xff, 0xff};
    p.insert(p.end(), s.begin(), s.end());
    sock_.send(server_, p.data(), p.size());
}

void Session::stringCmd(const std::string& s) {
    MsgWriter c;
    c.u8(clc_stringcmd);
    c.str(s);
    if (!chan_->queueReliable(c.buf)) { fail("command too long for one packet: " + s.substr(0, 40)); return; }
    log("send", s);
}

bool Session::handshake() {
    std::vector<uint8_t> buf;
    Addr from;
    std::vector<Addr> via;
    if (!opt_.proxies.empty()) {
        for (size_t at = 0; at <= opt_.proxies.size() && via.size() < 4;) {
            const size_t end = std::min(opt_.proxies.find('@', at), opt_.proxies.size());
            const auto a = Addr::resolve(opt_.proxies.substr(at, end - at));
            if (!a) { fail("cl_proxyaddr: unknown address " + opt_.proxies.substr(at, end - at)); return false; }
            via.push_back(*a);
            at = end + 1;
        }
        route_ = "Through the proxy of cl_proxyaddr";
    } else if (opt_.bestProxies) {
        static std::mutex one;
        static std::vector<Addr> known;  // for the next connections of this run
        const std::lock_guard lock(one);
        const ProxyRoute r = findProxyRoute(target_, known, kDefaultMasters, cancel_);
        via = r.via;
        char t[160];
        if (known.empty()) std::snprintf(t, sizeof t, "Proxies: none answered, going directly");
        else if (via.empty()) std::snprintf(t, sizeof t, "Proxies: the direct way is the best, %.0f ms (%d proxies asked)", r.direct, static_cast<int>(known.size()));
        else if (r.direct < 0) std::snprintf(t, sizeof t, "Proxies: %.0f ms through %s; the server does not answer directly", r.best, via[0].str().c_str());
        else std::snprintf(t, sizeof t, "Proxies: %.0f ms through %s%s, down from %.0f", r.best, via[0].str().c_str(), via.size() > 1 ? (" and " + via[1].str()).c_str() : "", r.direct);
        route_ = t;
    }
    if (!route_.empty()) log("route", route_);
    if (!via.empty()) {
        server_ = via[0];
        for (size_t i = 1; i < via.size(); i++) prx_ += via[i].str() + "@";
        prx_ += target_.str();
    }
    if (opt_.port > 0 && opt_.port < 65536) {
        const std::string t = sock_.bindPort(static_cast<uint16_t>(opt_.port)) ? "Client port " + std::to_string(opt_.port)
                                                                              : "Client port " + std::to_string(opt_.port) + " is taken by another program: using any other";
        route_ += (route_.empty() ? "" : "\n") + t;
        log("route", t);
    } else if (opt_.findRoute) {
        const Routes r = Routes::best(sock_, server_, 24, 4, cancel_);
        char t[128] = "Best route: this server does not answer pings";
        if (r.answered && r.after < r.before) std::snprintf(t, sizeof t, "Best route: %.1f ms, down from %.1f (%d ports tried)", r.after, r.before, r.answered);
        else if (r.answered && r.before <= 0) std::snprintf(t, sizeof t, "Best route: %.1f ms; the usual port was losing packets", r.after);
        else if (r.answered) std::snprintf(t, sizeof t, "Best route: %.1f ms, the usual port is as good as any (%d tried)", r.after, r.answered);
        route_ += (route_.empty() ? "" : "\n") + std::string(t);
        log("route", t);
    }
    for (int attempt = 0; attempt < 5 && !cancel_; ++attempt) {
        sendOob("getchallenge\n");
        auto until = Clock::now() + std::chrono::seconds(2);
        while (Clock::now() < until && !cancel_) {
            if (!sock_.recv(buf, from, 200) || !(from == server_) || buf.size() < 5) continue;
            if (std::memcmp(buf.data(), "\xff\xff\xff\xff", 4) != 0) continue;
            int t = buf[4];
            if (t == 'n') { log("server", oobText(buf, 5)); continue; }
            if (t != 'c') continue;
            MsgReader r(buf.data(), buf.size());
            r.skip(5);
            std::string challenge;
            try { challenge = r.str(); } catch (const BadRead&) { continue; }
            while (r.size() - r.pos() >= 8) {
                uint32_t id = static_cast<uint32_t>(r.s32()), mask = static_cast<uint32_t>(r.s32());
                if (id == kProtoFTE) offered_.fte = mask;
                else if (id == kProtoFTE2) offered_.fte2 = mask;
                else if (id == kProtoMVD1) offered_.mvd1 = mask;
            }
            announced_ = {offered_.fte & kSupported.fte, offered_.fte2 & kSupported.fte2, offered_.mvd1 & kSupported.mvd1};
            if (!opt_.chunked) announced_.fte &= ~kFteChunkedDownloads;
            if (opt_.csqc) announced_.fte |= offered_.fte & kFteCsqc;
            if (opt_.ezcsqc && offered_.fte & kFteCsqc && offered_.mvd1 & kMvdEzcsqc) announced_.fte |= kFteCsqc, announced_.mvd1 |= kMvdEzcsqc;
            log("ext", "offered   FTEX=" + hex(offered_.fte) + " FTE2=" + hex(offered_.fte2) + " MVD1=" + hex(offered_.mvd1));
            log("ext", "announced FTEX=" + hex(announced_.fte) + " FTE2=" + hex(announced_.fte2) + " MVD1=" + hex(announced_.mvd1));

            std::string userinfo = "\\name\\" + opt_.name + "\\spectator\\" + (!opt_.spectator ? "0" : opt_.password.empty() || opt_.password == "0" ? "1" : opt_.password) + "\\rate\\" + std::to_string(opt_.rate) + "\\msg\\1\\*z_ext\\" +
                                   std::to_string(kClientZExt);
            if (const std::string s = safeSkinName(opt_.skin); !s.empty()) userinfo += "\\skin\\" + s;
            if (!opt_.team.empty()) userinfo += "\\team\\" + opt_.team;
            userinfo += opt_.info;
            if (!prx_.empty()) userinfo += "\\prx\\" + prx_;
            userinfo += "\\topcolor\\" + std::to_string(opt_.topColor) + "\\bottomcolor\\" + std::to_string(opt_.bottomColor);
            const Vfs vfs(opt_.basedir, "qw");  // "pmodel" and "emodel": the CRC of the models we draw; the server warns everyone when they are missing
            for (const auto& [key, file, packs] : {std::tuple{"pmodel", "progs/player.mdl", opt_.newPlayers}, std::tuple{"emodel", "progs/eyes.mdl", false}})
                if (const auto b = vfs.read(file, packs)) userinfo += std::string("\\") + key + "\\" + std::to_string(crcBlock(b->data(), b->size()));
            std::string pkt = "connect " + std::to_string(kProtocolVersion) + " " + std::to_string(qport_) + " " +
                              challenge + " \"" + userinfo + "\"\n";
            if (announced_.fte) pkt += hex(kProtoFTE) + " " + hex(announced_.fte) + "\n";
            if (announced_.fte2) pkt += hex(kProtoFTE2) + " " + hex(announced_.fte2) + "\n";
            if (announced_.mvd1) pkt += hex(kProtoMVD1) + " " + hex(announced_.mvd1) + "\n";
            sendOob(pkt);

            auto until2 = Clock::now() + std::chrono::seconds(3);
            while (Clock::now() < until2 && !cancel_) {
                if (!sock_.recv(buf, from, 200) || !(from == server_) || buf.size() < 5) continue;
                if (std::memcmp(buf.data(), "\xff\xff\xff\xff", 4) != 0) continue;
                if (buf[4] == 'j') { log("signon", "connection accepted"); return true; }
                if (buf[4] == 'n') {
                    std::string why = oobText(buf, 5);
                    log("server", why);
                    if (why.find("connecting as spectator") != std::string::npos) continue;  // full: the server lets us in to watch
                    if (why.find("server is full") != std::string::npos) fail(opt_.spectator ? "this server has no room for spectators" : "the server is full");
                    else fail("server refused the connection: " + why);
                    return false;
                }
            }
        }
    }
    fail("no answer from " + server_.str());
    return false;
}

bool serverEvent(const std::string& name) {
    static constexpr const char* kNames[] = {"on_admin", "on_unadmin", "on_connect", "on_connect_ctf", "on_connect_ffa", "on_enter", "on_enter_ctf", "on_enter_ffa",
        "on_matchstart", "on_matchend", "on_observe", "on_observe_ctf", "on_observe_ffa", "on_spec_enter", "on_spec_enter_ctf", "on_spec_enter_ffa", "on_spec_matchstart", "on_spec_matchend"};
    return std::find(std::begin(kNames), std::end(kNames), name) != std::end(kNames);
}

void Session::onStufftext(const std::string& text) {
    for (auto& line : splitCommands(text)) {
        std::string rest;
        std::string c = lowerAscii(firstToken(line, &rest));  // console commands are case-insensitive
        if (c == "cmd" && lowerAscii(firstToken(rest)) == "pext") {
            // The server asks again for our extensions: answer "pext <id> <mask> ..." in decimal.
            std::string reply = "pext";
            auto add = [&](uint32_t id, uint32_t mask) {
                reply += " " + std::to_string(static_cast<int32_t>(id)) + " " + std::to_string(static_cast<int32_t>(mask));
            };
            add(kProtoFTE, announced_.fte);
            add(kProtoFTE2, announced_.fte2);
            add(kProtoMVD1, announced_.mvd1);
            stringCmd(reply);
        } else if (c == "cmd" && reconnectPending_ && lowerAscii(firstToken(rest)) == "new") {
            // The server itself asks for the signon (ezQuake sends "cmd new" after PEXT): that is the
            // restart we were waiting for, so send it and stop waiting.
            reconnectPending_ = false;
            newPending_ = true;
            stringCmd(rest);
        } else if (c == "cmd" && reconnectPending_) {
            log("stuff", "(old map, reconnect pending) " + line);  // do not continue the old signon
        } else if (c == "cmd") {
            stringCmd(rest);
        } else if (c == "packet") {
            // packet <host:port> "<text>": out-of-band reply the server uses to learn our real IP.
            std::string text;
            std::string where = firstToken(rest, &text);
            if (text.size() >= 2 && text.front() == '"' && text.back() == '"') text = text.substr(1, text.size() - 2);
            // Only the realip probe, and only to the server's port: a server must not
            // be able to make us send arbitrary datagrams to arbitrary hosts.
            // Only the realip probe ("ip <slot> <nonce>"), only during signon, and always to the
            // endpoint we are connected to, whatever address the server names: a server must not be
            // able to make us send datagrams to other hosts.
            if (realipProbe(text) && !active_) {
                std::vector<uint8_t> p{0xff, 0xff, 0xff, 0xff};
                p.insert(p.end(), text.begin(), text.end());
                sock_.send(target_, p.data(), p.size());  // directly: a proxy would hide who we are
                log("send", "packet " + target_.str() + " \"" + text + "\" (server named " + where + ")");
            } else {
                log("stuff", "(refused) " + line);
            }
        } else if (c == "skins" && reconnectPending_) {
            log("stuff", "(old map, reconnect pending) " + line);
        } else if (c == "skins") {
            // QW Skin_NextDownload: ask for the players' skins we lack, one at a time, then begin
            skinQueue_.clear();
            skinsTried_.clear();
            Vfs vfs(opt_.basedir, parser_->gamedir);
            for (const PlayerInfo& pl : parser_->players) {
                if (!opt_.skinDownloads) break;
                const std::string s = playerSkinName(pl.userinfo);
                if (s.empty() || std::find(skinsTried_.begin(), skinsTried_.end(), s) != skinsTried_.end()) continue;
                skinsTried_.push_back(s);
                if (!vfs.read("skins/" + s + ".pcx")) skinQueue_.push_back(s);
            }
            nextSkin();
        } else if (c == "reconnect" && downloading()) {
            // ezQuake CL_Reconnect_f: no map change while downloading. Sending "new" now makes the
            // server queue the new signon on top of pending download data and drop us (overflowed).
            // The download finishes, prespawn carries the old servercount and the server restarts the signon.
            log("signon", "reconnect deferred: download in progress");
            reconnectPending_ = true;
        } else if (c == "changing" && downloading()) {
            log("signon", "changing ignored: download in progress");  // ezQuake CL_Changing_f
        } else if (c == "reconnect") {
            // Any signon command we sent with the old servercount (soundlist, modellist, prespawn,
            // spawn, begin) makes the server restart the signon by itself (sv_user.c Cmd_New_f calls),
            // and an explicit "new" on top would queue two signons. So wait briefly: a serverdata
            // settles it; if none comes, send "new" (deadline checked in the main loop).
            // ponytail: fixed wait, ~1.5 s covers a 225 ms route; derive from measured RTT if needed.
            log("signon", "server asked to reconnect (map change)");
            const bool idle = active_ || settled_;  // in play when the map changed: no such command is on its way, so ask at once
            settled_ = false;
            leaveActive();
            reconnectPending_ = true;
            reconnectDeadline_ = Clock::now() + std::chrono::milliseconds(idle ? 0 : 1500);
        } else if (c == "changing") {
            settled_ = active_;
            leaveActive();
            log("signon", "map is changing");
        } else if (c == "fullserverinfo") {
            // fullserverinfo "\\key\\value..." replaces the serverinfo (ezQuake CL_FullServerinfo_f).
            parser_->setServerinfo(rest);
            log("stuff", line);
        } else if (c == "//tinfo") {
            parser_->readTeamInfo(line);
        } else if (c == "//wps") {
            parser_->readWeaponStats(line);
        } else if (c == "//qul") {
            parser_->readQtvUser(line);
        } else if (c == "//spi") {
            parser_->readSpectatorInfo(line);
        } else if (c == "//ktx" && rest.rfind("di ", 0) == 0) {
            parser_->readDamageDone(line);
        } else if (c == "//ktx" && rest.rfind("race ", 0) == 0) {
            if (raceLines_.size() < 32) raceLines_.push_back(line);
        } else if (c == "alias" && !rest.empty()) {  // KTX: alias ready "cmd 012"... the client runs them by name
            const size_t sp = rest.find(' ');
            std::string body = sp == std::string::npos ? std::string() : rest.substr(sp + 1);
            if (body.size() >= 2 && body.front() == '"' && body.back() == '"') body = body.substr(1, body.size() - 2);
            aliases_.push_back({rest.substr(0, sp), body});
        } else if (serverEvent(c)) {
            if (events_.size() < 32) events_.push_back(c);
            log("stuff", line);
        } else if (!c.empty()) {
            log("stuff", "(ignored) " + line);
        }
    }
}

void Session::onModellistDone(int next) {
    if (next) {
        stringCmd("modellist " + std::to_string(parser_->servercount) + " " + std::to_string(next));
        return;
    }
    if (parser_->models.size() < 2) { fail("empty model list"); return; }
    const std::string& map = parser_->models[1];
    Vfs vfs(opt_.basedir, parser_->gamedir);
    auto bsp = vfs.read(map);
    if (!bsp) {
        if (downloaded_ == map) { fail("downloaded map still unreadable: " + map); return; }
        dl_ = std::make_unique<Download>(opt_.basedir, parser_->gamedir, map);
        if (dl_->state() == Download::State::Failed) { fail(dl_->error()); return; }
        log("download", "map " + map + " missing locally, asking the server");
        stringCmd("download " + map);
        return;
    }
    auto cs = mapChecksums(*bsp);
    if (!cs) { fail("bad BSP: " + map); return; }
    const std::string sum = std::to_string(static_cast<int32_t>(clientMapChecksum(map, cs->checksum2)));
    log("signon", "map " + map + " checksum " + sum);
    stringCmd("prespawn " + std::to_string(parser_->servercount) + " 0 " + sum);
}

// Looks for the module the server offers and asks for it when no local copy matches (ezQuake CSQC_Client_PreBegin:
// before "begin", so it exists when the server starts to send entities). False while the download runs.
bool Session::resolveCsqc() {
    csqcResolved_ = true;
    if (!(parser_->ext.fte & kFteCsqc)) return true;
    if (parser_->ext.mvd1 & kMvdEzcsqc) { startEzcsqc(); return true; }  // it sends no module then
    const auto offer = csqcOffer(parser_->serverinfo);
    if (!offer) return true;
    Vfs vfs(opt_.basedir, parser_->gamedir);
    for (const std::string& name : {offer->path(), offer->remote, std::string("csprogs.dat")})
        if (auto data = vfs.read(name); data && offer->matches(*data)) {
            log("csqc", "module " + name + " (" + std::to_string(offer->size) + " bytes) matches the server's");
            startCsqc(*data);
            return true;
        }
    if (csqcTried_) { stringCmd("disablecsqc"); return true; }
    csqcTried_ = true;
    csqcResolved_ = false;
    dl_ = std::make_unique<Download>(opt_.basedir, parser_->gamedir, *offer);
    if (dl_->state() == Download::State::Failed) { log("download", dl_->error()); dl_.reset(); return resolveCsqc(); }
    log("download", "CSQC module " + offer->remote + " missing locally, asking the server");
    stringCmd("download " + offer->remote);
    return false;
}

void Session::loadCsqcWorld() {
    csqcFiles_.emplace(opt_.basedir, parser_->gamedir);
    csqcWorld_.reset();
    if (parser_->models.size() > 1)
        if (const auto map = csqcFiles_->read(parser_->models[1])) csqcWorld_ = Collision::load(*map);
}

void Session::startEzcsqc() {
    loadCsqcWorld();
    auto ez = std::make_unique<EzPredictor>(*parser_, *csqcFiles_, csqcWorld_ ? &*csqcWorld_ : nullptr,
                                            opt_.cvar ? opt_.cvar : [](const std::string&) { return std::string(); });
    ez->onSetup = [this] {
        log("csqc", "the weapons of the server are here: shots are predicted");
        stringCmd("ezcsqc_ready 2");  // 2: we know the respawn count in the weapon's number
    };
    parser_->csqc = ez.get();
    csqc_ = std::move(ez);
    stringCmd("enablecsqc");
    log("csqc", "EZCSQC: our own prediction");
}

void Session::startCsqc(const std::vector<uint8_t>& module) {
    loadCsqcWorld();
    auto failed = [this](const std::string& why) {
        log("csqc", "module off: " + why);
        stringCmd("disablecsqc");
    };
    try {
        auto host = std::make_unique<CsqcHost>(module, *parser_, *csqcFiles_, csqcWorld_ ? &*csqcWorld_ : nullptr,
                                           opt_.cvar ? opt_.cvar : [](const std::string&) { return std::string(); });
        host->module().onError = failed;
        if (!host->start()) return;
        parser_->csqc = &host->module();
        csqc_ = std::move(host);
    } catch (const csqc::VmError& e) { failed(e.what()); return; }
    stringCmd("enablecsqc");
    log("csqc", "module running");
}

void Session::nextSkin() {
    while (!skinQueue_.empty()) {
        const std::string name = "skins/" + skinQueue_.front() + ".pcx";
        skinQueue_.erase(skinQueue_.begin());
        dl_ = std::make_unique<Download>(opt_.basedir, parser_->gamedir, name);
        if (dl_->state() == Download::State::Failed) { log("download", dl_->error()); dl_.reset(); continue; }
        log("download", "skin " + name + " missing locally, asking the server");
        stringCmd("download " + name);
        return;
    }
    if (active_) return;  // a late skin: the game is already running
    if (!csqcResolved_ && !resolveCsqc()) return;
    begun_ = haveServerdata_;  // only the signon of the current serverdata may go active
    stringCmd("begin " + std::to_string(parser_->servercount));
    log("signon", "begin sent");
}

void Session::onDownload(const DownloadMsg& m) {
    if (!dl_) return;  // not asked for: ignore, never write
    if (m.chunked && m.chunk < 0 && m.total >= 0 && dl_->state() == Download::State::Waiting) ++chunkNumber_;
    if (dl_->onMessage(m)) signonStart_ = Clock::now();  // only real progress keeps the signon alive
    if (dl_->wantsNextdl()) stringCmd("nextdl");
    const bool skin = dl_->name().compare(0, 6, "skins/") == 0;
    const bool optional = skin || dl_->name().compare(0, 12, "csprogsvers/") == 0;
    if (dl_->state() == Download::State::Failed && optional) {  // not fatal: the model's skin is used, or no module
        log("download", dl_->error());
        if (m.chunked) stringCmd("stopdownload");  // a transfer we refused may still be running
        dl_.reset();
        if (reconnectPending_) requestNew();
        else nextSkin();
    } else if (dl_->state() == Download::State::Failed) {
        fail("download: " + dl_->error());
        dl_.reset();
    } else if (dl_->state() == Download::State::Done) {
        log("download", dl_->name() + " done");
        if (m.chunked) {
            // MVDSV and ezquakesv take "nextdl -1" as completion; "stopdownload" would clear their demo queue.
            std::string v = parser_->serverinfo.count("*version") ? parser_->serverinfo["*version"] : "";
            bool q = v.find("MVDSV") != std::string::npos || v.rfind("EZQUAKE ", 0) == 0;
            stringCmd(q ? "nextdl -1 100 " + std::to_string(chunkNumber_) : std::string("stopdownload"));
        }
        if (!optional) downloaded_ = dl_->name();
        else if (skin) skinsArrived_.push_back(dl_->name().substr(6, dl_->name().size() - 10));  // skins/NAME.pcx -> NAME
        dl_.reset();
        if (optional && !reconnectPending_) nextSkin();
        else if (reconnectPending_) {
            // The map changed while we downloaded: the old signon is stale, start the new one.
            log("signon", "download done, applying the deferred reconnect");
            requestNew();
        } else {
            onModellistDone(0);  // read the map now and continue with prespawn
        }
    }
}

void Session::onOobChunk(const std::vector<uint8_t>& buf) {
    // "\xff\xff\xff\xff" 'n' "\\chunk" <long number> svc_download <body> (sv_user.c SV_NextChunkedDownload)
    // Only while a chunked transfer is running; anything else is dropped.
    if (!dl_ || dl_->state() != Download::State::Active || !(parser_->ext.fte & kFteChunkedDownloads)) return;
    if (buf.size() != 11 + 4 + 1 + 4 + kChunkSize) return;  // exactly one data block
    try {
        MsgReader r(buf.data(), buf.size());
        r.skip(11);
        if (r.s32() != chunkNumber_ || r.u8() != svc_download) return;  // stale or malformed: dropped, like ezQuake
        size_t body = r.pos();
        if (r.s32() < 0) return;  // OOB only carries data blocks, never announcements or cancels
        r.seek(body);
        parser_->parseDownload(r);
    } catch (const std::exception&) {
        // A short OOB datagram is dropped; the block is asked for again.
    }
}

void Session::sendMove() {
    MsgWriter w;
    int seq = chan_->outgoingSequence();
    w.u8(clc_move);
    size_t checksumIndex = w.size();
    w.u8(0);
    w.u8(static_cast<uint8_t>(std::clamp(net().loss, 0, 100)));  // the server shows it to everyone, on the scoreboard
    // The last three commands, each a delta on the one before (CL_SendCmd); a spectator before "begin" sends nulls.
    sent_[seq & kUpdateMask] = active_ ? cmd_ : Usercmd{};
    if (active_) sent_[seq & kUpdateMask].side = static_cast<int16_t>(strafe_.next(cmd_.side, strafeRest()));
    else strafe_ = {};
    sentAt_[static_cast<size_t>(seq & kUpdateMask)] = clock();
    if (active_ && csqc_ && csqc_->ok()) csqc_->command(seq, sent_[seq & kUpdateMask], opt_.msec, clock());
    cmd_.impulse = std::exchange(nextImpulse_, uint8_t{0});
    tapped_ = 0;
    const Usercmd null;
    const Usercmd& c0 = sent_[(seq - 2) & kUpdateMask];
    const Usercmd& c1 = sent_[(seq - 1) & kUpdateMask];
    const Usercmd& c2 = sent_[seq & kUpdateMask];
    const uint8_t ms = static_cast<uint8_t>(opt_.msec);
    writeDeltaUsercmd(w, null, c0, ms);
    writeDeltaUsercmd(w, c0, c1, ms);
    writeDeltaUsercmd(w, c1, c2, ms);
    w.buf[checksumIndex] = blockSequenceCrcByte(w.buf.data() + checksumIndex + 1, w.size() - checksumIndex - 1, seq);

    if (active_ && parser_->spectator && following_) {  // Cam_Track: what we see and hear is chosen from where we are
        w.u8(clc_tmove);
        for (float x : follow_) {
            if (parser_->ext.fte & kFteFloatCoords) { uint32_t b; std::memcpy(&b, &x, 4); for (int k = 0; k < 4; k++) w.u8(static_cast<uint8_t>(b >> (8 * k))); }
            else { const int v = static_cast<int>(x * 8); w.u8(static_cast<uint8_t>(v)); w.u8(static_cast<uint8_t>(v >> 8)); }
        }
    }

    Frame& f = parser_->frames[seq & kUpdateMask];
    // A base older than the frame ring is gone on both sides: stop asking for it (as ezQuake does).
    // Replacement deltas have no such base: the server repeats what we did not acknowledge.
    if (!(parser_->ext.fte2 & kFte2ReplacementDeltas) && parser_->validSequence && seq - parser_->validSequence >= kUpdateBackup - 1) parser_->validSequence = 0;
    // ezQuake does not ask for deltas while recording a QWD; we follow it.
    if (parser_->validSequence && active_ && !demo_) {
        w.u8(clc_delta);
        w.u8(static_cast<uint8_t>(parser_->validSequence & 0xff));
        f.deltaSequence = parser_->validSequence;
    } else {
        f.deltaSequence = -1;
    }
    if (demo_ && demoStarted_) demo_->cmd(now(), static_cast<uint8_t>(c2.msec >= 0 ? c2.msec : opt_.msec), c2);
    if (dl_ && dl_->state() == Download::State::Active) {
        // Chunk requests ride in the unreliable part, as ezQuake does (CL_SendChunkDownloadReq).
        for (int i : dl_->due(kChunksPerPacket, static_cast<int64_t>(now() * 1000))) {
            w.u8(clc_stringcmd);
            w.str("nextdl " + std::to_string(i) + " " + std::to_string(dl_->percent()) + " " + std::to_string(chunkNumber_));
        }
    }
    auto pkt = chan_->transmit(w.buf);
    const bool later = (active_ && delayAdd_ && !delayTo_) || !leaving_.empty();
    for (int i = 0; i <= copies_; i++)
        if (later) hold(leaving_, pkt, active_ && !delayTo_ ? delayAdd_ * 0.5 : 0);
        else sock_.send(server_, pkt.data(), pkt.size());  // the server drops a sequence it has seen
    ++packetsOut_;
    trace_.sent(static_cast<int>(pkt.size()), clock());
}

bool Session::start(bool wait) {
    qport_ = static_cast<uint16_t>(std::random_device{}() & 0xffff);
    chan_ = std::make_unique<Netchan>(qport_);

    SvcEvents ev;
    ev.stufftext = [this](const std::string& s) { onStufftext(s); };
    ev.print = [this](int lvl, const std::string& s) {
        const std::string t = printLine(lvl, s);
        log("print", std::to_string(lvl) + " " + t);
        if (!t.empty()) {
            lastPrint_ = t;
            if (prints_.size() < 256) prints_.push_back({lvl, t});  // ponytail: a client that never takes them keeps the first 256
        }
    };
    ev.serverdata = [this] {
        auto& p = *parser_;
        log("signon", "serverdata: gamedir '" + p.gamedir + "' level '" + p.levelname + "' servercount " +
                          std::to_string(p.servercount) + (p.spectator ? " (spectator)" : " (player!)"));
        log("ext", "effective FTEX=" + hex(p.ext.fte) + " FTE2=" + hex(p.ext.fte2) + " MVD1=" + hex(p.ext.mvd1));
        if (!p.spectator && opt_.spectator) fail("server put us in as a player, expected spectator");
        leaveActive();  // a new map, even without "changing" first
        haveServerdata_ = true;
        newPending_ = false;  // this serverdata answers the "new" in flight
        reconnectPending_ = false;
        if (dl_) log("download", "cancelled: new signon");
        dl_.reset();          // a transfer belongs to one signon (one map)
        downloaded_.clear();
        csqcResolved_ = csqcTried_ = false;
        parser_->csqc = nullptr;
        csqc_.reset();
        // Like ezQuake's QWDs, the demo starts at the packet that carries svc_serverdata;
        // the handshake before it (pext, realip probe) would stall playback.
        signon_.clear();
        stuffFilter_ = {};
        if (demo_ && !demoStarted_) {
            demoStarted_ = true;
            log("demo", "recording " + opt_.record);
        }
        stringCmd("soundlist " + std::to_string(p.servercount) + " 0");
    };
    ev.soundlistDone = [this](int next) {
        if (next) stringCmd("soundlist " + std::to_string(parser_->servercount) + " " + std::to_string(next));
        else stringCmd("modellist " + std::to_string(parser_->servercount) + " 0");
    };
    ev.modellistDone = [this](int next) { onModellistDone(next); };
    ev.download = [this](const DownloadMsg& m) { onDownload(m); };
    ev.disconnect = [this](const std::string& why) {
        log("server", "disconnect " + why);
        disconnected_ = true;
        // We never ask to leave before the end, so any disconnect is a failure; keep the server's reason.
        fail("server disconnected us" + (lastPrint_.empty() ? std::string() : ": " + lastPrint_) +
             (why.empty() ? std::string() : " (" + why + ")"));
    };
    parser_ = std::make_unique<SvcParser>(ev);

    joined_ = std::async(std::launch::async, [this] {
        const auto a = Addr::resolve(opt_.server);
        if (!a) { fail("cannot resolve the address " + opt_.server); return false; }
        server_ = target_ = *a;
        log("connect", server_.str() + " qport " + std::to_string(qport_));
        return handshake();
    });
    return !wait || finishStart(joined_.get());
}

// A recording that begins in the middle of a map: the signon as it came, then what changed since, in messages that take
// the sequence numbers just before the packet `sequence`, which follows them. False: too soon after the signon.
bool Session::catchUp(int sequence) {
    const SvcParser& p = *parser_;
    std::vector<std::vector<uint8_t>> states;
    MsgWriter w;
    const auto flush = [&](size_t room) {
        if (w.size() + room <= 1200 || !w.size()) return;
        states.push_back(std::move(w.buf));
        w.clear();
    };
    for (const auto& [k, v] : p.serverinfo) {
        flush(k.size() + v.size() + 3);
        w.u8(svc_serverinfo); w.str(k); w.str(v);
    }
    for (size_t i = 0; i < p.players.size(); i++) {
        const PlayerInfo& pl = p.players[i];
        flush(pl.userinfo.size() + 30);
        const auto slot = static_cast<uint8_t>(i);
        w.u8(svc_updateuserinfo); w.u8(slot); w.s32(pl.userid); w.str(pl.userinfo);
        if (pl.userinfo.empty()) continue;
        w.u8(svc_updatefrags); w.u8(slot); w.s16(static_cast<int16_t>(pl.frags));
        w.u8(svc_updateping); w.u8(slot); w.s16(static_cast<int16_t>(pl.ping));
        w.u8(svc_updatepl); w.u8(slot); w.u8(static_cast<uint8_t>(pl.pl));
        w.u8(svc_updateentertime); w.u8(slot); w.f32(static_cast<float>(p.now - pl.entered));
    }
    for (size_t i = 0; i < p.stats.size(); i++) {
        flush(6);
        w.u8(svc_updatestatlong); w.u8(static_cast<uint8_t>(i)); w.s32(p.stats[i]);
    }
    for (size_t i = 0; i < p.lightstyles.size(); i++) {
        flush(p.lightstyles[i].size() + 3);
        w.u8(svc_lightstyle); w.u8(static_cast<uint8_t>(i)); w.str(p.lightstyles[i]);
    }
    flush(20);
    w.u8(svc_maxspeed); w.f32(p.movevars[2]);
    w.u8(svc_entgravity); w.f32(p.movevars[9]);
    w.u8(svc_setpause); w.u8(p.paused);
    states.push_back(std::move(w.buf));

    const int first = sequence - static_cast<int>(states.size());
    int32_t last = 0;
    for (const auto& s : signon_) { int32_t n; std::memcpy(&n, s.data(), 4); last = std::max(last, n & 0x7fffffff); }
    if (signon_.empty() || first <= last) return false;
    for (const auto& s : signon_) demo_->read(now(), s.data(), s.size());
    demo_->set(now(), first - 1, chan_->outgoingSequence());
    for (size_t i = 0; i < states.size(); i++) {
        MsgWriter m;
        m.s32(first + static_cast<int>(i));
        m.s32(chan_->incomingAcknowledged());
        m.raw(states[i].data(), states[i].size());
        demo_->read(now(), m.buf.data(), m.size());
    }
    stuffFilter_ = {};
    log("demo", "recording " + opt_.record + " from the middle of the map");
    return true;
}

bool Session::finishStart(bool ok) {
    if (!ok) return false;
    if (!route_.empty()) prints_.push_back({2, route_ + "\n"});
    if (!opt_.record.empty()) {
        demo_ = std::make_unique<QwdWriter>(opt_.record);
        if (!demo_->ok()) { fail("cannot write " + opt_.record); return false; }
    }
    parser_->announced = announced_;  // the server may enable only what we announced
    signonStart_ = Clock::now();
    requestNew();

    nextSend_ = Clock::now();
    lastRecv_ = Clock::now();
    return true;
}

bool Session::step(int maxWaitMs) {
    if (joined_.valid()) {
        if (joined_.wait_for(std::chrono::milliseconds(maxWaitMs)) != std::future_status::ready) return true;
        if (!finishStart(joined_.get())) return false;
    }
    if (!error_.empty() || disconnected_) return false;
    std::vector<uint8_t>& buf = buf_;
    Addr& from = from_;
    {
        if (const double late = -untilSend(); late >= 0) {
            if (active_) waited_ += late, ++sends_;
            sendMove();
            nextSend_ += std::chrono::milliseconds(opt_.msec);
        }
        if (active_ && Clock::now() >= nextPings_) {  // Sbar_DrawScoreboard: every 2 s
            MsgWriter c;
            c.u8(clc_stringcmd);
            c.str("pings");
            chan_->queueReliable(c.buf);
            nextPings_ = Clock::now() + std::chrono::seconds(2);
        }
        if (!active_ && dl_ && csqcTried_ && !csqcResolved_ && Clock::now() - signonStart_ > std::chrono::seconds(20)) {
            log("download", "CSQC module: no progress in 20 s, going on without it");
            stringCmd("stopdownload");
            dl_.reset();
            signonStart_ = Clock::now();
            if (reconnectPending_) requestNew();
            else nextSkin();
        }
        if (!active_ && Clock::now() - signonStart_ > std::chrono::seconds(20)) {
            fail("signon did not finish in 20 s" + (lastPrint_.empty() ? std::string() : ": " + lastPrint_));
            return false;
        }
        if (reconnectPending_ && !downloading() && Clock::now() >= reconnectDeadline_) {
            log("signon", "no new serverdata from the server: sending new");
            requestNew();
            reconnectPending_ = false;
        }
        for (; !leaving_.empty() && leaving_.front().due <= Clock::now(); leaving_.pop_front())
            sock_.send(server_, leaving_.front().bytes.data(), leaving_.front().bytes.size());
        int wait = std::min(maxWaitMs, static_cast<int>(std::chrono::duration_cast<std::chrono::milliseconds>(nextSend_ - Clock::now()).count()));
        wait = dueIn(held_, dueIn(leaving_, wait));
        const bool ripe = !held_.empty() && held_.front().due <= Clock::now();
        if (ripe) {
            buf = std::move(held_.front().bytes);
            from = server_;
            held_.pop_front();
            idle_ = false;
        } else idle_ = !sock_.recv(buf, from, wait < 0 ? 0 : wait);
        if (idle_) {
            if (Clock::now() - lastRecv_ > std::chrono::seconds(opt_.timeout)) fail("timeout: nothing from the server for " + std::to_string(opt_.timeout) + " s");
            return true;
        }
        if (!(from == server_) || buf.size() < 4) return true;
        if (!ripe && ((active_ && (delayAdd_ || delayTo_) && buf.size() >= 8) || !held_.empty())) {
            uint32_t ack = 0;
            if (buf.size() >= 8) std::memcpy(&ack, buf.data() + 4, 4);
            const double trip = (clock() - sentAt_[ack & static_cast<uint32_t>(kUpdateMask)]) * 1000;
            hold(held_, buf, !active_ ? 0 : delayTo_ ? delayTo_ - trip : delayAdd_ * 0.5);
            return true;
        }
        lastRecv_ = Clock::now();
        if (std::memcmp(buf.data(), "\xff\xff\xff\xff", 4) == 0) {
            if (buf.size() > 11 && buf[4] == 'n' && std::memcmp(buf.data() + 5, "\\chunk", 6) == 0) {
                onOobChunk(buf);
            } else if (buf.size() > 5 && buf[4] == 'n') {
                lastPrint_ = oobText(buf, 5);
                log("server", lastPrint_);
                std::istringstream lines(std::string(buf.begin() + 5, buf.end()));  // rcon: several lines in one packet
                for (std::string l; std::getline(lines, l) && prints_.size() < 256;)
                    if (const std::string t = qwReadable(l.substr(0, l.find('\0'))); !t.empty()) prints_.push_back({2, t});
            }
            return true;
        }
        size_t off = 0;
        if (!chan_->process(buf.data(), buf.size(), off)) return true;
        ++packetsIn_;
        dropsIn_ += static_cast<uint64_t>(chan_->dropped());
        if (const int ack = chan_->incomingAcknowledged(); chan_->outgoingSequence() - ack < kUpdateBackup)
            trips_[tripCount_++ % trips_.size()] = static_cast<float>((clock() - sentAt_[static_cast<size_t>(ack & kUpdateMask)]) * 1000);
        MsgReader r(buf.data() + off, buf.size() - off);
        try {
            int before = parser_->validSequence;
            const uint64_t choked = parser_->choked;
            const float trip = static_cast<float>((clock() - sentAt_[static_cast<size_t>(chan_->incomingAcknowledged() & kUpdateMask)]) * 1000);
            const uint64_t full = parser_->rdResets + parser_->counts[svc_packetentities];
            parser_->now = std::chrono::duration<double>(Clock::now() - start_).count();
            if (csqc_ && csqc_->ok()) csqc_->packet(chan_->incomingAcknowledged(), parser_->now);
            const uint64_t turns = parser_->setAngleCount;
            parser_->turnKind = 0;
            parser_->parse(r, chan_->incomingSequence(), chan_->outgoingSequence());
            if (parser_->turnKind && parser_->setAngleCount != turns) turnSent();
            // a gap is a packet lost or one the server held back (choke), which it tells in this one: only the first is loss
            // Neither is the answer to a move that left together with the next one (under 77 fps): the server answers the pair once.
            int gone = std::min(chan_->dropped(), kUpdateBackup / 2), paired = 0;
            for (int k = 1; k <= gone; k++) {
                const int q = chan_->incomingSequence() - k;
                if (sentAt_[static_cast<size_t>((q + 1) & kUpdateMask)] - sentAt_[static_cast<size_t>(q & kUpdateMask)] < 0.006) paired++;
            }
            for (gone -= std::max(paired, static_cast<int>(parser_->choked - choked)); gone > 0; gone--) trips_[tripCount_++ % trips_.size()] = -1;
            if (active_) trace_.came(trip, static_cast<int>(buf.size()), chan_->dropped(), static_cast<int>(parser_->choked - choked), clock());
            // Record only packets that parsed, minus any "packet" stufftext (it must not replay). The signon's are always
            // kept, for a recording that begins later.
            const bool begins = demo_ && !demoStarted_ && active_ && parser_->rdResets + parser_->counts[svc_packetentities] != full &&
                                catchUp(chan_->incomingSequence());
            if (begins) demoStarted_ = true;
            if ((demo_ && demoStarted_) || (haveServerdata_ && !active_)) {
                // Edits in message order: stufftexts rewritten by the filter, svc_download removed
                // (ezQuake csqc aborts a classic download message in playback; it strips them too).
                struct Edit { size_t start, end; std::vector<uint8_t> with; };
                std::vector<Edit> edits;
                for (auto& st : parser_->stuffs) {
                    std::string t = stuffFilter_.feed(st.text);
                    if (stuffFilter_.overflow() && demo_) fail("demo: server stuffed more than 8 KiB without a command end");
                    if (t == st.text) continue;
                    Edit e{st.start, st.end, {}};
                    if (!t.empty()) {
                        e.with.push_back(svc_stufftext);
                        e.with.insert(e.with.end(), t.begin(), t.end());
                        e.with.push_back(0);
                    }
                    edits.push_back(std::move(e));
                }
                for (auto [b, e] : parser_->downloads) edits.push_back({b, e, {}});
                std::sort(edits.begin(), edits.end(), [](const Edit& a, const Edit& b) { return a.start < b.start; });
                std::vector<uint8_t> kept(buf.begin(), buf.begin() + static_cast<long>(off));
                size_t at = 0;
                for (auto& e : edits) {
                    kept.insert(kept.end(), buf.begin() + static_cast<long>(off + at), buf.begin() + static_cast<long>(off + e.start));
                    kept.insert(kept.end(), e.with.begin(), e.with.end());
                    at = e.end;
                }
                kept.insert(kept.end(), buf.begin() + static_cast<long>(off + at), buf.end());
                if (demo_ && demoStarted_) demo_->read(now(), kept.data(), kept.size());
                if (!active_) signon_.push_back(std::move(kept));
            }
            if (!active_ && !reconnectPending_ && begun_ && parser_->validSequence && parser_->validSequence != before) {
                active_ = true;
                if (changePending_) {
                    changePending_ = false;
                    ++mapChanges_;  // counted only once the new map is live
                }
                log("signon", "active: receiving world frames");
            }
            if (active_) opt_.spectator = parser_->spectator;  // after "join" or "observe" the next map comes in the new role
            lateSkins();
        } catch (const std::exception& e) {
            char dump[64 * 3 + 1] = {};
            size_t at = r.pos() > 16 ? r.pos() - 16 : 0;
            for (size_t i = 0; i < 48 && at + i < r.size(); ++i)
                std::snprintf(dump + i * 3, 4, "%02x ", r.data()[at + i]);
            fail(std::string("parse error: ") + e.what() + " | bytes from offset " + std::to_string(at) + ": " + dump);
        }
    }
    return error_.empty() && !disconnected_;
}

void Session::finish() {
    if (joined_.valid()) { cancel_ = true; joined_.wait(); return; }  // not in yet: nothing to leave
    if (!disconnected_) {
        MsgWriter drop;
        drop.u8(clc_stringcmd);
        drop.str("drop");
        log("send", "drop");
        for (int i = 0; i < 3; ++i) {
            auto pkt = chan_->transmit(drop.buf);
            sock_.send(server_, pkt.data(), pkt.size());
        }
    }
    if (demo_) {
        demo_->finish(now());
        if (!demo_->ok()) fail("could not write the demo file " + opt_.record);
    }
}

int Session::summary() {
    std::printf("\n== summary ==\n");
    std::printf("time %.1f s, packets in %llu, out %llu, skipped seq in %llu, map changes %d, entity flushes %llu\n", now(),
                static_cast<unsigned long long>(packetsIn_), static_cast<unsigned long long>(packetsOut_),
                static_cast<unsigned long long>(dropsIn_), mapChanges_,
                static_cast<unsigned long long>(parser_->entityFlushes));
    if (parser_->rdValid) std::printf("replacement deltas: %d entities in the last frame\n", parser_->rdLive());
    {
        // Largest |coordinate| decoded anywhere: shows whether far coordinates arrived intact.
        float m = 0;
        auto take = [&](const float* o) { for (int i = 0; i < 3; ++i) m = std::max(m, std::fabs(o[i])); };
        for (auto& e : parser_->baselines) take(e.origin);
        for (auto& f : parser_->frames) for (auto& e : f.entities) take(e.origin);
        for (auto& e : parser_->rdEntities) take(e.origin);
        for (auto& p : parser_->playerStates) take(p.origin);
        std::printf("max |coord| seen: %.1f\n", m);
    }
    std::printf("messages:");
    for (int i = 0; i < 256; ++i)
        if (parser_->counts[i]) std::printf(" %d:%llu", i, static_cast<unsigned long long>(parser_->counts[i]));
    std::printf("\n");
    bool reachedActive = active_;
    if (!error_.empty()) {
        std::printf("RESULT: FAIL (%s)\n", error_.c_str());
        return 1;
    }
    if (!reachedActive) {
        std::printf("RESULT: FAIL (never became active)\n");
        return 1;
    }
    std::printf("RESULT: OK\n");
    return 0;
}

void writeDeltaUsercmd(MsgWriter& w, const Usercmd& from, const Usercmd& to, uint8_t msec) {
    auto a16 = [](float a) { return static_cast<int16_t>(static_cast<int>(a * 65536 / 360) & 65535); };
    uint8_t bits = 0;
    if (to.angles[0] != from.angles[0]) bits |= 1;    // CM_ANGLE1
    if (to.angles[2] != from.angles[2]) bits |= 2;    // CM_ANGLE3
    if (to.forward != from.forward) bits |= 4;        // CM_FORWARD
    if (to.side != from.side) bits |= 8;              // CM_SIDE
    if (to.up != from.up) bits |= 16;                 // CM_UP
    if (to.buttons != from.buttons) bits |= 32;       // CM_BUTTONS
    if (to.impulse != from.impulse) bits |= 64;       // CM_IMPULSE
    if (to.angles[1] != from.angles[1]) bits |= 128;  // CM_ANGLE2
    w.u8(bits);
    if (bits & 1) w.s16(a16(to.angles[0]));
    if (bits & 128) w.s16(a16(to.angles[1]));
    if (bits & 2) w.s16(a16(to.angles[2]));
    if (bits & 4) w.s16(to.forward);
    if (bits & 8) w.s16(to.side);
    if (bits & 16) w.s16(to.up);
    if (bits & 32) w.u8(to.buttons);
    if (bits & 64) w.u8(to.impulse);
    w.u8(static_cast<uint8_t>(to.msec >= 0 ? std::clamp(to.msec, 0, 255) : msec));
}

void LiveSession::setCmd(const Usercmd& c) { s_->setCmd(c); }
void LiveSession::setDelay(int add, int to) { s_->delayAdd_ = std::clamp(add, 0, 150); s_->delayTo_ = std::clamp(to, 0, 155); }
void LiveSession::setSafeStrafe(int least) { s_->safeStrafe_ = std::clamp(least, 0, 100); }
void LiveSession::setCopies(int more) { s_->copies_ = std::clamp(more, 0, 3); }
void LiveSession::forward(const std::string& line) { s_->forward(line); }
void LiveSession::follow(const float* origin) { s_->follow(origin); }
bool LiveSession::startRecord(const std::string& path) { return s_->startRecord(path); }
bool LiveSession::stopRecord() { return s_->stopRecord(); }
void LiveSession::rcon(const std::string& p, const std::string& c, bool hashed) { s_->rcon(rconLine(p, c, hashed ? static_cast<uint64_t>(std::time(nullptr)) : 0) + '\0'); }  // the server reads up to a zero
bool LiveSession::recording() const { return s_->recording(); }
PendingMoves LiveSession::pending() const { return s_->pending(); }
double LiveSession::clock() const { return s_->clock(); }
GameSide* LiveSession::csqc() const { return s_->csqc(); }
int LiveSession::acknowledged() const { return s_->acknowledged(); }
NetTimes LiveSession::net() const { return s_->net(); }

Solids solidsOf(const SvcParser& p) {
    Solids s{std::vector<Collision::Physent>(1), {0}};
    auto add = [&](int number, int modelindex, const float* org) {
        if (modelindex <= 0 || static_cast<size_t>(modelindex) >= p.models.size()) return;
        const std::string& m = p.models[modelindex];
        if (m.size() < 2 || m[0] != '*') return;
        s.ents.push_back({std::atoi(m.c_str() + 1), {org[0], org[1], org[2]}});
        s.numbers.push_back(number);
    };
    if (p.validSequence)
        for (const EntityState& e : p.frames[p.validSequence & kUpdateMask].entities) add(e.number, e.modelindex, e.origin);
    if (p.rdValid)
        for (const RdEntity& e : p.rdEntities)
            if (e.number > kMaxClients) add(e.number, e.modelindex, e.origin);
    return s;
}

Movevars movevars(const SvcParser& p) {  // CL_ProcessServerInfo
    const auto& v = p.movevars;
    auto key = [&](const char* name, float none = 0) {
        const auto it = p.serverinfo.find(name);
        return it == p.serverinfo.end() || it->second.empty() ? none : std::strtof(it->second.c_str(), nullptr);
    };
    return {v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], key("pm_bunnyspeedcap"), key("pm_ktjump", p.gamedir == "fortress" ? 0.0f : 1.0f),
            key("pm_slidefix") != 0, key("pm_airstep") != 0, key("pm_pground") != 0 && (p.zext() & kZExtPfOnGround), key("pm_rampjump") != 0};
}

PmoveState pmoveState(const SvcParser& p, const PlayerState& s) {
    PmoveState m;
    for (int k = 0; k < 3; k++) { m.origin[k] = s.origin[k]; m.velocity[k] = s.velocity[k]; }
    const int code = p.zext() & kZExtPmType ? s.flags >> kPfPmcShift & kPfPmcMask : 0;
    m.type = code == 4 ? PmType::Fly : code > 1 ? PmType::None : s.flags & kPfDead ? PmType::Dead : PmType::Normal;
    m.jumpHeld = code == 1;
    m.onground = (p.zext() & kZExtPfOnGround) && (s.flags & kPfOnGround);
    return m;
}

PmoveCmd pmoveCmd(const Usercmd& u, float msec) {
    return {{u.angles[0], u.angles[1], u.angles[2]}, static_cast<float>(u.forward), static_cast<float>(u.side),
            static_cast<float>(u.up), u.buttons, u.msec >= 0 ? static_cast<float>(u.msec) : msec};
}

PmoveState predictOwn(const SvcParser& p, const Collision& c, const Solids& solids, const PendingMoves& in, WaterJumps& waterjump) {
    PmoveState st = pmoveState(p, p.playerStates[p.playernum]);
    if (in.cmds.empty()) return st;
    int seq = in.sequence - static_cast<int>(in.cmds.size()) + 1;  // the answered one
    if (!(p.zext() & kZExtPmType)) st.jumpHeld = in.cmds[0].buttons & 2;
    st.waterjumptime = waterjump[seq & kUpdateMask];
    const Movevars mv = movevars(p);
    for (size_t i = 1; i < in.cmds.size(); i++) {
        playerMove(c, solids.ents, mv, pmoveCmd(in.cmds[i], static_cast<float>(in.msec)), st);
        waterjump[++seq & kUpdateMask] = st.waterjumptime;
    }
    return st;
}
LiveSession::LiveSession(LiveOptions o) : s_(std::make_unique<Session>(std::move(o))) {}
LiveSession::~LiveSession() = default;
bool LiveSession::start(bool wait) { return s_->start(wait); }
bool LiveSession::step(int maxWaitMs) { return s_->step(maxWaitMs); }
const NetTrace& LiveSession::trace() const { return s_->trace(); }
double LiveSession::untilSend() const { return s_->untilSend(); }
double LiveSession::sendWait() const { return s_->sendWait(); }
bool LiveSession::idle() const { return s_->idle(); }
void LiveSession::finish() { s_->finish(); }
int LiveSession::summary() { return s_->summary(); }
const SvcParser& LiveSession::parser() const { return s_->parser(); }
bool LiveSession::active() const { return s_->active(); }
std::string LiveSession::progress() const { return s_->progress(); }
const std::string& LiveSession::error() const { return s_->error(); }
int LiveSession::mapChanges() const { return s_->mapChanges(); }
std::vector<std::string> LiveSession::takeArrivedSkins() { return s_->takeArrivedSkins(); }
std::vector<ServerPrint> LiveSession::takePrints() { return s_->takePrints(); }
std::vector<std::string> LiveSession::takeEvents() { return s_->takeEvents(); }
std::vector<std::string> LiveSession::takeRaceLines() { return s_->takeRaceLines(); }
std::vector<std::pair<std::string, std::string>> LiveSession::takeAliases() { return s_->takeAliases(); }

}  // namespace qw
