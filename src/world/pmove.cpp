// Port of QuakeWorld pmove.c / pmovetst.c (id Software, GPLv2+). See docs/modulos/client.md, "Predição".
#include "world/pmove.h"

#include <cmath>
#include <cstring>

namespace qw {

namespace {

constexpr float kDistEpsilon = 0.03125f;
constexpr float kStepSize = 18;
constexpr float kStopEpsilon = 0.1f;
constexpr int kButtonJump = 2;
constexpr float kPlayerMins[3] = {-16, -16, -24}, kPlayerMaxs[3] = {16, 16, 32};

float dot(const float* a, const float* b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }
void copy(const float* a, float* b) { b[0] = a[0]; b[1] = a[1]; b[2] = a[2]; }
float normalize(float* v) {
    const float l = std::sqrt(dot(v, v));
    if (l > 0) for (int i = 0; i < 3; i++) v[i] /= l;
    return l;
}

int32_t s32(const std::vector<uint8_t>& b, size_t o) { int32_t v; std::memcpy(&v, b.data() + o, 4); return v; }
int16_t s16(const std::vector<uint8_t>& b, size_t o) { int16_t v; std::memcpy(&v, b.data() + o, 2); return v; }
float f32(const std::vector<uint8_t>& b, size_t o) { float v; std::memcpy(&v, b.data() + o, 4); return v; }

}  // namespace

std::optional<Collision> Collision::load(const std::vector<uint8_t>& b) {
    if (b.size() < 4 + 15 * 8 || s32(b, 0) != 29) return std::nullopt;
    struct L { size_t ofs, n; };
    auto lump = [&](int i, size_t size) -> std::optional<L> {
        const size_t ofs = static_cast<uint32_t>(s32(b, 4 + i * 8)), len = static_cast<uint32_t>(s32(b, 8 + i * 8));
        if (ofs > b.size() || len > b.size() - ofs) return std::nullopt;
        return L{ofs, len / size};
    };
    auto lp = lump(1, 20), ln = lump(5, 24), lc = lump(9, 8), ll = lump(10, 28), lm = lump(14, 64);
    if (!lp || !ln || !lc || !ll || !lm || !lm->n || !ln->n || !ll->n) return std::nullopt;
    Collision c;
    for (size_t i = 0; i < lp->n; i++) {
        const size_t o = lp->ofs + i * 20;
        c.planes_.push_back({{f32(b, o), f32(b, o + 4), f32(b, o + 8)}, f32(b, o + 12), s32(b, o + 16)});
    }
    auto planeOk = [&](int p) { return p >= 0 && static_cast<size_t>(p) < c.planes_.size(); };
    // Hull 0 (Mod_MakeHull0): node children, with leaves replaced by their contents.
    for (size_t i = 0; i < ln->n; i++) {
        const size_t o = ln->ofs + i * 24;
        Node nd{s32(b, o), {s16(b, o + 4), s16(b, o + 6)}};
        if (!planeOk(nd.plane)) return std::nullopt;
        for (int& ch : nd.child) {
            if (ch >= 0) { if (static_cast<size_t>(ch) >= ln->n) return std::nullopt; continue; }
            const size_t leaf = static_cast<size_t>(-1 - ch);
            if (leaf >= ll->n) return std::nullopt;
            ch = s32(b, ll->ofs + leaf * 28);
            if (ch >= 0 || ch < -14) return std::nullopt;
        }
        c.hull0_.push_back(nd);
    }
    for (size_t i = 0; i < lc->n; i++) {
        const size_t o = lc->ofs + i * 8;
        Node nd{s32(b, o), {s16(b, o + 4), s16(b, o + 6)}};
        if (!planeOk(nd.plane)) return std::nullopt;
        for (int ch : nd.child)
            if (ch >= 0 ? static_cast<size_t>(ch) >= lc->n : ch < -14) return std::nullopt;
        c.clip_.push_back(nd);
    }
    for (size_t i = 0; i < lm->n; i++) {
        const size_t o = lm->ofs + i * 64;
        const int h0 = s32(b, o + 36), h1 = s32(b, o + 40);
        const bool ok0 = h0 >= 0 && static_cast<size_t>(h0) < c.hull0_.size();
        if (i == 0 && !ok0) return std::nullopt;
        // An empty hull is a model that lets everything through (-1 = empty contents, like a leaf).
        c.heads0_.push_back(ok0 ? h0 : kContentsEmpty);
        c.heads_.push_back(h1 >= 0 && static_cast<size_t>(h1) < c.clip_.size() ? h1 : kContentsEmpty);
    }
    c.box_ = static_cast<int>(c.clip_.size());  // PM_InitBoxHull: a player's box, grown by the size of the player who runs into it
    for (int i = 0; i < 6; i++) {
        const int axis = i / 2;
        const float d = i % 2 ? kPlayerMins[axis] - kPlayerMaxs[axis] : kPlayerMaxs[axis] - kPlayerMins[axis];
        Node nd{static_cast<int>(c.planes_.size()), {}};
        nd.child[i % 2] = kContentsEmpty;
        nd.child[1 - i % 2] = i < 5 ? c.box_ + i + 1 : kContentsSolid;
        c.planes_.push_back({{axis == 0 ? 1.0f : 0.0f, axis == 1 ? 1.0f : 0.0f, axis == 2 ? 1.0f : 0.0f}, d, axis});
        c.clip_.push_back(nd);
    }
    return c;
}

int Collision::contents(const std::vector<Node>& h, int num, const float p[3]) const {
    // ponytail: no loop guard beyond the step count; the loader checked every index, a cycle stops after 4096 steps
    for (int steps = 0; num >= 0 && steps < 4096; steps++) {
        const Plane& pl = planes_[h[num].plane];
        const float d = (pl.type < 3 ? p[pl.type] : dot(pl.n, p)) - pl.d;
        num = h[num].child[d < 0 ? 1 : 0];
    }
    return num < 0 ? num : kContentsSolid;
}

int Collision::pointContents(const float p[3]) const { return contents(hull0_, heads0_[0], p); }

bool Collision::hull1Solid(int model, const float p[3]) const {
    if (model == kPlayerBox) return contents(clip_, box_, p) == kContentsSolid;
    if (model < 0 || static_cast<size_t>(model) >= heads_.size()) return false;
    return contents(clip_, heads_[model], p) == kContentsSolid;
}

// SV_RecursiveHullCheck.
bool Collision::recursive(const std::vector<Node>& h, int head, int num, float p1f, float p2f, const float p1[3], const float p2[3], Trace& t) const {
    if (num < 0) {
        if (num != kContentsSolid) t.allsolid = false;
        else t.startsolid = true;
        return true;
    }
    const Node& nd = h[num];
    const Plane& pl = planes_[nd.plane];
    const float t1 = (pl.type < 3 ? p1[pl.type] : dot(pl.n, p1)) - pl.d;
    const float t2 = (pl.type < 3 ? p2[pl.type] : dot(pl.n, p2)) - pl.d;
    if (t1 >= 0 && t2 >= 0) return recursive(h, head, nd.child[0], p1f, p2f, p1, p2, t);
    if (t1 < 0 && t2 < 0) return recursive(h, head, nd.child[1], p1f, p2f, p1, p2, t);
    float frac = t1 < 0 ? (t1 + kDistEpsilon) / (t1 - t2) : (t1 - kDistEpsilon) / (t1 - t2);
    frac = frac < 0 ? 0 : frac > 1 ? 1 : frac;
    float midf = p1f + (p2f - p1f) * frac;
    float mid[3];
    for (int i = 0; i < 3; i++) mid[i] = p1[i] + frac * (p2[i] - p1[i]);
    const int side = t1 < 0;
    if (!recursive(h, head, nd.child[side], p1f, midf, p1, mid, t)) return false;
    if (contents(h, nd.child[side ^ 1], mid) != kContentsSolid) return recursive(h, head, nd.child[side ^ 1], midf, p2f, mid, p2, t);
    if (t.allsolid) return false;  // never got out of the solid area
    for (int i = 0; i < 3; i++) t.normal[i] = side ? -pl.n[i] : pl.n[i];
    while (contents(h, head, mid) == kContentsSolid) {  // shouldn't happen
        frac -= 0.1f;
        if (frac < 0) {
            t.fraction = midf;
            copy(mid, t.endpos);
            return false;
        }
        midf = p1f + (p2f - p1f) * frac;
        for (int i = 0; i < 3; i++) mid[i] = p1[i] + frac * (p2[i] - p1[i]);
    }
    t.fraction = midf;
    copy(mid, t.endpos);
    return false;
}

Collision::Trace Collision::trace(const std::vector<Physent>& ents, const float start[3], const float end[3]) const {
    return sweep(clip_, heads_, box_, ents, start, end);
}

Collision::Trace Collision::traceLine(const std::vector<Physent>& ents, const float start[3], const float end[3]) const {
    return sweep(hull0_, heads0_, kContentsEmpty, ents, start, end);  // players do not stop a line
}

// PM_PlayerMove (pmovetst.c): the nearest stop over all physents.
Collision::Trace Collision::sweep(const std::vector<Node>& h, const std::vector<int>& heads, int box, const std::vector<Physent>& ents,
                                  const float start[3], const float end[3]) const {
    Trace total;
    total.allsolid = false;
    copy(end, total.endpos);
    for (size_t i = 0; i < ents.size(); i++) {
        const Physent& pe = ents[i];
        if (pe.model != kPlayerBox && (pe.model < 0 || static_cast<size_t>(pe.model) >= heads.size())) continue;
        const int head = pe.model == kPlayerBox ? box : heads[pe.model];
        float s[3], e[3];
        for (int k = 0; k < 3; k++) { s[k] = start[k] - pe.origin[k]; e[k] = end[k] - pe.origin[k]; }
        Trace t;
        copy(e, t.endpos);
        recursive(h, head, head, 0, 1, s, e, t);
        if (t.allsolid) t.startsolid = true;
        if (t.startsolid) t.fraction = 0;
        if (t.fraction < total.fraction) {  // did we clip the move?
            for (int k = 0; k < 3; k++) t.endpos[k] += pe.origin[k];
            total = t;
            total.ent = static_cast<int>(i);
        }
    }
    return total;
}

namespace {

struct Pm {
    const Collision& c;
    const std::vector<Collision::Physent>& ents;
    const Movevars& mv;
    bool dead;
    PmoveState& s;
    float frametime = 0;
    float forward[3]{}, right[3]{}, up[3]{};
    const PmoveCmd* cmd = nullptr;

