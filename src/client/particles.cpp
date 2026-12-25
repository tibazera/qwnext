#include "client/particles.h"

#include <algorithm>
#include <cmath>

namespace qw {

namespace {
constexpr int kRamp1[8] = {0x6f, 0x6d, 0x6b, 0x69, 0x67, 0x65, 0x63, 0x61};
constexpr int kRamp2[8] = {0x6f, 0x6e, 0x6d, 0x6c, 0x6b, 0x6a, 0x68, 0x66};
constexpr int kRamp3[6] = {0x6d, 0x6b, 6, 5, 4, 3};
constexpr float kGravity = 800;  // sv_gravity default
}  // namespace

Particle* Particles::spawn(double now) {
    if (live_.size() >= kMax) return nullptr;
    live_.emplace_back();
    live_.back().die = now;
    return &live_.back();
}

// R_RunParticleEffect: count sparks around org, falling, gone within half a second.
void Particles::runEffect(const float org[3], int color, int count, double now) {
    for (int i = 0; i < count; i++) {
        Particle* p = spawn(now);
        if (!p) return;
        p->die = now + 0.1 * (rnd() % 5);
        p->color = (color & ~7) + (rnd() & 7);
        p->type = Particle::Grav;
        for (int k = 0; k < 3; k++) p->org[k] = org[k] + ((rnd() & 15) - 8);
    }
}

void Particles::effect(const TempEvent& event) {
    if (event.type == 11 && !teleports) return;
    const TempEvent e = asExplosion(event, explosions);
    const double t = e.time;
    switch (e.type) {
        case 0: runEffect(e.pos, 0, 10, t); break;                     // TE_SPIKE
        case 1: runEffect(e.pos, 0, 20, t); break;                     // TE_SUPERSPIKE
        case 2: runEffect(e.pos, 0, 20 * e.count, t); break;           // TE_GUNSHOT
        case 7: runEffect(e.pos, 20, 30, t); break;                    // TE_WIZSPIKE
        case 8: runEffect(e.pos, 226, 20, t); break;                   // TE_KNIGHTSPIKE
        case 12: runEffect(e.pos, 73, 20 * e.count, t); break;         // TE_BLOOD
        case 13: runEffect(e.pos, 225, 50, t); break;                  // TE_LIGHTNINGBLOOD
        case 3:                                                        // TE_EXPLOSION: R_ParticleExplosion
            for (int i = 0; i < 1024; i++) {
                Particle* p = spawn(t);
                if (!p) return;
                p->die = t + 5;
                p->color = kRamp1[0];
                p->ramp = static_cast<float>(rnd() & 3);
                p->type = i & 1 ? Particle::Explode : Particle::Explode2;
                for (int k = 0; k < 3; k++) {
                    p->org[k] = e.pos[k] + ((rnd() % 32) - 16);
                    p->vel[k] = static_cast<float>((rnd() % 512) - 256);
                }
            }
            break;
        case 4:  // TE_TAREXPLOSION: R_BlobExplosion
            for (int i = 0; i < 1024; i++) {
                Particle* p = spawn(t);
                if (!p) return;
                p->die = t + 1 + (rnd() & 8) * 0.05;
                p->type = i & 1 ? Particle::Blob : Particle::Blob2;
                p->color = i & 1 ? 66 + rnd() % 6 : 150 + rnd() % 6;
                for (int k = 0; k < 3; k++) {
                    p->org[k] = e.pos[k] + ((rnd() % 32) - 16);
                    p->vel[k] = static_cast<float>((rnd() % 512) - 256);
                }
            }
            break;
        case 10:  // TE_LAVASPLASH
            for (int i = -16; i < 16; i++)
                for (int j = -16; j < 16; j++) {
                    Particle* p = spawn(t);
                    if (!p) return;
                    p->die = t + 2 + (rnd() & 31) * 0.02;
                    p->color = 224 + (rnd() & 7);
                    p->type = Particle::SlowGrav;
                    float dir[3] = {static_cast<float>(j * 8 + (rnd() & 7)), static_cast<float>(i * 8 + (rnd() & 7)), 256};
                    p->org[0] = e.pos[0] + dir[0];
                    p->org[1] = e.pos[1] + dir[1];
                    p->org[2] = e.pos[2] + (rnd() & 63);
                    const float len = std::sqrt(dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]), speed = 50.0f + (rnd() & 63);
                    for (int k = 0; k < 3; k++) p->vel[k] = dir[k] / len * speed;
                }
            break;
        case 11:  // TE_TELEPORT
            for (int i = -16; i < 16; i += 4)
                for (int j = -16; j < 16; j += 4)
                    for (int k = -24; k < 32; k += 4) {
                        Particle* p = spawn(t);
                        if (!p) return;
                        p->die = t + 0.2 + (rnd() & 7) * 0.02;
                        p->color = 7 + (rnd() & 7);
                        p->type = Particle::SlowGrav;
                        float dir[3] = {j * 8.0f, i * 8.0f, k * 8.0f};
                        p->org[0] = e.pos[0] + i + (rnd() & 3);
                        p->org[1] = e.pos[1] + j + (rnd() & 3);
                        p->org[2] = e.pos[2] + k + (rnd() & 3);
                        const float len = std::sqrt(dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]), speed = 50.0f + (rnd() & 63);
                        for (int n = 0; n < 3; n++) p->vel[n] = len > 0 ? dir[n] / len * speed : 0;
                    }
            break;
        default: break;
    }
}

