#include "client/csqc_host.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace qw {
using csqc::Vm;
using Vec = std::array<float, 3>;

namespace {
constexpr int kSolidBsp = 4, kOnGround = 512, kJumpHeld = 1;
constexpr int kWalk = 3, kFly = 5, kNoclip = 8;  // MOVETYPE_*
int whole(float x) { return x > -2e9f && x < 2e9f ? static_cast<int>(x) : 0; }
void copy(const float* from, float* to) { std::copy(from, from + 3, to); }
Vec vec(const float* v) { return {v[0], v[1], v[2]}; }

// particleeffectnum names as the trail bits of MdlModel::flags.
uint32_t trailFlags(const std::string& name) {
    static const std::map<std::string, uint32_t> known = {{"TR_ROCKET", 1}, {"TR_GRENADE", 2}, {"TR_ALTROCKET", 2}, {"TR_BLOOD", 4}, {"TR_WIZSPIKE", 16},
                                                          {"TR_SLIGHTBLOOD", 32}, {"TR_KNIGHTSPIKE", 64}, {"TR_VORESPIKE", 128}};
    const auto it = known.find(name);
    return it == known.end() ? 0 : it->second;
}
}  // namespace

CsqcHost::CsqcHost(const std::vector<uint8_t>& file, SvcParser& p, const Vfs& files, const Collision* world, std::function<std::string(const std::string&)> cvar)
    : m_(file), vm_(m_.vm()), p_(p), files_(files), world_(world), cvar_(std::move(cvar)),
      fOrigin_(vm_.field("origin")), fMins_(vm_.field("mins")), fMaxs_(vm_.field("maxs")), fAbsmin_(vm_.field("absmin")), fAbsmax_(vm_.field("absmax")),
      fSolid_(vm_.field("solid")), fModelindex_(vm_.field("modelindex")), fOwner_(vm_.field("owner")) {
    addBuiltins();
}

int CsqcHost::g(const char* name) {
    const auto it = globals_.find(name);
    return it != globals_.end() ? it->second : globals_.emplace(name, vm_.global(name)).first->second;
}

int CsqcHost::e(const char* name) {
    const auto it = fields_.find(name);
    return it != fields_.end() ? it->second : fields_.emplace(name, vm_.field(name)).first->second;
}

// The globals the engine keeps for the module.
void CsqcHost::publish(double now) {
    clock_ = now;
    if (began_ < 0) began_ = last_ = now;
    if (p_.stats[17] != stamp_) {  // a packet's own time; how late it came is evened out, or whatever flies would shake
        stamp_ = p_.stats[17];
        const double ahead = stamp_ * 0.001 - now;
        ahead_ = std::fabs(ahead - ahead_) > 0.1 ? ahead : ahead_ + (ahead - ahead_) * 0.1;
    }
    auto setF = [&](const char* name, double x) { if (const int at = g(name); at >= 0) vm_.setF(at, static_cast<float>(x)); };
    auto setV = [&](const char* name, const float* v) { if (const int at = g(name); at >= 0) vm_.setV(at, vec(v)); };
    setF("time", p_.paused ? stamp_ * 0.001 : now + ahead_);
    setF("servertime", stamp_ * 0.001);
    setF("cltime", now - began_);
    setF("gamespeed", !p_.paused);
    setF("intermission", p_.intermission);
    setF("maxclients", kMaxClients);
    setF("player_localnum", p_.playernum);
    setF("player_localentnum", track_ >= 0 ? track_ + 1 : p_.spectator ? 0 : p_.playernum + 1);
    setF("clientcommandframe", held_.sequence);
    setF("servercommandframe", acknowledged_);
    setV("view_angles", in_.angles);
    setV("pmove_org", in_.origin);
    setV("pmove_vel", in_.velocity);
    setF("pmove_onground", in_.onground);
}

void CsqcHost::cvars() {
    cvarsAt_ = clock_ + 0.25;
    for (const auto& [name, at] : vm_.globalsWithPrefix("autocvar_")) {
        const std::string value = cvar_(name.substr(9));
        if (value.empty()) continue;  // a setting we do not have: the module's own default
        if (vm_.globalType(at) == 'f') vm_.setF(at, std::strtof(value.c_str(), nullptr));
        else if (vm_.globalType(at) == 's' && vm_.s(at) != value) vm_.setS(at, value);
    }
}

