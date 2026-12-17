#include "proto/checksum.h"

#include <cstring>
#include <vector>

#include "proto/chktbl.h"

namespace qw {

uint16_t crcBlock(const uint8_t* data, size_t len) {
    uint16_t crc = 0xffff;
    for (size_t i = 0; i < len; ++i) {
        crc ^= static_cast<uint16_t>(data[i]) << 8;
        for (int b = 0; b < 8; ++b) crc = (crc & 0x8000) ? static_cast<uint16_t>(crc << 1 ^ 0x1021) : static_cast<uint16_t>(crc << 1);
    }
    return crc;
}

uint8_t blockSequenceCrcByte(const uint8_t* base, size_t len, int sequence) {
    const uint8_t* p = kChkTbl + static_cast<unsigned>(sequence) % (sizeof(kChkTbl) - 4);
    if (len > 60) len = 60;
    uint8_t chkb[64];
    std::memcpy(chkb, base, len);
    chkb[len] = static_cast<uint8_t>((sequence & 0xff) ^ p[0]);
    chkb[len + 1] = p[1];
    chkb[len + 2] = static_cast<uint8_t>(((sequence >> 8) & 0xff) ^ p[2]);
    chkb[len + 3] = p[3];
    return static_cast<uint8_t>(crcBlock(chkb, len + 4) & 0xff);
}

// --- MD4 (RFC 1320) ---
namespace {
inline uint32_t rotl(uint32_t x, int n) { return x << n | x >> (32 - n); }

void md4Block(uint32_t s[4], const uint8_t* blk) {
    uint32_t x[16];
    for (int i = 0; i < 16; ++i)
        x[i] = blk[4 * i] | blk[4 * i + 1] << 8 | blk[4 * i + 2] << 16 | static_cast<uint32_t>(blk[4 * i + 3]) << 24;
    uint32_t a = s[0], b = s[1], c = s[2], d = s[3];
    auto F = [](uint32_t x, uint32_t y, uint32_t z) { return (x & y) | (~x & z); };
    auto G = [](uint32_t x, uint32_t y, uint32_t z) { return (x & y) | (x & z) | (y & z); };
    auto H = [](uint32_t x, uint32_t y, uint32_t z) { return x ^ y ^ z; };
    static const int r1[4] = {3, 7, 11, 19}, r2[4] = {3, 5, 9, 13}, r3[4] = {3, 9, 11, 15};
    for (int i = 0; i < 16; ++i) {
        uint32_t t = rotl(a + F(b, c, d) + x[i], r1[i % 4]);
        a = d; d = c; c = b; b = t;
    }
    static const int o2[16] = {0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15};
    for (int i = 0; i < 16; ++i) {
        uint32_t t = rotl(a + G(b, c, d) + x[o2[i]] + 0x5A827999u, r2[i % 4]);
        a = d; d = c; c = b; b = t;
    }
    static const int o3[16] = {0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15};
    for (int i = 0; i < 16; ++i) {
        uint32_t t = rotl(a + H(b, c, d) + x[o3[i]] + 0x6ED9EBA1u, r3[i % 4]);
        a = d; d = c; c = b; b = t;
    }
    s[0] += a; s[1] += b; s[2] += c; s[3] += d;
}
}  // namespace

uint32_t blockChecksum(const uint8_t* data, size_t len) {
    uint32_t s[4] = {0x67452301u, 0xefcdab89u, 0x98badcfeu, 0x10325476u};
    size_t full = len / 64 * 64;
    for (size_t i = 0; i < full; i += 64) md4Block(s, data + i);
    std::vector<uint8_t> tail(data + full, data + len);
    tail.push_back(0x80);
    while (tail.size() % 64 != 56) tail.push_back(0);
    uint64_t bits = static_cast<uint64_t>(len) * 8;
    for (int i = 0; i < 8; ++i) tail.push_back(static_cast<uint8_t>(bits >> (8 * i)));
    for (size_t i = 0; i < tail.size(); i += 64) md4Block(s, tail.data() + i);
    return s[0] ^ s[1] ^ s[2] ^ s[3];
}

}  // namespace qw
