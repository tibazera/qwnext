// Non-blocking IPv4 UDP socket.
#pragma once
#ifdef _WIN32
#include <winsock2.h>
#endif

#include <atomic>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace qw {

struct Addr {
    uint32_t ip = 0;     // network byte order
    uint16_t port = 0;   // network byte order
    bool operator==(const Addr&) const = default;
    std::string str() const;
    static std::optional<Addr> resolve(const std::string& hostport);
};

class UdpSocket {
public:
    UdpSocket();
    ~UdpSocket();
    UdpSocket(const UdpSocket&) = delete;
    UdpSocket& operator=(const UdpSocket&) = delete;

    bool bindPort(uint16_t port);  // before the first send: packets leave from this port; false: it is taken
    void send(const Addr& to, const uint8_t* data, size_t len);
    // Waits up to timeoutMs for a datagram. Returns false on timeout.
    bool recv(std::vector<uint8_t>& out, Addr& from, int timeoutMs);

    void swap(UdpSocket& o) { std::swap(fd_, o.fd_); }

private:
    friend struct Routes;
#ifdef _WIN32
    SOCKET fd_ = INVALID_SOCKET;
#else
    int fd_ = -1;
#endif
};

// Routers on the way share packets out among several paths by address and port: from another port of ours the same server can
// be nearer. Pings `to` from the socket given and from `ports` - 1 more, `rounds` times each, and keeps the best in `sock`.
struct Routes {
    float before = 0, after = 0;  // mean ping in ms of the first socket (0 = it lost packets) and of the one chosen
    int answered = 0;             // ports that answered every time; 0 = the server does not answer pings, and nothing changed
    static Routes best(UdpSocket& sock, const Addr& to, int ports, int rounds, const std::atomic<bool>& cancel);
    // Which to keep, by the mean of each (0 = lost packets): the first unless another gains a whole ms on it.
    static size_t choose(const std::vector<float>& means);
};

// A UDP port that is free on 127.0.0.1 now, 0 if none.
uint16_t freeUdpPort();

}  // namespace qw