bool CsqcHost::heard(int entity, int channel, const std::string& name, float volume, float attenuation, const float pos[3]) {
    const int f = vm_.function("CSQC_Event_Sound");
    if (!f || !m_.ok()) return false;
    if (const int self = g("self"); self >= 0) vm_.setI(self, m_.entityOf(entity));
    vm_.setF(Vm::arg(0), static_cast<float>(entity));
    vm_.setF(Vm::arg(1), static_cast<float>(channel));
    vm_.setS(Vm::arg(2), name);
    vm_.setF(Vm::arg(3), volume);
    vm_.setF(Vm::arg(4), attenuation);
    vm_.setV(Vm::arg(5), vec(pos));
    vm_.setF(Vm::arg(6), 100);
    vm_.setF(Vm::arg(7), 0);
    return m_.run(f, 8) && vm_.f(Vm::kReturn) != 0;
}

void CsqcHost::command(int sequence, Usercmd& c, int msec, double now) {
    held_ = {sequence, c, static_cast<float>(msec)};
    publish(now);
    if (const int f = vm_.function("CSQC_Input_Frame"); f && inputState(sequence) && m_.run(f)) {
        if (const int at = g("input_timelength"); at >= 0 && vm_.f(at) != msec / 1000.0f)
            c.msec = std::clamp(whole(vm_.f(at) * 1000), 0, 255);
        if (const int at = g("input_angles"); at >= 0)
            for (int k = 0; k < 3; k++) c.angles[k] = (whole(std::round(vm_.f(at + k) * (65536.0f / 360))) & 65535) * (360.0f / 65536);
        if (const int at = g("input_movevalues"); at >= 0) {
            const Vec v = vm_.v(at);
            auto part = [](float x) { return static_cast<int16_t>(std::clamp(whole(x), -32768, 32767)); };
            c.forward = part(v[0]); c.side = part(v[1]); c.up = part(v[2]);
        }
        if (const int at = g("input_buttons"); at >= 0) c.buttons = static_cast<uint8_t>(std::clamp(whole(vm_.f(at)), 0, 255));
        if (const int at = g("input_impulse"); at >= 0) c.impulse = static_cast<uint8_t>(std::clamp(whole(vm_.f(at)), 0, 255));
    }
    commands_[sequence & kUpdateMask] = {sequence, c, static_cast<float>(c.msec >= 0 ? c.msec : msec)};
    held_ = {sequence + 1, c, 0};
    held_.cmd.impulse = 0;
    held_.cmd.msec = -1;
}

bool CsqcHost::inputState(int sequence) {
    if (sequence <= 0 || (p_.paused && sequence >= acknowledged_)) return false;
    const Command& c = sequence == held_.sequence ? held_ : commands_[sequence & kUpdateMask];
    if (c.sequence != sequence) return false;
    if (const int at = g("input_sequence"); at >= 0) vm_.setF(at, static_cast<float>(sequence));
    if (const int at = g("input_timelength"); at >= 0) vm_.setF(at, c.ms / 1000);
    if (const int at = g("input_angles"); at >= 0) vm_.setV(at, vec(c.cmd.angles));
    if (const int at = g("input_movevalues"); at >= 0) vm_.setV(at, {static_cast<float>(c.cmd.forward), static_cast<float>(c.cmd.side), static_cast<float>(c.cmd.up)});
    if (const int at = g("input_buttons"); at >= 0) vm_.setF(at, c.cmd.buttons);
    if (const int at = g("input_impulse"); at >= 0) vm_.setF(at, c.cmd.impulse);
    return true;
}

const CsqcView& CsqcHost::frame(const CsqcFrame& f, const PendingMoves& moves) {
    out_ = CsqcView{};
    if (!m_.ok()) return out_;
    in_ = f;
    track_ = f.track;
    const double now = f.motion->now();
    // As in FTE, the newest command is the one still being typed: it grows with the frame, so nothing is drawn late.
    held_ = {moves.sequence + 1, moves.held, moves.ms};
    if (const int at = g("frametime"); at >= 0) vm_.setF(at, p_.paused ? 0 : static_cast<float>(std::clamp(now - last_, 0.0, 0.1)));
    publish(now);
    if (now >= cvarsAt_) cvars();
    dt_ = static_cast<float>(std::clamp(now - last_, 0.0, 0.1));
    climbed_ = false;
    last_ = now;
    if (const int news = p_.lastSequence * 64 + (moves.sequence & 63); news != solidsAt_) {
        solidsAt_ = news;
        solids_ = solidsOf(p_);
        addPlayers(solids_, p_, *f.motion);
    }
    copy(f.origin, out_.origin);
    copy(f.velocity, out_.velocity);
    copy(f.angles, out_.angles);
    const int update = vm_.function("CSQC_UpdateView");
    if (!update) return out_;
    vm_.setF(Vm::arg(0), static_cast<float>(f.width));
    vm_.setF(Vm::arg(1), static_cast<float>(f.height));
    vm_.setF(Vm::arg(2), f.game);
    inFrame_ = true;
    const bool done = m_.run(update, 3);
    inFrame_ = false;
    if (!done) { out_ = CsqcView{}; return out_; }
    if (!out_.moved) {
        stairs_ = Stairs{out_.origin[2]};
        rideOn_ = 0;
    } else if (!climbed_) {
        climb();
    }
    return out_;
}

