// libFuzzer target for the server message decoder (criterion A6).
// The input is a sequence of packets, each [u16 length][bytes], fed to one parser with rising
// sequence numbers, so delta frames can find valid bases from earlier packets.
#include <cstddef>
#include <cstdint>
#include <exception>

#include "proto/svc.h"

extern "C" int LLVMFuzzerTestOneInput(const uint8_t* data, size_t size) {
    qw::SvcParser p(qw::SvcEvents{});
    int seq = 1;
    size_t at = 0;
    while (at + 2 <= size) {
        size_t len = data[at] | (data[at + 1] << 8);
        at += 2;
        if (len > size - at) len = size - at;
        // Like the client: this packet answers a move that asked for the last valid frame.
        p.frames[seq & qw::kUpdateMask].deltaSequence = p.validSequence ? p.validSequence : -1;
        qw::MsgReader r(data + at, len);
        try {
            p.parse(r, seq, seq + 1);
        } catch (const std::exception&) {
            // Rejecting bad input is the expected outcome; crashes are the bugs.
        }
        at += len;
        ++seq;
    }
    return 0;
}
