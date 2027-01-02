// What the screen shows between packets, over made-up games on a map: compared with rust/crates/qwcore/examples/motion.rs.
// The map is the one check_move.py makes. exp() is not the same in every library, so the numbers are compared with a tolerance.
#include <cstdio>
#include <deque>
#include <fstream>
#include <iterator>

#include "client/mouse.h"
#include "client/motion.h"

using namespace qw;

static uint32_t state = 7;
static uint32_t rnd() { state = state * 1664525u + 1013904223u; return state >> 8; }
static int range(int lo, int hi) { return lo + static_cast<int>(rnd() % static_cast<uint32_t>(hi - lo + 1)); }

int main(int, char** argv) {
    std::ifstream in(argv[1], std::ios::binary);
    const auto world = Collision::load(std::vector<uint8_t>((std::istreambuf_iterator<char>(in)), {}));
    if (!world) return 1;
    for (int game = 0; game < 24; game++) {
        SvcParser p{SvcEvents{}};
        p.models = {"", "maps/box.bsp", "*1", "progs/missile.mdl"};
        p.servercount = game;
        p.movevars = {800, 100, 320, 500, 10, 0.7f, 10, 4, 4, 1};
        p.mvd = game % 6 == 5;
        if (game & 1) p.ext.fte = kFteAccurateTimings;
        if (game & 2) p.serverinfo["*z_ext"] = "511";
        if (game & 4) { p.serverinfo["pm_airstep"] = "1"; p.serverinfo["pm_pground"] = "1"; p.serverinfo["pm_ktjump"] = "0.5"; }
        p.players[0].ping = game % 3 ? 50 : 10;
        Motion::View v;
        v.playing = !p.mvd && game % 4 != 3;
        v.world = game % 5 ? &*world : nullptr;
        v.guess = game % 7 != 6;
        v.half = game & 8;
        v.scale = game & 16;
        v.lerp = game % 3;
        Motion m;
        OwnView own;
        own.smooth = game % 4 == 2 ? 0 : 1;
        own.predict = game % 9 != 8;
        PmoveState sv, other;
        sv.origin[0] = -60; sv.origin[2] = 30;
        other.origin[0] = -300; other.origin[1] = 100; other.origin[2] = 24.1f;
        const Movevars mv = movevars(p);
        std::vector<Usercmd> sent(1);
        struct Packet { int due, ack; PmoveState me, other; float lift, rocket; int msec; Usercmd theirs; };
        std::deque<Packet> wire;
        Usercmd held, theirs;
        int next = 0, ack = 0, packets = 0;
        float lift = 0;
        for (int ms = 0; ms < 2600; ms += 1 + ms % 3) {
            if (ms >= next) {
                next += 13;
                sent.push_back(held);
                const float to = static_cast<float>(ms % 1500) * 0.08f;
                if (sv.ground == 1) sv.origin[2] += to - lift;
                lift = to;
                const std::vector<Collision::Physent> ents{{}, {1, {0, 0, lift}}};
                playerMove(*world, ents, mv, pmoveCmd(held, 13), sv);
                playerMove(*world, ents, mv, pmoveCmd(theirs, 13), other);
                if (rnd() % 60 == 0) sv.velocity[2] += 300, sv.velocity[0] -= 400;
                if (rnd() % 120 == 0) other.origin[0] = -other.origin[0];
                if (rnd() % 20 == 0) { held.forward = static_cast<int16_t>(range(-1, 1) * 400); held.side = static_cast<int16_t>(range(-1, 1) * 400); held.buttons = rnd() % 3 ? 0 : 2; held.angles[1] = static_cast<float>(range(-180, 180)); }
                if (rnd() % 30 == 0) { theirs.forward = static_cast<int16_t>(range(-1, 1) * 400); theirs.angles[1] = static_cast<float>(range(-180, 180)); theirs.buttons = rnd() % 2 ? 0 : 2; }
                if (rnd() % 12) wire.push_back({ms + 26 + range(0, 6), static_cast<int>(sent.size()) - 1, sv, other, lift, static_cast<float>(ms) - 1000, range(0, 12), theirs});
            }
            while (!wire.empty() && wire.front().due <= ms) {
                const Packet& k = wire.front();
                ack = k.ack;
                p.now = ms * 0.001;
                p.validSequence = ++packets;
                for (int slot = 0; slot < 2; slot++) {
                    const PmoveState& from = slot ? k.other : k.me;
                    PlayerState& to = p.playerStates[slot];
                    to.sequence = packets;
                    to.modelindex = 3;
                    for (int i = 0; i < 3; i++) { to.origin[i] = std::trunc(from.origin[i] * 8) / 8; to.velocity[i] = std::trunc(from.velocity[i]); }
                    to.viewangles[1] = (slot ? k.theirs : held).angles[1];
                    to.msec = k.msec;
                    to.move[0] = slot ? k.theirs.forward : 0;
                    to.flags = (from.onground ? kPfOnGround : 0) | kPfSolid | (from.jumpHeld ? 1 << kPfPmcShift : 0);
                }
                p.stats[kStatTime] = k.due - 30;
                EntityState door, rocket;
                door.number = 40; door.modelindex = 2; door.origin[2] = k.lift;
                rocket.number = 60; rocket.modelindex = 3; rocket.origin[0] = k.rocket; rocket.angles[1] = static_cast<float>(ms % 360 - 180);
                p.frames[packets & kUpdateMask].entities = {door, rocket};
                wire.pop_front();
            }
            if (!packets) continue;
            p.paused = ms > 2000 && ms < 2100;
            PendingMoves moves;
            moves.held = held;
            moves.sequence = static_cast<int>(sent.size()) - 1;
            moves.ms = static_cast<float>(13 + ms - next);
            moves.cmds.assign(sent.begin() + ack, sent.end());
            m.frame(p, ms * 0.001, v);
            own.frame(p, *world, moves, m);
            const auto& ents = p.frames[packets & kUpdateMask].entities;
            const Motion::Pose a = m.player(1, p.playerStates[1]), b = m.entity(40, ents[0].origin, ents[0].angles), c = m.entity(60, ents[1].origin, ents[1].angles);
            std::printf("%d/%d %d %d", game, ms, own.onground, own.waterlevel());
            for (const float* x : std::initializer_list<const float*>{own.origin, own.velocity, a.origin, a.angles, a.velocity, b.origin, c.origin, c.angles}) std::printf(" %.4f %.4f %.4f", x[0], x[1], x[2]);
            std::printf(" %.4f\n", own.crouch());
        }
    }
    SafeStrafe strafe;
    Usercmd before;
    for (int i = 0; i < 400; i++) {
        Usercmd u = before;
        if (rnd() % 2) u.angles[rnd() % 3] = static_cast<float>(range(-720, 720)) * 0.37f;
        if (rnd() % 3 == 0) u.forward = static_cast<int16_t>(range(-800, 800));
        if (rnd() % 3 == 0) u.up = static_cast<int16_t>(range(-800, 800));
        if (rnd() % 3 == 0) u.buttons = static_cast<uint8_t>(range(0, 7));
        if (rnd() % 3 == 0) u.impulse = static_cast<uint8_t>(range(0, 255));
        u.side = static_cast<int16_t>(strafe.next(range(-1, 1) * 400, i / 100));
        MsgWriter w;
        writeDeltaUsercmd(w, before, u, 13);
        std::printf("cmd");
        for (uint8_t x : w.buf) std::printf(" %d", x);
        std::printf("\n");
        before = u;
    }
}