// Stairs are climbed, not jumped; a lift of the module's carries the eye.
void CsqcHost::climb() {
    const float *o = out_.origin, below[3] = {o[0], o[1], o[2] - 1};
    std::vector<Collision::Physent> ents = solids_.ents;
    std::vector<int> of(ents.size(), 0);
    addBrushes(ents, of, 0);
    const bool ground = out_.velocity[2] < 180 && world_ && in_.onground;
    const int on = ground ? world_->trace(ents, o, below).ent : -1;
    const int ride = on > 0 ? of[static_cast<size_t>(on)] : 0;
    const float z = ride ? vm_.ev(ride, e("origin"))[2] : 0;
    if (ride && ride == rideOn_) stairs_.z += z - rideZ_;
    rideOn_ = ride;
    rideZ_ = z;
    out_.origin[2] += stairs_.step(out_.origin[2], ground, climbed_ ? 0.0f : dt_);
    climbed_ = true;
}

// Models: the server's list by index, then the ones only the module asked for, below zero.

const std::string& CsqcHost::modelName(int index) const {
    static const std::string none;
    const auto& list = index < 0 ? own_ : p_.models;
    const size_t at = static_cast<size_t>(std::abs(index));
    return at < list.size() ? list[at] : none;
}

const CsqcHost::Model& CsqcHost::model(const std::string& name) {
    const auto [it, fresh] = models_.try_emplace(name);
    Model& m = it->second;
    if (!fresh || name.empty()) return m;
    auto u32 = [](const std::vector<uint8_t>& b, size_t at) { uint32_t x; std::memcpy(&x, b.data() + at, 4); return x; };
    if (name[0] == '*') {
        m.found = world_ && world_->bounds(std::atoi(name.c_str() + 1), m.mins, m.maxs);
        if (m.found) for (int k = 0; k < 3; k++) { m.mins[k]--; m.maxs[k]++; }  // Mod_LoadSubmodels spreads them by a unit
    } else if (const auto b = files_.read(name)) {
        for (int k = 0; k < 3; k++) { m.mins[k] = -16; m.maxs[k] = 16; }  // as Quake gives every alias model
        if (b->size() >= 84 && !std::memcmp(b->data(), "IDPO", 4)) m.flags = static_cast<int>(u32(*b, 76));
        m.found = true;
    }
    return m;
}

int CsqcHost::modelIndex(const std::string& name) {
    if (name.empty()) return 0;
    if (const auto it = std::find(p_.models.begin(), p_.models.end(), name); it != p_.models.end()) return static_cast<int>(it - p_.models.begin());
    if (const auto it = std::find(own_.begin(), own_.end(), name); it != own_.end()) return -static_cast<int>(it - own_.begin());
    if (own_.size() >= 1024 || !model(name).found) return 0;
    own_.push_back(name);
    return -static_cast<int>(own_.size() - 1);
}

void CsqcHost::link(int ent) {
    const Vec o = vm_.ev(ent, fOrigin_), lo = vm_.ev(ent, fMins_), hi = vm_.ev(ent, fMaxs_);
    vm_.setEv(ent, fAbsmin_, {o[0] + lo[0] - 1, o[1] + lo[1] - 1, o[2] + lo[2] - 1});
    vm_.setEv(ent, fAbsmax_, {o[0] + hi[0] + 1, o[1] + hi[1] + 1, o[2] + hi[2] + 1});
}

