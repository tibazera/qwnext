// The C++ side of parity/world.sh: loads maps, moves players in them and prints a sum for each record.
// crates/qwcore/examples/world_state.rs does the same with the Rust code; keep them alike, line by line.
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>

#include "fs/vfs.h"
#include "world/bsp.h"
#include "world/pmove.h"
using namespace qw;

namespace {

struct Random {
    uint64_t state;
    uint32_t below(uint32_t limit) {
        uint64_t z = state += 0x9e3779b97f4a7c15u;
        z = (z ^ z >> 30) * 0xbf58476d1ce4e5b9u;
        z = (z ^ z >> 27) * 0x94d049bb133111ebu;
        return static_cast<uint32_t>((z ^ z >> 31) >> 32) % limit;
    }
    float between(float low, float high) { return low + (high - low) * (static_cast<float>(below(65536)) / 65536.0f); }
};

struct Log {
    uint32_t record = 0;
    long show = -1;
    uint64_t sum = 0xcbf29ce484222325u;
    std::string names;
    void n(uint32_t value) {
        if (show == static_cast<long>(record)) std::printf("%08x\n", value);
        for (int i = 0; i < 32; i += 8) sum = (sum ^ (value >> i & 255)) * 0x100000001b3u;
    }
    void f(float value) {
        uint32_t bits;
        std::memcpy(&bits, &value, 4);
        n(std::isnan(value) ? 0x7fc00000 : bits);
    }
    void v(const float* values, int count = 3) { for (int i = 0; i < count; i++) f(values[i]); }
    template <class T> void bytes(const T& values) {
        n(static_cast<uint32_t>(values.size()));
        for (auto b : values) n(static_cast<uint8_t>(b));
    }
    void end(const char* kind) {
        if (show < 0) std::printf("%u %s %s %016llx\n", record, names.c_str(), kind, static_cast<unsigned long long>(sum));
        record++;
        sum = 0xcbf29ce484222325u;
    }
};

void logWorld(Log& log, const std::optional<BspWorld>& w) {
    log.n(w.has_value());
    if (!w) return;
    log.n(static_cast<uint32_t>(w->vertices.size()));
    for (const WorldVertex& v : w->vertices) { log.v(v.pos); log.v(v.st, 2); log.v(v.lm, 2); }
    log.n(static_cast<uint32_t>(w->indices.size()));
    for (uint32_t i : w->indices) log.n(i);
    log.n(static_cast<uint32_t>(w->faces.size()));
    for (const WorldFace& f : w->faces) {
        log.n(f.firstIndex); log.n(f.indexCount); log.n(static_cast<uint32_t>(f.texture));
        log.n(f.lmW); log.n(f.lmH); log.n(static_cast<uint32_t>(f.lightofs));
        uint32_t styles;
        std::memcpy(&styles, f.styles.data(), 4);
        log.n(styles); log.n(f.texFlags);
    }
    log.n(static_cast<uint32_t>(w->textures.size()));
    for (const WorldTexture& t : w->textures) { log.bytes(t.name); log.n(t.width); log.n(t.height); log.bytes(t.pixels); }
    log.bytes(w->lighting);
    log.bytes(w->colors);
    log.n(static_cast<uint32_t>(w->models.size()));
    for (const auto& m : w->models) { log.n(m.firstFace); log.n(m.numFaces); }
    log.n(w->spawn.has_value());
    if (w->spawn) { log.v(w->spawn->origin); log.f(w->spawn->yaw); }
    log.bytes(w->sky);
}

using Ents = std::vector<Collision::Physent>;

bool fits(const Collision& map, const Ents& ents, const float* p) {  // Pm::testPosition
    for (const auto& pe : ents) {
        const float l[3] = {p[0] - pe.origin[0], p[1] - pe.origin[1], p[2] - pe.origin[2]};
        if (map.hull1Solid(pe.model, l)) return false;
    }
    return true;
}

Ents scene(const Collision& map, Random& r, float at[3]) {
    float mins[3], maxs[3];
    map.bounds(0, mins, maxs);
    for (int i = 0; i < 60; i++) {
        for (int k = 0; k < 3; k++) at[k] = r.between(mins[k], maxs[k]);
        if (fits(map, {{}}, at)) break;
    }
    Ents ents{{}};
    for (size_t model = 1; model < map.models(); model++) {
        Collision::Physent pe{static_cast<int>(model), {0, 0, 0}};
        if (r.below(3) == 0) for (float& k : pe.origin) k = r.between(-64, 64);
        ents.push_back(pe);
    }
    for (uint32_t i = r.below(4); i > 0; i--) {
        Collision::Physent pe{Collision::kPlayerBox, {at[0], at[1], at[2]}};
        for (float& k : pe.origin) k += r.between(-120, 120);
        ents.push_back(pe);
    }
    return ents;
}

void traces(Log& log, const Collision& map, Random& r) {
    float at[3];
    const Ents ents = scene(map, r, at);
    for (int i = 0; i < 40; i++) {
        float from[3] = {at[0], at[1], at[2]}, to[3] = {at[0], at[1], at[2]};
        for (int k = 0; k < 3; k++) { from[k] += r.between(-100, 100); to[k] += r.between(-900, 900); }
        for (const auto& t : {map.trace(ents, from, to), map.traceLine(ents, from, to)}) {
            log.n(t.allsolid); log.n(t.startsolid); log.f(t.fraction); log.v(t.endpos); log.v(t.normal);
            log.n(static_cast<uint32_t>(t.ent));
        }
        log.n(static_cast<uint32_t>(map.pointContents(to)));
        log.n(static_cast<uint32_t>(map.pointContents(ents, to)));
        const auto loud = map.ambient(to);
        log.n(loud[0] | loud[1] << 8 | loud[2] << 16 | static_cast<uint32_t>(loud[3]) << 24);
        log.n(fits(map, ents, from));
    }
}

Movevars movevars(Random& r) {
    Movevars m;
    m.slidefix = r.below(3) == 0;
    m.airstep = r.below(3) == 0;
    m.pground = r.below(3) == 0;
    m.rampjump = r.below(3) == 0;
    if (r.below(3) == 0) m.bunnyspeedcap = r.between(0.5f, 2);
    if (r.below(3) == 0) m.ktjump = r.between(0, 1.5f);
    if (r.below(4) == 0) {
        m.gravity = r.between(100, 1000);
        m.maxspeed = r.between(200, 500);
        m.accelerate = r.between(5, 15);
        m.friction = r.between(1, 8);
    }
    return m;
}

void run(Log& log, const Collision& map, Random& r, uint32_t steps) {
    float at[3];
    const Ents ents = scene(map, r, at);
    const Movevars vars = movevars(r);
    PmoveState s;
    std::memcpy(s.origin, at, sizeof at);
    const int types[10] = {0, 0, 0, 0, 0, 0, 0, 1, 2, 3};
    s.type = static_cast<PmType>(types[r.below(10)]);
    for (float& k : s.velocity) k = r.between(-400, 400);
    PmoveCmd c;
    const float msecs[6] = {2, 4, 7, 13, 13, 77};
    c.msec = msecs[r.below(6)];
    float fly[3] = {at[0], at[1], at[2]}, flyVelocity[3] = {0, 0, 0}, turn = 0;
    for (uint32_t step = 0; step < steps; step++) {
        if (step % 16 == 0) {
            const float forward[5] = {0, 400, 400, -400, 800}, side[4] = {0, 400, -400, 127}, up[5] = {0, 0, 0, 200, -200}, roll[3] = {0, 0, 3};
            c.forward = forward[r.below(5)];
            c.side = side[r.below(4)];
            c.up = up[r.below(5)];
            turn = r.between(-6, 6);
            c.angles[0] = r.between(-80, 80);
            c.angles[2] = roll[r.below(3)];
        }
        if (step % 8 == 4) {  // the server's answer: a whole eighth, at times a bit into a wall or the floor
            for (float& k : s.origin) k = std::floor(k * 8) / 8;
            if (r.below(3) == 0) { const uint32_t k = r.below(3); s.origin[k] += r.between(-8, 8); }
        }
        c.angles[1] += turn;
        c.buttons = static_cast<int>(r.below(4));
        playerMove(map, ents, vars, c, s);
        log.v(s.origin); log.v(s.velocity);
        log.n(s.onground); log.n(static_cast<uint32_t>(s.ground)); log.n(s.jumpHeld); log.f(s.waterjumptime);
        log.n(static_cast<uint32_t>(s.waterlevel)); log.n(static_cast<uint32_t>(s.watertype));
        spectatorMove(vars, c, fly, flyVelocity);
        log.v(fly); log.v(flyVelocity);
    }
}

std::optional<Collision> load(Log& log, const std::vector<uint8_t>& file) {
    log.n(validBsp(file));
    const auto found = mapChecksums(file);
    log.n(found.has_value());
    const MapChecksums sums = found.value_or(MapChecksums{});
    log.n(sums.checksum);
    log.n(sums.checksum2);
    log.n(clientMapChecksum("maps/dm3.bsp", sums.checksum2));
    logWorld(log, loadBspWorld(file));
    auto map = Collision::load(file);
    log.n(map.has_value());
    if (map) {
        log.n(static_cast<uint32_t>(map->models()));
        for (size_t i = 0; i < map->models(); i++) {
            float box[6];
            map->bounds(static_cast<int>(i), box, box + 3);
            log.v(box, 6);
        }
    }
    return map;
}

}  // namespace

