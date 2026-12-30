#include "client/motion.h"

#include <algorithm>
#include <optional>

#include "client/scene.h"  // newestPlayerSequence, playerCurrent

namespace qw {

namespace {
constexpr double kFade = 0.04;             // seconds for a correction to shrink to a third
constexpr double kMaxAhead = 0.1;          // a silent source: things stop after this long
constexpr float kSnap = 64, kSnapSpeed = 3000;  // farther and faster than any move: a teleport

float fadeAfter(double t) { return static_cast<float>(std::exp(-t / kFade)); }
float fadeAfter(double t, float smooth) { return smooth < 0.1f ? 0 : fadeAfter(t / std::min(smooth, 2.0f)); }
float fadeAfter(double t, const Motion::View& v) {
    if (!v.lerp || v.lerpTime <= 0) return 0;
    return static_cast<float>(v.lerp == 1 ? std::max(0.0, 1 - t / v.lerpTime) : std::exp(-t / v.lerpTime));
}
float length(const float* v) { return std::sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]); }
}  // namespace

Motion::Pose Motion::at(const Track& t, float fade) const {
    const float ahead = static_cast<float>(std::min(now_ - t.late - t.t, t.steady ? kMaxAhead : 0.0));
    const float turned = std::min(ahead, static_cast<float>(step_ * 0.5));  // a flick is not guessed far
    const float leg = t.leg > 0 && ahead > 0 ? std::min(ahead / t.leg, 2.0f) : -1;
    Pose p;
    for (int k = 0; k < 3; k++) {
        const float o = leg < 0 ? t.org[k] + t.vel[k] * ahead
                      : leg < 1 ? t.org[k] + (t.path[0][k] - t.org[k]) * leg
                                : t.path[0][k] + (t.path[1][k] - t.path[0][k]) * (leg - 1);
        p.origin[k] = o + t.errOrg[k] * fade;
        p.angles[k] = t.ang[k] + t.turn[k] * turned + t.errAng[k] * fade;
        p.velocity[k] = t.vel[k];
    }
    return p;
}

void Motion::frame(const SvcParser& p, double now, const View& v) {
    if (p.servercount != servercount_ || now < now_ || now - now_ > 1) {  // another map, a demo jump, a long stop
        reset();
        servercount_ = p.servercount;
    }
    now_ = now;
    raw_ = v.raw;
    ownSlot_ = -1;
    const int players = newestPlayerSequence(p), newest = std::max(players, p.validSequence);
    if (newest != sequence_) take(p, v, newest, players);  // a packet with only text or sounds says nothing here
    fade_ = fadeAfter(now_ - taken_);
    playerFade_ = v.playing && v.guess ? fadeAfter(now_ - taken_, v) : fade_;
}