void CsqcHost::setModel(int ent, int index, const std::string& name) {
    vm_.setEf(ent, e("modelindex"), static_cast<float>(index));
    if (const int f = e("model"); f >= 0) vm_.setEi(ent, f, vm_.newString(name));
    const Model& m = model(name);
    vm_.setEv(ent, e("mins"), vec(m.mins));
    vm_.setEv(ent, e("maxs"), vec(m.maxs));
    vm_.setEv(ent, e("size"), {m.maxs[0] - m.mins[0], m.maxs[1] - m.mins[1], m.maxs[2] - m.mins[2]});
    vm_.setEf(ent, e("modelflags"), static_cast<float>(m.flags));
    link(ent);
}

int CsqcHost::brush(int ent) const {
    if (!vm_.alive(ent) || whole(vm_.ef(ent, fSolid_)) != kSolidBsp) return 0;
    const std::string& name = modelName(whole(vm_.ef(ent, fModelindex_)));
    return name.size() > 1 && name[0] == '*' ? std::atoi(name.c_str() + 1) : 0;
}

void CsqcHost::addBrushes(std::vector<Collision::Physent>& to, std::vector<int>& ents, int skip) const {
    for (int n = 1; n < vm_.edictCount(); n++) {
        const int b = n == skip ? 0 : brush(n);
        if (!b || (skip && (vm_.ei(n, fOwner_) == skip || vm_.ei(skip, fOwner_) == n))) continue;
        const Vec o = vm_.ev(n, fOrigin_);
        to.push_back({b, {o[0], o[1], o[2]}});
        ents.push_back(n);
    }
}

// ponytail: the world and the module's brush entities, as KTX's module needs; boxes of other solid entities when a module has them.
void CsqcHost::trace(const Vec& from, const Vec& to, const Vec* mins, const Vec* maxs, int skip) {
    Collision::Trace t;
    copy(to.data(), t.endpos);
    std::vector<Collision::Physent> ents(1);
    std::vector<int> of(1, 0);
    addBrushes(ents, of, skip);
    if (world_ && mins && (*maxs)[0] - (*mins)[0] >= 3) {  // SV_HullForEntity: anything that is no point is as big as a player
        Vec a, b, off = {(*mins)[0] + 16, (*mins)[1] + 16, (*mins)[2] + 24};
        for (size_t k = 0; k < 3; k++) { a[k] = from[k] + off[k]; b[k] = to[k] + off[k]; }
        t = world_->trace(ents, a.data(), b.data());
        for (int k = 0; k < 3; k++) t.endpos[k] -= off[static_cast<size_t>(k)];
    } else if (world_) {
        t = world_->traceLine(ents, from.data(), to.data());
    }
    const int hit = t.ent > 0 ? of[static_cast<size_t>(t.ent)] : 0;
    auto setF = [&](const char* name, float x) { if (const int at = g(name); at >= 0) vm_.setF(at, x); };
    setF("trace_fraction", t.fraction);
    setF("trace_allsolid", t.allsolid);
    setF("trace_startsolid", t.startsolid);
    setF("trace_plane_dist", t.normal[0] * t.endpos[0] + t.normal[1] * t.endpos[1] + t.normal[2] * t.endpos[2]);
    const int in = world_ ? world_->pointContents(t.endpos) : static_cast<int>(kContentsEmpty);
    setF("trace_inopen", in == kContentsEmpty);
    setF("trace_inwater", in != kContentsEmpty && in != kContentsSolid);
    setF("trace_networkentity", 0);
    static constexpr float kFteContents[] = {0, 1, 32, 16, 8, 2147483648.0f};
    setF("trace_endcontents", hit ? 1.0f : in <= -1 && in >= -6 ? kFteContents[-1 - in] : 0.0f);
    if (const int at = g("trace_endpos"); at >= 0) vm_.setV(at, vec(t.endpos));
    if (const int at = g("trace_plane_normal"); at >= 0) vm_.setV(at, vec(t.normal));
    if (const int at = g("trace_ent"); at >= 0) vm_.setI(at, hit);
}

