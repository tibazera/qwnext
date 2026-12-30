#include "net/qtv.h"

#include "net/udp.h"
#include "proto/checksum.h"

#ifdef _WIN32
#include <ws2tcpip.h>
#else
#include <cerrno>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>
#endif

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <string_view>
#include <thread>
#include <utility>

namespace qw {
namespace {

#ifdef _WIN32
using Fd = SOCKET;
constexpr Fd kNone = INVALID_SOCKET;
void shut(Fd s) { closesocket(s); }
int waitFor(pollfd& p, int ms) { return WSAPoll(&p, 1, ms); }
bool again() { const int e = WSAGetLastError(); return e == WSAEWOULDBLOCK || e == WSAEINPROGRESS; }
void unblock(Fd s) { u_long on = 1; ioctlsocket(s, FIONBIO, &on); }
constexpr int kSendFlags = 0;
#else
using Fd = int;
constexpr Fd kNone = -1;
void shut(Fd s) { close(s); }
int waitFor(pollfd& p, int ms) { return poll(&p, 1, ms); }
bool again() { return errno == EAGAIN || errno == EWOULDBLOCK || errno == EINPROGRESS || errno == EINTR; }
void unblock(Fd s) { fcntl(s, F_SETFL, fcntl(s, F_GETFL) | O_NONBLOCK); }
constexpr int kSendFlags = MSG_NOSIGNAL;
#endif

constexpr const char* kLocked = "this QTV asks for a password";
constexpr size_t kMostHeader = 16 * 1024, kMostWaiting = 64 * 1024 * 1024;

}  // namespace

std::optional<QtvAddress> QtvAddress::parse(const std::string& text) {
    QtvAddress a;
    const size_t at = text.rfind('@');  // proxies can be chained: the last one is the host's
    a.host = at == std::string::npos ? text : text.substr(at + 1);
    if (at != std::string::npos) a.stream = text.substr(0, at);
    const auto plain = [](char c) { return c > ' ' && c < 127 && c != '"' && c != ';' && c != '\\'; };
    const auto host = [](char c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' || c == '-' || c == ':'; };
    if (a.host.empty() || a.host.size() > 128 || a.stream.size() > 128 || (at == 0)) return std::nullopt;
    if (!std::all_of(a.host.begin(), a.host.end(), host) || !std::all_of(a.stream.begin(), a.stream.end(), plain)) return std::nullopt;
    if (a.host.find(':') == std::string::npos) a.host += ":28000";
    return a;
}

std::optional<QtvAnswer> QtvAnswer::read(const std::vector<uint8_t>& got) {
    const std::string_view all(reinterpret_cast<const char*>(got.data()), std::min(got.size(), kMostHeader));
    constexpr std::string_view kHello = "QTVSV ";
    if (all.substr(0, kHello.size()) != kHello.substr(0, all.size())) return QtvAnswer{"this is not a QTV", 0};
    const size_t end = all.find("\n\n");
    if (end == std::string_view::npos) return got.size() >= kMostHeader ? std::optional(QtvAnswer{"this is not a QTV", 0}) : std::nullopt;
    if (std::atoi(std::string(all.substr(kHello.size(), 8)).c_str()) != 1) return QtvAnswer{"this QTV speaks another version", 0};
    QtvAnswer a{"the QTV has no such game now", end + 2};
    for (size_t i = 0; i < end;) {
        const size_t nl = std::min(all.find('\n', i), end);
        const std::string_view line = all.substr(i, nl - i);
        const size_t colon = line.find(':');
        const std::string_view key = line.substr(0, colon);
        std::string value;
        if (colon != std::string_view::npos)
            for (const char c : line.substr(colon + 1, 200))
                if (c >= ' ' && c < 127 && (c != ' ' || !value.empty())) value += c;
        if (key == "PERROR" && value.find("common auth method") != std::string::npos) return QtvAnswer{kLocked, 0};  // it has a password and we offered nothing
        if (key == "PERROR" || key == "TERROR") return QtvAnswer{"QTV: " + value, 0};
        if (key == "AUTH" && value != "NONE") a.error = kLocked, a.auth = value;
        if (key == "CHALLENGE") a.challenge = value;
        if (key == "BEGIN") { a.error.clear(); break; }
        i = nl + 1;
    }
    return a;
}

std::string QtvAnswer::reply(const std::string& password) const {
    if (challenge.size() < 8) return "";  // too short to hide anything
    const std::string both = challenge + password;
    if (auth == "SHA3_512") return sha3Hex(both);
    if (auth != "MD4") return "";
    const auto s = md4(reinterpret_cast<const uint8_t*>(both.data()), both.size());
    char hex[40];
    std::snprintf(hex, sizeof hex, "%X%X%X%X", s[0], s[1], s[2], s[3]);  // no zeros in front, as the servers write it
    return hex;
}

QtvStream::QtvStream(const QtvAddress& to, const std::string& name, const std::string& password) {
    std::thread([line = line_, to, name, password] { run(*line, to, name, password); }).detach();
}

QtvStream::~QtvStream() { line_->stop = true; }

void QtvStream::take(std::vector<uint8_t>& into) {
    const std::lock_guard lock(line_->mutex);
    into.insert(into.end(), line_->got.begin(), line_->got.end());
    line_->got.clear();
}
void QtvStream::tell(const std::string& command) {  // a length that counts itself, 1 for a command, the text and its zero
    if (command.empty() || command.size() > 1000) return;
    const size_t n = command.size() + 4;
    const std::lock_guard lock(line_->mutex);
    if (line_->out.size() < 8192) line_->out += {static_cast<char>(n & 255), static_cast<char>(n >> 8), '\x01'}, line_->out += command, line_->out += '\0';
}
bool QtvStream::over() { const std::lock_guard lock(line_->mutex); return line_->over; }
std::string QtvStream::error() { const std::lock_guard lock(line_->mutex); return line_->error; }

void QtvStream::run(Line& line, const QtvAddress& to, std::string name, const std::string& password) {
    using Clock = std::chrono::steady_clock;
    Fd s = kNone;
    const auto end = [&](const std::string& why) {
        if (s != kNone) shut(s);
        const std::lock_guard lock(line.mutex);
        line.over = true;
        line.error = why;
    };
    const auto addr = Addr::resolve(to.host);
    if (!addr) return end("cannot find " + to.host);
    s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (s == kNone) return end("no socket");
    unblock(s);
    sockaddr_in sin{};
    sin.sin_family = AF_INET;
    sin.sin_addr.s_addr = addr->ip;
    sin.sin_port = addr->port;
    if (connect(s, reinterpret_cast<sockaddr*>(&sin), sizeof sin) != 0 && !again()) return end(to.host + " does not answer");

    std::erase_if(name, [](char c) { return c == '\\' || c == '"' || c == '\n' || c == '\r'; });
    // Without ezQuake's extension line the proxy sends the whole MVD at once, with no questions in between.
    const std::string hello = "QTV\nVERSION: 1\n" + (to.stream.empty() ? std::string() : "SOURCE: " + to.stream + "\n") + "USERINFO: \\name\\" + name + "\n";
    std::string ask = hello + (password.empty() ? "\n" : "AUTH: SHA3_512\nAUTH: MD4\nAUTH: NONE\n\n");
    size_t sent = 0;
    bool begun = false, proved = false;
    std::vector<uint8_t> head;
    uint8_t buf[16384];
    auto heard = Clock::now();
    while (!line.stop) {
        if (begun && sent == ask.size()) {
            const std::lock_guard lock(line.mutex);
            ask = std::exchange(line.out, {});
            sent = 0;
        }
        pollfd p{};
        p.fd = s;
        p.events = static_cast<short>(POLLIN | (sent < ask.size() ? POLLOUT : 0));
        const int n = waitFor(p, 50);
        if (Clock::now() - heard > std::chrono::seconds(begun ? 30 : 8)) return end(begun ? "the QTV stopped sending" : to.host + " does not answer");
        if (n <= 0) continue;
        if (sent < ask.size() && p.revents & POLLOUT) {
            const auto k = send(s, ask.data() + sent, static_cast<int>(ask.size() - sent), kSendFlags);
            if (k > 0) sent += static_cast<size_t>(k);
            else if (!again()) return end(to.host + " does not answer");
        }
        if (!(p.revents & (POLLIN | POLLHUP | POLLERR))) continue;
        const auto k = recv(s, reinterpret_cast<char*>(buf), sizeof buf, 0);
        if (k < 0 && again()) continue;
        if (k <= 0) return end(begun ? "" : to.host + (sent ? " closed the connection" : " does not answer"));
        heard = Clock::now();
        const uint8_t* from = buf;
        size_t len = static_cast<size_t>(k);
        if (!begun) {
            head.insert(head.end(), buf, buf + k);
            const auto answer = QtvAnswer::read(head);
            if (!answer) continue;
            if (!answer->auth.empty() && !password.empty() && !proved) {
                const std::string proof = answer->reply(password);
                if (proof.empty()) return end("this QTV asks for the password in a way we do not speak");
                ask = hello + "AUTH: " + answer->auth + "\nPASSWORD: \"" + proof + "\"\n\n";
                sent = 0;
                proved = true;
                head.clear();
                continue;
            }
            if (!answer->error.empty()) return end(answer->error);
            begun = true;
            from = head.data() + answer->rest;
            len = head.size() - answer->rest;
        }
        const std::lock_guard lock(line.mutex);
        if (line.got.size() + len > kMostWaiting) { line.over = true; line.error = "the game stopped reading the QTV"; break; }
        line.got.insert(line.got.end(), from, from + len);
    }
    shut(s);
}

}  // namespace qw