    Collision::Trace move(const float* a, const float* b) const { return c.trace(ents, a, b); }
    int pointContents(const float* p) const { return c.pointContents(p); }
    bool testPosition(const float* p) const {
        for (const Collision::Physent& pe : ents) {
            float l[3] = {p[0] - pe.origin[0], p[1] - pe.origin[1], p[2] - pe.origin[2]};
            if (c.hull1Solid(pe.model, l)) return false;
        }
        return true;
    }

    static int clipVelocity(const float* in, const float* normal, float* out, float overbounce) {
        int blocked = 0;
        if (normal[2] > 0) blocked |= 1;
        if (!normal[2]) blocked |= 2;
        const float backoff = dot(in, normal) * overbounce;
        for (int i = 0; i < 3; i++) {
            out[i] = in[i] - normal[i] * backoff;
            if (out[i] > -kStopEpsilon && out[i] < kStopEpsilon) out[i] = 0;
        }
        return blocked;
    }

    int flyMove() {
        float original[3], primal[3], planes[5][3];
        copy(s.velocity, original);
        copy(s.velocity, primal);
        int numplanes = 0, blocked = 0;
        float timeLeft = frametime;
        for (int bump = 0; bump < 4; bump++) {
            float end[3];
            for (int i = 0; i < 3; i++) end[i] = s.origin[i] + timeLeft * s.velocity[i];
            const Collision::Trace t = move(s.origin, end);
            if (t.startsolid || t.allsolid) {  // entity is trapped in another solid
                s.velocity[0] = s.velocity[1] = s.velocity[2] = 0;
                return 3;
            }
            if (t.fraction > 0) {  // actually covered some distance
                copy(t.endpos, s.origin);
                numplanes = 0;
            }
            if (t.fraction == 1) break;  // moved the entire distance
            if (t.normal[2] > 0.7f) blocked |= 1;  // floor
            if (!t.normal[2]) blocked |= 2;        // step
            timeLeft -= timeLeft * t.fraction;
            if (numplanes >= 5) {  // this shouldn't really happen
                s.velocity[0] = s.velocity[1] = s.velocity[2] = 0;
                break;
            }
            copy(t.normal, planes[numplanes]);
            numplanes++;
            int i = 0;
            for (; i < numplanes; i++) {  // modify original_velocity so it parallels all of the clip planes
                clipVelocity(original, planes[i], s.velocity, 1);
                int j = 0;
                for (; j < numplanes; j++)
                    if (j != i && dot(s.velocity, planes[j]) < 0) break;  // not ok
                if (j == numplanes) break;
            }
            if (i == numplanes) {  // go along the crease
                if (numplanes != 2) {
                    s.velocity[0] = s.velocity[1] = s.velocity[2] = 0;
                    break;
                }
                const float* a = planes[0];
                const float* b = planes[1];
                const float dir[3] = {a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]};
                const float d = dot(dir, s.velocity);
                for (int k = 0; k < 3; k++) s.velocity[k] = dir[k] * d;
            }
            // if velocity is against the original velocity, stop dead to avoid tiny occilations in sloping corners
            if (dot(s.velocity, primal) <= 0) {
                s.velocity[0] = s.velocity[1] = s.velocity[2] = 0;
                break;
            }
        }
        if (s.waterjumptime) copy(primal, s.velocity);
        return blocked;
    }

