// One particle of QWNext's own effects (r_particles 2). The GPU moves it: the vertex shader (fx.vert) works out the
// position, size and colour from these start values and the clock, so a live particle costs the CPU nothing.
#pragma once
#include <cstdint>

namespace qw {

struct FxParticle {
    enum Shape { Glow, Smoke, Spark, Ring, Fire, Drop, Flame };  // fx.frag draws each one; Glow, Spark, Ring and Fire add light
    float org[3] = {0, 0, 0};
    float born = 0;                // seconds on the effects clock (Effects::clock); may lie ahead (a delayed puff)
    float vel[3] = {0, 0, 0};
    float life = 1;                // seconds
    float drag = 0, gravity = 0;   // velocity decays as e^(-drag t); gravity in units/s^2, positive falls
    float size0 = 1, size1 = 1;    // half width in units, from birth to death (Flame: half width and half height)
    uint8_t color0[4] = {255, 255, 255, 255}, color1[4] = {255, 255, 255, 255};  // rgb and strength, birth to death
    float shape = 0;
    float seed = 0;                // 0..1: noise offset and rotation
};
static_assert(sizeof(FxParticle) == 64, "matches the instance attributes in renderer.cpp");

}  // namespace qw
