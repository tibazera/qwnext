// The C++ side of the comparison: runs a corpus (examples/proto_corpus.rs says the format) through SvcParser and prints a
// line for each record. examples/proto_state.rs prints the same for the Rust one; parity/proto.sh compares them.
#include "state.h"

static bool refused;

struct Game : GameStream {
    static bool take(MsgReader& r) { try { r.skip(r.u8() % 8); return true; } catch (const BadRead&) { return false; } }
    bool updateEntity(int number, MsgReader& r) override { name("update"); n(number); return take(r); }
    void removeEntity(int number) override { name("remove"); n(number); }
    bool event(MsgReader& r) override { name("event"); return take(r); }
    bool tempEntity(MsgReader& r) override {
        if (r.eof() || r.data()[r.pos()] != 200) return false;
        name("temp"); r.u8(); take(r); return true;
    }
    bool turned(const float a[3]) override { name("turned"); fs(a); return a[0] > 45; }
    void setup(MsgReader& r) override { name("setup"); take(r); }
    bool ownBeam(const Beam& b) override { return b.entity % 2 != 0; }
    bool exploded(const float at[3]) override { return at[0] > 0; }
};

int main(int argc, char** argv) {
    std::ifstream in(argv[1], std::ios::binary);
    const std::string file((std::istreambuf_iterator<char>(in)), {});
    const int show = argc > 2 ? std::atoi(argv[2]) : -1;
    MsgReader c(reinterpret_cast<const uint8_t*>(file.data()), file.size());
    std::unique_ptr<SvcParser> p;
    Game game;
    const auto bytes = [&] { const auto size = static_cast<size_t>(c.s32()); const uint8_t* at = c.data() + c.pos(); c.skip(size); return std::pair{at, size}; };
    for (int record = 0; !c.eof(); record++) {
        out.clear();
        refused = false;
        const char kind = static_cast<char>(c.u8());
        if (kind == 'N') {
            SvcEvents ev;
            ev.stufftext = [&](const std::string& t) { name("stuff"); s(t); if (t.starts_with("fullserverinfo ")) p->setServerinfo(t.substr(15)); };
            ev.print = [&](int level, const std::string& t) { name("print"); n(level); s(t); };
            ev.serverdata = [&] { name("serverdata"); n(p->servercount); };
            ev.soundlistDone = [&](int next) { name("soundlist"); n(next); };
            ev.modellistDone = [&](int next) { name("modellist"); n(next); };
            ev.disconnect = [&](const std::string& t) { name("disconnect"); s(t); };
            ev.download = [&](const DownloadMsg& m) { name("download"); n(m.chunked); n(m.size); n(m.percent); n(m.chunk < 0 ? -1 : m.chunk); n(m.total); s(m.name); s(std::string(reinterpret_cast<const char*>(m.data), m.len)); };
            p = std::make_unique<SvcParser>(ev);
            p->mvd = c.u8();
            p->csqc = c.u8() ? &game : nullptr;
            p->announced = {static_cast<uint32_t>(c.s32()), static_cast<uint32_t>(c.s32()), static_cast<uint32_t>(c.s32())};
        } else if (kind == 'P') {
            const int incoming = c.s32(), outgoing = c.s32(), asked = c.s32();
            p->watch(c.s32());
            p->statsOf = c.s32();
            p->forOthers = c.u8();
            const auto [at, size] = bytes();
            p->now = incoming * 0.013;
            p->frames[incoming & kUpdateMask].deltaSequence = asked != -2 ? asked : p->validSequence ? p->validSequence : -1;
            MsgReader r(at, size);
            bool& failed = refused;
            try { p->parse(r, incoming, outgoing); } catch (const std::exception&) { failed = true; }
            name("result"); n(failed);
            if (!failed) n(static_cast<long long>(r.pos()));
        } else if (kind == 'L') {
            const auto [at, size] = bytes();
            const std::string line(reinterpret_cast<const char*>(at), size);
            name("line"); n(p->readTeamInfo(line)); n(p->readWeaponStats(line)); n(p->readQtvUser(line)); n(p->readSpectatorInfo(line)); n(p->readDamageDone(line));
            if (line.starts_with("\\")) p->setServerinfo(line);
        } else if (kind == 'H') {
            const auto [at, size] = bytes();
            p->readHidden(at, size);
        } else {
            const auto [at, size] = bytes();
            const std::string text(reinterpret_cast<const char*>(at), size);
            name("sums"); n(crcBlock(at, size)); n(blockChecksum(at, size)); s(sha1Hex(text)); s(sha3Hex(text));
            for (int seq : {0, 1, 1019, 1020, 123456789, -5}) n(blockSequenceCrcByte(at, size, seq));
            s(rconLine("pass", text, 0)); s(rconLine("pass", text, 0x123456789a)); s(qwReadable(text)); s(qwGlyphs(text));
        }
        if (p) state(*p);
        if (record == show) { std::puts(out.c_str()); return 0; }
        std::printf("%d %c %s %016llx\n", record, kind, refused ? "refused" : "read", static_cast<unsigned long long>(sumOf(out)));
    }
}
