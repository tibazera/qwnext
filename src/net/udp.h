// Non-blocking IPv4 UDP socket (POSIX). M1 runs on Linux only.
#pragma once
#include <cstdint>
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

    void send(const Addr& to, const uint8_t* data, size_t len);
    // Waits up to timeoutMs for a datagram. Returns false on timeout.
    bool recv(std::vector<uint8_t>& out, Addr& from, int timeoutMs);

private:
    int fd_ = -1;
};

}  // namespace qw
