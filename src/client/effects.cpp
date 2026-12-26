#include "client/effects.h"

#include <algorithm>
#include <cmath>
#include <utility>

namespace qw {

namespace {
using S = FxParticle::Shape;
constexpr float kUp[3] = {0, 0, 1}, kNone[3] = {0, 0, 0};

// Which way is out of the wall at p: 14 points around it vote with the map's contents. Up when they cannot tell.
bool surfaceNormal(const Collision* solid, const float p[3], float n[3]) {
    n[0] = n[1] = 0; n[2] = 1;
    if (!solid) return false;
    float sum[3] = {0, 0, 0};
    for (int x = -1; x <= 1; x++)
        for (int y = -1; y <= 1; y++)
            for (int z = -1; z <= 1; z++) {
                const int axes = (x != 0) + (y != 0) + (z != 0);
                if (axes != 1 && axes != 3) continue;
                const float len = axes == 1 ? 1.0f : 0.57735f;
                const float d[3] = {x * len, y * len, z * len}, q[3] = {p[0] + d[0] * 6, p[1] + d[1] * 6, p[2] + d[2] * 6};
                if (solid->pointContents(q) == kContentsSolid)
                    for (int k = 0; k < 3; k++) sum[k] -= d[k];
            }
    const float len = std::sqrt(sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]);
    if (len > 0.5f)
        for (int k = 0; k < 3; k++) n[k] = sum[k] / len;
    return len > 0.5f;
}

// The nearest wall within reach of p, on where it is and which way it faces: a rocket goes off a few units short of what it hit.
bool nearestWall(const Collision* solid, const float p[3], float reach, float at[3], float n[3]) {
    if (!solid) return false;
    float best = 1;
    for (int x = -1; x <= 1; x++)
        for (int y = -1; y <= 1; y++)
            for (int z = -1; z <= 1; z++) {
                const int axes = (x != 0) + (y != 0) + (z != 0);
                if (axes != 1 && axes != 3) continue;
                const float len = reach * (axes == 1 ? 1.0f : 0.57735f), to[3] = {p[0] + x * len, p[1] + y * len, p[2] + z * len};
                const Collision::Trace t = solid->traceLine({{}}, p, to);
                if (t.startsolid || t.fraction >= best) continue;
                best = t.fraction;
                std::copy(t.normal, t.normal + 3, n);
                for (int k = 0; k < 3; k++) at[k] = t.endpos[k] + n[k];
            }
    return best < 1;
}
}  // namespace

void Effects::reset() {
    out_.clear();
    rain_.clear();
    rainAt_ = haloAt_ = 0;
    trails_.clear();
    beamNext_.fill(0);
    flameNext_.clear();
    cleared_ = true;
    epoch_ = now_ = -1;
    seen_ = 0;
}

std::vector<FxParticle> Effects::take(bool& cleared, const Collision* solid) {
    cleared = cleared_;
    cleared_ = false;
    std::vector<FxParticle> all = std::exchange(out_, {});
    const auto wet = [&](std::vector<FxParticle> v) {
        v.insert(v.end(), rain_.begin(), rain_.end());
        rain_.clear();
        if (solid)
            for (FxParticle& p : v)
                if (p.seed >= 0 && solid->pointContents(p.org) == kContentsWater) p.seed = -1 - p.seed;
        return v;
    };
    if (alpha < 1)
        for (FxParticle& p : all)
            if (static_cast<int>(p.shape) != S::Flame) p.color0[3] = static_cast<uint8_t>(p.color0[3] * alpha), p.color1[3] = static_cast<uint8_t>(p.color1[3] * alpha);
    if (amount == 1 && size == 1 && time == 1) return wet(std::move(all));
    std::vector<FxParticle> kept;
    for (FxParticle p : all) {
        const int shape = static_cast<int>(p.shape);
        if (shape != S::Flame) p.size0 *= size, p.size1 *= size, p.life *= time;  // the torches of the map stay as they are
        const bool small = shape == S::Smoke || shape == S::Spark || shape == S::Fire || shape == S::Drop || shape == S::Thread || shape == S::Mote;
        float left = small ? amount : 1;
        if (small && left != std::floor(left)) left = std::floor(left) + (rnd() < left - std::floor(left) ? 1 : 0);
        for (int n = 0; n < static_cast<int>(left) && kept.size() < 16384; n++) {
            if (n) for (float& v : p.vel) v = v * (0.7f + 0.6f * rnd()) + crnd() * 12;  // a twin goes its own way
            kept.push_back(p);
        }
    }
    return wet(std::move(kept));
}

void Effects::emit(const Look& k, const float org[3], const float vel[3], double when, float lifeScale) {
    if (out_.size() >= 16384) return;  // nobody is taking them (a long demo jump)
    FxParticle p;
    for (int i = 0; i < 3; i++) { p.org[i] = org[i]; p.vel[i] = vel[i]; }
    p.born = clock(when);
    p.life = k.life * lifeScale;
    p.drag = k.drag;
    p.gravity = k.gravity;
    const float s = 0.8f + 0.4f * rnd();
    p.size0 = k.size0 * s;
    p.size1 = k.size1 * s;
    for (int i = 0; i < 4; i++) {
        p.color0[i] = static_cast<uint8_t>(k.rgba0 >> (24 - 8 * i));
        p.color1[i] = static_cast<uint8_t>(k.rgba1 >> (24 - 8 * i));
    }
    p.shape = static_cast<float>(k.shape);
    p.seed = rnd();
    out_.push_back(p);
}

