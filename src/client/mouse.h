// The mouse between the hand and the view: m_filter, and ezQuake's acceleration (m_accel* and m_accel_type 1 to 7).
#pragma once
#include <functional>
#include <string>

namespace qw {

// Reads one of the m_* variables.
// cl_socd, with both side keys held: 0 they cancel out, 1 the last one pressed wins, 2 always the left, 3 always the right.
inline int sideOf(bool left, bool right, bool rightLast, int socd) {
    if (!left || !right || socd < 1 || socd > 3) return right - left;
    return (socd == 1 ? rightLast : socd == 3) ? 1 : -1;
}

using MouseVar = std::function<std::string(const char*)>;

class Mouse {
public:
    struct Move { float x = 0, y = 0; };
    // Once per frame with what the mouse moved since the last one, in counts, and the frame's seconds. Returns the
    // movement times sensitivity and acceleration; m_yaw and m_pitch turn it into degrees.
    Move step(float dx, float dy, double seconds, float sensitivity, const MouseVar& var);
    void reset() { *this = {}; }

private:
    float oldX_ = 0, oldY_ = 0;
    double idle_ = 0;    // seconds of the frames without a movement since the last one with it
    double smooth_ = 0;  // m_accel_smooth: the speed so far
};

// The multiplier of m_accel_type at a speed in counts per millisecond, before m_accel_senscap.
double mouseAccel(double speed, const MouseVar& var);

}  // namespace qw
