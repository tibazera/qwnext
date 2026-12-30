// Port of MVDSV's pmove.c, pmovetst.c and hull traces (id Software, with ZQuake's changes, GPLv2+): the replay must end where
// the server does. See docs/modulos/client.md, "Predição".
#include "world/pmove.h"

#include <algorithm>
#include <cmath>
#include <cstring>

namespace qw {

namespace {

constexpr float kDistEpsilon = 0.03125f;
constexpr float kStepSize = 18;
constexpr float kReach = 34;  // no player touches a model from farther than this
constexpr float kStopEpsilon = 0.1f;
constexpr double kMinStepNormal = 0.7;  // roughly 45 degrees
constexpr float kJumpFix = -0.1f;        // MAX_JUMPFIX_DOTPRODUCT
constexpr float kFlyFriction = 4;
enum { kBlockedFloor = 1, kBlockedStep = 2, kBlockedOther = 4 };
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

// Whether every walk down from any node ends soon: a map can come from any server.
template <class Nodes>
bool ends(const Nodes& h) {
    std::vector<int> parents(h.size()), depth(h.size()), open;
    for (const auto& n : h) for (int c : n.child) if (c >= 0) parents[static_cast<size_t>(c)]++;
    for (size_t i = 0; i < h.size(); i++) if (!parents[i]) open.push_back(static_cast<int>(i));
    for (size_t k = 0; k < open.size(); k++)
        for (int c : h[static_cast<size_t>(open[k])].child)
            if (c >= 0) {
                depth[static_cast<size_t>(c)] = std::max(depth[static_cast<size_t>(c)], depth[static_cast<size_t>(open[k])] + 1);
                if (!--parents[static_cast<size_t>(c)]) open.push_back(c);
            }
    return open.size() == h.size() && std::all_of(depth.begin(), depth.end(), [](int d) { return d < 2048; });
}

}  // namespace

std::optional<Collision> Collision::load(const std::vector<uint8_t>& b) {
    if (b.size() < 4 + 15 * 8) return std::nullopt;
    const bool bsp2 = std::memcmp(b.data(), "BSP2", 4) == 0, psb = std::memcmp(b.data(), "2PSB", 4) == 0, wide = bsp2 || psb;
    if (!wide && s32(b, 0) != 29) return std::nullopt;
    const size_t nodeSize = bsp2 ? 44 : psb ? 32 : 24, clipSize = wide ? 12 : 8, leafSize = bsp2 ? 44 : psb ? 32 : 28;
    struct L { size_t ofs, n; };
    auto lump = [&](int i, size_t size) -> std::optional<L> {
        const size_t ofs = static_cast<uint32_t>(s32(b, 4 + i * 8)), len = static_cast<uint32_t>(s32(b, 8 + i * 8));
        if (ofs > b.size() || len > b.size() - ofs) return std::nullopt;
        return L{ofs, len / size};
    };
    auto lp = lump(1, 20), ln = lump(5, nodeSize), lc = lump(9, clipSize), ll = lump(10, leafSize), lm = lump(14, 64);
    if (!lp || !ln || !lc || !ll || !lm || !lm->n || !ln->n || !ll->n) return std::nullopt;
    Collision c;
    for (size_t i = 0; i < lp->n; i++) {
        const size_t o = lp->ofs + i * 20;
        const int type = s32(b, o + 16);  // 0 to 2 are an axis, and used as an index
        c.planes_.push_back({{f32(b, o), f32(b, o + 4), f32(b, o + 8)}, f32(b, o + 12), type >= 0 && type < 3 ? type : 3});
    }
    auto planeOk = [&](int p) { return p >= 0 && static_cast<size_t>(p) < c.planes_.size(); };
    auto node = [&](size_t o, size_t count) {
        if (wide) return Node{s32(b, o), {s32(b, o + 4), s32(b, o + 8)}};
        auto child = [&](size_t at) {  // up to 65535 nodes fit: a number past the last one is a negative
            const int c = static_cast<uint16_t>(s16(b, at));
            return static_cast<size_t>(c) >= count ? c - 65536 : c;
        };
        return Node{s32(b, o), {child(o + 4), child(o + 6)}};
    };
    // Hull 0 (Mod_MakeHull0): node children, with leaves replaced by their contents.
    for (size_t i = 0; i < ln->n; i++) {
        Node nd = node(ln->ofs + i * nodeSize, ln->n);
        if (!planeOk(nd.plane)) return std::nullopt;
        auto& loud = c.ambient_.emplace_back();
        for (int& ch : nd.child) {
            if (ch >= 0) { if (static_cast<size_t>(ch) >= ln->n) return std::nullopt; continue; }
            const size_t leaf = static_cast<size_t>(-1 - ch);
            if (leaf >= ll->n) return std::nullopt;
            std::memcpy(loud[static_cast<size_t>(&ch - nd.child)].data(), b.data() + ll->ofs + (leaf + 1) * leafSize - 4, 4);  // the last field
            ch = s32(b, ll->ofs + leaf * leafSize);
            if (ch >= 0 || ch < -14) return std::nullopt;
        }
        c.hull0_.push_back(nd);
    }
    for (size_t i = 0; i < lc->n; i++) {
        const Node nd = node(lc->ofs + i * clipSize, lc->n);
        if (!planeOk(nd.plane)) return std::nullopt;
        for (int ch : nd.child)
            if (ch >= 0 ? static_cast<size_t>(ch) >= lc->n : ch < -14) return std::nullopt;
        c.clip_.push_back(nd);
    }
    for (size_t i = 0; i < lm->n; i++) {
        const size_t o = lm->ofs + i * 64;
        std::array<float, 6> box;  // grown by the player who runs into it, and a bit
        for (size_t k = 0; k < 3; k++) { box[k] = f32(b, o + k * 4) - kReach; box[k + 3] = f32(b, o + 12 + k * 4) + kReach; }
        c.bounds_.push_back(box);
        const int h0 = s32(b, o + 36), h1 = s32(b, o + 40);
        const bool ok0 = h0 >= 0 && static_cast<size_t>(h0) < c.hull0_.size();
        if (i == 0 && !ok0) return std::nullopt;
        // An empty hull is a model that lets everything through (-1 = empty contents, like a leaf).
        c.heads0_.push_back(ok0 ? h0 : kContentsEmpty);
        c.heads_.push_back(h1 >= 0 && static_cast<size_t>(h1) < c.clip_.size() ? h1 : kContentsEmpty);
    }
    if (!ends(c.hull0_) || !ends(c.clip_)) return std::nullopt;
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
    while (num >= 0) {
        const Plane& pl = planes_[h[num].plane];
        const float d = (pl.type < 3 ? p[pl.type] : dot(pl.n, p)) - pl.d;
        num = h[num].child[d < 0 ? 1 : 0];
    }
    return num;
}

bool Collision::bounds(int model, float mins[3], float maxs[3]) const {
    if (model < 0 || static_cast<size_t>(model) >= bounds_.size()) return false;
    for (size_t k = 0; k < 3; k++) {
        mins[k] = bounds_[static_cast<size_t>(model)][k] + kReach;
        maxs[k] = bounds_[static_cast<size_t>(model)][k + 3] - kReach;
    }
    return true;
}

std::array<uint8_t, 4> Collision::ambient(const float p[3]) const {
    for (int num = heads0_[0];;) {
        const Node& nd = hull0_[static_cast<size_t>(num)];
        const Plane& pl = planes_[static_cast<size_t>(nd.plane)];
        const size_t side = p[0] * pl.n[0] + p[1] * pl.n[1] + p[2] * pl.n[2] < pl.d;
        if (nd.child[side] < 0) return ambient_[static_cast<size_t>(num)][side];
        num = nd.child[side];
    }
}
int Collision::pointContents(const float p[3]) const { return contents(hull0_, heads0_[0], p); }

int Collision::pointContents(const std::vector<Physent>& ents, const float p[3]) const {
    int found = kContentsEmpty;
    for (const Physent& pe : ents) {
        if (pe.model < 0 || static_cast<size_t>(pe.model) >= heads0_.size()) continue;
        const float l[3] = {p[0] - pe.origin[0], p[1] - pe.origin[1], p[2] - pe.origin[2]};
        const int is = contents(hull0_, heads0_[pe.model], l);
        if (is == kContentsSolid) return is;
        if (found == kContentsEmpty) found = is;
    }
    return found;
}

bool Collision::hull1Solid(int model, const float p[3]) const {
    if (model == kPlayerBox) return contents(clip_, box_, p) == kContentsSolid;
    if (model < 0 || static_cast<size_t>(model) >= heads_.size()) return false;
    return contents(clip_, heads_[model], p) == kContentsSolid;
}

// RecursiveHullTrace (cmodel.c): the first way from open space into solid.
Collision::Hit Collision::walk(const std::vector<Node>& h, int num, float p1f, float p2f, const float p1[3], const float p2[3], Walk& w) const {
    float t1 = 0, t2 = 0;
    for (; num >= 0; num = h[num].child[t1 < 0]) {
        const Plane& pl = planes_[h[num].plane];
        t1 = (pl.type < 3 ? p1[pl.type] : dot(pl.n, p1)) - pl.d;
        t2 = (pl.type < 3 ? p2[pl.type] : dot(pl.n, p2)) - pl.d;
        if ((t1 < 0) != (t2 < 0)) break;
    }
    if (num < 0) {
        if (++w.leaves > 1 << 16) return Hit::Blocked;  // no real map gets near; one made to hang the client does
        if (num != kContentsSolid) { w.open = true; return Hit::Empty; }
        if (w.leaves == 1) w.t.startsolid = true;
        return Hit::Solid;
    }
    auto between = [&](float frac, float mid[3]) {
        frac = std::clamp(frac, 0.0f, 1.0f);
        for (int i = 0; i < 3; i++) mid[i] = p1[i] + frac * (p2[i] - p1[i]);
        return p1f + (p2f - p1f) * frac;
    };
    float mid[3];
    const float midf = between(t1 / (t1 - t2), mid);
    const int near = t1 < t2;
    const Hit before = walk(h, h[num].child[near], p1f, midf, p1, mid, w);
    if (before == Hit::Blocked || (before == Hit::Solid && w.open)) return before;  // started in solid: allowed out
    const Hit after = walk(h, h[num].child[1 - near], midf, p2f, mid, p2, w);
    if (after != Hit::Solid || before != Hit::Empty) return after;
    const Plane& pl = planes_[h[num].plane];  // open here, solid there: the impact, a bit on the near side
    for (int i = 0; i < 3; i++) w.t.normal[i] = near ? -pl.n[i] : pl.n[i];
    w.t.fraction = between((near ? t1 + kDistEpsilon : t1 - kDistEpsilon) / (t1 - t2), w.t.endpos);
    return Hit::Blocked;
}

Collision::Trace Collision::trace(const std::vector<Physent>& ents, const float start[3], const float end[3]) const {
    return sweep(clip_, heads_, box_, ents, start, end);
}

Collision::Trace Collision::traceLine(const std::vector<Physent>& ents, const float start[3], const float end[3]) const {
    return sweep(hull0_, heads0_, kContentsEmpty, ents, start, end);  // players do not stop a line
}

// PM_PlayerTrace: the nearest stop over all physents.
Collision::Trace Collision::sweep(const std::vector<Node>& h, const std::vector<int>& heads, int box, const std::vector<Physent>& ents,
                                  const float start[3], const float end[3]) const {
    Trace total;
    copy(end, total.endpos);
    for (size_t i = 0; i < ents.size(); i++) {
        const Physent& pe = ents[i];
        if (pe.model != kPlayerBox && (pe.model < 0 || static_cast<size_t>(pe.model) >= heads.size())) continue;
        if (pe.model > 0) {  // far from the way: a hub has dozens of doors and lifts
            const std::array<float, 6>& near = bounds_[static_cast<size_t>(pe.model)];
            bool away = false;
            for (size_t k = 0; k < 3; k++)
                away |= std::max(start[k], end[k]) - pe.origin[k] < near[k] || std::min(start[k], end[k]) - pe.origin[k] > near[k + 3];
            if (away) continue;
        }
        const int head = pe.model == kPlayerBox ? box : heads[pe.model];
        float s[3], e[3];
        for (int k = 0; k < 3; k++) { s[k] = start[k] - pe.origin[k]; e[k] = end[k] - pe.origin[k]; }
        Walk w;
        Trace& t = w.t;
        copy(e, t.endpos);
        if (walk(h, head, 0, 1, s, e, w) == Hit::Solid) {
            t.startsolid = t.allsolid = true;
            copy(s, t.endpos);
        }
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
    const PmoveCmd& cmd;
    PmoveState& s;
    float frametime = cmd.msec * 0.001f;
    float forward[3]{}, right[3]{};
    float floor[3]{0, 0, 1};  // groundnormal: the plane stood on

    Collision::Trace move(const float* a, const float* b) const { return c.trace(ents, a, b); }
    bool testPosition(const float* p) const {
        for (const Collision::Physent& pe : ents) {
            float l[3] = {p[0] - pe.origin[0], p[1] - pe.origin[1], p[2] - pe.origin[2]};
            if (c.hull1Solid(pe.model, l)) return false;
        }
        return true;
    }

    static void clipVelocity(const float* in, const float* normal, float* out) {
        const float backoff = dot(in, normal);
        for (int i = 0; i < 3; i++) {
            out[i] = in[i] - normal[i] * backoff;
            if (out[i] > -kStopEpsilon && out[i] < kStopEpsilon) out[i] = 0;
        }
    }
    void stop() { s.velocity[0] = s.velocity[1] = s.velocity[2] = 0; }

    int slideMove() {  // slides along up to 5 planes; returns what it ran into
        float original[3], primal[3], planes[5][3];
        copy(s.velocity, original);
        copy(s.velocity, primal);
        int numplanes = 0, blocked = 0;
        float timeLeft = frametime;
        for (int bump = 0; bump < 4; bump++) {
            float end[3];
            for (int i = 0; i < 3; i++) end[i] = s.origin[i] + timeLeft * s.velocity[i];
            const Collision::Trace t = move(s.origin, end);
            if (t.startsolid || t.allsolid) {  // trapped in another solid
                stop();
                return kBlockedFloor | kBlockedStep;
            }
            if (t.fraction > 0) {  // actually covered some distance
                copy(t.endpos, s.origin);
                numplanes = 0;
            }
            if (t.fraction == 1) break;  // moved the entire distance
            blocked |= t.normal[2] >= kMinStepNormal ? kBlockedFloor : !t.normal[2] ? kBlockedStep : kBlockedOther;
            timeLeft -= timeLeft * t.fraction;
            if (numplanes >= 5) {  // this shouldn't really happen
                stop();
                break;
            }
            copy(t.normal, planes[numplanes]);
            numplanes++;
            int i = 0;
            for (; i < numplanes; i++) {  // modify original_velocity so it parallels all of the clip planes
                clipVelocity(original, planes[i], s.velocity);
                int j = 0;
                for (; j < numplanes; j++)
                    if (j != i && dot(s.velocity, planes[j]) < 0) break;  // not ok
                if (j == numplanes) break;
            }
            if (i == numplanes) {  // go along the crease
                if (numplanes != 2) {
                    stop();
                    break;
                }
                const float* a = planes[0];
                const float* b = planes[1];
                const float dir[3] = {a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]};
                const float d = dot(dir, s.velocity);
                for (int k = 0; k < 3; k++) s.velocity[k] = dir[k] * d;
            }
            if (dot(s.velocity, primal) <= 0) {  // turned back: stop dead, or it would tremble in sloping corners
                stop();
                break;
            }
        }
        if (s.waterjumptime) copy(primal, s.velocity);
        return blocked;
    }

    int stepSlideMove(bool inAir) {  // tries what is in the way as a step too, and keeps the move that goes farther
        float original[3], originalVel[3], down[3], downVel[3], dest[3];
        copy(s.origin, original);
        copy(s.velocity, originalVel);
        const int blocked = slideMove();
        if (!blocked) return 0;
        float step = kStepSize;
        if (inAir) {  // only what is a step: solid ground below
            if (!(blocked & kBlockedStep)) return blocked;
            const float* org = originalVel[2] < 0 ? s.origin : original;
            copy(org, dest);
            dest[2] -= kStepSize;
            const Collision::Trace t = move(org, dest);
            if (t.fraction == 1 || t.normal[2] < kMinStepNormal) return blocked;
            step = kStepSize - (org[2] - t.endpos[2]);  // or it would climb steps higher than kStepSize
        }
        copy(s.origin, down);
        copy(s.velocity, downVel);
        copy(original, s.origin);
        copy(originalVel, s.velocity);
        copy(s.origin, dest);  // move up a stair height
        dest[2] += step;
        Collision::Trace t = move(s.origin, dest);
        if (!t.startsolid && !t.allsolid) copy(t.endpos, s.origin);
        if (inAir && originalVel[2] < 0) s.velocity[2] = 0;
        slideMove();
        copy(s.origin, dest);  // press down the stepheight
        dest[2] -= step;
        t = move(s.origin, dest);
        const bool steep = t.fraction != 1 && t.normal[2] < kMinStepNormal;
        if (!steep && !t.startsolid && !t.allsolid) copy(t.endpos, s.origin);
        auto far = [&](const float* p) {
            return (p[0] - original[0]) * (p[0] - original[0]) + (p[1] - original[1]) * (p[1] - original[1]);
        };
        if (steep || s.origin[2] < original[2] || far(down) >= far(s.origin)) {
            copy(down, s.origin);
            copy(downVel, s.velocity);
            return blocked;
        }
        s.velocity[2] = downVel[2];  // copy z value from slide move
        if (!s.onground && s.waterlevel < 2 && (blocked & kBlockedStep)) {  // pm_airstep: 16 units up cost 16% of the speed
            const float scale = 1 - 0.01f * (s.origin[2] - original[2]);
            s.velocity[0] *= scale;
            s.velocity[1] *= scale;
        }
        return blocked;
    }

    void friction() {
        if (s.waterjumptime) return;
        const float speed = std::sqrt(dot(s.velocity, s.velocity));
        if (speed < 1) {
            s.velocity[0] = s.velocity[1] = 0;
            if (s.type == PmType::Fly) s.velocity[2] = 0;
            return;
        }
        float drop;
        if (s.waterlevel >= 2) {
            drop = speed * mv.waterfriction * static_cast<float>(s.waterlevel) * frametime;
        } else if (s.type == PmType::Fly) {
            drop = speed * kFlyFriction * frametime;
        } else if (s.onground) {
            float fr = mv.friction, start[3], end[3];
            for (int i = 0; i < 2; i++) start[i] = end[i] = s.origin[i] + s.velocity[i] / speed * 16;
            start[2] = s.origin[2] + kPlayerMins[2];
            end[2] = start[2] - 34;
            if (move(start, end).fraction == 1) fr *= 2;  // the leading edge is over a dropoff
            drop = std::max(speed, mv.stopspeed) * fr * frametime;
        } else {
            return;  // in the air
        }
        const float keep = std::max(speed - drop, 0.0f) / speed;
        for (float& v : s.velocity) v *= keep;
    }

    void accelerate(const float* wishdir, float wishspeed, float accel) {
        if (s.type == PmType::Dead || s.waterjumptime) return;
        const float add = wishspeed - dot(s.velocity, wishdir);
        if (add <= 0) return;
        const float a = std::min(accel * frametime * wishspeed, add);
        for (int i = 0; i < 3; i++) s.velocity[i] += a * wishdir[i];
    }

    void airAccelerate(const float* wishdir, float wishspeed, float accel) {
        if (s.type == PmType::Dead || s.waterjumptime) return;
        const float before = std::hypot(s.velocity[0], s.velocity[1]);
        const float add = std::min(wishspeed, 30.0f) - dot(s.velocity, wishdir);
        if (add <= 0) return;
        const float a = std::min(accel * wishspeed * frametime, add);
        for (int i = 0; i < 3; i++) s.velocity[i] += a * wishdir[i];
        const float after = std::hypot(s.velocity[0], s.velocity[1]), cap = mv.maxspeed * mv.bunnyspeedcap;
        if (mv.bunnyspeedcap > 0 && after > before && after > cap) {
            const float keep = std::max(before, cap) / after;
            s.velocity[0] *= keep;
            s.velocity[1] *= keep;
        }
    }

    // The way the player asks to go, in three dimensions, and how fast (no more than the server's maximum).
    float wish(float dir[3]) const {
        for (int i = 0; i < 3; i++) dir[i] = forward[i] * cmd.forward + right[i] * cmd.side;
        if (s.type != PmType::Fly && !cmd.forward && !cmd.side && !cmd.up) dir[2] -= 60;  // drift towards bottom
        else dir[2] += cmd.up;
        return std::min(normalize(dir), mv.maxspeed);
    }

    void waterMove() {
        float dir[3];
        const float speed = wish(dir) * 0.7f;
        accelerate(dir, speed, mv.wateraccelerate);
        stepSlideMove(false);
    }

    void flyMove() {
        float dir[3];
        const float speed = wish(dir);
        accelerate(dir, speed, mv.accelerate);
        stepSlideMove(false);
    }

    void airMove() {
        forward[2] = right[2] = 0;
        normalize(forward);
        normalize(right);
        float wishdir[3] = {forward[0] * cmd.forward + right[0] * cmd.side, forward[1] * cmd.forward + right[1] * cmd.side, 0};
        const float wishspeed = std::min(normalize(wishdir), mv.maxspeed);
        const float fall = mv.entgravity * mv.gravity * frametime;
        if (s.onground) {
            s.velocity[2] = mv.slidefix ? std::min(s.velocity[2], 0.0f) : 0;
            accelerate(wishdir, wishspeed, mv.accelerate);
            if (mv.slidefix) s.velocity[2] -= fall;
            if (!s.velocity[0] && !s.velocity[1]) s.velocity[2] = 0;
            else stepSlideMove(false);
            return;
        }
        airAccelerate(wishdir, wishspeed, mv.accelerate);  // not on ground, so little effect on velocity
        s.velocity[2] -= fall;
        const int blocked = mv.airstep ? stepSlideMove(true) : slideMove();
        if (mv.pground && (blocked & kBlockedFloor)) s.onground = true;
    }

    // ponytail: pm_rampjump's own floor normals (a file beside the map) are not read; the plain plane is used
    void categorizePosition() {
        Collision::Trace t;
        const float under[3] = {s.origin[0], s.origin[1], s.origin[2] - 1};  // on ground if one unit down is solid
        if (s.velocity[2] > 180) {
            s.onground = false;
        } else if (!mv.pground || s.onground) {
            t = move(s.origin, under);
            s.onground = t.fraction < 1 && t.normal[2] >= kMinStepNormal;
            if (s.onground) {
                copy(t.normal, floor);
                s.waterjumptime = 0;
            }
        }
        s.ground = s.onground ? t.ent : -1;
        s.waterlevel = 0;
        s.watertype = kContentsEmpty;
        const float heights[3] = {kPlayerMins[2] + 1, (kPlayerMins[2] + kPlayerMaxs[2]) * 0.5f, 22};  // feet, waist, eyes
        for (float h : heights) {
            const float at[3] = {s.origin[0], s.origin[1], s.origin[2] + h};
            const int is = c.pointContents(at);
            if (is > kContentsWater) break;
            if (!s.waterlevel++) s.watertype = is;
        }
        // snap to the ground, or a jump would go higher than it should
        if (!mv.pground && s.onground && s.type != PmType::Fly && s.waterlevel < 2 && !t.startsolid && !t.allsolid) copy(t.endpos, s.origin);
    }

    void checkJump() {
        if (s.type == PmType::Fly) return;
        if (s.type == PmType::Dead) {
            s.jumpHeld = true;  // don't jump on respawn
            return;
        }
        if (!(cmd.buttons & kButtonJump)) {
            s.jumpHeld = false;
            return;
        }
        if (s.waterjumptime) return;
        if (s.waterlevel >= 2) {  // swimming, not jumping
            s.onground = false;
            s.velocity[2] = s.watertype == kContentsWater ? 100.0f : s.watertype == kContentsSlime ? 80.0f : 50.0f;
            return;
        }
        if (!s.onground || s.jumpHeld) return;  // in the air (the button may stay down until it lands), or no pogo stick
        // still falling into the floor: that speed must not be taken from the jump
        if (!mv.pground && (mv.rampjump || s.velocity[2] < 0) && dot(s.velocity, floor) < kJumpFix) clipVelocity(s.velocity, floor, s.velocity);
        s.onground = false;
        s.velocity[2] += 270;
        const float kt = std::min(mv.ktjump, 1.0f);
        if (kt > 0 && s.velocity[2] < 270) s.velocity[2] = s.velocity[2] * (1 - kt) + 270 * kt;
        s.jumpHeld = true;  // don't jump again until released
    }

    void checkWaterJump() {
        if (s.waterjumptime || s.velocity[2] < -180) return;  // don't hop out if we just jumped in
        float flat[3] = {forward[0], forward[1], 0};
        normalize(flat);
        float spot[3] = {s.origin[0] + 24 * flat[0], s.origin[1] + 24 * flat[1], s.origin[2] + 8};
        if (c.pointContents(ents, spot) != kContentsSolid) return;
        spot[2] += 24;
        if (c.pointContents(ents, spot) != kContentsEmpty) return;
        for (int i = 0; i < 2; i++) s.velocity[i] = 50 * flat[i];  // jump out of water
        s.velocity[2] = 310;
        s.waterjumptime = 2;  // safety net
        s.jumpHeld = true;    // don't jump again until released
    }

    void nudgePosition() {  // in solid (the network cuts coordinates to 1/8): try a little to each side
        float base[3];
        copy(s.origin, base);
        static const float sign[3] = {0, -0.125f, 0.125f};
        for (float z : sign)
            for (float y : sign)
                for (float x : sign) {
                    s.origin[0] = base[0] + x;
                    s.origin[1] = base[1] + y;
                    s.origin[2] = base[2] + z;
                    if (testPosition(s.origin)) return;
                }
        s.origin[0] = base[0];
        s.origin[1] = base[1];
        for (int z = 1; z <= 18; z++) {  // some maps spawn the player several units into the ground
            s.origin[2] = base[2] + static_cast<float>(z);
            if (testPosition(s.origin)) return;
        }
        copy(base, s.origin);
    }

    void run() {
        if (s.type == PmType::None) {
            categorizePosition();
            return;
        }
        const float d = 3.14159265358979f / 180;
        const float sp = std::sin(cmd.angles[0] * d), cp = std::cos(cmd.angles[0] * d), sy = std::sin(cmd.angles[1] * d),
                    cy = std::cos(cmd.angles[1] * d), sr = std::sin(cmd.angles[2] * d), cr = std::cos(cmd.angles[2] * d);
        forward[0] = cp * cy; forward[1] = cp * sy; forward[2] = -sp;
        right[0] = -sr * sp * cy + cr * sy; right[1] = -sr * sp * sy - cr * cy; right[2] = -sr * cp;
        nudgePosition();
        categorizePosition();
        if (s.waterlevel == 2 && s.type != PmType::Fly) checkWaterJump();
        if (s.velocity[2] < 0 || s.type == PmType::Dead) s.waterjumptime = 0;
        s.waterjumptime = std::max(s.waterjumptime - frametime, 0.0f);
        checkJump();
        friction();
        if (s.waterlevel >= 2) waterMove();
        else if (s.type == PmType::Fly) flyMove();
        else airMove();
        categorizePosition();  // for the final spot
        if (!mv.pground && s.onground && s.velocity[2] < -300 && dot(s.velocity, floor) < kJumpFix)
            clipVelocity(s.velocity, floor, s.velocity);  // a hard landing counts once
    }
};

}  // namespace