int main(int argc, char** argv) {
    if (argc < 3) return 2;
    const uint64_t seed = std::strtoull(argv[1], nullptr, 10);
    const long runs = std::atol(argv[2]);
    int arg = 3;
    Log log;
    if (arg < argc && argv[arg][0] == '-') log.show = std::atol(argv[arg++] + 1);
    for (uint64_t i = 0; arg < argc; arg++, i++) {
        const std::string path = argv[arg];
        std::ifstream in(path, std::ios::binary);
        if (!in) return 1;
        const std::vector<uint8_t> file{std::istreambuf_iterator<char>(in), {}};
        log.names = path.substr(path.rfind('/') + 1);
        for (char& c : log.names) if (c == ' ') c = '_';
        Random r{seed * 1000003 + i};
        const auto map = load(log, file);
        log.end(map ? "load" : "refused");
        for (long k = 0; map && k < runs; k++) {
            traces(log, *map, r);
            log.end("traces");
            run(log, *map, r, 256);
            log.end("run");
        }
        for (int k = file.size() < 200000 ? 60 : 2; k > 0; k--) {
            std::vector<uint8_t> bad = file;
            for (uint32_t n = 1 + r.below(4); n > 0; n--) {
                const bool header = r.below(4) == 0;
                const uint32_t at = r.below(header ? 124 : static_cast<uint32_t>(bad.size()));
                bad[at] = static_cast<uint8_t>(r.below(256));
            }
            const auto damaged = load(log, bad);
            if (damaged) { traces(log, *damaged, r); run(log, *damaged, r, 32); }
            log.end(damaged ? "damaged" : "refused");
        }
    }
}
