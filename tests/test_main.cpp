#include "net/browser.h"
#include "client/number.h"
#include "client/arsenal.h"
#include "client/matchstrip.h"
#include "client/settings.h"
#include "client/obituary.h"
#include "client/sbar.h"
#include "client/hudedit.h"
#include "client/crosshair.h"
#include "client/minimap.h"
#include "client/fchecks.h"
#include "client/viewkick.h"
#include "client/gallery.h"
#include "client/race.h"
#include "client/video_test.h"
#include "client/control.h"
#include "client/director.h"
#include "client/mouse.h"
#include "client/match.h"
#include "client/figure.h"
#include "client/script.h"
#include "client/updater.h"
#include "client/teamplay.h"
#include "client/sound.h"
#include "client/live.h"
#include "client/motion.h"
#include "client/nettrace.h"
#include "net/route.h"
#include "client/pacing.h"
#include "app/freeze.h"
#include "render/camera.h"
#include "client/hub.h"
#include "client/league_account.h"
#include "client/share.h"
#include "client/json.h"
#include "net/signin.h"
#include "client/video.h"
#include "demo/item_clock.h"
#include "demo/moments.h"
#include "demo/qwd.h"
#include "client/console.h"
#include "proto/qwchar.h"
#include <unistd.h>
#include <memory>
#include <iterator>
#include <fstream>
#include <filesystem>
// Unit checks for the M1 core. Plain asserts, no framework.
#include <algorithm>
#include <cassert>
#include <deque>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

#include "demo/stuff_filter.h"
#include "fs/download.h"
#include "fs/vfs.h"
#include "net/netchan.h"
#include "proto/checksum.h"
#include "proto/msg.h"
#include "proto/svc.h"
#include "world/bsp.h"
#include "world/lightmap.h"
#include "world/mdl.h"
#include "client/scene.h"
#include "client/cfgimport.h"
#include "client/texcache.h"
#include "client/textures.h"
#include "client/particles.h"
#include "client/effects.h"
#include "render/sky.h"
#include <cmath>
#include <random>
#include "csqc/module.h"
#include "client/csqc_host.h"
#include "client/ezpredict.h"
#include "demo/moments.h"
#include "demo/mvdz.h"
#include "demo/player.h"
#include "ui/tint.h"
#include "ui/pointer.h"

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
    {
        SvcParser sounds({});
        MsgWriter cues;
        for (const char* line : {"play items/protect2.wav\n", "play buttons/switch04.wav\n", "play ca/sffight.wav\n",
                                 "play ../other.wav\n", "play buttons/switch04.wav;quit\n"}) {
            cues.u8(svc_stufftext);
            cues.str(line);
        }
        MsgReader reader(cues.buf.data(), cues.buf.size());
        sounds.parse(reader, 1, 1);
        assert(sounds.soundEventCount == 3 && std::string(sounds.soundEvents[1].local) == "buttons/switch04.wav");
        sounds.forOthers = true;
        MsgReader other(cues.buf.data(), cues.buf.size());
        sounds.parse(other, 2, 2);
        assert(sounds.soundEventCount == 3);
    }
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

    // "join" and "observe": our own userinfo changes the role in the middle of the map, somebody else's does not.
    auto info = [&](int slot, const char* text) {
        MsgWriter m;
        m.u8(svc_updateuserinfo); m.u8(static_cast<uint8_t>(slot)); m.s32(1); m.str(text);
        MsgReader mr(m.buf.data(), m.size());
        p.parse(mr, 2, 3);
        return p.spectator;
    };
    assert(info(4, "\\name\\other") && info(3, "") && !info(3, "\\name\\me") && info(3, "\\*spectator\\1\\name\\me"));

    // Unknown opcode must be fatal.
    uint8_t bad[] = {250};
    MsgReader rb(bad, 1);
    bool threw = false;
    try { p.parse(rb, 2, 3); } catch (const ProtocolError&) { threw = true; }
    assert(threw);
}

static void testFloatCoords() {
    constexpr int entity = 5, player = 3;
    constexpr int originBits = (1 << 9) | (1 << 10) | (1 << 11);
    constexpr float origin[] = {6400.25f, -4300.5f, 16.125f};

    for (bool fte : {true, false}) {
        SvcParser p{SvcEvents{}};
        p.announced = fte ? Extensions{kFteFloatCoords, 0, 0}
                          : Extensions{kFteSpawnStatic2, 0, kMvdFloatCoords};
        MsgWriter signon;
        signon.u8(svc_serverdata);
        signon.s32(static_cast<int32_t>(kProtoFTE));
        signon.s32(static_cast<int32_t>(p.announced.fte));
        if (!fte) {
            signon.s32(static_cast<int32_t>(kProtoMVD1));
            signon.s32(static_cast<int32_t>(kMvdFloatCoords));
        }
        signon.s32(kProtocolVersion);
        signon.s32(1);
        signon.str("qw");
        signon.u8(128 | player);
        signon.str("Float coordinates");
        for (int i = 0; i < 10; ++i) signon.f32(0);
        MsgReader serverdata(signon.buf.data(), signon.size());
        p.parse(serverdata, 1, 2);

        MsgWriter w;
        w.u8(svc_spawnbaseline);
        w.s16(entity);
        w.u8(1); w.u8(0); w.u8(0); w.u8(0);
        for (float value : origin) {
            if (fte) {
                w.f32(value);
                w.s16(0x2080);
            } else {
                // MVD1 keeps the classic baseline's short coordinates and byte angles.
                w.s16(129);
                w.u8(32);
            }
        }
        if (!fte) {
            // SPAWNSTATIC2 baselines use the entity delta format, including MVD1 float coordinates.
            w.u8(svc_fte_spawnbaseline2);
            w.s16((entity + 1) | originBits);
            for (float value : origin) w.f32(value);
        }

        w.u8(svc_packetentities);
        w.s16(entity | originBits);
        for (float value : origin) w.f32(-value);
        w.s16(0);
        w.u8(svc_playerinfo);
        w.u8(player);
        w.s16(0);  // flags
        for (float value : origin) w.f32(value);
        w.u8(7);  // frame
        w.u8(svc_nop);

        MsgReader r(w.buf.data(), w.size());
        p.parse(r, 2, 3);
        assert(r.eof() && p.counts[svc_nop] == 1);
        const auto& frame = p.frames[2];
        assert(p.validSequence == 2 && frame.valid && frame.entities.size() == 1);
        assert(frame.entities[0].number == entity && frame.entities[0].modelindex == 1);
        assert(p.playerStates[player].frame == 7);
        for (int i = 0; i < 3; ++i) {
            assert(p.baselines[entity].origin[i] == (fte ? origin[i] : 16.125f));
            assert(p.baselines[entity].angles[i] == (fte ? 45.703125f : 45.0f));
            if (!fte) assert(p.baselines[entity + 1].origin[i] == origin[i]);
            assert(frame.entities[0].origin[i] == -origin[i]);
            assert(p.playerStates[player].origin[i] == origin[i]);
        }
    }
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
    assert(qw::serverEvent("on_spec_enter_ffa") && !qw::serverEvent("on_spec_enter_x") && !qw::serverEvent("quit"));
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

    // A player comes as entity slot + 1, with what svc_playerinfo carries elsewhere.
    MsgWriter pl;
    pl.u8(svc_fte_updateentities);
    pl.f32(1.8f);
    pl.s16(3);
    pl.u8(0x02 | 0x08 | 0x10 | 0x40 | 0x80);  // ORIGINXY, ANGLESXZ, ANGLESY, PREDINFO, EXTEND1
    pl.u8(0x04);                               // MODEL
    pl.s16(800);
    pl.s16(-800);
    pl.s16(static_cast<int16_t>(-10 * 65536 / 360));  // pitch 30 / -3
    pl.s16(0);
    pl.s16(static_cast<int16_t>(90 * 65536 / 360));
    pl.u8(1 | 8 | 16 | 32 | 64 | 128);         // forward, movetype, velocity xy and z, msec, weapon frame
    pl.s16(400);
    pl.u8(3 | 128);                            // walking, on the ground
    pl.s16(320 * 8);
    pl.s16(-8);
    pl.s16(16);
    pl.u8(13);
    pl.u8(5);
    pl.u8(7);                                  // model
    pl.s16(0);
    MsgReader r4(pl.buf.data(), pl.buf.size());
    p.parse(r4, 13, 14);
    const PlayerState& s = p.playerStates[2];
    assert(s.sequence == 13 && s.origin[0] == 100 && s.origin[1] == -100 && s.velocity[0] == 320 && s.velocity[1] == -1 && s.velocity[2] == 2);
    assert(std::fabs(s.viewangles[0] - 30) < 0.05f && std::fabs(s.viewangles[1] - 90) < 0.05f);
    assert(s.move[0] == 400 && s.msec == 13 && s.weaponframe == 5 && s.modelindex == 7);
    assert((s.flags & kPfOnGround) && !(s.flags & kPfDead) && (s.flags >> kPfPmcShift & kPfPmcMask) == 0);
    MsgWriter snd;  // this server sends every sound in the extended form
    snd.u8(svc_fte_soundextended);
    snd.u8(1 | 16);                            // volume, 16-bit sound
    snd.u8(255);
    snd.s16(3 << 3 | 1);
    snd.s16(300);
    for (int k = 0; k < 3; k++) snd.s16(80);
    MsgReader rs(snd.buf.data(), snd.buf.size());
    p.parse(rs, 13, 14);
    assert(p.soundEventCount == 1 && p.soundEvents[0].entity == 3 && p.soundEvents[0].channel == 1 && p.soundEvents[0].sound == 300 &&
           p.soundEvents[0].volume == 1 && p.soundEvents[0].pos[2] == 10);
    MsgWriter gone;
    gone.u8(svc_fte_updateentities);
    gone.f32(1.9f);
    gone.s16(static_cast<int16_t>(0x8000 | 3));
    gone.s16(0);
    MsgReader r5(gone.buf.data(), gone.buf.size());
    p.parse(r5, 14, 15);
    assert(p.playerStates[2].sequence == 0);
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
    MsgWriter l2;
    l2.u8(svc_fte_soundlistshort); l2.s16(4095); l2.u8(0); l2.u8(0); l2.u8(svc_nop);
    uint64_t nops = p.counts[svc_nop];
    assert(!rejects(p, l2) && p.counts[svc_nop] == nops + 1);  // the svc after it was dispatched
    MsgWriter st;  // static entity cap
    for (int i = 0; i < SvcParser::kMaxStaticEntities; ++i) { st.u8(svc_spawnstatic); for (int k = 0; k < 4; ++k) st.u8(0); st.s16(0); st.u8(0); st.s16(0); st.u8(0); st.s16(0); st.u8(0); }
    st.u8(svc_nop);
    assert(!rejects(p, st));
    MsgWriter one;
    one.u8(svc_spawnstatic); for (int k = 0; k < 4; ++k) one.u8(0); one.s16(0); one.u8(0); one.s16(0); one.u8(0); one.s16(0); one.u8(0);
    assert(rejects(p, one) && p.statics.size() == SvcParser::kMaxStaticEntities);
}

static void testDownload() {
    namespace fs = std::filesystem;
    fs::path base = fs::temp_directory_path() / "qwnext-dltest";
    fs::remove_all(base);
    fs::create_directories(base);  // basedir exists; everything below it is created contained
    std::vector<uint8_t> file(2500);
    for (size_t i = 0; i < file.size(); ++i) file[i] = static_cast<uint8_t>(i * 7);
    for (size_t i = 0; i < 4 + 15 * 8; ++i) file[i] = 0;  // BSP v29 header, all lumps empty and in bounds
    file[0] = 29;
    auto chunk = [&](int n) {
        static std::vector<uint8_t> b;
        b.assign(kChunkSize, 0);
        for (int i = 0; i < kChunkSize && n * kChunkSize + i < static_cast<int>(file.size()); ++i) b[i] = file[n * kChunkSize + i];
        DownloadMsg m; m.chunked = true; m.chunk = n; m.data = b.data(); m.len = b.size();
        return m;
    };
    {
        Download d(base.string(), "ktx", "maps/t.bsp");
        DownloadMsg a; a.chunked = true; a.chunk = -1; a.total = 2500; a.name = "maps/t.bsp";
        d.onMessage(a);
        assert(d.state() == Download::State::Active);
        auto due = d.due(10, 1);
        assert(due.size() == 3 && d.due(10, 2).empty());  // asked once, not again before the retry time
        d.onMessage(chunk(2));                              // out of order
        d.onMessage(chunk(0));
        d.onMessage(chunk(0));                              // duplicate: ignored
        assert(d.state() == Download::State::Active && !fs::exists(base / "ktx/maps/t.bsp"));
        assert(d.due(10, 2000) == std::vector<int>{1});     // only the missing block is retried
        d.onMessage(chunk(1));
        assert(d.state() == Download::State::Done);
        std::ifstream in(base / "ktx/maps/t.bsp", std::ios::binary);
        std::vector<uint8_t> got((std::istreambuf_iterator<char>(in)), {});
        assert(got == file);                                // last block trimmed to the real size
    }
    {
        Download d(base.string(), "ktx", "maps/u.bsp");
        DownloadMsg a; a.chunked = true; a.chunk = -1; a.total = -2;
        d.onMessage(a);
        assert(d.state() == Download::State::Failed && !fs::exists(base / "ktx/maps/u.bsp"));
    }
    {
        Download d(base.string(), "ktx", "maps/v.bsp");  // classic: two blocks, nextdl between
        DownloadMsg m; m.size = 1000; m.percent = 40; m.data = file.data(); m.len = 1000;
        d.onMessage(m);
        assert(d.wantsNextdl() && !d.wantsNextdl());
        DownloadMsg e; e.size = 1500; e.percent = 100; e.data = file.data() + 1000; e.len = 1500;
        d.onMessage(e);
        assert(d.state() == Download::State::Done && fs::file_size(base / "ktx/maps/v.bsp") == 2500);
    }
    {
        Download d(base.string(), "ktx", "../evil.bsp");
        assert(d.state() == Download::State::Failed);
        {   // our own folder comes before qw, and a server cannot name it as its mod
            const auto put = [&](const char* dir, const char* text) { fs::create_directories(base / dir); std::ofstream(base / dir / "who.txt", std::ios::binary) << text; };
            const auto who = [&](const char* game) { const auto b = Vfs(base.string(), game).read("who.txt"); return std::string(b->begin(), b->end()); };
            put("qw", "qw"), put("qwnext", "ours"), put("mod", "mod");
            assert(who("qw") == "ours" && who("qwnext") == "ours" && who("mod") == "mod");
        }
        Download g(base.string(), "../x", "maps/w.bsp");  // bad gamedir falls back to qw
        DownloadMsg m; m.size = 2500; m.percent = 100; m.data = file.data(); m.len = 2500;
        g.onMessage(m);
        assert(g.state() == Download::State::Done && fs::exists(base / "qw/maps/w.bsp"));
        assert(Download(base.string(), "ktx", "progs/player.mdl").state() == Download::State::Failed);  // maps only
        assert(Download(base.string(), "ktx", "maps/a b.bsp").state() == Download::State::Failed);      // protocol-safe name
        assert(qw::mapDownloadName("skins/demon.pcx") && !qw::mapDownloadName("skins/demon.bsp") && !qw::mapDownloadName("skins/.pcx") &&
               !qw::mapDownloadName("skins/con.pcx") && !qw::mapDownloadName("skins/a/b.pcx"));
    }
    {
        Download d(base.string(), "ktx", "maps/bad.bsp");  // not a BSP: refused before it gets its name
        DownloadMsg m; m.size = 10; m.percent = 100; m.data = file.data() + 200; m.len = 10;
        d.onMessage(m);
        assert(d.state() == Download::State::Failed && !fs::exists(base / "ktx/maps/bad.bsp"));
        for (auto& e : fs::directory_iterator(base / "ktx/maps")) assert(e.path().extension() != ".tmp");  // temp removed
    }
    {   // the CSQC module: named by its checksum, published only when size and checksum match
        const std::vector<uint8_t> mod(900, 7);
        std::map<std::string, std::string> info{{"*csprogs", std::to_string(qw::blockChecksum(mod.data(), mod.size()))}, {"*csprogssize", "0x384"}, {"*csprogsname", "../../x.dat"}};
        auto offer = qw::csqcOffer(info);
        assert(offer && offer->size == 900 && offer->remote == "csprogs.dat" && offer->matches(mod));
        info["*csprogsname"] = "ktx-1.dat";
        assert(qw::csqcOffer(info)->remote == "ktx-1.dat");
        for (int bad = 1; bad >= 0; --bad) {
            std::vector<uint8_t> sent = mod;
            sent[5] ^= static_cast<uint8_t>(bad);
            Download d(base.string(), "ktx", *offer);
            DownloadMsg m; m.size = 900; m.percent = 100; m.data = sent.data(); m.len = 900;
            d.onMessage(m);
            assert(d.state() == (bad ? Download::State::Failed : Download::State::Done) && fs::exists(base / "ktx" / offer->path()) == !bad);
        }
        for (const char* v : {"", "-1", "12x", "0x1ffffffff", " 5", "0"}) { info["*csprogs"] = v; assert(!qw::csqcOffer(info)); }
    }
    {
        std::vector<uint8_t> v0 = file;  // full header but unsupported version: refused
        v0[0] = 0;
        Download d(base.string(), "ktx", "maps/v0.bsp");
        DownloadMsg m; m.size = 2500; m.percent = 100; m.data = v0.data(); m.len = 2500;
        d.onMessage(m);
        assert(d.state() == Download::State::Failed && !fs::exists(base / "ktx/maps/v0.bsp"));
        std::vector<uint8_t> oob = file;  // entities lump (index 0) past the end: refused
        oob[4] = 0xff; oob[5] = 0xff;
        assert(!validBsp(oob) && validBsp(file));
    }
    {
        // Cancelled mid-transfer (what a new signon does): the temp goes away, nothing is published,
        // and an empty classic block never counted as progress.
        auto d = std::make_unique<Download>(base.string(), "ktx", "maps/c.bsp");
        DownloadMsg e; e.size = 0; e.percent = 10;
        assert(!d->onMessage(e) || d->state() == Download::State::Active);
        DownloadMsg m; m.size = 1000; m.percent = 40; m.data = file.data(); m.len = 1000;
        assert(d->onMessage(m));
        DownloadMsg e2; e2.size = 0; e2.percent = 40;
        assert(!d->onMessage(e2));
        d.reset();
        for (auto& f : fs::directory_iterator(base / "ktx/maps")) assert(f.path().extension() != ".tmp");
        assert(!fs::exists(base / "ktx/maps/c.bsp"));
    }
    {
        fs::path outside = fs::temp_directory_path() / "qwnext-dltest-outside";
        fs::remove_all(outside);
        fs::create_directories(outside);
        fs::create_directory_symlink(outside, base / "evil");  // gamedir that points outside basedir
        Download d(base.string(), "evil", "maps/x.bsp");
        assert(d.state() == Download::State::Failed && !fs::exists(outside / "maps"));
        fs::remove_all(outside);
    }
    fs::remove_all(base);
}


// id1 linked from another place and in upper case; the folder that a server names may not lead out.
static void testLinkedFolders() {
    namespace fs = std::filesystem;
    const fs::path base = fs::temp_directory_path() / "qwnext-links", out = fs::temp_directory_path() / "qwnext-links-out";
    fs::remove_all(base);
    fs::remove_all(out);
    fs::create_directories(base);
    fs::create_directories(out / "maps");
    const auto put = [](const fs::path& p, const std::string& s) { std::ofstream(p, std::ios::binary) << s; };
    std::string pak = "PACK";
    const auto put32 = [&](uint32_t v) { for (int i = 0; i < 4; i++) pak += static_cast<char>(v >> (8 * i)); };
    put32(14), put32(64);
    pak += "hi";
    pak += "a.txt" + std::string(51, '\0');
    put32(12), put32(2);
    put(out / "PAK0.PAK", pak);
    put(out / "maps/b.txt", "loose");
    put(base / "secret.txt", "no");
    fs::create_directory_symlink(out, base / "Id1");
    fs::create_directory_symlink(out, base / "evil");
    fs::create_symlink("/etc/passwd", out / "maps/c.txt");
    const auto text = [](const qw::Vfs& v, const char* n) { const auto b = v.read(n); return b ? std::string(b->begin(), b->end()) : "-"; };
    const qw::Vfs v(base.string(), "");
    assert(text(v, "a.txt") == "hi" && text(v, "maps/b.txt") == "loose" && text(v, "maps/c.txt") == "-" && text(v, "../secret.txt") == "-");
    assert(v.folders("maps", true) == (std::vector<std::string>{"b.txt", "c.txt"}));
    fs::remove(base / "Id1");
    assert(text(qw::Vfs(base.string(), "evil"), "a.txt") == "-" && text(qw::Vfs(base.string(), "evil"), "maps/b.txt") == "-");
    fs::remove_all(base);
    fs::remove_all(out);
}

// A one-face BSP29: a 64x32 quad on z=0, a 16x16 texture, 5x3 luxels of light with one style.
static std::vector<uint8_t> tinyBsp() {
    std::vector<uint8_t> b(4 + 15 * 8, 0);
    auto put32 = [&](uint32_t v) { for (int i = 0; i < 4; i++) b.push_back(static_cast<uint8_t>(v >> (8 * i))); };
    auto putf = [&](float f) { uint32_t v; std::memcpy(&v, &f, 4); put32(v); };
    auto put16 = [&](uint16_t v) { b.push_back(static_cast<uint8_t>(v)); b.push_back(static_cast<uint8_t>(v >> 8)); };
    auto setLump = [&](int i, size_t start) {
        uint32_t o = static_cast<uint32_t>(start), l = static_cast<uint32_t>(b.size() - start);
        std::memcpy(&b[4 + i * 8], &o, 4); std::memcpy(&b[8 + i * 8], &l, 4);
    };
    b[0] = 29;
    size_t at = b.size();  // textures
    put32(1); put32(8);
    const char name[16] = "wall";
    b.insert(b.end(), name, name + 16); put32(16); put32(16); put32(40); put32(0); put32(0); put32(0);
    for (int i = 0; i < 256; i++) b.push_back(static_cast<uint8_t>(i));
    setLump(2, at);
    at = b.size();  // vertexes
    for (float v : {0.f, 0.f, 0.f, 64.f, 0.f, 0.f, 64.f, 32.f, 0.f, 0.f, 32.f, 0.f}) putf(v);
    setLump(3, at);
    at = b.size();  // texinfo: s = x, t = y
    for (float v : {1.f, 0.f, 0.f, 0.f, 0.f, 1.f, 0.f, 0.f}) putf(v);
    put32(0); put32(0);
    setLump(6, at);
    at = b.size();  // faces
    put16(0); put16(0); put32(0); put16(4); put16(0);
    b.push_back(0); b.push_back(255); b.push_back(255); b.push_back(255); put32(0);
    setLump(7, at);
    at = b.size();  // lighting: (64/16+1) x (32/16+1) = 5 x 3
    for (int i = 0; i < 15; i++) b.push_back(static_cast<uint8_t>(i * 10));
    setLump(8, at);
    at = b.size();  // edges
    for (uint16_t v : {0, 1, 1, 2, 2, 3, 3, 0}) put16(v);
    setLump(12, at);
    at = b.size();  // surfedges
    for (uint32_t v : {0u, 1u, 2u, 3u}) put32(v);
    setLump(13, at);
    at = b.size();  // models: world uses face 0, count 1
    for (int i = 0; i < 14; i++) put32(0);
    put32(0); put32(1);
    setLump(14, at);
    return b;
}

static void testBspWorld() {
    auto bsp = tinyBsp();
    assert(qw::validBsp(bsp));
    auto w = qw::loadBspWorld(bsp);
    assert(w && w->faces.size() == 1 && w->vertices.size() == 4 && w->indices.size() == 6);
    const auto& f = w->faces[0];
    assert(f.lmW == 5 && f.lmH == 3 && f.lightofs == 0 && f.styles[0] == 0 && f.texture == 0);
    {  // the small map: what is on the map falls on its picture, and a floor is painted
        const auto shape = qw::miniMapShape(*w);
        for (const bool tilted : {false, true}) {
            const auto v = qw::miniMapView(shape, tilted);
            for (const auto& t : shape.tris) for (const auto& p : t.p) { const auto xy = v.at(p.data()); assert(xy[0] > 0 && xy[0] < 1 && xy[1] > 0 && xy[1] < 1); }
            assert(std::fabs(v.turn(90 - v.yaw * 57.29578f)) < 0.01f);  // looking away from the viewer is up
        }
        qw::MiniMapShape floor;
        floor.tris.push_back({{{0, 0, 0}, {64, 0, 0}, {0, 64, 0}}, {0, 0, 1}, 0});
        {  // heat: none where nobody was, most where they were most
            const auto v = qw::miniMapView(floor, false);
            std::vector<std::array<float, 3>> at(50, floor.tris[0].p[0]);
            const auto heat = qw::heatMap(v, at, 96);
            const auto xy = v.at(at[0].data());
            const size_t k = (static_cast<size_t>(xy[1] * 96) * 96 + static_cast<size_t>(xy[0] * 96)) * 4;
            assert(heat.rgba[k] > 200 && heat.rgba[k + 3] > 150 && heat.rgba[(95 - static_cast<size_t>(xy[1] * 96)) * 96 * 4 + (95 - static_cast<size_t>(xy[0] * 96)) * 4 + 3] == 0);
            assert(qw::heatMap(v, {}, 8).rgba == std::vector<uint8_t>(256, 0));
        }
        const auto pic = qw::drawMiniMap(floor, qw::miniMapView(floor, false), 32);
        assert(pic.rgba[(24 * 32 + 8) * 4 + 3] > 150 && pic.rgba[(4 * 32 + 28) * 4 + 3] == 0);  // north is up
    }
    assert(w->textures[0].name == "wall" && w->textures[0].pixels.size() == 256 && w->textures[0].pixels[255] == 255);
    assert(w->vertices[2].st[0] == 64 && w->vertices[2].st[1] == 32);
    assert(w->vertices[2].lm[0] == 4.5f && w->vertices[2].lm[1] == 2.5f && w->vertices[0].lm[0] == 0.5f);
    for (size_t n = 0; n < bsp.size(); n++) {  // every truncation fails cleanly (ASan catches overreads)
        std::vector<uint8_t> cut(bsp.begin(), bsp.begin() + n);
        (void)qw::loadBspWorld(cut);
    }
    {  // atlas: the 5x3 lightmap lands at the origin, UVs become atlas-relative, styles scale the luxels
        auto wa = *w;
        std::array<float, 64> one; one.fill(1.0f);
        auto atlas = qw::buildLightmapAtlas(wa, one);
        assert(atlas.size == 256 && atlas.facePos[0][0] == 0 && atlas.facePos[0][1] == 0);
        assert(atlas.pixels[0] == 0 && atlas.pixels[1] == 10 && atlas.pixels[256 + 0] == 50 && atlas.pixels[2 * 256 + 4] == 140);
        assert(wa.vertices[2].lm[0] == 4.5f / 256 && wa.vertices[2].lm[1] == 2.5f / 256);
        std::array<float, 64> dim = one; dim[0] = 0.5f;
        const auto rows = qw::updateLightmapAtlas(atlas, wa, dim, &one);  // only what changed, and which rows
        assert(atlas.pixels[2 * 256 + 4] == 70 && rows.first == 0 && rows.second == 3);
        const auto none = qw::updateLightmapAtlas(atlas, wa, dim, &dim);
        assert(none.first >= none.second);
        assert(qw::lightstyleScale("m", 0) == 1.0f && qw::lightstyleScale("az", 0.1) == 25 * 22 / 264.0f);
    }
    {  // coloured light: a .lit file beside the map or RGBLIGHTING inside it, and the same light in grey for the rest
        auto wa = *w;
        std::vector<uint8_t> lit = {'Q', 'L', 'I', 'T', 1, 0, 0, 0};
        for (const uint8_t l : wa.lighting) lit.insert(lit.end(), {l, uint8_t(l / 2), 0});
        auto other = lit;
        other.pop_back();
        assert(!qw::readLit(wa, other) && wa.colors.empty() && qw::readLit(wa, lit) && wa.colors.size() == wa.lighting.size() * 3);
        const std::vector<uint8_t> rgb = wa.colors;
        std::array<float, 64> one; one.fill(1.0f);
        const auto atlas = qw::buildLightmapAtlas(wa, one);
        const uint8_t* last = &atlas.pixels[(2 * 256 + 4) * 4];
        assert(atlas.channels == 4 && atlas.pixels.size() == 256 * 256 * 4 && last[0] == 140 && last[1] == 70 && last[2] == 0 && last[3] == 140);
        qw::appendBspModel(wa, *w);  // an item box, grey
        assert(wa.colors.size() == wa.lighting.size() * 3);
        auto more = bsp;
        while (more.size() & 3) more.push_back(0);
        auto put = [&](size_t v) { for (int i = 0; i < 4; i++) more.push_back(uint8_t(v >> 8 * i)); };
        more.insert(more.end(), {'B', 'S', 'P', 'X'});
        put(1);
        const std::string name = "RGBLIGHTING";
        more.insert(more.end(), name.begin(), name.end());
        more.resize(more.size() + 24 - name.size());
        put(more.size() + 8);
        put(rgb.size());
        more.insert(more.end(), rgb.begin(), rgb.end());
        const auto x = qw::loadBspWorld(more);
        assert(x && x->colors == rgb);
        more.pop_back();
        const auto cut = qw::loadBspWorld(more);
        assert(cut && cut->colors.empty());
    }
    {  // a face without light in a lit map is black, and dynamic lights still reach it
        auto wa = *w;
        wa.faces[0].lightofs = -1;
        wa.faces[0].lmW = wa.faces[0].lmH = 1;
        std::array<float, 64> one; one.fill(1.0f);
        const auto atlas = qw::buildLightmapAtlas(wa, one);
        assert(atlas.pixels[0] == 0 && atlas.pixels[1] == 0);
        auto dark = bsp;
        uint32_t faces;
        std::memcpy(&faces, &dark[4 + 7 * 8], 4);
        std::fill_n(dark.begin() + faces + 16, 4, uint8_t{255});  // its lightofs
        const auto d = qw::loadBspWorld(dark);
        assert(d && d->faces[0].lmW == 1 && d->faces[0].lightofs == -1);
    }
    auto bad = bsp; bad[0] = 30;  // Half-Life BSP is refused
    assert(!qw::loadBspWorld(bad));
    if (const char* path = std::getenv("QWNEXT_BSP")) {  // optional: a real map
        std::ifstream in(path, std::ios::binary);
        std::vector<uint8_t> real((std::istreambuf_iterator<char>(in)), {});
        auto rw = qw::loadBspWorld(real);
        assert(rw);
        std::array<float, 64> one; one.fill(1.0f);
        auto atlas = qw::buildLightmapAtlas(*rw, one);
        assert(atlas.size);
        std::printf("atlas %u\n", atlas.size);
        std::printf("bsp %s: %zu faces, %zu tris, %zu textures\n", path, rw->faces.size(), rw->indices.size() / 3, rw->textures.size());
    }
}

// One-triangle MDL: 2x2 skin, 3 verts (one on the seam), a simple frame and a 2-pose group frame.
static std::vector<uint8_t> tinyMdl() {
    std::vector<uint8_t> b;
    auto i32 = [&](int32_t v) { for (int i = 0; i < 4; i++) b.push_back(static_cast<uint8_t>(v >> (8 * i))); };
    auto f32 = [&](float f) { int32_t v; std::memcpy(&v, &f, 4); i32(v); };
    b.insert(b.end(), {'I', 'D', 'P', 'O'});
    i32(6);
    for (float v : {2.f, 2.f, 2.f}) f32(v);       // scale
    for (float v : {-1.f, 0.f, 0.f}) f32(v);      // translate
    f32(10); for (int i = 0; i < 3; i++) f32(0);  // radius, eye
    i32(3); i32(2); i32(2); i32(3); i32(1); i32(2);  // skins, sw, sh, verts, tris, frames
    i32(0); i32(0); i32(0);                          // sync, flags, size
    i32(0); for (uint8_t c : {1, 2, 3, 4}) b.push_back(c);  // skin 0
    i32(0); for (uint8_t c : {5, 6, 7, 8}) b.push_back(c);  // skin 1
    i32(1); i32(2); f32(0.1f); f32(0.2f); for (uint8_t c : {9, 10, 11, 12, 13, 14, 15, 16}) b.push_back(c);  // skin 2: a group of two
    for (int32_t v : {0, 0, 0, 1, 1, 0, 0, 0, 1}) i32(v);   // st: vert 1 on the seam at s=1
    i32(0); i32(0); i32(1); i32(2);                         // back-facing triangle
    auto pose = [&](uint8_t x) {
        for (int i = 0; i < 8 + 16; i++) b.push_back(0);
        for (uint8_t v : {x, uint8_t(0), uint8_t(0), uint8_t(0), uint8_t(0), uint8_t(1), uint8_t(0), uint8_t(0), uint8_t(0), uint8_t(0), uint8_t(1), uint8_t(0)}) b.push_back(v);
    };
    i32(0); pose(0);                                 // frame 0: simple
    i32(1); i32(2); for (int i = 0; i < 8; i++) b.push_back(0); f32(0.1f); f32(0.2f); pose(5); pose(7);  // frame 1: group
    return b;
}

// A map vised again keeps the checksum a client sends, any other lump changes it; GPL maps count as the originals.
static void testMapChecksums() {
    std::vector<uint8_t> bsp(4 + 15 * 8 + 15 * 4);
    for (uint32_t i = 0; i < 15; i++) {
        const uint32_t ofs = 4 + 15 * 8 + i * 4, len = 4;
        std::memcpy(&bsp[4 + i * 8], &ofs, 4);
        std::memcpy(&bsp[8 + i * 8], &len, 4);
    }
    auto changed = [&](int lump) { auto b = bsp; b[4 + 15 * 8 + lump * 4] ^= 1; return *qw::mapChecksums(b); };
    const qw::MapChecksums a = *qw::mapChecksums(bsp);
    assert(changed(4).checksum != a.checksum && changed(4).checksum2 == a.checksum2);  // visibility
    assert(changed(2).checksum2 != a.checksum2 && changed(0).checksum == a.checksum);  // textures, entities
    assert(qw::clientMapChecksum("maps/dm3.bsp", 0x912781ae) == 0x15e20df8);
    assert(qw::clientMapChecksum("maps/dm2.bsp", 0x912781ae) == 0x912781ae);
}

static void testMdl() {
    auto data = tinyMdl();
    auto m = qw::loadMdl(data);
    assert(m && m->skinWidth == 2 && m->skin.size() == 4 && m->skin[3] == 4 && m->vertsPerPose == 3);
    assert(m->moreSkins == (std::vector<std::vector<uint8_t>>{{5, 6, 7, 8}, {9, 10, 11, 12}}));
    {  // the skin around the triangles takes their nearest colour, and what they use stays as it was
        qw::MdlModel m8;
        m8.skinWidth = m8.skinHeight = 8;
        m8.vertsPerPose = 3;
        m8.poses = {{{}, {0.5f, 0.5f}}, {{}, {3.5f, 0.5f}}, {{}, {0.5f, 3.5f}}};
        std::vector<uint8_t> skin(64, 208);  // a blue background
        for (int y = 0; y < 5; y++) for (int x = 0; x + y < 5; x++) skin[y * 8 + x] = static_cast<uint8_t>(x ? 100 : 90);
        const auto before = skin;
        qw::padSkin(m8, skin);
        for (int i = 0; i < 64; i++) assert(before[i] == 208 ? skin[i] == 90 || skin[i] == 100 : skin[i] == before[i]);
        assert(skin[7] == 100 && skin[56] == 90);
        m8.poses[0].st[0] = 2e9f; m8.poses[1].st[1] = -2e9f;  // a file may say anything
        qw::padSkin(m8, skin);
    }
    {  // a torch without its fire: the triangle goes when a corner is fullbright, in every pose
        qw::MdlModel cold = *m;
        qw::dropFullbright(cold);
        assert(cold.vertsPerPose == 3 && cold.poses.size() == 9);
        qw::MdlModel two;  // a square in two poses: the shared corners join, except where a pose or the picture tells them apart
        two.vertsPerPose = 6;
        for (const float z : {0.0f, 1.0f})
            for (const auto& c : {std::array<float, 2>{0, 0}, {1, 0}, {1, 1}, {0, 0}, {1, 1}, {0, 1}}) two.poses.push_back({{c[0], c[1], z}, {c[0], c[1]}});
        auto apart = two;
        apart.poses[6 + 3].pos[2] = 5;
        qw::weld(two);
        assert(two.vertsPerPose == 4 && two.poses.size() == 8 && (two.indices == std::vector<uint32_t>{0, 1, 2, 0, 2, 3}) && two.poses[7].pos[1] == 1 && two.poses[7].pos[2] == 1);
        const float n0[3] = {-0.6f, 0.0f, -0.8f};
        float octa[2], n1[3];
        qw::packNormal(n0, octa);
        qw::unpackNormal(octa, n1);
        for (int k = 0; k < 3; k++) assert(std::fabs(n0[k] - n1[k]) < 1e-5f);
        qw::BspWorld room;  // a floor of 64, a wall along half of its far edge, more floor along the rest: only the wall makes a line
        const auto face = [&](std::vector<std::array<float, 3>> c) {
            qw::WorldFace f;
            f.firstIndex = static_cast<uint32_t>(room.indices.size());
            const uint32_t at = static_cast<uint32_t>(room.vertices.size());
            for (const auto& p : c) room.vertices.push_back({{p[0], p[1], p[2]}, {}, {}});
            for (uint32_t i = 1; i + 1 < c.size(); i++) for (const uint32_t v : {at, at + i, at + i + 1}) room.indices.push_back(v);
            f.indexCount = static_cast<uint32_t>(room.indices.size()) - f.firstIndex;
            room.faces.push_back(f);
        };
        face({{0, 0, 0}, {0, 64, 0}, {64, 64, 0}, {64, 0, 0}});
        face({{0, 64, 0}, {0, 64, 64}, {32, 64, 64}, {32, 64, 0}});
        face({{32, 64, 0}, {32, 128, 0}, {64, 128, 0}, {64, 64, 0}});
        const auto creases = qw::worldCreases(room, {0, 3});
        assert(creases.size() == 1 && creases[0][0] == 0 && creases[0][3] == 32 && creases[0][1] == 64 && creases[0][4] == 64 && creases[0][2] == 0);
        qw::weld(apart);
        assert(apart.vertsPerPose == 5 && apart.indices[3] == 3);
        std::fill(cold.skin.begin(), cold.skin.end(), uint8_t{230});
        qw::dropFullbright(cold);
        assert(cold.vertsPerPose == 0 && cold.poses.empty());
        qw::dropFullbright(cold);
    }
    assert(m->poses.size() == 9 && m->frameFirstPose.size() == 2 && m->frameNumPoses[1] == 2);
    assert(m->poses[0].pos[0] == -1 && m->poses[1].pos[1] == 2);
    assert(m->poses[1].st[0] == 1 + 1 + 0.5f);  // seam vertex on a back-facing triangle shifts by sw/2
    assert(m->poses[3].pos[0] == 9 && m->poses[6].pos[0] == 13);
    assert(qw::mdlPose(*m, 0, 5) == 0 && qw::mdlPose(*m, 1, 0.05) == 1 && qw::mdlPose(*m, 1, 0.15) == 2 &&
           qw::mdlPose(*m, 1, 0.25) == 1 && qw::mdlPose(*m, 9, 0) == 0);
    for (size_t n = 0; n < data.size(); n++) {
        std::vector<uint8_t> cut(data.begin(), data.begin() + n);
        assert(!qw::loadMdl(cut));
    }
    if (const char* path = std::getenv("QWNEXT_MDL")) {
        std::ifstream in(path, std::ios::binary);
        std::vector<uint8_t> real((std::istreambuf_iterator<char>(in)), {});
        auto rm = qw::loadMdl(real);
        assert(rm);
        std::printf("mdl %s: skin %ux%u, %u verts/pose, %zu frames\n", path, rm->skinWidth, rm->skinHeight, rm->vertsPerPose, rm->frameFirstPose.size());
    }
}