    void groundMove() {
        s.velocity[2] = 0;
        if (!s.velocity[0] && !s.velocity[1] && !s.velocity[2]) return;
        float dest[3] = {s.origin[0] + frametime * s.velocity[0], s.origin[1] + frametime * s.velocity[1], s.origin[2]};
        Collision::Trace t = move(s.origin, dest);  // first try moving directly to the next spot
        if (t.fraction == 1) {
            copy(t.endpos, s.origin);
            return;
        }
        float original[3], originalVel[3], down[3], downVel[3];  // try sliding forward both on ground and up 16 pixels
        copy(s.origin, original);
        copy(s.velocity, originalVel);
        flyMove();  // slide move
        copy(s.origin, down);
        copy(s.velocity, downVel);
        copy(original, s.origin);
        copy(originalVel, s.velocity);
        copy(s.origin, dest);  // move up a stair height
        dest[2] += kStepSize;
        t = move(s.origin, dest);
        if (!t.startsolid && !t.allsolid) copy(t.endpos, s.origin);
        flyMove();  // slide move
        copy(s.origin, dest);  // press down the stepheight
        dest[2] -= kStepSize;
        t = move(s.origin, dest);
        bool useDown = t.normal[2] < 0.7f;
        if (!useDown) {
            if (!t.startsolid && !t.allsolid) copy(t.endpos, s.origin);
            const float downDist = (down[0] - original[0]) * (down[0] - original[0]) + (down[1] - original[1]) * (down[1] - original[1]);
            const float upDist = (s.origin[0] - original[0]) * (s.origin[0] - original[0]) +
                                 (s.origin[1] - original[1]) * (s.origin[1] - original[1]);
            useDown = downDist > upDist;
        }
        if (useDown) {
            copy(down, s.origin);
            copy(downVel, s.velocity);
        } else {
            s.velocity[2] = downVel[2];  // copy z value from slide move
        }
    }