// count particles leaving org along dir: spread 0 = straight, 1 = anywhere in the half space, 2 = every way.
void Effects::burst(const Look& k, int count, const float org[3], const float dir[3], float spread, float speedMin, float speedMax,
                    double when, float jitter) {
    for (int i = 0; i < count; i++) {
        float r[3], len = 0;
        do {  // an even direction: a point inside the unit ball
            for (float& v : r) v = crnd();
            len = std::sqrt(r[0] * r[0] + r[1] * r[1] + r[2] * r[2]);
        } while (len > 1 || len < 0.05f);
        for (float& v : r) v /= len;
        const float away = r[0] * dir[0] + r[1] * dir[1] + r[2] * dir[2];
        float v[3], o[3], vl = 0;
        for (int a = 0; a < 3; a++) {
            const float half = spread < 1.5f && away < 0 ? r[a] - 2 * away * dir[a] : r[a];  // into the wall: mirror it out
            v[a] = spread < 1.5f ? dir[a] * (1 - spread) + half * spread : half;
            o[a] = org[a] + half * jitter * rnd();
            vl += v[a] * v[a];
        }
        const float speed = (speedMin + (speedMax - speedMin) * rnd()) / std::max(std::sqrt(vl), 0.05f);
        for (float& a : v) a *= speed;
        emit(k, o, v, when, 0.6f + 0.6f * rnd());
    }
}

void Effects::flat(S shape, float size0, float size1, uint32_t rgba0, uint32_t rgba1, float life, const float org[3], const float n[3], bool wall, double when) {
    emit({shape, size0, size1, rgba0, rgba1, life, 0, wall ? 1.0f : 0.0f}, org, n, when);
}

void Effects::ribbon(const float a[3], const float b[3], float from, float to, float width0, float width1, uint32_t rgba0, uint32_t rgba1, float life, double when) {
    const float way[3] = {b[0] - a[0], b[1] - a[1], b[2] - a[2]};
    const size_t n = out_.size();
    emit({S::Ribbon, width0, width1, rgba0, rgba1, life, from, to}, a, way, when);
    if (out_.size() > n) out_.back().size0 = width0, out_.back().size1 = width1, out_.back().seed = 0;  // the pieces join: nothing at random
}

namespace {
// The colours of the set: each thing has two, the one it burns with and the one it dies with.
constexpr uint32_t kAmber = 0xff9428ff, kViolet = 0x8420c8ff, kIce = 0x70e8ffff, kIndigo = 0x4038ffff, kAcid = 0x90ff50ff, kTeal = 0x00907cff;
}

