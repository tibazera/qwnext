// qwnext-spectate: M1 headless spectator (docs/05-especificacao-m1.md).
#include <algorithm>
#include <cmath>
#include <cctype>
#include <charconv>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <memory>
#include <optional>
#include <random>
#include <string>
#include <vector>

#include "demo/qwd.h"
#include "demo/stuff_filter.h"
#include "fs/download.h"
#include "fs/vfs.h"
#include "net/netchan.h"
#include "net/udp.h"
#include "proto/checksum.h"
#include "proto/protocol.h"
#include "proto/svc.h"

using namespace qw;
using Clock = std::chrono::steady_clock;

namespace {

constexpr int kChunksPerPacket = 5;  // ponytail: fixed; ezQuake cl_chunksperframe allows 1-30

struct Options {
    std::string server;
    std::string basedir = ".";
    std::string name = "qwnext-m1";
    std::string record;
    bool chunked = true;  // --no-chunked: do not announce FTE chunked downloads (tests the classic path)
    double duration = 1800;
    int msec = 13;  // ~77 packets per second
};

void usage() {
    std::fprintf(stderr,
                 "usage: qwnext-spectate <host:port> [--duration seconds] [--record file.qwd]\n"
                 "                       [--basedir dir] [--name name] [--no-chunked]\n");
}

std::optional<Options> parseArgs(int argc, char** argv) {
    Options o;
    for (int i = 1; i < argc; ++i) {
        std::string a = argv[i];
        auto next = [&]() -> std::optional<std::string> {
            if (i + 1 >= argc) return std::nullopt;
            return std::string(argv[++i]);
        };
        if (a == "--duration") { auto v = next(); if (!v) return std::nullopt; o.duration = std::stod(*v); }
        else if (a == "--record") { auto v = next(); if (!v) return std::nullopt; o.record = *v; }
        else if (a == "--basedir") { auto v = next(); if (!v) return std::nullopt; o.basedir = *v; }
        else if (a == "--name") { auto v = next(); if (!v) return std::nullopt; o.name = *v; }
        else if (a == "--no-chunked") o.chunked = false;
        else if (!a.empty() && a[0] != '-' && o.server.empty()) o.server = a;
        else return std::nullopt;
    }
    if (o.server.empty()) return std::nullopt;
    return o;
}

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

class Session {
public:
    explicit Session(Options o) : opt_(std::move(o)) {}
    int run();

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
    Clock::time_point start_ = Clock::now();
    UdpSocket sock_;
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
    bool reconnectPending_ = false;  // a reconnect arrived during a download (ezQuake defers it)
    bool newPending_ = false;        // "new" sent, its serverdata not yet received
    // prespawn/spawn/begin (they carry the servercount) sent, no answer yet: the next cmd/skins,
    // a serverdata or the first world frame settles it.
    bool signonCmdInFlight_ = false;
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
    StuffFilter stuffFilter_;  // keeps "packet" out of the demo, cbuf_svc-style
    Clock::time_point signonStart_ = Clock::now();
    std::string lastPrint_;
    bool disconnected_ = false;
    int mapChanges_ = 0;
    uint64_t packetsIn_ = 0, packetsOut_ = 0, dropsIn_ = 0;
    std::string error_;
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
    for (int attempt = 0; attempt < 5; ++attempt) {
        sendOob("getchallenge\n");
        auto until = Clock::now() + std::chrono::seconds(2);
        while (Clock::now() < until) {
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
            log("ext", "offered   FTEX=" + hex(offered_.fte) + " FTE2=" + hex(offered_.fte2) + " MVD1=" + hex(offered_.mvd1));
            log("ext", "announced FTEX=" + hex(announced_.fte) + " FTE2=" + hex(announced_.fte2) + " MVD1=" + hex(announced_.mvd1));

            std::string userinfo = "\\name\\" + opt_.name + "\\spectator\\1\\rate\\25000\\msg\\1\\*z_ext\\" +
                                   std::to_string(kClientZExt);
            std::string pkt = "connect " + std::to_string(kProtocolVersion) + " " + std::to_string(qport_) + " " +
                              challenge + " \"" + userinfo + "\"\n";
            if (announced_.fte) pkt += hex(kProtoFTE) + " " + hex(announced_.fte) + "\n";
            if (announced_.fte2) pkt += hex(kProtoFTE2) + " " + hex(announced_.fte2) + "\n";
            if (announced_.mvd1) pkt += hex(kProtoMVD1) + " " + hex(announced_.mvd1) + "\n";
            sendOob(pkt);

            auto until2 = Clock::now() + std::chrono::seconds(3);
            while (Clock::now() < until2) {
                if (!sock_.recv(buf, from, 200) || !(from == server_) || buf.size() < 5) continue;
                if (std::memcmp(buf.data(), "\xff\xff\xff\xff", 4) != 0) continue;
                if (buf[4] == 'j') { log("signon", "connection accepted"); return true; }
                if (buf[4] == 'n') {
                    std::string why = oobText(buf, 5);
                    log("server", why);
                    fail("server refused the connection: " + why);
                    return false;
                }
            }
        }
    }
    fail("no answer from " + server_.str());
    return false;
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
        } else if (c == "cmd" && reconnectPending_) {
            // The deferred reconnect: the server answered our prespawn for the old map, so it did not
            // restart the signon by itself. Start the new one now instead of continuing the old.
            signonCmdInFlight_ = false;
            log("signon", "applying the deferred reconnect");
            requestNew();
        } else if (c == "cmd") {
            stringCmd(rest);
            // prespawn/spawn continuations carry the servercount too: a stale one restarts the signon
            // on the server, so a reconnect while it is in flight must wait like the first prespawn.
            std::string sub = lowerAscii(firstToken(rest));
            signonCmdInFlight_ = sub == "prespawn" || sub == "spawn";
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
                sock_.send(server_, p.data(), p.size());
                log("send", "packet " + server_.str() + " \"" + text + "\" (server named " + where + ")");
            } else {
                log("stuff", "(refused) " + line);
            }
        } else if (c == "skins" && reconnectPending_) {
            signonCmdInFlight_ = false;
            log("signon", "applying the deferred reconnect");
            requestNew();
        } else if (c == "skins") {
            signonCmdInFlight_ = false;
            begun_ = haveServerdata_;  // only the signon of the current serverdata may go active
            stringCmd("begin " + std::to_string(parser_->servercount));
            signonCmdInFlight_ = true;  // begin carries the servercount as well
            log("signon", "begin sent");
        } else if (c == "reconnect" && signonCmdInFlight_) {
            // A prespawn with the old servercount is in flight. The server restarts the signon by itself
            // when it reads it (sv_user.c SV_PreSpawn_f); a "new" now would make two signons. Wait for
            // its answer: a serverdata settles it, an old-map answer applies the reconnect.
            log("signon", "reconnect deferred: signon command in flight");
            reconnectPending_ = true;
        } else if (c == "reconnect" && downloading()) {
            // ezQuake CL_Reconnect_f: no map change while downloading. Sending "new" now makes the
            // server queue the new signon on top of pending download data and drop us (overflowed).
            // The download finishes, prespawn carries the old servercount and the server restarts the signon.
            log("signon", "reconnect deferred: download in progress");
            reconnectPending_ = true;
        } else if (c == "changing" && downloading()) {
            log("signon", "changing ignored: download in progress");  // ezQuake CL_Changing_f
        } else if (c == "reconnect") {
            log("signon", "server asked to reconnect (map change)");
            leaveActive();
            requestNew();
        } else if (c == "changing") {
            leaveActive();
            log("signon", "map is changing");
        } else if (c == "fullserverinfo") {
            // fullserverinfo "\\key\\value..." replaces the serverinfo (ezQuake CL_FullServerinfo_f).
            std::string info = rest;
            if (info.size() >= 2 && info.front() == '"' && info.back() == '"') info = info.substr(1, info.size() - 2);
            parser_->serverinfo.clear();
            size_t p = 0;
            while (p < info.size() && info[p] == '\\') {
                size_t k = info.find('\\', p + 1);
                if (k == std::string::npos) break;
                size_t v = info.find('\\', k + 1);
                parser_->serverinfo[info.substr(p + 1, k - p - 1)] =
                    info.substr(k + 1, v == std::string::npos ? std::string::npos : v - k - 1);
                p = v == std::string::npos ? info.size() : v;
            }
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
    // The server accepts either checksum. ezquakesv computes checksum2 with other rules than MVDSV,
    // so we send the full one, which both agree on.
    log("signon", "map " + map + " checksum " + std::to_string(static_cast<int32_t>(cs->checksum)));
    signonCmdInFlight_ = true;
    stringCmd("prespawn " + std::to_string(parser_->servercount) + " 0 " + std::to_string(static_cast<int32_t>(cs->checksum)));
}

