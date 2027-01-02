// Random walks through maps, one line for each step with the exact bits: compared with rust/crates/qwcore/examples/move.rs.
#include <cmath>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <iterator>

#include "world/pmove.h"

using namespace qw;

static uint32_t state;
static uint32_t rnd() { state = state * 1664525u + 1013904223u; return state >> 8; }
static float between(float lo, float hi) { return lo + (hi - lo) * (static_cast<float>(rnd()) / 16777216.0f); }
static void bits(const float* v, int n) {
    for (int i = 0; i < n; i++) { uint32_t u; std::memcpy(&u, v + i, 4); std::printf(" %08x", u); }
}
static void line(const char* what, const Collision::Trace& t) {
    std::printf("%s %d%d %d", what, t.allsolid, t.startsolid, t.ent);
    bits(&t.fraction, 1); bits(t.endpos, 3); bits(t.normal, 3);
    std::printf("\n");
}

int main(int argc, char** argv) {
    for (int a = 1; a < argc; a++) {
        std::ifstream in(argv[a], std::ios::binary);
        const std::vector<uint8_t> b((std::istreambuf_iterator<char>(in)), {});
        const auto c = Collision::load(b);
        std::printf("map %d %d\n", a, c ? static_cast<int>(c->models()) : -1);
        if (!c) continue;
        state = static_cast<uint32_t>(a);
        float lo[3], hi[3];
        c->bounds(0, lo, hi);
        for (int k = 0; k < 3; k++) if (!(hi[k] > lo[k])) { lo[k] = -256; hi[k] = 256; }
        const int models = static_cast<int>(c->models());
        for (int run = 0; run < 40; run++) {
            std::vector<Collision::Physent> ents(1);
            for (int m = 1; m < models && m < 60; m++) ents.push_back({m, {0, 0, static_cast<float>(rnd() % 3) * 32}});
            Movevars mv;
            const uint32_t f = rnd();
            mv.slidefix = f & 1; mv.airstep = f & 2; mv.pground = f & 4; mv.rampjump = f & 8;
            if (f & 16) mv.ktjump = 0.5f;
            if (f & 32) mv.bunnyspeedcap = 1.2f;
            if (f & 64) mv.entgravity = 0.5f;
            PmoveState s;
            s.type = run % 8 == 5 ? PmType::Fly : run % 8 == 6 ? PmType::Dead : run % 8 == 7 && run > 30 ? PmType::None : PmType::Normal;
            for (int tries = 0; tries < 400; tries++) {
                for (int k = 0; k < 3; k++) s.origin[k] = between(lo[k], hi[k]);
                if (!c->hull1Solid(0, s.origin)) break;
            }
            ents.push_back({Collision::kPlayerBox, {s.origin[0] + 50, s.origin[1], s.origin[2]}});
            PmoveCmd cmd;
            float fly[3] = {s.origin[0], s.origin[1], s.origin[2]}, speed[3] = {0, 0, 0};
            for (int i = 0; i < 300; i++) {
                if (i % 20 == 0) {
                    cmd.angles[0] = between(-70, 80); cmd.angles[1] = between(-180, 180); cmd.angles[2] = between(-4, 4);
                    cmd.forward = static_cast<float>(static_cast<int>(rnd() % 3) - 1) * 400;
                    cmd.side = static_cast<float>(static_cast<int>(rnd() % 3) - 1) * 400;
                    cmd.up = static_cast<float>(static_cast<int>(rnd() % 3) - 1) * 200;
                }
                cmd.angles[1] += 1.5f;
                cmd.buttons = rnd() % 4 == 0 ? 0 : 2;
                cmd.msec = i % 50 == 49 ? 120.0f : static_cast<float>(1 + rnd() % 20);
                if (i % 97 == 96) { s.velocity[0] += between(-600, 600); s.velocity[1] += between(-600, 600); s.velocity[2] += between(-500, 500); }
                playerMove(*c, ents, mv, cmd, s);
                std::printf("%d/%d %d%d %d %d %d", run, i, s.onground, s.jumpHeld, s.ground, s.waterlevel, s.watertype);
                bits(s.origin, 3); bits(s.velocity, 3); bits(&s.waterjumptime, 1);
                std::printf("\n");
                spectatorMove(mv, cmd, fly, speed);
            }
            std::printf("fly %.1f %.1f %.1f %.1f %.1f %.1f\n", fly[0], fly[1], fly[2], speed[0], speed[1], speed[2]);  // no server to agree with: std::hypot is not the same in every library
            float p[3], q[3];
            for (int i = 0; i < 40; i++) {
                for (int k = 0; k < 3; k++) { p[k] = between(lo[k], hi[k]); q[k] = between(lo[k], hi[k]); }
                line("box", c->trace(ents, p, q));
                line("line", c->traceLine(ents, p, q));
                const auto loud = c->ambient(p);
                std::printf("at %d %d %d %d %d %d\n", c->pointContents(p), c->pointContents(ents, p), loud[0], loud[1], loud[2], loud[3]);
            }
        }
    }
}