bool Effects::novaEffect(const TempEvent& e, const float at[3], const float n[3], bool wall, double t) {
    const float scale = explosions == 7 ? 1.5f : 1;
    switch (e.type) {
        case 0: case 1: case 2: {  // nails and pellets: a small wave on the wall, and splinters
            const float m = e.type == 1 ? 1.5f : 1;
            const int count = std::clamp(e.count, 1, 24);
            flat(S::Wave, 1, 7 * m, kAmber, kViolet, 0.22f, at, n, wall, t);
            if (wall && marks && e.type != 0) flat(S::Scar, 2.5f * m, 3 * m, 0xff9428c0, kViolet, 0.9f, at, n, true, t);
            burst({S::Spark, 0.35f, 0.12f, kAmber, kViolet, 0.32f, 2.5f, 350}, e.type == 2 ? 2 * count : static_cast<int>(5 * m), at, n, 0.7f, 90, 330, t, e.type == 2 ? 5.0f : 0);
            burst({S::Mote, 0.5f, 0.2f, kAmber, kViolet, 0.8f, 3, -10}, e.type == 2 ? 1 + count / 3 : 2, at, n, 0.8f, 30, 130, t);
            return true;
        }
        case 3: {
            const size_t since = out_.size();
            float c[3];
            for (int k = 0; k < 3; k++) c[k] = e.pos[k] + n[k] * 10;
            emit({S::Plasma, 14 * scale, 50 * scale, kAmber, kViolet, 0.5f, 0, 0}, c, kNone, t);
            emit({S::Shell, 10 * scale, 78 * scale, 0xff9428b0, kViolet, 0.26f, 0, 0}, c, kNone, t);
            emit({S::Glow, 90 * scale, 60 * scale, 0xffa05048, 0x8420c800, 0.12f, 0, 0}, c, kNone, t);
            if (wall) {
                flat(S::Wave, 14, 92 * scale, kAmber, kViolet, 0.42f, at, n, true, t);
                if (marks) flat(S::Scar, 26 * scale, 30 * scale, kAmber, kViolet, 2.6f, at, n, true, t);
            }
            burst({S::Spark, 0.7f, 0.15f, kAmber, kViolet, 0.55f, 3.2f, 120}, 26, c, n, 0.95f, 380, 900, t, 6);
            burst({S::Plasma, 3, 7, kAmber, kViolet, 0.5f, 2.2f, 260}, 6, c, n, 0.9f, 140, 330, t, 8);  // pieces thrown out
            burst({S::Mote, 0.9f, 0.4f, kAmber, kViolet, 1.7f, 2.6f, -14}, 26, c, n, 0.95f, 60, 300, t, 14);
            if (explosions == 8) recolour(since, true);
            return true;
        }
        case 12: case 13: {  // blood: threads of it, and a splash on the wall behind
            const int hit = e.type == 12 ? std::clamp(e.count, 1, 60) : 14;
            const auto much = [&](float v) { return static_cast<int>(std::lround(v * blood)); };
            burst({S::Thread, 1.1f, 0.5f, 0xc8100cff, 0x500404ff, 0.75f, 0.6f, 620}, much(8 + 1.6f * hit), e.pos, kUp, 2, 90, 330, t, 4);
            burst({S::Smoke, 3, 13, 0x8c0a08c0, 0x4a040400, 0.35f, 3, 60}, much(1 + hit / 10.0f), e.pos, kUp, 2, 15, 60, t, 3);
            if (e.type == 13) burst({S::Spark, 0.5f, 0.15f, kIce, kIndigo, 0.25f, 3, 200}, 8, e.pos, kUp, 2, 140, 420, t, 3);
            if (wall && marks && blood > 0) flat(S::Stain, 6 + 0.35f * hit, 9 + 0.45f * hit, 0x960c08e8, 0x3c0404ff, 6, at, n, true, t + 0.12);
            return true;
        }
        case 4:  // a tarbaby, and r_explosiontype's blue
            emit({S::Plasma, 14, 54, kIce, kIndigo, 0.55f, 0, 0}, e.pos, kNone, t);
            emit({S::Shell, 10, 84, kIce, kIndigo, 0.3f, 0, 0}, e.pos, kNone, t);
            burst({S::Spark, 0.7f, 0.15f, kIce, kIndigo, 0.6f, 3, 120}, 26, e.pos, kUp, 2, 340, 800, t, 6);
            burst({S::Mote, 0.9f, 0.4f, kIce, kIndigo, 1.7f, 2.6f, -14}, 24, e.pos, kUp, 2, 60, 300, t, 14);
            return true;
        case 7: case 8:
            flat(S::Wave, 1, 14, e.type == 7 ? kAcid : kAmber, e.type == 7 ? kTeal : kViolet, 0.3f, at, n, wall, t);
            burst({S::Spark, 0.5f, 0.15f, e.type == 7 ? kAcid : kAmber, e.type == 7 ? kTeal : kViolet, 0.4f, 2.5f, 300}, 10, at, n, 0.8f, 80, 300, t);
            return true;
        case 11: {  // a teleport: a shell that bursts, rings that climb, and threads of light from floor to head
            const float c[3] = {e.pos[0], e.pos[1], e.pos[2] + 4};
            emit({S::Shell, 14, 46, kIce, kIndigo, 0.45f, 0, 0}, c, kNone, t);
            emit({S::Glow, 56, 30, 0x70e8ff90, 0x4038ff00, 0.25f, 0, 0}, c, kNone, t);
            for (int i = 0; i < 4; i++) {
                const float ring[3] = {e.pos[0], e.pos[1], e.pos[2] - 22 + 18.0f * i};
                flat(S::Wave, 10, 40.0f - 5 * i, kIce, kIndigo, 0.38f, ring, kUp, false, t + 0.05 * i);
            }
            burst({S::Mote, 0.8f, 0.3f, kIce, kIndigo, 1.3f, 2.2f, -45}, 22, c, kUp, 2, 20, 110, t, 24);
            for (int i = 0; i < 6; i++) {
                const float a = i * 1.0472f + rnd(), x = e.pos[0] + std::cos(a) * 15, y = e.pos[1] + std::sin(a) * 15;
                const float low[3] = {x, y, e.pos[2] - 24}, top[3] = {x, y, e.pos[2] + 44};
                ribbon(low, top, 40.0f * i, 40.0f * i + 68, 2, 7, kIce, kIndigo, 0.5f + 0.25f * rnd(), t);
            }
            return true;
        }
        default: return false;
    }
}

void Effects::dye(size_t since, int rgb) {
    if (rgb < 0) return;
    for (size_t i = since; i < out_.size(); i++)
        for (uint8_t* c : {out_[i].color0, out_[i].color1}) {
            const int most = std::max({c[0], c[1], c[2]}), least = std::min({c[0], c[1], c[2]});
            for (int k = 0; k < 3; k++) c[k] = static_cast<uint8_t>(least + (most - least) * (rgb >> (16 - 8 * k) & 255) / 255);
        }
}

void Effects::effect(const TempEvent& e, const Collision* solid) {
    const size_t since = out_.size();
    effectAsMade(e, solid);
    if (blastAlpha < 1 && (e.type == 3 || e.type == 4))
        for (size_t i = since; i < out_.size(); i++)
            for (uint8_t* c : {out_[i].color0, out_[i].color1}) c[3] = static_cast<uint8_t>(c[3] * blastAlpha);
    dye(since, e.type == 3 || e.type == 4 || e.type == 10 ? blastColor : e.type >= 12 ? bloodColor : -1);
}

