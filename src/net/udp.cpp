#include "net/udp.h"

#ifdef _WIN32
#include <ws2tcpip.h>

#include <cerrno>
#include <climits>
#else
#include <arpa/inet.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>
#endif

#include <algorithm>
#include <chrono>
#include <stdexcept>

namespace qw {

#ifdef _WIN32
namespace {

struct Winsock {
    Winsock() {
        WSADATA data{};
        ready = WSAStartup(MAKEWORD(2, 2), &data) == 0;
    }

    ~Winsock() {
        if (ready) WSACleanup();
    }

    bool ready;
};

bool winsockReady() {
    static const Winsock winsock;
    return winsock.ready;
}

}  // namespace
#endif

std::string Addr::str() const {
#ifdef _WIN32
    if (!winsockReady()) throw std::runtime_error("WSAStartup() failed");
#endif
    in_addr a{};
    a.s_addr = ip;
    return std::string(inet_ntoa(a)) + ":" + std::to_string(ntohs(port));
}

std::optional<Addr> Addr::resolve(const std::string& hostport) {
#ifdef _WIN32
    if (!winsockReady()) return std::nullopt;
#endif
    std::string host = hostport, port = "27500";
    if (auto c = hostport.rfind(':'); c != std::string::npos) {
        host = hostport.substr(0, c);
        port = hostport.substr(c + 1);
    }
    addrinfo hints{}, *res = nullptr;
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_DGRAM;
    if (getaddrinfo(host.c_str(), port.c_str(), &hints, &res) != 0 || !res) return std::nullopt;
    auto* sin = reinterpret_cast<sockaddr_in*>(res->ai_addr);
    Addr a{sin->sin_addr.s_addr, sin->sin_port};
    freeaddrinfo(res);
    return a;
}

UdpSocket::UdpSocket() {
#ifdef _WIN32
    if (!winsockReady()) throw std::runtime_error("WSAStartup() failed");
    fd_ = socket(AF_INET, SOCK_DGRAM, 0);
    if (fd_ == INVALID_SOCKET) throw std::runtime_error("socket() failed");
    u_long nonblocking = 1;
    if (ioctlsocket(fd_, FIONBIO, &nonblocking) == SOCKET_ERROR) {
        closesocket(fd_);
        throw std::runtime_error("ioctlsocket() failed");
    }
#else
    fd_ = socket(AF_INET, SOCK_DGRAM, 0);
    if (fd_ < 0) throw std::runtime_error("socket() failed");
    fcntl(fd_, F_SETFL, fcntl(fd_, F_GETFL) | O_NONBLOCK);
#endif
}

bool UdpSocket::bindPort(uint16_t port) {
    sockaddr_in sin{};
    sin.sin_family = AF_INET;
    sin.sin_addr.s_addr = htonl(INADDR_ANY);
    sin.sin_port = htons(port);
    return bind(fd_, reinterpret_cast<sockaddr*>(&sin), sizeof sin) == 0;
}

uint16_t freeUdpPort() {
#ifdef _WIN32
    if (!winsockReady()) return 0;
    const SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
    if (s == INVALID_SOCKET) return 0;
    int len = sizeof(sockaddr_in);
#else
    const int s = socket(AF_INET, SOCK_DGRAM, 0);
    if (s < 0) return 0;
    socklen_t len = sizeof(sockaddr_in);
#endif
    sockaddr_in sin{};
    sin.sin_family = AF_INET;
    sin.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    auto* a = reinterpret_cast<sockaddr*>(&sin);
    const bool ok = bind(s, a, sizeof sin) == 0 && getsockname(s, a, &len) == 0;
#ifdef _WIN32
    closesocket(s);
#else
    close(s);
#endif
    return ok ? ntohs(sin.sin_port) : 0;
}

size_t Routes::choose(const std::vector<float>& means) {
    size_t best = 0;
    for (size_t i = 1; i < means.size(); i++)
        if (means[i] > 0 && (means[best] <= 0 || means[i] < means[best])) best = i;
    return best && means[0] > 0 && means[0] - means[best] < 1 ? 0 : best;
}

Routes Routes::best(UdpSocket& sock, const Addr& to, int ports, int rounds, const std::atomic<bool>& cancel) {
    using Clock = std::chrono::steady_clock;
    Routes r;
    std::vector<std::unique_ptr<UdpSocket>> more;
    std::vector<UdpSocket*> all{&sock};
    for (int i = 1; i < ports; i++) all.push_back(more.emplace_back(std::make_unique<UdpSocket>()).get());
    std::vector<float> sum(all.size(), 0);
    std::vector<int> got(all.size(), 0);
    static const uint8_t kPing[] = {0xff, 0xff, 0xff, 0xff, 'k', '\n'};  // A2A_PING, answered with A2A_ACK
    std::vector<uint8_t> buf;
    Addr from;
    for (int round = 0; round <= rounds && !cancel; round++) {  // the first only wakes the way up: whoever goes first pays for that
        std::vector<Clock::time_point> sent(all.size());
        std::vector<char> waiting(all.size(), 0);
        size_t next = 0, left = all.size();
        const auto start = Clock::now();
        // One port a millisecond: all at once they would wait behind each other in the line, and that is not the way's fault.
        while (left && !cancel && Clock::now() - start < std::chrono::milliseconds(500)) {
            if (next < all.size() && Clock::now() - start >= std::chrono::milliseconds(next)) {
                sent[next] = Clock::now();
                waiting[next] = 1;
                all[next++]->send(to, kPing, sizeof kPing);
            }
            std::vector<pollfd> p(all.size());
            for (size_t i = 0; i < all.size(); i++) p[i] = {all[i]->fd_, POLLIN, 0};
#ifdef _WIN32
            if (WSAPoll(p.data(), static_cast<ULONG>(p.size()), 1) <= 0) continue;
#else
            if (poll(p.data(), p.size(), 1) <= 0) continue;
#endif
            const auto now = Clock::now();
            for (size_t i = 0; i < all.size(); i++) {
                if (!p[i].revents || !all[i]->recv(buf, from, 0) || !(from == to) || !waiting[i]) continue;
                const size_t at = buf.size() > 4 && buf[0] == 0xff ? 4 : 0;
                if (buf.size() <= at || buf[at] != 'l') continue;
                waiting[i] = 0;
                left--;
                if (!round) continue;
                got[i]++;
                sum[i] += std::chrono::duration<float, std::milli>(now - sent[i]).count();
            }
        }
        if (round == 0 && left == all.size()) return r;  // it does not answer: go on as always
    }
    std::vector<float> means(all.size(), 0);
    for (size_t i = 0; i < all.size(); i++)
        if (got[i] == rounds) means[i] = std::max(sum[i] / static_cast<float>(rounds), 0.01f), r.answered++;
    const size_t win = choose(means);
    r.before = means[0];
    r.after = means[win];
    if (win) sock.swap(*all[win]);
    return r;
}

UdpSocket::~UdpSocket() {
#ifdef _WIN32
    closesocket(fd_);
#else
    if (fd_ >= 0) close(fd_);
#endif
}

void UdpSocket::send(const Addr& to, const uint8_t* data, size_t len) {
    sockaddr_in sin{};
    sin.sin_family = AF_INET;
    sin.sin_addr.s_addr = to.ip;
    sin.sin_port = to.port;
#ifdef _WIN32
    if (len > INT_MAX) return;
    sendto(fd_, reinterpret_cast<const char*>(data), static_cast<int>(len), 0,
           reinterpret_cast<sockaddr*>(&sin), sizeof(sin));
#else
    sendto(fd_, data, len, 0, reinterpret_cast<sockaddr*>(&sin), sizeof(sin));
#endif
}

bool UdpSocket::recv(std::vector<uint8_t>& out, Addr& from, int timeoutMs) {
    pollfd p{fd_, POLLIN, 0};
#ifdef _WIN32
    if (WSAPoll(&p, 1, timeoutMs) <= 0) return false;
#else
    if (poll(&p, 1, timeoutMs) <= 0) return false;
#endif
    out.resize(65536);
    sockaddr_in sin{};
#ifdef _WIN32
    int sl = sizeof(sin);
    int n = recvfrom(fd_, reinterpret_cast<char*>(out.data()), static_cast<int>(out.size()),
                     0, reinterpret_cast<sockaddr*>(&sin), &sl);
    if (n == SOCKET_ERROR) {
        if (WSAGetLastError() == WSAEWOULDBLOCK) errno = EWOULDBLOCK;
        return false;
    }
#else
    socklen_t sl = sizeof(sin);
    ssize_t n = recvfrom(fd_, out.data(), out.size(), 0, reinterpret_cast<sockaddr*>(&sin), &sl);
    if (n < 0) return false;
#endif
    out.resize(static_cast<size_t>(n));
    from = {sin.sin_addr.s_addr, sin.sin_port};
    return true;
}

}  // namespace qw
