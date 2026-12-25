// Quake particles (r_part.c): temp entity effects run on the protocol clock. SDL- and renderer-free.
#pragma once

#include <array>
#include <cstdint>
#include <map>
#include <vector>

#include "proto/svc.h"

namespace qw {

struct Particle {
    enum Type { Static, Grav, SlowGrav, Fire, Explode, Explode2, Blob, Blob2 };
    float org[3] = {0, 0, 0}, vel[3] = {0, 0, 0};
    float ramp = 0;
    double die = 0;
    int color = 0;  // palette index
    Type type = Static;
};

class Particles {
public:
    bool teleports = true;  // r_telesplash
    int explosions = 0;     // r_explosiontype
    static constexpr size_t kMax = 4096;  // r_numparticles default
    // Spawns the effect of one temp entity (TE_SPIKE ... TE_LIGHTNINGBLOOD); other types are ignored.
    void effect(const TempEvent& e);
    // Moves every particle to `now` (the clock the events carry); drops the dead ones. A clock going back clears.
    void run(double now);
    // Spawns the parser's events not seen yet, then runs to now (the parser's clock). One parser per Particles until reset().
    void feed(const SvcParser& p, double now);
    void reset() { live_.clear(); now_ = -1; seen_ = 0; trails_.clear(); }
    // R_RocketTrail for a moving model with trail flags (MdlModel::flags): particles every 3 units from its last
    // position (kept per entity number) to `org`. A jump of 200+ units (teleport, respawn) starts a new trail.
    void trail(int number, uint32_t modelFlags, const float org[3], double now);
    const std::vector<Particle>& live() const { return live_; }

private:
    Particle* spawn(double now);
    int rnd() { seed_ = seed_ * 1103515245u + 12345u; return static_cast<int>((seed_ >> 16) & 0x7fff); }  // like rand()
    void runEffect(const float org[3], int color, int count, double now);
    std::vector<Particle> live_;
    double now_ = -1;
    uint64_t seen_ = 0;  // SvcParser::tempEventCount already spawned
    struct Trail { std::array<float, 3> org; float left = 0; };  // left: units still to go to the next particle
    std::map<int, Trail> trails_;  // by entity number
    int tracer_ = 0;
    uint32_t seed_ = 1;
};

}  // namespace qw