void Effects::effectAsMade(const TempEvent& event, const Collision* solid) {
    if (event.type == 11 && !teleports) return;
    const TempEvent e = asExplosion(event, explosions == 1 || (blasts == New && explosions < 7) ? 0 : explosions);  // 1 has no particles, and ours are one thing. The new look is only ever itself, big or green
    const double t = e.time;
    if (epoch_ < 0) epoch_ = t;
    float n[3], at[3];
    bool wall = surfaceNormal(solid, e.pos, n);
    for (int k = 0; k < 3; k++) at[k] = e.pos[k] + n[k] * 1.5f;
    const int style = e.type == 3 || e.type == 4 || e.type == 10 ? blasts : e.type == 11 ? gates : e.type >= 12 ? gore : impacts;
    if (style == None) return;
    if (style == New) {
        if (e.type != 11) {
            float spot[3], out[3];
            wall = nearestWall(solid, e.pos, e.type == 3 ? 40.0f : e.type >= 12 ? 72.0f : 12.0f, spot, out);
            if (wall) std::copy(spot, spot + 3, at), std::copy(out, out + 3, n);
        }
        if (novaEffect(e, at, n, wall, t)) return;
    }
    const int count = std::clamp(e.count, 1, 24);
    switch (e.type) {
        case 0: case 1: {  // TE_SPIKE, TE_SUPERSPIKE: nails strike sparks
            const int m = e.type ? 2 : 1;
            emit({S::Glow, 7.0f + 3 * m, 3, 0xffb050a0, 0xff602000, 0.09f, 0, 0}, at, kNone, t);
            burst({S::Spark, 0.45f, 0.2f, 0xffd080ff, 0xff5010c0, 0.4f, 1.5f, 700}, 5 * m, at, n, 0.75f, 80, 280, t);
            burst({S::Smoke, 2, 9, 0x9a948c70, 0x7a767000, 0.7f, 3, -20}, 1, at, n, 0.4f, 15, 40, t);
            break;
        }
        case 2:  // TE_GUNSHOT: one event may carry several pellets
            emit({S::Glow, 9, 4, 0xffc070a0, 0xff602000, 0.08f, 0, 0}, at, kNone, t);
            burst({S::Spark, 0.4f, 0.2f, 0xffdc98ff, 0xff5010c0, 0.35f, 1.5f, 700}, 3 * count, at, n, 0.8f, 80, 300, t, 5);
            burst({S::Smoke, 2, 11, 0xa09a9080, 0x7a767000, 0.9f, 3, -20}, 1 + count / 4, at, n, 0.4f, 20, 60, t, 4);
            break;
        case 7:  // TE_WIZSPIKE: acid
            burst({S::Drop, 0.9f, 0.3f, 0x70ff40ff, 0x208010ff, 0.6f, 1, 600}, 10, at, n, 0.8f, 60, 200, t);
            emit({S::Glow, 16, 8, 0x60ff30a0, 0x20801000, 0.25f, 0, 0}, at, kNone, t);
            break;
        case 8:  // TE_KNIGHTSPIKE: magic fire
            burst({S::Spark, 0.6f, 0.2f, 0xffa030ff, 0xff3000c0, 0.5f, 1.5f, 400}, 12, at, n, 0.8f, 60, 220, t);
            emit({S::Fire, 5, 14, 0xff9030ff, 0xa0200080, 0.35f, 0, 0}, at, kNone, t);
            break;
        case 12:  // TE_BLOOD
        {   // count is the damage: 4 a pellet, 9 a nail
            const int hit = std::clamp(e.count, 1, 60);
            const auto much = [&](float n) { return static_cast<int>(std::lround(n * blood)); };
            burst({S::Smoke, 4, 17, 0x960a08e0, 0x4a040400, 0.55f, 3, 60}, much(2 + hit / 4.0f), e.pos, kUp, 2, 15, 75, t, 4);
            burst({S::Drop, 1.5f, 0.7f, 0xb00c0aff, 0x500404ff, 0.85f, 0.5f, 700}, much(10 + 2.5f * hit), e.pos, kUp, 2, 50, 230, t, 5);
            burst({S::Drop, 0.7f, 0.3f, 0xc81410ff, 0x600404ff, 0.7f, 0.5f, 700}, much(8 + 1.5f * hit), e.pos, kUp, 2, 120, 340, t, 3);
        }
            break;
        case 13:  // TE_LIGHTNINGBLOOD: blood and a discharge
            burst({S::Drop, 1.3f, 0.6f, 0xb00c0aff, 0x500404ff, 0.8f, 0.5f, 700}, static_cast<int>(std::lround(22 * blood)), e.pos, kUp, 2, 50, 240, t, 4);
            burst({S::Spark, 0.4f, 0.15f, 0xa0d0ffff, 0x3060ffc0, 0.25f, 3, 200}, 8, e.pos, kUp, 2, 100, 320, t, 3);
            emit({S::Glow, 20, 8, 0x70a0ff90, 0x2040c000, 0.12f, 0, 0}, e.pos, kNone, t);
            break;
        case 3: {  // TE_EXPLOSION
            const size_t since = out_.size();
            for (int k = 0; k < 3; k++) at[k] = e.pos[k] + n[k] * 8;
            emit({S::Glow, 80, 55, 0xffc070a0, 0xff601000, 0.12f, 0, 0}, at, kNone, t);
            emit({S::Glow, 75, 120, 0xff702048, 0xa0200000, 0.55f, 0, 0}, at, kNone, t);
            emit({S::Ring, 12, 95, 0xffc08060, 0xff602000, 0.3f, 0, 0}, at, kNone, t);
            burst({S::Fire, 8, 27, 0xffa038ff, 0x902004ff, 0.5f, 4.5f, -60}, 18, at, n, 0.95f, 60, 210, t, 10);
            burst({S::Smoke, 14, 46, 0x3c3632c0, 0x55524e00, 1.7f, 2.4f, -45}, 9, at, n, 0.9f, 30, 110, t + 0.08, 16);
            burst({S::Spark, 0.55f, 0.2f, 0xffd890ff, 0xff4008e0, 0.9f, 1.1f, 620}, 38, at, n, 0.95f, 160, 560, t, 6);
            burst({S::Glow, 1.6f, 0.7f, 0xff9030ff, 0xff3000ff, 1.6f, 1.8f, 90}, 14, at, n, 0.95f, 60, 220, t, 14);  // embers
            if (explosions == 7)  // the big one
                for (size_t i = since; i < out_.size(); i++) {
                    out_[i].size0 *= 1.5f, out_[i].size1 *= 1.5f;
                    for (float& v : out_[i].vel) v *= 1.5f;
                }
            if (explosions == 8) recolour(since, true);
            break;
        }
        case 4:  // TE_TAREXPLOSION
            emit({S::Glow, 90, 50, 0xb070ffe0, 0x40108000, 0.3f, 0, 0}, e.pos, kNone, t);
            emit({S::Ring, 10, 100, 0xa060ffb0, 0x40108000, 0.4f, 0, 0}, e.pos, kNone, t);
            burst({S::Fire, 9, 32, 0xa060ffff, 0x301080ff, 0.7f, 4, -40}, 14, e.pos, kUp, 2, 60, 220, t, 10);
            burst({S::Spark, 0.55f, 0.2f, 0xd0a0ffff, 0x6020ffe0, 1.0f, 1.1f, 500}, 40, e.pos, kUp, 2, 150, 480, t, 6);
            break;
        case 10:  // TE_LAVASPLASH
            for (int i = 0; i < 140; i++) {
                const float o[3] = {e.pos[0] + crnd() * 130, e.pos[1] + crnd() * 130, e.pos[2] + rnd() * 40};
                const float v[3] = {(o[0] - e.pos[0]) * 0.6f, (o[1] - e.pos[1]) * 0.6f, 160 + rnd() * 260};
                if (i % 5 == 0) emit({S::Fire, 12, 36, 0xff8020ff, 0xa02000ff, 1.1f, 1, 160}, o, v, t);
                else emit({S::Glow, 3, 1, 0xffa030ff, 0xff3000ff, 1.8f, 0.3f, 320}, o, v, t);
            }
            break;
        case 11: {  // TE_TELEPORT: a column of light that opens, with sparks circling up
            const float c[3] = {e.pos[0], e.pos[1], e.pos[2] + 4};
            emit({S::Glow, 60, 34, 0xa0c8ffe0, 0x4030ff00, 0.35f, 0, 0}, c, kNone, t);
            emit({S::Ring, 8, 62, 0x90d0ffc0, 0x5040ff00, 0.4f, 0, 0}, c, kNone, t);
            for (int i = 0; i < 64; i++) {
                const float a = i * 0.61803f * 6.2831853f, r = 10 + 14 * rnd(), s = std::sin(a), q = std::cos(a);
                const float o[3] = {e.pos[0] + q * r, e.pos[1] + s * r, e.pos[2] - 24 + 56 * rnd()};
                const float v[3] = {-s * 130 + q * 40, q * 130 + s * 40, 30 + 90 * rnd()};
                emit({S::Spark, 0.6f, 0.2f, 0xc0e8ffff, 0x6040ffd0, 0.6f, 2.2f, -60}, o, v, t, 0.6f + 0.6f * rnd());
            }
            burst({S::Glow, 2, 0.6f, 0xb0d8ffff, 0x7040ffff, 0.9f, 2, -40}, 20, c, kUp, 2, 20, 90, t, 26);
            break;
        }
        default: break;
    }
}