    void friction() {
        if (s.waterjumptime) return;
        const float speed = std::sqrt(dot(s.velocity, s.velocity));
        if (speed < 1) {
            s.velocity[0] = s.velocity[1] = 0;
            return;
        }
        float fr = mv.friction;
        if (s.onground) {  // if the leading edge is over a dropoff, increase friction
            float start[3], stop[3];
            for (int i = 0; i < 2; i++) start[i] = stop[i] = s.origin[i] + s.velocity[i] / speed * 16;
            start[2] = s.origin[2] + kPlayerMins[2];
            stop[2] = start[2] - 34;
            if (move(start, stop).fraction == 1) fr *= 2;
        }
        float drop = 0;
        if (s.waterlevel >= 2) drop += speed * mv.waterfriction * s.waterlevel * frametime;  // apply water friction
        else if (s.onground) drop += (speed < mv.stopspeed ? mv.stopspeed : speed) * fr * frametime;  // apply ground friction
        float ns = speed - drop;
        if (ns < 0) ns = 0;
        ns /= speed;
        for (float& v : s.velocity) v *= ns;
    }

    void accelerate(const float* wishdir, float wishspeed, float accel) {
        if (dead || s.waterjumptime) return;
        const float add = wishspeed - dot(s.velocity, wishdir);
        if (add <= 0) return;
        float a = accel * frametime * wishspeed;
        if (a > add) a = add;
        for (int i = 0; i < 3; i++) s.velocity[i] += a * wishdir[i];
    }

