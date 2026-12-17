// Unit checks for the M1 core. Plain asserts, no framework.
#include <cassert>
#include <cstdio>
#include <cstring>
#include <string>

#include "net/netchan.h"
#include "proto/checksum.h"
#include "proto/msg.h"
#include "proto/svc.h"

using namespace qw;

static void testCrc() {
    const char* s = "123456789";
    // CRC-16/CCITT-FALSE check value.
    assert(crcBlock(reinterpret_cast<const uint8_t*>(s), 9) == 0x29B1);
}

static void testMd4() {
    // RFC 1320 test vector: MD4("abc") = a448017aaf21d8525fc10ae87aa6729d.
    const uint8_t want[16] = {0xa4, 0x48, 0x01, 0x7a, 0xaf, 0x21, 0xd8, 0x52,
                              0x5f, 0xc1, 0x0a, 0xe8, 0x7a, 0xa6, 0x72, 0x9d};
    uint32_t w[4];
    for (int i = 0; i < 4; ++i)
        w[i] = want[4 * i] | want[4 * i + 1] << 8 | want[4 * i + 2] << 16 | static_cast<uint32_t>(want[4 * i + 3]) << 24;
    assert(blockChecksum(reinterpret_cast<const uint8_t*>("abc"), 3) == (w[0] ^ w[1] ^ w[2] ^ w[3]));
}

static void testMsgRoundTrip() {
    MsgWriter w;
    w.u8(200);
    w.s16(-1234);
    w.s32(0x12345678);
    w.f32(1.5f);
    w.str("hello");
    MsgReader r(w.buf.data(), w.size());
    assert(r.u8() == 200);
    assert(r.s16() == -1234);
    assert(r.s32() == 0x12345678);
    assert(r.f32() == 1.5f);
    assert(r.str() == "hello");
    assert(r.eof());
    bool threw = false;
    try { r.u8(); } catch (const BadRead&) { threw = true; }
    assert(threw);
}

static void testNetchanReliable() {
    Netchan c(1234);
    c.message.u8(clc_stringcmd);
    c.message.str("new");
    auto p = c.transmit({});
    MsgReader r(p.data(), p.size());
    uint32_t seq = static_cast<uint32_t>(r.s32());
    assert(seq == (1u | 0x80000000u));  // first packet carries the reliable bit
    r.s32();
    assert(r.u16() == 1234);
    assert(r.u8() == clc_stringcmd && r.str() == "new");

    // Server acks packet 1 with our reliable bit (1): reliable buffer is cleared.
    MsgWriter s;
    s.s32(1);
    s.s32(static_cast<int32_t>(1u | 0x80000000u));
    size_t off;
    assert(c.process(s.buf.data(), s.size(), off) && off == 8);
    assert(!c.process(s.buf.data(), s.size(), off));  // duplicate dropped
    auto p2 = c.transmit({});
    MsgReader r2(p2.data(), p2.size());
    assert((static_cast<uint32_t>(r2.s32()) & 0x80000000u) == 0);  // nothing to resend
}

static void testSvcBasics() {
    int stuffs = 0;
    std::string lastStuff;
    SvcEvents ev;
    ev.stufftext = [&](const std::string& s) { ++stuffs; lastStuff = s; };
    SvcParser p(ev);
    MsgWriter w;
    w.u8(svc_serverdata);
    w.s32(static_cast<int32_t>(kProtoFTE));
    w.s32(static_cast<int32_t>(kFteFloatCoords));
    w.s32(kProtocolVersion);
    w.s32(7);           // servercount
    w.str("qw");
    w.u8(128 | 3);      // spectator, slot 3
    w.str("The Dark Zone");
    for (int i = 0; i < 10; ++i) w.f32(0);
    w.u8(svc_stufftext);
    w.str("skins\n");
    w.u8(svc_spawnbaseline);  // float coords now: 4-byte coords, 2-byte angles
    w.s16(5);
    w.u8(1); w.u8(0); w.u8(0); w.u8(0);
    for (int i = 0; i < 3; ++i) { w.f32(100.0f * i); w.s16(0); }
    MsgReader r(w.buf.data(), w.size());
    p.parse(r, 1, 2);
    assert(p.servercount == 7 && p.spectator && p.playernum == 3);
    assert(p.ext.fte == kFteFloatCoords);
    assert(stuffs == 1 && lastStuff == "skins\n");
    assert(p.baselines[5].modelindex == 1 && p.baselines[5].origin[2] == 200.0f);

    // Unknown opcode must be fatal.
    uint8_t bad[] = {250};
    MsgReader rb(bad, 1);
    bool threw = false;
    try { p.parse(rb, 2, 3); } catch (const ProtocolError&) { threw = true; }
    assert(threw);
}

int main() {
    testCrc();
    testMd4();
    testMsgRoundTrip();
    testNetchanReliable();
    testSvcBasics();
    std::puts("tests: OK");
    return 0;
}
