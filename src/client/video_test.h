// video_test: tries the visual presets in the player's own window, from the heaviest down, and stays with the first one fast enough.
#pragma once
#include <algorithm>
#include <string>
#include <utility>
#include <vector>

namespace qw {

struct VideoTest {
    // Of the eight of the menu, the steps that only differ in cost: Faithful and Clear view are a matter of taste.
    static const std::vector<std::string>& ladder() {
        static const std::vector<std::string> all = {"maximo", "higheyecandy", "eyecandy", "medio", "competitivo", "minimo"};
        return all;
    }
    static constexpr double kSettle = 1, kMeasure = 1.5, kGiveUp = 45;  // seconds: after a change, of frames, without a map
    enum class Now { Waiting, Try, Done, Failed };

    float goal = 0;
    size_t step = 0;
    std::vector<std::pair<std::string, int>> results = {};  // preset, frames per second
    std::string chosen = {};

    // Twice what the screen shows: the test looks at an empty map, and a fight costs more.
    static float goalFor(float hz) { return std::max(240.0f, 2 * hz); }
    void start(float hz, double now) { *this = {}, goal = goalFor(hz), asked = now; }
    const std::string& preset() const { return ladder()[step]; }
    // Once a frame; READY: the map is there and nothing loads. Try: put preset() on.
    Now frame(double now, bool ready) {
        if (!ready) { since = -1; return now - asked > kGiveUp ? Now::Failed : Now::Waiting; }
        if (since < 0) since = now, frames = 0;
        if (now - since < kSettle) return Now::Waiting;
        if (frames++ == 0) { from = now; return Now::Waiting; }
        if (now - from < kMeasure) return Now::Waiting;
        results.push_back({preset(), static_cast<int>((frames - 1) / (now - from))});
        if (results.back().second >= goal) chosen = preset();
        else if (step + 1 < ladder().size()) { ++step, since = -1, asked = now; return Now::Try; }
        else chosen = std::max_element(results.begin(), results.end(), [](const auto& a, const auto& b) { return a.second < b.second; })->first;
        return Now::Done;
    }

private:
    double asked = 0, since = -1, from = 0;
    unsigned frames = 0;
};

}  // namespace qw
