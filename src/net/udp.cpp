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
