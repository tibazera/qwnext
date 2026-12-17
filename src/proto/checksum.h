// Checksums used by the QuakeWorld protocol.
#pragma once
#include <cstddef>
#include <cstdint>

namespace qw {

// CRC-16/CCITT (init 0xffff), as CRC_Block in QuakeWorld.
uint16_t crcBlock(const uint8_t* data, size_t len);

// Checksum byte of clc_move (COM_BlockSequenceCRCByte).
uint8_t blockSequenceCrcByte(const uint8_t* base, size_t len, int sequence);

// MD4 digest folded to 32 bits (Com_BlockChecksum).
uint32_t blockChecksum(const uint8_t* data, size_t len);

}  // namespace qw
