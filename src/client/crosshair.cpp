#include "client/crosshair.h"
#include "client/number.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>

namespace qw {

// Fractions of half the picture, but for the angles (degrees) and the number of segments.
struct Part { const char* name; float most; };
static constexpr Part kParts[] = {{"up", 1}, {"down", 1}, {"left", 1}, {"right", 1}, {"gap", 0.95f}, {"thickness", 1}, {"dot", 1}, {"ring", 1}, {"innerring", 1},
                                  {"rotate", 360}, {"segments", 64}, {"segmentgap", 0.95f}, {"segmentrotate", 360}, {"outline", 0.5f}};
enum { Up, Down, Left, Right, Gap, Thickness, Dot, Ring, InnerRing, Rotate, Segments, SegmentGap, SegmentRotate, Outline, kCount };
static constexpr const char* kPrefix = "crossvec/";

std::string vectorCrossName(const std::function<std::string(const std::string&)>& cvar, int size, bool rim) {
    std::string name = kPrefix + std::to_string(std::clamp(size, 8, 512)) + (rim ? "/1" : "/0");
    for (const Part& p : kParts) {
        const float v = qw::realOf(cvar(std::string("crosshairvec_") + p.name).c_str());
        char b[32];
        std::snprintf(b, sizeof b, "/%.4g", std::isfinite(v) ? std::clamp(v, p.most > 64 ? -p.most : 0.0f, p.most) : 0.0f);
        name += b;
    }
    return name;
}

std::optional<Picture> vectorCross(const std::string& name) {
    if (name.rfind(kPrefix, 0) != 0) return std::nullopt;
    float v[2 + kCount] = {};
    const char* at = name.c_str() + std::char_traits<char>::length(kPrefix);
    for (float& f : v) {
        char* end = nullptr;
        f = std::strtof(at, &end);
        if (end == at || !std::isfinite(f)) return std::nullopt;
        at = *end == '/' ? end + 1 : end;
    }
    const float* p = v + 2;
    const int size = std::clamp(static_cast<int>(v[0]), 8, 512);
    const bool rim = v[1] != 0;
    constexpr float kPi = 3.14159265f;
    const float half = static_cast<float>(size) / 2, stroke = std::max(p[Thickness], 0.01f) * half / 2, inner = p[Gap] * half, rad = kPi / 180;
    const float turn = p[Rotate] * rad, period = p[Segments] >= 1 ? 2 * kPi / std::floor(p[Segments]) : 0, lit = period / 2 * (1 - p[SegmentGap]);
    const auto edge = [](float distance) { return std::clamp(0.5f - distance, 0.0f, 1.0f); };  // one pixel of ramp, below 0 is inside
    // How much of the pixel at x, y from the middle the shape covers, once it grew by `grow` pixels.
    const auto cover = [&](float x, float y, float grow) {
        const float d = std::hypot(x, y), lx = x * std::cos(turn) + y * std::sin(turn), ly = y * std::cos(turn) - x * std::sin(turn);
        float c = p[Dot] > 0 ? edge(d - p[Dot] * half / 2 - grow) : 0;
        const auto line = [&](float length, float along, float across) {
            if (length <= 0) return;
            const float tip = std::min(inner + length * half, half - 1), middle = (inner + tip) / 2, qx = std::abs(along - middle) - (tip - inner) / 2 - grow, qy = std::abs(across) - stroke - grow;
            if (tip > inner) c = std::max(c, edge(std::hypot(std::max(qx, 0.0f), std::max(qy, 0.0f)) + std::min(std::max(qx, qy), 0.0f)));
        };
        line(p[Up], -ly, lx);
        line(p[Down], ly, lx);
        line(p[Left], -lx, ly);
        line(p[Right], lx, ly);
        for (const float ring : {p[Ring], p[InnerRing]}) {
            const float r = std::min(ring * half, half - stroke - 1);
            if (ring <= 0 || r <= 0) continue;
            float part = edge(std::abs(d - r) - stroke - grow);
            if (period > 0 && lit * r >= 1) {  // shorter than two pixels: whole
                const float a = std::atan2(y, x) - p[SegmentRotate] * rad;
                part *= edge((std::abs(a - period * std::floor(a / period + 0.5f)) - lit) * r - grow);
            }
            c = std::max(c, part);
        }
        return c;
    };
    Picture out;
    out.w = out.h = static_cast<uint32_t>(size);
    out.rgba.assign(static_cast<size_t>(size) * static_cast<size_t>(size) * 4, 255);
    for (int y = 0; y < size; y++)
        for (int x = 0; x < size; x++) {
            const float dx = static_cast<float>(x) + 0.5f - half, dy = static_cast<float>(y) + 0.5f - half, shape = cover(dx, dy, 0);
            const float a = rim ? cover(dx, dy, p[Outline] * half) * (1 - shape) : shape;  // under a see-through shape no outline shows
            out.rgba[(static_cast<size_t>(y) * static_cast<size_t>(size) + static_cast<size_t>(x)) * 4 + 3] = static_cast<uint8_t>(a * 255 + 0.5f);
        }
    return out;
}

}  // namespace qw
