// How the view moves by itself, as in ezQuake's cl_view.c: it leans while strafing (cl_rollangle), jolts when hurt
// (v_kicktime, v_kickroll, v_kickpitch) and recoils with the shots (v_gunkick). Only what is seen: the aim stays.
#pragma once
#include <algorithm>
#include <cmath>

namespace qw {

struct ViewKick {
    struct Vars { float rollAngle = 0, rollSpeed = 200, rollAlpha = 20, kickTime = 0, kickRoll = 0, kickPitch = 0; bool gunKick = false; };
    struct Out { float pitch = 0, roll = 0, forward = 0; };

    // damage: half of armour plus health, at least 10; side, front: where it came from, along right and forward.
    void hurt(float damage, float side, float front, const Vars& v) {
        hurtRoll_ = damage * side * v.kickRoll;
        hurtPitch_ = damage * front * v.kickPitch;
        hurtLeft_ = v.kickTime;
    }
    void shot(bool big) { ideal_ = big ? -4.0f : -2.0f; }

    // side: our speed to the right; dt: seconds since the last frame.
    Out step(float side, float dt, const Vars& v) {
        const float most = std::fabs(v.rollAngle), speed = std::max(v.rollSpeed, 1.0f);
        const float want = std::copysign(std::min(std::min(std::fabs(side) / speed, 1.0f) * most, 45.0f), side);
        const float turn = dt * v.rollAlpha * std::clamp(most, 2.0f, 45.0f);
        roll_ += std::clamp(want - roll_, -turn, turn);
        if (ideal_ < punch_) {
            punch_ = std::max(ideal_, punch_ - (ideal_ == -2 ? 20 : 40) * dt);
            if (punch_ <= ideal_) ideal_ = 0;
        } else punch_ = std::min(0.0f, punch_ + 20 * dt);
        Out o{0, roll_, 0};
        if (hurtLeft_ > 0 && v.kickTime > 0) {
            o.roll += hurtLeft_ / v.kickTime * hurtRoll_;
            o.pitch += hurtLeft_ / v.kickTime * hurtPitch_;
            hurtLeft_ -= dt;
        }
        if (v.gunKick) o.pitch += punch_ * 0.5f, o.forward = punch_;
        return o;
    }

private:
    float roll_ = 0, punch_ = 0, ideal_ = 0, hurtRoll_ = 0, hurtPitch_ = 0, hurtLeft_ = 0;
};

}  // namespace qw