// runstandardplayerphysics: one command, from the input_* globals, moves the entity as the server moves a player.
void CsqcHost::physics(int ent) {
    if (!vm_.alive(ent) || ent == 0 || !world_) return;
    auto f = [&](const char* name) { const int at = g(name); return at < 0 ? 0.0f : vm_.f(at); };
    auto v = [&](const char* name) { const int at = g(name); return at < 0 ? Vec{} : vm_.v(at); };
    PmoveState s;
    copy(vm_.ev(ent, e("origin")).data(), s.origin);
    copy(vm_.ev(ent, e("velocity")).data(), s.velocity);
    const int flags = whole(vm_.ef(ent, e("flags")));
    s.onground = flags & kOnGround;
    s.jumpHeld = whole(vm_.ef(ent, e("pmove_flags"))) & kJumpHeld;
    const int water = e("teleport_time");  // as on the server, what is left of a jump out of water
    if (water >= 0) s.waterjumptime = std::clamp(vm_.ef(ent, water), 0.0f, 2.0f);
    const int type = whole(vm_.ef(ent, e("movetype")));
    s.type = type == kFly || type == kNoclip ? PmType::Fly : PmType::Normal;  // ponytail: noclip runs into walls
    const Vec angles = v("input_angles"), move = v("input_movevalues");
    PmoveCmd c{{angles[0], angles[1], angles[2]}, move[0], move[1], move[2], whole(f("input_buttons")), 0};
    Movevars mv = movevars(p_);
    if (const float gravity = vm_.ef(ent, e("gravity")); gravity != 0) mv.entgravity = gravity;
    std::vector<Collision::Physent> ents = solids_.ents;
    std::vector<int> of;
    addBrushes(ents, of, ent);
    const float ms = f("input_timelength") * 1000;
    for (float left = ms > 0 ? std::min(ms, 1000.0f) : 0.0f; left > 0; left -= 50) {  // nan is no time at all
        c.msec = std::min(left, 50.0f);
        playerMove(*world_, ents, mv, c, s);
    }
    vm_.setEv(ent, e("origin"), vec(s.origin));
    vm_.setEv(ent, e("velocity"), vec(s.velocity));
    vm_.setEv(ent, e("angles"), {-angles[0] / 3, angles[1], angles[2]});
    vm_.setEf(ent, e("flags"), static_cast<float>(s.onground ? flags | kOnGround : flags & ~kOnGround));
    if (water >= 0) vm_.setEf(ent, water, s.waterjumptime);
    vm_.setEf(ent, e("pmove_flags"), s.jumpHeld ? kJumpHeld : 0);
    link(ent);
}

// The scene.

void CsqcHost::addEntity(int ent, bool predraw) {
    if (ent <= 0 || !vm_.alive(ent)) return;
    if (const int f = predraw ? vm_.ei(ent, e("predraw")) : 0; f > 0) {
        const int self = g("self"), before = self >= 0 ? vm_.i(self) : 0;
        if (self >= 0) vm_.setI(self, ent);
        vm_.call(f);
        const bool skip = vm_.f(Vm::kReturn) != 0;
        if (self >= 0) vm_.setI(self, before);
        if (skip || !vm_.alive(ent)) return;
    }
    seen(ent);
}

// ponytail: poses are not blended (.frame2, .lerpfrac), as nothing else we draw is; alpha and scale when a module uses them.
void CsqcHost::seen(int ent) {
    SceneEntity se;
    se.model = modelName(whole(vm_.ef(ent, e("modelindex"))));
    if (se.model.empty()) return;
    se.frame = whole(vm_.ef(ent, e("frame")));
    se.skinnum = whole(vm_.ef(ent, e("skin")));
    copy(vm_.ev(ent, e("origin")).data(), se.origin);
    copy(vm_.ev(ent, e("angles")).data(), se.angles);
    if (whole(vm_.ef(ent, e("renderflags"))) & 1) out_.weapons.push_back(std::move(se));  // RF_VIEWMODEL
    else out_.entities.push_back(std::move(se));
}

void CsqcHost::property(Vm& vm) {
    const int what = whole(vm.f(Vm::arg(0))), group = what >= 11 && what <= 14 ? 11 : what >= 15 && what <= 18 ? 15 : what >= 33 && what <= 36 ? 33 : 0;
    Vec now{}, eye = vec(out_.origin);
    eye[2] += 22;
    if (group) now = group == 11 ? eye : group == 15 ? vec(out_.angles) : vec(in_.angles);
    else if (what == 4 || what == 204 || what == 205) now = {static_cast<float>(in_.width), static_cast<float>(in_.height), 0};
    if (vm.argc() < 2) {
        vm.setV(Vm::kReturn, group && what != group ? Vec{now[static_cast<size_t>(what - group - 1)], 0, 0} : now);
        return;
    }
    vm.setV(Vm::kReturn, {1, 0, 0});
    if (!group) return;  // ponytail: no viewport, field of view or HUD switches of the module's yet
    if (what == group) now = vm.v(Vm::arg(1));
    else now[static_cast<size_t>(what - group - 1)] = vm.f(Vm::arg(1));
    if (group == 33) {  // where the player looks from now on, as when the server turns them
        copy(now.data(), in_.angles);
        copy(now.data(), p_.setAngles);
        p_.setAngleCount++;
        return;
    }
    if (!inFrame_) return;
    if (group == 11) { now[2] -= 22; copy(now.data(), out_.origin); out_.moved = true; }
    else { copy(now.data(), out_.angles); out_.turned = true; }
}

