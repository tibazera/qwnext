// Live spectator session: connects as a spectator, runs the signon (with map download), keeps the
// stream flowing and optionally records a QWD. Used by qwnext-spectate (headless) and the qwnext window.
#pragma once
#include <memory>
#include <string>
#include "proto/svc.h"

namespace qw {

struct LiveOptions {
    std::string server;
    std::string basedir = ".";
    std::string name = "qwnext-m1";
    std::string record;
    std::string skin;  // userinfo "skin", safe names only (playerSkinName rules); empty = none
    bool skinDownloads = true;  // ask the server for missing skins/NAME.pcx at the "skins" stage
    bool chunked = true;  // --no-chunked: do not announce FTE chunked downloads (tests the classic path)
    double duration = 1800;
    int msec = 13;  // ~77 packets per second
};

class Session;
class LiveSession {
public:
    explicit LiveSession(LiveOptions o);
    ~LiveSession();
    bool start();              // resolve, handshake, ask for the signon; false with error()
    bool step(int maxWaitMs);  // send due moves, wait up to maxWaitMs for one packet and process it; false once ended
    void finish();             // drop the connection and close the demo
    int summary();             // prints the M1 summary; returns the process exit code
    const SvcParser& parser() const;
    bool active() const;       // signon done and world frames flowing
    const std::string& error() const;
    int mapChanges() const;
    std::vector<std::string> takeArrivedSkins();
    std::vector<std::string> takePrints();  // server prints since the last call (chat, frag messages), readable ASCII  // skins/NAME.pcx downloaded since the last call (names only)

private:
    std::unique_ptr<Session> s_;
};

}  // namespace qw