void Effects::bolt(const float end[3], const Collision* solid, double now) {
    if (epoch_ < 0) epoch_ = now;
    float n[3];
    if (!surfaceNormal(solid, end, n)) return;  // it ends in the air or in a player: nothing to burn
    const float at[3] = {end[0] + n[0] * 3, end[1] + n[1] * 3, end[2] + n[2] * 3};  // out of the wall, or it hides half of it
    if (bolts == None) return;
    const auto dim = [&](uint32_t c) { return (c & ~0xffu) | static_cast<uint32_t>(static_cast<float>(c & 0xff) * std::clamp(boltGlow, 0.0f, 1.0f)); };
    if (bolts == New) {
        emit({S::Shell, 5, 15, dim(kIce), dim(kIndigo), 0.14f, 0, 0}, at, kNone, now);
        flat(S::Wave, 3, 24, dim(kIce), dim(kIndigo), 0.2f, at, n, true, now);
        if (marks) flat(S::Scar, 6, 7, kIce, kIndigo, 1.1f, at, n, true, now);
        burst({S::Spark, 0.6f, 0.15f, dim(kIce), dim(kIndigo), 0.3f, 3, 200}, 5, at, n, 0.8f, 160, 480, now);
        return;
    }
    emit({S::Glow, 34, 20, dim(0x90c0ffd0), 0x3050ff00, 0.1f, 0, 0}, at, kNone, now);
    emit({S::Glow, 7, 3, 0xffc890ff, 0xff401000, 0.7f, 0, 0}, at, kNone, now);  // the spot stays hot: a trail where the bolt went
    burst({S::Spark, 0.6f, 0.2f, 0xe0f0ffff, 0x4060ffd0, 0.4f, 2, 600}, 7, at, n, 0.8f, 120, 380, now);
    if (rnd() < 0.5f) burst({S::Smoke, 3, 14, 0x70707890, 0x50505800, 0.9f, 2, -40}, 1, at, n, 0.5f, 15, 50, now);
}