    void airAccelerate(const float* wishdir, float wishspeed, float accel) {
        if (dead || s.waterjumptime) return;
        const float add = (wishspeed > 30 ? 30 : wishspeed) - dot(s.velocity, wishdir);
        if (add <= 0) return;
        float a = accel * wishspeed * frametime;
        if (a > add) a = add;
        for (int i = 0; i < 3; i++) s.velocity[i] += a * wishdir[i];
    }

    void waterMove() {
        float wishvel[3];
        for (int i = 0; i < 3; i++) wishvel[i] = forward[i] * cmd->forward + right[i] * cmd->side;
        if (!cmd->forward && !cmd->side && !cmd->up) wishvel[2] -= 60;  // drift towards bottom
        else wishvel[2] += cmd->up;
        float wishdir[3];
        copy(wishvel, wishdir);
        float wishspeed = normalize(wishdir);
        if (wishspeed > mv.maxspeed) wishspeed = mv.maxspeed;
        wishspeed *= 0.7f;
        accelerate(wishdir, wishspeed, mv.wateraccelerate);  // water acceleration
        float dest[3], start[3];  // assume it is a stair or a slope, so press down from stepheight above
        for (int i = 0; i < 3; i++) dest[i] = s.origin[i] + frametime * s.velocity[i];
        copy(dest, start);
        start[2] += kStepSize + 1;
        const Collision::Trace t = move(start, dest);
        if (!t.startsolid && !t.allsolid) {  // walked up the step
            copy(t.endpos, s.origin);
            return;
        }
        flyMove();
    }

    void airMove() {
        float f[3] = {forward[0], forward[1], 0}, r[3] = {right[0], right[1], 0};
        normalize(f);
        normalize(r);
        float wishdir[3] = {f[0] * cmd->forward + r[0] * cmd->side, f[1] * cmd->forward + r[1] * cmd->side, 0};
        float wishspeed = normalize(wishdir);
        if (wishspeed > mv.maxspeed) wishspeed = mv.maxspeed;  // clamp to server defined max speed
        if (s.onground) {
            s.velocity[2] = 0;
            accelerate(wishdir, wishspeed, mv.accelerate);
            s.velocity[2] -= mv.entgravity * mv.gravity * frametime;
            groundMove();
        } else {  // not on ground, so little effect on velocity
            airAccelerate(wishdir, wishspeed, mv.accelerate);
            s.velocity[2] -= mv.entgravity * mv.gravity * frametime;  // add gravity
            flyMove();
        }
    }

    void categorizePosition() {
        float point[3] = {s.origin[0], s.origin[1], s.origin[2] - 1};  // if the player hull point one unit down is solid, on ground
        if (s.velocity[2] > 180) {
            s.onground = false;
            s.ground = -1;
        } else {
            const Collision::Trace t = move(s.origin, point);
            s.onground = t.normal[2] >= 0.7f && t.fraction < 1;
            s.ground = s.onground ? t.ent : -1;
            if (s.onground) {
                s.waterjumptime = 0;
                if (!t.startsolid && !t.allsolid) copy(t.endpos, s.origin);
            }
        }
        s.waterlevel = 0;  // get waterlevel
        s.watertype = kContentsEmpty;
        point[2] = s.origin[2] + kPlayerMins[2] + 1;
        int cont = pointContents(point);
        if (cont <= kContentsWater) {
            s.watertype = cont;
            s.waterlevel = 1;
            point[2] = s.origin[2] + (kPlayerMins[2] + kPlayerMaxs[2]) * 0.5f;
            if (pointContents(point) <= kContentsWater) {
                s.waterlevel = 2;
                point[2] = s.origin[2] + 22;
                if (pointContents(point) <= kContentsWater) s.waterlevel = 3;
            }
        }
    }