// QWNEXT_QWD=demo: plays it to the end in 0.1 s steps (pausing once), then replays truncated copies.
static void testDemoPlayer() {
    {
        qw::DemoPlayer missing("/nonexistent/x.qwd");
        assert(!missing.ok() && !missing.advance(1));
    }
    const char* path = std::getenv("QWNEXT_QWD");
    if (!path) return;
    qw::DemoPlayer d(path);
    assert(d.ok());
    int scenes = 0, maps = 0;
    std::string lastMap;
    while (!d.finished()) {
        assert(d.advance(0.1));
        if (d.time() > 5 && d.time() < 5.15) {  // pause holds the clock
            d.setPaused(true);
            double t = d.time();
            assert(d.advance(1) && d.time() == t);
            d.setPaused(false);
        }
        qw::Scene sc;
        qw::buildScene(d.parser(), -1, sc);
        if (sc.tracked >= 0) ++scenes;
        if (!sc.map.empty() && sc.map != lastMap) { ++maps; lastMap = sc.map; }
    }
    std::printf("qwd %s: %.1f s, %d serverdata, %d maps, %d frames with a tracked player\n", path, d.time(), d.serverdataCount(), maps, scenes);
    qw::DemoPlayer s(path);  // --timedemo steps: every step reads at least one record, and the end is the same
    int steps = 0;
    while (!s.finished()) {
        assert(s.advance(s.nextTime() - s.time()));
        ++steps;
        assert(s.finished() || s.nextTime() > s.time());
    }
    assert(steps > scenes && s.serverdataCount() == d.serverdataCount());
    std::ifstream in(path, std::ios::binary);
    std::vector<uint8_t> bytes((std::istreambuf_iterator<char>(in)), {});
    const std::string cut = std::string(path) + ".cut";
    for (size_t n : {size_t(3), bytes.size() / 3, bytes.size() / 2 + 7}) {
        std::ofstream(cut, std::ios::binary).write(reinterpret_cast<const char*>(bytes.data()), static_cast<std::streamsize>(n));
        qw::DemoPlayer t(cut);
        while (t.ok() && !t.finished()) t.advance(1);
        assert(t.finished() || !t.error().empty());  // ends cleanly or names the problem, never hangs or crashes
    }
    std::remove(cut.c_str());
}

static void testSpawn() {
    auto s = findSpawn("{\n\"classname\" \"worldspawn\"\n}\n{\n\"origin\" \"1 2 3\"\n\"classname\" \"info_player_deathmatch\"\n}\n"
                       "{\n\"classname\" \"info_player_start\"\n\"angle\" \"90\"\n\"origin\" \"-10 20 30.5\"\n}");
    assert(s && s->origin[0] == -10 && s->origin[2] == 30.5f && s->yaw == 90);  // start wins over deathmatch
    auto d = findSpawn("{ \"classname\" \"info_player_deathmatch\" \"origin\" \"1 2 3\" }");
    assert(d && d->origin[1] == 2 && d->yaw == 0);
    assert(mapSky("{ \"classname\" \"worldspawn\" \"sky\" \"space\" } { \"skyname\" \"no\" }") == "space" && mapSky("{ \"a\" \"b\" } { \"sky\" \"no\" }").empty() && mapSky("{ \"sky\"").empty());
    assert(!findSpawn("{ \"classname\" \"info_player_start\" }") && !findSpawn("{ \"origin\" ") && !findSpawn(""));
}

static void testVideo() {
    const std::string path = (std::filesystem::temp_directory_path() / "qwnext-test-video.avi").string();
    {
        qw::VideoFile v(path, 16, 8, 30, 44100, 90);
        for (int n = 0; n < 20; n++) assert(v.add(std::vector<uint8_t>(16 * 8 * 4, static_cast<uint8_t>(n * 10)), std::vector<int16_t>(1470 * 2, 100)));
        assert(v.finish() && v.frames() == 20 && v.files() == 1);
    }
    std::ifstream f(path, std::ios::binary);
    const std::string all((std::istreambuf_iterator<char>(f)), {});
    const auto u32 = [&](size_t at) { uint32_t n; std::memcpy(&n, &all[at], 4); return n; };
    assert(all.substr(0, 4) == "RIFF" && u32(4) == all.size() - 8 && u32(48) == 20);
    const size_t movi = all.find("movi"), index = movi - 4 + u32(movi - 4) + 4;
    assert(all.substr(index, 4) == "idx1" && u32(index + 4) == 40 * 16 && index + 8 + 40 * 16 == all.size());
    for (size_t k = 0; k < 40; k++) assert(all.substr(movi + u32(index + 16 + k * 16), 4) == (k % 2 ? "01wb" : "00dc"));
    f.close();
    std::filesystem::remove(path);
}

static void testHub() {
    const auto row = [](const std::string& file, const std::string& url) { return "{\"qtv_address\":\"x:1\",\"time\":\"2026-12-24T01:11:00Z\",\"filename\":\"" + file + "\",\"n\": 3,\"download_url\":\"" + url + "\"}"; };
    const std::string good = "duel_a_vs_b[dm6]2026.mvd", at = "http://x.pl:28000/dl/";
    const auto d = qw::parseHubDemos("[" + row(good, at + good) + "," + row("ffa.mvd", "https://x.pl/ffa.mvd") + "]");
    assert(d.size() == 2 && d[0].file == good && d[0].url == at + "duel_a_vs_b%5Bdm6%5D2026.mvd" && d[0].players == "a vs b" && d[0].match == "duel, dm6" && d[0].date.size() == 16);
    assert(d[1].players == "ffa.mvd");
    assert(qw::plainMapName("maps/dm6.bsp") && qw::plainMapName("maps/a-b_2.1.bsp"));
    for (const char* bad : {"dm6.bsp", "maps/../a.bsp", "maps/a/b.bsp", "maps/a b.bsp", "maps/-o.bsp", "maps/a.exe", "maps/a?.bsp"}) assert(!qw::plainMapName(bad));
    for (const std::string& bad : {row("../a.mvd", at + "../a.mvd"), row("a.exe", at + "a.exe"), row("a\\\\b.mvd", at + "a\\\\b.mvd"), row("C:a.mvd", at + "C:a.mvd"), row("a.mvd", "file:///a.mvd"), row("a.mvd", at + "b.mvd"), row("-o.mvd", at + "-o.mvd")})
        assert(qw::parseHubDemos("[" + bad + "]").empty());
    const std::string all = "[" + row(good, at + good) + "]";
    for (size_t n = 0; n < all.size() - 1; n++) assert(qw::parseHubDemos(all.substr(0, n)).empty());
}

static void testLeague() {
    const auto ladder = qw::parseLadder(R"({"items":[{"username":"sn","country":"BR","elo":1536,"wins":5,"losses":0,"form":["W","W","X"]},{"elo":3},{"username":"b\u00e9","elo":1e99}],"total":3})");
    assert(ladder.size() == 2 && ladder[0].name == "sn" && ladder[0].rating == "1536" && ladder[0].record == "5 - 0" && ladder[0].rate == "100%" && ladder[0].form.size() == 2);
    assert(ladder[1].place == "2" && ladder[1].name == "b\xc3\xa9" && ladder[1].rating == "-" && ladder[1].rate.empty());
    const std::string games = R"({"items":[{"id":7,"received_at":1798709239,"mode":"1on1","map":"skull","has_demo":true,"players":[{"name":"\u00c8o","frags":44,"team":2},{"name":"x","username":"13k","frags":13,"team":1}],"series":{"score":[0,2],"winner_team":2,"maps":[{"map":"aerowalk"},{"map":"skull"}]}},{"id":-1},{"id":8,"players":[]}]})";
    const auto g = qw::parseLeagueGames(games);
    assert(g.size() == 1 && g[0].id == "7" && g[0].left == "13k" && g[0].right == "Ho" && g[0].score == "0 - 2" && g[0].won == 2 && g[0].maps == "aerowalk, skull" && g[0].demo);
    assert(qw::leagueDemo(g[0]).file == "qwleague_7.mvd" && qw::leagueDemo(g[0]).url == "https://qwleague.com/api/matches/7/demo");
    for (size_t n = 0; n < games.size(); n++) assert(qw::parseLeagueGames(games.substr(0, n)).empty());
    assert(qw::parseLadder(std::string(100000, '[')).empty());  // depth is limited
    qw::LeagueNews news;
    assert(qw::parseQueues(R"({"by_mode":{"1on1":2},"quick_play":{"by_mode":{"1on1":1}},"matchmaking_enabled":true})", news) && news.open && news.queues[0].waiting == 3 && !qw::parseQueues("{}", news));
    assert(qw::parseCups(R"({"items":[{"name":"A","status":"completed","team_count":8},{"name":"B","status":"signup"},{"name":"C","status":"draft"}]})").at(0).name == "B");
    assert(qw::parseSeason(R"({"season":{"name":"Season 1"}})") == "Season 1");
    const auto j = qw::parseLeagueJoin("setinfo qwleague_token aB3-_.x; spectator 0; cl_proxyaddr \"\"; connect br.qwleague.com:28501\r\n");
    assert(j && j->token == "aB3-_.x" && j->proxy.empty() && j->server == "br.qwleague.com:28501" && !j->spectator);
    assert(qw::parseLeagueJoin("setinfo qwleague_token a; cl_proxyaddr \"1.2.3.4:30000\"; connect 5.6.7.8:27500")->proxy == "1.2.3.4:30000");
    for (const char* bad : {"", "connect a:1", "setinfo qwleague_token a", "setinfo qwleague_token a; connect a:1; quit", "setinfo qwleague_token a\\b; connect a:1", "setinfo qwleague_token a; connect -x", "setinfo name a; connect a:1"})
        assert(!qw::parseLeagueJoin(bad));
    assert(qw::leaguePage("play") == "https://qwleague.com/play" && qw::leaguePage("//evil").empty());
    qw::Console c;
    c.remember("map dm6\nsetinfo qwleague_token a\n");
    assert(c.history() == "map dm6\n");
}

static void testLeagueAccount() {
    assert(qw::cookieOf(" qwl_session=aB.c-1; Path=/; HttpOnly", "qwl_session") == "aB.c-1" && qw::cookieOf("qwl_csrf=x", "qwl_session").empty() && qw::cookieOf("qwl_session=a\\b;", "qwl_session").empty());
    assert(qw::challengeOf("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk") == "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");  // RFC 7636
    assert(qw::randomText().size() == 43 && qw::randomText() != qw::randomText());
    assert(qw::queryValue("/callback?state=a&code=b%2Dc", "code") == "b-c" && qw::queryValue("/callback?xcode=1", "code").empty() && qw::queryValue("/x?code=%4", "code") == "%4");
    const auto me = qw::parseLeagueMe(R"({"username":"ana","suggested_continent":"sa","ping_cap_ms":9000,"elo":1500})");
    assert(me && me->name == "ana" && me->home == "sa" && !me->chosen && me->cap == 38 && me->rating == 1500 && !qw::parseLeagueMe("{}"));
    const std::string json = R"({"id":5,"status":"banning","mode":"1on1","my_user_id":2,"my_team":1,"now":1000,"vote_deadline":1020,"picks_per_player":1,"bans_per_player":2,
        "players":[{"user_id":3,"username":"bob","team":2,"elo":1400,"ranked":true},{"user_id":2,"username":"ana","team":1,"ready":true}],"pool":["dm4","dm6","../x"],
        "vote_counts":{"dm4":{"picks":1,"bans":0}},"my_votes":[{"map":"dm4","kind":"pick"}]})";
    qw::LeagueMatch m;
    assert(qw::parseLeagueMatch(json, m, 50) && m.stage == qw::LeagueMatch::Maps && m.until == 70 && m.seats.size() == 2 && m.seats[0].me && m.seats[1].rating == "1400");
    assert(m.pool.size() == 2 && m.pool[0].mine == 1 && m.pool[0].picks == 1 && m.pool[1].mine == 0 && m.seenEarly);
    assert(qw::parseLeagueMatch(R"({"id":5,"status":"active","server_host":"br.x.com","server_port":27500,"my_match_token":"t-1","my_routes":[{"key":"p","host":"1.2.3.4","port":30000}],"my_route":"p","players":[{"user_id":2,"username":"ana"}]})", m, 0));
    assert(m.join.server == "br.x.com:27500" && m.join.token == "t-1" && m.join.proxy == "1.2.3.4:30000" && m.seenEarly && m.seats[0].me);
    assert(qw::parseLeagueMatch(R"({"id":5,"status":"active","server_host":"a;quit","server_port":1,"my_match_token":"a b"})", m, 0) && m.join.server.empty() && m.join.token.empty());
    for (size_t n = 0; n < json.size(); n++) assert(!qw::parseLeagueMatch(json.substr(0, n), m, 0));
    auto pings = qw::parsePingTargets(R"({"targets":[{"host":"a.b","port":1,"region":"br"},{"host":"-x","port":1,"region":"br"},{"host":"c","port":0,"region":"br"}],"proxies":[{"host":"p","port":2,"proxy_id":9}]})");
    assert(pings.size() == 2 && pings[1].proxy == 9);
    pings[0].ms = 12.34, pings[0].replies = 7;
    assert(qw::pingsBody(pings) == R"({"results":[{"region":"br","median_ms":12.3,"replies":7,"probes":7}],"proxies":[{"proxy_id":9,"median_ms":null,"replies":0,"probes":7}]})");
    assert(qw::leagueFault(400, R"({"detail":"Nope"})") == "Nope" && !qw::leagueFault(0, "").empty());

    // the whole way with a site made of answers: sign in, search, accept, vote, server; and the session of the next run
    struct Site { std::mutex m; std::vector<std::string> asked; int step = 0; bool good = true; };
    const auto site = std::make_shared<Site>();
    const auto web = [site](std::function<bool()>) -> qw::Web {
        return [site](const qw::WebAsk& a) {
            const std::lock_guard l(site->m);
            site->asked.push_back(a.method + ' ' + a.path + ' ' + a.body);
            const auto is = [&](const char* p) { return a.path == p; };
            if (is("/api/login")) return a.body.find("se\\\"cret") == std::string::npos ? qw::WebAnswer{401, "{}", "", ""} : qw::WebAnswer{200, R"({"username":"ana","pref_continent":"sa"})", "S1", "C1"};
            if (a.session != "S1" || a.csrf != "C1") site->good = false;
            if (is("/api/me")) return qw::WebAnswer{200, R"({"username":"ana","pref_continent":"sa"})", "", ""};
            if (is("/api/queue/heartbeat")) return qw::WebAnswer{200, site->step == 0 ? R"({"status":"idle"})" : R"({"status":"matched","session_id":5})", "", ""};
            if (a.path.rfind("/api/pings/targets", 0) == 0) return qw::WebAnswer{200, R"({"targets":[{"host":"a","port":1,"region":"br"}]})", "", ""};
            if (is("/api/queue/join")) return site->step = 1, qw::WebAnswer{200, "{}", "", ""};
            if (is("/api/session/5/ready")) return site->step = 2, qw::WebAnswer{200, R"({"id":5,"status":"banning","pool":["dm4"],"players":[]})", "", ""};
            if (is("/api/session/5/vote")) return site->step = 3, qw::WebAnswer{200, "{}", "", ""};
            if (is("/api/session/5")) return qw::WebAnswer{200, site->step == 1 ? R"({"id":5,"status":"ready_check"})" : site->step == 2 ? R"({"id":5,"status":"banning","pool":["dm4"]})" : R"({"id":5,"status":"active","server_host":"h","server_port":27500,"my_match_token":"T"})", "", ""};
            return qw::WebAnswer{200, "{}", "", ""};
        };
    };
    const std::string file = "league_account.test";
    std::filesystem::remove(file);
    const auto measure = [](std::vector<qw::LeaguePing>& all, const std::function<bool()>&) { for (qw::LeaguePing& p : all) p.ms = 10, p.replies = 7; };
    const auto until = [](const qw::LeagueAccount& a, const std::function<bool(const qw::LeagueState&)>& good) {
        for (int i = 0; i < 400; i++) { if (good(a.state())) return true; std::this_thread::sleep_for(std::chrono::milliseconds(20)); }
        return false;
    };
    {
        qw::LeagueAccount a("x", web, file, measure);
        std::string password = "wrong";
        a.signIn("ana", password);
        assert(password.empty() && until(a, [](const auto& s) { return !s.note.empty() && s.busy.empty(); }) && !a.state().signedIn);
        password = "se\"cret";
        a.signIn("ana", password);
        assert(until(a, [](const auto& s) { return s.signedIn && s.known && s.busy.empty(); }) && a.state().me.name == "ana");
        a.search({"1on1", "aim", "x\"y"}, true);
        assert(until(a, [](const auto& s) { return s.match.stage == qw::LeagueMatch::Ready; }));
        a.ready();
        assert(until(a, [](const auto& s) { return s.match.stage == qw::LeagueMatch::Maps; }));
        a.vote("nope", true), a.vote("dm4", false);
        assert(until(a, [](const auto& s) { return s.match.stage == qw::LeagueMatch::On; }) && a.state().match.join.token == "T" && a.state().match.seenEarly);
        const std::lock_guard l(site->m);
        const auto has = [&](const std::string& line) { return std::find(site->asked.begin(), site->asked.end(), line) != site->asked.end(); };
        assert(site->good && has(R"(POST /api/queue/join {"modes":["1on1"],"quick_play":true})") && has(R"(POST /api/session/5/vote {"map":"dm4","kind":"ban"})"));
    }
    std::string kept;
    { std::ifstream f(file, std::ios::binary); kept.assign(std::istreambuf_iterator<char>(f), {}); }
    assert(!kept.empty() && qw::keptSecret(file) == "S1\nC1");
#ifdef _WIN32
    assert(kept.find("S1") == std::string::npos);  // sealed
#else
    assert((std::filesystem::status(file).permissions() & std::filesystem::perms(077)) == std::filesystem::perms::none);
#endif
    {
        qw::LeagueAccount a("x", web, file, measure);
        a.start();
        assert(until(a, [](const auto& s) { return s.known; }));
        a.signOut();
        assert(until(a, [](const auto& s) { return !s.signedIn; }) && !std::filesystem::exists(file));
    }
}

static void testShare() {
    qw::SpeedMeter m;
    for (int i = 0; i < 990; i++) m.frame(1.0);
    for (int i = 0; i < 10; i++) m.frame(10.0);
    m.frame(5000), m.frame(-1), m.frame(std::nan(""));
    qw::SpeedReport r{"1", "Linux", "C\"PU\n\xe9", std::string(200, 'g'), "maximo", "dm3", 32000, 1920, 1080};
    assert(!m.worth());
    m.fill(r);
    assert(r.fps == 917 && r.seconds == 1 && r.low >= 98 && r.low <= 100);
    const auto j = qw::readJson(qw::speedJson("ab", r));
    assert(j && (*j)["cpu"].str() == "C\"PU" && (*j)["gpu"].str().size() == 80 && (*j)["fps"].num() == 917 && (*j)["width"].num() == 1920);

    const std::string file = "share.test";
    std::filesystem::remove(file);
    std::mutex lock;
    std::vector<std::string> asked;
    int status = 200;
    const auto web = [&](std::function<bool()>) -> qw::Web { return [&](const qw::WebAsk& a) { const std::lock_guard l(lock); asked.push_back(a.path + a.body); return qw::WebAnswer{status, "{}", "", ""}; }; };
    const auto told = [](qw::Sharing& s) { for (;;) if (const std::string n = s.news(); !n.empty()) return n; };
    { qw::Sharing s(file, web); assert(s.said() == qw::Sharing::Say::Unasked); s.send(r); s.answer(false); s.send(r); }
    assert(asked.empty());  // nothing before a yes
    { qw::Sharing s(file, web); assert(s.said() == qw::Sharing::Say::No); s.answer(true); s.send(r); }
    assert(asked.size() == 1 && asked[0].rfind("/v1/report{\"id\":\"", 0) == 0);
    const std::string id = asked[0].substr(17, 32);
    status = 0;
    { qw::Sharing s(file, web); assert(s.said() == qw::Sharing::Say::Yes); s.forget(); assert(told(s).find("could not") != std::string::npos); s.send(r); }
    status = 200;
    { qw::Sharing s(file, web); assert(s.said() == qw::Sharing::Say::No); s.forget(); assert(told(s).find("was deleted") != std::string::npos); s.answer(true); s.send(r); }
    assert(asked.size() == 4 && asked[2] == "/v1/forget{\"id\":\"" + id + "\"}" && asked[3].find(id) == std::string::npos);
    std::filesystem::remove(file);
}

static void testMoments() {
    qw::MomentFinder f;
    f.powerups(10, "ana", 4194304);  // quad, two frags in it and one after
    const auto frag = [&](double t, const char* who) { f.death(t, {who, "caio", "rl"}); };
    frag(12, "ana");
    frag(13, "ana");
    f.powerups(40, "ana", 0);
    frag(41, "ana");
    for (const double t : {50, 54, 58}) frag(t, "bia");  // a run
    frag(70, "bia");                                     // too late for it, and too few
    f.death(71, {"ana", "", "rl", false, true});           // of their own team: no frag
    frag(72, "");                                        // a fall
    f.mark(60);
    f.powerups(80, "bia", 4194304 | 1048576);
    f.items(1, "ana", 100, 0, 1);                        // born: nothing taken
    f.items(2, "ana", 100, 200, 1 | 32768 | 32);           // red armor and rocket launcher
    f.items(3, "ana", 100, 150, 1 | 32768 | 32);           // hit
    f.items(4, "ana", 200, 200, 1 | 32768 | 32 | 65536);   // red again, and mega
    f.items(5, "ana", 0, 0, 0);
    f.items(6, "ana", 100, 100, 1 | 8192);                 // born with an armor
    const float here[3] = {1, 2, 3};
    f.place("ana", here), f.place("bia", here), f.place("ana", here);
    const auto r = f.finish();
    std::string taken;
    for (const auto& t : r.taken) taken += std::to_string(static_cast<int>(t.time)) + qw::kItemKinds[t.item].key + " ";
    assert(taken == "2rl 2ra 4ra 4mh " && r.names.size() == 2 && r.places.size() == 3 && r.places[2].first == 0);
    const std::vector<qw::DemoMoment> want = {{10, 'q', "ana", 2}, {50, 's', "bia", 3}, {60, 'm', "", 0}, {80, 'q', "bia", 0}, {80, 'p', "bia", 0}};
    assert(r.moments == want && r.deaths.size() == 9);
    std::atomic<bool> stop{false};
    assert(qw::demoMoments("no such file.mvd", stop).moments.empty());
}

static void testViewParts() {
    using P = std::array<uint32_t, 4>;
    assert((qw::viewPart(0, 1, 1920, 1080) == P{0, 0, 1920, 1080}));
    assert((qw::viewPart(0, 2, 1920, 1080) == P{0, 0, 959, 1080}) && (qw::viewPart(1, 2, 1920, 1080) == P{961, 0, 959, 1080}));
    assert((qw::viewPart(3, 4, 1920, 1080) == P{961, 541, 959, 539}) && (qw::viewPart(2, 3, 1920, 1080) == P{0, 541, 959, 539}));
    qw::SplitLook how{qw::SplitLook::Above};
    assert((qw::viewPart(0, 2, 1920, 1080, how) == P{0, 0, 1920, 539}) && (qw::viewPart(1, 2, 1920, 1080, how) == P{0, 541, 1920, 539}) && (qw::viewPart(1, 4, 1920, 1080, how) == P{961, 0, 959, 539}));
    how = {qw::SplitLook::Small, false, true, 0.25f};
    assert((qw::viewPart(0, 2, 1920, 1080, how) == P{0, 0, 1920, 1080}) && (qw::viewPart(1, 2, 1920, 1080, how) == P{1419, 21, 480, 270}) && (qw::viewPart(2, 4, 1920, 1080, how) == P{1419, 312, 480, 270}));
    for (const bool left : {false, true})
        for (const bool top : {false, true})
            for (size_t k = 1; k < 4; k++) {  // however large, none leaves the picture or covers another
                const P p = qw::viewPart(k, 4, 641, 361, {qw::SplitLook::Small, left, top, 0.5f}), q = qw::viewPart(k + 1, 5, 641, 361, {qw::SplitLook::Small, left, top, 0.5f});
                assert(p[0] + p[2] <= 641 && p[1] + p[3] <= 361 && q[1] != p[1]);
            }
    for (size_t k = 0; k < 4; k++) { const P p = qw::viewPart(k, 4, 641, 361); assert(p[0] + p[2] <= 641 && p[1] + p[3] <= 361); }
    for (const float d : {0.0f, 0.5f, 1.0f}) {  // the edge and the corner stay where they are; the middle grows; nothing passes the edge
        const qw::Wide w(d, 130);
        float u = w.tx, v = w.tx / 2;
        w.place(u, v);
        assert(std::fabs(u - 1) < 1e-4f && std::fabs(v - 0.5f) < 1e-4f);
        u = 0.01f, v = 0;
        w.place(u, v);
        assert(std::fabs(u * w.tx / 0.01f - w.zoom()) < 1e-3f && (d == 0 ? std::fabs(w.zoom() - 1) < 1e-5f : w.zoom() > 1.2f));
    }
    assert(std::fabs(qw::partFov(90, 2, 2) - 90) < 0.01f && std::fabs(qw::partFov(90, 2, 1) - 53.13f) < 0.01f);
}

static void testLightstyle() {
    SvcParser p{SvcEvents{}};
    MsgWriter w;
    w.u8(svc_lightstyle); w.u8(1); w.str("mmnmmommommnonmmonqnmmo");
    w.u8(svc_lightstyle); w.u8(200); w.str("a");  // out of range: read and ignored
    w.u8(svc_centerprint); w.str("Countdown: 3\nduel");
    MsgReader r(w.buf.data(), w.size());
    p.parse(r, 1, 2);
    assert(p.lightstyles[1] == "mmnmmommommnonmmonqnmmo" && p.lightstyles[0].empty());
    assert(p.centerprint == "Countdown: 3\nduel" && p.centerprintCount == 1);
    // A map change (new serverdata) forgets the old map's state: no stale entity, player or lightstyle (A4).
    p.validSequence = 5;
    p.frames[5 & kUpdateMask].entities.push_back(EntityState{});
    p.playerStates[2].sequence = 5;
    MsgWriter sd;
    sd.u8(svc_serverdata); sd.s32(kProtocolVersion); sd.s32(2); sd.str("qw"); sd.u8(128); sd.str("next");
    for (int i = 0; i < 10; ++i) sd.f32(0);
    MsgReader r2(sd.buf.data(), sd.size());
    p.parse(r2, 2, 3);
    assert(p.validSequence == 0 && p.frames[5 & kUpdateMask].entities.empty() && p.playerStates[2].sequence == 0);
    assert(p.lightstyles[1].empty() && p.models.size() == 1);
}

static void testParticles() {
    SvcParser p{SvcEvents{}};
    MsgWriter w;
    w.u8(svc_temp_entity); w.u8(3); for (int i = 0; i < 3; i++) w.s16(0);             // TE_EXPLOSION
    w.u8(svc_temp_entity); w.u8(2); w.u8(2); for (int i = 0; i < 3; i++) w.s16(80);    // TE_GUNSHOT, count 2
    w.u8(svc_temp_entity); w.u8(14); for (int i = 0; i < 3; i++) w.s16(0);            // FTE type: parsed, not drawn
    MsgReader r(w.buf.data(), w.size());
    p.now = 5;
    p.parse(r, 1, 2);
    assert(p.tempEventCount == 2 && p.tempEvents.size() == 2 && p.tempEvents[1].count == 2 && p.tempEvents[1].pos[0] == 10);
    qw::Particles parts;
    parts.feed(p, p.now);
    assert(parts.live().size() == 1024 + 40);
    parts.feed(p, p.now);  // nothing new
    assert(parts.live().size() == 1024 + 40);
    p.now = 5.45;   // sparks live at most 0.4 s; explosion particles fade through their ramp
    parts.run(p.now);
    assert(parts.live().size() < 1024 && !parts.live().empty());
    p.now = 11;
    parts.run(p.now);
    assert(parts.live().empty());
    const float a[3] = {0, 0, 0}, b[3] = {30, 0, 0}, far[3] = {500, 0, 0};
    parts.trail(7, 1, a, 11);  // first sight: nothing yet
    assert(parts.live().empty());
    parts.trail(7, 1, b, 11);  // 30 units of rocket trail: a particle every 3 units
    assert(parts.live().size() == 10);
    parts.trail(9, 1, a, 11);
    for (int i = 1; i <= 90; i++) { const float at[3] = {i / 3.0f, 0, 0}; parts.trail(9, 1, at, 11); }  // the same way in 90 frames
    assert(parts.live().size() == 20);
    parts.trail(7, 1, far, 11);  // teleport-sized jump: no trail
    parts.trail(8, 8, a, 11);    // EF_ROTATE only: no trail
    assert(parts.live().size() == 20);
}

static void testEffects() {
    SvcParser p{SvcEvents{}};
    MsgWriter w;
    w.u8(svc_temp_entity); w.u8(3); for (int i = 0; i < 3; i++) w.s16(0);           // TE_EXPLOSION
    w.u8(svc_temp_entity); w.u8(2); w.u8(255); for (int i = 0; i < 3; i++) w.s16(80);  // TE_GUNSHOT, a hostile count
    MsgReader r(w.buf.data(), w.size());
    p.now = 5;
    p.parse(r, 1, 2);
    {   // the new look, and each kind off by itself
        qw::Effects n;
        bool c = false;
        n.feed(p, nullptr);
        const auto all = n.take(c);
        const auto has = [](const std::vector<qw::FxParticle>& v, qw::FxParticle::Shape k) {
            return std::any_of(v.begin(), v.end(), [&](const qw::FxParticle& q) { return q.shape == static_cast<float>(k); });
        };
        assert(has(all, qw::FxParticle::Plasma) && has(all, qw::FxParticle::Mote) && !has(all, qw::FxParticle::Fire) && !has(all, qw::FxParticle::Scar));  // no wall, no scar
        n.explosions = 3;  // an imported r_explosiontype does not hide it
        n.effect({3, 1, {0, 0, 0}, 5}, nullptr);
        assert(has(n.take(c), qw::FxParticle::Plasma));
        const float a[3] = {0, 0, 0};
        n.trail(1, 1, a, 5);
        for (int i = 1; i <= 60; i++) { const float at[3] = {float(i), 0, 0}; n.trail(1, 1, at, 5); }
        float end = 0;  // the pieces of the ribbon join, in place and in length
        for (const qw::FxParticle& q : n.take(c))
            if (q.shape == static_cast<float>(qw::FxParticle::Ribbon)) {
                assert(q.org[0] == end && q.drag == end && q.gravity == end + q.vel[0]);
                end += q.vel[0];
            }
        assert(end == 60);
        n.blasts = n.trails = n.impacts = n.gore = n.gates = qw::Effects::None;
        for (int type : {0, 1, 2, 3, 4, 11, 12, 13}) n.effect({type, 9, {0, 0, 0}, 5}, nullptr);
        n.trail(1, 1, a, 5);
        assert(n.take(c).empty());
    }
    qw::Effects fx;
    fx.blasts = fx.trails = fx.impacts = fx.gore = fx.gates = fx.bolts = qw::Effects::Fire;
    fx.feed(p, nullptr);
    bool clear = false;
    auto out = fx.take(clear);
    assert(clear && out.size() > 80 && out.size() < 300);
    for (const qw::FxParticle& q : out) {
        assert(q.born >= 0 && q.born < 0.2f && q.life > 0 && q.life < 4 && q.size0 > 0);
        for (int k = 0; k < 3; k++) assert(std::isfinite(q.vel[k]) && std::fabs(q.vel[k]) < 1000);
    }
    fx.feed(p, nullptr);  // nothing new
    assert(fx.take(clear).empty() && !clear);
    const float a[3] = {0, 0, 0}, b[3] = {30, 0, 0}, far[3] = {500, 0, 0};
    fx.trail(7, 1, a, 5);
    assert(fx.take(clear).empty());
    fx.trail(7, 1, b, 5);  // a puff every 5 units, however the way is cut up
    size_t whole = 0, cut = 0;
    for (const qw::FxParticle& q : fx.take(clear)) whole += q.shape == static_cast<float>(qw::FxParticle::Fire);
    fx.trail(8, 1, a, 5);
    for (int i = 1; i <= 30; i++) { const float at[3] = {float(i), 0, 0}; fx.trail(8, 1, at, 5); }
    for (const qw::FxParticle& q : fx.take(clear)) cut += q.shape == static_cast<float>(qw::FxParticle::Fire);
    assert(whole == 6 && cut == 6);
    fx.trail(7, 1, far, 5);  // teleport-sized jump: no trail
    fx.trail(9, 8, a, 5);    // EF_ROTATE only: no trail
    {   // r_rockettrail's looks: every one but 0 leaves something, plasma is blue, the fuel rod green
        assert(qw::trailOf(1, 1) == 1 && qw::trailOf(2, 1) == 2 && qw::trailOf(1, 2) == 2 && qw::trailOf(2, 2) == 1 && qw::trailOf(1, 0) == 0 && qw::trailOf(8, 5) == 8);
        qw::Effects t;
        t.trails = qw::Effects::Fire;
        for (int kind = 2; kind <= 12; kind++) {
            t.trail(kind, qw::trailOf(1, kind), a, 5);
            t.trail(kind, qw::trailOf(1, kind), b, 5);
            const auto left = t.take(clear);
            assert(!left.empty());
            for (const qw::FxParticle& q : left) {
                if (q.shape != static_cast<float>(qw::FxParticle::Fire)) continue;
                assert(kind != 8 || q.color0[2] > q.color0[0]);
                assert(kind != 10 || q.color0[1] > q.color0[0]);
            }
        }
        const float up[3] = {0, 0, 30};
        t.trail(20, qw::trailOf(1, 11), a, 5);  // straight up: the spiral still has a side
        t.trail(20, qw::trailOf(1, 11), up, 5);
        for (const qw::FxParticle& q : t.take(clear)) assert(std::isfinite(q.org[0]) && std::fabs(std::hypot(q.org[0], q.org[1]) - 5) < 0.01f);
    }
    assert(fx.take(clear).empty());
    p.now = 1;  // the clock went back: another demo
    fx.feed(p, nullptr);
    fx.take(clear);
    assert(clear);
    // a cfg from before r_bloom: only the qwnext preset moves to the new effects
    assert(qw::Settings::parse("r_particles 1\ngfx_preset qwnext\n").particles == 2);
    {
        const qw::Settings m = qw::Settings::parse("gfx_preset maximo\n");
        const auto fav = qw::Settings::parse(qw::Settings::parse("fav_server 1.2.3.4:27500\nfav_server a.b:1\nfav_server a.b:1\nfav_server x;quit\n").serialize()).favourites;
        assert(fav.size() == 2 && fav[1] == "a.b:1");
        assert(m.fsr == 1 && !qw::Settings::parse(qw::Settings::parse("r_fsr 0\n").serialize()).fsr);
        assert(qw::Settings::parse(qw::Settings::parse("r_fsr 2\n").serialize()).fsr == 2 && qw::Settings::parse("r_fsr 4\n").fsr == 1);
        qw::Camera eye;  // there and back: fromPicture undoes viewProjection
        eye.angles[0] = 20, eye.angles[1] = 130, eye.angles[2] = 5;
        const float at[3] = {-300, 250, -90}, aspect = 16.0f / 9;
        const qw::Mat4 there = qw::viewProjection(eye, aspect), back = qw::fromPicture(eye, aspect);
        float c[4], w[4];
        for (int i = 0; i < 4; i++) c[i] = there[i] * at[0] + there[4 + i] * at[1] + there[8 + i] * at[2] + there[12 + i];
        for (int i = 0; i < 4; i++) w[i] = back[i] * c[0] / c[3] + back[4 + i] * c[1] / c[3] + back[8 + i] * c[2] / c[3] + back[12 + i];
        for (int i = 0; i < 3; i++) assert(std::fabs(w[i] / w[3] - at[i]) < 0.5f);
        assert(m.lowLatency == 1 && !qw::Settings::parse(qw::Settings::parse("r_lowlatency 0\n").serialize()).lowLatency);
        assert(qw::Settings::parse(qw::Settings::parse("r_lowlatency 2\n").serialize()).lowLatency == 2);
        assert(m.gfxPreset == "maximo" && m.bloom && m.sky3d && m.newWorld && m.anisotropy == 16);
    }
    const qw::Settings old = qw::Settings::parse("r_particles 1\ngfx_preset competitivo\n");
    int wa = 0;
    assert(qw::Settings::parseWaterAlpha("0.6", wa) && wa == 60 && !qw::Settings::parseWaterAlpha("0", wa) && !qw::Settings::parseWaterAlpha("nan", wa) && wa == 60);
    {
        int c = 5;
        assert(qw::Settings::parseRgb("255 0 16", c) && c == 0xff0010 && qw::Settings::rgbText(c) == "255 0 16");
        assert(!qw::Settings::parseRgb("256 0 0", c) && !qw::Settings::parseRgb("1 2", c) && !qw::Settings::parseRgb("1 2 3 4", c) && !qw::Settings::parseRgb("-1 2 3", c) && c == 0xff0010);
        assert(qw::Settings::parseRgb("off", c) && c == -1);
        const auto s = qw::Settings::parse(qw::Settings::parse("r_skycolor 1 2 3\nr_underwatercolor 0 0 0\nv_contentblend 0.25\n").serialize());
        assert(s.mapColors[4] == 0x010203 && s.mapColors[5] == 0 && s.mapColors[0] == -1 && s.contentBlend == 25);
    }
    assert(old.waterAlpha == 100 && qw::Settings::parse(qw::Settings::parse("r_wateralpha 0.3\n").serialize()).waterAlpha == 30);
    assert(old.particles == 1 && !old.bloom && !old.colorLights && qw::Settings::parse("gfx_preset qwnext\n").colorLights);
    assert(qw::Settings::parse("gfx_preset classico\n").particles == 1 && qw::Settings::parse("").particles == 2);
    assert(qw::Settings::parse("r_particles 1\nr_bloom 1\n").particles == 1);
}