void Effects::feed(const SvcParser& p, const Collision* solid, const Scene* seen) {
    const double now = seen ? seen->now : p.now;
    if (now < now_) reset();
    if (epoch_ < 0) epoch_ = now;
    now_ = now;
    if (p.tempEventCount < seen_) seen_ = 0;  // another parser
    const size_t fresh = static_cast<size_t>(std::min<uint64_t>(p.tempEventCount - seen_, p.tempEvents.size()));
    for (size_t i = p.tempEvents.size() - fresh; i < p.tempEvents.size(); ++i)
        if (now - p.tempEvents[i].time < 2) effect(p.tempEvents[i], solid);  // older: skipped over by a demo jump
    seen_ = p.tempEventCount;
    for (size_t i = 0; i < p.beams.size(); i++) {  // lightning: where the bolt lands it burns, 25 times a second
        const Beam& b = p.beams[i];
        if (!b.type || b.endTime < now || beamNext_[i] > now) continue;
        beamNext_[i] = now + 0.04;
        const float* end = seen && i < seen->beamEnds.size() ? seen->beamEnds[i].data() : b.end;
        bolt(end, solid, now);
    }
}

void Effects::flames(const Scene& s, const float eye[3], double now) {
    for (const SceneEntity& e : s.entities) {
        const int kind = flameKind(e);
        if (!kind) continue;
        if (epoch_ < 0) epoch_ = now;
        double& next = flameNext_[e.number];
        const float d[3] = {e.origin[0] - eye[0], e.origin[1] - eye[1], e.origin[2] - eye[2]};
        if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > 1600.0f * 1600) { next = 0; continue; }
        const float big = kind == 3 ? 1.9f : 1, foot = kind == 1 ? 1 : -12;
        constexpr double kStep = 0.125;
        for (next = std::max(next, now - 1); next <= now; next += kStep) {
            // The flame itself: it looks the same in every step (fx.frag moves it by the clock), so the steps join.
            FxParticle f;
            const float at[3] = {e.origin[0], e.origin[1], e.origin[2] + foot + 15 * big};
            std::copy(at, at + 3, f.org);
            f.born = clock(next);
            f.life = static_cast<float>(kStep);
            f.size0 = 6.5f * big;
            f.size1 = 15.5f * big;
            f.shape = S::Flame;
            f.seed = static_cast<float>(e.number % 61) / 61;
            if (out_.size() < 16384) out_.push_back(f);
            const float low[3] = {at[0], at[1], at[2] - 7 * big}, top[3] = {at[0], at[1], at[2] + 9 * big};
            emit({S::Glow, 21 * big, 19 * big, 0xff782c1c, 0xff601800, 0.5f, 0, 0}, low, kNone, next);
            const float rise[3] = {crnd() * 5, crnd() * 5, 26 + 14 * rnd()};
            if (rnd() < 0.4f) emit({S::Smoke, 2.4f * big, 9 * big, 0x34302c50, 0x2c2a2800, 1.6f, 0.7f, -12}, top, rise, next, 0.7f + 0.6f * rnd());
            if (rnd() < 0.3f * big) {
                const float fly[3] = {crnd() * 17, crnd() * 17, 36 + 44 * rnd()};
                emit({S::Glow, 0.6f, 0.3f, 0xffa040ff, 0xff3000ff, 1.4f, 0.5f, -8}, low, fly, next, 0.6f + 0.7f * rnd());
            }
        }
    }
}

void Effects::rain(const Collision& solid, const std::vector<SkyTriangle>& sky, const float eye[3], double now, float much) {
    if (!(much > 0) || sky.empty()) return;
    if (epoch_ < 0) epoch_ = now;
    constexpr float kFall = 900, kReach = 700;
    const double step = 1 / (1200.0 * std::min(much, 4.0f));
    for (rainAt_ = std::max(rainAt_, now - 0.25); rainAt_ <= now; rainAt_ += step) {
        const float way = rnd() * 6.2831853f, far = kReach * std::sqrt(rnd());
        float p[3] = {eye[0] + std::cos(way) * far, eye[1] + std::sin(way) * far, eye[2] + 40};
        if (solid.pointContents(p) != kContentsEmpty) continue;
        const float from = p[2];
        float roof = 1e9f;  // the lowest sky above. Many maps have no sky in their contents, only faces painted on solid
        for (const SkyTriangle& t : sky) {
            const float ux = t[3] - t[0], uy = t[4] - t[1], vx = t[6] - t[0], vy = t[7] - t[1], x = p[0] - t[0], y = p[1] - t[1];
            const float area = ux * vy - uy * vx;
            if (std::fabs(area) < 0.01f) continue;  // upright
            const float a = (x * vy - y * vx) / area, b = (ux * y - uy * x) / area;
            const float z = t[2] + a * (t[5] - t[2]) + b * (t[8] - t[2]);
            if (a >= 0 && b >= 0 && a + b <= 1 && z > from) roof = std::min(roof, z);
        }
        if (roof > from + 4096) continue;
        while (p[2] < roof - 2 && solid.pointContents(p) == kContentsEmpty) p[2] += 16;
        if (p[2] < roof - 2) continue;  // something is in between
        const float top = std::min(roof - 2, from + 320);
        p[2] = from;
        int in = kContentsEmpty;
        while (in == kContentsEmpty && p[2] > from - 1200) p[2] -= 16, in = solid.pointContents(p);
        for (int k = 0; in != kContentsEmpty && k < 8; k++) p[2] += 2, in = solid.pointContents(p);
        const float life = (top - p[2]) / kFall;
        if (life <= 0.02f) continue;
        const size_t since = out_.size();
        const float start[3] = {p[0], p[1], top}, down[3] = {0, 0, -kFall}, up[3] = {0, 0, 1};
        emit({S::Spark, 0.32f, 0.32f, 0xa0b4cc80, 0xa0b4cc80, life, 0, 0}, start, down, rainAt_);
        if (far < 450) flat(S::Wave, 0.5f, 5, 0x8fa4c050, 0x50607000, 0.3f, p, up, true, rainAt_ + life);
        rain_.insert(rain_.end(), out_.begin() + static_cast<std::ptrdiff_t>(since), out_.end());
        out_.resize(since);
    }
}

