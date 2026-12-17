#include "demo/qwd.h"

#include <cstring>

#include "proto/msg.h"
#include "proto/protocol.h"

namespace qw {

namespace {
constexpr uint8_t dem_cmd = 0, dem_read = 1, dem_set = 2;
}

QwdWriter::QwdWriter(const std::string& path) : f_(path, std::ios::binary) {}

void QwdWriter::i32(int32_t v) {
    uint8_t b[4] = {static_cast<uint8_t>(v), static_cast<uint8_t>(v >> 8), static_cast<uint8_t>(v >> 16),
                    static_cast<uint8_t>(v >> 24)};
    f_.write(reinterpret_cast<char*>(b), 4);
}

void QwdWriter::header(float time, uint8_t type) {
    int32_t t;
    std::memcpy(&t, &time, 4);
    i32(t);
    f_.put(static_cast<char>(type));
}

void QwdWriter::set(float time, int incomingSequence, int outgoingSequence) {
    header(time, dem_set);
    i32(outgoingSequence);
    i32(incomingSequence);
}

void QwdWriter::cmd(float time, uint8_t msec) {
    header(time, dem_cmd);
    // usercmd_t as ezQuake lays it out: msec, 3 pad bytes, angles[3] float,
    // forward/side/up short, buttons, impulse (24 bytes), then viewangles[3] float.
    uint8_t c[24 + 12] = {};
    c[0] = msec;
    f_.write(reinterpret_cast<char*>(c), sizeof(c));
}

void QwdWriter::read(float time, const uint8_t* data, size_t len) {
    header(time, dem_read);
    i32(static_cast<int32_t>(len));
    f_.write(reinterpret_cast<const char*>(data), static_cast<std::streamsize>(len));
}

void QwdWriter::finish(float time) {
    MsgWriter m;
    m.s32(-1);
    m.u8(svc_disconnect);
    m.str("EndOfDemo");
    read(time, m.buf.data(), m.size());
    f_.close();
}

}  // namespace qw
