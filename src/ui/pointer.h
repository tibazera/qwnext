// Our own mouse arrow: the shard of the Q in the logo, in the color of the menu. Over a button its bright side lights up; a
// click opens a ring around the tip, so one sees what was hit. The same triangles make the system's cursor (which moves
// without delay) and the arrow we draw ourselves (scr_cursor_sensitivity).
#pragma once

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <vector>

namespace qw {

enum class PointerLook { Still, Over, Hit };

inline constexpr int kPointerBox = 48, kPointerTip = 14;  // the side of its square, and how far in the tip stands, both ways

struct PointerTriangle { float at[3][2]; std::array<uint8_t, 3> color; };  // from the tip, one unit = a pixel at 1080 lines

inline std::vector<PointerTriangle> pointerShape(PointerLook look, int color) {
    using C = std::array<uint8_t, 3>;
    const C own{static_cast<uint8_t>(color >> 16), static_cast<uint8_t>(color >> 8), static_cast<uint8_t>(color)}, dark{6, 10, 18};
    const auto light = [&](float by) { C c{}; for (size_t i = 0; i < 3; i++) c[i] = static_cast<uint8_t>(static_cast<float>(own[i]) + (255 - static_cast<float>(own[i])) * by); return c; };
    std::vector<PointerTriangle> out;
    if (look == PointerLook::Hit)
        for (const auto& [in, to, c] : {std::tuple{7.0f, 12.5f, dark}, std::tuple{8.2f, 11.3f, light(0.35f)}})
            for (int i = 0; i < 32; i++) {
                const float a = static_cast<float>(i) * 0.19634954f, b = a + 0.19634954f;
                const float p[4][2] = {{in * std::cos(a), in * std::sin(a)}, {to * std::cos(a), to * std::sin(a)}, {to * std::cos(b), to * std::sin(b)}, {in * std::cos(b), in * std::sin(b)}};
                out.push_back({{{p[0][0], p[0][1]}, {p[1][0], p[1][1]}, {p[2][0], p[2][1]}}, c});
                out.push_back({{{p[0][0], p[0][1]}, {p[2][0], p[2][1]}, {p[3][0], p[3][1]}}, c});
            }
    const auto half = [&](std::array<float, 2> tip, std::array<float, 2> wing, std::array<float, 2> back, const C& c) { out.push_back({{{tip[0], tip[1]}, {wing[0], wing[1]}, {back[0], back[1]}}, c}); };
    half({-1.5f, -1.5f}, {4.6f, 27}, {13.8f, 13.8f}, dark), half({-1.5f, -1.5f}, {27, 4.6f}, {13.8f, 13.8f}, dark);  // the rim
    half({0.9f, 0.9f}, {5.9f, 23.2f}, {12.4f, 12.4f}, look == PointerLook::Still ? light(0.72f) : C{255, 255, 255});
    half({0.9f, 0.9f}, {23.2f, 5.9f}, {12.4f, 12.4f}, look == PointerLook::Still ? own : light(0.3f));
    return out;
}

// RGBA, not premultiplied, SIDE pixels wide and high; the tip is at SIDE * kPointerTip / kPointerBox.
inline std::vector<uint8_t> pointerPicture(PointerLook look, int color, int side) {
    constexpr int kFine = 4;
    const std::vector<PointerTriangle> shape = pointerShape(look, color);
    const float unit = static_cast<float>(kPointerBox) / static_cast<float>(side);
    std::vector<uint8_t> out(static_cast<size_t>(side) * static_cast<size_t>(side) * 4);
    for (int y = 0; y < side; y++)
        for (int x = 0; x < side; x++) {
            int sum[3] = {0, 0, 0}, hits = 0;
            for (int s = 0; s < kFine * kFine; s++) {
                const float px = (static_cast<float>(x) + (static_cast<float>(s % kFine) + 0.5f) / kFine) * unit - kPointerTip;
                const float py = (static_cast<float>(y) + (static_cast<float>(s / kFine) + 0.5f) / kFine) * unit - kPointerTip;
                for (size_t i = shape.size(); i-- > 0;) {  // the last one drawn is on top
                    const auto& a = shape[i].at;
                    const auto edge = [&](int p, int q) { return (a[q][0] - a[p][0]) * (py - a[p][1]) - (a[q][1] - a[p][1]) * (px - a[p][0]); };
                    const float u = edge(0, 1), v = edge(1, 2), w = edge(2, 0);
                    if (!((u >= 0 && v >= 0 && w >= 0) || (u <= 0 && v <= 0 && w <= 0))) continue;
                    for (size_t k = 0; k < 3; k++) sum[k] += shape[i].color[k];
                    hits++;
                    break;
                }
            }
            if (!hits) continue;
            uint8_t* p = &out[(static_cast<size_t>(y) * static_cast<size_t>(side) + static_cast<size_t>(x)) * 4];
            for (int k = 0; k < 3; k++) p[k] = static_cast<uint8_t>(sum[k] / hits);
            p[3] = static_cast<uint8_t>(hits * 255 / (kFine * kFine));
        }
    return out;
}

}  // namespace qw
