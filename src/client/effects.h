// QWNext's own effects (r_particles 2): explosions, trails, impacts, blood, teleports and lightning hits as light,
// fire, smoke and sparks. Takes the same events as Particles (the classic set) and only emits start values
// (render/fx.h): the GPU moves the particles. SDL- and Vulkan-free.
#pragma once

#include <array>
#include <cstdint>
#include <map>
#include <vector>

#include "client/scene.h"
#include "proto/svc.h"
#include "render/fx.h"
#include "world/bsp.h"
#include "world/pmove.h"

namespace qw {

// ezQuake's r_rockettrail and r_grenadetrail (kind): the MdlModel::flags to leave a trail with. The bits past the model's own
// are the looks that only a rocket's trail has.
enum : uint32_t { kTrailThin = 1u << 24, kTrailSmoky = 1u << 25, kTrailBlue = 1u << 26, kTrailLava = 1u << 27, kTrailGreen = 1u << 28, kTrailWave = 1u << 29 };
uint32_t trailOf(uint32_t modelFlags, int kind);

class Effects {
public:
    bool teleports = true;  // r_telesplash
    int explosions = 0;     // r_explosiontype
    // Which look each kind has (fx_explosions, fx_trails and so on). New: plasma, waves, ribbons and motes; Fire: fire, smoke and sparks.
    enum Style { None, New, Fire };
    int blasts = New, trails = New, impacts = New, gore = New, gates = New, bolts = New;
    float boltGlow = 1;  // r_shaftglow
    bool marks = true;  // fx_marks: what the new ones leave on walls and floors
    float amount = 1, size = 1, time = 1;  // fx_amount, fx_size, fx_time: how many small pieces, how large, how long they last
    float alpha = 1, blastAlpha = 1;  // fx_alpha, fx_explosions_alpha: how visible all of them and the explosions are
    int blastColor = -1, trailColor = -1, bloodColor = -1;  // fx_explosion_color and the like: 0xRRGGBB, -1 = as made
    float blood = 1;        // r_blood, 0 to 3: how much of it
    // Emits the parser's events not seen yet and the hits of its active beams. solid (may be null) is the map: impacts
    // then throw their sparks away from the wall. A clock going back (another demo or session) clears. seen: the scene
    // of this frame, for its clock and for where the bolts are drawn to; none = the newest packet's.
    void feed(const SvcParser& p, const Collision* solid, const Scene* seen = nullptr);
    void effect(const TempEvent& e, const Collision* solid);
    void bolt(const float end[3], const Collision* solid, double now);  // a lightning beam that ends there, for 1/25 s
    // The trail of a moving model (MdlModel::flags) from its last position to org; 200+ units at once start a new one.
    void trail(int number, uint32_t modelFlags, const float org[3], double now);
    // The map's torches and flames (flameKind) near the eye burn up to now; one just come near is already burning.
    void flames(const Scene& s, const float eye[3], double now);
    // gl_weather_rain: drops around the eye wherever the sky is straight above, with rings where they land.
    void rain(const Collision& solid, const std::vector<SkyTriangle>& sky, const float eye[3], double now, float amount);
    // gl_coronas: a halo around each lamp of the map near the eye.
    void coronas(const std::vector<Lamp>& lamps, const float eye[3], double now, float strength);
    void reset();
    // Particles emitted since the last call, for Renderer::addFx. cleared: drop the ones already there first.
    // solid (may be null): marks those that begin under water.
    std::vector<FxParticle> take(bool& cleared, const Collision* solid = nullptr);
    float clock(double now) const { return static_cast<float>(now - epoch_); }  // the clock FxParticle::born is on

private:
    struct Look { FxParticle::Shape shape; float size0, size1; uint32_t rgba0, rgba1; float life, drag, gravity; };
    void emit(const Look& k, const float org[3], const float vel[3], double when, float lifeScale = 1);
    void burst(const Look& k, int count, const float org[3], const float dir[3], float spread, float speedMin, float speedMax,
               double when, float jitter = 0);
    bool novaEffect(const TempEvent& e, const float at[3], const float n[3], bool wall, double t);  // false: not one of its own
    void flat(FxParticle::Shape shape, float size0, float size1, uint32_t rgba0, uint32_t rgba1, float life, const float org[3], const float n[3], bool wall, double when);
    void ribbon(const float a[3], const float b[3], float from, float to, float width0, float width1, uint32_t rgba0, uint32_t rgba1, float life, double when);
    void effectAsMade(const TempEvent& e, const Collision* solid);
    void trailAsMade(int number, uint32_t modelFlags, const float org[3], double now);
    void dye(size_t since, int rgb);  // the coloured part of what was emitted after out_[since]; its white heat and grey smoke stay
    void recolour(size_t since, bool green);  // the fire emitted after out_[since]: blue instead of orange, or green
    float rnd() { seed_ = seed_ * 1103515245u + 12345u; return static_cast<float>((seed_ >> 16) & 0x7fff) / 32768.0f; }  // 0..1
    float crnd() { return rnd() * 2 - 1; }
    std::vector<FxParticle> out_, rain_;  // rain_: not touched by fx_amount and the like (a drop that lived longer would fall through the floor)
    double rainAt_ = 0, haloAt_ = 0;
    bool cleared_ = true;
    double epoch_ = -1, now_ = -1;
    uint64_t seen_ = 0;
    struct Trail { std::array<float, 3> org; float left = 0; int count = 0; std::array<float, 3> last{}; float drawn = 0; };  // left: units still to go to the next puff; last, drawn: where the ribbon ends, and its length
    std::map<int, Trail> trails_;
    std::array<double, 32> beamNext_{};
    std::map<int, double> flameNext_;  // by entity number: when the next lick leaves
    uint32_t seed_ = 1;
};

}  // namespace qw
