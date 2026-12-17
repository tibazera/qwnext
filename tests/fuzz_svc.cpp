// libFuzzer target for the server message decoder (criterion A6).
#include <cstddef>
#include <cstdint>
#include <exception>

#include "proto/svc.h"

extern "C" int LLVMFuzzerTestOneInput(const uint8_t* data, size_t size) {
    qw::SvcParser p(qw::SvcEvents{});
    qw::MsgReader r(data, size);
    try {
        p.parse(r, 1, 2);
    } catch (const std::exception&) {
        // Rejecting bad input is the expected outcome; crashes are the bugs.
    }
    return 0;
}
