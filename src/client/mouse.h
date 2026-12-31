// The mouse between the hand and the view: m_filter, and ezQuake's acceleration (m_accel* and m_accel_type 1 to 7).
#pragma once
#include <cstdint>
#include <functional>
#include <string>
#include <vector>

namespace qw {

// Reads one of the m_* variables.
// cl_socd, with both side keys held: 0 they cancel out, 1 the last one pressed wins, 2 always the left, 3 always the right.
inline int sideOf(bool left, bool right, bool rightLast, int socd) {
    if (!left || !right || socd < 1 || socd > 3) return right - left;
    return (socd == 1 ? rightLast : socd == 3) ? 1 : -1;
}

// sv_safestrafe / cl_safestrafe: a strafe starts only after `least` commands without one, as MVDSV counts them
// (SV_ApplySafestrafe). The server cuts the others; cutting them here too keeps the prediction right.
struct SafeStrafe {
    int still = 0, dir = 0;  // commands without a strafe since the last one; the side it went to, 0 once stopped
    int next(int side, int least) {
        const int to = (side > 0) - (side < 0);
        if (to && (least <= 0 || to == dir || (!dir && still >= least))) { dir = to; return side; }
        if (dir) still = 0;
        dir = 0;
        still++;
        return 0;
    }
};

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

// How many reports a second the mouse really delivers, from the time each one arrived. A mouse reports only while it moves, and a
// slow hand gives it nothing to say in some of its turns: only quick movement tells whether reports are missing.
class MouseRate {
public:
    struct Result {
        int hz = 0;        // the rate the mouse is set to, 125 to 8000; 0 = not enough movement yet
        int reached = 0;   // the most in a tenth of a second
        int full = 0;      // percent of the quick movement that came at 90% of hz or more
        float gap = 0;     // ms, the longest silence within quick movement
    };
    void add(uint64_t ns, float dx, float dy);
    Result result() const;
    void reset() { *this = {}; }

private:
    struct Window { float hz, gap; bool quick; };
    std::vector<Window> windows_;  // the newest kMost, in no order
    size_t next_ = 0;
    uint64_t begin_ = 0, last_ = 0, gap_ = 0;
    int reports_ = 0;
    double moved_ = 0;
};

// The multiplier of m_accel_type at a speed in counts per millisecond, before m_accel_senscap.
double mouseAccel(double speed, const MouseVar& var);

}  // namespace qw
