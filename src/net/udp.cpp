#include "net/udp.h"

#include <arpa/inet.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

#include <cstring>
#include <stdexcept>

namespace qw {

std::string Addr::str() const {
    in_addr a{};
    a.s_addr = ip;
    return std::string(inet_ntoa(a)) + ":" + std::to_string(ntohs(port));
}

std::optional<Addr> Addr::resolve(const std::string& hostport) {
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
    fd_ = socket(AF_INET, SOCK_DGRAM, 0);
    if (fd_ < 0) throw std::runtime_error("socket() failed");
    fcntl(fd_, F_SETFL, fcntl(fd_, F_GETFL) | O_NONBLOCK);
}

UdpSocket::~UdpSocket() {
    if (fd_ >= 0) close(fd_);
}

void UdpSocket::send(const Addr& to, const uint8_t* data, size_t len) {
    sockaddr_in sin{};
    sin.sin_family = AF_INET;
    sin.sin_addr.s_addr = to.ip;
    sin.sin_port = to.port;
    sendto(fd_, data, len, 0, reinterpret_cast<sockaddr*>(&sin), sizeof(sin));
}

bool UdpSocket::recv(std::vector<uint8_t>& out, Addr& from, int timeoutMs) {
    pollfd p{fd_, POLLIN, 0};
    if (poll(&p, 1, timeoutMs) <= 0) return false;
    out.resize(65536);
    sockaddr_in sin{};
    socklen_t sl = sizeof(sin);
    ssize_t n = recvfrom(fd_, out.data(), out.size(), 0, reinterpret_cast<sockaddr*>(&sin), &sl);
    if (n < 0) return false;
    out.resize(static_cast<size_t>(n));
    from = {sin.sin_addr.s_addr, sin.sin_port};
    return true;
}

}  // namespace qw