static void testSky() {
    const std::vector<uint8_t> px = skyNoise();
    const int n = kSkyNoise;
    assert(px.size() == static_cast<size_t>(n) * n * n * 2);
    for (int c = 0; c < 2; c++) {
        auto at = [&](int x, int y, int z) { return static_cast<int>(px[(x % n + n * (y % n + static_cast<size_t>(n) * (z % n))) * 2 + c]); };
        std::array<int, 256> count{};
        double inside[3] = {0, 0, 0}, seam[3] = {0, 0, 0};  // mean step to the next texel, and across the edge of the cube
        for (int z = 0; z < n; z++)
            for (int y = 0; y < n; y++)
                for (int x = 0; x < n; x++) {
                    count[at(x, y, z)]++;
                    const int step[3] = {std::abs(at(x + 1, y, z) - at(x, y, z)), std::abs(at(x, y + 1, z) - at(x, y, z)), std::abs(at(x, y, z + 1) - at(x, y, z))};
                    const bool edge[3] = {x == n - 1, y == n - 1, z == n - 1};
                    for (int k = 0; k < 3; k++) (edge[k] ? seam : inside)[k] += step[k] / (edge[k] ? 1.0 : n - 1.0) / n / n;
                }
        for (const int v : count) assert(v == n * n * n / 256);  // every value as common as any other
        for (int k = 0; k < 3; k++) assert(seam[k] < inside[k] * 1.4);  // it repeats without a seam
    }

    std::array<uint8_t, 768> pal{};
    for (int k = 0; k < 3; k++) { pal[5 * 3 + k] = 100; pal[6 * 3 + k] = 200; pal[7 * 3 + k] = 40; pal[8 * 3 + k] = 255; }
    WorldTexture t{"SKY1", 16, 8, std::vector<uint8_t>(128, 0)};
    auto fill = [&](uint32_t from, uint32_t to, auto colour) {
        for (uint32_t y = 0; y < t.height; y++)
            for (uint32_t x = from; x < to; x++) t.pixels[y * t.width + x] = colour(x, y);
    };
    fill(0, 8, [](uint32_t x, uint32_t y) { return static_cast<uint8_t>(x < 4 ? 0 : y == 0 ? 6 : 5); });
    fill(8, 16, [](uint32_t, uint32_t) { return uint8_t{7}; });
    SkyTones s = skyTones(t, pal);
    assert(s.clouds && s.cover == 0.5f && s.tone[0] >> 24 == 128 && (s.tone[1] & 255) == 200 && s.tone[2] == 0xff282828u);
    std::vector<uint8_t> rgba(128 * 4);
    for (size_t i = 0; i < 128; i++) for (int k = 0; k < 3; k++) rgba[i * 4 + k] = pal[t.pixels[i] * 3 + k];
    skyAlpha(t, rgba);
    assert(rgba[3] == 0 && rgba[0] == 112 && rgba[4 * 4 + 3] == 255 && rgba[4 * 4] == 200 && rgba[8 * 4 + 3] == 255 && rgba[8 * 4] == 40);
    fill(0, 8, [](uint32_t, uint32_t) { return uint8_t{0}; });
    assert(skyTones(t, pal).clouds);  // nothing in front: what is behind makes the clouds
    fill(8, 16, [](uint32_t x, uint32_t y) { return static_cast<uint8_t>(x == 9 && y == 3 ? 8 : 0); });
    assert(!skyTones(t, pal).clouds);  // stars only: stays as Quake draws it
    t.pixels.clear();
    {  // a grate: colour 255 is a hole, also in a larger picture of it, and takes the colour of the bars
        WorldTexture g;
        g.name = "{grate";
        g.width = g.height = 2;
        g.pixels = {255, 1, 255, 1};
        Picture p{4, 4, std::vector<uint8_t>(64, 200)};
        p.rgba[0] = 9;
        cutHoles(g, p);
        assert(hasHoles(g.name) && !hasHoles("grate") && !hasHoles(""));
        assert(p.rgba[0] == 200 && p.rgba[3] < 128 && p.rgba[7] < 128 && p.rgba[11] >= 128 && p.rgba[15] >= 128);
        g.pixels.clear();
        cutHoles(g, p);
        assert(p.rgba[3] == 255);
    }
    assert(!skyTones(t, pal).clouds && isSky("SKY1") && isSky("sky4") && !isSky("sk") && !isSky("wsky"));

    {   // a free map takes the pixels it lacks from the player's own copy, by name and size
        std::vector<WorldTexture> bare(3), full(3);
        bare[0].name = "Wall1", bare[1].name = "wall2", bare[2].name = "wall3";
        full[0].name = "wall1", full[1].name = "wall2", full[2].name = "wall3";
        for (auto& t : bare) t.width = t.height = 2, t.pixels = {7, 7, 7, 7};
        for (auto& t : full) t.width = t.height = 2, t.pixels = {1, 2, 3, 4};
        bare[1].pixels = {5, 6, 5, 6}, full[2].width = 4, full[2].pixels.resize(8);
        assert(borrowTextures(bare, full) == 1 && bare[0].pixels == full[0].pixels && bare[1].pixels[1] == 6 && bare[2].pixels[0] == 7);
    }
    assert(graphicsName("sb_findroutes") && graphicsName("qtv_adjustmaxspeed") && !graphicsName("switch") && !graphicsName("time5"));
    assert(graphicsName("gl_caustics") && graphicsName("vid_restart") && !graphicsName("ready") && !graphicsName("say") && !graphicsName("rpickup"));
    const Settings plain = Settings::parse("gfx_preset classico\n"), fine = Settings::parse("gfx_preset qwnext\nr_msaa 3\nr_anisotropy 32\n");
    assert(plain.msaa == 0 && plain.anisotropy == 1 && fine.msaa == 0 && fine.anisotropy == 16);
    assert(Settings::parse(Settings::parse("r_msaa 8\nr_anisotropy 2\n").serialize()).msaa == 8 && Settings::parse("r_anisotropy 2\n").anisotropy == 2);
    assert(Settings().sky3d && Settings::parse("gfx_preset qwnext\n").sky3d && !Settings::parse("gfx_preset classico\n").sky3d);
    assert(!Settings::parse(Settings::parse("gfx_preset qwnext\nr_sky3d 0\n").serialize()).sky3d && Settings::parse("gfx_preset minimo\nr_sky3d 1\n").sky3d);
}

static void testSprite() {
    std::vector<uint8_t> f;
    auto i32 = [&](int32_t v) { for (int k = 0; k < 4; k++) f.push_back(static_cast<uint8_t>(v >> (8 * k))); };
    f = {'I', 'D', 'S', 'P'};
    i32(1); i32(2); i32(0); i32(4); i32(2); i32(2); i32(0); i32(0);  // version, type, radius, w, h, 2 frames, beam, sync
    i32(0); i32(-2); i32(1); i32(4); i32(2);                           // single frame: origin (-2, 1), 4x2
    for (uint8_t c : {1, 2, 3, 255, 4, 5, 6, 7}) f.push_back(c);
    i32(1); i32(2); i32(0); i32(0);                                    // group of 2, intervals
    for (int g = 0; g < 2; g++) { i32(0); i32(0); i32(1); i32(1); f.push_back(static_cast<uint8_t>(9 + g)); }
    auto sp = qw::loadSprFrames(f);
    assert(sp && sp->size() == 2 && (*sp)[0].skinWidth == 4 && (*sp)[0].skin[3] == 255 && (*sp)[1].skin[0] == 9);
    assert((*sp)[0].flags == qw::kMdlSpriteFlag && (*sp)[0].poses.size() == 6 && (*sp)[0].poses[1].pos[1] == -2 && (*sp)[0].poses[2].pos[2] == -1);
    f.pop_back();
    assert(!qw::loadSprFrames(f));  // truncated
}

static void testStatics() {
    SvcParser p{SvcEvents{}};
    p.models = {"", "maps/x.bsp", "progs/flame.mdl", "*3"};
    MsgWriter w;
    for (int m : {2, 3, 0}) {  // a torch, a func_illusionary, and nothing at all
        w.u8(svc_spawnstatic);
        for (int v : {m, 1, 0, 2}) w.u8(static_cast<uint8_t>(v));  // model, frame, colormap, skin
        for (int v : {10, 20, 30}) { w.s16(static_cast<int16_t>(v * 8)); w.u8(64); }
    }
    MsgReader r(w.buf.data(), w.size());
    p.parse(r, 1, 2);
    Scene s;
    buildScene(p, -1, s);
    assert(p.statics.size() == 3 && s.entities.size() == 2 && s.entities[0].model == "progs/flame.mdl" && s.entities[1].model == "*3");
    const SceneEntity& e = s.entities[0];
    assert(flameKind(e) == 1 && flameKind(s.entities[1]) == 0);
    Effects fx;  // it burns without a gap however time is cut up, is burning already when first seen, and not far away
    bool clear = false;
    const float eye[3] = {0, 0, 0}, far[3] = {5000, 0, 0};
    std::vector<float> born;
    for (const double t : {10.0, 10.01, 10.5, 11.25})
        { fx.flames(s, eye, t); for (const FxParticle& q : fx.take(clear)) if (q.shape == static_cast<float>(FxParticle::Flame)) born.push_back(q.born); }
    assert(born.size() == 19 && born.front() == -1);
    for (size_t i = 1; i < born.size(); i++) assert(born[i] - born[i - 1] == 0.125f);
    fx.flames(s, far, 13);
    assert(fx.take(clear).empty());
    assert(e.frame == 1 && e.skinnum == 2 && e.origin[2] == 30 && e.angles[1] == 90 && e.number != s.entities[1].number && e.number >= kRdMaxEdicts);
}

static void testLights() {
    SvcParser p{SvcEvents{}};
    MsgWriter w;
    w.u8(svc_temp_entity); w.u8(3);  // TE_EXPLOSION at (8, 0, 0)
    for (int v : {64, 0, 0}) w.s16(v);
    w.u8(svc_muzzleflash); w.s16(2);  // player slot 1
    MsgReader r(w.buf.data(), w.size());
    p.now = 10;
    p.parse(r, 1, 2);
    assert(p.explosions[0].start == 10 && p.muzzleFlash[1] == 10);
    p.now = 10.25;
    Scene sc;
    buildScene(p, -1, sc);  // no current player: only the explosion light, 350 - 300 * 0.25
    assert(sc.lights.size() == 1 && sc.lights[0].radius == 275 && !sc.lights[0].extra && sc.lights[0].color[0] > sc.lights[0].color[2] && sc.lights[0].origin[0] == 8);
    p.now = 10.6;
    buildScene(p, -1, sc);  // past 0.5 s: the light is gone, the sprite stays
    assert(sc.lights.empty() && sc.entities.size() == 1);
}

static void testPickViews() {
    const auto p = std::make_unique<qw::SvcParser>(qw::SvcEvents{});
    const char* teams[] = {"red", "red", "blue", "blue"};
    for (size_t i = 0; i < 4; i++) {
        p->players[i].userinfo = std::string("\\name\\p\\team\\") + teams[i];
        p->players[i].frags = static_cast<int>(i);
        p->playerStates[i].sequence = 5;
    }
    using V = std::vector<int>;
    V v;
    int before = -1;
    qw::pickViews(*p, 0, 1, v, before);
    assert(v == V{3});  // the other team, most frags
    qw::pickViews(*p, 3, 1, v, before);
    assert(v == V{0});  // they change places
    qw::pickViews(*p, 3, 3, v, before);
    assert((v == V{0, 2, 1}));  // who has a view keeps it; then the team seen least, on a tie the most frags
    p->playerStates[0].sequence = 4;  // left
    qw::pickViews(*p, 3, 3, v, before);
    assert((v == V{2, 1}));
    qw::pickViews(*p, 3, 1, v, before);
    assert(v == V{2});
    qw::pickViews(*p, 3, 0, v, before);
    assert(v.empty());
}

static void testDirectorViews() {
    qw::Director d;
    std::vector<qw::Watched> p;
    for (int k = 0; k < 8; k++) p.push_back({k, 100, 0, 0, 0, k < 4 ? "a" : "b"});
    assert(d.layout(0, p) == 1);  // nothing goes on
    for (auto& w : p) w.health = 60;
    assert(d.layout(1, p) == 4);  // everyone is hurt
    assert(d.layout(5, p) == 4);  // it holds
    assert(d.layout(20, p) == 1);
    std::vector<int> v{0, 4};
    p[2].armor = 200;  // the best of his team, and 5 and 0 are as they were
    d.spread(21, v, p);
    assert((v == std::vector<int>{2, 4}));
    p[3].armor = 200, p[3].items = 4194304;
    d.spread(22, v, p);
    assert(v[0] == 2);  // a cut holds for 4 s
    d.spread(26, v, p);
    assert((v == std::vector<int>{3, 4}));
}

static void testDirector() {
    qw::Director d;
    std::vector<qw::Watched> two{{3, 100, 0, 1, 0}, {7, 100, 200, 32, 0}};
    assert(d.pick(0, -1, two) == 7);         // the stronger one
    two[0] = {3, 250, 200, 32 | 4194304, 0};  // quad
    assert(d.pick(1, 7, two) == 7);          // a cut holds
    assert(d.pick(5, 7, two) == 3);
    two[0].health = 0;
    assert(d.pick(6, 3, two) == 3);          // the death is seen first
    assert(d.pick(7, 3, two) == 7);
    assert(d.pick(8, 7, {}) == 7);           // nobody: stay
    two = {{3, -1000, 0, 0, 0}, {7, -1000, 0, 0, 0}};
    qw::Director blind;  // no team info: the frags tell
    assert(blind.pick(0, 3, two) == 3);
    two[1].frags = 2;
    assert(blind.pick(5, 3, two) == 7);
}

static void testChatFilter() {
    assert(qw::withoutColors("&cf00red&r {white} a & b &c") == "red white a & b &c" && qw::withoutColors("&cxyz") == "&cxyz");
    qw::FloodGuard guard;
    for (int i = 0; i < 4; i++) assert(guard.wait(10 + i * 0.1, 4, 4) == 0), guard.sent(10 + i * 0.1);
    assert(guard.wait(10.5, 4, 4) > 3 && guard.wait(14.1, 4, 4) == 0 && guard.wait(10.5, 0, 4) == 0);  // the first of the four counts
    qw::Teamplay known([](const std::string&) { return std::optional<std::string>{}; });
    for (const std::string& n : qw::Teamplay::macroNames()) assert(known.macro(n));
    using namespace qw;
    const std::vector<std::string> names{"me", "bob", "bob: x", "spec", ""}, teams{"red", "blue", "red", "", ""};
    assert(readChat("bob: hi", names).slot == 1 && readChat("(bob): hi", names).kind == ChatLine::kTeam && readChat("bob: x: hi", names).slot == 2);
    assert(qw::Settings::parse("r_drawflat 1\n").vars.at("r_drawflat") == "1" && !qw::Settings::parse("r_drawflat 0\n").vars.contains("r_drawflat"));
    using qw::chatSound;
    assert(chatSound(ChatLine::kAll, false, 1) == std::string("s_mm1") && chatSound(ChatLine::kTeam, false, 2) == std::string("s_mm2") && chatSound(ChatLine::kTeam, true, 1) == std::string("s_spec"));
    assert(chatSound(ChatLine::kNone, false, 1) == std::string("s_otherchat") && !*chatSound(ChatLine::kAll, false, 2) && !*chatSound(ChatLine::kTeam, false, 0));
    assert(readChat("[SPEC] spec: hi", names).kind == ChatLine::kSpec && readChat("bob died", names).kind == ChatLine::kNone && readChat(": hi", names).slot == -1);
    std::map<std::string, double> v{{"ignore_flood_duration", 4}};
    ChatFilter f;
    const auto hides = [&](const char* s, double t = 0, int me = 0) { return f.hides(s, names, teams, me, true, t, [&](const char* n) { return v[n]; }); };
    assert(!hides("bob: hi"));
    f.players.insert("bob");
    assert(hides("bob: hi") && !hides("(bob): hi") && !hides("bob died"));  // the team is heard
    v["ignore_mode"] = 1;
    assert(hides("(bob): hi"));
    f.players = {"me"};
    f.teams = {"blue"};
    assert(!hides("me: hi") && hides("bob: hi"));
    f = {};
    v["ignore_opponents"] = 1;
    assert(hides("bob: hi") && !hides("bob: x: hi") && !hides("bob: hi", 0, -1));
    v["ignore_opponents"] = 0;
    f.players.clear();
    v["msg_filter"] = 1;
    assert(hides("bob: hi") && hides("[SPEC] spec: hi") && !hides("(bob): hi") && !hides("bob died"));
    v["msg_filter"] = 2;
    assert(!hides("bob: hi") && hides("(bob): hi"));
    v["msg_filter"] = 0;
    assert(!hides("[someone]: hi"));
    v["ignore_qizmo_spec"] = 1;
    assert(hides("[someone]: hi") && !hides("[QTV] someone: hi") && !hides("bob: [x]: hi"));
    v["ignore_qizmo_spec"] = 0;
    v["ignore_spec"] = 1;
    assert(hides("[SPEC] spec: hi") && !hides("[SPEC] spec: hi", 0, -1));
    v["ignore_flood"] = 1;
    assert(!hides("bob: a", 10) && hides("bob: a", 13) && !hides("bob: a", 14.5) && !hides("bob: b", 14.6));

    Settings s;
    assert(s.setTrigger({"msg_trigger", "gotquad", "You got the Quad"}) && s.setTrigger({"msg_trigger", "hi", "hello", "-l", "3"}) && !s.setTrigger({"msg_trigger", "x", "y", "-l", "9"}));
    const Settings back = Settings::parse(s.serialize());
    assert(back.triggers.size() == 2 && back.triggers[0].text == "You got the Quad" && back.triggers[1].level == 3);
    assert(triggered(back.triggers, {2, "You got the Quad Damage"}) == std::vector<std::string>{"gotquad"} && triggered(back.triggers, {2, "hello"}).empty());
    assert(triggered(back.triggers, {3, "bob: hello"}).size() == 1 && triggered(back.triggers, {3, "bob: hello f_version"}).empty());
    assert(rulesetOf("qcon").noTriggers && !rulesetOf("default").noTriggers);
}

static void testMouse() {
    std::map<std::string, std::string> v = qw::scriptDefaults();
    const qw::MouseVar var = [&](const char* n) { return v.at(n); };
    auto near = [](double a, double b) { return std::fabs(a - b) < 1e-3; };
    qw::Mouse m;
    auto one = [&](float x) { m.reset(); return m.step(x, 0, 0.001, 3, var).x; };  // x counts in 1 ms
    assert(near(one(10), 30));  // no acceleration
    v["m_accel"] = "0.5";       // Quake's: sensitivity + (speed * accel)^(power - 1)
    assert(near(one(10), 10 * 8));
    v["m_accel_senscap"] = "4";
    assert(near(one(10), 40));
    v["m_accel_senscap"] = v["m_accel"] = "0";
    v["m_accel_type"] = "2";
    v["m_accel_linear_accel"] = "0.1";
    v["m_accel_linear_offset"] = "5";
    assert(near(one(4), 12) && near(one(10), 10 * 3 * 1.5));
    v["m_accel_linear_cap"] = "1.2";
    assert(near(one(10), 36));
    {  // MouseRate: a mouse of 4000 Hz, then one that skips every other report, then a slow hand
        qw::MouseRate rate;
        uint64_t at = 1000000000;
        for (int i = 0; i < 8000; i++) rate.add(at += 250000, 5, 0);
        assert(rate.result().hz == 4000 && rate.result().full == 100 && rate.result().gap < 0.3f);
        for (int i = 0; i < 4000; i++) rate.add(at += 500000, 5, 0);
        assert(rate.result().hz == 4000 && rate.result().full >= 45 && rate.result().full <= 55);
        rate.reset();
        for (int i = 0; i < 8000; i++) rate.add(at += 250000, 1, 0);
        assert(rate.result().hz == 0);
        for (int i = 0; i < 300; i++) rate.add(at += i % 20 ? 1000000 : 500000000, 9, 0);  // it stops all the time
        assert(rate.result().hz == 0);
    }
    m.reset();  // 4000 frames a second and a mouse that reports 1000 times: the same speed as at 1000
    for (int i = 0; i < 3; i++) assert(m.step(0, 0, 0.00025, 3, var).x == 0);
    v["m_accel_linear_cap"] = "0";
    assert(near(m.step(10, 0, 0.00025, 3, var).x, 45));
    v["m_accel_type"] = "7";
    v["m_accel_custom_points"] = "10,2;0,1";
    assert(near(qw::mouseAccel(5, var), 1.5) && near(qw::mouseAccel(50, var), 2));
    v["m_accel_natural_accel"] = "0.1";
    for (const char* legacy : {"0", "1"})  // every curve: finite, and from 1 up at any speed
        for (int type = 1; type <= 4; type++) {
            v["m_accel_type"] = std::to_string(type);
            v["m_accel_legacy"] = legacy;
            for (double s : {0.0, 0.01, 1.0, 20.0, 500.0}) assert(qw::mouseAccel(s, var) >= 0.999 && qw::mouseAccel(s, var) < 1000);
        }
    v["m_accel_type"] = "5";
    assert(near(qw::mouseAccel(6, var), 1) && qw::mouseAccel(1, var) < 1 && qw::mouseAccel(60, var) > 1.4);
    v["m_accel_type"] = "0";
    v["m_filter"] = "1";
    m.reset();
    assert(near(m.step(10, 0, 0.001, 3, var).x, 15) && near(m.step(0, 0, 0.001, 3, var).x, 15) && m.step(0, 0, 0.001, 3, var).x == 0);
}

static void testVwep() {
    qw::SvcParser p({});
    p.readVwep("//vwep vwplayer w_axe - models/x.md3\n");
    assert((p.vwep == std::vector<std::string>{"progs/vwplayer.mdl", "progs/w_axe.mdl", "-", "models/x.md3"}));
    p.readVwep("//vwep ../../x");
    assert(p.vwep.size() == 4);  // refused
    p.models = {"", "maps/dm3.bsp", "progs/player.mdl"};
    p.playerModel = 2;
    p.lastSequence = 5;
    p.playerStates[0].sequence = p.playerStates[1].sequence = 5;
    p.playerStates[0].modelindex = p.playerStates[1].modelindex = 2;
    p.playerStates[1].weapon = 1;
    qw::Scene sc;
    qw::SceneOptions o;
    o.vwep = &p.vwep;
    auto names = [&] { std::string s; for (const auto& e : sc.entities) s += e.model + " "; return s; };
    buildScene(p, 0, sc, o);
    assert(names() == "progs/w_axe.mdl progs/vwplayer.mdl " && sc.entities[0].holder == 1 && sc.entities[1].slot == 1);
    p.serverinfo["ktxmode"] = "race";  // on top of us: gone; near: faint; far: half there
    buildScene(p, 0, sc, o);
    assert(names().empty());
    assert(!otherRacer(p, 0, 1) && otherRacer(p, 0, 2) && otherRacer(p, -1, 1) && !otherRacer(p, 0, 0) && !otherRacer(p, 0, 33));
    p.playerStates[1].origin[0] = 128;
    buildScene(p, 0, sc, o);
    assert(sc.entities.size() == 2 && sc.entities[0].alpha == 0.25f && sc.entities[1].alpha == 0.25f);
    p.playerStates[1].origin[0] = 0;
    p.serverinfo.clear();
    std::vector<std::string> some = p.vwep;
    some[1].clear();  // no file: the usual body
    o.vwep = &some;
    buildScene(p, 0, sc, o);
    assert(names() == "progs/player.mdl ");
    p.playerStates[1].weapon = 0;
    o.vwep = &p.vwep;
    buildScene(p, 0, sc, o);
    assert(names() == "progs/player.mdl ");
}

static void testHudPresets() {
    for (const char* name : {"corners", "strip", "focus"}) {
        const auto set = qw::hudPreset(name);
        assert(!set.empty() && set.at("hud_health_show") == "1" && set.at("hud_ammo_show") == "1" && set.at("hud_face_show") == "0");
        for (const auto& [k, v] : set) {
            assert(qw::hudElementKey(k));  // no key that does not exist
            if (!k.ends_with("_place") || v == "screen") continue;
            const auto shown = set.find("hud_" + v + "_show");  // what hangs on a hidden element would not appear
            assert(shown != set.end() && shown->second == "1");
        }
    }
    assert(hudPresetStyle("corners") == "ezquake" && hudPresetStyle("plates") == "placas" && hudPresetStyle("mine").empty());
    assert(qw::hudPreset("nope").empty() && !qw::hudElementKey("hud_pictures") && !qw::hudElementKey("hud_team"));
}

static void testRace() {
    const auto routes = qw::raceRoutes("race_route_add_start\n race_add_route_node -45 685 -743 0 -45\n race_add_route_node 16 -736 -1024 0 0 // end\n race_set_route_name \"Ztricks: 1st room\" \"1st\"\n"
                                       " race_set_route_timeout 10\nrace_route_add_end\nrace_route_add_start\n race_add_route_node 3200 2900 -1000 0 90\nrace_route_add_end\n");
    assert(routes.size() == 1 && routes[0].name == "Ztricks: 1st room" && routes[0].nodes.size() == 2 && routes[0].timeout == 10);  // one place is no route
    {
        const std::string nodes = " race_add_route_node 0 0 0 0 0\n race_add_route_node 9 9 9 0 0\n race_set_route_name ";
        const auto twins = qw::raceRoutes("race_route_add_start\n" + nodes + "\"e1m2\" \"YA\"\nrace_route_add_end\nrace_route_add_start\n" + nodes + "\"e1m2\" \"RL\"\nrace_route_add_end\nrace_route_add_start\n" + nodes + "\"\\360\\263 run\"\nrace_route_add_end\n");
        assert(twins.size() == 3 && twins[0].name == "e1m2: YA" && twins[1].name == "e1m2: RL" && twins[2].name == "p3 run");
        qw::RaceRun r;
        r.steps.resize(2);
        r.steps[0].yaw = 350, r.steps[1].t = 1, r.steps[1].yaw = 10, r.steps[1].at[0] = 100;
        assert(r.at(0.5f).at[0] == 50 && std::fabs(r.at(0.5f).yaw - 360) < 0.01f && r.at(2).at[0] == 100 && r.at(-1).yaw == 350);  // the short way round
    }
    qw::RaceRecorder rec;
    assert(!rec.line("//ktx di 1", 0) && rec.line("//ktx race start 0 0 20261226200159", 100) && rec.running());
    float at[3] = {-40, 680, -743}, v[3] = {300, 0, 0};
    for (int i = 0; i <= 200; i++) {  // 100 frames a second; two jumps, at 0.5 and 1.2 s
        v[2] = i == 50 || i == 120 ? 262 : v[2] - 8;
        v[0] = 300.0f + static_cast<float>(i);
        at[0] += v[0] / 100;
        rec.frame(100 + i * 0.01, at, v, static_cast<float>(i), 0, static_cast<uint8_t>(i > 45 ? qw::kRaceJump | qw::kRaceLeft : qw::kRaceForward));
    }
    assert(!rec.take() && rec.line("//ktx race end 1.987 900.0 500.0 400.0 1", 102) && !rec.running());
    auto run = rec.take();
    assert(run && !rec.take() && run->date == "20261226200159" && run->time > 1.98f && run->time < 1.99f);
    run->map = "ztricks"; run->player = "a\nb";
    const auto jumps = run->jumps();
    assert(jumps.size() == 2 && jumps[0].speed == 350 && jumps[1].speed == 420 && run->topSpeed() == 500);
    assert(qw::raceRouteOf(routes, *run) == &routes[0]);
    const auto back = qw::RaceRun::parse(run->text());
    assert(back && back->steps.size() == run->steps.size() && back->player == "ab" && back->jumps().size() == 2 && back->steps[back->stepAt(0.505f)].t < 0.505f);
    {
        qw::RaceRun a = *run, b = *run;
        a.time = b.time = 1;
        assert(qw::ownRoute({}, a, "dm3") == "dm3");
        a.route = "dm3";
        assert(qw::ownRoute({a}, b, "dm3") == "dm3");
        b.steps.back().at[0] += 900;
        assert(qw::ownRoute({a}, b, "dm3") == "dm3 (2)");
        b.route = "dm3 (2)";
        assert(qw::ownRoute({a, b}, b, "dm3") == "dm3 (2)" && qw::ownRoute({a, b}, a, "dm3") == "dm3");
        b.time = 0;  // still running: only the start is known
        assert(qw::ownRoute({a}, b, "dm3") == "dm3");
    }
    {  // the way of that run, in front of who runs now
        qw::RaceGuide guide(*run, [](const float* at) { return at[0] > 200 ? -1.0f : 10.0f; });
        assert(guide.points()[0].ground && !guide.points().back().ground && guide.points()[0].at[2] == run->steps[0].at[2] - 31 && guide.marks().size() == 2);
        const float start[3] = {run->steps[0].at[0], run->steps[0].at[1], run->steps[0].at[2]}, off[3] = {start[0] + 900, start[1], start[2]};
        assert(guide.points().size() > 10 && guide.startsAt(start) && !guide.startsAt(off));
        int asked = 0;
        const auto clear = [&](const float*) { return ++asked > 0; };
        guide.follow(1, start, clear);
        assert(guide.where() < 2 && asked > 5);
        const auto& late = run->steps[run->stepAt(1.2f)];
        guide.follow(1.001, late.at, clear);
        assert(guide.where() < 2);  // not at every frame
        guide.follow(2, late.at, clear);
        assert(guide.where() > guide.points().size() / 3 && guide.where() < guide.points().size());
        guide.restart();
        assert(guide.where() == 0);
    }
    {  // falls: back at the start, and later leaves in the middle of another
        qw::RaceRecorder r;
        const float start[3] = {0, 0, 0}, still[3] = {0, 0, 0};
        float here[3] = {0, 0, 0};
        r.line("//ktx race start 0 0 20261227040000", 10);
        for (int i = 0; i < 300; i++) here[0] = static_cast<float>(i * 4), r.frame(10 + i * 0.01, here, still, 0, 0, 0);
        assert(r.running() && !r.take());
        r.frame(13, start, still, 0, 0, 0);
        const auto fell = r.take();
        assert(!r.running() && fell && !fell->finished() && fell->length() > 2.9f && fell->steps.back().at[0] > 1000 && !r.take());
        assert(!qw::RaceRun::parse(fell->text()));  // it has no map yet
        r.line("//ktx race start 0 0 20261227040100", 20);
        for (int i = 0; i < 150; i++) r.frame(20 + i * 0.01, start, still, 0, 0, 0);
        r.line("//ktx race start 0 0 20261227040130", 22);
        assert(!r.take());  // stood still
        r.line("//ktx race start 0 0 20261227040100", 20);
        for (int i = 0; i < 150; i++) here[0] = static_cast<float>(i), r.frame(20 + i * 0.01, here, still, 0, 0, 0);
        r.line("//ktx race start 0 0 20261227040200", 22);
        const auto next = r.take();
        assert(next && next->date == "20261227040100" && r.running());
        r.frame(22, start, still, 0, 0, 0);
        r.drop();
        assert(!r.take());  // nothing worth keeping
        assert(run->before(*fell) && !fell->before(*run) && next->before(*fell));
    }
    assert(!qw::RaceRun::parse("x") && !qw::RaceRun::parse("qwnext run 1\ntime nan\nmap a\nsteps\n"));
}

static void testVideoTest() {  // a PC of so many frames a second in each preset: which one is chosen
    using Now = qw::VideoTest::Now;
    const auto choose = [](std::vector<int> fps, float hz) {
        qw::VideoTest t;
        t.start(hz, 0);
        double now = 0;
        for (int loading = 0; loading < 50; loading++) assert(t.frame(now += 0.01, false) == Now::Waiting);
        for (int k = 0; k < 1000000; k++) {
            const Now said = t.frame(now += 1.0 / fps[t.step], true);
            if (said == Now::Done) break;
            assert(said != Now::Failed);
        }
        assert(std::abs(t.results[0].second - fps[0]) <= 2);
        return t.chosen;
    };
    assert(choose({900, 1000, 1100, 1200, 1300, 1400}, 240) == "maximo");
    assert(choose({200, 470, 500, 1200, 1300, 1400}, 240) == "eyecandy");
    assert(choose({200, 245, 500, 1200, 1300, 1400}, 60) == "higheyecandy");
    assert(choose({20, 30, 40, 50, 90, 80}, 144) == "competitivo");  // none reaches it: the fastest
    qw::VideoTest stuck;
    stuck.start(60, 0);
    assert(stuck.frame(44, false) == Now::Waiting && stuck.frame(46, false) == Now::Failed);
}

static void testGallery() {
    {  // a gun of four triangles and the flash beside it, that jumps ahead
        qw::MdlModel m;
        m.vertsPerPose = 15;
        for (const float ahead : {-50.0f, 9.0f}) {
            for (int i = 0; i < 4; i++)
                for (int k = 0; k < 3; k++) m.poses.push_back({{static_cast<float>(i + (k == 1)), k == 2 ? 1.0f : 0.0f, 0}, {0, 0}});
            for (int k = 0; k < 3; k++) m.poses.push_back({{ahead + (k == 1), k == 2 ? 1.0f : 0.0f, 5}, {0, 0}});
        }
        qw::dropFlash(m);
        assert(m.vertsPerPose == 12 && m.poses.size() == 24 && m.poses[12].pos[0] == 0 && std::none_of(m.poses.begin(), m.poses.end(), [](const auto& v) { return v.pos[2] == 5; }));
        qw::dropFlash(m);
        assert(m.vertsPerPose == 12);
    }
    qw::Gallery g;
    g.skins["rl"] = {{"rl", "moderno", "Modern", "", 0}, {"rl", "moderno-ouro", "Modern Gold", "", 100}};
    g.skins["player"] = {{"player", "ranger", "Ranger", ""}};
    g.have = {"progs/v_rock2.mdl|" + std::to_string(qw::kArtSkin), "progs/v_rock2.mdl|" + std::to_string(qw::kArtSkin + 1), "progs/g_rock2.mdl|2", "progs/player.mdl|" + std::to_string(qw::kArtSkin)};
    qw::galleryPlaces("{\n\"classname\" \"worldspawn\"\n}\n{\"classname\" \"info_null\" \"rack\" \"rl\" \"origin\" \"100 0 8\" \"angle\" \"180\"}\n"
                      "{\"rack\" \"player\" \"origin\" \"0 500 0\" \"angle\" \"270\"}{\"rack\" \"nothing\" \"origin\" \"0 0 0\"}{\"area\" \"weapons\" \"origin\" \"1 2 3\"}{\"rack\" \"rl\" \"origin\" \"x\"}{\"rack", g);
    assert(g.racks.size() == 3 && g.areas.size() == 1 && g.racks[0].yaw == 180);
    const auto signs = qw::gallerySigns(g, true);
    const auto said = [&](const char* text) { return std::count_if(signs.begin(), signs.end(), [&](const auto& l) { return l.text == text; }); };
    assert(said("WEAPONS") == 1 && said("Rocket launcher") == 1 && said("Classic") == 2 && said("QWNext") == 1 && said("nQuake") == 0 && said("Modern Gold") == 1);  // no place for what nobody has
    const auto all = qw::galleryPieces(g);
    assert(all.size() == 2 + 2 + 1 + 2);  // on the floor: Quake's and ours; in hand: the two skins on a row of their own, and Quake's; the player: Quake's and Ranger
    for (const qw::GalleryPiece& p : all) {  // two columns, side by side in the middle; the third collection is not here
        const float side = p.yaw == 180 ? p.at[1] : -p.at[0];  // from the left of who looks at it
        const bool first = p.art == qw::kArtQuake || (p.art == qw::kArtSkin && p.model != "progs/player.mdl");
        assert(std::abs(side - (first ? 1 : -1) * 400.0f / 12) < 0.01f);
    }
    assert(std::none_of(all.begin(), all.end(), [](const auto& p) { return p.model == "progs/player.mdl" && (p.art == qw::kArtNew || p.art == qw::kArtRemaster); }));
    const auto find = [&](const std::string& model, int art) {
        for (size_t i = 0; i < all.size(); i++) if (all[i].model == model && all[i].art == art) return static_cast<int>(i);
        return -1;
    };
    const int gold = find("progs/v_rock2.mdl", qw::kArtSkin + 1);
    assert(gold >= 0 && std::abs(all[gold].at[0] - 40) < 0.01f && all[gold].at[1] < all[find("progs/v_rock2.mdl", qw::kArtSkin)].at[1] && all[gold].at[2] > all[find("progs/g_rock2.mdl", 2)].at[2] && all[gold].at[2] < 208);  // who looks east sees Quake's on the left, to the north
    for (size_t i = 0; i < all.size(); i++) {  // each is hit from the front, from near and far, and not from behind
        const auto& p = all[i];
        const float yaw = p.yaw * 3.14159265f / 180;
        for (const float far : {60.0f, 900.0f}) {
            const float eye[3] = {p.at[0] + far * std::cos(yaw), p.at[1] + far * std::sin(yaw), p.at[2]}, dir[3] = {-std::cos(yaw), -std::sin(yaw), 0}, back[3] = {std::cos(yaw), std::sin(yaw), 0};
            assert(qw::galleryAim(all, eye, dir) == static_cast<int>(i) && qw::galleryAim(all, eye, back) == -1);
        }
    }
    const auto shown = qw::galleryEntities(30, g, gold);
    assert(shown.size() == all.size() && shown[static_cast<size_t>(gold)].shell == 0xffffff && shown[0].shell == -1 && shown[0].sideways);
    std::set<int> numbers;
    for (const auto& e : shown) numbers.insert(e.number);
    assert(numbers.size() == shown.size());
    assert(qw::galleryCommand(all[gold], g) == "model_art v_rock2 off; model_art w_rock2 off; model_art g_rock2 off; weapon_skin rl moderno-ouro" && qw::galleryArt(all[gold], g, true) == "Modern Gold");
    assert(qw::galleryCommand(all[find("progs/g_rock2.mdl", 2)], g) == "model_art g_rock2 remastered; model_art v_rock2 remastered; model_art w_rock2 remastered" && qw::galleryCommand(all[find("progs/player.mdl", qw::kArtSkin)], g) == "r_playermodel ranger");
    assert(qw::galleryCommand({"progs/bolt2.mdl", qw::kArtNew}, g) == "r_shaftlook 1");
    assert(qw::galleryCommand({"progs/bolt2.mdl", qw::kArtFaithful}, g) == "r_shaftlook 0; model_art bolt2 faithful");
    {  // a look that would only repeat another is not hung, and nothing is written in its place
        qw::Gallery twice = g;
        twice.have.insert("progs/g_rock2.mdl|3"), twice.same["progs/g_rock2.mdl|3"] = qw::kArtQuake;
        const auto labels = qw::gallerySigns(twice, true);
        assert(qw::galleryPieces(twice).size() == all.size() && std::none_of(labels.begin(), labels.end(), [](const auto& l) { return l.text == "nQuake"; }));
    }
    // no rack holds more than it has room for
    for (const auto& [model, art] : qw::galleryWanted(g)) g.have.insert(model + "|" + std::to_string(art));
    for (const auto& p : qw::galleryPieces(g)) assert(std::abs(p.yaw == 180 ? p.at[1] : p.at[0]) + p.wide / 2 < 208 && p.at[2] < 8 + 200);
    {  // and nothing meets what turns beside it
        const auto full = qw::galleryPieces(g);
        const auto turning = qw::galleryEntities(3, g);
        for (size_t i = 0; i < full.size(); i++)
            for (size_t j = 0; j < i; j++)
                if (full[i].yaw == 180 && full[j].yaw == 180 && std::abs(full[i].at[2] - full[j].at[2]) < 40) assert(std::hypot(full[i].at[0] - full[j].at[0], full[i].at[1] - full[j].at[1]) >= 64 && full[i].wide >= 66);
        assert(std::any_of(turning.begin(), turning.end(), [](const auto& e) { return e.turns && e.turned == 135; }));
    }
    assert(qw::galleryCommand({"progs/g_rock2.mdl", qw::kArtCamquake}, g) == "model_art g_rock2 camquake; model_art v_rock2 camquake; model_art w_rock2 camquake" && qw::galleryArt({"progs/g_rock2.mdl", qw::kArtCamquake}, g, true) == "camQuake");
    assert(qw::galleryCommand({"progs/g_rock2.mdl", qw::kArtFaithful}, g) == "model_art g_rock2 faithful; model_art v_rock2 faithful; model_art w_rock2 faithful" && qw::galleryArt({"progs/g_rock2.mdl", qw::kArtFaithful}, g, true) == "Remaster");
    g.same["progs/g_rock2.mdl|5"] = qw::kArtNquake;  // a collection without that piece shows what the game would
    assert(qw::galleryArt({"progs/g_rock2.mdl", qw::kArtCamquake}, g, true) == "camQuake = nQuake");
    {
        qw::Gallery wide;
        qw::galleryPlaces("{\"rack\" \"axe\" \"origin\" \"0 0 0\" \"angle\" \"0\" \"wide\" \"480\"}", wide);
        for (const auto& [model, art] : qw::galleryWanted(wide)) wide.have.insert(model + "|" + std::to_string(art));
        const auto five = qw::galleryPieces(wide);
        assert(five.size() == 5 && std::abs(five[0].at[1] + 160) < 0.01f && std::abs(five[4].at[1] - 160) < 0.01f && five[1].art == qw::kArtFaithful && five[2].art == qw::kArtNquake && five[3].art == qw::kArtCamquake && five[4].art == qw::kArtRemaster);
    }
    qw::Settings own = qw::Settings::parse("model_art s_spike new\nmodel_art v_axe quake\nmodel_art armor shiny\n");
    assert(own.modelArt.size() == 2 && qw::Settings::parse(own.serialize()).modelArt == own.modelArt && own.setModelArt("v_axe off") && own.modelArt.size() == 1);
}

