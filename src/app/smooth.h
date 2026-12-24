// --selftest: whether what is on screen moves on every frame, and as evenly as its speed says. A thing drawn from raw
// packets stands still in most frames of a fast screen; that is what "not smooth" looks like, at any frame rate.
#pragma once
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <map>
#include <vector>

namespace qw {

class Smooth {
public:
    // Once per frame for each thing: where it is drawn and the speed its source gives.
    void step(int id, const float at[3], const float vel[3], double now) {
        const float speed = std::hypot(vel[0], vel[1], vel[2]);
        const auto [it, isNew] = last_.try_emplace(id);
        Last& l = it->second;
        const double dt = now - l.time;
        const float moved = std::hypot(at[0] - l.at[0], at[1] - l.at[1], at[2] - l.at[2]);
        // slow things say nothing; a long gap or a long way is something new under the same number, or a teleport
        if (!isNew && dt > 0 && dt < 0.1 && moved < 64 && std::min(speed, l.speed) > 100) {
            const float should = (speed + l.speed) / 2 * static_cast<float>(dt);
            still_ += moved < should * 0.2f;
            off_.push_back(std::fabs(moved - should));
        }
        l = {{at[0], at[1], at[2]}, speed, now};
    }
    double stillShare() const { return off_.empty() ? 0 : static_cast<double>(still_) / static_cast<double>(off_.size()); }
    void report(const char* what) {
        if (off_.empty()) return;
        std::sort(off_.begin(), off_.end());
        auto part = [&](double q) { return off_[std::min(off_.size() - 1, static_cast<size_t>(q * static_cast<double>(off_.size())))]; };
        std::printf("qwnext: smooth %s: %zu steps, %.2f%% standing still, off their speed by: median %.3f, 99%% %.3f, worst %.2f units\n", what,
                    off_.size(), stillShare() * 100, part(0.5), part(0.99), off_.back());
    }

private:
    struct Last { float at[3] = {0, 0, 0}, speed = 0; double time = 0; };
    std::map<int, Last> last_;
    size_t still_ = 0;
    std::vector<float> off_;
};

}  // namespace qw
