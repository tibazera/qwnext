#include "proto/checksum.h"
#include <iostream>
#include <vector>
int main() {
    for (size_t length : {size_t(0), size_t(3), size_t(55), size_t(56), size_t(64), size_t(100)}) {
        std::vector<uint8_t> bytes(length, 42);
        const std::string text(bytes.begin(), bytes.end());
        std::cout << qw::crcBlock(bytes.data(), bytes.size()) << ' ' << qw::blockChecksum(bytes.data(), bytes.size());
        for (int sequence : {-1, 0, 7, 1020, 65537}) std::cout << ' ' << unsigned(qw::blockSequenceCrcByte(bytes.data(), bytes.size(), sequence));
        std::cout << ' ' << qw::sha1Hex(text) << ' ' << qw::sha3Hex(text) << '\n';
    }
    std::cout << qw::rconLine("synthetic", "  status  \"now\"\n", 123456) << "<end>\n";
}