void playerMove(const Collision& c, const std::vector<Collision::Physent>& ents, const Movevars& mv, const PmoveCmd& cmd, PmoveState& s) {
    if (cmd.msec > 50) {  // CL_PredictUsercmd: split up very long moves
        PmoveCmd half = cmd;
        half.msec = cmd.msec / 2;
        playerMove(c, ents, mv, half, s);
        playerMove(c, ents, mv, half, s);
        return;
    }
    Pm{c, ents, mv, cmd, s}.run();
}

void spectatorMove(const Movevars& mv, const PmoveCmd& cmd, float origin[3], float velocity[3]) {
    const float dt = cmd.msec * 0.001f, r = 3.14159265f / 180, p = cmd.angles[0] * r, y = cmd.angles[1] * r;
    if (const float speed = std::hypot(velocity[0], velocity[1], velocity[2]); speed < 1) velocity[0] = velocity[1] = velocity[2] = 0;
    else {
        const float left = std::max(0.0f, speed - std::max(speed, mv.stopspeed) * mv.friction * 1.5f * dt) / speed;
        for (int k = 0; k < 3; k++) velocity[k] *= left;
    }
    float wish[3] = {std::cos(p) * std::cos(y) * cmd.forward + std::sin(y) * cmd.side, std::cos(p) * std::sin(y) * cmd.forward - std::cos(y) * cmd.side,
                     -std::sin(p) * cmd.forward + cmd.up};
    if (const float want = std::hypot(wish[0], wish[1], wish[2]); want > 0) {
        for (float& w : wish) w /= want;
        const float top = std::min(want, mv.spectatormaxspeed);
        const float more = top - (velocity[0] * wish[0] + velocity[1] * wish[1] + velocity[2] * wish[2]);
        if (more > 0)
            for (int k = 0; k < 3; k++) velocity[k] += std::min(mv.accelerate * dt * top, more) * wish[k];
    }
    for (int k = 0; k < 3; k++) origin[k] += velocity[k] * dt;
}

}  // namespace qw
