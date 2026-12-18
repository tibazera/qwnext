#include "ui/hud.h"

#include <algorithm>

namespace qw {

void overlayRect(Overlay& o, float x, float y, float w, float h, const uint8_t c[4]) {
    const uint32_t v = static_cast<uint32_t>(o.vertices.size()), first = static_cast<uint32_t>(o.indices.size());
    o.vertices.push_back({{x, y}, {c[0], c[1], c[2], c[3]}, {0, 0}});
    o.vertices.push_back({{x + w, y}, {c[0], c[1], c[2], c[3]}, {0, 0}});
    o.vertices.push_back({{x + w, y + h}, {c[0], c[1], c[2], c[3]}, {0, 0}});
    o.vertices.push_back({{x, y + h}, {c[0], c[1], c[2], c[3]}, {0, 0}});
    for (uint32_t i : {0u, 1u, 2u, 0u, 2u, 3u}) o.indices.push_back(v + i);
    if (!o.draws.empty() && o.draws.back().texture == 0 && !o.draws.back().scissor &&
        o.draws.back().firstIndex + o.draws.back().indexCount == first)
        o.draws.back().indexCount += 6;
    else
        o.draws.push_back({first, 6, 0});
}

namespace {
// Shortens s with "..." to fit maxWidth pixels (empty if even "..." does not fit).
std::string fit(const Font& f, std::string s, float maxWidth) {
    if (f.width(s) <= maxWidth) return s;
    while (!s.empty()) {
        do s.pop_back(); while (!s.empty() && (static_cast<unsigned char>(s.back()) & 0xC0) == 0x80);  // whole UTF-8 chars
        if (!s.empty() && (static_cast<unsigned char>(s.back()) & 0xC0) == 0xC0) s.pop_back();
        if (f.width(s + "...") <= maxWidth) return s + "...";
    }
    return f.width("...") <= maxWidth ? "..." : "";
}
}  // namespace

void buildHud(Overlay& o, const Font& f, const HudState& s, int width, int height) {
    const float pad = 10, bar = static_cast<float>(f.lineHeight()) + 2 * pad;
    const float y = static_cast<float>(height) - bar;
    const uint8_t panel[4] = {0, 0, 0, 170};  // premultiplied: black at 67%
    const uint8_t accent[4] = {40, 170, 230, 255};
    const uint8_t white[4] = {235, 235, 235, 255};
    const uint8_t dim[4] = {150, 150, 150, 255};
    overlayRect(o, 0, y, static_cast<float>(width), bar, panel);
    overlayRect(o, 0, y, static_cast<float>(width), 2, accent);
    // Left: state badge + source. Right: map + clock. Centre: tracked player.
    float x = pad;
    std::string badge = " " + s.state + " ";
    const float bw = f.width(badge);
    overlayRect(o, x, y + pad - 2, bw, static_cast<float>(f.lineHeight()) + 4, accent);
    f.draw(o, x, y + pad, badge, white);
    x += bw + pad;
    // Three slots that never overlap: source (left), player (centre), map + clock (right).
    const float W = static_cast<float>(width);
    std::string right = fit(f, s.map + (s.clock.empty() ? "" : "   " + s.clock), W * 0.3f);
    const float rightX = W - pad - f.width(right);
    std::string player = s.player.empty() ? "" : fit(f, "seguindo " + s.player, W * 0.3f);
    const float pw = f.width(player), px = (W - pw) / 2;
    const float sourceEnd = player.empty() ? rightX - pad : px - pad;
    f.draw(o, x, y + pad, fit(f, s.source, std::max(0.0f, sourceEnd - x)), dim);
    if (!player.empty() && px >= x && px + pw <= rightX - pad) f.draw(o, px, y + pad, player, white);
    f.draw(o, rightX, y + pad, right, white);
}

}  // namespace qw