    void jumpButton() {
        if (dead) {
            s.jumpHeld = true;  // don't jump again until released
            return;
        }
        if (s.waterjumptime) {
            s.waterjumptime -= frametime;
            if (s.waterjumptime < 0) s.waterjumptime = 0;
            return;
        }
        if (s.waterlevel >= 2) {  // swimming, not jumping
            s.onground = false;
            s.velocity[2] = s.watertype == kContentsWater ? 100 : s.watertype == kContentsSlime ? 80 : 50;
            return;
        }
        if (!s.onground || s.jumpHeld) return;  // in air, or don't pogo stick
        s.onground = false;
        s.velocity[2] += 270;
        s.jumpHeld = true;
    }

    void checkWaterJump() {
        if (s.waterjumptime || s.velocity[2] < -180) return;  // don't hop out if we just jumped in
        float flat[3] = {forward[0], forward[1], 0};
        normalize(flat);
        float spot[3] = {s.origin[0] + 24 * flat[0], s.origin[1] + 24 * flat[1], s.origin[2] + 8};
        if (pointContents(spot) != kContentsSolid) return;
        spot[2] += 24;
        if (pointContents(spot) != kContentsEmpty) return;
        for (int i = 0; i < 2; i++) s.velocity[i] = 50 * flat[i];  // jump out of water
        s.velocity[2] = 310;
        s.waterjumptime = 2;  // safety net
        s.jumpHeld = true;    // don't jump again until released
    }

    void nudgePosition() {  // if pmove.origin is in a solid position, try nudging slightly on all axis to allow for the cut precision of the net coordinates
        float base[3];
        copy(s.origin, base);
        for (int i = 0; i < 3; i++) base[i] = static_cast<float>(static_cast<int>(base[i] * 8)) * 0.125f;
        static const float sign[3] = {0, -1, 1};
        for (int z = 0; z <= 2; z++)
            for (int x = 0; x <= 2; x++)
                for (int y = 0; y <= 2; y++) {
                    s.origin[0] = base[0] + sign[x] * 0.125f;
                    s.origin[1] = base[1] + sign[y] * 0.125f;
                    s.origin[2] = base[2] + sign[z] * 0.125f;
                    if (testPosition(s.origin)) return;
                }
        copy(base, s.origin);
    }

    void run(const PmoveCmd& c) {
        cmd = &c;
        frametime = c.msec * 0.001f;
        const float d = 3.14159265358979f / 180;
        const float sp = std::sin(c.angles[0] * d), cp = std::cos(c.angles[0] * d), sy = std::sin(c.angles[1] * d),
                    cy = std::cos(c.angles[1] * d), sr = std::sin(c.angles[2] * d), cr = std::cos(c.angles[2] * d);
        forward[0] = cp * cy; forward[1] = cp * sy; forward[2] = -sp;
        right[0] = -sr * sp * cy + cr * sy; right[1] = -sr * sp * sy - cr * cy; right[2] = -sr * cp;
        up[0] = cr * sp * cy + sr * sy; up[1] = cr * sp * sy - sr * cy; up[2] = cr * cp;
        nudgePosition();
        categorizePosition();
        if (s.waterlevel == 2) checkWaterJump();
        if (s.velocity[2] < 0) s.waterjumptime = 0;
        if (c.buttons & kButtonJump) jumpButton();
        else s.jumpHeld = false;
        friction();
        if (s.waterlevel >= 2) waterMove();
        else airMove();
        categorizePosition();  // set onground, watertype, and waterlevel for final spot
    }
};

}  // namespace

void playerMove(const Collision& c, const std::vector<Collision::Physent>& ents, const Movevars& mv, bool dead,
                const PmoveCmd& cmd, PmoveState& s) {
    if (cmd.msec > 50) {  // CL_PredictUsercmd: split up very long moves
        PmoveCmd half = cmd;
        half.msec = std::floor(cmd.msec / 2);
        playerMove(c, ents, mv, dead, half, s);
        half.msec = cmd.msec - half.msec;
        playerMove(c, ents, mv, dead, half, s);
        return;
    }
    Pm{c, ents, mv, dead, s}.run(cmd);
}

}  // namespace qw