void Motion::take(const SvcParser& p, const View& v, int newest, int players) {
    const float otherFade = fadeAfter(now_ - taken_), playerFade = v.playing && v.guess ? fadeAfter(now_ - taken_, v) : otherFade;
    // When the packet was due: one every step_, pulled a little towards each arrival. Taken as they arrive, the network's
    // jitter would look like things speeding up and slowing down. An MVD has the exact times.
    const bool first = !packets_;
    const int gap = p.mvd ? 1 : std::max(1, newest - sequence_);
    const double due = packet_ + step_ * gap;
    packet_ = first || p.mvd || std::fabs(p.now - due) > 0.1 ? p.now : due + (p.now - due) * 0.1;
    if (!first && p.now - arrival_ < 0.25) step_ += ((p.now - arrival_) / gap - step_) * (p.mvd ? 0.3 : 0.05);
    step_ = std::clamp(step_, 0.002, 0.1);
    // Entities only move when the server runs its physics, which is not once per packet; it says when that was.
    double stamp = packet_, shift = 0;  // the source's clock; ours minus it
    if (!p.mvd && (p.ext.fte & kFteAccurateTimings) && p.stats[kStatTime] > 0) {
        const double t = p.stats[kStatTime] * 0.001, off = packet_ - t;
        offset_ = std::fabs(off - offset_) > 0.25 ? off : offset_ + (off - offset_) * 0.1;
        stamp = t;
        shift = offset_;
    }
    ++packets_;
    sequence_ = newest;
    arrival_ = p.now;
    taken_ = now_;

    std::optional<Solids> solids;
    const Movevars moves = movevars(p);
    // vel: what the source says; none = from the last two samples. s: a player to move ahead (CL_PredictUsercmd).
    auto sample = [&](size_t i, int model, double stamp, double shift, double late, const float* org, const float* ang, const float* vel, const PlayerState* s) {
        if (i >= tracks_.size()) tracks_.resize(i + 1);
        Track& k = tracks_[i];
        const double dt = stamp - k.stamp;
        const float d[3] = {org[0] - k.org[0], org[1] - k.org[1], org[2] - k.org[2]};
        const float far = length(d);
        const bool fresh = !k.packet || k.packet != packets_ - 1 || k.model != model || (far > kSnap && far > kSnapSpeed * std::max(dt, step_));
        Pose was;
        if (fresh) k = Track{};  // new, or somewhere else at once: nothing to blend from
        else was = at(k, i < kMaxClients ? playerFade : otherFade);
        if (fresh || dt > 0.0005) {
            float change[3];
            for (int j = 0; j < 3; j++) {
                const float to = vel ? vel[j] : fresh ? 0 : static_cast<float>(d[j] / dt);
                change[j] = to - k.vel[j];
                k.vel[j] = to;
                if (!fresh) k.turn[j] = static_cast<float>(angleDiff(ang[j], k.ang[j]) / dt);
            }
            k.steady = vel || k.seen < 2 || length(change) < 20 + 0.2f * length(k.vel);
            k.stamp = stamp;
            k.seen++;
        }
        k.t = k.stamp + shift;
        if (p.paused) for (int j = 0; j < 3; j++) k.vel[j] = k.turn[j] = 0;
        for (int j = 0; j < 3; j++) { k.org[j] = org[j]; k.ang[j] = ang[j]; }
        k.packet = packets_;
        k.model = model;
        k.late = late;
        k.leg = 0;
        // Only the lead gets shorter: with less of the time since the packet too, they would tremble at every packet.
        if (vel && late < 0) {
            if (v.half) k.late *= 0.5;
            if (v.scale && moves.maxspeed > 0) k.late *= std::min(1.0f, (std::fabs(vel[0]) + std::fabs(vel[1]) + std::fabs(vel[2])) / moves.maxspeed);
        }
        if (s && !p.paused) {  // far enough for the next packet to be lost
            if (!solids) {
                solids = solidsOf(p);
                solids->ents.insert(solids->ents.end(), v.lifts.begin(), v.lifts.end());
            }
            k.leg = static_cast<float>(std::clamp((packet_ - k.t - k.late + 2 * step_) / 2, 0.01, 0.05));
            Usercmd u;
            PmoveState m = pmoveState(p, *s);
            for (int j = 0; j < 3; j++) u.angles[j] = ang[j];
            u.forward = s->move[0]; u.side = s->move[1]; u.up = s->move[2];
            for (float* stop : {k.path[0], k.path[1]}) {
                playerMove(*v.world, solids->ents, moves, pmoveCmd(u, k.leg * 1000), m);
                std::copy(m.origin, m.origin + 3, stop);
            }
        }
        if (fresh) return;
        const Pose is = at(k, 0);
        for (int j = 0; j < 3; j++) { k.errOrg[j] = was.origin[j] - is.origin[j]; k.errAng[j] = angleDiff(was.angles[j], is.angles[j]); }
    };
    // MVDSV's lag compensation puts the others 1/77 s after the newest packet we had when we shot, 20 ms with a ping
    // from 20 ms up (SV_ExecuteClientMessage; about where ezQuake draws them). That packet is half an interval old on average.
    const double ahead = (p.players[p.playernum].ping < 20 ? 1 / 77.0 : 0.02) - step_ / 2;
    for (int j = 0; j < kMaxClients; j++) {
        const PlayerState& s = p.playerStates[j];
        if (!s.sequence || s.sequence != players) continue;
        const bool guess = v.playing && v.guess && j != p.playernum;
        // msec: how long before this packet the server ran that player's last command
        sample(static_cast<size_t>(j), 0, packet_ - s.msec * 0.001, 0, guess ? -ahead : step_, s.origin, s.viewangles,
               guess ? s.velocity : nullptr, guess && v.world ? &s : nullptr);
    }
    auto entity = [&](int number, int model, const float* org, const float* ang) {
        // a door or a lift stops at once: guessed ahead it would bounce
        const bool brush = model > 0 && static_cast<size_t>(model) < p.models.size() && p.models[model][0] == '*';
        sample(static_cast<size_t>(kMaxClients + number), model, stamp, shift, v.playing && !brush ? 0 : step_, org, ang, nullptr, nullptr);
    };
    if (p.validSequence)
        for (const EntityState& e : p.frames[p.validSequence & kUpdateMask].entities)
            if (e.number > 0) entity(e.number, e.modelindex, e.origin, e.angles);
    if (p.rdValid)
        for (const RdEntity& e : p.rdEntities)
            if (e.number > kMaxClients) entity(e.number, e.modelindex, e.origin, e.angles);
}

Motion::Pose Motion::shown(size_t i, const float origin[3], const float angles[3]) const {
    const Track* t = packets_ && i < tracks_.size() && tracks_[i].packet == packets_ ? &tracks_[i] : nullptr;
    if (t && !raw_) return at(*t, i < kMaxClients ? playerFade_ : fade_);
    Pose p{{origin[0], origin[1], origin[2]}, {angles[0], angles[1], angles[2]}, {0, 0, 0}};
    if (t) std::copy(t->vel, t->vel + 3, p.velocity);
    return p;
}

