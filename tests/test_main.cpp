// Unit checks for the M1 core. Plain asserts, no framework.
#include <algorithm>
#include <cassert>
#include <cstdio>
#include <cstring>
#include <string>

#include "demo/stuff_filter.h"
#include "fs/vfs.h"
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
    MsgWriter cmd;
    cmd.u8(clc_stringcmd);
    cmd.str("new");
    assert(c.queueReliable(cmd.buf));
    assert(!c.queueReliable(std::vector<uint8_t>(2000, 1)));  // never fits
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

    // Loss: the server never acks the reliable; once it acks a later packet
    // without our reliable bit, the same reliable bytes are sent again.
    Netchan l(7);
    assert(l.queueReliable(cmd.buf));
    auto a1 = l.transmit({});            // seq 1, reliable
    l.transmit({});                      // seq 2
    l.transmit({});                      // seq 3
    MsgWriter ack;
    ack.s32(1);
    ack.s32(3);                          // acks seq 3 (> last reliable), bit 0: ours was lost
    assert(l.process(ack.buf.data(), ack.size(), off));
    auto a3 = l.transmit({});
    MsgReader r3(a3.data(), a3.size());
    assert(static_cast<uint32_t>(r3.s32()) & 0x80000000u);   // resent
    assert(std::equal(a1.begin() + 10, a1.end(), a3.begin() + 10));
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

static void testSafePath() {
    assert(safeRelativePath("maps/dm6.bsp"));
    assert(!safeRelativePath("../etc/passwd"));
    assert(!safeRelativePath("maps/../../x"));
    assert(!safeRelativePath("/etc/passwd"));
    assert(!safeRelativePath("c:/x"));
    assert(!safeRelativePath("maps\\dm6.bsp"));
    assert(!safeRelativePath("maps//dm6.bsp"));
}

static void testStuffFilter() {
    StuffFilter f;
    assert(f.feed("skins\n") == "skins\n");
    assert(f.feed("echo a;packet 1.2.3.4:5 \"ip 1 2\";echo b\n") == "echo a;echo b\n");
    assert(f.feed("PAC") == "");               // incomplete: held back
    assert(f.feed("KET 1.2.3.4:5 x\r\nbegin 1\n") == "begin 1\n");
    assert(f.feed("\"packet\" x\n") == "");    // quoted command name
    assert(f.feed("echo \"a;packet\" // c;packet\n") == "echo \"a;packet\" // c;packet\n");
    assert(stuffCommandName("  Packet x") == "packet");
    assert(stuffCommandName("pac\rket x") == "packet");
    assert(f.feed("pac\rket 1.2.3.4:5 x\n$cmd y\necho ok\n") == "echo ok\n");
    StuffFilter g;
    g.feed(std::string(8000, 'a'));
    assert(!g.overflow());
    g.feed(std::string(300, 'a'));
    assert(g.overflow());
}

static void testReplacementDeltas() {
    SvcParser p{SvcEvents{}};
    p.ext.fte2 = kFte2ReplacementDeltas;
    MsgWriter w;
    w.u8(svc_fte_updateentities);
    w.f32(1.5f);
    w.s16(static_cast<int16_t>(0x8000));  // reset-world marker
    w.s16(5);                              // entity 5
    w.u8(0x02 | 0x80);                     // UF_ORIGINXY | UF_EXTEND1
    w.u8(0x04);                            // UF_MODEL >> 8
    w.s16(80);                             // x = 10.0
    w.s16(-16);                            // y = -2.0
    w.u8(7);                               // model
    w.s16(0);
    MsgReader r(w.buf.data(), w.buf.size());
    p.parse(r, 10, 11);
    assert(p.rdValid && p.validSequence == 10 && p.rdLive() == 1);
    assert(p.rdEntities[5].modelindex == 7 && p.rdEntities[5].origin[0] == 10.0f && p.rdEntities[5].origin[1] == -2.0f);

    MsgWriter d;  // delta: entity 5 only changes frame; entity 9 removed (absent anyway)
    d.u8(svc_fte_updateentities);
    d.f32(1.6f);
    d.s16(5);
    d.u8(0x01);                            // UF_FRAME
    d.u8(3);
    d.s16(static_cast<int16_t>(0x8000 | 9));
    d.s16(0);
    MsgReader r2(d.buf.data(), d.buf.size());
    p.parse(r2, 11, 12);
    assert(p.rdEntities[5].frame == 3 && p.rdEntities[5].modelindex == 7 && p.rdLive() == 1);

    MsgWriter bad;  // numbers must ascend: a truncated or reordered frame is rejected, state kept
    bad.u8(svc_fte_updateentities);
    bad.f32(1.7f);
    bad.s16(6);
    bad.u8(0x01);
    bad.u8(1);
    bad.s16(5);
    bad.u8(0x01);
    bad.u8(1);
    bad.s16(0);
    MsgReader r3(bad.buf.data(), bad.buf.size());
    bool threw = false;
    try { p.parse(r3, 12, 13); } catch (const ProtocolError&) { threw = true; }
    assert(threw && p.rdEntities[5].frame == 3 && p.validSequence == 11);
}

// A bad record must be rejected; a good one must leave the reader aligned for the next svc.
static bool rejects(SvcParser& p, const MsgWriter& w) {
    MsgReader r(w.buf.data(), w.buf.size());
    try { p.parse(r, 1, 2); } catch (const ProtocolError&) { return true; }
    return false;
}

static void testLimits() {
    SvcParser p{SvcEvents{}};
    p.ext.fte2 = kFte2ReplacementDeltas;
    MsgWriter s;  // staticsound2 with a 16-bit index: 4095 is fine and aligned, 4096 is not
    s.u8(svc_fte_spawnstaticsound2); s.u8(1); s.s16(0); s.s16(0); s.s16(0); s.s16(4095); s.u8(255); s.u8(64);
    s.u8(svc_nop);
    assert(!rejects(p, s));
    MsgWriter s2;
    s2.u8(svc_fte_spawnstaticsound2); s2.u8(1); s2.s16(0); s2.s16(0); s2.s16(0); s2.s16(4096); s2.u8(255); s2.u8(64);
    assert(rejects(p, s2));
    MsgWriter l;  // soundlistshort cursor, even with an empty list
    l.u8(svc_fte_soundlistshort); l.s16(4096); l.u8(0); l.u8(0);
    assert(rejects(p, l));
    MsgWriter st;  // static entity cap
    for (int i = 0; i < SvcParser::kMaxStaticEntities; ++i) { st.u8(svc_spawnstatic); for (int k = 0; k < 4; ++k) st.u8(0); st.s16(0); st.u8(0); st.s16(0); st.u8(0); st.s16(0); st.u8(0); }
    st.u8(svc_nop);
    assert(!rejects(p, st));
    MsgWriter one;
    one.u8(svc_spawnstatic); for (int k = 0; k < 4; ++k) one.u8(0); one.s16(0); one.u8(0); one.s16(0); one.u8(0); one.s16(0); one.u8(0);
    assert(rejects(p, one));
}

int main() {
    testLimits();
    testReplacementDeltas();
    testStuffFilter();
    testSafePath();
    testCrc();
    testMd4();
    testMsgRoundTrip();
    testNetchanReliable();
    testSvcBasics();
    std::puts("tests: OK");
    return 0;
}