void Effects::coronas(const std::vector<Lamp>& lamps, const float eye[3], double now, float strength) {
    constexpr double kStep = 0.25;  // a halo looks the same in every step, so the steps join
    if (!(strength > 0) || lamps.empty() || now < haloAt_) return;
    if (epoch_ < 0) epoch_ = now;
    const double from = now - haloAt_ < kStep ? haloAt_ : now;
    haloAt_ = from + kStep;
    for (const Lamp& l : lamps) {
        const float d[3] = {l.pos[0] - eye[0], l.pos[1] - eye[1], l.pos[2] - eye[2]};
        if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > 1600.0f * 1600) continue;
        FxParticle p;
        for (int k = 0; k < 3; k++) p.org[k] = l.pos[k], p.vel[k] = l.normal[k], p.color0[k] = p.color1[k] = static_cast<uint8_t>(l.rgb >> (16 - 8 * k));
        p.color0[3] = p.color1[3] = static_cast<uint8_t>(std::min(strength, 2.0f) * 127);
        p.born = clock(from);
        p.life = static_cast<float>(kStep);
        p.size0 = p.size1 = l.size;
        p.shape = S::Halo;
        rain_.push_back(p);
    }
}

uint32_t trailOf(uint32_t f, int kind) {
    if (!(f & 3)) return f;
    const uint32_t rest = f & ~3u, own = f & 1 ? 1 : 2;
    switch (kind) {
        case 0: return rest;
        case 2: return rest | (own ^ 3);
        case 3: return rest | 1 | kTrailThin;
        case 4: return rest | 32;
        case 5: return rest | 4;
        case 6: return rest | 16;
        case 7: return rest | 64;
        case 8: return rest | 1 | kTrailBlue;
        case 9: return rest | 1 | kTrailLava;
        case 10: return rest | 1 | kTrailGreen;
        case 11: return rest | 1 | kTrailWave;
        case 12: return rest | 1 | kTrailSmoky;
        default: return f;
    }
}

void Effects::recolour(size_t since, bool green) {
    for (size_t i = since; i < out_.size(); i++)
        if (out_[i].shape != static_cast<float>(S::Smoke))
            for (uint8_t* c : {out_[i].color0, out_[i].color1}) std::swap(c[0], c[green ? 1 : 2]);
}

void Effects::trail(int number, uint32_t flags, const float org[3], double now) {
    const size_t since = out_.size();
    trailAsMade(number, flags, org, now);
    dye(since, flags & 3 ? trailColor : flags & (4 | 32) ? bloodColor : -1);
}

