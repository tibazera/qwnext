#include "demo/qwd.h"

#include <cstring>

#include "proto/msg.h"
#include "proto/protocol.h"

namespace qw {

namespace {
constexpr uint8_t dem_cmd = 0, dem_read = 1, dem_set = 2;
}

QwdWriter::QwdWriter(const std::string& path) : f_(utf8Path(path), std::ios::binary) {}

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

void QwdWriter::cmd(float time, uint8_t msec, const Usercmd& u) {
    header(time, dem_cmd);
    // usercmd_t as ezQuake lays it out: msec, 3 pad bytes, angles[3] float,
    // forward/side/up short, buttons, impulse (24 bytes), then viewangles[3] float.
    uint8_t c[24 + 12] = {};
    c[0] = msec;
    std::memcpy(c + 4, u.angles, 12);
    std::memcpy(c + 16, &u.forward, 2);
    std::memcpy(c + 18, &u.side, 2);
    std::memcpy(c + 20, &u.up, 2);
    c[22] = u.buttons;
    c[23] = u.impulse;
    std::memcpy(c + 24, u.angles, 12);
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

namespace qw {

bool QwdReader::next(QwdRecord& rec) {
    auto rd = [&](void* p, size_t n) { return static_cast<bool>(f_.read(static_cast<char*>(p), static_cast<std::streamsize>(n))); };
    auto i32 = [&](int32_t& v) {
        uint8_t b[4];
        if (!rd(b, 4)) return false;
        v = static_cast<int32_t>(b[0] | b[1] << 8 | b[2] << 16 | static_cast<uint32_t>(b[3]) << 24);
        return true;
    };
    int32_t t;
    if (!i32(t)) return false;  // clean end of file
    std::memcpy(&rec.time, &t, 4);
    if (!rd(&rec.type, 1)) { err_ = "truncated record header"; return false; }
    rec.data.clear();
    switch (rec.type) {
    case dem_cmd:
        rec.data.resize(36);
        if (!rd(rec.data.data(), 36)) { err_ = "truncated dem_cmd"; return false; }
        return true;
    case dem_read: {
        int32_t len;
        if (!i32(len) || len < 0 || len > 65536) { err_ = "bad dem_read length"; return false; }
        rec.data.resize(static_cast<size_t>(len));
        if (len && !rd(rec.data.data(), static_cast<size_t>(len))) { err_ = "truncated dem_read"; return false; }
        return true;
    }
    case dem_set:
        if (!i32(rec.outgoing) || !i32(rec.incoming)) { err_ = "truncated dem_set"; return false; }
        return true;
    default:
        err_ = "unknown record type " + std::to_string(rec.type);
        return false;
    }
}

}  // namespace qw