void Session::onDownload(const DownloadMsg& m) {
    if (!dl_) return;  // not asked for: ignore, never write
    if (m.chunked && m.chunk < 0 && m.total >= 0 && dl_->state() == Download::State::Waiting) ++chunkNumber_;
    if (dl_->onMessage(m)) signonStart_ = Clock::now();  // only real progress keeps the signon alive
    if (dl_->wantsNextdl()) stringCmd("nextdl");
    if (dl_->state() == Download::State::Failed) {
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
        downloaded_ = dl_->name();
        dl_.reset();
        if (reconnectPending_) {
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
    w.u8(0);  // packet loss percentage; ponytail: always 0, report the real value when the HUD needs it
    for (int i = 0; i < 3; ++i) {  // three null deltas: bits 0, then msec
        w.u8(0);
        w.u8(static_cast<uint8_t>(opt_.msec));
    }
    w.buf[checksumIndex] = blockSequenceCrcByte(w.buf.data() + checksumIndex + 1, w.size() - checksumIndex - 1, seq);

    Frame& f = parser_->frames[seq & kUpdateMask];
    // A base older than the frame ring is gone on both sides: stop asking for it (as ezQuake does).
    if (parser_->validSequence && seq - parser_->validSequence >= kUpdateBackup - 1) parser_->validSequence = 0;
    // ezQuake does not ask for deltas while recording a QWD; we follow it.
    if (parser_->validSequence && active_ && !demo_) {
        w.u8(clc_delta);
        w.u8(static_cast<uint8_t>(parser_->validSequence & 0xff));
        f.deltaSequence = parser_->validSequence;
    } else {
        f.deltaSequence = -1;
    }
    if (demo_ && demoStarted_) demo_->cmd(now(), static_cast<uint8_t>(opt_.msec));
    if (dl_ && dl_->state() == Download::State::Active) {
        // Chunk requests ride in the unreliable part, as ezQuake does (CL_SendChunkDownloadReq).
        for (int i : dl_->due(kChunksPerPacket, static_cast<int64_t>(now() * 1000))) {
            w.u8(clc_stringcmd);
            w.str("nextdl " + std::to_string(i) + " " + std::to_string(dl_->percent()) + " " + std::to_string(chunkNumber_));
        }
    }
    auto pkt = chan_->transmit(w.buf);
    sock_.send(server_, pkt.data(), pkt.size());
    ++packetsOut_;
}

int Session::run() {
    auto a = Addr::resolve(opt_.server);
    if (!a) { std::fprintf(stderr, "cannot resolve %s\n", opt_.server.c_str()); return 2; }
    server_ = *a;
    qport_ = static_cast<uint16_t>(std::random_device{}() & 0xffff);
    chan_ = std::make_unique<Netchan>(qport_);
    log("connect", server_.str() + " qport " + std::to_string(qport_));

    SvcEvents ev;
    ev.stufftext = [this](const std::string& s) { onStufftext(s); };
    ev.print = [this](int lvl, const std::string& s) {
        std::string t = s;
        while (!t.empty() && t.back() == '\n') t.pop_back();
        log("print", std::to_string(lvl) + " " + t);
        if (!t.empty()) lastPrint_ = t;
    };
    ev.serverdata = [this] {
        auto& p = *parser_;
        log("signon", "serverdata: gamedir '" + p.gamedir + "' level '" + p.levelname + "' servercount " +
                          std::to_string(p.servercount) + (p.spectator ? " (spectator)" : " (player!)"));
        log("ext", "effective FTEX=" + hex(p.ext.fte) + " FTE2=" + hex(p.ext.fte2) + " MVD1=" + hex(p.ext.mvd1));
        if (!p.spectator) fail("server put us in as a player, expected spectator");
        leaveActive();  // a new map, even without "changing" first
        haveServerdata_ = true;
        newPending_ = false;  // this serverdata answers the "new" in flight
        signonCmdInFlight_ = false;
        reconnectPending_ = false;
        if (dl_) log("download", "cancelled: new signon");
        dl_.reset();          // a transfer belongs to one signon (one map)
        downloaded_.clear();
        // Like ezQuake's QWDs, the demo starts at the packet that carries svc_serverdata;
        // the handshake before it (pext, realip probe) would stall playback.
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

    if (!handshake()) {
        std::fprintf(stderr, "FAIL: %s\n", error_.c_str());
        return 1;
    }
    if (!opt_.record.empty()) {
        demo_ = std::make_unique<QwdWriter>(opt_.record);
        if (!demo_->ok()) { std::fprintf(stderr, "cannot write %s\n", opt_.record.c_str()); return 2; }
    }
    parser_->announced = announced_;  // the server may enable only what we announced
    signonStart_ = Clock::now();
    requestNew();

    auto deadline = start_ + std::chrono::duration_cast<Clock::duration>(std::chrono::duration<double>(opt_.duration));
    auto nextSend = Clock::now();
    auto lastRecv = Clock::now();
    std::vector<uint8_t> buf;
    Addr from;
    while (Clock::now() < deadline && error_.empty() && !disconnected_) {
        if (Clock::now() >= nextSend) {
            sendMove();
            nextSend += std::chrono::milliseconds(opt_.msec);
        }
        if (!active_ && Clock::now() - signonStart_ > std::chrono::seconds(20)) {
            fail("signon did not finish in 20 s" + (lastPrint_.empty() ? std::string() : ": " + lastPrint_));
            break;
        }
        int wait = static_cast<int>(std::chrono::duration_cast<std::chrono::milliseconds>(nextSend - Clock::now()).count());
        if (!sock_.recv(buf, from, wait < 0 ? 0 : wait)) {
            if (Clock::now() - lastRecv > std::chrono::seconds(15)) fail("timeout: nothing from the server for 15 s");
            continue;
        }
        if (!(from == server_) || buf.size() < 4) continue;
        lastRecv = Clock::now();
        if (std::memcmp(buf.data(), "\xff\xff\xff\xff", 4) == 0) {
            if (buf.size() > 11 && buf[4] == 'n' && std::memcmp(buf.data() + 5, "\\chunk", 6) == 0) {
                onOobChunk(buf);
            } else if (buf.size() > 5 && buf[4] == 'n') {
                lastPrint_ = oobText(buf, 5);
                log("server", lastPrint_);
            }
            continue;
        }
        size_t off = 0;
        if (!chan_->process(buf.data(), buf.size(), off)) continue;
        ++packetsIn_;
        dropsIn_ += static_cast<uint64_t>(chan_->dropped());
        MsgReader r(buf.data() + off, buf.size() - off);
        try {
            int before = parser_->validSequence;
            parser_->parse(r, chan_->incomingSequence(), chan_->outgoingSequence());
            // Record only packets that parsed, minus any "packet" stufftext (it must not replay).
            if (demo_ && demoStarted_) {
                // Edits in message order: stufftexts rewritten by the filter, svc_download removed
                // (ezQuake csqc aborts a classic download message in playback; it strips them too).
                struct Edit { size_t start, end; std::vector<uint8_t> with; };
                std::vector<Edit> edits;
                for (auto& st : parser_->stuffs) {
                    std::string t = stuffFilter_.feed(st.text);
                    if (stuffFilter_.overflow()) fail("demo: server stuffed more than 8 KiB without a command end");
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
                demo_->read(now(), kept.data(), kept.size());
            }
            if (!active_ && begun_ && parser_->validSequence && parser_->validSequence != before && reconnectPending_) {
                // The old map went live while a reconnect waited: apply it instead of going active.
                signonCmdInFlight_ = false;
                log("signon", "applying the deferred reconnect");
                requestNew();
            } else if (!active_ && begun_ && parser_->validSequence && parser_->validSequence != before) {
                active_ = true;
                signonCmdInFlight_ = false;
                if (changePending_) {
                    changePending_ = false;
                    ++mapChanges_;  // counted only once the new map is live
                }
                log("signon", "active: receiving world frames");
            }
        } catch (const std::exception& e) {
            char dump[64 * 3 + 1] = {};
            size_t at = r.pos() > 16 ? r.pos() - 16 : 0;
            for (size_t i = 0; i < 48 && at + i < r.size(); ++i)
                std::snprintf(dump + i * 3, 4, "%02x ", r.data()[at + i]);
            fail(std::string("parse error: ") + e.what() + " | bytes from offset " + std::to_string(at) + ": " + dump);
        }
    }

    if (!disconnected_) {
        stringCmd("drop");
        for (int i = 0; i < 3; ++i) {
            auto pkt = chan_->transmit({});
            sock_.send(server_, pkt.data(), pkt.size());
        }
    }
    if (demo_) {
        demo_->finish(now());
        if (!demo_->ok()) fail("could not write the demo file " + opt_.record);
    }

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

}  // namespace

int main(int argc, char** argv) {
    auto o = parseArgs(argc, argv);
    if (!o) {
        usage();
        return 2;
    }
    Session s(*o);
    return s.run();
}
