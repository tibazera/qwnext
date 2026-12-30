#include "proto/checksum.h"

#include <cstring>
#include <utility>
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

std::array<uint32_t, 4> md4(const uint8_t* data, size_t len) {
    std::array<uint32_t, 4> s = {0x67452301u, 0xefcdab89u, 0x98badcfeu, 0x10325476u};
    size_t full = len / 64 * 64;
    for (size_t i = 0; i < full; i += 64) md4Block(s.data(), data + i);
    std::vector<uint8_t> tail(data + full, data + len);
    tail.push_back(0x80);
    while (tail.size() % 64 != 56) tail.push_back(0);
    uint64_t bits = static_cast<uint64_t>(len) * 8;
    for (int i = 0; i < 8; ++i) tail.push_back(static_cast<uint8_t>(bits >> (8 * i)));
    for (size_t i = 0; i < tail.size(); i += 64) md4Block(s.data(), tail.data() + i);
    return s;
}

uint32_t blockChecksum(const uint8_t* data, size_t len) {
    const auto s = md4(data, len);
    return s[0] ^ s[1] ^ s[2] ^ s[3];
}

std::string sha3Hex(const std::string& text) {
    constexpr size_t kRate = 72;  // bytes taken in between two permutations
    uint64_t a[25] = {};
    const auto rot = [](uint64_t v, int n) { return n ? v << n | v >> (64 - n) : v; };
    const auto permute = [&] {
        uint8_t lfsr = 1;
        for (int round = 0; round < 24; round++) {
            uint64_t c[5];
            for (int x = 0; x < 5; x++) c[x] = a[x] ^ a[x + 5] ^ a[x + 10] ^ a[x + 15] ^ a[x + 20];
            for (int i = 0; i < 25; i++) a[i] ^= c[(i + 4) % 5] ^ rot(c[(i + 1) % 5], 1);
            uint64_t last = a[1];
            for (int t = 0, x = 1, y = 0; t < 24; t++) {  // rho and pi in one walk
                const int next = (2 * x + 3 * y) % 5;
                x = y;
                y = next;
                last = std::exchange(a[x + 5 * y], rot(last, (t + 1) * (t + 2) / 2 % 64));
            }
            for (int y = 0; y < 25; y += 5) {
                const uint64_t row[5] = {a[y], a[y + 1], a[y + 2], a[y + 3], a[y + 4]};
                for (int x = 0; x < 5; x++) a[y + x] = row[x] ^ (~row[(x + 1) % 5] & row[(x + 2) % 5]);
            }
            for (int j = 0; j < 7; j++) {  // the round's constant, made bit by bit
                if (lfsr & 1) a[0] ^= uint64_t{1} << ((1 << j) - 1);
                lfsr = static_cast<uint8_t>(lfsr << 1 ^ (lfsr & 0x80 ? 0x71 : 0));
            }
        }
    };
    const auto put = [&](size_t at, uint8_t v) { a[at / 8] ^= uint64_t{v} << (8 * (at % 8)); };
    size_t at = 0;
    for (const char c : text) {
        put(at, static_cast<uint8_t>(c));
        if (++at == kRate) permute(), at = 0;
    }
    put(at, 0x06);
    put(kRate - 1, 0x80);
    permute();
    std::string hex;
    for (int i = 0; i < 64; i++) {
        const auto v = static_cast<unsigned>(a[i / 8] >> (8 * (i % 8))) & 0xff;
        hex += "0123456789abcdef"[v >> 4];
        hex += "0123456789abcdef"[v & 15];
    }
    return hex;
}

std::string sha1Hex(const std::string& text) {
    uint32_t h[5] = {0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0};
    std::string m = text + '\x80';
    m.append((120 - m.size() % 64) % 64, '\0');
    for (int i = 7; i >= 0; i--) m += static_cast<char>(uint64_t{text.size()} * 8 >> (8 * i));
    for (size_t at = 0; at < m.size(); at += 64) {
        uint32_t w[80];
        for (size_t i = 0; i < 16; i++) {
            w[i] = 0;
            for (size_t k = 0; k < 4; k++) w[i] = w[i] << 8 | static_cast<uint8_t>(m[at + i * 4 + k]);
        }
        for (int i = 16; i < 80; i++) w[i] = rotl(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1);
        uint32_t a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
        for (int i = 0; i < 80; i++) {
            const uint32_t f = i < 20 ? ((b & c) | (~b & d)) + 0x5a827999 : i < 40 ? (b ^ c ^ d) + 0x6ed9eba1
                             : i < 60 ? ((b & c) | (b & d) | (c & d)) + 0x8f1bbcdc : (b ^ c ^ d) + 0xca62c1d6;
            const uint32_t t = rotl(a, 5) + f + e + w[i];
            e = d, d = c, c = rotl(b, 30), b = a, a = t;
        }
        h[0] += a, h[1] += b, h[2] += c, h[3] += d, h[4] += e;
    }
    std::string hex;
    for (const uint32_t v : h)
        for (int s = 28; s >= 0; s -= 4) hex += "0123456789ABCDEF"[v >> s & 15];
    return hex;
}

std::string rconLine(const std::string& password, const std::string& command, uint64_t now) {
    std::string words;  // the server hashes the words it reads, each with a space after it: no quotes, no double spaces
    for (const char c : command) {
        const bool gap = static_cast<uint8_t>(c) <= ' ';
        if (c != '"' && !(gap && (words.empty() || words.back() == ' '))) words += gap ? ' ' : c;
    }
    if (!words.empty() && words.back() != ' ') words += ' ';
    if (!now) return "rcon " + password + " " + words;
    std::string time;  // the bytes of a time_t, the lowest first
    for (int i = 0; i < 8; i++) {
        const unsigned v = now >> (8 * i) & 0xff;
        time += "0123456789ABCDEF"[v >> 4];
        time += "0123456789ABCDEF"[v & 15];
    }
    return "rcon " + sha1Hex("rcon " + password + time + " " + words) + time + " " + words;
}

}  // namespace qw