static void testVisualCvars() {
    qw::Scene s;
    const auto left = [&](const qw::SceneFilter& f) {
        s.entities.clear();
        for (const auto& [model, frame] : {std::pair{"progs/player.mdl", 12}, {"progs/player.mdl", 45}, {"progs/player.mdl", 60}, {"progs/gib2.mdl", 0}, {"progs/backpack.mdl", 0}, {"progs/armor.mdl", 0}})
            s.entities.push_back({model, frame});
        qw::filterScene(f, s);
        return s.entities.size();
    };
    assert(left({}) == 6 && left({1}) == 5 && left({2}) == 4 && left({0, true}) == 5 && left({0, false, true}) == 5 && left({3, true, true, true}) == 2);

    s.entities.clear();
    for (const char* m : {"progs/spike.mdl", "progs/s_spike.mdl", "progs/missile.mdl", "progs/bolt2.mdl", "progs/grenade.mdl"}) s.entities.push_back({m, 0});
    qw::colorProjectiles({{0x112233, false}, {0x445566}, {}, {0x778899}}, s);
    assert(s.entities[0].tint == 0x778899 && s.entities[1].tint == 0x778899 && s.entities[2].tint == 0x445566 && s.entities[2].shines && s.entities[3].tint == 0x112233 && !s.entities[3].shines && s.entities[4].tint == -1);
    qw::SceneFilter hide;
    hide.nails = hide.rockets = true;
    {
        qw::Scene r = s;
        qw::rocketsAsGrenades(r);
        assert(r.entities[2].model == "progs/grenade.mdl" && r.entities[2].tint == 0x445566 && r.entities[0].model == "progs/spike.mdl");
    }
    qw::filterScene(hide, s);
    assert(s.entities.size() == 2);

    // Standing on an item: not seen from inside; the weapon in hand, a real player and what is a step away stay.
    s.entities = {{"progs/g_rock2.mdl"}, {"progs/player.mdl", 12}, {"progs/player.mdl", 12}, {"progs/v_rock2.mdl"}, {"progs/g_shot.mdl"}, {"progs/missile.mdl"}, {"progs/player.mdl", 49}};
    s.entities[2].slot = 3;
    s.entities[3].inHand = true;
    s.entities[4].origin[0] = 40;
    const float camera[3] = {5, 0, 30};
    qw::leaveOutAround(camera, s);
    assert(s.entities.size() == 5 && s.entities[0].slot == 3 && s.entities[1].inHand);

    SvcParser p{SvcEvents{}};
    p.now = 10;
    p.explosions[0].start = 10;
    const auto radius = [&](float light) { qw::SceneOptions o; o.explosionLight = light; qw::buildScene(p, -1, s, o); return s.lights.empty() ? 0.0f : s.lights[0].radius; };
    assert(radius(1) == 350 && radius(0.5f) == 250 && radius(0) == 0);

    using qw::Settings;
    assert(Settings::crossColorOf("3") == 3 && Settings::crossColorOf("6") == -1 && Settings::crossColorOf("off") == -1);
    assert(Settings::parse("crosshairsize 3\n").crossSize == 1.5f && Settings::parse("crosshairsize 3.00\n").crossSize == 3);  // a file of before, and one of now
    assert(Settings::parse(Settings::parse("crosshairsize 1\n").serialize()).crossSize == 0.5f);
    {  // the drawn crosshair: a cross with a hole in the middle, the same on each side, and its outline around it
        std::map<std::string, std::string> v{{"crosshairvec_ring", "0"}, {"crosshairvec_outline", "0.1"}};
        for (const char* n : {"up", "down", "left", "right", "gap", "thickness"}) v[std::string("crosshairvec_") + n] = "0.25";
        const auto name = [&](bool rim) { return qw::vectorCrossName([&](const std::string& n) { return v.count(n) ? v[n] : "0"; }, 64, rim); };
        const auto shape = qw::vectorCross(name(false)), rim = qw::vectorCross(name(true));
        const auto at = [](const auto& p, int x, int y) { return int(p->rgba[size_t(y * 64 + x) * 4 + 3]); };
        assert(shape && rim && at(shape, 32, 32) == 0 && at(shape, 32, 20) == 255 && at(shape, 20, 32) == 255 && at(rim, 32, 20) == 0 && at(rim, 38, 20) == 255);
        for (int y = 0; y < 64; y++) for (int x = 0; x < 64; x++) assert(at(shape, x, y) == at(shape, 63 - x, y) && at(shape, x, y) == at(shape, y, x));
        v["crosshairvec_up"] = "0";
        assert(at(qw::vectorCross(name(false)), 32, 20) == 0 && !qw::vectorCross("crosshairs/7") && !qw::vectorCross("crossvec/64/x"));
    }
    assert(Settings::parse(Settings::parse("crosshaircolor 255 20 20\n").serialize()).crossColor == (Settings::kOwnColor | 0xff1414));
    {   // the colours of flat liquids and sky, only where the file has them flat; and names that changed
        const std::string colors = "r_watercolor \"20 50 120\"\nr_lavacolor \"80 0 0\"\nr_skycolor \"0 0 0\"\nr_telecolor junk\n";
        assert(importEzCfg(colors).commands.empty());
        assert(importEzCfg(colors + "r_fastturb 1\n").commands == (std::vector<std::string>{"r_fastturb 1", "r_watercolor 20 50 120", "r_lavacolor 80 0 0"}));
        assert(importEzCfg("r_fastsky 1\n" + colors).commands == (std::vector<std::string>{"r_fastsky 1", "r_skycolor 0 0 0"}));
        assert(importEzCfg("con_notifylines 5\ncl_predict_buffer 0\ncl_chasecam 1\n").commands == (std::vector<std::string>{"_con_notifylines 5", "cl_predict_buffer 0", "cl_chasecam 0"}));
        assert(importEzCfg("cl_chasecam 0\n").commands == std::vector<std::string>{"cl_chasecam 1"});  // ezQuake: 1 is first person, 0 behind the player
    }
    assert(importEzCfg("gl_gamma \"0.5\"\ncl_model_bobbing 0\n", {}).commands == (std::vector<std::string>{"gamma 0.50", "set cl_model_bobbing \"0\""}));
    const auto im = importEzCfg("crosshairsize 1\ncrosshair 4\ncrosshaircolor \"255 20 20\"\ncrosshairimage 7\ncl_gibfilter 1\n", {}).commands;
    assert((im == std::vector<std::string>{"crosshairsize 1", "crosshair 1", "crosshaircolor 255 20 20", "set crosshairimage \"7\"", "set cl_gibfilter \"1\""}));
}

static void testBeams() {
    SvcParser p{SvcEvents{}};
    MsgWriter w;
    auto beam = [&](int type, int ent, float x0, float x1) {
        w.u8(svc_temp_entity); w.u8(type); w.s16(ent);
        for (float v : {x0, 0.0f, 0.0f, x1, 0.0f, 0.0f}) w.s16(static_cast<int>(v * 8));
    };
    beam(6, 5, 0, 70);   // TE_LIGHTNING2 from entity 5
    beam(6, 5, 0, 100);  // the same entity again: replaces its beam
    MsgReader r(w.buf.data(), w.size());
    p.now = 10;
    p.parse(r, 1, 2);
    assert(p.beams[0].entity == 5 && p.beams[0].type == 2 && p.beams[0].end[0] == 100 && p.beams[1].endTime < 0);
    qw::Scene sc;
    qw::buildScene(p, -1, sc);
    assert(sc.entities.size() == 4 && sc.entities[0].model == "progs/bolt2.mdl" && sc.entities[3].origin[0] == 90 && sc.entities[1].angles[1] == 0);
    p.now = 10.3;  // past endTime
    qw::buildScene(p, -1, sc);
    assert(sc.entities.empty());
}

static void testPlayerColorScene() {
    SvcParser p{SvcEvents{}};
    MsgWriter w;
    w.u8(svc_updateuserinfo); w.u8(3); w.s32(7); w.str("\\name\\x\\topcolor\\2");
    w.u8(svc_setinfo); w.u8(3); w.str("bottomcolor"); w.str("9");
    MsgReader r(w.buf.data(), w.size());
    p.parse(r, 1, 2);
    assert(qw::playerColors(p.players[3].userinfo) == qw::colorPair(2, 9));
    p.models = {"", "maps/dm2.bsp", "progs/player.mdl", "progs/eyes.mdl"};
    p.playerModel = 2;
    p.validSequence = 5;
    EntityState body;
    body.modelindex = 2;
    body.colormap = 4;  // slot 3
    EntityState other = body;
    other.modelindex = 3;
    EntityState bad = body;
    bad.colormap = 33;
    p.frames[5 & kUpdateMask].entities = {body, other, bad};
    qw::Scene sc;
    qw::buildScene(p, -1, sc);
    assert(sc.entities.size() == 3);
    assert(sc.entities[0].slot == 3 && sc.entities[0].colors == qw::colorPair(2, 9));
    assert(sc.entities[1].colors == -1 && sc.entities[2].colors == -1);
    p.players[0].userinfo = "\\team\\red";
    p.players[3].userinfo += "\\team\\red";
    qw::forceLooks(p, 0, {4 << 4 | 4, 13 << 4 | 13, "", "", false}, sc);
    assert(sc.entities[0].colors == (4 << 4 | 4) && sc.entities[1].colors == -1);
    p.players[3].userinfo = "\\team\\blue\\skin\\demon";
    sc.entities[0].skin = "demon";
    qw::forceLooks(p, 0, {-1, 13 << 4 | 13, "", "", true}, sc);
    assert(sc.entities[0].colors == (13 << 4 | 13) && sc.entities[0].skin.empty());
    qw::forceLooks(p, 0, {-1, -1, "", "red", true}, sc);
    assert(sc.entities[0].skin == "red");
    sc.entities[0].effects = 64;
    qw::forceLooks(p, 0, {-1, -1, "", "red", true, 0, 0, {}, {"pink", "", ""}}, sc);
    assert(sc.entities[0].skin == "pink");  // enemyquadskin
    sc.entities[0].effects = 0;
    p.players[3].userinfo = "\\team\\blue\\name\\Big Joe";
    p.players[3].userid = 77;
    for (const auto& [kind, name] : {std::pair{1, "big_joe"}, {2, "77"}, {3, "e1"}}) {
        qw::forceLooks(p, 0, {-1, -1, "", "", true, 0, kind}, sc);
        assert(sc.entities[0].skin == name);
    }
    {  // r_enemyskincolor, with another mode for the dead
        qw::forceLooks(p, 0, {-1, -1, "", "", true, 0, 0, {}, {}, 0x00ff00, 0xff0000, 0, 4}, sc);
        assert(sc.entities[0].tint == 0xff0000 && sc.entities[0].tintMode == 0 && sc.entities[1].tint == -1);
        sc.entities[0].frame = 50;
        qw::forceLooks(p, 0, {-1, -1, "", "", true, 0, 0, {}, {}, 0x00ff00, 0xff0000, 0, 4}, sc);
        assert(sc.entities[0].tintMode == 4);
        sc.entities[0].frame = 0;
        const qw::ForcedLooks one{-1, -1, "", "", false, 0, 0, {}, {}, 1, 2};
        assert(qw::allowedLooks(one, 0).enemyTint == 2 && qw::allowedLooks(one, 256).enemyTint == -1 && qw::allowedLooks(one, 512).teamTint == -1);
    }
    const qw::ForcedLooks want{1, 2, "a", "b", false, 1, 1, {}, {"q", "", ""}};
    assert(qw::allowedLooks(want, 0).enemySkin == "b" && qw::allowedLooks(want, 0).enemyByPlayer == 1);
    assert(qw::allowedLooks(want, 256).enemySkin.empty() && qw::allowedLooks(want, 256).enemyPower[0].empty() && qw::allowedLooks(want, 256).enemyColors == 2);
    assert(qw::allowedLooks(want, 512).enemyColors == -1 && qw::allowedLooks(want, 512).teamSkin == "a" && qw::allowedLooks(want, 512).enemyByPlayer == 0);
    assert(qw::asExplosion({3, 1}, 0).type == 3 && qw::asExplosion({3, 1}, 10).type == -1 && qw::asExplosion({3, 1}, 4).count == 32 && qw::asExplosion({2, 5}, 10).type == 2);
    // the light under a point: a floor of 32 x 32 at z 0, dark on one side and bright on the other
    qw::BspWorld lit;
    lit.lighting = {0, 128, 0, 128};
    for (const auto& c : {std::array{0.f, 0.f}, {0.f, 32.f}, {32.f, 32.f}, {32.f, 0.f}}) lit.vertices.push_back({{c[0], c[1], 0}, {c[0], c[1]}, {c[0] / 32 + 0.5f, c[1] / 32 + 0.5f}});
    lit.indices = {0, 1, 2, 0, 2, 3};
    qw::WorldFace lf;
    lf.indexCount = 6, lf.lmW = lf.lmH = 2, lf.lightofs = 0, lf.styles = {0, 255, 255, 255};
    lit.faces = {lf};
    lit.models = {{0, 1}};
    std::array<float, 64> one;
    one.fill(1);
    const qw::LightmapAtlas la = qw::buildLightmapAtlas(lit, one);
    const qw::FloorLight fl(lit);
    const float dark[3] = {0, 16, 20}, middle[3] = {16, 16, 20}, under[3] = {16, 16, -20}, away[3] = {500, 0, 20};
    assert(fl.at(la, dark) < 0.02f && std::fabs(fl.at(la, middle) - 0.5f) < 0.02f && fl.at(la, under) == 0 && fl.at(la, away) == 0);
}

static void testConsole() {
    std::string u = "a\xc3\xa9";
    qw::popUtf8(u);
    assert(u == "a");
    qw::popUtf8(u);
    qw::popUtf8(u);
    assert(u.empty());
    auto w = qw::Console::split("  connect  \"my server\" x ");
    assert(w.size() == 3 && w[0] == "connect" && w[1] == "my server" && w[2] == "x");
    qw::Console c;
    c.print("a\nb");
    const std::vector<std::string> names = {"fov", "fullscreen", "fps", "vsync"};
    c.input = "v";
    c.complete(names);
    assert(c.input == "vsync ");
    c.input = "fu";
    c.complete(names);
    assert(c.input == "fullscreen ");
    c.input = "f";
    const size_t before = c.lines().size();
    c.complete(names);
    assert(c.input == "f" && c.lines().size() == before + 1 && c.lines().back() == "fov  fullscreen  fps");
    c.input = "f";
    c.complete(names, [](const std::string& n) { return n + "=1"; });
    assert(c.input == "f" && c.lines().size() == before + 4 && c.lines().back() == "  fps=1");
    c.input = "x";
    c.complete(names);
    assert(c.input == "x");
    for (int i = 0; i < 300; i++) c.print("x");
    assert(c.lines().size() == qw::Console::kMaxLines);
    c.input = "name foo";
    assert(qw::Console::split(c.submit()).size() == 2 && c.input.empty() && c.lines().back() == "] name foo");
    c.input = "quit";
    c.submit();
    c.historyUp();
    assert(c.input == "quit");
    c.historyUp();
    assert(c.input == "name foo");
    c.historyDown();
    c.historyDown();
    assert(c.input.empty());
    c.insert("cole\xC3\xA7" "ao\r\nquit");  // a paste is one line and never runs the next
    c.move(-1); c.move(-1); c.erase(false);
    assert(c.input == "coleao" && c.cursor() == 4);
    c.insert("X"); c.move(-2); c.erase(true); c.move(2); c.erase(true);
    assert(c.input == "oleXao" && !c.after);
    c.write("set fu"); c.complete(names);
    assert(c.input == "set fullscreen ");
    for (const char* line : {"rcon_password abc", "setinfo Password x", "connect host"}) c.write(line), c.submit();
    assert(c.history() == "name foo\nquit\nconnect host\n");
    qw::Console later;
    later.remember(c.history());
    later.historyUp();
    assert(later.input == "connect host" && later.history() == c.history());
}

static void testQwReadable() {
    assert(qw::qwReadable("\x10\xe7rue\x11 \x92\x93\x8d\n") == "[grue] 01>");
}

