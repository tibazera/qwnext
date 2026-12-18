#include "ui/hud.h"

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
    f.draw(o, x, y + pad, s.source, dim);
    std::string right = s.map + (s.clock.empty() ? "" : "   " + s.clock);
    f.draw(o, static_cast<float>(width) - pad - f.width(right), y + pad, right, white);
    if (!s.player.empty()) {
        std::string p = "seguindo " + s.player;
        f.draw(o, (static_cast<float>(width) - f.width(p)) / 2, y + pad, p, white);
    }
}

}  // namespace qw