void Particles::feed(const SvcParser& p, double now) {
    if (p.tempEventCount < seen_) seen_ = 0;  // another parser
    const size_t fresh = static_cast<size_t>(std::min<uint64_t>(p.tempEventCount - seen_, p.tempEvents.size()));
    for (size_t i = p.tempEvents.size() - fresh; i < p.tempEvents.size(); ++i) effect(p.tempEvents[i]);
    seen_ = p.tempEventCount;
    run(now);
}

void Particles::trail(int number, uint32_t flags, const float org[3], double now) {
    const int type = flags & 1 ? 0 : flags & 2 ? 1 : flags & 4 ? 2 : flags & 32 ? 4 : flags & 16 ? 3 : flags & 64 ? 5 : flags & 128 ? 6 : -1;
    if (type < 0) return;
    auto [it, fresh] = trails_.try_emplace(number, Trail{{org[0], org[1], org[2]}});
    Trail& tr = it->second;
    const float from[3] = {tr.org[0], tr.org[1], tr.org[2]};
    tr.org = {org[0], org[1], org[2]};
    float vec[3] = {org[0] - from[0], org[1] - from[1], org[2] - from[2]};
    const float len = std::sqrt(vec[0] * vec[0] + vec[1] * vec[1] + vec[2] * vec[2]);
    if (fresh || len <= 0) return;
    if (len >= 200) { tr.left = 0; return; }
    for (float& v : vec) v /= len;
    for (; tr.left < len; tr.left += type == 4 ? 6 : 3) {
        const float start[3] = {from[0] + vec[0] * tr.left, from[1] + vec[1] * tr.left, from[2] + vec[2] * tr.left};
        Particle* p = spawn(now);
        if (!p) break;
        p->die = now + 2;
        switch (type) {
            case 0:  // rocket
            case 1:  // grenade smoke
                p->ramp = static_cast<float>((rnd() & 3) + (type ? 2 : 0));
                p->color = kRamp3[static_cast<int>(p->ramp)];
                p->type = Particle::Fire;
                for (int k = 0; k < 3; k++) p->org[k] = start[k] + ((rnd() % 6) - 3);
                break;
            case 2:  // blood
            case 4:  // slight blood
                p->type = Particle::Grav;
                p->color = 67 + (rnd() & 3);
                for (int k = 0; k < 3; k++) p->org[k] = start[k] + ((rnd() % 6) - 3);
                break;
            case 3:  // tracers (wizard, death knight)
            case 5:
                p->die = now + 0.5;
                p->type = Particle::Static;
                p->color = (type == 3 ? 52 : 230) + ((tracer_ & 4) << 1);
                for (int k = 0; k < 3; k++) p->org[k] = start[k];
                p->vel[0] = (tracer_ & 1 ? 30 : -30) * vec[1];
                p->vel[1] = (tracer_ & 1 ? -30 : 30) * vec[0];
                tracer_++;
                break;
            case 6:  // voor trail
                p->die = now + 0.3;
                p->type = Particle::Static;
                p->color = 9 * 16 + 8 + (rnd() & 3);
                for (int k = 0; k < 3; k++) p->org[k] = start[k] + ((rnd() & 15) - 8);
                break;
        }
    }
    tr.left = std::max(0.0f, tr.left - len);
}

// R_DrawParticles' movement half, in one step from the previous clock to `now`.
void Particles::run(double now) {
    if (now < now_) { live_.clear(); trails_.clear(); }  // a new demo or session: the old particles do not belong to it
    const float dt = now_ < 0 ? 0 : static_cast<float>(now - now_);
    now_ = now;
    const float time1 = dt * 5, time2 = dt * 10, time3 = dt * 15, grav = dt * kGravity * 0.05f, dvel = 4 * dt;
    size_t keep = 0;
    for (Particle& p : live_) {
        if (p.die < now) continue;
        for (int k = 0; k < 3; k++) p.org[k] += p.vel[k] * dt;
        bool dead = false;
        switch (p.type) {
            case Particle::Static: break;
            case Particle::Fire:
                p.ramp += time1;
                if (p.ramp >= 6) dead = true;
                else p.color = kRamp3[static_cast<int>(p.ramp)];
                p.vel[2] += grav;
                break;
            case Particle::Explode:
                p.ramp += time2;
                if (p.ramp >= 8) dead = true;
                else p.color = kRamp1[static_cast<int>(p.ramp)];
                for (float& v : p.vel) v += v * dvel;
                p.vel[2] -= grav;
                break;
            case Particle::Explode2:
                p.ramp += time3;
                if (p.ramp >= 8) dead = true;
                else p.color = kRamp2[static_cast<int>(p.ramp)];
                for (float& v : p.vel) v -= v * dt;
                p.vel[2] -= grav;
                break;
            case Particle::Blob:
                for (float& v : p.vel) v += v * dvel;
                p.vel[2] -= grav;
                break;
            case Particle::Blob2:
                p.vel[0] -= p.vel[0] * dvel;
                p.vel[1] -= p.vel[1] * dvel;
                p.vel[2] -= grav;
                break;
            case Particle::Grav:
            case Particle::SlowGrav: p.vel[2] -= grav; break;
        }
        if (!dead) live_[keep++] = p;
    }
    live_.resize(keep);
}

}  // namespace qw
