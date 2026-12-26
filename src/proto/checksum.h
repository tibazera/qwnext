// Checksums used by the QuakeWorld protocol.
#pragma once
#include <cstddef>
#include <cstdint>
#include <array>
#include <string>

namespace qw {

// CRC-16/CCITT (init 0xffff), as CRC_Block in QuakeWorld.
uint16_t crcBlock(const uint8_t* data, size_t len);

// Checksum byte of clc_move (COM_BlockSequenceCRCByte).
uint8_t blockSequenceCrcByte(const uint8_t* base, size_t len, int sequence);

// MD4 (RFC 1320), as four little-endian words.
std::array<uint32_t, 4> md4(const uint8_t* data, size_t len);

// SHA3-512 (FIPS 202) in lower-case hex.
std::string sha3Hex(const std::string& text);

// SHA-1 (FIPS 180) in upper-case hex, as the servers write it.
std::string sha1Hex(const std::string& text);

// The packet of a remote command. now > 0: the password goes only inside a hash with the time (sv_crypt_rcon, on in MVDSV);
// 0: as plain text, for an old server.
std::string rconLine(const std::string& password, const std::string& command, uint64_t now);

// MD4 digest folded to 32 bits (Com_BlockChecksum).
uint32_t blockChecksum(const uint8_t* data, size_t len);

}  // namespace qw