void CsqcHost::sound(int entity, int channel, std::string name, float volume, float attenuation, const Vec& pos) {
    if (sounds_.size() < 256) sounds_.push_back({-1000 - entity, channel, std::move(name), volume, attenuation, {pos[0], pos[1], pos[2]}});
}

// getentity: what the engine draws, by the server's number.
Vec CsqcHost::entityState(int number, int field) const {
    const Motion* motion = in_.motion;
    Motion::Pose at;
    int index = 0, frame = 0, skin = 0, effects = 0;
    auto place = [&](const float* org, const float* ang) {
        if (motion) at = motion->entity(number, org, ang);
        else { copy(org, at.origin); copy(ang, at.angles); }
    };
    bool found = false;
    if (number >= 1 && number <= kMaxClients) {
        const PlayerState& s = p_.playerStates[static_cast<size_t>(number - 1)];
        if ((found = playerCurrent(p_, number - 1))) {
            if (motion) at = motion->player(number - 1, s);
            else { copy(s.origin, at.origin); copy(s.viewangles, at.angles); }
            index = s.modelindex; frame = s.frame; skin = s.skinnum; effects = s.effects;
        }
    } else if (p_.rdValid) {
        if (number > 0 && static_cast<size_t>(number) < p_.rdEntities.size() && p_.rdEntities[static_cast<size_t>(number)].number == number) {
            const RdEntity& r = p_.rdEntities[static_cast<size_t>(number)];
            found = true;
            place(r.origin, r.angles);
            index = r.modelindex; frame = r.frame; skin = r.skinnum; effects = static_cast<int>(r.effects);
        }
    } else if (p_.validSequence) {
        for (const EntityState& s : p_.frames[p_.validSequence & kUpdateMask].entities)
            if (s.number == number) {
                found = true;
                place(s.origin, s.angles);
                index = s.modelindex; frame = s.frame; skin = s.skinnum; effects = s.effects;
            }
    }
    if (field == -1) return {static_cast<float>(p_.rdValid ? p_.rdEntities.size() : kMaxEdicts), 0, 0};
    if (!found) return {};
    auto one = [](int x) { return Vec{static_cast<float>(x), 0, 0}; };
    switch (field) {
        case 0: return one(1);
        case 1: return vec(at.origin);
        case 11: return one(skin);
        case 200: return one(index);
        case 202: return one(effects);
        case 203: return one(frame);
        case 204: return vec(at.angles);
        default: return {};  // ponytail: axes, boxes and colours when a module asks for them
    }
}

