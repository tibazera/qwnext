#include "client/ezpredict.h"

#include <algorithm>
#include <cmath>
#include <cstdarg>
#include <cstdio>
#include <cstring>

#include "render/camera.h"
#include "proto/msg.h"
#include "proto/protocol.h"

namespace qw {
namespace {

constexpr int kWeaponRecord = 4, kFlightRecord = 2, kStateRecord = 1;
constexpr int kLightning = 64, kForceOff = 255;
constexpr float kHead = 0.05f;  // KTX starts a projectile this far into its flight
constexpr float kNear = 0.02f;  // and it stops this much before what it hits

using Vec = std::array<float, 3>;
Vec add(const Vec& a, const Vec& b, float k = 1) { return {a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k}; }
float dot(const Vec& a, const Vec& b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }
float length(const Vec& a) { return std::sqrt(dot(a, a)); }

}  // namespace

// ---- the weapon

void WeaponSim::begin(WeaponState& s, const Usercmd& c, int index) const {
    const WeaponRules& w = rules[static_cast<size_t>(s.weapon)];
    const auto idle = [&] { s.think = 0; s.nextThink = 0; };
    if (index < 0 || static_cast<size_t>(index) >= w.steps.size()) return idle();
    const WeaponStep& a = w.steps[static_cast<size_t>(index)];
    const auto rest = [&](const WeaponStep& r) { idle(); if (r.frame >= 0) s.frame = r.frame; };
    if (index == 0 && a.has(WeaponStep::Default)) return rest(a);
    if (a.has(WeaponStep::Attack | WeaponStep::Branch) && (!(c.buttons & 1) || s.impulse)) {  // the button was let go
        if (static_cast<size_t>(a.other) < w.steps.size() && w.steps[static_cast<size_t>(a.other)].has(WeaponStep::Default)) return rest(w.steps[static_cast<size_t>(a.other)]);
        return idle();
    }
    if (effect && a.flags & (WeaponStep::Sound | WeaponStep::Projectile | WeaponStep::Beam)) effect(a, s);
    if (w.item == kLightning && a.has(WeaponStep::Attack | WeaponStep::Beam) && !a.has(WeaponStep::Branch)) s.frame = s.frame >= 4 ? 1 : s.frame + 1;
    else if (a.frame >= 0) s.frame = a.frame;
    else s.frame = s.frame + 1 > -a.frame ? 1 : s.frame + 1;  // a negative one goes round 1 to that
    if (a.has(WeaponStep::Attack)) s.attackFinished = s.time + (a.has(WeaponStep::Branch) && w.item == kLightning ? 0.2f : w.attackTime);
    s.think = a.next;
    s.nextThink = a.length > 0 ? s.time + a.length : 0;
}

void WeaponSim::run(WeaponState& s, const Usercmd& c, float seconds, bool alive) const {
    if (!alive) {
        s.impulse = 0;
        s.attackFinished = s.time + 0.05f;
        return;
    }
    s.time += seconds;
    if (s.flags == kForceOff) {  // the round has not begun and the like
        s.impulse = 0;
        s.attackFinished = std::max(s.attackFinished, s.time + 0.05f);
        return;
    }
    if (c.impulse) s.impulse = c.impulse;
    if (s.time < guardUntil || !ready(s.weapon)) return;
    if (s.nextThink > 0 && s.time >= s.nextThink) {  // at its own time, not at the command's
        const float held = s.time;
        s.time = s.nextThink;
        s.nextThink = 0;
        begin(s, c, s.think);
        s.time = held;
    }
    const auto ammo = [&](int impulse) { return impulse == 2 || impulse == 3 ? s.shells : impulse == 4 || impulse == 5 ? s.nails : impulse == 6 || impulse == 7 ? s.rockets : impulse == 8 ? s.cells : 255; };
    if (s.impulse) {
        if (s.time < s.attackFinished) return;  // the change waits, and the old weapon does not shoot meanwhile
        for (int i = 1; i < static_cast<int>(rules.size()); i++) {
            const WeaponRules& w = rules[static_cast<size_t>(i)];
            if (w.impulse != s.impulse || !ready(i)) continue;
            if (i != s.weapon && items & w.item && ammo(w.impulse) >= (w.impulse == 3 || w.impulse == 5 ? 2 : 1)) {
                s.weapon = i;
                s.think = 0;
                s.nextThink = 0;
                s.frame = std::max(w.steps[0].frame, 0);
            }
            break;
        }
        s.impulse = 0;
    }
    const WeaponRules& w = rules[static_cast<size_t>(s.weapon)];
    if (s.time < s.attackFinished || !(c.buttons & 1) || ammo(w.impulse) <= 0) return;
    for (const WeaponStep& a : w.steps) {
        if (!a.has(WeaponStep::Default)) continue;
        if (!a.has(WeaponStep::Attack)) return;
        int first = a.next;
        if (s.weapon == 1) {  // KTX's choice between the two swings of the axe
            const auto mix = static_cast<int32_t>((static_cast<uint32_t>(static_cast<int64_t>(s.time * 931.75)) << 11) + static_cast<uint32_t>(static_cast<int>(s.time) >> 6));
            const int r = std::abs(mix % 1000);
            first = (r >= 250 && r < 500) || r >= 750 ? 5 : 1;
        }
        begin(s, c, first);
        s.attackFinished = s.time + w.attackTime;
        return;
    }
    if (w.steps[0].has(WeaponStep::Attack)) begin(s, c, 0);
}

// ---- what the server says

EzPredictor::EzPredictor(SvcParser& p, const Vfs& files, const Collision* world, std::function<std::string(const std::string&)> cvar)
    : p_(p), files_(files), world_(world), cvar_(std::move(cvar)) {}

int EzPredictor::number(const char* name) const { return std::atoi(cvar_(name).c_str()); }

void EzPredictor::debug(const char* format, ...) const {
    if (!number("cl_predict_debug")) return;
    va_list args;
    va_start(args, format);
    std::fprintf(stderr, "ezcsqc %.3f: ", clock_);
    std::vfprintf(stderr, format, args);
    std::fputc('\n', stderr);
    va_end(args);
}

bool EzPredictor::antilag(const char* name) const {
    const int mode = number(name);
    if (mode <= 0 || mode >= 2) return mode >= 2;
    const auto it = p_.serverinfo.find("sv_antilag");
    return it != p_.serverinfo.end() && std::atoi(it->second.c_str()) == 1;
}

// The weapon is ours to play: we have all of its state, and it is recent.
bool EzPredictor::predicts() const {
    return baseSequence_ > 0 && fields_ == 0xff && !waiting_ && !p_.spectator && !p_.intermission && p_.stats[0] > 0 && base_.flags != kForceOff &&
           sim_.ready(base_.weapon) && !number("cl_nopred_weapon");
}

void EzPredictor::readRules(MsgReader& r) {
    const int fields = r.u8();
    const size_t index = r.u8();
    if (index >= sim_.rules.size()) throw ProtocolError("EZCSQC: weapon " + std::to_string(index));
    WeaponRules& w = sim_.rules[index];
    if (fields & 1) { w.attackTime = static_cast<float>(r.s16()) / 1000; w.model = r.u16(); }
    if (fields & 2) {
        w.impulse = r.u8();
        const int bit = r.u8();
        w.item = bit < 31 ? 1 << bit : 0;
    }
    if (!(fields & 4)) return;
    const int count = r.u8();
    if (count > 32) throw ProtocolError("EZCSQC: weapon with " + std::to_string(count) + " steps");
    w.steps.assign(static_cast<size_t>(count), {});
    for (WeaponStep& a : w.steps) {
        a.frame = r.u8() - 127;
        a.flags = r.u8();
        if (a.has(WeaponStep::More)) a.flags |= r.u8() << 8;
        if (a.has(WeaponStep::Sound)) { a.sound = r.u16(); r.u16(); }
        if (a.has(WeaponStep::Sound2)) { a.sound2 = r.u16(); r.u16(); }
        if (a.has(WeaponStep::Projectile)) {
            a.model = r.u16();
            for (float& v : a.velocity) v = r.s16();
            for (float& v : a.offset) v = static_cast<int8_t>(r.u8());
        }
        a.next = r.u8();
        if (a.has(WeaponStep::Branch)) a.other = r.u8();
        a.length = static_cast<float>(r.u8()) / 100;
    }
}

void EzPredictor::setup(MsgReader& r) {
    if (const int version = r.u8(); version != 1) throw ProtocolError("EZCSQC: setup version " + std::to_string(version));
    const int count = r.u8();
    for (int i = 0; i < count; i++) {
        if (r.u8() != kWeaponRecord) throw ProtocolError("EZCSQC: bad setup");
        readRules(r);
    }
    if (onSetup) onSetup();
}

bool EzPredictor::updateEntity(int entity, MsgReader& r) {
    switch (const int type = r.u8(); type) {
        case kStateRecord: readWeapon(entity, r); break;
        case kFlightRecord: readFlight(entity, r); break;
        case kWeaponRecord: readRules(r); break;
        default: throw ProtocolError("EZCSQC: entity type " + std::to_string(type));
    }
    return true;
}

void EzPredictor::removeEntity(int entity) {
    if (entity == weaponEntity_) weaponEntity_ = fields_ = 0;
    std::erase_if(flights_, [&](const Flight& f) { return f.number == entity; });
}

void EzPredictor::readWeapon(int entity, MsgReader& r) {
    if (entity != weaponEntity_) {  // another player's, or a new one of ours: it comes whole
        weaponEntity_ = entity;
        base_ = {};
        fields_ = 0;
        generation_ = -1;
        ++revision_;
    }
    const WeaponState before = base_;
    const int fields = r.u8();
    bool reborn = false;
    if (fields & 1) {
        base_.impulse = r.u8();
        const int packed = r.u8();
        base_.weapon = packed & 15;
        reborn = generation_ >= 0 && packed >> 4 != generation_;
        generation_ = packed >> 4;
    }
    if (fields & 2) base_.shells = r.u8();
    if (fields & 4) base_.nails = r.u8();
    if (fields & 8) base_.rockets = r.u8();
    if (fields & 16) base_.cells = r.u8();
    if (fields & 32) { base_.attackFinished = r.f32(); base_.nextThink = r.f32(); base_.think = r.u8(); }
    if (fields & 64) { base_.time = r.f32(); base_.frame = r.u8(); }
    if (fields & 128) { base_.flags = r.u8(); r.u8(); }
    if (base_.weapon == 1 && base_.frame >= 5 && base_.think >= 2 && base_.think <= 4) base_.think += 4;  // the second swing uses the numbers of the first
    fields_ |= fields;
    baseSequence_ = acknowledged_;
    if (p_.stats[0] > 0) waiting_ = false;
    if (reborn) {
        sim_.guardUntil = base_.time + 0.05f;
        beamUntil_ = 0;
        loopUntil_ = 0;
        lastShot_ = -1;
    }
    if (reborn || fields & 32 || base_.weapon != before.weapon || (base_.flags == kForceOff) != (before.flags == kForceOff)) ++revision_;
}

void EzPredictor::kind(Flight& f) {
    const std::string name = f.model > 0 && static_cast<size_t>(f.model) < p_.models.size() ? p_.models[static_cast<size_t>(f.model)] : "";
    const auto [it, fresh] = flags_.try_emplace(name, 0);
    if (fresh && !name.empty())
        if (const auto b = files_.read(name); b && b->size() >= 84 && !std::memcmp(b->data(), "IDPO", 4)) std::memcpy(&it->second, b->data() + 76, 4);
    f.rocket = it->second & 1;
    f.grenade = it->second & 2;
}

void EzPredictor::readFlight(int entity, MsgReader& r) {
    auto it = std::find_if(flights_.begin(), flights_.end(), [&](const Flight& f) { return f.number == entity; });
    const bool fresh = it == flights_.end();
    Flight f = fresh ? Flight{} : *it;
    const Flight old = f;
    const int fields = r.u8();
    const auto place = [&](Vec& v) { for (float& x : v) x = r.coord(); };
    if (fields & 1) {
        place(f.org);
        place(f.vel);
        f.time = r.f32();
        if (p_.stats[kStatTime] <= 0) ahead_ = f.time - clock_;  // no clock of the server's but this one
    }
    if (fields & 2) { f.model = r.u16(); r.u16(); kind(f); }
    if (fields & 4) for (float& x : f.angles) x = r.angle();
    if (fields & 8) f.owner = r.u16();
    if (fields & 16) { Vec start; place(start); }
    if (fields & 1) { f.resting = f.grenade && length(f.vel) < 1; f.ground = 0; }
    for (const Vec* v : {&f.org, &f.vel})
        for (float x : *v) if (!std::isfinite(x)) throw ProtocolError("EZCSQC: projectile nowhere");
    if (!std::isfinite(f.time)) throw ProtocolError("EZCSQC: projectile at no time");
    if (fresh) {
        if (flights_.size() >= 512) return;
        f.number = entity;
        f.key = nextKey_++;
        f.born = clock_;
        if (!adopt(f) && !f.grenade && blocked(f.org, at(f, server()))) f.ended = true;
        flights_.push_back(f);
        return;
    }
    if (fields & 1) {  // what it shows now goes over to the new way little by little
        if (f.grenade) {
            f.angles = old.angles;
            if (const double dt = old.time - f.time; dt > 0) bounce(f, static_cast<float>(std::min(dt, 0.5)));
            f.time = std::max(f.time, old.time);
        }
        const Vec was = f.grenade ? old.org : at(old, server()), is = f.grenade ? f.org : at(f, server());
        f.error = add(add(f.error, was), is, -1);
        if (old.ground || length(f.error) > 64) f.error = {};  // easing a carried sample would put it inside the mover
    }
    *it = f;
}

// The server's projectile is one that we already show: it goes on as the same.
bool EzPredictor::adopt(Flight& theirs) {
    if (theirs.owner != p_.playernum + 1) return false;
    const float dt = static_cast<float>(std::clamp(server() - theirs.time, 0.0, 0.5));
    Vec now = add(theirs.org, theirs.vel, dt);
    if (theirs.grenade) now[2] -= 0.5f * movevars(p_).gravity * dt * dt;
    auto best = flights_.end();
    float nearest = theirs.grenade ? 128 : 256;
    for (auto it = flights_.begin(); it != flights_.end(); ++it) {
        if (it->number || it->model != theirs.model) continue;
        const Vec gap = add(now, it->grenade ? it->org : at(*it, server()), -1);
        const float far = length(gap);
        if (!theirs.grenade) {
            const float speed = length(it->vel);
            if (speed <= 1 || length(add(it->vel, theirs.vel, -1)) > std::max(32.0f, speed * 0.05f)) continue;
            const float along = dot(gap, it->vel) / speed;
            if (far * far - along * along > 8 * 8) continue;  // beside it: another shot
        }
        if (far < nearest) nearest = far, best = it;
    }
    if (best == flights_.end()) { debug("projectile %d of ours was not foreseen", theirs.number); return false; }
    debug("projectile %d is ours of %.0f ms ago, %.1f units away%s", theirs.number, (clock_ - best->born) * 1000, nearest, best->ended ? ", over" : "");
    const Flight ours = *best;
    flights_.erase(best);
    theirs.matched = true;
    theirs.burst = ours.burst;
    if (ours.ended) {  // it hit a wall here; does the server's reach one too?
        const float speed2 = dot(theirs.vel, theirs.vel);
        const float reach = speed2 > 1 ? std::max(dt, dot(add(at(ours, server()), theirs.org, -1), theirs.vel) / speed2) : dt;
        theirs.ended = blocked(theirs.org, add(theirs.org, theirs.vel, reach + kNear));
        return true;
    }
    theirs.key = ours.key;
    theirs.drawn = ours.drawn;
    theirs.shown = ours.shown;
    if (theirs.grenade) theirs.angles = ours.angles;
    if (ours.drawn) theirs.error = add(ours.shown, now, -1);
    return true;
}

// ---- sounds, beams and explosions that the server tells after we showed them

bool EzPredictor::heard(int entity, int, const std::string& name, float, float, const float*) {
    if (entity != p_.playernum + 1 || !predicts() || !antilag("cl_predict_weaponsound")) return false;
    if (const auto it = played_.find(name); it != played_.end() && clock_ - it->second < trip_ + 0.35) { debug("heard %s %.0f ms after ours", name.c_str(), (clock_ - it->second) * 1000); return true; }
    debug("heard %s, not foreseen", name.c_str());
    echoed_[name] = clock_;  // before ours, or a shot that we did not foresee: never a silent one
    return false;
}

// The server's word of a bolt that we already show is dropped. With a low ping its answer can come before the shot was played
// here, which then never is: while the trigger is held, a bolt of ours not renewed for a whole shot (0.1 s) gives way to it.
bool EzPredictor::ownBeam(const Beam& b) {
    if (b.entity != p_.playernum + 1 || clock_ > beamUntil_ || !predicts()) return false;
    return !attacking_ || clock_ < beamShown_ + 0.1;
}

bool EzPredictor::exploded(const float pos[3]) {
    std::erase_if(bursts_, [&](const auto& b) { return clock_ - b.second > trip_ + 1; });
    for (auto it = bursts_.begin(); it != bursts_.end(); ++it)
        if (length(add(it->first, {pos[0], pos[1], pos[2]}, -1)) < 48) { bursts_.erase(it); return true; }
    return false;
}

void EzPredictor::sound(int index, int channel) {
    if (index <= 0 || static_cast<size_t>(index) >= p_.sounds.size() || !antilag("cl_predict_weaponsound")) return;
    const std::string& name = p_.sounds[static_cast<size_t>(index)];
    if (const auto it = echoed_.find(name); it != echoed_.end()) {
        const bool now = clock_ - it->second < 0.1;
        echoed_.erase(it);
        if (now) return;  // on a near server its sound came first
    }
    played_[name] = clock_;
    sounds_.push_back({p_.playernum + 1, channel, name, 1, 1, {in_.origin[0], in_.origin[1], in_.origin[2]}});
}

// ---- our commands on top of it

void EzPredictor::packet(int acknowledged, double now) {
    clock_ = now;
    acknowledged_ = acknowledged;
    if (const Command& c = commands_[static_cast<size_t>(acknowledged & kUpdateMask)]; c.sequence == acknowledged && now - c.sent < 1)
        trip_ = std::max(now - c.sent, trip_ + (now - c.sent - trip_) * 0.05);
}

void EzPredictor::command(int sequence, Usercmd& c, int msec, double now) {
    commands_[static_cast<size_t>(sequence & kUpdateMask)] = {sequence, c, static_cast<float>(msec) / 1000, now};
    attacking_ = c.buttons & 1;
}

void EzPredictor::play(const WeaponStep& a, const WeaponState& s, const Command& c, const PendingMoves& moves) {
    if (std::fabs(s.time - lastShot_) < 0.05f) return;  // the same shot, a command earlier or later after a correction
    lastShot_ = s.time;
    debug("shot of command %d of %d, answered %d, flags %x", c.sequence, moves.sequence, baseSequence_, static_cast<unsigned>(a.flags));
    if (loopUntil_ > s.time + 1) loopUntil_ = 0;
    const bool loops = s.time < loopUntil_;
    if (a.has(WeaponStep::Sound) && !(a.has(WeaponStep::LoopTime) && loops)) {
        sound(a.sound, a.has(WeaponStep::SoundAuto) ? 0 : 1);
        const bool hum = a.has(WeaponStep::Beam) && !a.has(WeaponStep::LoopTime);  // the lightning's start may repeat, its hum may not
        if (a.has(WeaponStep::Sound2) && !(hum && loops)) sound(a.sound2, 1);
        if (a.has(WeaponStep::LoopTime) || (a.has(WeaponStep::Sound2) && hum && !loops)) loopUntil_ = s.time + 0.6f;
    }
    // Where we were when it left: the frame's own place, taken back along our way.
    const float ago = (moves.ms + static_cast<float>((moves.sequence - c.sequence) * moves.msec)) / 1000;
    const Vec from = add({in_.origin[0], in_.origin[1], in_.origin[2]}, {in_.velocity[0], in_.velocity[1], in_.velocity[2]}, -ago);
    float fw[3], rt[3], up[3];
    angleVectors(c.cmd.angles, fw, rt, up);
    if (a.has(WeaponStep::Beam) && number("cl_predict_beam") && world_ && world_->pointContents(from.data()) > kContentsWater) {
        Beam b;
        b.entity = p_.playernum + 1;
        b.type = 2;
        float end[3];
        for (int k = 0; k < 3; k++) { b.start[k] = from[static_cast<size_t>(k)] + (k == 2 ? 16 : 0); end[k] = b.start[k] + fw[k] * 600; }
        const Collision::Trace t = world_->traceLine(solids_.ents, b.start, end);
        std::copy(t.endpos, t.endpos + 3, b.end);
        b.endTime = clock_ + 0.2;
        p_.addBeam(b);
        beamShown_ = clock_;
        beamUntil_ = clock_ + std::max(trip_ + 0.25, 0.35);
    }
    if (!a.has(WeaponStep::Projectile) || !antilag("cl_predict_projectiles")) return;
    Flight f;
    f.model = a.model;
    f.owner = p_.playernum + 1;
    for (Flight& o : flights_)  // a near server's came first
        if (o.number && !o.matched && o.owner == f.owner && o.model == f.model && clock_ - o.born < 0.15) { o.matched = true; return; }
    kind(f);
    for (size_t k = 0; k < 3; k++) {
        f.org[k] = from[k] + rt[k] * a.offset[0] + fw[k] * a.offset[1] + (k == 2 ? a.offset[2] : 0);
        f.vel[k] = rt[k] * a.velocity[0] + fw[k] * a.velocity[1] + up[k] * a.velocity[2];
    }
    constexpr float kDegrees = 57.29578f;
    f.angles = {std::atan2(f.vel[2], std::hypot(f.vel[0], f.vel[1])) * kDegrees, std::atan2(f.vel[1], f.vel[0]) * kDegrees, 0};
    f.key = nextKey_++;
    f.time = server();
    f.born = clock_;
    f.until = clock_ + std::max(trip_ + 0.03, 0.05);
    if (f.grenade) bounce(f, kHead);
    else {
        Vec hit;
        if (const Vec to = add(f.org, f.vel, kHead + kNear); blocked(f.org, to, &hit)) {
            burst(f, hit);
            f.ended = true;
        }
        f.time -= kHead;
    }
    flights_.push_back(f);
}

void EzPredictor::replay(const PendingMoves& moves) {
    const int last = moves.sequence;
    if (!predicts() || last - baseSequence_ >= kUpdateBackup - 2 || last < baseSequence_) return;
    sim_.items = p_.stats[15];  // STAT_ITEMS
    WeaponState s = base_;
    // The packet that answers a shot may lack what the shot did to the weapon: then what we made of it stands.
    if (const Saved& v = saved_[static_cast<size_t>(baseSequence_ & kUpdateMask)];
        v.sequence == baseSequence_ && v.revision == revision_ && v.s.weapon == s.weapon && v.s.attackFinished > s.attackFinished) {
        s.attackFinished = v.s.attackFinished;
        s.nextThink = v.s.nextThink;
        s.think = v.s.think;
        s.frame = v.s.frame;
    }
    WeaponState shown = s;
    const int showTo = std::clamp(last - std::clamp(number("cl_predict_buffer"), 0, 8), std::min(baseSequence_ + 1, last), last);
    const bool late = number("cl_predict_legacy") && antilag("cl_predict_legacy");  // no earlier than the server's antilag reaches back
    const auto delay = [&](bool flies) { return late ? std::max(trip_ - (flies ? 0.08 : 0.25), 0.0) : 0.0; };
    bool open = true;
    for (int q = baseSequence_ + 1; q <= last; q++) {
        const Command& c = commands_[static_cast<size_t>(q & kUpdateMask)];
        if (c.sequence != q) break;
        const bool now = open && q > fired_ && q <= showTo;
        sim_.effect = nullptr;
        if (now)
            sim_.effect = [&](const WeaponStep& a, const WeaponState& at) {
                if (c.sent + delay(a.has(WeaponStep::Projectile)) > clock_) open = false;
                else play(a, at, c, moves);
            };
        sim_.run(s, c.cmd, c.seconds, true);
        if (now && open) fired_ = q;
        if (q <= showTo) {
            bool flies = false;
            for (const WeaponStep& a : sim_.rules[static_cast<size_t>(s.weapon)].steps) flies = flies || a.has(WeaponStep::Projectile);
            if (c.sent + delay(flies) <= clock_) shown = s;
        }
        saved_[static_cast<size_t>(q & kUpdateMask)] = {q, revision_, s};
    }
    sim_.effect = nullptr;
    if (antilag("cl_predict_projectiles") || antilag("cl_predict_weaponsound")) {
        out_.weaponModel = sim_.rules[static_cast<size_t>(shown.weapon)].model;
        out_.weaponFrame = shown.frame;
    }
}

// ---- what flies

EzPredictor::Vec EzPredictor::at(const Flight& f, double time) const { return add(f.org, f.vel, static_cast<float>(std::clamp(time - f.time, 0.0, 5.0))); }

bool EzPredictor::blocked(const Vec& a, const Vec& b, Vec* hit) const {
    if (!world_ || solids_.ents.empty()) return false;
    const Collision::Trace t = world_->traceLine(solids_.ents, a.data(), b.data());
    if (hit) std::copy(t.endpos, t.endpos + 3, hit->begin());
    return t.fraction < 1 || t.startsolid || t.allsolid;
}

void EzPredictor::bounce(Flight& f, float dt) const {  // MOVETYPE_BOUNCE
    if (f.resting || dt <= 0) return;
    const float gravity = movevars(p_).gravity;
    f.vel[2] -= 0.5f * dt * gravity;
    for (float& a : f.angles) a = std::fmod(a + 300 * dt, 360.0f);
    float left = dt;
    for (int i = 0; i < 5 && left > 0; i++) {
        const Vec to = add(f.org, f.vel, left);
        if (!world_ || solids_.ents.empty()) { f.org = to; break; }
        const Collision::Trace t = world_->traceLine(solids_.ents, f.org.data(), to.data());
        if (t.startsolid || t.allsolid) return;  // a mover overtook this sample; wait for the next authoritative position
        std::copy(t.endpos, t.endpos + 3, f.org.begin());
        if (t.fraction >= 1) break;
        left *= 1 - t.fraction;
        const Vec n{t.normal[0], t.normal[1], t.normal[2]};
        f.vel = add(f.vel, n, -1.5f * dot(f.vel, n));
        if (n[2] > 0.7f && std::fabs(dot(f.vel, n)) < 60 * gravity / 800) {
            f.resting = true;
            f.vel = {};
            if (t.ent > 0 && static_cast<size_t>(t.ent) < solids_.numbers.size()) {
                f.ground = solids_.numbers[static_cast<size_t>(t.ent)];
                std::copy_n(solids_.ents[static_cast<size_t>(t.ent)].origin, 3, f.groundOrigin.begin());
            }
            return;
        }
    }
    f.vel[2] -= 0.5f * dt * gravity;
}

void EzPredictor::ride(Flight& f) const {
    if (!world_ || !f.resting) return;
    if (f.ground) {
        const auto it = std::find(solids_.numbers.begin(), solids_.numbers.end(), f.ground);
        if (it == solids_.numbers.end()) { f.ground = 0; f.resting = false; return; }
        const auto& mover = solids_.ents[static_cast<size_t>(it - solids_.numbers.begin())];
        for (int k = 0; k < 3; k++) {
            f.org[k] += mover.origin[k] - f.groundOrigin[k];
            f.groundOrigin[k] = mover.origin[k];
        }
        return;
    }
    Vec from = f.org, to = f.org;
    from[2] += 0.125f; to[2] -= 1;
    const auto trace = world_->traceLine(solids_.ents, from.data(), to.data());
    if (trace.ent > 0 && trace.normal[2] > 0.7f && static_cast<size_t>(trace.ent) < solids_.numbers.size()) {
        f.ground = solids_.numbers[static_cast<size_t>(trace.ent)];
        std::copy_n(solids_.ents[static_cast<size_t>(trace.ent)].origin, 3, f.groundOrigin.begin());
    } else if (trace.fraction == 1) f.resting = false;
}

void EzPredictor::burst(Flight& f, const Vec& hit) {
    if (!f.rocket || f.burst || f.owner != p_.playernum + 1 || !number("cl_predict_explosions")) return;
    const Vec pos = add(hit, f.vel, -8 / std::max(length(f.vel), 1.0f));  // KTX draws it 8 units before the wall
    p_.addEffect(3, pos.data(), clock_);  // TE_EXPLOSION
    bursts_.push_back({pos, clock_});
    f.burst = true;
}

void EzPredictor::fly(float dt) {
    for (const Flight& f : flights_)
        if (!f.number && !f.ended && clock_ >= f.until) debug("a projectile of ours never came");
    std::erase_if(flights_, [&](const Flight& f) { return !f.number && clock_ >= f.until; });
    const double time = server();
    for (Flight& f : flights_) {
        if (f.ended) continue;
        if (f.grenade) ride(f);
        if (f.grenade)
            for (double left = std::min(time - f.time, 0.5); left > 0; left -= 0.05) bounce(f, static_cast<float>(std::min(left, 0.05)));
        if (f.grenade) f.time = std::max(f.time, time);
        for (float& e : f.error) e *= std::exp(-dt / 0.06f);
        const Vec now = add(f.grenade ? f.org : at(f, time), f.error);
        Vec hit;
        if (!f.grenade && blocked(f.drawn ? f.shown : f.org, add(now, f.vel, kNear), &hit)) {
            burst(f, hit);
            f.ended = true;
            continue;
        }
        f.shown = now;
        f.drawn = true;
        if (f.model <= 0 || static_cast<size_t>(f.model) >= p_.models.size()) continue;
        SceneEntity se;
        se.model = p_.models[static_cast<size_t>(f.model)];
        se.number = f.key;  // the trail follows it
        std::copy(now.begin(), now.end(), se.origin);
        std::copy(f.angles.begin(), f.angles.end(), se.angles);
        out_.entities.push_back(std::move(se));
    }
}

const CsqcView& EzPredictor::frame(const CsqcFrame& f, const PendingMoves& moves) {
    out_ = CsqcView{};
    out_.drawn = out_.engineEntities = out_.engineWeapon = true;
    in_ = f;
    clock_ = f.motion ? f.motion->now() : clock_;
    if (p_.stats[kStatTime] != stamp_) {  // as in CsqcHost: how late a packet came is evened out
        stamp_ = p_.stats[kStatTime];
        const double ahead = stamp_ * 0.001 - clock_;
        ahead_ = std::fabs(ahead - ahead_) > 0.1 ? ahead : ahead_ + (ahead - ahead_) * 0.1;
    }
    const float dt = static_cast<float>(std::clamp(clock_ - last_, 0.0, 0.1));
    last_ = clock_;
    if (p_.lastSequence != solidsAt_) {
        solidsAt_ = p_.lastSequence;
        solids_ = solidsOf(p_);
    }
    if (p_.stats[0] <= 0) waiting_ = true;
    if (p_.paused) return out_;
    replay(moves);
    fly(dt);
    return out_;
}

}  // namespace qw