static void testSettings() {
    qw::Settings s = qw::Settings::parse("name Te\"st\\Name1234567890xyz\r\nfullscreen 1\nhud 0\nbogus 9\nhud maybe\nvsync 0\nfov 110\nfov 20\nfov 9x\n");
    assert(s.name == "TestName1234567" && s.fullscreen && !s.showHud && !s.vsync && s.fov == 110);
    { int f = 0; assert(qw::Settings::parseFov("090", f) && f == 90 && !qw::Settings::parseFov("141", f) && !qw::Settings::parseFov(" 90", f) && f == 90); }
    { int c = -1; assert(qw::Settings::parseColors("4 13", c) && c == qw::colorPair(4, 13) && !qw::Settings::parseColors("4 35", c) && qw::Settings::parseColors("17 34", c) && c == qw::colorPair(17, 34) && qw::Settings::parseColors("4", c) && c == qw::colorPair(4, 4) && !qw::Settings::parseColors("4 1x", c) && qw::Settings::parseColors("off", c) && c == -1); }
    { int v = 100; assert(qw::Settings::parseScale("50", v) && v == 50 && !qw::Settings::parseScale("24", v) && !qw::Settings::parseScale("201", v) && v == 50 && qw::Settings::parseScale("200", v)); }
    s.renderScale = 60;
    assert(qw::Settings::parse(s.serialize()).renderScale == 60);
    s.teamColor = qw::colorPair(22, 13);
    s.noSkins = true;
    s.enemySkin = "red";
    assert(qw::Settings::parse(s.serialize()).noSkins && qw::Settings::parse(s.serialize()).enemySkin == "red");
    {  // options added for the menu: each survives serialize/parse, bad values keep the default
        qw::Settings o = qw::Settings::parse("show_fps 0\ncl_maxfps 144\ncrosshair 2\ninvertmouse 1\nteam red\nskin blue\ncolor 4 12\n"
                                             "r_drawviewmodel 0\nscr_clock 1\nscr_consize 0.6\nscr_conalpha 0.3\ncl_bob 0\nr_dynamic 0\nr_fullbright 1\n"
                                             "r_particles 0\nsys_inactivesound 0\ncl_run 0\nscr_autoid 0\ncl_chasecam 1\ncon_notifytime 9\n"
                                             "_con_notifylines 2\nm_yaw -0.03\ncl_maxfps 5\ncrosshair 7\n");
        const qw::Settings r = qw::Settings::parse(o.serialize());
        for (const qw::Settings* x : {static_cast<const qw::Settings*>(&o), &r}) {
            if (!(!x->showFps)) { std::fprintf(stderr, "settings field: !x->showFps (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->maxFps == 144)) { std::fprintf(stderr, "settings field: x->maxFps == 144 (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->crosshair == 2)) { std::fprintf(stderr, "settings field: x->crosshair == 2 (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->invertMouse)) { std::fprintf(stderr, "settings field: x->invertMouse (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->team == "red")) { std::fprintf(stderr, "settings field: x->team == \"red\" (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->skin == "blue")) { std::fprintf(stderr, "settings field: x->skin == \"blue\" (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->topColor == 4)) { std::fprintf(stderr, "settings field: x->topColor == 4 (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->bottomColor == 12)) { std::fprintf(stderr, "settings field: x->bottomColor == 12 (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(!x->drawViewModel)) { std::fprintf(stderr, "settings field: !x->drawViewModel (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->showClock)) { std::fprintf(stderr, "settings field: x->showClock (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->conSize == 60)) { std::fprintf(stderr, "settings field: x->conSize == 60 (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->conAlpha == 30)) { std::fprintf(stderr, "settings field: x->conAlpha == 30 (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(!x->viewBob)) { std::fprintf(stderr, "settings field: !x->viewBob (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(!x->dynamicLights)) { std::fprintf(stderr, "settings field: !x->dynamicLights (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->fullbright)) { std::fprintf(stderr, "settings field: x->fullbright (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(!x->particles)) { std::fprintf(stderr, "settings field: !x->particles (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(!x->inactiveSound)) { std::fprintf(stderr, "settings field: !x->inactiveSound (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(!x->alwaysRun)) { std::fprintf(stderr, "settings field: !x->alwaysRun (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(!x->autoId)) { std::fprintf(stderr, "settings field: !x->autoId (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->chaseCam)) { std::fprintf(stderr, "settings field: x->chaseCam (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->notifyTime == 9)) { std::fprintf(stderr, "settings field: x->notifyTime == 9 (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->notifyLines == 2)) { std::fprintf(stderr, "settings field: x->notifyLines == 2 (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
            if (!(x->mYaw == -0.03f)) { std::fprintf(stderr, "settings field: x->mYaw == -0.03f (%s)\n", x == &o ? "parse" : "roundtrip"); assert(false); }
        }

    }
    assert(qw::Settings::parse("teamskin ../x\n").teamSkin.empty());
    {  // smooth movement is the default; ezQuake's two ways out of it are kept
        const qw::Settings raw = qw::Settings::parse(qw::Settings::parse("cl_nolerp 1\ncl_fakeshaft 0.25\n").serialize()), off = qw::Settings::parse("cl_fakeshaft 2\n");
        assert(raw.noLerp && raw.fakeShaft == 0.25f && !off.noLerp && off.fakeShaft == 1);
    }
    assert(qw::Settings::parse(s.serialize()).teamColor == s.teamColor && qw::Settings::parse(s.serialize()).enemyColor == -1);
    assert(qw::Settings::parse(s.serialize()).serialize() == s.serialize());
    assert(qw::Settings::parse("name \x01\n").name == "qwnext");  // nothing printable: default kept
    assert(qw::Settings::cleanName("a$b;c#d") == "abcd");
    qw::Settings blank;
    blank.name = "   ";
    assert(blank.sendName() == "qwnext");
}

static void testStatusSearch() {
    std::string wrong;
    std::array<int, 32> s{};
    const auto is = [&](const std::vector<std::string>& w) { const auto q = StatusSearch::parse(w, wrong); assert(q); return q->holds(s); };
    s[0] = 100, s[4] = 150, s[8] = 5, s[10] = 32, s[15] = 32 | 64 | 16384;
    assert(is({"", "rl"}) && is({"", "+rl", "ya"}) && !is({"", "+lg"}) && is({"", "!ra"}) && is({"", "h>99", "a=150", "r<6"}));
    assert(is({"", "h=100", "+lg", "or", "+rl"}) && !is({"", "h<1", "+rl", "or", "+lg"}) && is({"", "QUAD", "or", "LG"}));
    for (const std::vector<std::string>& bad : std::vector<std::vector<std::string>>{{""}, {"", "or", "rl"}, {"", "rl", "or"}, {"", "x>1"}, {"", "h>"}, {"", "h>1x"}, {"", "+ya"}, {"", ""}})
        assert(!StatusSearch::parse(bad, wrong));
}

// EZCSQC: the server's weapon table read from the wire, and our commands played on it.
static void testUpdater() {
    namespace fs = std::filesystem;
    using namespace qw;
    const auto hash = [](const std::string& s) { return sha256({s.begin(), s.end()}); };
    assert(hash("") == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855" && hash("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert(hash("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq") == "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    assert(newerVersion("0.10.0", "0.9.3") && newerVersion("1.0", "0.9.9") && !newerVersion("0.1.0", "0.1") && !newerVersion("0.0.9", "0.1.0"));
    const std::string h = hash("x");
    const auto r = parseRelease("version 0.2.0\r\nfile a.zip\nsha256 " + h + "\nsize 1234\nnotes two words\n");
    assert(r && r->size == 1234 && r->version == "0.2.0" && r->file == "a.zip" && r->notes == "two words");
    for (const std::string& bad : std::vector<std::string>{"version 0.2.0\nfile ../a.zip\nsha256 " + h, "version 0.2.0\nfile a.zip\nsha256 12", "version x\nfile a.zip\nsha256 " + h, std::string("<html>")}) assert(!parseRelease(bad));
    const fs::path base = fs::temp_directory_path() / "qwnext-updater", to = base / "to", site = base / "site";
    fs::remove_all(base);
    const auto put = [](const fs::path& p, const std::string& s) { fs::create_directories(p.parent_path()); std::ofstream(p, std::ios::binary) << s; };
    const auto get = [](const fs::path& p) { std::ifstream f(p, std::ios::binary); return std::string{std::istreambuf_iterator<char>(f), {}}; };
    put(to / kProgram, "old"), put(to / "qwnext/configs/qwnext.cfg", "mine"), put(to / "qwnext/ui/a.rml", "old");
    put(site / "package.zip", "zip");
    // curl copies from "site" and tar "unpacks" a new version: only the programs are stood in for
    const auto run = [&](const std::vector<std::string>& a) {
        if (a[1] == "-xf") { const fs::path out = a[4]; put(out / kProgram, "new"), put(out / "qwnext/ui/a.rml", "new"), put(out / "qwnext/ui/b.rml", "new"), put(out / "qwnext/configs/qwnext.cfg", "theirs"); return true; }
        fs::path from = a.back(), out;
        for (size_t i = 0; i + 1 < a.size(); i++) if (a[i] == "-o") out = a[i + 1];
        std::error_code ec;
        return fs::copy_file(from, out, fs::copy_options::overwrite_existing, ec);
    };
    const auto wait = [](Updater& u) { Updater::State s; while ((s = u.poll()) == Updater::State::Checking || s == Updater::State::Fetching) std::this_thread::sleep_for(std::chrono::milliseconds(1)); return s; };
    Updater u(to, site.string() + "/", "0.1.0", run);
    u.check();
    assert(wait(u) == Updater::State::Failed);  // no release yet
    put(site / kReleaseList, "version 0.1.0\nfile package.zip\nsha256 " + hash("zip"));
    u.check();
    assert(wait(u) == Updater::State::Current);
    put(site / kReleaseList, "version 0.2.0\nfile package.zip\nsha256 " + hash("another"));
    u.check();
    assert(wait(u) == Updater::State::Found);
    u.fetch();
    std::string err;
    assert(wait(u) == Updater::State::Failed && !u.install(err) && get(to / kProgram) == "old");  // not what was announced
    put(site / kReleaseList, "version 0.2.0\nfile package.zip\nsha256 " + hash("zip"));
    u.check();
    assert(wait(u) == Updater::State::Found);
    u.fetch();
    assert(wait(u) == Updater::State::Ready && u.install(err));
    assert(get(to / kProgram) == "new" && get(to / (std::string(kProgram) + ".old")) == "old" && get(to / "qwnext/ui/b.rml") == "new" && get(to / "qwnext/configs/qwnext.cfg") == "mine" && !fs::exists(to / "qwnext/update"));
    removeOld(to);
    assert(!fs::exists(to / (std::string(kProgram) + ".old")) && !fs::exists(to / "qwnext/ui/a.rml.old") && fs::exists(to / "qwnext/ui/a.rml"));
    // our own version again, only when asked: a file that was lost comes back
    fs::remove(to / "qwnext/ui/b.rml");
    Updater same(to, site.string() + "/", "0.2.0", run);
    same.check();
    assert(wait(same) == Updater::State::Current);
    same.again(), same.check();
    assert(wait(same) == Updater::State::Found);
    same.fetch();
    assert(wait(same) == Updater::State::Ready && same.install(err) && get(to / "qwnext/ui/b.rml") == "new");
    // the art: a version that knows one more pack asks for that one only, and a damaged one is found and replaced
    {
        const std::string one = hash("one"), two = hash("two!");
        const std::vector<ArtPack> packs = {{"one.zip", 3, one.c_str()}, {"two.zip", 4, two.c_str()}};
        put(site / "one.zip", "one"), put(site / "two.zip", "two!"), put(to / kArtFolder / "one.zip", "one");
        int fetched = 0, drops = 1;
        const auto get1 = [&](const std::vector<std::string>& a, const std::atomic<bool>&) {
            fetched++;
            fs::path out;
            for (size_t i = 0; i + 1 < a.size(); i++) if (a[i] == "-o") out = a[i + 1];
            if (drops-- > 0) { put(out, get(a.back()).substr(0, 2)); return false; }  // the line dropped half way
            return run(a);
        };
        const auto done = [](ArtDownload& d) { ArtDownload::State s; while ((s = d.poll()) == ArtDownload::State::Downloading) std::this_thread::sleep_for(std::chrono::milliseconds(1)); return s; };
        ArtDownload d(to, site.string() + "/", get1, packs);
        assert(!d.installed() && d.some() && d.missing() == 4 && d.progress() == 0);
        d.start();
        assert(done(d) == ArtDownload::State::Ready && d.installed() && !d.missing() && fetched == 2 && get(to / kArtFolder / "two.zip") == "two!");
        put(to / kArtFolder / "one.zip", "0ne");
        d.start();
        assert(d.installed() && fetched == 2);  // the size says nothing about it
        d.start(true);
        assert(done(d) == ArtDownload::State::Ready && fetched == 3 && get(to / kArtFolder / "one.zip") == "one");
        put(to / kArtFolder / "one.zip", "0ne"), fs::remove(site / "one.zip");
        d.start(true);
        assert(done(d) == ArtDownload::State::Failed && !d.installed() && d.missing() == 3);
    }
    // half way through something cannot be written: all as before
    put(base / "from/a.txt", "2"), put(base / "from/b/c.txt", "2"), put(base / "dest/a.txt", "1"), put(base / "dest/b", "a file where a folder goes");
    assert(!installFiles(base / "from", base / "dest", err) && get(base / "dest/a.txt") == "1" && !err.empty());
    fs::remove_all(base);
}

static void testCfgParts() {
    using qw::Settings;
    Settings s;
    for (const char* l : {"fov 110", "cl_predict_sound 1", "gl_simpleitems 1"}) s = Settings::parse(s.serialize() + l + "\n");
    s.vars["scr_clock"] = "1", s.vars["_mine"] = "// not a title", s.aliases["go"] = "+forward";
    const std::string text = s.serialize();
    const auto at = [&](const char* what) { const size_t p = text.find(what); assert(p != std::string::npos); return p; };
    assert(at("== Prediction ==") < at("\ncl_predict_sound 1") && at("\ncl_predict_sound 1") < at("== Video ==") && at("== Video ==") < at("\nfov 110"));
    assert(at("== HUD ==") < at("\nhud ") && at("\nset scr_clock") < at("== Crosshair ==") && at("== Your own variables ==") < at("\nset _mine"));
    const Settings back = Settings::parse(text);
    assert(back.serialize() == text && Settings::parse(s.lines()).serialize() == text && back.fov == 110 && back.vars.at("_mine") == "// not a title");
    std::set<std::string> words;
    for (const auto& [word, title] : Settings::cfgParts()) words.insert(word);
    assert(words.size() == Settings::cfgParts().size() && s.partOf("nope").empty());
    // one part over other settings: only that part changes
    const auto path = std::filesystem::temp_directory_path() / "qwnext-part.cfg";
    std::ofstream(path, std::ios::binary) << s.partOf("video");
    Settings other;
    other.fov = 90, other.vars["scr_clock"] = "0";
    const Settings mixed = Settings::load(path.string(), other);
    assert(mixed.fov == 110 && mixed.vars.at("scr_clock") == "0" && !mixed.aliases.count("go"));
    std::filesystem::remove(path);
}

static void testEvaluate() {
    const auto of = [](const std::string& s) { return evaluate(s, [](const std::string& n) { return n == "fov" ? std::optional<std::string>("110") : std::nullopt; }).value_or("?"); };
    assert(of("1+2*3") == "7" && of("(1 + 2) * 3") == "9" && of("-2 - -3") == "1" && of("fov/2") == "55" && of("7 % 4") == "3");
    assert(of("fov > 100 and !(fov == 90)") == "1" && of("1 < 0 or 0") == "0" && of("2>=2&&3!=4") == "1");
    assert(of("") == "?" && of("1+") == "?" && of("(1") == "?" && of("1 2") == "?" && of("1/0") == "?" && of("nothing") == "?" && of(std::string(1000, '(')) == "?");
}

static void testWeaponSim() {
    using S = qw::WeaponStep;
    std::vector<uint8_t> b{1, 2};  // setup: version, weapons
    const auto s16 = [&](int v) { b.push_back(static_cast<uint8_t>(v)); b.push_back(static_cast<uint8_t>(v >> 8)); };
    // 7, the rocket launcher: 0.8 s; at rest, then one frame with the rocket and its sound, then one more
    b.insert(b.end(), {4, 7, 7}); s16(800); s16(50); b.insert(b.end(), {7, 5, 3});
    b.insert(b.end(), {127, S::Default | S::Attack, 1, 0});
    b.insert(b.end(), {128, S::Sound | S::Projectile}); s16(9); s16(0); s16(60); s16(0); s16(1000); s16(0); b.insert(b.end(), {0, 8, 16, 2, 10});
    b.insert(b.end(), {129, 0, 0, 10});
    // 2, the shotgun: 0.5 s
    b.insert(b.end(), {4, 7, 2}); s16(500); s16(51); b.insert(b.end(), {2, 0, 1, 127, S::Default | S::Attack, 0, 0});
    SvcParser p{SvcEvents{}};
    const qw::Vfs files(".", "qw");
    qw::EzPredictor ez(p, files, nullptr, [](const std::string&) { return std::string("1"); });
    bool told = false;
    ez.onSetup = [&] { told = true; };
    qw::MsgReader r(b.data(), b.size());
    ez.setup(r);
    assert(told && r.pos() == b.size());
    qw::WeaponSim sim = ez.weapons();
    assert(sim.ready(7) && sim.ready(2) && !sim.ready(3) && sim.rules[7].item == 32 && sim.rules[7].steps[1].velocity[1] == 1000);
    sim.items = 32 | 1;
    std::vector<float> shots;
    sim.effect = [&](const S& a, const qw::WeaponState& s) { if (a.has(S::Projectile)) shots.push_back(s.time); };
    qw::WeaponState w;
    w.weapon = 7; w.rockets = 5; w.shells = 5;
    qw::Usercmd c;
    c.buttons = 1;
    for (int i = 0; i < 100; i++) sim.run(w, c, 0.013f, true);  // 1.3 s held: two rockets, 0.8 s apart
    assert(shots.size() == 2 && std::fabs(shots[1] - shots[0] - 0.8f) < 0.014f);
    c.impulse = 2;  // the change waits for the launcher
    sim.run(w, c, 0.013f, true);
    c.impulse = 0;
    c.buttons = 0;
    assert(w.weapon == 7);
    for (int i = 0; i < 60; i++) sim.run(w, c, 0.013f, true);
    assert(w.weapon == 2 && shots.size() == 2 && w.frame == 0);
    c.impulse = 7;
    w.rockets = 0;  // nothing to shoot with it
    sim.run(w, c, 0.013f, true);
    assert(w.weapon == 2 && !w.impulse);
    b[1] = 3;  // one weapon more than there is
    qw::MsgReader cut(b.data(), b.size());
    bool threw = false;
    try { ez.setup(cut); } catch (const std::exception&) { threw = true; }
    assert(threw);
}

static void testProxyRoute() {
    const auto at = [](uint32_t ip) { return Addr{ip, 7}; };
    const uint8_t reply[] = {0xff, 0xff, 0xff, 0xff, 'n', 1, 0, 0, 0, 7, 0, 40, 0, 2, 0, 0, 0, 7, 0, 0xff, 0xff, 9, 9};  // the second unreachable, then cut short
    const auto list = parsePingStatus(reply, sizeof reply);
    assert(list.size() == 1 && list[0].ms == 40 && parsePingStatus(reply, 3).empty());
    ProxyPings a{at(10), 20, {{at(1), 100}, {at(11), 30}}}, b{at(11), 90, {{at(1), 40}}}, dead{at(12), -1, {{at(1), 1}}};
    ProxyRoute r = shortestRoute(at(1), 200, {a, b, dead});
    assert(r.best == 90 && r.via.size() == 2 && r.via[0] == at(10) && r.via[1] == at(11) && r.direct == 200);
    assert(shortestRoute(at(1), 92, {a, b}).via.empty());  // gains too little
    r = shortestRoute(at(1), -1, {b});  // no answer: any way is good
    assert(r.via.size() == 1 && r.best == 130);
    assert(shortestRoute(Addr{1, 9}, 200, {b}).best == 130 && shortestRoute(at(5), 200, {a, b}).via.empty());  // another port of the machine; nobody knows it
}

static void testNetTrace() {
    assert(sideOf(true, false, true, 0) == -1 && sideOf(true, true, true, 0) == 0 && sideOf(true, true, true, 1) == 1 && sideOf(true, true, false, 1) == -1 && sideOf(true, true, true, 2) == -1 && sideOf(true, true, false, 3) == 1);
    {
        std::mt19937 dice(7);
        for (int least = 0; least < 5; least++) {  // against the server's own count (MVDSV, SV_ApplySafestrafe)
            qw::SafeStrafe ours;
            int pending = 0, stops = 0, last = 0, moved = 0;
            for (int i = 0, key = 0; i < 4000; i++) {
                if (dice() % 3 == 0) key = static_cast<int>(dice() % 3) - 1;
                int v = key;
                if (least) {
                    if (pending) { v = 0; pending--; stops++; }
                    else if (v && last && v != last) { v = 0; pending = least - 1; stops = 1; }
                    else if (v && !last) { if (stops < least) { v = 0; stops++; pending = least - stops; } else stops = 0; }
                    else if (!v) stops++;
                    last = v;
                }
                assert(ours.next(key * 400, least) == v * 400);
                moved += v != 0;
            }
            assert(moved > 100);
        }
    }
    NetTrace t;
    double now = 1;
    for (int k = 0; k < 300; k++, now += 0.013) t.sent(50, now), t.came(20.0f + static_cast<float>(k % 2), 100, 0, 0, now);
    const NetSummary good = t.summary(now);
    assert(judge(good) == NetVerdict::Good && t.size() == NetTrace::kSize && std::fabs(good.jitter - 1) < 0.01f && std::fabs(good.ping - 20.5f) < 0.1f);
    assert(good.packetsIn >= 76 && good.packetsIn <= 78 && good.bytesIn == good.packetsIn * 100 && good.packetsOut == good.packetsIn);
    assert(judge(t.summary(now + 0.5)) == NetVerdict::Silent);
    for (int k = 0; k < 20; k++, now += 0.026) t.came(20, 100, 1, k < 5 ? 1 : 0, now);  // every other one missing, the first ones held back
    const NetSummary bad = t.summary(now);
    assert(bad.skipped > bad.choked && bad.choked > 2 && judge(bad) == NetVerdict::Choked);
    assert(t[0].kind == NetSample::Answer && t[1].kind == NetSample::Skipped);
    assert(judge(NetTrace().summary(5)) == NetVerdict::Good);
}

static void testPacing() {
    assert(qw::colourNames("bob rides ann's rocket", "ann", "#ff0000", "bob", "#003000") == "&c0c0bob&r rides &cf00ann&r's rocket");
    assert(qw::colourNames("abc ate a's rocket", "a", "#ffffff", "abc", "#ff0000") == "&cf00abc&r ate &cfffa&r's rocket");
    assert((smoothFps(360) == (std::vector<int>{1078, 2156})));
    assert((smoothFps(165).size() == 3 && smoothFps(165)[0] == 1155));  // 7 x 165 = 15 x 77
    assert((!smoothFps(60).empty() && !smoothFps(143.98).empty() && smoothFps(0).empty()));
    assert((variableFps(360) == 324 && variableFps(144) == 138));
    assert((nextDue(1000, 1000, 100) == 1100 && nextDue(1000, 1040, 100) == 1100));  // a late frame does not push the next
    assert((nextDue(1000, 5000, 100) == 5100 && nextDue(9000, 1000, 100) == 1100));
}

// Routes: the port that answers sooner wins, a gain under 1 ms or a server that does not answer changes nothing.
static void testRoutes() {
    using qw::Routes;
    assert(Routes::choose({20, 19.5f, 21}) == 0 && Routes::choose({20, 15, 12, 0}) == 2 && Routes::choose({0, 30, 0}) == 1 && Routes::choose({0, 0}) == 0);
    const std::atomic<bool> cancel{false};
    qw::UdpSocket sock;
    {
        UdpSocket a, b;
        const uint16_t fixed = qw::freeUdpPort();
        assert(fixed && a.bindPort(fixed) && !b.bindPort(fixed));
        assert(importEzCfg("cl_net_clientport 27001\n").commands.empty() && importEzCfg("cl_net_clientport 27005\n").commands.size() == 1);
    }
    const uint16_t port = qw::freeUdpPort();
    const auto nobody = qw::Addr::resolve("127.0.0.1:" + std::to_string(port));
    assert(nobody);
    const Routes silent = Routes::best(sock, *nobody, 3, 2, cancel);
    assert(silent.answered == 0 && silent.after == 0);
}

static void testBrowserParse() {
    // public, private (10/8), loopback, multicast, zero: only the public one survives
    const uint8_t m[] = {0xff, 0xff, 0xff, 0xff, 'd', '\n', 8, 0, 0, 1, 0x6b, 0x6c, 10, 0, 0, 1, 0x6b, 0x6c, 127, 0, 0, 1, 0x6b, 0x6c,
                         239, 0, 0, 1, 0x6b, 0x6c, 0, 0, 0, 0, 0, 0};
    auto list = qw::parseMasterReply(m, sizeof m);
    assert(list.size() == 1 && reinterpret_cast<uint8_t*>(&list[0].port)[0] == 0x6b && reinterpret_cast<uint8_t*>(&list[0].ip)[0] == 8);
    assert(qw::parseMasterReply(m, sizeof m - 1).empty());  // broken framing
    const std::string print = "\xff\xff\xff\xffnhello\n", huge = "\xff\xff\xff\xffn\\maxclients\\99999999999999\n";
    qw::ServerInfo bad;
    assert(!qw::parseStatusReply(reinterpret_cast<const uint8_t*>(print.data()), print.size(), bad));
    assert(!qw::parseStatusReply(reinterpret_cast<const uint8_t*>(huge.data()), huge.size(), bad));
    const std::string st = std::string("\xff\xff\xff\xffn\\maxclients\\8\\teamplay\\2\\map\\dm3\\hostname\\Q\xc1 srv\\status\\Standby\n")
        + "1 0 5 30 \"alice\" \"\" 4 4\n2 0 5 40 \"\\s\\bob\" \"\" 0 0\n3 7 5 50 \"carl\" \"\" 1 1\n";
    qw::ServerInfo si;
    assert(qw::parseStatusReply(reinterpret_cast<const uint8_t*>(st.data()), st.size(), si));
    assert(si.map == "dm3" && si.name == "QA srv" && si.mode == "4on4" && si.players == 2 && si.maxPlayers == 8 && si.matchStatus == "Standby");
    assert(si.roster == "carl 7 \u00b7 alice 0");  // by frags, spectator left out
    assert(si.people.size() == 3 && si.people[0].name == "carl" && si.people[0].frags == 7 && si.people[0].ping == 50 && si.people[2].spectator && si.people[2].name == "bob");
    assert(si.people[0].top == 1 && si.people[1].bottom == 4);  // colours come after the skin
    assert(qw::wordsMatch("Opacidade da Água", "agua OPAC") && qw::wordsMatch("Balanço", "balanco") && !qw::wordsMatch("Céu", "ceus"));
    assert(si.rules["teamplay"] == "2" && qw::serverMatches(si, "") && qw::serverMatches(si, "DM3 carl") && !qw::serverMatches(si, "dm3 zoe"));
    const std::string st23 = std::string("\xff\xff\xff\xffn\\maxclients\\4\\mode\\race\\map\\x\n") + "1 2 5 30 \"ann\" \"base\" 4 4 \"red\"\n2 S 5 -40 \"\\s\\bob\" \"\" 0 0 \"\"\n3 1 5 \"broken\n";
    qw::ServerInfo s23;
    assert(qw::parseStatusReply(reinterpret_cast<const uint8_t*>(st23.data()), st23.size(), s23));
    assert(s23.mode == "race" && s23.players == 1 && s23.people.size() == 2 && s23.people[0].team == "red" && s23.people[1].spectator);
    assert(!qw::parseStatusReply(m, sizeof m, si));
    {  // a favourite is asked with no master at all, and keeps the name it was given
        qw::UdpSocket server;
        uint16_t port = 28731;
        while (!server.bindPort(port) && port < 28760) port++;
        const std::string at = "localhost:" + std::to_string(port);
        qw::ServerBrowser list1;
        list1.refresh({}, {at});
        double now = 1;
        for (int i = 0; i < 400 && list1.busy() && (list1.servers().empty() || list1.servers()[0].pingMs < 0); i++, now += 5) {
            std::vector<uint8_t> q;
            qw::Addr from;
            list1.poll(now);
            if (server.recv(q, from, 5)) server.send(from, reinterpret_cast<const uint8_t*>(st.data()), st.size());
        }
        assert(list1.servers().size() == 1 && list1.servers()[0].pingMs > 0 && list1.servers()[0].map == "dm3" && list1.servers()[0].named == at);
    }
    const std::string st55 = std::string("\xff\xff\xff\xffn\\maxclients\\4\\map\\x\n") + "qtv 1 \"some QTV (4)\" \"4@qtv.example.net:28000\" 3\n1 2 5 30 \"ann\" \"base\" 4 4 \"red\"\n";
    qw::ServerInfo s55;
    assert(qw::parseStatusReply(reinterpret_cast<const uint8_t*>(st55.data()), st55.size(), s55));
    assert(s55.qtv == "4@qtv.example.net:28000" && s55.players == 1 && s55.people.size() == 1);  // the QTV is no player
    const std::string odd = std::string("\xff\xff\xff\xffn\\maxclients\\4\\map\\x\n") + "qtv 1 \"a\" \"4@host;quit\" 3\nqtv 1\nqtv \"\n";
    assert(qw::parseStatusReply(reinterpret_cast<const uint8_t*>(odd.data()), odd.size(), s55) && s55.qtv.empty());
}

static void testQtv() {
    {
        // A proxy can stay connected through the next countdown. End only after a match was in progress.
        MsgWriter records;
        for (const char* status : {"Standby", "Countdown", "10 min left", "Standby", "Countdown"}) {
            MsgWriter packet;
            packet.u8(svc_serverinfo);
            packet.str("status");
            packet.str(status);
            records.u8(100);
            records.u8(6);
            records.s32(static_cast<int32_t>(packet.buf.size()));
            for (uint8_t byte : packet.buf) records.u8(byte);
        }
        qw::DemoPlayer qtv(std::make_unique<qw::QtvStream>(records.buf), 0);
        assert(qtv.advance(0.15) && !qtv.finished());
        assert(qtv.advance(0.2) && !qtv.finished());
        assert(qtv.advance(0.1) && qtv.finished());
    }
    assert(qw::sha1Hex("abc") == "A9993E364706816ABA3E25717850C26C9CD0D89D" && qw::sha1Hex("") == "DA39A3EE5E6B4B0D3255BFEF95601890AFD80709");
    assert(qw::sha1Hex("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq") == "84983E441C3BD26EBAAE4AA1F95129E5E54670F1");
    assert(qw::rconLine("pw", "say  \"a b\"", 0) == "rcon pw say a b ");
    assert(qw::rconLine("pw", "status", 0x0102) == "rcon " + qw::sha1Hex("rcon pw0201000000000000 status ") + "0201000000000000 status ");
    assert(qw::qtvChat("#0:qtv_say:#12:bob: hi: #1") == "[QTV] bob: hi: #1" && qw::qtvChat("#0:qtv_say_game:#3:bob: x") == "[QTV to the game] bob: x");
    assert(qw::qtvChat("#2:proxy: #12:bob: hi") == "[QTV] bob: hi");
    for (const char* same : {"bob: #1 hi", "#", "#1", "#1:", "#1:bob", "#:a: b", "#0:qtv_say: x"}) assert(qw::qtvChat(same) == same);
    const auto a = qw::QtvAddress::parse("2@inner:1@host.net");
    assert(a && a->stream == "2@inner:1" && a->host == "host.net:28000");  // chained proxies; the usual port
    assert(qw::QtvAddress::parse("host:1")->stream.empty());
    for (const char* bad : {"", "@host", "4@", "4@ho st", "4\n@host", "4@host;quit", "4\"@host"}) assert(!qw::QtvAddress::parse(bad));
    const auto read = [](const std::string& s) { return qw::QtvAnswer::read(std::vector<uint8_t>(s.begin(), s.end())); };
    assert(!read("QTV") && !read("QTVSV 1\nBEGIN: x\n"));  // not all of it yet
    const auto ok = read("QTVSV 1\nBEGIN: dm3\n\n\x05\x06");
    assert(ok && ok->error.empty() && ok->rest == 20);
    assert(read("HTTP/1.1 400")->error == "this is not a QTV" && read("QTVSV 2.0\nBEGIN\n\n")->error.find("version") != std::string::npos);
    assert(read("QTVSV 1\nPERROR: Stream\x01 5 is gone\n\n")->error == "QTV: Stream 5 is gone");
    assert(read("QTVSV 1\nAUTH: SHA3_512\nCHALLENGE: x\n\n")->error.find("password") != std::string::npos);
    assert(read("QTVSV 1\nPERROR: You need to provide a common auth method.\n\n")->error.find("password") != std::string::npos);
    {
        auto lock = *read("QTVSV 1\nAUTH: SHA3_512\nCHALLENGE: 0123456789abcdef\n\n");
        assert(lock.auth == "SHA3_512" && lock.reply("secret") == qw::sha3Hex("0123456789abcdefsecret"));
        lock.auth = "MD4";
        assert(lock.reply("secret") == "C51DF1C82E0DFD7127367FBD76C82108");
        lock.auth = "PLAIN";
        assert(lock.reply("secret").empty());  // the password itself is never sent
        assert(qw::sha3Hex("") == "a69f73cca23a9ac5c8b567dc185a756e97c982164fe25859e0d1dcc1475c80a615b2123af1f5f94c11e3e9402c3ac558f500199d95b6d3e301758586281dcd26");
        assert(qw::sha3Hex(std::string(200, 'x')) == "46f6dc66b77e87bb1217778c3b1eebfb7e9223a23524395cb9b445649291de2bc2f8c01fc61385eb8703e11526b55ed918c2f6b2e43e7724d94070eaae3d2126" && qw::sha3Hex(std::string(71, 'x')) == "a7ddbe8f2b733937fab54ac03ebe7ecbe8459df3ed95c0e5a41d32b87d75b6b22d8b981d503b7e7d15dfe36eeab1236c53c1f009570ffd8b7c09b0a743e20402");
    }
    assert(!read("QTVSV 1\nASOURCE: 1: a\n\n")->error.empty());
    assert(!read("QTVSV 1\n" + std::string(20000, 'x'))->error.empty());  // endless header
}

static void testPlayerColors() {
    assert(qw::playerColors("\\name\\topcolor\\bottomcolor\\99\\topcolor\\12") == qw::colorPair(12, 13));  // a value named like a key is skipped
    assert(qw::playerColors("\\name\\x") == 0);
    assert(qw::playerColors("\\topcolor\\99999999999999999999\\bottomcolor\\-5") == qw::colorPair(13, 0));
    std::string info = "\\name\\a\\topcolor\\4\\team\\red";
    qw::setInfoKey(info, "topcolor", "11");
    assert(info == "\\name\\a\\team\\red\\topcolor\\11");
    assert(!qw::setInfoKey(info, "topcolor", "1\\name\\x") && !qw::setInfoKey(info, "a\"b", "1") && !qw::setInfoKey(info, "k", std::string(64, 'x')));
    { std::string full = "\\k\\" + std::string(190, 'x'), was = full; assert(!qw::setInfoKey(full, "t", "1") && full == was); }
    info = "\\name\\a\\team\\red\\topcolor\\11";
    assert(qw::playerColors("\\topcolor\\  12") == qw::colorPair(12, 0));
    qw::setInfoKey(info, "team", "");
    assert(info == "\\name\\a\\topcolor\\11");
    const std::vector<std::pair<std::string, qw::MatchSide>> men = {{"z", {"a", 3, 0, true}}, {"b", {"c", 9}}, {"z", {"d", 4}}, {"k", {"e", 8}}};
    const auto play = qw::matchSides(men, true, true), watch = qw::matchSides(men, true, false), alone = qw::matchSides(men, false, true);
    assert(play.size() == 2 && play[0].name == "z" && play[0].frags == 7 && play[1].name == "b" && watch[0].name == "b" && alone[0].name == "a" && alone[1].name == "c");
    assert(qw::matchSides({}, true, true).empty() && qw::matchTime(600, 541) == "0:59" && qw::matchTime(600, 612) == "+0:12" && qw::matchTime(0, 75) == "1:15");
    std::array<uint8_t, 768> pal;
    for (size_t i = 0; i < pal.size(); i++) pal[i] = static_cast<uint8_t>(i / 3);
    const auto worn = qw::playerPalette(pal, qw::colorPair(4, 12)), lime = qw::playerPalette(pal, qw::colorPair(17, 1));
    assert(worn[16 * 3] == 64 && worn[31 * 3] == 79 && worn[96 * 3] == 207 && worn[111 * 3] == 192 && worn[200 * 3] == 200 && worn[0] == 0);
    assert(lime[31 * 3] == 191 && lime[31 * 3 + 1] == 255 && lime[31 * 3 + 2] == 0 && lime[96 * 3] == 16 && qw::playerPalette(pal, -1) == pal);
}

static void testPcxSkin() {
    // 3x2 image, stride 4: row 0 = run of 3 x 7 + pad, row 1 = 1 2 0xc5(literal via run 1) pad
    std::vector<uint8_t> f(128, 0);
    f[0] = 0x0a; f[2] = 1; f[3] = 8; f[8] = 2; f[10] = 1; f[65] = 1; f[66] = 4;
    for (uint8_t b : {0xc3, 7, 0, 1, 2, 0xc1, 0xc5, 0}) f.push_back(b);
    auto sk = qw::loadPcxSkin(f, 4, 3);
    assert(sk && sk->size() == 12);
    const std::vector<uint8_t> want = {7, 7, 7, 0, 1, 2, 0xc5, 0, 0, 0, 0, 0};
    assert(*sk == want);
    f.pop_back();
    assert(!qw::loadPcxSkin(f, 4, 3));  // truncated
    f.push_back(0);
    f[3] = 4;
    assert(!qw::loadPcxSkin(f, 4, 3));  // not 8-bit
    assert(qw::playerSkinName("\\skin\\Demon-1.v2") == "Demon-1.v2");
    assert(qw::playerSkinName("\\skin\\../x").empty() && qw::playerSkinName("\\skin\\a/b").empty() && qw::playerSkinName("\\skin\\base").empty());
}

// Assembles a module: f(a, b) { local x; x = a + b; return x; }, loop() { goto itself }, str() { return ftos(1.5) }
static std::vector<uint8_t> csqcModule() {
    std::vector<uint8_t> out(60);
    auto put = [&](auto... x) { ((out.insert(out.end(), reinterpret_cast<const uint8_t*>(&x), reinterpret_cast<const uint8_t*>(&x) + sizeof x)), ...); };
    auto lump = [&](int n, int count) { const int32_t at[2] = {static_cast<int32_t>(out.size()), count}; std::memcpy(out.data() + 8 + 8 * n, at, 8); };
    using S = int16_t;
    const std::string text("\0add\0loop\0str\0ftos\0self\0hp\0poke\0entnum\0CSQC_Ent_Update\0CSQC_Ent_Remove\0CSQC_Parse_TempEntity\0readbyte\0remove\0", 109);
    const int32_t version = 6, fields = 4;
    std::memcpy(out.data(), &version, 4);
    std::memcpy(out.data() + 56, &fields, 4);
    lump(0, 20);
    put(S{0}, S{0}, S{0}, S{0});
    put(S{6}, S{28}, S{29}, S{30}, S{43}, S{30}, S{0}, S{0});     // 1: add
    put(S{61}, S{0}, S{0}, S{0});                                 // 3: loop
    put(S{31}, S{32}, S{4}, S{0}, S{52}, S{33}, S{0}, S{0}, S{43}, S{1}, S{0}, S{0});  // 4: str
    put(S{30}, S{4}, S{34}, S{35}, S{37}, S{32}, S{35}, S{0}, S{43}, S{32}, S{0}, S{0}, S{99}, S{0}, S{0}, S{0});  // 7: poke(entity)
    put(S{51}, S{36}, S{0}, S{0}, S{30}, S{31}, S{34}, S{35}, S{37}, S{1}, S{35}, S{0}, S{43}, S{1}, S{0}, S{0});  // 11: self.hp = readbyte()
    put(S{34}, S{31}, S{4}, S{0}, S{52}, S{37}, S{0}, S{0}, S{43}, S{1}, S{0}, S{0});  // 15: remove(self)
    put(S{51}, S{36}, S{0}, S{0}, S{43}, S{1}, S{0}, S{0});                            // 18: return readbyte()
    lump(1, 1);
    put(uint16_t{4}, uint16_t{31}, int32_t{19});  // entity self
    lump(2, 2);
    put(uint16_t{2}, uint16_t{2}, int32_t{24}, uint16_t{2}, uint16_t{3}, int32_t{32});   // .float hp, entnum
    lump(3, 11);
    auto fn = [&](int32_t first, int32_t start, int32_t locals, int32_t name, int32_t n) { put(first, start, locals, int32_t{0}, name, int32_t{0}, n, uint8_t{1}, uint8_t{1}, uint8_t{0}, uint8_t{0}, int32_t{0}); };
    fn(0, 0, 0, 0, 0);
    fn(1, 28, 3, 1, 2);
    fn(3, 0, 0, 5, 0);
    fn(4, 0, 0, 10, 0);
    fn(-26, 0, 0, 14, 1);
    fn(7, 0, 0, 27, 0);
    fn(11, 28, 1, 39, 1);
    fn(15, 0, 0, 55, 0);
    fn(18, 0, 0, 71, 0);
    fn(-360, 0, 0, 93, 0);
    fn(-15, 0, 0, 102, 1);
    lump(4, static_cast<int>(text.size()));
    out.insert(out.end(), text.begin(), text.end());
    lump(5, 38);
    for (int k = 0; k < 38; k++) k == 32 ? put(1.5f) : put(int32_t{k == 33 ? 4 : k == 34 ? 2 : k == 36 ? 9 : k == 37 ? 10 : 0});
    return out;
}

static void testCsqcVm() {
    using qw::csqc::Vm;
    const std::vector<uint8_t> file = csqcModule();
    Vm vm(file);
    addPureBuiltins(vm);
    auto fails = [](auto what) { try { what(); } catch (const qw::csqc::VmError&) { return true; } return false; };
    vm.setF(Vm::arg(0), 2);
    vm.setF(Vm::arg(1), 40);
    vm.setF(28, 7);
    vm.call(vm.function("add"), 2);
    assert(vm.f(Vm::kReturn) == 42 && vm.f(28) == 7);  // the caller's locals come back
    vm.call(vm.function("str"));
    assert(vm.s(Vm::kReturn) == "1.5");
    assert(fails([&] { vm.call(vm.function("loop")); }) && vm.function("nothing") == 0 && fails([&] { vm.call(0); }));
    const int e = vm.spawn();
    vm.setI(Vm::arg(0), e);
    vm.call(vm.function("poke"));
    assert(e == 1 && vm.ef(e, vm.field("hp")) == 1.5f && vm.ef(e, -1) == 0);
    vm.setI(Vm::arg(0), 0);
    assert(fails([&] { vm.call(vm.function("poke")); }));  // the world is read only
    vm.setI(Vm::arg(0), 77);
    assert(fails([&] { vm.call(vm.function("poke")); }) && fails([&] { vm.remove(0); }) && fails([&] { vm.string(1 << 20); }));
    vm.remove(e);
    assert(!vm.alive(e) && vm.spawn() == e);
    for (int k = 0; k < 20000; k++) vm.call(vm.function("str"));
    assert(vm.strings() < 9000);  // unheld strings are dropped
    for (size_t cut = 0; cut < file.size(); cut += 3) fails([&] { Vm half({file.begin(), file.begin() + static_cast<ptrdiff_t>(cut)}); });
    unsigned seed = 1;  // a damaged module is a VmError at worst
    for (int round = 0; round < 3000; round++) {
        auto bad = file;
        for (int k = 0; k < 3; k++) { seed = seed * 1103515245 + 12345; bad[(seed >> 8) % bad.size()] = static_cast<uint8_t>(seed >> 16); }
        fails([&] { Vm m(bad); addPureBuiltins(m); for (const char* f : {"add", "str", "poke"}) fails([&] { m.call(m.function(f), 2); }); });
    }
}

static void testCsqcStream() {
    qw::csqc::Module m(csqcModule());
    std::string failed;
    m.onError = [&](const std::string& e) { failed = e; };
    assert(m.start());
    SvcParser p{SvcEvents{}};
    auto send = [&](std::vector<uint8_t> b) { MsgReader r(b.data(), b.size()); p.parse(r, 1, 1); };
    auto throws = [&](std::vector<uint8_t> b) { try { send(b); } catch (const std::exception&) { return true; } return false; };
    assert(throws({76, 0, 0}));  // never without the extension
    p.ext.fte = qw::kFteCsqc;
    const int hp = m.vm().field("hp"), num = m.vm().field("entnum");
    p.csqc = &m;
    send({76, 5, 0, 77, 9, 1, 33, 0, 0, svc_updatestat, 40, 7});  // two entities, then an ordinary message
    const int a = m.entityOf(5), b = m.entityOf(265);
    assert(a && b && a != b && m.vm().ef(a, hp) == 77 && m.vm().ef(b, hp) == 33 && m.vm().ef(b, num) == 265 && p.statNumbers[40] == 7);
    send({92, 5, 0, 3, 0, 78, 1, 2, 0, 0});  // with lengths: bytes the module leaves are skipped
    assert(m.entityOf(5) == a && m.vm().ef(a, hp) == 78);
    send({76, 5, 0x80, 0, 0});
    assert(m.entityOf(5) == 0 && !m.vm().alive(a) && m.ok());
    send({svc_temp_entity, 3, 90, 2, 0, 9, 9, svc_nop});  // taken by the module (it returns the type, 3); a sized event
    assert(p.tempEvents.empty() && throws({76, 6, 0}) && m.ok());
    p.csqc = nullptr;
    send({76, 5, 0, 77, 255});  // no module: the rest of the packet is dropped
    p.csqc = &m;
    m.vm().builtin(360, [](qw::csqc::Vm&) { throw qw::csqc::VmError("boom"); });
    send({92, 7, 0, 1, 0, 1, 8, 0, 1, 0, 1, 0, 0, svc_updatestat, 40, 8});  // a fault turns it off; lengths keep the rest readable
    assert(failed == "boom" && !m.ok() && p.statNumbers[40] == 8);
}

static void testCsqcHost() {  // tests/csqc/host.qc
    std::ifstream in(QW_TESTS_DIR "/csqc/host.dat", std::ios::binary);
    const std::vector<uint8_t> file((std::istreambuf_iterator<char>(in)), {});
    SvcParser p{SvcEvents{}};
    p.models = {"", "maps/x.bsp", "progs/thing.mdl"};
    p.serverinfo["sv_antilag"] = "1";
    p.statNumbers[15] = 80;
    p.stats[15] = 80;
    const Vfs files(".", "qw");
    std::string setting = "4";
    qw::CsqcHost h(file, p, files, nullptr, [&](const std::string& n) { return n == "test_setting" ? setting : std::string(); });
    assert(h.start());
    h.packet(4, 1.0);
    qw::Usercmd c;
    c.buttons = 1;
    h.command(9, c, 13, 1.0);
    assert(c.buttons == 3);  // the module may change what is sent
    assert(c.msec == -1);
    qw::Usercmd altered;
    altered.buttons = 4;
    h.command(10, altered, 13, 1.0);
    assert(altered.msec == 23);
    MsgWriter changedTime;
    writeDeltaUsercmd(changedTime, Usercmd{}, altered, 13);
    assert(changedTime.buf.back() == 23 && pmoveCmd(altered, 13).msec == 23);
    qw::Motion m;
    m.frame(p, 1.0, {});
    qw::CsqcFrame f;
    f.motion = &m;
    f.origin[0] = 100;
    qw::PendingMoves moves;
    moves.sequence = 9;
    moves.ms = 7;
    const qw::CsqcView v = h.frame(f, moves);
    assert(h.module().ok() && v.drawn && v.engineEntities && !v.engineWeapon && v.entities.size() == 1 && v.weapons.size() == 1);
    const qw::SceneEntity& e = v.entities[0];
    assert(e.model == "progs/thing.mdl" && e.frame == 1 && e.origin[0] == 45 && e.origin[1] == 51 && e.origin[2] == 2);
    assert(e.angles[0] == 7 && e.angles[1] == 3 && e.angles[2] == 4);  // the command being typed, the one sent, none after
    assert(v.weapons[0].origin[1] == 2 && v.moved && v.origin[0] == 100 && v.origin[2] == 10);
    assert(p.setAngleCount == 1 && p.setAngles[1] == 90);
    assert(v.lights.size() == 1 && v.lights[0].radius == 200 && v.lights[0].color[0] == 2);
    assert(v.trails.size() == 1 && v.trails[0].flags == 1 && v.trails[0].to[0] == 10);
    assert(p.beams[0].entity > qw::kRdMaxEdicts && p.beams[0].type == 2 && p.beams[0].endTime > 1);
    const auto sounds = h.takeSounds();
    assert(sounds.size() == 2 && sounds[0].name == "b.wav" && sounds[0].volume == 0.5f && sounds[0].entity < 0 && h.takeSounds().empty());
    assert(sounds[1].name == "local.wav" && sounds[1].channel == -2 && sounds[1].volume == 0.25f && sounds[1].attenuation == 0);
    const float at[3] = {0, 0, 0};
    assert(h.heard(7, 1, "a.wav", 1, 1, at) && !h.heard(8, 1, "a.wav", 1, 1, at));
    p.csqc = &h.module();
    auto turn = [&](int yaw) {
        MsgWriter w;
        w.u8(svc_setangle); w.u8(0); w.u8(static_cast<uint8_t>(yaw * 256 / 360)); w.u8(0);
        MsgReader r(w.buf.data(), w.size());
        const uint64_t before = p.setAngleCount;
        p.parse(r, 1, 1);
        return p.setAngleCount != before;
    };
    assert(turn(90) && !turn(45));  // the module may keep the view as it is
    p.csqc = nullptr;
    setting = "9";  // a setting changed while playing
    m.frame(p, 2.0, {});
    assert(h.frame(f, moves).entities.empty());  // its predraw said no
    m.frame(p, 2.1, {});
    assert(h.frame(f, moves).entities[0].origin[0] == 95 && p.beams[1].endTime < 0);
}

static void testGunzip() {
    SvcParser sp{SvcEvents{}};
    sp.setServerinfo("\"\\teamplay\\2\\map\\dm3\"");
    assert(sp.serverinfo.size() == 2 && sp.serverinfo["teamplay"] == "2" && sp.serverinfo["map"] == "dm3");
    const std::vector<uint8_t> z = {31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 43, 44, 207, 75, 173, 40, 81, 40, 28, 12, 20, 0, 143, 69, 56, 116, 140, 0, 0, 0};
    const std::vector<uint8_t> out = gunzip(z);
    assert(out.size() == 140 && std::string(out.begin(), out.begin() + 14) == "qwnext qwnext ");
    auto cut = z;
    cut.resize(20);
    assert(gunzip(cut) == cut && gunzip({1, 2, 3}).size() == 3);
}

static void testTextSize() {
    const std::string s = "a { font-size: 14dp; height: 30dp; } b { font-size:40dp; } c { font-size: 1.2em; }";
    assert(sized(s, 100) == s);
    const std::string big = sized(s, 130);
    assert(big.find("font-size: 18.2dp; height: 30dp;") != std::string::npos);
    assert(big.find("font-size: 40.0dp") != std::string::npos && big.find("font-size: 1.2em") != std::string::npos);
    assert(sized("font-size:", 120) == "font-size:");
}

static void testPointer() {
    for (const int side : {38, 48, 96, 144})
        for (const PointerLook look : {PointerLook::Still, PointerLook::Over, PointerLook::Hit}) {
            const std::vector<uint8_t> p = pointerPicture(look, 0x0070f0, side);
            const auto seen = [&](int x, int y) { return p[static_cast<size_t>(y * side + x) * 4 + 3]; };
            const int tip = side * kPointerTip / kPointerBox;
            assert(seen(tip, tip) > 200);  // what is under the tip is what gets clicked
            int edge = 0;
            for (int i = 0; i < side; i++) edge += seen(i, 0) + seen(0, i) + seen(i, side - 1) + seen(side - 1, i);
            assert(edge == 0);  // nothing cut off
            for (int y = 0; y < side; y++) for (int x = 0; x < y; x++) assert(std::abs(seen(x, y) - seen(y, x)) < 40);  // the same on both sides
        }
}

static void testMenuColor() {
    const std::string page = "a { color: #0070f0; background-color: #1a1d2280; border: 1dp #4aa3ff; } b { color: #fffffe; } c { color: #0070f080; }";
    assert(tinted(page, kMenuBlue) == page);
    const std::string red = tinted(page, 0xc02020);
    assert(red.find("color: #c02020;") != std::string::npos);   // the accent is the color itself
    assert(red.find("#c0202080") != std::string::npos);         // and keeps how much is seen through it
    assert(red.find("#1a1d2280") != std::string::npos && red.find("#4aa3ff") != std::string::npos);  // greys and team blue stay
    assert(red.find("b { color: #ffffff; }") != std::string::npos);
    assert(tinted(page, 0xffff00).find("b { color: #0a0c10; }") != std::string::npos);  // dark words on yellow
    for (const int c : {0x000000, 0xffffff, 0x808080, 0x0070f1}) assert(tinted(page, c).size() == page.size());
    assert(tinted("#", 1) == "#" && tinted("#0070f", 1) == "#0070f");
}

static void testMvdz() {
    namespace fs = std::filesystem;
    const fs::path dir = fs::temp_directory_path() / ("qwnext-mvdz-" + std::to_string(::getpid()));
    fs::create_directories(dir);
    std::vector<uint8_t> demo;
    for (int i = 0; i < 4000; i++) for (const uint8_t b : {13, 6, 3, 0, 0, 0, 1, 1, 1}) demo.push_back(b);  // svc_nop to everyone
    const std::string mvd = (dir / "a b.mvd").string(), small = mvd + "z";
    const auto read = [](const std::string& p) { std::ifstream f(p, std::ios::binary); return std::vector<uint8_t>((std::istreambuf_iterator<char>(f)), {}); };
    const auto write = [](const std::string& p, const std::vector<uint8_t>& b) { std::ofstream(p, std::ios::binary).write(reinterpret_cast<const char*>(b.data()), static_cast<std::streamsize>(b.size())); };
    write(mvd, demo);
    std::atomic<bool> stop{true};
    assert(packDemo(mvd, stop) == "stopped" && read(mvd) == demo && !fs::exists(small));
    stop = false;
    assert(hubSaved(dir.string(), "a b.mvd") == dir.string() + "/a b.mvd");
    assert(packDemo(mvd, stop).empty() && !fs::exists(mvd) && fs::file_size(small) < demo.size() / 4);
    assert(hubSaved(dir.string(), "a b.mvd") == dir.string() + "/a b.mvdz" && hubSaved(dir.string(), "b.mvd").empty());
    {
        DemoPlayer p(small);
        assert(p.advance(1) && p.ok() && std::abs(p.length() - 52) < 0.01);
    }
    std::vector<uint8_t> packed = read(small), cut(packed.begin(), packed.end() - 30);
    std::string why;
    assert(isMvdz(packed) && unpackMvdz(packed, why) == demo && why.empty());
    assert(unpackMvdz(cut, why).empty() && !why.empty());
    packed[packed.size() / 2] ^= 0x40;
    write((dir / "bad.mvdz").string(), packed);
    {
        DemoPlayer bad((dir / "bad.mvdz").string());
        assert(!bad.advance(1) && bad.error().find(".mvdz") != std::string::npos);
    }
    assert(!unpackDemo((dir / "bad.mvdz").string(), stop).empty() && fs::exists(dir / "bad.mvdz") && !fs::exists(dir / "bad.mvd"));
    write(mvd, {1, 2, 3});  // a file in the way: neither is touched
    assert(!unpackDemo(small, stop).empty() && fs::exists(small) && read(mvd).size() == 3);
    fs::remove(mvd);
    DemoPacker all;
    all.start({small, (dir / "none.mvdz").string()}, true);
    DemoPacker::Result r;
    while (!all.poll(r)) std::this_thread::sleep_for(std::chrono::milliseconds(2));
    assert(r.files == 1 && r.failed == 1 && r.after == demo.size() && read(mvd) == demo && !fs::exists(small));
    fs::remove_all(dir);
}

static void testMvdPlayerinfo() {
    SvcParser p{SvcEvents{}};
    p.mvd = true;
    MsgWriter w;
    w.u8(svc_playerinfo); w.u8(3); w.s16(1 | 2048); w.u8(5); w.s16(80); w.u8(7);  // DF_ORIGIN x, DF_MODEL: x = 10, model 7
    w.u8(svc_setangle); w.u8(3); w.u8(0); w.u8(64); w.u8(0);                    // MVD setangle: player byte first
    MsgReader r(w.buf.data(), w.size());
    p.parse(r, 1, 1);
    assert(p.playerStates[3].origin[0] == 10 && p.playerStates[3].modelindex == 7 && p.playerStates[3].frame == 5);
    MsgWriter w2;
    w2.u8(svc_playerinfo); w2.u8(3); w2.s16(4); w2.u8(6); w2.s16(-16);  // only z changes: x and the model stay
    MsgReader r2(w2.buf.data(), w2.size());
    p.parse(r2, 2, 2);
    const PlayerState& st = p.playerStates[3];
    assert(st.origin[0] == 10 && st.origin[2] == -2 && st.modelindex == 7 && st.frame == 6 && st.sequence == 2);
}

static void testCollisionRejects() {
    assert(!qw::Collision::load({}));
    std::vector<uint8_t> b(4 + 15 * 8, 0);
    b[0] = 29;  // BSP29 header with every lump empty: no models, no nodes
    assert(!qw::Collision::load(b));
    b[0] = 30;
    assert(!qw::Collision::load(b));
}

static void testUsercmd() {
    qw::MsgWriter w;
    qw::Usercmd a, b;
    qw::writeDeltaUsercmd(w, a, b, 13);  // no change: bits 0, msec
    assert(w.buf.size() == 2 && w.buf[0] == 0 && w.buf[1] == 13);
    w.clear();
    b.angles[1] = 90; b.forward = 400; b.buttons = 2;
    qw::writeDeltaUsercmd(w, a, b, 13);
    // CM_ANGLE2 | CM_FORWARD | CM_BUTTONS, yaw 90 = 0x4000, forward 400 = 0x0190, buttons, msec
    const std::vector<uint8_t> want = {128 | 4 | 32, 0x00, 0x40, 0x90, 0x01, 2, 13};
    assert(w.buf == want);
    w.clear();
    b.angles[0] = -10;  // negative pitch wraps to 16 bits
    qw::writeDeltaUsercmd(w, a, b, 1);
    assert(w.buf[0] == (1 | 128 | 4 | 32));
    assert(qw::MsgReader(w.buf.data() + 1, 2).angle16() < -9.9f);
}

static void testSound() {
    // 8-bit mono WAV, 4 samples, with a cue point at sample 2
    std::vector<uint8_t> f = {'R', 'I', 'F', 'F', 0, 0, 0, 0, 'W', 'A', 'V', 'E'};
    auto u32 = [&](uint32_t v) { for (int k = 0; k < 4; k++) f.push_back(static_cast<uint8_t>(v >> (8 * k))); };
    auto u16 = [&](uint16_t v) { f.push_back(static_cast<uint8_t>(v)); f.push_back(static_cast<uint8_t>(v >> 8)); };
    f.insert(f.end(), {'f', 'm', 't', ' '}); u32(16); u16(1); u16(1); u32(11025); u32(11025); u16(1); u16(8);
    f.insert(f.end(), {'d', 'a', 't', 'a'}); u32(4); f.insert(f.end(), {128, 255, 0, 192});
    f.insert(f.end(), {'c', 'u', 'e', ' '}); u32(28); u32(1); for (uint32_t v : {0u, 0u, 0u, 0u, 0u, 2u}) u32(v);
    auto w = qw::loadWav(f);
    assert(w && w->rate == 11025 && w->samples.size() == 4 && w->samples[0] == 0 && w->samples[2] == -1 && w->loopStart == 2);
    f[20] = 3;  // format 3 (float): refused
    assert(!qw::loadWav(f));

    qw::Wav tone;
    tone.rate = 44100;
    tone.samples.assign(100, 0.5f);
    qw::Mixer m;
    m.setVolume(1);
    const float at[3] = {0, 0, 0}, right[3] = {0, 1, 0}, onRight[3] = {0, 100, 0}, far[3] = {0, 2000, 0};
    m.setListener(at, right, 1);
    m.start(5, 1, &tone, 1, 1, onRight);
    float out[8] = {};
    m.mix(out, 4, 44100);
    assert(out[1] > 0.4f && out[0] < 0.01f);  // on the listener's right: right channel only, 10% quieter at 100 units
    m.start(5, 1, &tone, 1, 1, far);          // same entity and channel: replaces the voice; 2000 units: silent
    float out2[8] = {};
    m.mix(out2, 4, 44100);
    assert(m.voices() == 1 && out2[0] == 0 && out2[1] == 0);
    m.start(1, 2, &tone, 1, 1, far);          // the followed player (entity 1): full volume both sides
    float out3[2] = {};
    m.mix(out3, 1, 44100);
    assert(out3[0] == 0.5f && out3[1] == 0.5f);
    float rest[400] = {};
    m.mix(rest, 200, 44100);  // past the 100 samples: one-shot voices end
    assert(m.voices() == 0);
    float wind[2] = {}, none[2] = {};
    m.setAmbient(1, &tone, 0.5f, 0.25f);  // half way there, then there and no further, then gone
    m.mix(wind, 1, 44100);
    assert(wind[0] == 0.125f && wind[1] == 0.125f);
    m.setAmbient(1, &tone, 0.5f, 5), wind[0] = 0;
    m.mix(wind, 1, 44100);
    assert(wind[0] == 0.25f);
    m.setAmbient(1, nullptr, 0, 0);
    m.mix(none, 1, 44100);
    assert(none[0] == 0);

    // The client's own sounds for temp entities: 4 nails in 5 clink, the others ricochet with ezQuake's odds (1, 1, 2 of 4).
    int tink = 0, ric[4] = {};
    for (unsigned d = 0; d < 100; d++) {
        const std::string s = qw::tempEventSound(d % 2, d);
        if (s == "weapons/tink1.wav") tink++;
        else ric[s[11] - '0']++;  // weapons/ricN.wav
    }
    assert(tink == 80 && ric[1] == 5 && ric[2] == 5 && ric[3] == 10);
    assert(std::string(qw::tempEventSound(3, 7)) == "weapons/r_exp3.wav" && std::string(qw::tempEventSound(4, 0)) == "weapons/r_exp3.wav");
    assert(!qw::tempEventSound(2, 0) && !qw::tempEventSound(12, 0));  // pellets and blood are silent
}

static void testBinds() {
    const qw::CfgImport im = qw::importEzCfg("bind F2 \"hud; fov 110\"\nbind TAB +showscores\nbind x \"hud;\"\nbind mouse1 hud\n", {"hud", "fov"});
    assert((im.commands == std::vector<std::string>{"bind f2 \"hud; fov 110\"", "bind tab \"+showscores\"", "bind x \"hud;\"", "bind mouse1 \"hud\""}) && im.binds == 2);
    qw::Settings st;
    st.binds["f2"] = "hud; fov 110";
    const qw::Settings back = qw::Settings::parse(st.serialize() + "bind nosuchkey hud\nbind \" hud\nbind q\n");
    assert(back.binds.size() == 2 && back.binds.at("f2") == "hud; fov 110" && back.binds.at("q").empty());  // "bind q": a cleared key
    std::string k = "KP_Enter";
    assert(qw::Settings::keyName(k) && k == "kp_enter");
    k = ";";
    assert(!qw::Settings::keyName(k));
    assert((qw::Console::statements("hud; say \"a;b\" // x") == std::vector<std::string>{"hud", " say \"a;b\" "}));
}

static void testVars() {  // the client keeps what it read until the version changes
    qw::Vars a, b;
    assert(a.version() == b.version());
    a["x"] = "1";
    const uint64_t one = a.version();
    b["x"] = "2";
    assert(one != 0 && one != b.version());
    const qw::Vars copy = a;
    assert(copy.version() == one && copy.at("x") == "1");
    a.erase("x");
    assert(a.version() != one && a.empty() && !a.contains("x"));
    b.eraseIf([](const auto& kv) { return kv.second == "2"; });
    assert(b.empty() && b.version() != a.version());
}
static void testCfgImport() {
    testVars();
    using Lines = std::vector<std::string>;
    assert((qw::importEzCfg("bottomcolor \"4\"\ntopcolor \"13\"\ndefault_fov \"114\"\nshow_fps \"1\"\ncl_fakeshaft \"2\"\ngl_contrast \"1.2\"\nscr_teaminfo \"0\"\nruleset \"qcon\"\ns_ambientlevel \"0\"\n").commands ==
            Lines{"show_fps 1", "cl_fakeshaft 1", "set v_contrast \"1.2\"", "ruleset qcon", "set s_ambientlevel \"0\"", "set hud_team \"0\"", "fov 114", "color 13 4"}));
    assert((qw::importEzCfg("fov 100\ndefault_fov 90\nruleset nosuch\nmtu \"\"\ngender m\nviewsize 110").commands == Lines{"fov 100", "setinfo gender \"m\"", "set scr_viewsize \"110\""}));
    {   // the list of teammates: ezQuake has one of its own and one that is an element
        const auto of = [](const char* text) { return qw::importEzCfg(text).commands; };
        const auto has = [](const Lines& l, const char* c) { return std::find(l.begin(), l.end(), c) != l.end(); };
        assert((of("scr_newhud 1\nscr_teaminfo 0\nhud_teaminfo_show 1\n") == Lines{"hud_style ezquake", "set hud_teaminfo_show \"1\"", "set hud_team \"3\""}));
        assert((of("scr_teaminfo 1\nscr_teaminfo_scale 2\n") == Lines{"set hud_team \"2\""}) && (of("scr_teaminfo 1\nscr_teaminfo_align_right 0\n") == Lines{"set hud_team \"1\""}));
        const Lines l = of("scr_newhud 1\nhud_teaminfo_show 0\nscr_teaminfo 1\nscr_teaminfo_scale 0.9\nscr_teaminfo_order \"%n %w\"\nscr_teaminfo_y 10\n");
        assert(has(l, "set hud_team \"3\"") && has(l, "set hud_teaminfo_scale \"0.9\"") && has(l, "set hud_teaminfo_layout \"%n %w\"") && has(l, "set hud_teaminfo_pos_y \"65\""));
        assert(std::find(l.begin(), l.end(), "set hud_teaminfo_show \"1\"") > std::find(l.begin(), l.end(), "set hud_teaminfo_show \"0\"") && l.back() != "set hud_teaminfo_show \"0\"");
        assert(has(of("gl_textureless 1\nr_drawflat 0\n"), "set r_drawflat \"1\"") && of("gl_textureless 1\nr_drawflat 2\n").size() == 1 && of("gl_textureless 0\n").empty());
    }
    const qw::CfgImport im = qw::importEzCfg(
        "// comment\r\nname                \"tiba x\"\r\nFOV \"150\"\nvid_vsync \"0\"; bind mouse1 +attack\nalias +a \"x;y\"\n"
        "teamtopcolor \"13\"\nteambottomcolor \"-1\"\nenemytopcolor \"-1\"\nenemybottomcolor \"-1\"\nnoskins \"2\"\n"
        "gl_turbalpha \"0.05\"\ngl_anisotropy \"9\"\ngl_multisamples \"0\"\nteamskin \"../evil\"\ngl_clear \"1\"\ngl_clear \"0\"\nexec foo.cfg\n");
    const std::vector<std::string> want = {"name \"tiba x\"", "fov 140", "vsync 0", "bind mouse1 \"+attack\"", "alias +a \"x;y\"", "noskins 0", "r_wateralpha 0.10", "r_anisotropy 8", "r_msaa 0", "teamskin off", "teamcolor 13 13", "enemycolor off"};
    assert(im.commands == want);
    assert(im.binds == 1 && im.aliases == 1 && im.execs == 1 && im.ignored == std::vector<std::string>{"gl_clear"} && im.notes.size() == 4);
}

// A map of boxes: floor at z 0, a 16-unit step at x 128, a wall at x 512. Model 1 is a lift: 160 wide, its top at its origin.
static std::vector<uint8_t> boxMap(const char* format = "\x1d\0\0") {  // or BSP2, 2PSB
    const bool bsp2 = format[0] == 'B', wide = bsp2 || format[0] == '2';
    MsgWriter planes, nodes, clips, leaves, models;
    int count = 0;
    auto plane = [&](int axis, float d) {
        for (int k = 0; k < 3; k++) planes.f32(k == axis ? 1.0f : 0.0f);
        planes.f32(d); planes.s32(axis);
        return count++;
    };
    const uint8_t zero[40] = {};
    const size_t leaf = bsp2 ? 40 : wide ? 28 : 24;
    auto children = [&](MsgWriter& w, int front, int back) {
        for (int c : {front, back}) if (wide) w.s32(c); else w.s16(static_cast<int16_t>(c));
    };
    auto node = [&](int axis, float d, int front, int back) { nodes.s32(plane(axis, d)); children(nodes, front, back); nodes.raw(zero, bsp2 ? 32 : wide ? 20 : 16); };
    auto clip = [&](int axis, float d, int front, int back) { clips.s32(plane(axis, d)); children(clips, front, back); };
    leaves.s32(-2); leaves.raw(zero, leaf);  // leaf 0 (child -1) solid, leaf 1 (child -2) empty
    const uint8_t loud[4] = {10, 20, 30, 40};
    leaves.s32(-1); leaves.raw(zero, leaf - 4); leaves.raw(loud, 4);
    node(0, 512, -1, 1); node(0, 128, 2, 3); node(2, 16, -2, -1); node(2, 0, -2, -1);
    clip(0, 496, -2, 1); clip(0, 112, 2, 3); clip(2, 40, -1, -2); clip(2, 24, -1, -2);  // the player's box is 16 wide each way, 24 down, 32 up
    const float lo[3] = {-80, -80, -8}, hi[3] = {80, 80, 0}, down[3] = {16, 16, 32}, grow[3] = {16, 16, 24};
    for (int k = 0; k < 3; k++) {
        node(k, hi[k], -2, 4 + k * 2 + 1); node(k, lo[k], k < 2 ? 4 + k * 2 + 2 : -1, -2);
        clip(k, hi[k] + grow[k], -1, 4 + k * 2 + 1); clip(k, lo[k] - down[k], k < 2 ? 4 + k * 2 + 2 : -2, -1);
    }
    for (int head : {0, 4}) { for (const float* b : {lo, hi}) for (int k = 0; k < 3; k++) models.f32(head ? b[k] : 0); models.raw(zero, 12); for (int h : {head, head, -1, -1, 0, 0, 0}) models.s32(h); }
    MsgWriter out;
    out.raw(reinterpret_cast<const uint8_t*>(format), 4);
    const MsgWriter none;
    const MsgWriter* lumps[15] = {&none, &planes, &none, &none, &none, &nodes, &none, &none, &none, &clips, &leaves, &none, &none, &none, &models};
    int at = 124;
    for (const MsgWriter* l : lumps) { out.s32(at); out.s32(static_cast<int>(l->size())); at += static_cast<int>(l->size()); }
    for (const MsgWriter* l : lumps) out.raw(l->buf.data(), l->size());
    return out.buf;
}

static void testBoxCollision(const char* format) {
    const auto c = Collision::load(boxMap(format));
    assert(c && c->models() == 2);
    const std::vector<Collision::Physent> world(1), lift = {{}, {1, {0, 0, 64}}}, player = {{}, {Collision::kPlayerBox, {100, 0, 24.5f}}};
    const float top[3] = {0, 0, 200}, bottom[3] = {0, 0, -200}, left[3] = {0, 0, 24.5f}, right[3] = {105, 0, 24.5f};
    assert((c->ambient(top) == std::array<uint8_t, 4>{10, 20, 30, 40}) && (c->ambient(bottom) == std::array<uint8_t, 4>{}));
    assert(std::fabs(c->traceLine(world, top, bottom).endpos[2]) < 0.1f && std::fabs(c->trace(world, top, bottom).endpos[2] - 24) < 0.1f);
    assert(std::fabs(c->traceLine(lift, top, bottom).endpos[2] - 64) < 0.1f && c->traceLine(lift, top, bottom).ent == 1);
    assert(std::fabs(c->trace(lift, top, bottom).endpos[2] - 88) < 0.1f);
    const Collision::Trace t = c->trace(player, left, right);  // two boxes 32 wide touch 32 apart; a line goes through
    assert(std::fabs(t.endpos[0] - 68) < 0.1f && t.ent == 1 && c->traceLine(player, left, right).fraction == 1);
}

static const Movevars kMoves{800, 100, 320, 500, 10, 0.7f, 10, 4, 4, 1};

static void testPlayerMove() {
    const auto c = Collision::load(boxMap());
    auto move = [&](PmoveState& s, int forward, int buttons, const Movevars& mv = kMoves) {
        Usercmd u;
        u.forward = static_cast<int16_t>(forward);
        u.buttons = static_cast<uint8_t>(buttons);
        playerMove(*c, {{}}, mv, pmoveCmd(u, 13), s);
    };
    for (int way : {400, -400}) {  // a free run goes exactly as far as its speed says, both ways
        PmoveState s;
        s.origin[0] = -300.07f; s.origin[1] = -7.03f; s.origin[2] = 24;
        for (int i = 0; i < 60; i++) {
            const float x = s.origin[0];
            move(s, way, 0);
            assert(std::fabs(s.origin[0] - x - s.velocity[0] * 0.013f) < 0.002f && std::fabs(s.origin[1] + 7.03f) < 0.001f);
        }
        assert(std::fabs(s.velocity[0]) > 300);
    }
    {  // a spectator speeds up to the server's limit, stops when the keys are let go, and flies where they look
        float at[3] = {0, 0, 0}, v[3] = {0, 0, 0};
        PmoveCmd fly;
        fly.angles[1] = 90;
        fly.forward = 800;
        fly.msec = 10;
        for (int i = 0; i < 100; i++) spectatorMove(kMoves, fly, at, v);
        assert(v[1] > 400 && v[1] <= kMoves.spectatormaxspeed + 1 && std::fabs(at[0]) < 1 && at[1] > 300);
        fly.forward = 0;
        for (int i = 0; i < 200; i++) spectatorMove(kMoves, fly, at, v);
        assert(v[1] == 0);
    }
    PmoveState s;
    s.origin[2] = 24;
    int jumps = 0, landed = 0;
    for (int i = 0; i < 160; i++) {  // tap, press again in the air and hold: it jumps again as it lands, and only then
        const bool wasDown = s.onground;
        move(s, 0, i < 3 || (i > 20 && i < 159) ? 2 : 0);
        jumps += s.velocity[2] > 250;
        landed += s.onground && !wasDown && i > 3;
    }
    assert(jumps == 2 && landed == 2 && s.onground);
    s = PmoveState{};  // still falling, less than a unit above the floor: a jump is a whole jump
    s.origin[2] = 24.5f;
    s.velocity[2] = -250;
    move(s, 0, 2);
    assert(std::fabs(s.velocity[2] - (270 - 800 * 0.013f)) < 0.1f);
    Movevars air = kMoves;  // pm_airstep: a jump against the 16-unit step climbs it
    air.airstep = air.pground = true;
    s = PmoveState{};
    s.origin[2] = 24;
    s.onground = true;
    for (int i = 0; i < 300; i++) move(s, 400, i % 40 < 20 ? 2 : 0, air);
    assert(s.origin[0] > 495 && s.origin[2] >= 39.9f);

    SvcParser p{SvcEvents{}};  // what the server says of a player: Z_EXT bits both know, else only dead or alive
    PlayerState st;
    st.flags = 1 << kPfPmcShift | kPfOnGround;
    assert(!pmoveState(p, st).jumpHeld && !pmoveState(p, st).onground);
    p.serverinfo["*z_ext"] = "511";
    assert(pmoveState(p, st).jumpHeld && pmoveState(p, st).onground && pmoveState(p, st).type == PmType::Normal);
    st.flags = kPfDead;
    assert(pmoveState(p, st).type == PmType::Dead);
    st.flags = 5 << kPfPmcShift;
    assert(pmoveState(p, st).type == PmType::None);

    std::vector<uint8_t> loop = boxMap();  // a clipnode that leads to itself: refused, not walked for ever
    int32_t clips;
    std::memcpy(&clips, loop.data() + 4 + 9 * 8, 4);
    loop[static_cast<size_t>(clips) + 4] = loop[static_cast<size_t>(clips) + 5] = 0;
    assert(!Collision::load(loop));

    std::vector<uint8_t> odd = boxMap();  // a plane whose axis is no axis: not used as an index
    int32_t planes;
    std::memcpy(&planes, odd.data() + 4 + 1 * 8, 4);
    const int32_t wrong = -100000000;
    for (size_t i = 0; i < 4; i++) std::memcpy(&odd[static_cast<size_t>(planes) + i * 20 + 16], &wrong, 4);
    const float above[3] = {0, 0, 200}, below[3] = {0, 0, -200};
    const auto same = Collision::load(odd);
    assert(same && std::fabs(same->traceLine({{0, {0, 0, 0}}}, above, below).endpos[2]) < 0.1f);
}

// Another player and a rocket seen while we play: 1000 frames a second out of 77 packets a second whose arrival jitters.
static void testMotion() {
    const auto c = Collision::load(boxMap());
    SvcParser p{SvcEvents{}};
    p.models = {"", "maps/box.bsp", "*1", "progs/missile.mdl"};
    p.servercount = 7;
    p.ext.fte = kFteAccurateTimings;
    Motion m;
    PmoveState other;
    other.origin[0] = -300; other.origin[2] = 24.1f;
    PmoveCmd run;
    run.forward = 400;
    run.msec = 13;
    std::vector<std::pair<double, float>> truth;  // the server's: when, x
    const double kLag = 0.030, kPacket = 0.013;
    double command = 0.005, physics = 0;
    int sent = 0, arrived = 0;
    struct Packet { double at; PlayerState other; float rocket, door; int physMs; };
    std::deque<Packet> wire;
    auto jitter = [](int n) { return ((n * 7919) % 7 - 3) * 0.001; };  // -3..3 ms
    auto rocketX = [](double t) { return static_cast<float>(-2000 + 1000 * t); };
    auto doorZ = [](double t) { return static_cast<float>(std::min(50.0, 100 * std::max(0.0, t - 0.5))); };
    float lastX = 0, lastRocket = 0;
    double worst = 0;
    for (int ms = 0; ms < 3500; ms++) {
        const double t = ms * 0.001;
        for (; command <= t; command += 0.013) { playerMove(*c, {{}}, kMoves, run, other); truth.push_back({command, other.origin[0]}); }
        for (; physics + 0.0137 <= t; physics += 0.0137) {}
        for (; sent * kPacket <= t; sent++) {
            Packet k{t + kLag + jitter(sent), {}, rocketX(physics), doorZ(physics), static_cast<int>(physics * 1000)};
            for (int j = 0; j < 3; j++) { k.other.origin[j] = std::trunc(other.origin[j] * 8) / 8; k.other.velocity[j] = std::trunc(other.velocity[j]); }
            k.other.msec = static_cast<int>((t - (command - 0.013)) * 1000);
            k.other.move[0] = 400;
            wire.push_back(k);
        }
        while (!wire.empty() && wire.front().at <= t) {
            const Packet& k = wire.front();
            ++arrived;
            p.now = t;
            p.lastSequence = p.validSequence = arrived;
            p.playerStates[3] = k.other;
            p.playerStates[3].sequence = arrived;
            p.playerStates[0].sequence = arrived;
            p.stats[kStatTime] = k.physMs;
            EntityState rocket, door;
            rocket.number = 60; rocket.modelindex = 3; rocket.origin[0] = k.rocket;
            door.number = 50; door.modelindex = 2; door.origin[1] = 300; door.origin[2] = k.door;  // out of the way
            p.frames[arrived & kUpdateMask].entities = {door, rocket};
            wire.pop_front();
        }
        m.frame(p, t, {true, &*c});
        if (!arrived) continue;
        const float x = m.player(3, p.playerStates[3]).origin[0];
        const EntityState& rs = p.frames[arrived & kUpdateMask].entities[1];
        const float rx = m.entity(60, rs.origin, rs.angles).origin[0], dz = m.entity(50, p.frames[arrived & kUpdateMask].entities[0].origin, rs.angles).origin[2];
        assert(x < 498 && dz <= 50.01f);
        if (ms > 1000 && x < 400) {  // up to speed
            assert(x - lastX > 0.15f && x - lastX < 0.5f);
            // where the server's lag compensation takes it to be: 1/77 s after our newest packet, half a packet old on average
            const double when = t - kLag + 1 / 77.0 - kPacket / 2;
            size_t i = truth.size() - 1;
            while (truth[i].first > when) --i;
            const double tx = truth[i].second + 320 * (when - truth[i].first);
            worst = std::max(worst, std::fabs(tx - x));
        }
        if (ms > 1000) assert(rx - lastRocket > 0.5f && rx - lastRocket < 1.5f);
        lastX = x;
        lastRocket = rx;
    }
    assert(worst < 1.5 && lastX > 495);  // ran into the wall in the end
    p.playerStates[3].origin[0] = -200;  // teleport: there at once
    p.playerStates[3].sequence = p.playerStates[0].sequence = p.lastSequence = ++arrived;
    p.now = 3.5;
    m.frame(p, 3.5, {true, &*c});
    assert(std::fabs(m.player(3, p.playerStates[3]).origin[0] + 200) < 8);
    {  // cl_predict_*: a runner on a straight line, 20 ms ahead of the packet
        const auto runner = [&](Motion::View v, float speed) {
            SvcParser q{SvcEvents{}};
            Motion g;
            q.players[0].ping = 50;
            v.playing = true;
            for (int i = 1; i <= 200; i++) {
                q.now = i * 0.013;
                q.lastSequence = i;
                q.playerStates[3].sequence = q.playerStates[0].sequence = i;
                q.playerStates[3].velocity[0] = speed;
                q.playerStates[3].origin[0] = static_cast<float>(speed * q.now);
                g.frame(q, q.now, v);
            }
            return g.player(3, q.playerStates[3]).origin[0] - q.playerStates[3].origin[0];
        };
        const float full = runner({}, 320), stands = movevars(SvcParser{SvcEvents{}}).maxspeed;
        Motion::View half, scaled, off;
        half.half = scaled.scale = true;
        off.guess = false;
        assert(full > 3 && std::fabs(runner(half, 320) - full / 2) < 0.2f && runner(off, 320) < -3);
        assert(stands <= 0 || std::fabs(runner(scaled, stands / 4) - runner({}, stands / 4) / 4) < 0.2f);
        // a guess that was wrong: gone at once, evenly in 40 ms, or two thirds in 40 ms
        for (int lerp : {0, 1, 2}) {
            Motion::View v;
            v.playing = true;
            v.lerp = lerp;
            SvcParser q{SvcEvents{}};
            Motion g;
            for (int i = 1; i <= 50; i++) {
                q.now = i * 0.013;
                q.lastSequence = q.playerStates[3].sequence = q.playerStates[0].sequence = i;
                if (i == 50) q.playerStates[3].origin[0] = 20;
                g.frame(q, q.now, v);
            }
            assert(std::fabs(g.player(3, q.playerStates[3]).origin[0] - (lerp ? 0 : 20)) < 0.1f);
            g.frame(q, q.now + 0.041, v);
            const float left = 20 - g.player(3, q.playerStates[3]).origin[0];
            assert(lerp == 2 ? left > 6 && left < 8 : std::fabs(left) < 0.1f);
        }
    }
    m.frame(p, 3.501, {true, nullptr, true});  // cl_nolerp
    assert(m.player(3, p.playerStates[3]).origin[0] == -200);

    // Watching a demo: 26 or 39 ms between packets, no velocities, no clock of the server.
    SvcParser d{SvcEvents{}};
    d.mvd = true;
    Motion w;
    double next = 0;
    int n = 0;
    for (int ms = 0; ms < 3000; ms++) {
        const double t = ms * 0.001;
        if (t >= next) {
            d.now = next;
            d.lastSequence = ++n;
            d.playerStates[2].sequence = n;
            d.playerStates[2].origin[0] = static_cast<float>(320 * next);
            d.playerStates[2].viewangles[1] = static_cast<float>(std::remainder(170 + 90 * next, 360.0));  // through 180
            next += n % 3 ? 0.039 : 0.026;
        }
        w.frame(d, t, {});
        const Motion::Pose at = w.player(2, d.playerStates[2]);
        if (ms > 500) {
            assert(at.origin[0] - lastX > 0.1f && at.origin[0] - lastX < 0.6f);
            assert(std::fabs(angleDiff(at.angles[1], static_cast<float>(170 + 90 * (t - 0.035)))) < 1.5f);
        }
        lastX = at.origin[0];
    }
}

// Effects that begin under water carry a mark, for the shader to dim them seen from above.
static void testWetEffects() {
    std::vector<uint8_t> f = boxMap();
    int32_t leaves = 0;
    std::memcpy(&leaves, &f[4 + 8 * 10], 4);
    const int32_t water = kContentsWater;
    for (const bool wet : {false, true}) {
        if (wet) std::memcpy(&f[static_cast<size_t>(leaves) + 28], &water, 4);  // leaf 1, all that is open
        const auto c = Collision::load(f);
        assert(c);
        qw::Effects fx;
        bool cleared = false;
        fx.effect({3, 1, {0, 0, 200}, 5}, nullptr);
        const auto all = fx.take(cleared, &*c);
        assert(!all.empty() && std::all_of(all.begin(), all.end(), [&](const qw::FxParticle& p) { return (p.seed < 0) == wet && p.seed >= -2 && p.seed <= 1; }));
    }
}

// Our own player as the window drives it: a frame a millisecond, a command every 13, the server's answer 26 later.
static void testOwnView() {
    const auto c = Collision::load(boxMap());
    struct Answer { double at; int ack; PmoveState state; float lift; };
    enum { Run, Lift, Shove, Teleport };
    for (int what : {Run, Lift, Shove, Teleport}) {
        SvcParser p{SvcEvents{}};
        p.models = {"", "maps/box.bsp", "*1"};
        p.servercount = 1;
        PmoveState sv;
        sv.origin[0] = what == Lift ? 0 : -400.0f;
        sv.origin[2] = 24.1f;
        Usercmd held;
        held.forward = what == Lift ? 0 : 400;
        Motion m;
        OwnView own;
        std::vector<Usercmd> sent(1);
        std::deque<Answer> wire;
        double nextSend = 0;
        int ack = 0, packets = 0, big = 0;
        float last[3] = {0, 0, 0}, lift = 0;
        for (int ms = 0; ms < 3000; ms++) {
            if (ms >= nextSend) {
                nextSend += 13;
                sent.push_back(held);
                const float to = static_cast<float>(150 * std::max(0, ms - 200) * 0.001);
                if (what == Lift) { sv.origin[2] += to - lift; lift = to; }  // SV_Push carries who stands on it
                if (what == Shove && sent.size() == 80) { sv.velocity[2] += 350; sv.velocity[0] -= 500; }
                if (what == Teleport && sent.size() == 80) sv.origin[0] -= 500;
                playerMove(*c, {{}, {what == Lift ? 1 : -1, {0, 0, lift}}}, kMoves, pmoveCmd(held, 13), sv);
                wire.push_back({ms + 26.0, static_cast<int>(sent.size()) - 1, sv, lift});
            }
            while (!wire.empty() && wire.front().at <= ms) {
                const Answer& a = wire.front();
                ack = a.ack;
                p.now = ms * 0.001;
                p.lastSequence = p.validSequence = ++packets;
                PlayerState& me = p.playerStates[0];
                me.sequence = packets;
                for (int k = 0; k < 3; k++) { me.origin[k] = std::trunc(a.state.origin[k] * 8) / 8; me.velocity[k] = std::trunc(a.state.velocity[k]); }
                EntityState e;
                e.number = 40; e.modelindex = what == Lift ? 2 : 0; e.origin[2] = a.lift;
                p.frames[packets & kUpdateMask].entities = {e};
                wire.pop_front();
            }
            if (!packets) continue;
            PendingMoves in;
            in.held = held;
            in.sequence = static_cast<int>(sent.size()) - 1;
            in.ms = static_cast<float>(13 + ms - nextSend);
            in.cmds.assign(sent.begin() + ack, sent.end());
            m.frame(p, ms * 0.001, {true, &*c});
            own.frame(p, *c, in, m);
            const float dx = own.origin[0] - last[0], dz = own.origin[2] - last[2];
            for (int k = 0; k < 3; k++) last[k] = own.origin[k];
            if (ms < 600) continue;
            if (what == Run && last[0] < 480) assert(dx > 0.2f && dx < 0.44f && dz > -0.05f && dz < 0.4f);  // the step is climbed, not jumped
            if (what == Lift) assert(dz > 0.05f && dz < 0.25f && std::fabs(dx) < 0.02f);
            if (what == Shove) assert(std::fabs(dx) < 1.5f && std::fabs(dz) < 1.5f);
            if (what == Teleport) { big += std::fabs(dx) > 100; assert(std::fabs(dx) < 0.5f || std::fabs(dx) > 400); }
        }
        if (what == Run) assert(last[0] > 495 && std::fabs(last[2] - 40) < 0.2f);
        if (what == Teleport) assert(big == 1);
        p.paused = true;  // the server stopped: so does the eye
        PendingMoves in;
        in.held = held;
        in.sequence = 9999;
        in.ms = 90;
        m.frame(p, 3.05, {true, &*c});
        own.frame(p, *c, in, m);
        assert(own.origin[0] == last[0] && own.origin[2] == last[2]);
    }
}

// A bolt of ours stands for the server's only while it is renewed: with a low ping the answer may come before the shot is played.
static void testOwnBeam() {
    for (const char* bad : {"nan", "-nan", "inf", "1e999", ""}) assert(qw::realOf(bad) == 0 && qw::numberOf(bad) == 0);  // what a broken config may say
    assert(qw::realOf("0.5x") == 0.5f);
    assert(qw::boltAlpha(0) == 1 && qw::boltAlpha(-1) == 1 && qw::boltAlpha(0.01f) == 0.25f && qw::boltAlpha(0.5f) == 0.5f && qw::boltAlpha(5) == 1);  // the bolt is never hidden
    using S = qw::WeaponStep;
    const auto world = Collision::load(boxMap());
    SvcParser p{SvcEvents{}};
    p.models = {"", "maps/test.bsp"};
    p.stats[0] = 100, p.stats[15] = 64;
    p.serverinfo["sv_antilag"] = "1";
    p.validSequence = p.lastSequence = 1;
    const Vfs files(".", "qw");
    qw::EzPredictor ez(p, files, &*world, [](const std::string& n) { return std::string(n == "cl_nopred_weapon" || n == "cl_predict_debug" || n == "cl_predict_legacy" || n == "cl_predict_buffer" ? "0" : "1"); });
    const std::vector<uint8_t> rules{1, 1, 4, 7, 8, 100, 0, 50, 0, 8, 6, 2, 127, S::Default | S::Attack, 1, 0, 128, S::Beam | S::Attack | S::Branch, 1, 0, 10};
    MsgReader r(rules.data(), rules.size());
    ez.setup(r);
    ez.packet(1, 1);
    MsgWriter w;
    w.u8(1), w.u8(255), w.u8(0), w.u8(8 | 16), w.u8(0), w.u8(0), w.u8(0), w.u8(100), w.f32(0), w.f32(0), w.u8(0), w.f32(1), w.u8(0), w.u8(0), w.u8(0);
    MsgReader state(w.buf.data(), w.size());
    ez.updateEntity(100, state);
    Motion motion;
    qw::PendingMoves moves;
    const auto shoot = [&](int sequence, bool held, double now) {
        Usercmd c;
        c.buttons = held;
        ez.command(sequence, c, 13, now);
        moves.sequence = sequence;
        p.now = now;
        motion.frame(p, now, {});
        qw::CsqcFrame f;
        f.motion = &motion;
        ez.frame(f, moves);
    };
    shoot(2, true, 1.01);
    Beam theirs;
    theirs.entity = 1, theirs.type = 2;
    assert(p.beams[0].entity == 1 && p.beams[0].endTime > 1.2 && ez.ownBeam(theirs));  // ours is new: theirs is its echo
    ez.packet(2, 1.13);
    assert(!ez.ownBeam(theirs));  // still held and not renewed: theirs shows
    shoot(3, false, 1.14);
    assert(ez.ownBeam(theirs));  // let go: a late echo does not bring it back
}

static void testGrenadeMover() {
    const auto world = Collision::load(boxMap());
    assert(world);
    const auto root = std::filesystem::temp_directory_path() / "qwnext-grenade-mover";
    std::filesystem::create_directories(root / "qw/progs");
    std::vector<uint8_t> model(84);
    std::memcpy(model.data(), "IDPO", 4);
    model[76] = 2;
    std::ofstream(root / "qw/progs/grenade.mdl", std::ios::binary).write(reinterpret_cast<const char*>(model.data()), model.size());
    SvcParser p{SvcEvents{}};
    p.models = {"", "maps/test.bsp", "*1", "progs/grenade.mdl"};
    p.stats[0] = 100;
    p.validSequence = p.lastSequence = 1;
    EntityState lift;
    lift.number = 50; lift.modelindex = 2; lift.origin[2] = 100;
    p.frames[1].entities.push_back(lift);
    const Vfs files(root.string(), "qw");
    qw::EzPredictor ez(p, files, &*world, [](const std::string&) { return std::string("0"); });
    Motion motion;
    p.now = 1;
    motion.frame(p, 1, {});
    qw::CsqcFrame f;
    f.motion = &motion;
    qw::PendingMoves moves;
    ez.frame(f, moves);
    MsgWriter message;
    message.u8(2); message.u8(3);  // projectile record, position/velocity and model
    for (int value : {0,0,800,0,0,0}) message.s16(value);
    message.f32(1); message.s16(3); message.s16(0);
    MsgReader reader(message.buf.data(), message.size());
    ez.updateEntity(100, reader);
    const auto initial = ez.frame(f, moves);
    assert(initial.entities.size() == 1);
    p.validSequence = p.lastSequence = 2;
    lift.origin[0] = 4; lift.origin[2] = 104;
    p.frames[2].entities = {lift};
    p.now = 1.013;
    motion.frame(p, 1.013, {});
    const auto moved = ez.frame(f, moves);
    assert(moved.entities.size() == 1);
    assert(std::fabs(moved.entities[0].origin[0] - 4) < 0.1f && std::fabs(moved.entities[0].origin[2] - 104) < 0.1f);
    p.validSequence = p.lastSequence = 3;
    lift.origin[0] = 8; lift.origin[2] = 108;
    p.frames[3].entities = {lift};
    MsgWriter update;
    update.u8(2); update.u8(1);
    for (int value : {64,0,864,0,0,0}) update.s16(value);
    update.f32(1.026f);
    MsgReader next(update.buf.data(), update.size());
    ez.updateEntity(100, next);
    p.now = 1.026;
    motion.frame(p, 1.026, {});
    const auto reconciled = ez.frame(f, moves);
    assert(std::fabs(reconciled.entities[0].origin[2] - 108) < 0.1f);
    std::filesystem::remove_all(root);
}

// The files of a match are named as ezQuake names them, and never leave their folder.
static void testMatchName() {
    SvcParser p({});
    const auto put = [&](int i, const char* name, const char* team, bool spec = false) {
        p.players[static_cast<size_t>(i)].userinfo = std::string("\\name\\") + name + "\\team\\" + team + (spec ? "\\*spectator\\1" : "");
    };
    std::map<std::string, std::string> v = scriptDefaults();
    const auto cvar = [&](const std::string& n) { return v[n]; };
    std::tm t{};
    t.tm_year = 126; t.tm_mon = 11; t.tm_mday = 25;
    p.playernum = 1;
    p.gamedir = "qw";
    p.serverinfo = {{"deathmatch", "3"}, {"teamplay", "0"}};
    put(0, "a b", "red"); put(1, "me", "blue"); put(5, "watcher", "", true);
    assert(matchName(p, "dm4", t, cvar).name == "duel/me - me_vs_a_b - [dmm3] - [dm4]");
    p.serverinfo["teamplay"] = "2";
    put(2, "c", "red"); put(3, "d", "blue");
    v["match_format_2on2"] = "2on2/%M/%y-%m-%d_%b_[%M]";
    const MatchName m = matchName(p, "dm2", t, cvar);
    assert(m.type == "2on2" && m.name == "2on2/dm2/26-12-25_red_vs_blue_[dm2]");
    v["match_format_2on2"] = "%t %e %O %E %C %a %k";
    assert(matchName(p, "dm2", t, cvar).name == "blue red 2 2 4 2on2 me_&_d");
    p.serverinfo["teamplay"] = "0";
    assert(matchName(p, "dm2", t, cvar).type == "ffa");
    assert(safeRelative("..\\..//C:/x?y/ con /b. ") == "C_/x_y/_con/b" && safeRelative("../..").empty());
}

// A recording made while playing keeps where we looked, and plays back with it: the server never sends a player its own angles.
static void testRecordedAngles() {
    const std::string path = (std::filesystem::temp_directory_path() / "qwnext-angles.qwd").string();
    {
        QwdWriter q(path);
        MsgWriter w;
        w.s32(1); w.s32(1);  // sequence, acknowledged
        w.u8(svc_serverdata); w.s32(28); w.s32(5); w.str("qw"); w.u8(2); w.str("level");
        for (int i = 0; i < 10; i++) w.f32(1);
        w.u8(svc_maxspeed); w.f32(200);
        w.u8(svc_setpause); w.u8(1);
        q.read(1, w.buf.data(), w.size());
        Usercmd u;
        u.angles[0] = 12; u.angles[1] = -77; u.forward = 400; u.buttons = 1;
        q.cmd(1.01f, 13, u);
        w.clear();
        w.s32(2); w.s32(2);
        w.u8(svc_playerinfo); w.u8(2); w.s16(0); for (int v : {80, 160, 240}) w.s16(static_cast<int16_t>(v)); w.u8(0);
        w.u8(svc_setpause); w.u8(0);
        w.u8(svc_intermission); for (int v : {8, 16, 24}) w.s16(static_cast<int16_t>(v)); for (int v : {0, 64, 0}) w.u8(static_cast<uint8_t>(v));
        q.read(1.02f, w.buf.data(), w.size());
        q.finish(1.03f);
        assert(q.ok());
    }
    for (int wide = 0; wide < 2; wide++) {
        if (wide) {  // the same as unezQuake writes it: 4 bytes more after the buttons of each command
            std::string all;
            { std::ifstream in(path, std::ios::binary); all.assign(std::istreambuf_iterator<char>(in), {}); }
            int32_t len;
            std::memcpy(&len, all.data() + 5, 4);
            all.insert(static_cast<size_t>(9 + len + 5 + 24), 4, '\0');
            std::ofstream(path, std::ios::binary) << all;
        }
        DemoPlayer d(path);
        assert(d.advance(0.005) && d.parser().paused && d.parser().movevars[2] == 200);
        assert(d.advance(1) && d.parser().playernum == 2 && !d.parser().paused);
        const PlayerState& me = d.parser().playerStates[2];
        assert(me.viewangles[0] == 12 && me.viewangles[1] == -77 && me.origin[2] == 30);
        assert(d.parser().intermission && d.parser().intermissionOrigin[1] == 2 && d.parser().intermissionAngles[1] == 90);
    }
    std::remove(path.c_str());
}

struct ZipFile { std::string name; std::vector<uint8_t> packed; uint32_t size; uint16_t method; };
static void le(std::vector<uint8_t>& v, uint32_t x, int bytes) { for (int k = 0; k < bytes; k++) v.push_back(static_cast<uint8_t>(x >> (8 * k))); }
static std::vector<uint8_t> makeZip(const std::vector<ZipFile>& files) {
    std::vector<uint8_t> out, dir;
    for (const ZipFile& f : files) {
        const uint32_t at = static_cast<uint32_t>(out.size());
        auto common = [&](std::vector<uint8_t>& v) {
            le(v, 20, 2); le(v, 0, 2); le(v, f.method, 2); le(v, 0, 4); le(v, 0, 4);  // version, flags, method, time, crc
            le(v, static_cast<uint32_t>(f.packed.size()), 4); le(v, f.size, 4); le(v, static_cast<uint32_t>(f.name.size()), 2);
        };
        le(out, 0x04034b50, 4); common(out); le(out, 3, 2);  // an extra field the directory does not have
        out.insert(out.end(), f.name.begin(), f.name.end());
        le(out, 0, 3);
        out.insert(out.end(), f.packed.begin(), f.packed.end());
        le(dir, 0x02014b50, 4); le(dir, 20, 2); common(dir); dir.resize(dir.size() + 12); le(dir, at, 4);
        dir.insert(dir.end(), f.name.begin(), f.name.end());
    }
    const uint32_t pos = static_cast<uint32_t>(out.size());
    out.insert(out.end(), dir.begin(), dir.end());
    le(out, 0x06054b50, 4); le(out, 0, 4); le(out, static_cast<uint32_t>(files.size()), 2); le(out, static_cast<uint32_t>(files.size()), 2);
    le(out, static_cast<uint32_t>(dir.size()), 4); le(out, pos, 4); le(out, 0, 2);
    return out;
}

static std::vector<uint8_t> tga(uint16_t w, uint16_t h, std::array<uint8_t, 4> c) {
    std::vector<uint8_t> f = {0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0};
    le(f, w, 2); le(f, h, 2); f.push_back(32); f.push_back(0x28);
    for (int i = 0; i < w * h; i++) for (int k : {2, 1, 0, 3}) f.push_back(c[static_cast<size_t>(k)]);
    return f;
}

static void testNewArt() {
    namespace fs = std::filesystem;
    const fs::path base = fs::temp_directory_path() / "qwnext_test_art";
    fs::remove_all(base);
    auto write = [&](const std::string& name, const std::vector<uint8_t>& d) {
        fs::create_directories((base / name).parent_path());
        std::ofstream(base / name, std::ios::binary).write(reinterpret_cast<const char*>(d.data()), static_cast<std::streamsize>(d.size()));
    };
    auto text = [](const std::optional<std::vector<uint8_t>>& d) { return d ? std::string(d->begin(), d->end()) : std::string("(none)"); };
    auto stored = [](const std::string& name, const std::string& s) { return ZipFile{name, {s.begin(), s.end()}, static_cast<uint32_t>(s.size()), 0}; };
    const std::vector<uint8_t> packed = {0x2b, 0x49, 0xad, 0x28, 0x29, 0x2d, 0x4a, 0x54, 0xc8, 0xcb, 0x2f, 0x4b, 0xd4, 0x51, 0x28, 0xc1, 0xc9, 0x53, 0x04, 0x00};
    write("qw/progs/a.mdl", {'l', 'o', 'o', 's', 'e'});
    write("qw/alone.txt", {'d'});
    write("qw/a.pk3", makeZip({stored("both.txt", "first archive"), stored("progs/a.mdl", "new")}));
    write("qw/b.PK3", makeZip({stored("Both.txt", "last archive"), {"packed.txt", packed, 41, 8}, {"liar.txt", packed, 40, 8}, {"odd.txt", packed, 41, 12}}));
    const std::vector<uint8_t> whole = makeZip({stored("cut.txt", "cut")});
    {
        const Vfs v(base.string(), "qw");
        assert(text(v.read("both.txt")) == "last archive" && text(v.read("packed.txt")) == "textura nova, textura nova, textura nova!");
        assert(!v.read("liar.txt") && !v.read("odd.txt") && !v.read("nothing.txt") && !v.read("../both.txt"));
        assert(text(v.read("progs/A.mdl")) == "loose" || text(v.read("progs/a.mdl")) == "loose");  // archives only add...
        assert(text(v.read("progs/a.mdl", true)) == "new" && text(v.read("alone.txt", true)) == "d");  // ...unless new art is asked for
    }
    for (size_t n = 0; n < whole.size(); n++) {  // cut anywhere, or with any byte broken: no crash, never a wrong length
        write("qw/c.pk3", {whole.begin(), whole.begin() + static_cast<std::ptrdiff_t>(n)});
        assert(!Vfs(base.string(), "qw").read("cut.txt"));
        std::vector<uint8_t> bad = whole;
        bad[n] ^= 0xff;
        write("qw/c.pk3", bad);
        const auto d = Vfs(base.string(), "qw").read("cut.txt");
        assert(!d || d->size() == 3);
    }

    // Pictures: the map's own folder first, '*' written as '#', skies left alone, what glows worked in.
    write("qw/textures/wall.tga", tga(4, 2, {1, 1, 1, 255}));
    write("qw/textures/dm9/wall.tga", tga(4, 2, {100, 50, 0, 9}));
    write("qw/textures/dm9/wall_luma.tga", tga(2, 1, {0, 100, 40, 255}));
    write("qw/textures/#lava1.tga", tga(1, 1, {250, 0, 0, 255}));
    write("qw/textures/sky1.tga", tga(1, 1, {0, 0, 250, 255}));
    write("qw/textures/bmodels/box.tga", tga(1, 1, {7, 7, 7, 255}));
    write("qw/textures/broken.tga", {1, 2, 3});
    const Vfs v(base.string(), "qw");
    auto named = [](const char* n, uint32_t item = 0) { WorldTexture t; t.name = n; t.width = t.height = 16; t.item = item; return t; };
    std::vector<WorldTexture> t = {named("wall"), named("*lava1"), named("sky1"), named("broken"), named("box", 1), named("wall", 1)};
    auto map = t;
    assert(replaceTextures(v, "maps/dm9.bsp", map, true, false) == 2);
    assert(map[0].picture.w == 4 && map[0].picture.h == 2 && map[0].picture.rgba.size() == 32 && map[0].width == 16);
    assert(map[0].picture.rgba[0] == 100 && map[0].picture.rgba[1] == 150 && map[0].picture.rgba[2] == 40 && map[0].picture.rgba[3] == 255 * 140 / 290);
    assert(map[1].picture.rgba == (std::vector<uint8_t>{250, 0, 0, 0}) && map[2].picture.rgba.empty() && map[4].picture.rgba.empty());
    {  // gl_playermip: averages, never larger than it was
        const Picture four{4, 2, std::vector<uint8_t>{0, 0, 0, 0, 100, 0, 0, 0, 8, 8, 8, 8, 8, 8, 8, 8, 100, 0, 0, 0, 200, 0, 0, 0, 8, 8, 8, 8, 8, 8, 8, 8}};
        const Picture two = shrink(four, 2);
        assert(two.w == 2 && two.h == 1 && two.rgba == (std::vector<uint8_t>{100, 0, 0, 0, 8, 8, 8, 8}) && shrink(four, 9).w == 4 && shrink(four, 1).rgba.size() == 4);
    }
    auto dull = t;  // gl_lumatextures 0: the picture alone
    assert(replaceTextures(v, "maps/dm9.bsp", dull, true, false, "", false) == 2 && dull[0].picture.rgba[0] == 100 && dull[0].picture.rgba[1] == 50 && dull[0].picture.rgba[3] == 0);
    {  // a texture without a name goes by its place in the BSP
        fs::copy_file(base / "qw/textures/dm9/wall.tga", base / "qw/textures/dm9/unnamed_1.tga");
        std::vector<WorldTexture> n = {named("none"), named("")};
        assert(replaceTextures(v, "maps/dm9.bsp", n, true, false) == 1 && !n[1].picture.rgba.empty());
    }
    {   // the player's sets, side by side: chosen by name, before the rest, also over Quake's own art
        write("qw/textures/packs/dm9/neon/wall.tga", tga(1, 1, {9, 8, 7, 255}));
        write("qw/textures/packs/all/plain city/wall.tga", tga(1, 1, {5, 5, 5, 255}));
        write("qw/textures/packs/dm9/empty/readme.txt", {1});
        const auto packs = texturePacks(v);
        assert(packs.size() == 2 && packs[0].map == "all" && packs[0].name == "plain city" && packs[1].pictures.size() == 1);
        assert(packFolder(packs, "dm9", "neon", "") == "textures/packs/dm9/neon" && packFolder(packs, "dm9", "", "plain city") == "textures/packs/all/plain city");
        assert(packFolder(packs, "dm9", "off", "plain city").empty() && packFolder(packs, "dm8", "neon", "").empty() && packFolder(packs, "dm9", "", "").empty());
        std::vector<WorldTexture> n = {named("wall"), named("*lava1")};
        assert(replaceTextures(v, "maps/dm9.bsp", n, 0, 0, "textures/packs/dm9/neon") == 1 && n[0].picture.rgba[0] == 9 && n[1].picture.rgba.empty());
        assert(replaceTextures(v, "maps/dm9.bsp", n, 1, 0, "textures/packs/dm9/neon") == 2 && n[0].picture.rgba[0] == 9);
    }
    assert(replaceTextures(v, "maps/dm9.bsp", t, false, true) == 2);
    assert(t[0].picture.rgba.empty() && t[4].picture.rgba[0] == 7 && t[5].picture.rgba[0] == 1);  // a box does not use the map's folder
    assert(loadPicture(v, {"textures/none", "textures/dm9/wall"}, false)->rgba[3] == 0 && !loadPicture(v, {"textures/none"}));
    pictureLimit = 2;  // gl_max_size: 4x2 becomes 2x1
    const auto small = loadPicture(v, {"textures/dm9/wall"});
    pictureLimit = 8192;
    assert(small && small->w == 2 && small->h == 1 && small->rgba.size() == 8 && small->rgba[0] == 100);
    assert(textureLimit(2048, 16ull << 30) == 2048 && textureLimit(2048, 4ull << 30) == 1024 && textureLimit(256, 2ull << 30) == 256 && textureLimit(0, 1) == 16);
    assert(skinNames("progs/g_rock.mdl", 2) == (std::vector<std::string>{"textures/models/g_rock_2", "textures/g_rock_2"}));
    fs::remove_all(base);

    // Textures that take turns, and the other set of a pressed button.
    const std::vector<WorldTexture> names = {named("+0scr"), named("+1SCR"), named("+ascr"), named("wall"), named("+0scr", 1), named("+zscr"), named("+")};
    const std::vector<TextureAnim> a = textureAnims(names);
    assert(a[0].own == (std::vector<int32_t>{0, 1}) && a[0].other == std::vector<int32_t>{2} && a[2].other == a[0].own && a[4].own == std::vector<int32_t>{4});
    assert(animatedTexture(a[1], 1, false, 0.1) == 0 && animatedTexture(a[1], 1, false, 0.3) == 1 && animatedTexture(a[1], 1, false, 0.5) == 0);
    assert(animatedTexture(a[0], 0, true, 0.3) == 2 && animatedTexture(a[4], 4, true, 9) == 4 && animatedTexture(a[3], 3, true, 1) == 3 && a[5].own.empty() && a[6].own.empty());

    // MD3: one triangle in two frames.
    std::vector<uint8_t> m = {'I', 'D', 'P', '3'};
    le(m, 15, 4); m.resize(72); for (uint32_t x : {8u, 2u, 0u, 1u, 0u, 0u, 0u, 108u, 0u}) le(m, x, 4);
    m.insert(m.end(), {'I', 'D', 'P', '3'}); m.resize(108 + 72);
    for (uint32_t x : {2u, 1u, 3u, 1u, 108u, 120u, 188u, 212u, 260u}) le(m, x, 4);
    for (uint32_t x : {2u, 1u, 0u}) le(m, x, 4);
    const std::string skin = "progs/v_new.tga";
    m.insert(m.end(), skin.begin(), skin.end()); m.resize(108 + 188);
    for (float f : {0.f, 0.f, 0.25f, 0.5f, 1.f, 1.f}) { uint32_t u; std::memcpy(&u, &f, 4); le(m, u, 4); }
    for (int f = 0; f < 2; f++) for (int i = 0; i < 3; i++) { for (int k = 0; k < 3; k++) le(m, static_cast<uint16_t>(-64 * (100 * f + 10 * i + k)), 2); le(m, 0, 2); }
    std::string file;
    const auto md3 = loadMd3(m, file);
    assert(md3 && file == skin && md3->flags == 8 && md3->vertsPerPose == 3 && md3->poses.size() == 6 && md3->frameFirstPose.size() == 2);
    assert(md3->poses[0].pos[1] == -21 && md3->poses[0].st[0] == 1 && md3->poses[1].st[1] == 0.5f && md3->poses[5].pos[2] == -102 && mdlPose(*md3, 1, 7) == 1);
    for (size_t n = 0; n < m.size(); n++) assert(!loadMd3({m.begin(), m.begin() + static_cast<std::ptrdiff_t>(n)}, file));
    for (size_t n = 0; n < m.size(); n++) for (uint8_t x : {0x01, 0x80, 0xff}) { auto bad = m; bad[n] ^= x; loadMd3(bad, file); }

    // The switches: with the preset in an older file, kept when saved, off with ezQuake's gl_no24bit.
    Settings cleared;
    cleared.binds["w"] = "";
    const Settings kept = Settings::parse(cleared.serialize());
    assert(kept.binds.contains("w") && kept.binds.at("w").empty());  // a cleared key stays cleared
    {  // the keys of a broadcast: their own list, the first choices until moved, and what serves both worlds
        Settings k = Settings::parse("bind 1 impulse 5\nbind f5 screenshot\nbind g tp_msgpoint\n");
        assert(k.castLine("1") == "viewer_cam 1" && k.castLine("f5") == "screenshot" && k.castLine("g").empty() && k.binds.at("1") == "impulse 5");
        k.bindCast("viewer_broadcast", "f3");
        k.bindCast("autotrack", "");
        k = Settings::parse(k.serialize());
        assert(k.castLine("f3") == "viewer_broadcast" && k.castLine("h").empty() && k.castKeys("viewer_broadcast") == "f3");
        assert(k.castLine("a").empty() && k.castKeys("autotrack").empty() && k.binds.size() == 3);
    }
    {  // the empty "New" look became the remastered
        const Settings n = Settings::parse("r_newart_world 2\nr_newart_items 3\nmodel_art armor new\nweapon_skin rl new\n");
        const Settings cam = Settings::parse("r_newart_weapons 4\nmodel_art armor camquake\nmodel_art v_axe faithful\nweapon_skin rl faithful\nr_newart_items 6\n"), kept = Settings::parse(cam.serialize());
        assert(kept.newWeapons == 4 && kept.modelArt.at("armor") == 4 && kept.modelArt.at("v_axe") == 5 && kept.weaponSkins.at("rl") == "faithful" && kept.newItems == 1);
        const Settings faithful = Settings::parse("r_newart_items 5\nr_newart_world 5\nr_newart_players 5\n");  // the map and the players have no such set
        assert(faithful.newItems == 5 && faithful.newWorld == 1 && faithful.newPlayers == 1 && Settings::parse(faithful.serialize()).newItems == 5);
        const Settings calm = Settings::parse("r_newart_world 6\n");  // the map alone has it; what it lacks is the remaster's
        assert(calm.newWorld == 6 && Settings::parse(calm.serialize()).newWorld == 6 && artFolders(6).front() == "competitive/" && artFolders(6).back().empty());
        assert(artFolders(4) == (std::vector<std::string>{"camquake/", "nquake/"}) && artFolders(3).size() == 1 && artFolders(5) == std::vector<std::string>{"faithful/"});
        assert(n.newWorld == 1 && n.newItems == 3 && n.modelArt.at("armor") == 1 && n.weaponSkins.at("rl") == "remastered");
    }
    const Settings d, old = Settings::parse("gfx_preset classico\nr_newart_items 1\n"), again = Settings::parse(old.serialize());
    assert(d.newWorld && d.newWeapons && d.newItems && d.newPlayers && Settings::parse("gfx_preset qwnext\nfov 100\n").newWorld);
    assert(!old.newWorld && !old.newWeapons && old.newItems && !old.newPlayers && !again.newWorld && again.newItems && !again.newPlayers);
    assert(importEzCfg("tp_took      powerups Weapons mh \n", {}).commands == std::vector<std::string>{"set tp_took \"powerups weapons mh\""});
    assert(importEzCfg("gl_no24bit 1", {}).commands == std::vector<std::string>{"r_newart 0"});
}

static void testPlayerPresent() {  // whom a spectator may follow
    SvcParser p{SvcEvents{}};
    p.players[1].userinfo = "\\name\\a\\team\\red";
    p.players[2].userinfo = "\\*spectator\\1\\name\\b";
    assert(!playerPresent(p, -1) && !playerPresent(p, 0) && playerPresent(p, 1) && !playerPresent(p, 2) && !playerPresent(p, kMaxClients));
}

// The original charset out of a WAD2, and the names a player can pick.
static void testScript() {
    using namespace qw;
    const std::map<std::string, std::string> vars = {{"qt", "\""}, {"mapname", "dm3"}, {"weapon", "rl"}, {"weaponnum", "7"}, {"x", "2"}, {"_prevw", "8"}, {"empty", ""}};
    const Lookup value = [&](const std::string& n) { const auto it = vars.find(n); return it == vars.end() ? std::nullopt : std::optional(it->second); };
    assert(expandNames("say $qtno $mapname$qt $WeaponNum. $nada $", value) == "say \"no dm3\" 7. $nada $");  // the longest name; the rest stays
    assert(expandNames("alias a \"say $x\"; say $x", value) == "alias a \"say $x\"; say 2");
    assert(expandNames("$empty|$[$x$]", value) == "|$[2$]");
    const auto cond = [](const std::string& l) { return ifCommand(Console::split(l)); };
    assert(cond("if 7 == 7.0 then say a b else say c") == "say a b" && cond("if 7 = 8 then say a else if 8 > 7 then x else y") == "if 8 > 7 then x else y");
    assert(cond("if rl isin sg/rl echo sim") == "echo sim" && cond("if 1 > 2 echo sim") == "" && !cond("if a ?? b echo") && !cond("if a = b"));
    assert(cond("if ('dm3' =~ 'e1m2|dm[23]') then echo a else echo b") == "echo a" && cond("if (1 = 2 or 'a b' = 'a b') then x y else z") == "x y");
    assert(cond("if (1 = 1 and 2 = 3) then x else z") == "z" && !cond("if (1 = 1 then x") && !cond("if () x"));
    assert(scriptDefaults().at("cl_safeswitch") == "0" && scriptDefaults().at("rate") == "25000");
    assert(validPlace("fps", "@clock", value) && !validPlace("fps", "@fps", value) && !validPlace("fps", "bogus", value));
    assert(!validPlace("gameclock", "@fps", value));  // fps already hangs from gameclock
    assert(validRate("500") && validRate("300000") && !validRate("499") && !validRate("300001") && !validRate("500x"));
    assert(demoMultiplier("150") == 1.5 && demoMultiplier("10") == 0.1 && !demoMultiplier("1601") && !demoMultiplier("nan"));
    assert(calculate({"strlen", "a b"}) == "3" && calculate({"int", "-2.9"}) == "-2");
    assert(calculate({"substr", "mapname", "1", "2"}, value) == "m3" && calculate({"substr", "abc", "0"}) == "a");
    assert(!calculate({"substr", "abc", "-1"}) && !calculate({"substr", "abc", "0", "1e99"}) && !calculate({"int", "nan"}));
    assert(matchingNames("^map", vars) == std::vector<std::string>{"mapname"});
    assert(!matchingNames("[", vars) && !matchingNames("(a+)+$", vars) && !matchingNames(std::string(129, 'x'), vars));
    assert(easyRecordName("20260101", "dm3", {"one", "two"}) == "20260101_dm3_one_two");
    assert(recordName(easyRecordName("../", "C:\\bad", std::vector<std::string>(32, std::string(100, '/')))));
    assert(!recordName("../x") && !recordName("C:x") && !recordName("NUL") && !recordName(std::string(129, 'x')));
    assert(calculate({"6", "/", "4"}) == "1.5" && calculate({"7", "div", "2"}) == "3" && calculate({"0.022"}) == "0.022" && !calculate({"1", "/", "0"}) && !calculate({"a"}));
    assert(funChars("$[ok$] $x8d$R ^a $$", false) == "\x10ok\x11 \x8d\x87 \xe1 $" && funChars("^a $", true) == "^a $");
    assert(spliced("b", "a", 0, true) == "ab" && spliced("b", "a", 1, true) == "ba" && !spliced("ab", "a", 2, true) && spliced("ab", "a", 0, true) == "aab");
    assert(spliced("xaya", "a", 0, false) == "xya" && spliced("xa", "a", 1, false) == "xa" && !spliced("x", "a", 0, false));
    const std::vector<TextRun> runs = colorRuns("a&cf13rl&r b&c0f0", "n");
    assert((runs == std::vector<TextRun>{{"n", "a"}, {"#ff1133", "rl"}, {"n", " b"}}) && colorRuns("", "n").size() == 1 && colorRuns("&cfg0", "n")[0].text == "&cfg0");
    assert(plainText("{&cf13rl&cfff} no {ra} &r&cx") == "rl no ra &cx");
    assert(linkCommand("qw://quake.se:28501") == "join quake.se:28501" && linkCommand("QW://1.2.3.4:27500/observe") == "observe 1.2.3.4:27500");
    assert(linkCommand("qw://3@qtv.se:28000/qtvplay") == "qtvplay 3@qtv.se:28000" && linkCommand("qw://a.b/spectate/") == "observe a.b" && linkCommand("qw://a.b:1/join/") == "join a.b:1");
    for (const char* bad : {"qw://", "http://a.b", "qw://a.b;quit", "qw://a b", "qw://a.b/exec", "qw://-x", "qw://a.b/qtv/x;quit", "qw://a\"b", "qw://a.b/qtv/x y"}) assert(linkCommand(bad).empty());
    assert(aliasArguments("say %1 e %2 %l %*", {"x", "a", "b"}) == "say a e b %l a b");
    assert(plainName("&cf00ti&cfffba&r") == "tiba" && plainName("{ra} b&w &cx") == "{ra} b&w &cx" && plainName("&cf00") == "unnamed" && plainName("").empty());
    assert(plainName("\xa6\xe3\xe6\xb0\xb0\xf4ib") == "\xf4ib");  // the codes in bronze letters
    assert(infoStr("\\name\\&c0f0rl&r\\team\\&cf00", "name") == "rl" && infoStr("\\name\\x\\team\\&cf00", "team") == "&cf00");
    {  // a main loop that stops is written down, with what it was at; one that runs is not
        const auto note = std::filesystem::temp_directory_path() / "qwnext-freeze-test.txt";
        std::filesystem::remove(note);
        {
            FreezeWatch watch(note, 5);
            for (int i = 0; i < 20; i++) watch.beat(), std::this_thread::sleep_for(std::chrono::milliseconds(5));
            const Doing doing("the test");
            std::this_thread::sleep_for(std::chrono::milliseconds(400));
            watch.beat();
            std::this_thread::sleep_for(std::chrono::milliseconds(100));
        }
        std::ifstream f(note);
        const std::string said{std::istreambuf_iterator<char>(f), {}};
        assert(said.find("stopped while: the test") != std::string::npos && said.find("it went on after") != std::string::npos);
        f.close();
        std::filesystem::remove(note);
    }
    {  // an alias that doubles its own words stays short
        std::string line = "a x";
        for (int i = 0; i < 40; i++) line = aliasArguments("a %0 %0", Console::split(line)), assert(line.size() < 20000);
    }
    assert(!ifCommand(Console::split("if " + std::string(200, 'a') + "! =~ (a+)+$ then echo x")).value_or("").size());  // at once, not in years
    assert(ifCommand(Console::split("if dm3 =~ ^(dm2|dm3)$ then echo x")) == "echo x");
    assert(!utf8Path("configura\xE7\xE3o.cfg").empty());  // Latin-1: Windows used to throw

    const auto full = [](const char*) { return 1.0; };
    assert(screenTint(0, 0, false, 0, full)[3] == 0 && screenTint(4194304, 0, false, 0, full)[2] == 1);
    const auto pain = screenTint(4194304, 150, false, 0, full);
    assert(pain[3] > 0.6f && pain[3] < 0.7f && pain[0] > pain[2] && pain[1] == 0);
    std::array<int, 32> st{};
    st[15] = 4096 | 1 | 32 | 64;  // axe, shotgun, rocket launcher, lightning gun
    st[6] = 10, st[8] = 5;        // shells, rockets, no cells
    st[10] = 32;
    WeaponOrder order{2, 1};
    assert(readWeapons({"weapon", "8", "7", "2"}, st, order) && bestWeapon(order, st, order[0]) == 7 && heldWeapon(st) == 7);
    assert(bestWeapon({8, 6}, st, 8) == 8);  // none of them: the first is asked for
    assert(readWeapons({"weapon", "10"}, st, order) && order[0] == 1);   // after 7 comes 8 (no cells), then the axe
    assert(readWeapons({"weapon", "12"}, st, order) && order[0] == 7 && !readWeapons({"weapon", "x"}, st, order) && !readWeapons({"weapon"}, st, order));

    Settings s = Settings::parse("set nick \"ti ba\"\nalias +rl \"weapon 7 6;+attack\"\nsetinfo w_switch \"8\"\nset a;b \"1\"\nset fake \": \"\n");
    assert(s.vars == (std::map<std::string, std::string>{{"fake", ": "}, {"nick", "ti ba"}}) && s.aliases.at("+rl") == "weapon 7 6;+attack" && s.info.at("w_switch") == "8");
    const Settings again = Settings::parse(s.serialize());
    assert(again.vars == s.vars && again.aliases == s.aliases && again.info == s.info && s.cvars().contains("fov") && !s.cvars().contains("bind"));
    const CfgImport im = importEzCfg("bind mouse2 \"+rl\"\nalias \"+rl\" \"weapon 7 6 5 3 2 4 1;+attack\"\ncl_weaponpreselect \"4\"\nset nick \"tib\"\nw_switch 8\nbind f9 zzz\n", {});
    assert(im.commands == (std::vector<std::string>{"bind mouse2 \"+rl\"", "alias +rl \"weapon 7 6 5 3 2 4 1;+attack\"", "set cl_weaponpreselect \"4\"", "set nick \"tib\"", "setinfo w_switch \"8\"", "bind f9 \"zzz\""}) && im.binds == 1 && im.aliases == 1);
}

static void testSbar() {
    SbarState s{87, 120, 12, 1 | 32 | 1024 | 16384, 32, {25, 0, 12, 0}, {}, true};
    s.since.fill(9);
    s.since[0] = 0.25;
    const auto at = [&](const char* pic) { const auto b = classicBar(s); for (const SbarPiece& p : b) if (p.pic == pic) return p.x; return -1; };
    assert(at("inva3_shotgun") == 0 && at("inv2_srlaunch") == 120 && at("inv2_shotgun") == -1);  // just taken, held, neither
    assert(at("digit_5") == 22 && at("sb_armor2") == 0 && at("face_p1") == 112 && at("sb_rocket") == 224 && at("num_8") == 160 && at("anum_1") == -1);
    s.items |= 1048576; s.health = 7; s.pain = false;  // pent: 666 in red
    assert(at("anum_6") == 24 && at("face_invul2") == 112 && at("anum_7") == 184 && at("sb_invuln") == 240);
}

static void testLastSettings() {
    assert(funKey('g') == "$G" && funKey('7') == "$7" && funKey('[') == "$[" && funKey('z').empty() && funKey(0).empty());
    assert(funChars(funKey('g') + funKey('5'), true) == "\x86\x17");
    assert(withMark("go", 'c') == "go #c" && withMark("go #a", 'u') == "go #au" && withMark("#1 here", 'u') == "#1 here #u");
    DemoMoments d;
    d.taken = {{5, "a", 11}, {6, "b", 11}, {70, "a", 11}, {80, "a", 12}};
    d.deaths = {{10, {"a", "b", "rl"}}, {20, {"b", "a", "rl"}}, {30, {"a", "b", "rl"}}, {60, {"", "a", "lava", true}}, {90, {"a", "b", "sg"}}};
    d.moments = {{15, 'q', "a", 1}, {16, 'q', "b", 0}, {80, 'p', "a", 0}};
    const PlayerTally t = tallyOf(d, "a", 75);
    assert(t.quads == 1 && !t.pents && t.took[11] == 2 && !t.took[12] && t.deaths == 2 && t.frags == 2 && !t.lifeFrags && t.life == 15 && t.usualLife == 30 && t.usualFrags == 1);
    assert(tallyOf(d, "a", 95).lifeFrags == 1 && tallyOf(d, "nobody", 95).deaths == 0);
}

static void testMapControl() {
    MapControl c;
    assert(heldShare(c.held()) == -1);
    c.update("a", {{0, {0, 0, 0}}, {1, {3072, 0, 0}}}, 1);
    assert(heldShare(c.held()) == 50 && heldShare(c.around({0, 0, 0})) == 100 && heldShare(c.around({3072, 0, 0})) == 0 && heldShare(c.around({0, 3000, 0})) == -1);
    c.update("a", {{1, {0, 0, 0}}}, 2);  // passed there last
    assert(heldShare(c.around({0, 0, 0})) == 0 && heldShare(c.held()) == 0);
    c.update("a", {{0, {0, 0, 0}}, {1, {100, 0, 0}}}, 3);  // both: each the nearer pieces
    assert(c.around({0, 0, 0})[0] > 0 && c.around({0, 0, 0})[1] > 0);
    c.update("a", {}, 12.5);
    assert(c.held()[0] + c.held()[1] > 0);
    c.update("a", {}, 14);  // nobody for ten seconds
    assert(heldShare(c.held()) == -1);
    c.update("a", {{0, {NAN, 0, 0}}, {0, {1e30f, 0, 0}}}, 15);
    assert(heldShare(c.held()) == -1);
    c.update("a", {{0, {0, 0, 0}}}, 16);
    c.update("a", {}, 5);  // back in the demo
    assert(heldShare(c.held()) == -1);
    c.update("a", {{0, {0, 0, 0}}}, 6);
    c.update("b", {}, 6.05);  // another map
    assert(heldShare(c.held()) == -1);
}

static void testEzHud() {
    std::map<std::string, std::string> v{  // a player's own layout: a strip at the bottom, bars in it, numbers on the bars
        {"hud_group1_show", "1"}, {"hud_group1_align_x", "center"}, {"hud_group1_align_y", "bottom"}, {"hud_group1_pos_y", "-2"}, {"hud_group1_width", "320"}, {"hud_group1_height", "30"},
        {"hud_group2_show", "1"}, {"hud_group2_place", "group1"}, {"hud_group2_align_x", "left"}, {"hud_group2_align_y", "center"}, {"hud_group2_pos_x", "4"}, {"hud_group2_width", "96"}, {"hud_group2_height", "24"}, {"hud_group2_frame", "0"},
        {"hud_bar_armor_show", "1"}, {"hud_bar_armor_place", "group2"}, {"hud_bar_armor_align_x", "left"}, {"hud_bar_armor_width", "96"}, {"hud_bar_armor_height", "24"}, {"hud_bar_armor_direction", "1"},
        {"hud_armor_place", "bar_armor"}, {"hud_armor_align_x", "right"}, {"hud_armor_align_y", "top"}, {"hud_armor_pos_x", "0"}, {"hud_armor_show", "1"},
        {"hud_score_bar_show", "1"}, {"hud_score_bar_align_x", "right"}, {"hud_score_bar_format_small", "$[%D$]"}, {"hud_score_bar_frame", "0"}};
    const Lookup cvar = [&](const std::string& n) -> std::optional<std::string> {
        if (const auto it = v.find(n); it != v.end()) return it->second;
        const auto it = scriptDefaults().find(n);
        return it == scriptDefaults().end() ? std::nullopt : std::optional(it->second);
    };
    {  // over a player: name of 3 letters, mega health, 50 of yellow armour, an RL and an LG
        NameTag t{100, 100, "abc", 150, 50, 16384 | 32 | 64, true, false};
        const auto q = nameTags({t}, 5, cvar);
        const auto filled = [&](float w, float y) { return std::any_of(q.begin(), q.end(), [&](const HudQuad& b) { return b.pic.empty() && b.x == 84 && b.w == w && b.y == y; }); };
        assert(q[0].pic == "#" && q[0].x == 88 && q[0].y == 92 && filled(32, 84) && filled(16, 84) && filled(16, 79) && q.back().pic == "inv_srlaunch" && q.back().x == 58);
        t.known = false;
        assert(nameTags({t}, 5, cvar).size() == 3);
        t.mate = true;
        assert(nameTags({t}, 5, cvar).size() == 6 + 6);  // "50/150" over "abc rlg", whose space is not drawn
    }
    {  // the number of a hit: up and to alternate sides, gone after 1.5 s
        float a[2], b[2];
        assert(damageLeap(0.3f, 0, 1, a) == 1 && damageLeap(0.3f, 1, 1, b) == 1 && a[0] == 75 && b[0] == -75 && a[1] == 42);
        assert(damageLeap(1.5f, 0, 1, a) == 0 && damageLeap(1.2f, 0, 1, a) < 0.5f);
        const auto q = damageTags({{100, 100, "&c7f798", 0.5f}}, 2);
        assert(q.size() == 2 && q[0].x == 84 && q[1].x == 100 && q[0].y == 84 && q[0].rgba[0] == 119 && q[0].rgba[3] == 128);
    }
    EzHud hud;
    hud.configure(cvar);
    EzHudState s;
    s.width = 768; s.height = 432; s.player = true; s.health = 100; s.armor = 150; s.items = 32768 | 32;
    s.players = {{"a", 12, false}, {"me", 7, true}};
    hud.build(s);
    const auto is = [&](const char* n, int x, int y, int w, int h) { const HudBox* b = hud.box(n); return b && b->x == x && b->y == y && b->w == w && b->h == h; };
    assert(is("group1", 224, 400, 320, 30) && is("group2", 228, 403, 96, 24) && is("bar_armor", 228, 403, 96, 24) && is("armor", 252, 403, 72, 24));
    const auto pic = [&](const char* n) { return std::find_if(hud.quads.begin(), hud.quads.end(), [&](const HudQuad& q) { return q.pic == n && q.y == 403; }); };
    assert(pic("num_1") != hud.quads.end() && pic("num_1")->x == 252 && pic("num_0")->x == 300 && pic("anum_1") == hud.quads.end());
    assert(std::any_of(hud.quads.begin(), hud.quads.end(), [](const HudQuad& q) { return q.pic.empty() && q.x == 252 && q.w == 72 && q.rgba[3] == 128; }));  // 150 of 200, from the right
    assert(is("score_bar", 768 - 4 * 8, 0, 32, 8));  // [-5]
    {  // frags and teamfrags: down instead of across, the name before the number, a big number, what a player holds
        auto was = v;
        EzHudState t = s;
        t.teamplay = t.watching = true;
        t.players = {{"ana", 12, false, 0, 0, "red", 32, 100, 0}, {"bob", 9, false, 0, 0, "blue", 0, 50, 0}, {"me", 3, true, 0, 0, "red", 0, 100, 0}};
        t.teams = {{"red", 15, true, 0, 0, "red", 0, 0, 0, 1}, {"blue", 9, false}};
        v["hud_frags_show"] = "1"; v["hud_frags_place"] = "screen"; v["hud_frags_align_x"] = "left"; v["hud_frags_align_y"] = "top"; v["hud_frags_extra_spec_info"] = "0";
        hud.configure(cvar); hud.build(t);
        assert(is("frags", 0, 0, 3 * 33 + 1, 10));
        v["hud_frags_vertical"] = "1"; v["hud_frags_rows"] = "2"; v["hud_frags_cols"] = "1"; v["hud_frags_shownames"] = "1"; v["hud_frags_fliptext"] = "1"; v["hud_frags_bignum"] = "0.5";
        hud.configure(cvar); hud.build(t);
        assert(is("frags", 0, 0, 5 * 8 + 1 + 32 + 1 + 1 + 1, 2 * 9 + 1));
        const auto seen = [&](const char* n, float x, float y) { return std::any_of(hud.quads.begin(), hud.quads.end(), [&](const HudQuad& q) { return q.pic == n && q.x == x && q.y == y; }); };
        assert(seen("num_1", 46, 1) && seen("num_3", 52, 10) && !seen("num_9", 52, 10));  // the second place goes to us, who are third
        v["hud_frags_extra_spec_info"] = "RL";
        hud.configure(cvar); hud.build(t);
        assert(seen("inv_rlaunch", 75, -3));
        t.watching = false;
        hud.build(t);
        assert(!seen("inv_rlaunch", 75, -3));  // never while playing
        v = was;
        hud.configure(cvar); hud.build(s);
    }
    {  // the editor: what is dragged moves, what hung on it stays, and it ends tied to the side of the screen it is near
        const auto was = v;
        HudEdit edit;
        const auto lay = [&](const HudEdit::Changes& list) { for (const auto& [n, x] : list) v[n] = x; hud.configure(cvar); hud.build(s, true); };
        const auto boxOf = [&](const char* e) { const HudBox* b = hud.box(e); assert(b); return *b; };
        lay({{"hud_health_place", "screen"}, {"hud_health_align_x", "left"}, {"hud_health_align_y", "top"}, {"hud_health_pos_x", "100"}, {"hud_health_pos_y", "100"}, {"hud_health_show", "1"},
             {"hud_ammo_place", "health"}, {"hud_ammo_align_x", "after"}, {"hud_ammo_align_y", "center"}, {"hud_ammo_show", "1"}});
        const HudBox ammo = boxOf("ammo"), health = boxOf("health");
        edit.press(hud, static_cast<float>(health.x + 20), static_cast<float>(health.y + 5), false, 2);
        assert(edit.selected == std::vector<std::string>{"health"} && edit.act == HudEdit::Act::Move);
        lay(edit.drag(hud, static_cast<float>(health.x + 57), static_cast<float>(health.y + 46), s.width, s.height, true));
        assert(boxOf("health").x == health.x + 37 && boxOf("health").y == health.y + 41 && boxOf("ammo").x == ammo.x && boxOf("ammo").y == ammo.y);
        const HudBox there = boxOf("health");
        lay(edit.release(hud, s.width, s.height));
        assert(boxOf("health").x == there.x && boxOf("health").y == there.y && hud.value("health", "place") == "screen");
        lay(edit.put(hud, 2, 2, s.width, s.height));
        assert(boxOf("health").x + boxOf("health").w == s.width - 8 && boxOf("health").y + boxOf("health").h == s.height - 8 && boxOf("ammo").x == ammo.x);
        lay(edit.show(hud, "health", false, s.width, s.height));  // hiding it leaves the ammunition on screen
        assert(!HudEdit::shown(hud, "health") && boxOf("ammo").x == ammo.x && boxOf("ammo").y == ammo.y);
        lay(edit.show(hud, "weapons", true, s.width, s.height));
        edit.selected = {"weapons"};
        const HudBox guns = edit.box(hud);
        assert(guns.w > boxOf("gun2").w);
        lay(edit.nudge(hud, 3, -4));
        assert(edit.box(hud).x == guns.x + 3 && edit.box(hud).y == guns.y - 4 && edit.box(hud).w == guns.w);  // all of them, once each
        lay(edit.resize(hud, 2));
        assert(hud.value("gun2", "scale") == hud.value("gun8", "scale") && edit.box(hud).w > guns.w);
        assert(edit.value(hud, "look") == "1" && edit.cycle(hud, "look", -1).front().second == "4" && edit.value(hud, "size").ends_with("%"));
        for (const HudPiece& p : hudPieces()) for (const std::string& e : p.elements) assert(!hud.value(e, "show").empty());
        size_t known = 0;
        for (const HudPiece& p : hudPieces()) known += p.elements.size();
        assert(known == hud.names().size());  // every element is part of one piece
        v = was;
        hud.configure(cvar); hud.build(s);
    }
    v["hud_group1_place"] = "armor"; v["hud_armor_place"] = "group1";  // a circle: neither, and no end of it either
    hud.configure(cvar); hud.build(s);
    assert(!hud.box("group1") && !hud.box("armor"));

    HudPickups clock;
    constexpr int quad = 4194304;
    assert(clock.update(2, quad, 1, 10)[0] == -1);
    clock.update(2, 0, 1, 11);
    assert(clock.update(2, quad, 1, 12)[0] == 0);
    assert(clock.update(2, 0, 1, 15.5)[0] == 3);
    assert(clock.update(3, quad, 1, 16)[0] == -1);
    clock.update(3, 0, 1, 17);
    clock.update(3, quad, 1, 18);
    assert(clock.update(3, quad, 1, 14)[0] == -1);
    assert(clock.update(3, quad, 2, 15)[0] == -1);

    {  // what a demo says of its items: a quad for 60 s, a mega that waits for its owner, a rocket launcher's backpack
        SvcParser p{SvcEvents{}};
        p.models = {"", "progs/quaddama.mdl", "maps/b_bh100.bsp"};
        p.baselines[70].modelindex = 1;
        p.baselines[71].modelindex = 2;
        ItemClock c;
        assert(c.read("//ktx took 70 60 3\n", p, 100) && c.takenCount == 1 && c.taken.back().player == 2 && std::string(kItemKinds[c.taken.back().kind].key) == "quad");
        assert(c.due(100, 5).empty() && c.due(156, 5).size() == 1 && c.due(160.5, 5).size() == 1 && c.due(161.5, 5).empty());
        assert(c.read("//ktx took 71 0 1\n", p, 101) && c.takenCount == 2 && c.due(101, 500).size() == 1 && c.read("//ktx timer 71 20\n", p, 130) && c.due(130, 500)[0].due == 150);
        assert(c.read("//ktx drop 200 32 4\n", p, 131) && c.due(131, 5)[0].pack && c.due(131, 5)[0].from == 3 && c.read("//ktx bp 200 5\n", p, 132));
        assert(c.taken.back().pack && c.taken.back().player == 4 && c.due(132, 5).empty() && !c.read("//ktx di 1 2 3", p, 1) && !c.read("//ktx took x", p, 1));
        assert(c.read("//ktx took 9999 20 1", p, 1) && c.read("//ktx took 70 60 99", p, 1) && c.takenCount == 3);
    }

    const char* extra[] = {"net", "speed", "itemsclock", "ownfrags", "tracker", "notify", "radar"};
    for (const char* n : extra) {
        const std::string key = std::string("hud_") + n + "_show";
        assert(scriptDefaults().contains(key));
        v[key] = "1";
    }
    v["hud_notify_cols"] = "3";
    v["hud_notify_rows"] = "2";
    hud.configure(cvar);
    hud.build(s, true);
    for (const char* n : extra) assert(hud.box(n));
    hud.build(s);
    for (const char* n : extra) assert(!hud.box(n));
    v["hud_keys_show"] = v["hud_static_text_show"] = "1";
    v["hud_static_text_text"] = "&cFF0SCORE$\\BOARD";
    hud.configure(cvar);
    hud.build(s);
    assert(!hud.box("keys") && !hud.box("static_text"));
    s.keys = 6; s.demo = true;
    hud.build(s);
    assert(hud.box("keys") && hud.box("static_text")->w == 40 && hud.box("static_text")->h == 16);
    v["hud_keys_show"] = v["hud_static_text_show"] = "0";
    hud.configure(cvar);
    s.keys = -1; s.demo = false;
    s.network = true; s.speed = 320; s.ownFrag = "a > b";
    s.tracker = {"a [rl] b", "b [lg] a"}; s.notify = {"old", "abcdef"};
    s.elapsed[0] = 5; s.radar = {{-10, 0, 0xff0000, true}, {10, 0, 0x0000ff, false}};
    hud.build(s);
    assert(hud.box("net") && hud.box("ownfrags") && is("speed", 304, 364, 160, 15));
    assert(is("tracker", 0, 48, 64, 16) && is("notify", 0, 0, 24, 16));
    assert(!hud.box("itemsclock") && !hud.box("radar"));
    s.spectator = true;
    hud.build(s);
    assert(hud.box("itemsclock") && is("radar", 0, 276, 230, 108));
    s.dueKnown = true;
    hud.build(s);
    assert(!hud.box("itemsclock"));
    s.due = {{"&c00fquad&r", "big", "", 7, false}};
    hud.build(s);
    assert(hud.box("itemsclock")->w == 48);  // "quad 7"
    HudEdit edit;
    edit.selected = {"radar"};
    assert(edit.resize(hud, 1.1).front().second == "33%" && edit.value(hud, "size") == "30% x 25%");
    s.spectator = false; s.demo = true; s.network = false;
    hud.build(s);
    assert(!hud.box("net") && hud.box("itemsclock") && hud.box("radar"));

    {
        std::map<std::string, std::string> was = v;
        v["hud_teamholdbar_show"] = v["hud_teamholdinfo_show"] = "1";
        hud.configure(cvar);
        hud.build(s);
        assert(!hud.box("teamholdbar")->w && !hud.box("teamholdinfo")->w);  // places what hangs on it, draws nothing
        EzHudState h = s;
        h.hold = {{"", 60}, {"QUAD", 100}, {"RA", -1}};
        hud.build(h);
        assert(hud.box("teamholdbar")->w == 200 && hud.box("teamholdbar")->h == 8 && hud.box("teamholdinfo")->h == 16);
        v = was;
        hud.configure(cvar);
    }
    {   // the elements that appear only at their moment
        std::map<std::string, std::string> was = v;
        for (const char* e : {"frametime", "centerprint", "weaponstats", "mapvote", "scoreclock"}) v[std::string("hud_") + e + "_show"] = "1";
        v["hud_frametime_place"] = "screen";
        hud.configure(cvar);
        EzHudState m = s;
        m.hidden = false; m.center.clear(); m.mapVote.clear();
        m.frameTime = 2.5; m.slowestFrame = 12;
        hud.build(m);
        assert(!hud.box("centerprint") && !hud.box("mapvote") && !hud.box("scoreclock") && hud.box("frametime") && hud.box("frametime")->w == 11 * 8);  // "12.0/2.5 ms"
        m.center = "one\ntwo"; m.mapVote = "dm3"; m.weapons[7] = {200, 90};
        hud.build(m);
        assert(hud.box("centerprint") && hud.box("mapvote") && hud.box("weaponstats"));
        m.hidden = true;
        hud.build(m);
        assert(hud.boxes.size() == 1 && hud.box("scoreclock"));
        v["hud_scoreclock_format"] = "%Q %";  // not a letter strftime knows
        hud.configure(cvar);
        hud.build(m);
        assert(hud.boxes.empty());
        v = was;
        hud.configure(cvar);
        assert(weaponStatsText("rl:#7 lg:%8 %% #9%", m.weapons) == "rl:0 lg:45.0 % %" && weaponStatsText("%8", {}) == "0.0");
        assert(votedMap("tiba suggests map dm6\n") == "dm6" && votedMap("x would rather play on e1m2") == "e1m2" && votedMap("x likes dm6").empty());
    }

    SvcParser p{SvcEvents{}};
    assert(p.readWeaponStats("//wps 3 lg 200 90\n") && p.weaponStats[3][7].hits == 90 && !p.readWeaponStats("//wps 32 lg 1 1") && !p.readWeaponStats("//wps 3 xx 1 1") && !p.readWeaponStats("//wps 3 lg 1"));
    assert(p.readQtvUser("//qul 4 7 \"ann b\"\n") && p.readQtvUser("//qul 1 9 \"bob\"") && p.readQtvUser("//qul 2 9 \"rob\"") && p.qtvUsers.size() == 2 && p.qtvUsers[7] == "ann b" && p.qtvUsers[9] == "rob");
    assert(p.readQtvUser("//qul 3 7") && !p.readQtvUser("//qul 3 7") && !p.readQtvUser("//qul 1 5") && !p.readQtvUser("//qul 9 5 \"x\"") && p.qtvUsers.size() == 1);
    assert(p.readTeamInfo("//tinfo 3 10 -20 30 95 120 32 \"ti b\" 1 2 3 4") && p.teamInfo[3].at[1] == -20 && p.teamInfo[3].nick == "ti b" && p.teamInfo[3].counts[3] == 4);
    assert(p.readSpectatorInfo("//spi 5 3") && p.following[5] == 3 && p.readSpectatorInfo("//spi 5 -1") && p.following[5] == -1 && !p.readSpectatorInfo("//spi 32 1") && !p.readSpectatorInfo("//spi 1"));
    assert(!p.readTeamInfo("//tinfo 32 1 1 1 1 1 1 \"x\"") && !p.readTeamInfo("//tinfo 1 1 1 1 1 1 1 \"x") && !p.readTeamInfo("//tinfo 1 2"));

    assert(p.readDamageDone("//ktx di 10 -20 30 7 98 1 0") && p.damageDone.back().damage == 98 && p.damageDone.back().at[1] == -20 && p.damageDone.back().splash && !p.damageDone.back().team);
    assert(!p.readDamageDone("//ktx di 1 2") && p.readDamageDone("//ktx di 1 2 3 7 0 0 0") && p.damageDoneCount == 1);  // no damage: nothing to show
    p.watch(2);  // the demo's: 50 from player 3 to player 6, and to themself; a block of another kind before; cut short after
    const uint8_t demo[] = {2, 0, 0, 0, 1, 0, 9, 9, 8, 0, 0, 0, 7, 0, 7, 0x80, 3, 0, 6, 0, 50, 0, 8, 0, 0, 0, 7, 0, 7, 0, 3, 0, 3, 0, 50, 0, 8, 0, 0, 0, 7, 0, 7};
    p.readHidden(demo, sizeof demo);
    assert(p.damageDoneCount == 2 && p.damageDone.back().damage == 50 && p.damageDone.back().splash);
    p.watch(-1);  // nobody watched, and damage by the world (0): it crashed
    const uint8_t world[] = {8, 0, 0, 0, 7, 0, 7, 0, 0, 0, 6, 0, 50, 0};
    p.readHidden(world, sizeof world);
    assert(p.damageDoneCount == 2);
}

static void testTeamplay() {
    using namespace qw;
    assert(itemNames("ra ya", false) == "ra ya" && itemNames("none", true) == "none" && itemNames("powerups -suit ring", true) == "quad pent" && itemNames("players ra", false) == "ra");
    assert(itemList("rl armor quad", false).rankOf(1u << 5) == 2 && itemList("rl armor quad", false).rankOf(1) == 3 && itemList("rl", false).rankOf(1) == 0);
    assert(editItemList("default", {"RA", "quad"}) == "ra quad" && editItemList("default", {"-suit"}) == "default -suit" && editItemList("default -suit", {"+suit"}) == "default +suit");
    const std::vector<LocPoint> locs = readLocs("// x\n0 0 0 $loc_name_ra$loc_name_separatorlow\r\n8000 0 -80 bridge\nlixo\n");
    assert(locs.size() == 2 && locs[1].at[0] == 1000 && locs[1].at[2] == -10);
    Teamplay t([](const std::string& n) { const auto& d = scriptDefaults(); const auto it = d.find(n); return it == d.end() ? std::nullopt : std::optional(it->second); });
    t.locs = locs;
    SvcParser p{SvcEvents{}};
    p.models = {"", "maps/dm3.bsp"};
    p.players[0].userinfo = "\\name\\tiba\\team\\red";
    p.serverinfo["teamplay"] = "2";
    p.stats[0] = 40, p.stats[4] = 120, p.stats[8] = 3, p.stats[10] = 32;
    p.stats[15] = 4096 | 1 | 32 | 16384 | 4194304;  // rocket launcher, yellow armour, quad
    Scene sc;
    SceneEntity ra;
    ra.model = "progs/armor.mdl", ra.skinnum = 2, ra.origin[0] = 200;
    sc.entities = {ra};
    const float at[3] = {10, 0, 0}, ahead[3] = {0, 0, 0};
    assert(t.frame(p, sc, at, ahead, nullptr, {}, 1) == std::vector<std::string>{"f_spawn"});
    assert(t.macro("location") == "&cf00ra&cfff-low" && t.coloredLocation("bridge") == "&cfc8bridge&cfff" && t.coloredLocation("Water$.mega") == "&c4afWater&cfff$.&c0a0mega&cfff" && t.macro("health") == "40" && t.macro("weapon") == "{&cf13rl&cfff}" && t.macro("point") == "{&cf00ra&cfff}" && t.macro("took") == "nothing" && !t.macro("nope"));
    assert(t.macro("need") == "health/rox" && t.letters("%h/%a em %l 100%% %z") == "40/120 em &cf00ra&cfff-low 100% %z" && t.letters("%[h]") == "\x10""40\x11");
    assert(t.message("tp_msgreport") == "$\\tib: $tp_powerups $colored_armor/%h {&cf13rl&cfff}:$rockets $[{%l}$]" && !t.message("tp_msgnada") && t.message("tp_msgtook") == "");
    const float near[3] = {190, 0, 0};
    assert(t.frame(p, sc, near, ahead, nullptr, {"items/armor1.wav"}, 2) == std::vector<std::string>{"f_took"});
    assert(t.macro("tookatloc") == "{&cf00ra&cfff} at &cf00ra&cfff-low");
    {  // the lists: the quad ranks first and stays, the armour is not told; what is not in tp_point is not seen
        std::map<std::string, std::string> set{{"tp_took", "quad mh"}, {"tp_pickup", "ra"}, {"tp_tookpriorities", "1"}, {"tp_point", "-ra"}};
        Teamplay u([&](const std::string& n) { const auto it = set.find(n); return it == set.end() ? std::nullopt : std::optional(it->second); });
        u.frame(p, sc, near, ahead, nullptr, {}, 1);
        assert(u.frame(p, sc, near, ahead, nullptr, {"items/armor1.wav"}, 2).empty() && u.macro("took") == "ra" && u.macro("point") == "nothing" && !u.silent);
        set["tp_pointsilent"] = "1";
        assert(u.macro("took") == "ra" && !u.silent && u.letters("%x") == "nothing" && u.silent);
        u.silent = false;
        assert(u.frame(p, sc, near, ahead, nullptr, {"items/damage.wav"}, 3).size() == 1 && u.frame(p, sc, near, ahead, nullptr, {"items/r_item2.wav"}, 4).size() == 1 && u.macro("took") == "quad");
        set["tp_point"] = "ra";
        u.frame(p, sc, at, ahead, nullptr, {}, 5);
        assert(u.macro("point") == "ra");
    }
    p.stats[0] = 0;
    assert(t.frame(p, sc, near, ahead, nullptr, {}, 3) == std::vector<std::string>{"f_death"} && t.message("tp_msgreport")->find("DROPPED") != std::string::npos && t.macro("droptime") == "0");
    assert(t.frame(p, sc, near, ahead, nullptr, {}, 30).empty() && t.macro("took") == "nothing");
}

static void testCharset() {
    namespace fs = std::filesystem;
    const fs::path dir = fs::temp_directory_path() / "qwnext-charset";
    fs::remove_all(dir);
    fs::create_directories(dir / "id1/gfx");
    fs::create_directories(dir / "id1/textures/charsets");
    std::string wad(12 + 128 * 128 + 32, '\0');
    auto put = [&](size_t at, uint32_t v) { for (int k = 0; k < 4; k++) wad[at + k] = static_cast<char>(v >> (8 * k)); };
    wad.replace(0, 4, "WAD2");
    put(4, 1);
    put(8, 12 + 128 * 128);
    wad[12 + 5] = 7;  // texel 5 has colour 7
    put(12 + 128 * 128, 12);
    wad.replace(12 + 128 * 128 + 16, 8, "CONCHARS");
    std::ofstream(dir / "id1/gfx.wad", std::ios::binary) << wad;
    std::string pal(768, '\0');
    pal[21] = 90;
    std::ofstream(dir / "id1/gfx/palette.lmp", std::ios::binary) << pal;
    for (const char* n : {"10.png", "2.png"}) std::ofstream(dir / "id1/textures/charsets" / n) << "no picture";
    const Vfs vfs(dir.string(), "id1");
    assert((charsetNames(vfs) == std::vector<std::string>{"off", "original", "2", "10"}));
    const auto p = loadCharset(vfs, "original");
    assert(p && p->w == 128 && p->rgba[5 * 4] == 90 && p->rgba[5 * 4 + 3] == 255 && p->rgba[3] == 0);
    assert(!loadCharset(vfs, "2") && !loadCharset(vfs, "nada"));
    assert(loadWadPicture(vfs, "digit_9", true)->rgba.size() == 64 * 64 * 4 && !loadWadPicture(vfs, "sbar", true));
    for (const auto& [folder, name] : {std::pair{"wad", "inv_rlaunch"}, std::pair{"hud_remaster", "num_0"}}) {  // a picture of one white point
        std::filesystem::create_directories(dir / "id1/textures" / folder);
        std::ofstream(dir / "id1/textures" / folder / (std::string(name) + ".tga"), std::ios::binary) << std::string("\0\0\2\0\0\0\0\0\0\0\0\0\1\0\1\0\30\0\377\377\377", 21);
    }
    const Vfs pictures(dir.string(), "id1");  // the remade bar never borrows a gun of another shape
    assert(loadWadPicture(pictures, "num_0", true, "hud_remaster") && !loadWadPicture(pictures, "inv_rlaunch", true, "hud_remaster") && loadWadPicture(pictures, "inv_rlaunch", true, "hud_simples"));
    wad.resize(5000);  // cut short: refused, not read past the end
    std::ofstream(dir / "id1/gfx.wad", std::ios::binary) << wad;
    assert(!loadCharset(Vfs(dir.string(), "id1"), "original"));

    // gl_simpleitems: ours or the player's picture; none for players
    fs::create_directories(dir / "id1/textures/qwnext");
    fs::create_directories(dir / "id1/textures/bmodels");
    auto tga = [&](const std::string& f, char blue) {
        std::string s(18 + 4, '\0');
        s[2] = 2, s[12] = 1, s[14] = 1, s[16] = 32, s[17] = 8, s[18] = blue, s[21] = -1;
        std::ofstream(dir / "id1/textures" / f, std::ios::binary) << s;
    };
    tga("qwnext/simple_b_bh10_0.tga", 10);
    tga("qwnext/sign_b_bh10_0.tga", 15);
    tga("bmodels/simple_b_bh10_0.tga", 20);
    tga("simple_player_0.tga", 30);
    const Vfs items(dir.string(), "id1");
    assert(loadSimple(items, "maps/b_bh10.bsp", 0, 1)->rgba[2] == 15 && loadSimple(items, "maps/b_bh10.bsp", 0, 2)->rgba[2] == 10 && loadSimple(items, "maps/b_bh10.bsp", 0, 0)->rgba[2] == 20);
    assert(loadSimple(items, "maps/b_bh10.bsp", 0, 3)->rgba[2] == 20);  // without nQuake's folder, the player's own
    tga("../nquake_simple.tga", 25);
    fs::create_directories(dir / "id1/nquake/textures/bmodels");
    fs::rename(dir / "id1/nquake_simple.tga", dir / "id1/nquake/textures/bmodels/simple_b_bh10_0.tga");
    assert(loadSimple(Vfs(dir.string(), "id1"), "maps/b_bh10.bsp", 0, 3)->rgba[2] == 25);
    assert(Settings::bareHud("arena") && Settings::bareHud("core") && !Settings::bareHud("placas") && !Settings::bareHud(""));
    assert(!loadSimple(items, "maps/b_bh10.bsp", 1, 1) && !loadSimple(items, "progs/player.mdl", 0, 1) && !loadSimple(items, "x", 0, 1));
    assert((importEzCfg("sensitivity 4.5\ngl_simpleitems \"1\"\nskin \"a;b\"\n", {}).commands == std::vector<std::string>{"sensitivity 4.5", "gl_simpleitems 1"}));
    fs::remove_all(dir);
}

static void testViewKick() {
    qw::ViewKick k;
    qw::ViewKick::Vars v;
    k.shot(true);
    k.hurt(50, 1, 1, v);
    qw::ViewKick::Out o = k.step(320, 0.05f, v);
    assert(o.pitch == 0 && o.roll == 0 && o.forward == 0);  // ezQuake's defaults: nothing moves
    v = {2, 200, 20, 0.5f, 0.6f, 0.6f, true};
    k = {};
    for (int i = 0; i < 20; i++) o = k.step(-320, 0.05f, v);
    assert(std::fabs(o.roll + 2) < 0.001f && o.pitch == 0);
    k = {};
    k.shot(false);
    o = k.step(0, 0.05f, v);
    assert(o.forward == -1 && o.pitch == -0.5f);
    for (int i = 0; i < 20; i++) o = k.step(0, 0.05f, v);
    assert(o.forward == 0);
    k.hurt(20, -1, 0, v);
    o = k.step(0, 0.25f, v);
    assert(o.roll == -12 && std::fabs(k.step(0, 0.25f, v).roll + 6) < 0.001f && k.step(0, 0.1f, v).roll == 0);
}

static void testFChecks() {
    assert(qw::fRequest("f_version") == "f_version" && qw::fRequest("f_system 12 ") == "f_system" && qw::fRequest("f_modifiedx").empty() && qw::fRequest("say f_version").empty());
    qw::FFacts f{"Dec 25 2026", "Windows", "CPU \"x\"; quit", "GPU $a", 32700};
    f.weapons = f.skins = true;
    f.ruleset = "default";
    f.version = "0.1.3";
    for (const char* q : {"f_version", "f_system", "f_modified", "f_ruleset"}) {
        const std::string s = qw::fReply(q, f);
        assert(s.find("QWNext 0.1.3") != std::string::npos && s.find("Experimental") != std::string::npos && s.find_first_of("\";$%\n") == std::string::npos);
    }
    assert(qw::plainText(qw::fReply("f_modified", f)) == "QWNext 0.1.3 Experimental modified looks: weapons, weapon skins (files not checked)");
    assert(qw::plainText(qw::fReply("f_system", f)) == "QWNext 0.1.3 Experimental Windows, CPU x quit, 32 GB, GPU a" && qw::fReply("f_server", f).empty());
}

static void testArsenal() {
    assert(weaponOf("progs/missile.mdl") == "rl" && weaponOf("progs/spike.mdl") == "ng" && weaponOf("progs/player.mdl").empty());
    const std::vector<std::string> who{"me", "bob", "", "bob rides", "chris"};
    const auto o = [&](const char* line) { const auto r = readObituary(line, who); return r ? r->killer + ">" + r->weapon + ">" + r->victim + (r->suicide ? "!" : "") + (r->teamkill ? "=" : "") : "none"; };
    {
        const Obituary frag{"ann", "bob", "rl"}, mate{"ann", "bob", "team", false, true}, self{"", "bob", "lava", true};
        assert(trackerColor(self, false, false, false, false) == std::string("good") && trackerColor(self, false, false, false, false, true) == std::string("bad"));
        {
            const std::vector<std::string> who = {"ann", "ann b", ""};
            const auto f = readFlag("ann b got the RED flag!", who);
            assert(f && f->player == "ann b" && f->what == 't' && readFlag("ann CAPTURED the BLUE flag!", who)->what == 'c' && readFlag("ann lost the RED flag!", who)->what == 'd');
            assert(!readFlag("ann has the enemy flag.", who) && !readFlag("ann got the rockets", who) && !readFlag("bob got the RED flag!", who));
        }
        assert(trackerColor(frag, true, false, true, false) == std::string("myfrag") && trackerColor(frag, true, true, false, true) == std::string("fragonme"));
        assert(trackerColor(frag, true, false, false, false) == std::string("good") && !*trackerColor(frag, false, false, false, false));
        assert(trackerColor(mate, false, false, false, false) == std::string("tkgood") && trackerColor(self, false, true, false, true) == std::string("suicide"));
        assert(trackerRgb("090") == "#00ff00" && trackerRgb("255 128 0") == "#ff8000" && trackerRgb("").empty() && trackerRgb("0a0").empty());
    }
    assert(streakName(4, false).empty() && streakName(5, true) == "on a killing spree" && streakName(6, true).empty() && streakName(12, false) == "on a rampage");
    assert(o("bob rides me's rocket") == "me>rl>bob" && o("bob accepts me's shaft") == "me>lg>bob" && o("bob was nailed by me") == "me>ng>bob" && o("bob was axed to pieces by me!") == "me>axe>bob");
    assert(o("me rips bob a new one") == "me>rl>bob" && o("me rides chris' rocket") == "chris>rl>me" && o("bob rides some's rocket") == "none");
    assert(o("eve: bob rides me's rocket") == "none" && o("bob rides 's rocket") == "none" && o("bob died of joy") == "none");
    assert(o("me discovers blast radius") == ">rl>me!" && o("bob mows down a teammate") == "bob>team>=" && o("bob was telefragged by his teammate") == ">tele>bob=" && o("me cratered") == ">fall>me");
    const WeaponSkin s = parseSkin("rl", "x", "name Um Dois\r\nfrags 50\nauthor eu\nlixo\nfrags\n");
    assert(s.name == "Um Dois" && s.frags == 50 && s.author == "eu" && skinId("a_b-1") && !skinId("../a") && !skinId("A") && !skinId(""));
    // levels: the frags of every weapon together open the bodies
    assert(levelFrags(1) == 0 && playerLevel(0) == 1 && playerLevel(49) == 1 && playerLevel(50) == 2 && playerLevel(levelFrags(8)) == 8 && playerLevel(levelFrags(8) - 1) == 7 && playerLevel(1 << 30) == 100);
    assert(parseSkin("player", "x", "level 3\n").frags == 150 && parseSkin("player", "x", "level -4\n").frags == 0 && parseSkin("player", "x", "").frags == 0);
    assert(fragsFor({{"rl", 12}, {"sg", 9}}, "player") == 21 && fragsFor({{"rl", 12}}, "rl") == 12 && fragsFor({}, "lg") == 0);
    assert(Settings::parse("weapon_skin ng moderno-ouro\n").weaponSkins.at("ng") == "moderno");
    Settings c = Settings::parse("weapon_skin rl moderno\nweapon_skin zz a\nweapon_skin lg ../x\nruleset qcon\n");
    assert(c.weaponSkins.size() == 1 && Settings::parse(c.serialize()).weaponSkins == c.weaponSkins && Settings::parse(c.serialize()).ruleset == "qcon");
    assert(c.setWeaponSkin("rl qwnext") && c.weaponSkins.empty() && Settings::parse("ruleset nada").ruleset == "default");
    assert(rulesetOf("qcon").ownPlayer && rulesetOf("smackdown").ownPack && !rulesetOf("thunderdome").classicParticles && rulesetOf("mtfl").noDrawFlat);

    auto model = [](std::vector<std::array<float, 2>> frames) {  // each frame: a box on x from a to b, 2 wide and high
        MdlModel m;
        m.vertsPerPose = 3;
        for (auto [a, b] : frames) {
            m.frameFirstPose.push_back(static_cast<uint32_t>(m.frameFirstPose.size()));
            m.frameNumPoses.push_back(1);
            for (auto p : {std::array<float, 3>{a, -1, -1}, {b, 1, 1}, {(a + b) / 2, 0, 0}}) m.poses.push_back({{p[0], p[1], p[2]}, {}});
        }
        return m;
    };
    const MdlModel gun = model({{0, 20}, {-4, 16}});
    MdlModel huge = model({{100, 300}}), same = model({{1, 21}, {0, 20}}), front = model({{10, 20}}), odd = model({{0, 1}, {0, 1}, {0, 1}});
    assert(fitModel(gun, huge) && huge.frameNumPoses.size() == 2);
    assert(std::fabs(huge.poses[0].pos[0]) < 0.01f && std::fabs(huge.poses[1].pos[0] - 20) < 0.01f && std::fabs(huge.poses[3].pos[0] + 4) < 0.01f);
    assert(fitModel(gun, front) && front.poses[0].pos[0] == 10 && front.poses[1].pos[0] == 20);  // only the part before the eye: left where it is
    assert(fitModel(gun, same) && same.poses[0].pos[0] == 1 && !fitModel(gun, odd));
}

// Two rooms, x above and below 0, that do not see each other.
static void testSight() {
    std::vector<uint8_t> b(124, 0);
    std::memcpy(b.data(), "BSP2", 4);
    auto put32 = [&](uint32_t v) { for (int k = 0; k < 4; k++) b.push_back(static_cast<uint8_t>(v >> (8 * k))); };
    auto lump = [&](size_t i, const std::vector<uint32_t>& words) {
        const uint32_t at = static_cast<uint32_t>(b.size()), len = static_cast<uint32_t>(words.size() * 4);
        std::memcpy(&b[4 + i * 8], &at, 4), std::memcpy(&b[8 + i * 8], &len, 4);
        for (const uint32_t w : words) put32(w);
    };
    lump(1, {0x3f800000, 0, 0, 0, 0});                                                      // the plane x = 0
    lump(4, {0x00000201});                                                                  // leaf 1 sees itself, leaf 2 itself
    lump(5, {0, static_cast<uint32_t>(-2), static_cast<uint32_t>(-3), 0, 0, 0, 0, 0, 0, 0, 0});
    lump(10, {0, 0xffffffff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0});
    qw::Sight s(b);
    const float right[3] = {100, 0, 0}, left[3] = {-100, 0, 0}, half[3] = {50, 50, 50}, big[3] = {150, 50, 50};
    assert(s.sees(left, half));  // nobody looked yet
    s.look(right);
    assert(s.sees(right, half) && !s.sees(left, half) && s.sees(left, big));
    s.look(left);
    assert(!s.sees(right, half) && s.sees(left, half));
    b.resize(200);  // cut short: everything is seen
    qw::Sight cut(b);
    cut.look(right);
    assert(cut.sees(left, half));
}

// BC7: every size is there, a slope and its transparency come back close to what they were, and the cache gives back what it was given.
static void testTextureCache() {
    qw::Picture p{64, 16, {}};
    for (int y = 0; y < 16; y++) for (int x = 0; x < 64; x++) for (const int v : {x * 4, 200 - x * 2, 60 + y, x < 32 ? 0 : 255}) p.rgba.push_back(static_cast<uint8_t>(v));
    const std::vector<uint8_t> packed = qw::packBc7(p);
    assert(packed.size() == qw::bc7Size(64, 16) && qw::bc7Size(1, 1) == 16 && qw::bc7Size(5, 3) == 32 + 16 + 16);
    for (uint32_t by = 0; by < 4; by++) for (uint32_t bx = 0; bx < 16; bx++) {
        uint8_t px[64];
        qw::unpackBc7Block(&packed[(by * 16 + bx) * 16], px);
        for (uint32_t t = 0; t < 16; t++) for (uint32_t k = 0; k < 4; k++) assert(std::abs(px[t * 4 + k] - p.rgba[((by * 4 + t / 4) * 64 + bx * 4 + t % 4) * 4 + k]) <= 6);
    }
    const auto a = std::make_shared<const std::vector<uint8_t>>(std::vector<uint8_t>(40, 7)), b = std::make_shared<const std::vector<uint8_t>>(std::vector<uint8_t>(41, 7));
    using Cache = qw::TextureCache;
    assert(Cache::keyOf({a, nullptr, 2048}) == Cache::keyOf({a, nullptr, 2048}) && Cache::keyOf({a, nullptr, 2048}) != Cache::keyOf({a, nullptr, 1024}));
    assert(Cache::keyOf({a, nullptr, 2048}) != Cache::keyOf({b, nullptr, 2048}) && Cache::keyOf({a, nullptr, 2048}) != Cache::keyOf({a, b, 2048}));
}

int main() {
    testTextureCache();
    testSight();
    {  // the logo: always onward, once around, slower in front than at its edge
        for (int p = 0; p < 360; p++) assert(qw::logoTurn(static_cast<float>(p + 1)) > qw::logoTurn(static_cast<float>(p)));
        float face[3] = {1, 0, 22}, foot[3] = {2, 3, -20}, hilt[3] = {-5, 9, 22}, ahead[3] = {1, 0, 0}, other[3] = {1, 0, 0};  // the head that looks at the mouse
        assert(qw::headShare(face) > 0.99f && qw::headShare(foot) == 0 && qw::headShare(hilt) == 0);
        qw::turnHead({90, 0}, face, ahead);
        qw::turnHead({90, 30}, foot, other);
        assert(std::abs(ahead[1] - 1) < 0.01f && std::abs(face[0] + 4) < 0.1f && std::abs(face[1] - 5) < 0.1f && foot[2] == -20 && other[0] == 1);
        float down[3] = {1, 0, 0}, nose[3] = {1, 0, 22};
        qw::turnHead({0, 30}, nose, down);
        assert(down[2] < -0.49f && down[1] == 0);
        assert(qw::logoTurn(0) == 0 && std::abs(qw::logoTurn(360) - 360) < 0.01f && qw::logoTurn(10) < 5 && qw::logoTurn(95) - qw::logoTurn(85) > 12);
    }
    {  // a message in parts, each in the player's language; what is not known stays
        const std::map<std::string, std::string> pt{{"connection closed", "fim"}, {"no answer from", "sem resposta de"}, {"Full", "x"}, {"a whole: one", "tudo"}};
        const auto t = [&](const std::string& s) { const auto it = pt.find(s); return it == pt.end() ? s : it->second; };
        assert(qw::translatedParts("connection closed: no answer from 10.0.0.1:27500", t) == "fim: sem resposta de 10.0.0.1:27500");
        assert(qw::translatedParts("connection closed: Full of words. here", t) == "fim: Full of words. here");
        assert(qw::translatedParts("a whole: one", t) == "tudo" && qw::translatedParts("", t).empty() && qw::translatedParts("x: ", t) == "x: ");
    }
    {  // r_drawviewmodel: how see-through the weapon is
        const auto half = qw::Settings::parse("r_drawviewmodel 0.5\n"), odd = qw::Settings::parse("r_drawviewmodel 7\n");
        assert(qw::Settings::parse("tp_weapon_order \"78653241\"\n").vars.at("tp_weapon_order") == "78653241" && qw::Settings::parse("tp_weapon_order 87\nnot_a_word 1\n").vars.size() == 1);
        assert(qw::Settings::parse("gfx_preset higheyecandy\n").gfxPreset == "higheyecandy");
        assert(half.drawViewModel == 0.5f && qw::Settings::parse(half.serialize()).drawViewModel == 0.5f && odd.drawViewModel == 1);
    }
    {  // the sky's faces of the map, for rain
        qw::BspWorld w;
        w.textures.resize(2);
        w.textures[0].name = "sky4", w.textures[1].name = "wall";
        w.vertices.resize(4);
        w.vertices[1].pos[0] = w.vertices[2].pos[1] = 64;
        w.indices = {0, 1, 2, 0, 2, 3, 0, 1, 3};
        w.faces.resize(2);
        w.faces[0].indexCount = 6, w.faces[0].texture = 0;
        w.faces[1].firstIndex = 6, w.faces[1].indexCount = 3, w.faces[1].texture = 1;
        w.models.resize(1);
        w.models[0].firstFace = 0, w.models[0].numFaces = 2;
        w.textures[1].name = "tLight1", w.textures[1].width = w.textures[1].height = 32, w.textures[1].pixels.assign(1024, 230);
        w.vertices[1].st[0] = w.vertices[2].st[1] = 64, w.vertices[3] = w.vertices[2];
        uint8_t pal[768] = {};
        pal[690] = 200, pal[691] = 100;
        const auto lit = qw::lamps(w, pal);  // the middle of the picture falls three times on that triangle, two on its long side
        assert(lit.size() == 3 && lit[0].pos[0] == 16 && lit[0].pos[1] == 16 && lit[0].rgb == 0xff7f00 && std::fabs(lit[0].normal[2]) == 1);
        w.textures[1].pixels.assign(1024, 100);
        assert(qw::lamps(w, pal).empty());  // off
        const auto sky = qw::skyTriangles(w);
        assert(sky.size() == 2 && sky[0][3] == 64 && sky[0][7] == 64);
    }
    {  // ezQuake's particle names
        const auto r = qw::importEzCfg("r_explosion_color \"90 47 207\"\ngl_particle_blood_color \"0 255 0\"\nr_part_density 0.5\n", {});
        assert(r.commands.size() == 2 && r.commands[0] == "set fx_blood_color \"0 255 0\"" && r.commands[1] == "set fx_amount \"0.5\"");
    }
    {  // fx_amount, fx_size, fx_time and the colours
        const auto blast = [](float amount, int color) {
            qw::Effects fx;
            fx.blasts = qw::Effects::Fire;
            fx.amount = amount, fx.blastColor = color, fx.size = 2;
            qw::TempEvent e{};
            e.type = 3, e.time = 1;
            fx.effect(e, nullptr);
            bool cleared = false;
            return fx.take(cleared);
        };
        const auto one = blast(1, -1), none = blast(0, -1), three = blast(3, 0x0000ff);
        assert(!one.empty() && none.size() < one.size() && three.size() > one.size());
        for (const auto& p : three) assert(p.color0[2] >= p.color0[0] && p.color0[2] >= p.color0[1]);
        assert(qw::bobSize("1") == 0.02f && qw::bobSize("0") == 0 && qw::bobSize("0.01") == 0.01f);
    }
    {  // r_shadows: who throws one, nearest first
        qw::Scene sc;
        sc.entities.resize(4);
        sc.entities[0].model = "progs/player.mdl", sc.entities[0].origin[0] = 500;
        sc.entities[1].model = "progs/player.mdl", sc.entities[1].origin[0] = 10;
        sc.entities[2].model = "progs/eyes.mdl";
        sc.entities[3].model = "progs/armor.mdl";
        const float eye[3] = {0, 0, 0};
        assert(qw::shadowsOf(sc, 0, eye).empty());
        const auto one = qw::shadowsOf(sc, 1, eye);
        assert(one.size() == 2 && one[0][0] == 10 && qw::shadowsOf(sc, 2, eye).size() == 3);
    }
    {  // gl_powerupshells: the carrier and the weapon it holds, nobody else
        qw::Scene sc;
        sc.entities.resize(4);
        for (auto& e : sc.entities) e.model = "progs/player.mdl";
        sc.entities[0].slot = 3, sc.entities[0].effects = 64;
        sc.entities[1].holder = 3, sc.entities[1].slot = -1;
        sc.entities[2].slot = 4;
        sc.entities[3].slot = 5, sc.entities[3].effects = 64 | 128;
        qw::powerupShells(sc);
        assert(sc.entities[0].shell == 0x3070ff && sc.entities[1].shell == 0x3070ff);
        assert(sc.entities[2].shell == -1 && sc.entities[3].shell == 0xd040ff);
        qw::Scene hid;  // through walls: the living, near enough
        for (const auto& [frame, x] : {std::pair{0, 100.0f}, {50, 100.0f}, {0, 2000.0f}}) {
            qw::SceneEntity p;
            p.model = "progs/player.mdl", p.frame = frame, p.slot = 1, p.origin[0] = x;
            hid.entities.push_back(p);
        }
        const float eyeAt[3] = {0, 0, 0};
        qw::xrayPlayers(hid, eyeAt, 1500);
        assert(hid.entities[0].xray == 0xffffff && hid.entities[1].xray == -1 && hid.entities[2].xray == -1);
    }
    testFChecks();
    testViewKick();
    testArsenal();
    testScript();
    testSbar();
    testEzHud();
    testMapControl();
    testLastSettings();
    testTeamplay();
    testCharset();
    testPlayerPresent();
    testNewArt();
    for (const char* format : {"\x1d\0\0", "BSP2", "2PSB"}) testBoxCollision(format);
    testPlayerMove();
    testMotion();
    testOwnView();
    testGrenadeMover();
    testWetEffects();
    testRecordedAngles();
    testMatchName();
    testSprite();
    testSound();
    testUsercmd();
    testCollisionRejects();
    testCsqcVm();
    testCsqcStream();
    testCsqcHost();
    testGunzip();
    testMenuColor();
    testPointer();
    testTextSize();
    testMvdz();
    testMvdPlayerinfo();
    testBinds();
    testLights();
    testStatics();
    testParticles();
    testEffects();
    testSky();
    testBeams();
    testVisualCvars();
    testHudPresets();
    testGallery();
    testVideoTest();
    testRace();
    testDirector();
    testPickViews();
    testDirectorViews();
    testMouse();
    testChatFilter();
    testVwep();
    testCfgImport();
    testPcxSkin();
    testRoutes();
    testPacing();
    testNetTrace();
    testProxyRoute();
    testWeaponSim();
    testOwnBeam();
    testEvaluate();
    testCfgParts();
    testUpdater();
    testStatusSearch();
    testBrowserParse();
    testSettings();
    testPlayerColors();
    testPlayerColorScene();
    testQwReadable();
    testConsole();
    testSpawn();
    testLightstyle();
    testVideo();
    testHub();
    testLeague();
    testLeagueAccount();
    testShare();
    testMoments();
    testLinkedFolders();
    testViewParts();
    testDemoPlayer();
    testQtv();
    testMapChecksums();
    testMdl();
    testBspWorld();
    testDownload();
    testLimits();
    testReplacementDeltas();
    testStuffFilter();
    testSafePath();
    testCrc();
    testMd4();
    testMsgRoundTrip();
    testNetchanReliable();
    testSvcBasics();
    testFloatCoords();
    std::puts("tests: OK");
    return 0;
}