Motion::Pose Motion::player(int slot, const PlayerState& raw) const {
    return slot == ownSlot_ ? own_ : shown(static_cast<size_t>(slot), raw.origin, raw.viewangles);
}

Motion::Pose Motion::entity(int number, const float origin[3], const float angles[3]) const {
    return shown(static_cast<size_t>(kMaxClients + number), origin, angles);
}

void addPlayers(Solids& to, const SvcParser& p, const Motion& m) {
    for (int j = 0; j < kMaxClients; j++) {
        const PlayerState& s = p.playerStates[j];
        const bool solid = p.zext() & kZExtPfSolid ? s.flags & kPfSolid : !(s.flags & kPfDead);
        if (j == p.playernum || !solid || !s.modelindex || !playerCurrent(p, j)) continue;
        const Motion::Pose at = m.player(j, s);
        to.ents.push_back({Collision::kPlayerBox, {at.origin[0], at.origin[1], at.origin[2]}});
        to.numbers.push_back(0);
    }
}

void OwnView::frame(const SvcParser& p, const Collision& c, const PendingMoves& in, const Motion& m) {
    if (p.paused && have_) return;
    if (!predict) {
        have_ = false;
        base_ = Base{};
        base_.state = pmoveState(p, p.playerStates[p.playernum]);
        std::copy(base_.state.origin, base_.state.origin + 3, origin);
        std::copy(base_.state.velocity, base_.state.velocity + 3, velocity);
        playerMove(c, solidsOf(p).ents, movevars(p), pmoveCmd(Usercmd{}, 1), base_.state);  // for the ground and the water
        onground = base_.state.onground;
        stairs_ = Stairs{origin[2]};
        return;
    }
    const double now = m.now();
    const float dt = have_ ? static_cast<float>(std::clamp(now - last_, 0.0, 0.1)) : 0.0f;
    last_ = now;
    const int answered = p.playerStates[p.playernum].sequence;

    // Where the lift under us is drawn, minus where the packet of this base has it.
    auto lift = [&](const Base& b, int number, float out[3], float* z) {
        out[0] = out[1] = out[2] = 0;
        for (size_t i = 1; number > 0 && i < b.solids.ents.size(); i++)
            if (b.solids.numbers[i] == number) {
                const float* raw = b.solids.ents[i].origin;
                const float none[3] = {0, 0, 0};
                const Motion::Pose at = m.entity(number, raw, none);
                for (int k = 0; k < 3; k++) out[k] = at.origin[k] - raw[k];
                if (z) *z = at.origin[2];
                return;
            }
    };
    auto play = [&](const Base& b) {  // the base, then the command being typed for as long as it has been typed
        PmoveState s = b.state;
        const float ms = std::min(in.ms + static_cast<float>(in.msec * (in.sequence - b.sent)), 100.0f);
        if (ms > 0) playerMove(c, b.solids.ents, movevars(p), pmoveCmd(in.held, ms), s);
        return s;
    };

    Base next;
    const bool fresh = !have_ || in.sequence != base_.sent || answered != base_.answered;
    if (fresh) {
        next.solids = solidsOf(p);
        addPlayers(next.solids, p, m);
        next.state = predictOwn(p, c, next.solids, in, waterjump_);
        next.sent = in.sequence;
        next.answered = answered;
    }
    const Base& b = fresh ? next : base_;
    const PmoveState s = play(b);
    const int ground = s.onground && s.ground > 0 ? b.solids.numbers[static_cast<size_t>(s.ground)] : 0;
    float ride[3], z = 0;
    lift(b, ground, ride, &z);
    float at[3];
    for (int k = 0; k < 3; k++) { at[k] = s.origin[k] + ride[k]; velocity[k] = s.velocity[k]; }

    bool jumped = !have_;
    if (have_ && (fresh || ground != ground_)) {  // the news moved us: keep what was shown and let the difference fade
        const PmoveState o = fresh ? play(base_) : s;
        float oldRide[3];
        lift(base_, ground_, oldRide, nullptr);
        const float f = fadeAfter(now - errAt_, smooth);
        for (int k = 0; k < 3; k++) {
            const float gap = o.origin[k] + oldRide[k] - at[k];
            err_[k] = err_[k] * f + gap;
            if (k == 2) stairs_.z -= gap;  // a correction is no stair
        }
        errAt_ = now;
        if (length(err_) > kSnap) { err_[0] = err_[1] = err_[2] = 0; jumped = true; }  // teleport, respawn
    }
    if (ground && ground == ground_) stairs_.z += z - groundZ_;  // neither is a lift
    ground_ = ground;
    groundZ_ = z;
    if (fresh) base_ = std::move(next);
    have_ = true;

    if (jumped) stairs_ = Stairs{at[2]};
    onground = s.onground;
    const float f = fadeAfter(now - errAt_, smooth);
    for (int k = 0; k < 3; k++) origin[k] = at[k] + err_[k] * f;
    origin[2] += stairs_.step(at[2], s.onground, dt);
}

}  // namespace qw