void CsqcHost::addBuiltins() {
    constexpr int R = Vm::kReturn;
    auto arg = [](int n) { return Vm::arg(n); };
    auto on = [&](int n, Vm::Builtin f) { vm_.builtin(n, std::move(f)); };

    on(2, [=, this](Vm& m) { const int x = m.i(arg(0)); m.setEv(x, fOrigin_, m.v(arg(1))); link(x); });
    on(3, [=, this](Vm& m) { const std::string name = m.s(arg(1)); setModel(m.i(arg(0)), modelIndex(name), name); });
    on(4, [=, this](Vm& m) {
        const int x = m.i(arg(0));
        const Vec lo = m.v(arg(1)), hi = m.v(arg(2));
        m.setEv(x, e("mins"), lo);
        m.setEv(x, e("maxs"), hi);
        m.setEv(x, e("size"), {hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]});
        link(x);
    });
    on(333, [=, this](Vm& m) { const int i = whole(m.f(arg(1))); setModel(m.i(arg(0)), i, modelName(i)); });
    on(200, [=, this](Vm& m) { m.setF(R, static_cast<float>(modelIndex(m.s(arg(0))))); });
    on(334, [=, this](Vm& m) { m.setS(R, modelName(whole(m.f(arg(0))))); });
    on(20, [=, this](Vm& m) { modelIndex(m.s(arg(0))); });
    on(19, [](Vm&) {});  // sounds are read when they first play

    on(16, [=, this](Vm& m) { trace(m.v(arg(0)), m.v(arg(1)), nullptr, nullptr, m.i(arg(3))); });
    on(90, [=, this](Vm& m) { const Vec lo = m.v(arg(1)), hi = m.v(arg(2)); trace(m.v(arg(0)), m.v(arg(3)), &lo, &hi, m.i(arg(5))); });
    on(41, [=, this](Vm& m) { m.setF(R, static_cast<float>(world_ ? world_->pointContents(m.v(arg(0)).data()) : static_cast<int>(kContentsEmpty))); });
    on(345, [=, this](Vm& m) { m.setF(R, inputState(whole(m.f(arg(0))))); });
    on(347, [=, this](Vm& m) { physics(m.i(arg(0))); });

    on(45, [=, this](Vm& m) {
        if (m.s(arg(0)) == "cl_pext_lagteleport") { m.setF(R, (p_.ext.mvd1 & kMvdLagTeleport) != 0); return; }  // what this server does
        m.setF(R, std::strtof(cvar_(m.s(arg(0))).c_str(), nullptr));
    });
    on(448, [=, this](Vm& m) { m.setS(R, cvar_(m.s(arg(0)))); });
    on(349, [=, this](Vm& m) { m.setF(R, p_.mvd ? 2 : 0); });
    on(354, [=, this](Vm& m) { const auto it = p_.serverinfo.find(m.s(arg(0))); m.setS(R, it == p_.serverinfo.end() ? std::string() : it->second); });
    auto playerKey = [=, this](Vm& m) {  // ponytail: no negative numbers (places on the scoreboard), only the userinfo's keys
        const int n = whole(m.f(arg(0)));
        return n >= 0 && n < kMaxClients ? infoStr(p_.players[static_cast<size_t>(n)].userinfo, m.s(arg(1))) : std::string();
    };
    on(348, [=](Vm& m) { m.setS(R, playerKey(m)); });
    vm_.builtin("getplayerkeyfloat", [=](Vm& m) {
        const std::string v = playerKey(m);
        m.setF(R, !v.empty() ? std::strtof(v.c_str(), nullptr) : m.argc() > 2 ? m.f(arg(2)) : 0);
    });
    on(330, [=, this](Vm& m) { const int i = whole(m.f(arg(0))); m.setI(R, i >= 0 && i < 256 ? whole(p_.statNumbers[static_cast<size_t>(i)]) : 0); });
    on(331, [=, this](Vm& m) {  // with a first bit and a count, those bits of the whole number
        const int i = whole(m.f(arg(0)));
        const float x = i >= 0 && i < 256 ? p_.statNumbers[static_cast<size_t>(i)] : 0;
        if (m.argc() < 2) { m.setF(R, x); return; }
        const int first = std::clamp(whole(m.f(arg(1))), 0, 31), count = std::clamp(m.argc() > 2 ? whole(m.f(arg(2))) : 1, 0, std::min(31, 32 - first));
        const uint32_t bits = static_cast<uint32_t>(i < 32 && i >= 0 ? p_.stats[static_cast<size_t>(i)] : whole(x));
        m.setF(R, static_cast<float>(bits >> first & ((1u << count) - 1)));
    });
    on(332, [=, this](Vm& m) { const auto it = p_.statTexts.find(whole(m.f(arg(0)))); m.setS(R, it == p_.statTexts.end() ? std::string() : it->second); });
    on(504, [=, this](Vm& m) { m.setV(R, entityState(whole(m.f(arg(0))), whole(m.f(arg(1))))); });
    on(339, [=](Vm& m) {
        std::string s;
        for (int n = 0; n < m.argc(); n++) s += m.s(arg(n));
        std::printf("[csqc] %s", s.c_str());
    });

    on(300, [this](Vm&) {
        if (!inFrame_) return;
        out_ = CsqcView{};
        copy(in_.origin, out_.origin);
        copy(in_.velocity, out_.velocity);
        copy(in_.angles, out_.angles);
    });
    on(301, [=, this](Vm& m) {
        if (!inFrame_) return;
        const int mask = whole(m.f(arg(0)));
        if (mask & 1) out_.engineEntities = true;
        if (mask & 2) out_.engineWeapon = true;
        for (int n = 1; n < m.edictCount(); n++)
            if (m.alive(n) && (whole(m.ef(n, e("drawmask"))) & mask)) addEntity(n, true);
    });
    on(302, [=, this](Vm& m) { if (inFrame_) addEntity(m.i(arg(0)), false); });
    on(303, [this](Vm& m) { property(m); });
    on(309, [this](Vm& m) { property(m); });
    on(304, [this](Vm&) { if (inFrame_) out_.drawn = true; });
    on(305, [=, this](Vm& m) {  // the renderer keeps Quake's brightness, so only the tint is taken
        const Vec o = m.v(arg(0)), c = m.v(arg(2));
        const float mean = (c[0] + c[1] + c[2]) / 3, radius = m.f(arg(1));
        if (inFrame_ && mean > 0 && radius > 0 && out_.lights.size() < 64) out_.lights.push_back({{o[0], o[1], o[2]}, std::min(radius, 1000.0f), {c[0] / mean, c[1] / mean, c[2] / mean}});
        m.setF(R, static_cast<float>(out_.lights.size()));
    });
    on(640, [=, this](Vm& m) {  // V_CalcRefdef
        const int x = m.i(arg(0));
        if (!inFrame_ || !m.alive(x)) return;
        copy(m.ev(x, e("origin")).data(), out_.origin);
        copy(m.ev(x, e("velocity")).data(), out_.velocity);
        copy(in_.angles, out_.angles);
        in_.onground = whole(m.ef(x, e("flags"))) & kOnGround;
        out_.moved = true;
        out_.turned = false;
        climb();  // now: a module's lightning starts under the eye
    });

    on(335, [=, this](Vm& m) {
        const std::string name = m.s(arg(0));
        auto it = std::find(particles_.begin() + 1, particles_.end(), name);
        if (it == particles_.end() && particles_.size() < 1024) it = particles_.insert(particles_.end(), name);
        m.setF(R, it == particles_.end() ? 0 : static_cast<float>(it - particles_.begin()));
    });
    on(336, [=, this](Vm& m) {
        const int effect = whole(m.f(arg(0))), ent = m.i(arg(1));
        if (effect <= 0 || static_cast<size_t>(effect) >= particles_.size() || out_.trails.size() >= 256) return;
        const uint32_t flags = trailFlags(particles_[static_cast<size_t>(effect)]);
        const Vec from = m.v(arg(2)), to = m.v(arg(3));
        if (!flags || from == to) return;
        const auto [it, fresh] = flights_.try_emplace(ent, Flight{nextFlight_, from});
        Flight& f = it->second;
        if (fresh || std::hypot(f.at[0] - from[0], f.at[1] - from[1], f.at[2] - from[2]) > 1) f.key = nextFlight_++;  // another shot took the entity
        f.at = to;
        out_.trails.push_back({f.key, flags, {from[0], from[1], from[2]}, {to[0], to[1], to[2]}});
    });
    on(421, [=, this](Vm& m) { p_.addEffect(3, m.v(arg(0)).data(), clock_); });   // TE_EXPLOSION
    on(426, [=, this](Vm& m) { p_.addEffect(11, m.v(arg(0)).data(), clock_); });  // TE_TELEPORT
    for (int type : {1, 2, 3}) on(427 + type, [=, this](Vm& m) {  // te_lightning1..3: owners past every server entity
        Beam b;
        b.entity = kRdMaxEdicts + m.i(arg(0));
        b.type = type;
        copy(m.v(arg(1)).data(), b.start);
        copy(m.v(arg(2)).data(), b.end);
        const bool gone = std::equal(b.start, b.start + 3, b.end);  // no length: how a module takes its beam back
        b.endTime = gone ? 0 : clock_ + 0.2;
        p_.addBeam(b);
    });

    on(8, [=, this](Vm& m) {
        const int x = m.i(arg(0));
        Vec o = m.ev(x, e("origin"));
        if (brush(x)) {
            const Vec lo = m.ev(x, e("mins")), hi = m.ev(x, e("maxs"));
            for (size_t k = 0; k < 3; k++) o[k] += (lo[k] + hi[k]) / 2;
        }
        const float volume = m.f(arg(3));
        sound(x, whole(m.f(arg(1))), volume < 0 ? std::string() : m.s(arg(2)), volume, m.f(arg(4)), o);
    });
    on(483, [=, this](Vm& m) { sound(0, 0, m.s(arg(1)), m.f(arg(2)), m.f(arg(3)), m.v(arg(0))); });
    on(177, [=, this](Vm& m) {
        sound(-1, m.argc() > 1 ? whole(m.f(arg(1))) : 0, m.s(arg(0)),
              m.argc() > 2 ? std::clamp(m.f(arg(2)), 0.0f, 1.0f) : 1.0f, 0, {});
    });
}

}  // namespace qw