void Effects::trailAsMade(int number, uint32_t flags, const float org[3], double now) {
    // MdlModel::flags: 1 rocket, 2 grenade, 4 gib, 16 wizard, 32 zombie gib, 64 knight, 128 vore
    const int type = flags & 1 ? 1 : flags & 2 ? 2 : flags & 4 ? 4 : flags & 32 ? 32 : flags & 16 ? 16 : flags & 64 ? 64 : flags & 128 ? 128 : 0;
    if (!type || trails == None) return;
    if (epoch_ < 0) epoch_ = now;
    auto [it, first] = trails_.try_emplace(number, Trail{{org[0], org[1], org[2]}});
    Trail& tr = it->second;
    const float from[3] = {tr.org[0], tr.org[1], tr.org[2]};
    float d[3] = {org[0] - from[0], org[1] - from[1], org[2] - from[2]};
    const float len = std::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    tr.org = {org[0], org[1], org[2]};
    if (first) tr.last = tr.org;
    if (first || len <= 0) return;
    if (len >= 200) { tr.left = 0; tr.last = tr.org; return; }
    // A rocket and a grenade draw one ribbon, a piece at a time: what is not there yet hides behind the model.
    if (trails == New && (type == 1 || type == 2) && !(flags & (kTrailThin | kTrailSmoky | kTrailLava | kTrailWave))) {
        const float dx = org[0] - tr.last[0], dy = org[1] - tr.last[1], dz = org[2] - tr.last[2], piece = std::sqrt(dx * dx + dy * dy + dz * dz);
        if (piece < 12) return;
        const size_t since = out_.size();
        if (type == 1) ribbon(tr.last.data(), org, tr.drawn, tr.drawn + piece, 5, 13, kAmber, kViolet, 0.75f, now);
        else ribbon(tr.last.data(), org, tr.drawn, tr.drawn + piece, 2.5f, 6, kAcid, kTeal, 0.6f, now);
        if (flags & (kTrailBlue | kTrailGreen)) recolour(since, flags & kTrailGreen);
        if (rnd() < piece / 60) burst({S::Mote, 0.6f, 0.25f, type == 1 ? kAmber : kAcid, type == 1 ? kViolet : kTeal, 0.9f, 1.5f, -8}, 1, org, kUp, 2, 8, 40, now);
        tr.last = tr.org;
        tr.drawn = std::fmod(tr.drawn + piece, 5711.986f);  // whole turns of the threads (fx.frag: 0.11 a unit)
        return;
    }
    for (float& v : d) v /= len;
    const float step = type == 1 ? 5 : type == 2 ? 7 : type == 32 ? 14 : 8;
    for (; tr.left < len; tr.left += step, tr.count++) {
        const float o[3] = {from[0] + d[0] * tr.left, from[1] + d[1] * tr.left, from[2] + d[2] * tr.left};
        const float drift[3] = {crnd() * 8, crnd() * 8, crnd() * 8};
        switch (type) {
            case 1: if (flags & (kTrailThin | kTrailSmoky | kTrailLava | kTrailWave)) {
                if (flags & kTrailWave) {  // two threads around the way
                    float side[3] = {-d[1], d[0], 0}, up[3];
                    const float flat = std::hypot(d[0], d[1]);
                    if (flat < 0.01f) side[0] = 1, side[1] = 0; else side[0] /= flat, side[1] /= flat;
                    for (int k = 0; k < 3; k++) up[k] = d[(k + 1) % 3] * side[(k + 2) % 3] - d[(k + 2) % 3] * side[(k + 1) % 3];
                    for (const float turn : {0.0f, 3.1415927f}) {
                        const float a = tr.count * 0.35f + turn, q = std::cos(a) * 5, s = std::sin(a) * 5;
                        const float at[3] = {o[0] + side[0] * q + up[0] * s, o[1] + side[1] * q + up[1] * s, o[2] + side[2] * q + up[2] * s};
                        emit({S::Glow, 2.6f, 0.8f, 0xff8030ff, 0xff200000, 0.45f, 0, 0}, at, kNone, now);
                    }
                } else if (flags & kTrailLava) {  // drops that fall burning
                    emit({S::Fire, 4, 9, 0xff7020ff, 0xa01804ff, 0.4f, 1.5f, -20}, o, drift, now);
                    if (tr.count % 2 == 0) emit({S::Drop, 1.2f, 0.4f, 0xffa030ff, 0xc02000ff, 0.8f, 0.5f, 500}, o, drift, now);
                } else {
                    emit({S::Fire, 2.4f, 3.5f, 0xffa040ff, 0xd03008ff, 0.1f, 2, 0}, o, drift, now);
                    if (flags & kTrailSmoky) emit({S::Smoke, 4, 17, 0x8c867c90, 0x70706c00, 1.6f, 1.5f, -14}, o, drift, now, 0.7f + 0.6f * rnd());
                    else if (tr.count % 3 == 0) emit({S::Smoke, 2, 7, 0x807a7460, 0x66646200, 0.6f, 1.5f, -14}, o, drift, now);
                }
                break;
            } else {
                const size_t since = out_.size();
                const float back[3] = {drift[0] - d[0] * 60, drift[1] - d[1] * 60, drift[2] - d[2] * 60};
                emit({S::Fire, 3.2f, 5.5f, 0xffa040ff, 0xd03008ff, 0.16f, 2, 0}, o, back, now);
                if (tr.count % 2 == 0) emit({S::Smoke, 3, 13, 0x807a7490, 0x66646200, 1.1f, 1.5f, -14}, o, drift, now, 0.7f + 0.6f * rnd());
                if (tr.count % 3 == 0) burst({S::Spark, 0.4f, 0.15f, 0xffd080ff, 0xff4008c0, 0.35f, 1, 300}, 1, o, back, 2, 30, 110, now);
                if (flags & (kTrailBlue | kTrailGreen)) recolour(since, flags & kTrailGreen);
                break;
            }
            case 2:
                emit({S::Smoke, 2, 9, 0x76727080, 0x60606000, 0.8f, 1.5f, -14}, o, drift, now, 0.7f + 0.6f * rnd());
                if (tr.count % 3 == 0) emit({S::Glow, 2.2f, 1, 0xff8030ff, 0xff300000, 0.3f, 0, 30}, o, drift, now);
                break;
            case 4: case 32:
                emit({S::Drop, 0.8f, 0.4f, 0x980c0aff, 0x480404ff, 0.7f, 0.5f, 500}, o, drift, now);
                if (tr.count % 3 == 0) emit({S::Smoke, 2, 7, 0x800a0890, 0x40040400, 0.45f, 2, 40}, o, drift, now);
                break;
            case 16: emit({S::Glow, 3.5f, 1, 0x70ff40c0, 0x20801000, 0.5f, 1, 0}, o, drift, now); break;
            case 64: emit({S::Glow, 3.5f, 1, 0xffa030d0, 0xff300000, 0.5f, 1, 0}, o, drift, now); break;
            default: emit({S::Glow, 4.5f, 1, 0xc060ffd0, 0x6010c000, 0.6f, 1, 0}, o, drift, now); break;
        }
    }
    tr.left -= len;
}

}  // namespace qw
