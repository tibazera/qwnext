#include "net/signin.h"

#include <algorithm>
#include <chrono>
#include <cstdint>

#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#include <bcrypt.h>
#else
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/random.h>
#include <sys/socket.h>
#include <unistd.h>
#endif

#include "client/updater.h"

namespace qw {
namespace {
#ifdef _WIN32
using Sock = SOCKET;
const Sock kNone = INVALID_SOCKET;
void shut(Sock s) { closesocket(s); }
bool network() {
    static const bool up = [] { WSADATA d{}; return WSAStartup(MAKEWORD(2, 2), &d) == 0; }();
    return up;
}
#else
using Sock = int;
const Sock kNone = -1;
void shut(Sock s) { close(s); }
bool network() { return true; }
#endif
double clock() { return std::chrono::duration<double>(std::chrono::steady_clock::now().time_since_epoch()).count(); }

bool readable(Sock s, double until, const std::function<bool()>& stop) {
    while (!stop() && clock() < until) {
#ifdef _WIN32
        fd_set set;
        FD_ZERO(&set);
        FD_SET(s, &set);
        timeval t{0, 200000};
        if (select(0, &set, nullptr, nullptr, &t) > 0) return true;
#else
        pollfd p{s, POLLIN, 0};
        if (poll(&p, 1, 200) > 0) return true;
#endif
    }
    return false;
}

std::string base64url(const uint8_t* b, size_t n) {
    static const char kSet[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    std::string o;
    uint32_t v = 0;
    int bits = 0;
    for (size_t i = 0; i < n; ++i)
        for (v = v << 8 | b[i], bits += 8; bits >= 6;) bits -= 6, o += kSet[v >> bits & 63];
    if (bits) o += kSet[v << (6 - bits) & 63];
    return o;
}

void page(Sock c, const char* status, const std::string& title, const std::string& text) {
    const std::string body = "<!doctype html><html><head><meta charset=\"utf-8\"><title>QWNext</title><style>body{margin:0;height:100vh;display:grid;place-items:center;"
                             "background:#101216;color:#e8e8ea;font:18px system-ui,sans-serif;text-align:center}h1{font-size:34px;margin:0 0 10px}p{margin:0;color:#9aa0a8}</style></head><body><div><h1>" +
                             title + "</h1><p>" + text + "</p></div></body></html>";
    const std::string all = std::string("HTTP/1.1 ") + status + "\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: " + std::to_string(body.size()) +
                            "\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n" + body;
    for (size_t at = 0; at < all.size();) {
#ifdef _WIN32
        const int n = send(c, all.data() + at, static_cast<int>(all.size() - at), 0);
#else
        const ssize_t n = send(c, all.data() + at, all.size() - at, MSG_NOSIGNAL);
#endif
        if (n <= 0) return;
        at += static_cast<size_t>(n);
    }
}
bool same(const std::string& a, const std::string& b) {  // takes as long whatever matches
    unsigned char d = a.size() != b.size();
    for (size_t i = 0; i < a.size() && i < b.size(); ++i) d |= static_cast<unsigned char>(a[i] ^ b[i]);
    return !d;
}
}  // namespace

std::string randomText() {
    uint8_t b[32];
#ifdef _WIN32
    if (BCryptGenRandom(nullptr, b, sizeof b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0) return "";
#else
    if (getrandom(b, sizeof b, 0) != static_cast<ssize_t>(sizeof b)) return "";
#endif
    return base64url(b, sizeof b);
}

std::string challengeOf(const std::string& verifier) {
    const std::string hex = sha256({verifier.begin(), verifier.end()});
    uint8_t b[32] = {};
    for (size_t i = 0; i < sizeof b && i * 2 + 1 < hex.size(); ++i) b[i] = static_cast<uint8_t>(std::stoi(hex.substr(i * 2, 2), nullptr, 16));
    return base64url(b, sizeof b);
}

std::string queryValue(const std::string& target, const std::string& key) {
    for (size_t at = target.find('?'); at != std::string::npos; at = target.find('&', at + 1)) {
        if (target.compare(at + 1, key.size() + 1, key + "=") != 0) continue;
        const size_t from = at + key.size() + 2;
        const std::string v = target.substr(from, target.find_first_of("&#", from) - from);
        std::string o;
        for (size_t i = 0; i < v.size(); ++i) {
            const auto digit = [&](size_t k) { const char c = k < v.size() ? v[k] : 'x'; return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1; };
            if (v[i] == '%' && digit(i + 1) >= 0 && digit(i + 2) >= 0) o += static_cast<char>(digit(i + 1) * 16 + digit(i + 2)), i += 2;
            else o += v[i];
        }
        return o;
    }
    return "";
}

SignInDoor::SignInDoor() {
    if (!network()) return;
    const Sock s = socket(AF_INET, SOCK_STREAM, 0);
    if (s == kNone) return;
#ifndef _WIN32
    fcntl(s, F_SETFD, FD_CLOEXEC);
#endif
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    socklen_t n = sizeof a;
    if (bind(s, reinterpret_cast<sockaddr*>(&a), sizeof a) != 0 || listen(s, 4) != 0 || getsockname(s, reinterpret_cast<sockaddr*>(&a), &n) != 0) { shut(s); return; }
    s_ = static_cast<long long>(s);
    port_ = ntohs(a.sin_port);
}
SignInDoor::~SignInDoor() { if (port_) shut(static_cast<Sock>(s_)); }

SignInDoor::Result SignInDoor::wait(const std::string& state, const std::function<bool()>& stop, double seconds) {
    const double until = clock() + seconds;
    while (port_ && !state.empty()) {
        if (!readable(static_cast<Sock>(s_), until, stop)) return {"", stop() ? "" : "timeout"};
        const Sock c = accept(static_cast<Sock>(s_), nullptr, nullptr);
        if (c == kNone) continue;
        std::string ask;
        for (const double by = std::min(until, clock() + 5); ask.size() < 8192 && ask.find("\r\n\r\n") == std::string::npos && readable(c, by, stop);) {
            char part[2048];
            const auto n = recv(c, part, sizeof part, 0);
            if (n <= 0) break;
            ask.append(part, static_cast<size_t>(n));
        }
        const std::string target = ask.starts_with("GET ") ? ask.substr(4, ask.find_first_of(" \r\n", 4) - 4) : "";
        Result r;
        if (target.substr(0, target.find('?')) != "/callback") page(c, "404 Not Found", "Not here", "");
        else if (!same(queryValue(target, "state"), state)) page(c, "400 Bad Request", "Not this sign-in", "Start again from the game.");
        else {
            r = {queryValue(target, "code"), queryValue(target, "error")};
            if (r.code.size() > 200) r.code.clear();
            if (r.code.empty() && r.error.empty()) r.error = "unknown";
            if (r.code.empty()) page(c, "200 OK", "You are not signed in", "Go back to the game to try again.");
            else page(c, "200 OK", "You are signed in", "Close this tab and go back to the game.");
        }
        shut(c);
        if (!r.code.empty() || !r.error.empty()) return r;
    }
    return {"", "unknown"};
}

}  // namespace qw
