#include "client/control.h"

#include <cmath>

namespace qw {

static constexpr float kPiece = 128, kReach = 320;
static constexpr double kKeeps = 10;  // seconds after the last one left

static uint64_t pieceKey(int x, int y, int z) {
    const auto part = [](int v) { return static_cast<uint64_t>(v + 0x8000) & 0xffff; };
    return part(x) << 32 | part(y) << 16 | part(z);
}

// Calls with the key and the distance of each piece within reach. ponytail: walls do not stop it; trace lines if that ever shows.
template <class F>
static void eachNear(const std::array<float, 3>& at, const F& f) {
    const auto cell = [](float v) { return static_cast<int>(std::floor(v / kPiece)); };
    for (int z = cell(at[2] - 64); z <= cell(at[2] + 64); z++)  // one floor, not those over and under it
        for (int y = cell(at[1] - kReach); y <= cell(at[1] + kReach); y++)
            for (int x = cell(at[0] - kReach); x <= cell(at[0] + kReach); x++) {
                const float away = std::hypot((static_cast<float>(x) + .5f) * kPiece - at[0], (static_cast<float>(y) + .5f) * kPiece - at[1]);
                if (away <= kReach) f(pieceKey(x, y, z), away);
            }
}

void MapControl::update(const std::string& game, const std::vector<Body>& bodies, double now) {
    if (game != game_ || now < last_) pieces_.clear(), held_ = {}, game_ = game, last_ = -1;
    if (last_ >= 0 && now - last_ < 0.1) return;
    last_ = now;
    for (const Body& b : bodies) {
        if (!std::isfinite(b.at[0] + b.at[1] + b.at[2]) || std::abs(b.at[0]) > 1e6f || std::abs(b.at[1]) > 1e6f || std::abs(b.at[2]) > 1e6f) continue;
        eachNear(b.at, [&](uint64_t key, float away) {
            const auto [it, added] = pieces_.try_emplace(key, Piece{b.side, now, away});
            if (!added && (it->second.when < now || away < it->second.away)) it->second = {b.side, now, away};  // two at once: the nearer
        });
    }
    held_ = {};
    for (auto it = pieces_.begin(); it != pieces_.end();)
        if (now - it->second.when > kKeeps) it = pieces_.erase(it);
        else held_[it->second.side ? 1 : 0]++, ++it;
}

std::array<int, 2> MapControl::around(const std::array<float, 3>& at) const {
    std::array<int, 2> n{};
    eachNear(at, [&](uint64_t key, float) {
        if (const auto it = pieces_.find(key); it != pieces_.end()) n[it->second.side ? 1 : 0]++;
    });
    return n;
}

int heldShare(const std::array<int, 2>& held) {
    const int all = held[0] + held[1];
    return all ? static_cast<int>(std::lround(100.0 * held[0] / all)) : -1;
}

}  // namespace qw
