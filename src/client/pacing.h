// How many frames a second suit a screen, and when the next one is due. No I/O.
#pragma once
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <string>
#include <vector>

namespace qw {

struct ScreenMode {
    int w = 0, h = 0;
    float hz = 0;
    bool operator==(const ScreenMode&) const = default;
};
struct Display {
    ScreenMode now;                 // the screen the window is on, as it runs
    std::vector<ScreenMode> modes;  // what it can do, best first
    std::vector<std::string> screens;  // the monitors of the PC, by name
    std::vector<std::string> cards;  // gpuNames
    int mouseHz = 0;                // MouseRate: what the mouse delivers, 0 = not known yet
    bool dlss = false;              // this card and this build have DLSS
    bool tearFree = false;          // the driver can show the newest whole frame with V-sync off
    bool operator==(const Display&) const = default;
};

// QuakeWorld counts in 77ths of a second and the screen in its own rate. Where a multiple of one falls on a multiple of the
// other (28 x 77 = 2156 beside 6 x 360 = 2160), every refresh shows a frame of the same age and every packet leaves after
// the same number of frames. Up to three such rates from 500 to 2400, the closest matches, in rising order.
inline std::vector<int> smoothFps(double hz) {
    std::vector<std::pair<double, int>> all;
    if (hz < 30 || hz > 2400) return {};
    for (int k = 1; k * hz <= 2400; k++) {
        const double want = k * hz;
        const int fps = static_cast<int>(std::lround(want / 77)) * 77;
        const double off = std::fabs(fps - want) / want;
        if (fps >= 500 && off < 0.01) all.push_back({std::round(off * 1000), fps});  // a tenth of a percent is no difference
    }
    std::sort(all.begin(), all.end());
    std::vector<int> out;
    for (const auto& [off, fps] : all)
        if (out.size() < 3 && std::find(out.begin(), out.end(), fps) == out.end()) out.push_back(fps);
    std::sort(out.begin(), out.end());
    return out;
}

// For a screen that waits for the frame (G-Sync, FreeSync): a little under its rate, so that it never has to wait for the screen.
inline int variableFps(double hz) { return static_cast<int>(hz - hz * hz / 3600); }

// When the frame after the one due at `due` is due. A frame a little late does not push the next ones back, which would leave the
// rate below the one asked for; after a real stop the count starts again.
inline uint64_t nextDue(uint64_t due, uint64_t now, uint64_t slice) {
    return now > due + slice || due > now + slice ? now + slice : due + slice;
}

}  // namespace qw
