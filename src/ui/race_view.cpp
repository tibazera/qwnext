#include "ui/race_view.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <utility>

namespace qw {
namespace {
using Color = std::array<uint8_t, 4>;
constexpr Color kText{238, 242, 248, 255}, kDim{140, 150, 164, 255}, kLeft{255, 154, 46, 255}, kRight{64, 176, 255, 255}, kJump{244, 216, 84, 255},
    kGood{110, 232, 136, 255}, kBad{255, 104, 88, 255}, kFree{206, 212, 222, 255}, kBack{13, 17, 21, 255}, kSlot{28, 34, 41, 255}, kFloor{84, 102, 124, 255};
constexpr float kPi = 3.14159265f;

Color faded(Color c, float a) { c[3] = static_cast<uint8_t>(static_cast<float>(c[3]) * std::clamp(a, 0.0f, 1.0f)); return c; }

struct Pen {
    Overlay& o;
    int clip[4];
    void vertex(float x, float y, const Color& c, float a = 1) const {
        OverlayVertex v{};
        v.pos[0] = x, v.pos[1] = y;
        const float alpha = static_cast<float>(c[3]) / 255 * a;
        for (size_t i = 0; i < 3; i++) v.color[i] = static_cast<uint8_t>(static_cast<float>(c[i]) * alpha);
        v.color[3] = static_cast<uint8_t>(255 * alpha);
        o.vertices.push_back(v);
    }
    void indices(std::initializer_list<uint32_t> list, uint32_t base) const {
        const auto first = static_cast<uint32_t>(o.indices.size());
        for (const uint32_t i : list) o.indices.push_back(base + i);
        if (!o.draws.empty()) {
            OverlayDraw& d = o.draws.back();
            if (d.texture == -1 && d.scissor && d.mode[0] == 0 && std::equal(clip, clip + 4, d.clip) && d.firstIndex + d.indexCount == first) {
                d.indexCount += static_cast<uint32_t>(list.size());
                return;
            }
        }
        OverlayDraw d;
        d.firstIndex = first;
        d.indexCount = static_cast<uint32_t>(list.size());
        d.scissor = true;
        std::copy_n(clip, 4, d.clip);
        o.draws.push_back(d);
    }
    uint32_t base() const { return static_cast<uint32_t>(o.vertices.size()); }
    void rect(float x, float y, float w, float h, const Color& c) const {
        const uint32_t b = base();
        vertex(x, y, c), vertex(x + w, y, c), vertex(x, y + h, c), vertex(x + w, y + h, c);
        indices({0, 1, 2, 2, 1, 3}, b);
    }
    void triangle(const std::array<float, 2>& p, const std::array<float, 2>& q, const std::array<float, 2>& r, const Color& c, float end = 1) const {  // end: how much of it is left at q and r
        const uint32_t b = base();
        vertex(p[0], p[1], c), vertex(q[0], q[1], c, end), vertex(r[0], r[1], c, end);
        indices({0, 1, 2}, b);
    }
    // A pixel of its edges fades, or a slanted line would look like stairs.
    void line(float x0, float y0, float x1, float y1, float width, const Color& c) const {
        const float len = std::hypot(x1 - x0, y1 - y0);
        if (len < 0.01f) return;
        const float nx = -(y1 - y0) / len, ny = (x1 - x0) / len, in = std::max(width / 2 - 0.5f, 0.0f), out = width / 2 + 0.5f;
        const uint32_t b = base();
        for (const auto& [x, y] : {std::pair{x0, y0}, std::pair{x1, y1}}) {
            vertex(x - nx * out, y - ny * out, c, 0), vertex(x - nx * in, y - ny * in, c);
            vertex(x + nx * in, y + ny * in, c), vertex(x + nx * out, y + ny * out, c, 0);
        }
        indices({0, 1, 4, 4, 1, 5, 1, 2, 5, 5, 2, 6, 2, 3, 6, 6, 3, 7}, b);
    }
    void ring(float x, float y, float radius, float width, const Color& c) const {
        constexpr int kSides = 24;
        for (int i = 0; i < kSides; i++) {
            const float a = 2 * kPi * static_cast<float>(i) / kSides, n = 2 * kPi * static_cast<float>(i + 1) / kSides;
            line(x + std::cos(a) * radius, y + std::sin(a) * radius, x + std::cos(n) * radius, y + std::sin(n) * radius, width, c);
        }
    }
    void dot(float x, float y, float radius, const Color& c) const {
        const float side = radius * 1.2f;  // the middle, then its round edge
        rect(x - side / 2, y - side / 2, side, side, c);
        ring(x, y, radius * 0.7f, radius * 0.6f, c);
    }
    void arrow(float x, float y, float dx, float dy, float length, float width, const Color& c) const {
        const float head = width * 4, ex = x + dx * length, ey = y + dy * length;
        line(x, y, ex - dx * head * 0.8f, ey - dy * head * 0.8f, width, c);
        triangle({ex, ey}, {ex - dx * head - dy * head * 0.55f, ey - dy * head + dx * head * 0.55f}, {ex - dx * head + dy * head * 0.55f, ey - dy * head - dx * head * 0.55f}, c);
    }
};
Pen penOf(Overlay& o, float x, float y, float w, float h) {
    return {o, {static_cast<int>(x), static_cast<int>(y), static_cast<int>(w), static_cast<int>(h)}};
}
void say(Overlay& o, const Font& f, float x, float y, const std::string& s, const Color& c) { f.draw(o, x, y, s, c.data()); }
void sayMid(Overlay& o, const Font& f, float x, float y, const std::string& s, const Color& c) { say(o, f, std::round(x - f.width(s) / 2), std::round(y - static_cast<float>(f.lineHeight()) / 2), s, c); }
void sayEnd(Overlay& o, const Font& f, float x, float y, const std::string& s, const Color& c) { say(o, f, std::round(x - f.width(s)), y, s, c); }
std::string number(float v, int digits, bool sign = false) {
    char b[32];
    std::snprintf(b, sizeof b, sign ? "%+.*f" : "%.*f", digits, static_cast<double>(v));
    return b;
}
const Color& strafeColor(uint8_t keys) {  // both at once push nowhere
    const int side = (keys & kRaceRight ? 1 : 0) - (keys & kRaceLeft ? 1 : 0);
    return side < 0 ? kLeft : side > 0 ? kRight : kFree;
}
}  // namespace

RaceView::RaceView(RaceRun run, std::optional<RaceRun> other, const MiniMapShape& map) : run_(std::move(run)), other_(std::move(other)) {
    jumps_ = run_.jumps();
    if (other_) theirs_ = other_->jumps();
    for (size_t i = 0; i < run_.steps.size(); i++) yaw_.push_back(i ? yaw_.back() + std::remainder(run_.steps[i].yaw - run_.steps[i - 1].yaw, 360.0f) : run_.steps[i].yaw);
    // The way, thinned: a place every 48 units is enough to say what floor is near it.
    std::vector<std::array<float, 3>> way;
    for (const RaceStep& s : run_.steps)
        if (way.empty() || std::hypot(s.at[0] - way.back()[0], s.at[1] - way.back()[1], s.at[2] - way.back()[2]) > 48) way.push_back({s.at[0], s.at[1], s.at[2]});
    for (const MiniMapShape::Tri& f : map.tris) {
        if (f.liquid || std::fabs(f.normal[2]) < 0.7f) continue;
        float lo[3], hi[3];
        for (size_t k = 0; k < 3; k++) lo[k] = std::min({f.p[0][k], f.p[1][k], f.p[2][k]}), hi[k] = std::max({f.p[0][k], f.p[1][k], f.p[2][k]});
        const bool near = std::any_of(way.begin(), way.end(), [&](const auto& w) {
            return w[0] > lo[0] - 300 && w[0] < hi[0] + 300 && w[1] > lo[1] - 300 && w[1] < hi[1] + 300 && w[2] - 24 > lo[2] - 8 && w[2] - 24 < hi[2] + 72;
        });
        if (near) floors_.push_back({{{{f.p[0][0], f.p[0][1]}, {f.p[1][0], f.p[1][1]}, {f.p[2][0], f.p[2][1]}}}});
    }
}

void RaceView::advance(float seconds) {
    if (paused) return;
    t = std::min(t + seconds * rate, length());
    if (t >= length()) paused = true;
}
void RaceView::seek(float to) { t = std::clamp(to, 0.0f, length()); }
void RaceView::jump(int by) {
    constexpr float kBefore = 0.15f;
    if (by > 0) {
        for (const RaceJump& j : jumps_) if (j.t - kBefore > t + 0.01f) { seek(j.t - kBefore); return; }
        seek(length());
    } else {
        for (size_t i = jumps_.size(); i-- > 0;) if (jumps_[i].t - kBefore < t - 0.25f) { seek(jumps_[i].t - kBefore); return; }
        seek(0);
    }
}

void RaceView::draw(Overlay& o, const Font& font, const Font& big, int width, int height, const Translate& tr) const {
    if (run_.steps.empty()) return;
    const float w = static_cast<float>(width), h = static_cast<float>(height), u = h / 1080;
    const auto part = [&](size_t k) {
        const auto p = viewPart(k, 4, static_cast<uint32_t>(width), static_cast<uint32_t>(height));
        return Box{static_cast<float>(p[0]), static_cast<float>(p[1]), static_cast<float>(p[2]), static_cast<float>(p[3])};
    };
    const Pen all = penOf(o, 0, 0, w, h);
    for (size_t k = 1; k < 4; k++) {
        const Box b = part(k);
        all.rect(b.x, b.y, b.w, b.h, kBack);
    }
    const Color rule{70, 80, 92, 255};
    all.rect(part(0).w, 0, part(1).x - part(0).w, h, rule);
    all.rect(0, part(0).h, w, part(2).y - part(0).h, rule);
    eyes(o, font, big, part(0), u, tr);
    above(o, font, big, part(1), u, tr);
    keys(o, font, big, part(2), u, tr);
    mouse(o, font, part(3), u, tr);
}

void drawNotice(Overlay& o, const Font& font, float x, float top, float u, const std::string& text) {
    const float w = font.width(text) + 40 * u, h = static_cast<float>(font.lineHeight()) + 18 * u, left = std::round(x - w / 2);
    const Pen pen = penOf(o, left, top, w + 1, h + 1);
    pen.rect(left, top, w, h, {8, 11, 14, 215});
    pen.rect(left, top, 4 * u, h, kBad);
    sayMid(o, font, x, top + h / 2, text, kText);
}

void drawRaceGuide(Overlay& o, const Font& font, int width, int height, float u, const RaceGuide& guide, const RaceProject& project) {
    const auto& points = guide.points();
    if (points.empty()) return;
    const size_t here = guide.where();
    const Pen pen = penOf(o, 0, 0, static_cast<float>(width), static_cast<float>(height));
    const auto put = [&](float x, float y, float z, std::array<float, 2>& p) { const float at[3] = {x, y, z}; return project(at, p[0], p[1]) > 12; };
    const float from = points[here].along, end = guide.until();
    const auto left = [&](float along) { return std::clamp((end - along) / 200, 0.0f, 1.0f); };  // it fades far away
    for (size_t i = here; i + 1 < points.size() && points[i + 1].along < end; i++) {
        const RaceGuide::Point &a = points[i], &b = points[i + 1];
        const float x = b.at[0] - a.at[0], y = b.at[1] - a.at[1], l = std::hypot(x, y), w = 2;
        if (!a.seen || !b.seen || l < 1 || l > 200 || std::fabs(a.at[2] - b.at[2]) > 40) continue;  // a teleport, or an edge
        const float nx = -y / l * w, ny = x / l * w;
        std::array<float, 2> p[4];
        if (!put(a.at[0] - nx, a.at[1] - ny, a.at[2], p[0]) || !put(a.at[0] + nx, a.at[1] + ny, a.at[2], p[1]) || !put(b.at[0] - nx, b.at[1] - ny, b.at[2], p[2]) || !put(b.at[0] + nx, b.at[1] + ny, b.at[2], p[3])) continue;
        const Color c = faded(kGood, 0.6f * left(b.along) * std::clamp((b.along - from) / 50, 0.0f, 1.0f));
        pen.triangle(p[0], p[1], p[2], c), pen.triangle(p[2], p[1], p[3], c);
    }
    bool next = true;
    for (const RaceGuide::Mark& m : guide.marks()) {
        if (m.along < from - 8 || m.along > end) continue;
        const bool first = std::exchange(next, false);
        if (!m.seen) continue;
        const auto at = [&](float ahead, float side, std::array<float, 2>& p) { return put(m.at[0] + m.x * ahead - m.y * side, m.at[1] + m.y * ahead + m.x * side, m.at[2] + 1, p); };
        std::array<float, 2> tip, l, r, notch, word;
        if (!at(30, 0, tip) || !at(-18, 22, l) || !at(-18, -22, r) || !at(-6, 0, notch)) continue;
        const Color c = faded(first ? kGood : kFree, left(m.along) * (first ? 0.85f : 0.45f));
        pen.triangle(tip, l, notch, c), pen.triangle(tip, notch, r, c);
        if (put(m.at[0], m.at[1], m.at[2] + 34, word)) {
            const std::string text = std::to_string(static_cast<int>(m.speed + 0.5f)) + (m.key.empty() ? "" : "  " + m.key);
            sayMid(o, font, word[0] + 1.5f * u, word[1] + 1.5f * u, text, faded({0, 0, 0, 255}, left(m.along)));
            sayMid(o, font, word[0], word[1], text, faded(first ? kText : kFree, left(m.along)));
        }
    }
}

void drawJumpSpeeds(Overlay& o, const Font& font, float right, float top, float u, const std::vector<RaceJump>& jumps, const std::vector<RaceJump>* theirs, const std::string& whose,
                    float t, size_t rows, const RaceView::Translate& tr) {
    if (!rows || jumps.empty()) return;
    const float line = static_cast<float>(font.lineHeight());
    // The newest twelve once there are more.
    size_t done = 0;
    while (done < jumps.size() && jumps[done].t <= t) done++;
    const size_t last = std::max(jumps.size(), rows), first = std::min(done > rows ? done - rows : 0, last - rows);
    const float w = (theirs ? 340 : 250) * u, row = line + 5 * u, h = static_cast<float>(rows) * row + line + 24 * u, x = right - w;
    const Pen pen = penOf(o, x, top, w + 1, h + 1);
    pen.rect(x, top, w, h, {8, 11, 14, 200});
    say(o, font, x + 14 * u, top + 8 * u, tr("Speed at each jump"), kText);
    for (size_t k = 0; k < rows; k++) {
        const size_t i = first + k;
        const float y = top + 14 * u + line + static_cast<float>(k) * row;
        say(o, font, x + 14 * u, y, std::to_string(i + 1), kDim);
        if (i >= done) continue;
        sayEnd(o, font, x + 100 * u, y, number(jumps[i].speed, 0), kText);
        if (const float gain = i ? jumps[i].speed - jumps[i - 1].speed : 0; i) sayEnd(o, font, x + 172 * u, y, number(gain, 0, true), gain >= 0 ? kGood : kBad);
        if (theirs && i < theirs->size()) {
            const float d = jumps[i].speed - (*theirs)[i].speed;
            sayEnd(o, font, x + w - 14 * u, y, number((*theirs)[i].speed, 0) + " (" + number(d, 0, true) + ")", d >= 0 ? kGood : kBad);
        }
    }
    if (theirs) sayEnd(o, font, x + w - 14 * u, top + 8 * u, tr(whose), kDim);
}

void RaceView::eyes(Overlay& o, const Font& font, const Font& big, const Box& b, float u, const Translate& tr) const {
    const float line = static_cast<float>(font.lineHeight()), m = 18 * u;
    drawJumpSpeeds(o, font, b.x + b.w - m, b.y + m, u, jumps_, other_ ? &theirs_ : nullptr, other_ && (!run_.finished() || other_->time <= run_.time) ? "record" : "second time", t, std::min<size_t>(jumps_.size(), 12), tr);
    const Pen pen = penOf(o, b.x, b.y, b.w, b.h);
    const float bottom = b.y + b.h - 2 * line - 26 * u;
    pen.rect(b.x, bottom, b.w, b.y + b.h - bottom, {8, 11, 14, 176});
    say(o, font, b.x + m, bottom + 8 * u, run_.route + "   " + run_.player + "   " + number(t, 2) + " / " + number(run_.length(), 3) + (run_.finished() ? "" : " " + tr("did not finish")) + "   " + number(rate, rate < 0.5f ? 2 : rate < 1 ? 1 : 0) + "x", kText);
    say(o, font, b.x + m, bottom + 12 * u + line, tr("Space pause   Left Right 0.25 s   Up Down jump   1 2 3 speed   R again   Esc leave"), kDim);
    const float bar = 5 * u, share = length() > 0 ? t / length() : 0;
    pen.rect(b.x, b.y + b.h - bar, b.w, bar, kSlot);
    pen.rect(b.x, b.y + b.h - bar, b.w * share, bar, kBad);
    for (const RaceJump& j : jumps_) pen.rect(b.x + b.w * j.t / std::max(length(), 0.01f), b.y + b.h - bar, std::max(2 * u, 1.0f), bar, kText);
    if (paused) sayMid(o, big, b.x + b.w / 2, b.y + b.h * 0.3f, tr("Paused"), kText);
}

void RaceView::above(Overlay& o, const Font& font, const Font& big, const Box& b, float u, const Translate& tr) const {
    const Pen pen = penOf(o, b.x, b.y, b.w, b.h);
    const RaceStep now = run_.at(t);
    const float scale = b.h / 760, line = static_cast<float>(font.lineHeight()), m = 18 * u;  // units from top to bottom
    const auto at = [&](float x, float y) { return std::array<float, 2>{b.x + b.w / 2 + (x - now.at[0]) * scale, b.y + b.h / 2 - (y - now.at[1]) * scale}; };
    for (const Floor& f : floors_) pen.triangle(at(f.p[0][0], f.p[0][1]), at(f.p[1][0], f.p[1][1]), at(f.p[2][0], f.p[2][1]), faded(kFloor, 0.55f));
    const auto way = [&](const RaceRun& r, float until, float width, const auto& color) {  // one piece for about 6 units
        for (size_t i = 0, j = 1; j < r.steps.size() && r.steps[j].t <= until; j++) {
            const RaceStep &p = r.steps[i], &q = r.steps[j];
            if (std::hypot(q.at[0] - p.at[0], q.at[1] - p.at[1]) < 6 && p.keys == q.keys) continue;
            const auto from = at(p.at[0], p.at[1]), to = at(q.at[0], q.at[1]);
            pen.line(from[0], from[1], to[0], to[1], width, color(p));
            i = j;
        }
    };
    way(run_, length(), std::max(2 * u, 1.0f), [](const RaceStep&) { return faded(kFree, 0.28f); });  // what is still to come
    if (other_) way(*other_, other_->steps.empty() ? 0 : other_->steps.back().t, std::max(2 * u, 1.0f), [](const RaceStep&) { return faded(kGood, 0.4f); });
    way(run_, t, 5 * u, [](const RaceStep& s) { return strafeColor(s.keys); });
    for (const RaceJump& j : jumps_) {
        const auto p = at(j.at[0], j.at[1]);
        pen.ring(p[0], p[1], 8 * u, 2.5f * u, j.t <= t ? kText : faded(kText, 0.35f));
    }
    if (other_) {
        const RaceStep s = other_->at(t);
        const auto p = at(s.at[0], s.at[1]);
        pen.dot(p[0], p[1], 6 * u, kGood);
    }
    const auto me = at(now.at[0], now.at[1]);
    const float yaw = now.yaw * kPi / 180, half = 0.3f, reach = 110 * u;
    pen.triangle(me, {me[0] + std::cos(yaw - half) * reach, me[1] - std::sin(yaw - half) * reach}, {me[0] + std::cos(yaw + half) * reach, me[1] - std::sin(yaw + half) * reach}, faded(kText, 0.5f), 0.1f);
    if (const float v = now.speed(); v > 20) pen.arrow(me[0], me[1], now.velocity[0] / v, -now.velocity[1] / v, 125 * u, 4 * u, kGood);
    const float ahead = static_cast<float>((now.keys & kRaceForward ? 1 : 0) - (now.keys & kRaceBack ? 1 : 0)), side = static_cast<float>((now.keys & kRaceRight ? 1 : 0) - (now.keys & kRaceLeft ? 1 : 0));
    if (ahead != 0 || side != 0) {  // where the keys push
        const float x = std::cos(yaw) * ahead + std::sin(yaw) * side, y = std::sin(yaw) * ahead - std::cos(yaw) * side, l = std::hypot(x, y);
        const Color& c = strafeColor(now.keys);
        pen.arrow(me[0], me[1], x / l, -y / l, 95 * u, 6 * u, c);
        std::string label;
        for (const auto& [key, name] : {std::pair{kRaceForward, "W"}, std::pair{kRaceBack, "S"}, std::pair{kRaceLeft, "A"}, std::pair{kRaceRight, "D"}}) if (now.keys & key) label += name;
        sayMid(o, font, me[0] + x / l * 116 * u, me[1] - y / l * 116 * u, label, c);
    }
    pen.dot(me[0], me[1], 8 * u, kText);
    pen.rect(b.x, b.y + b.h - line - 20 * u, b.w, line + 20 * u, {13, 17, 21, 210});  // or the floor runs under the words
    say(o, font, b.x + m, b.y + m, tr("From above"), kText);
    sayEnd(o, big, b.x + b.w - m, b.y + m, number(now.speed(), 0), kText);
    sayEnd(o, font, b.x + b.w - m, b.y + m + static_cast<float>(big.lineHeight()), tr("units a second"), kDim);
    float x = b.x + m;
    const float y = b.y + b.h - line - 10 * u;
    const auto legend = [&](const std::string& s, const Color& c) { say(o, font, x, y, s, c); x += font.width(s) + 22 * u; };
    legend(tr("green arrow: movement"), kGood);
    legend(tr("ring: jump"), kText);
    legend(tr("A push"), kLeft);
    legend(tr("D push"), kRight);
    if (other_) legend(tr(!run_.finished() || other_->time <= run_.time ? "green line: record" : "green line: second time"), faded(kGood, 0.7f));
}

void RaceView::keys(Overlay& o, const Font& font, const Font& big, const Box& b, float u, const Translate& tr) const {
    const Pen pen = penOf(o, b.x, b.y, b.w, b.h);
    const float m = 18 * u, key = 76 * u, gap = 7 * u, line = static_cast<float>(font.lineHeight());
    const uint8_t now = run_.at(t).keys;
    say(o, font, b.x + m, b.y + m, tr("Keys"), kText);
    const float left = b.x + b.w / 2 - (key * 3 + gap * 2 + 36 * u + key * 3.2f) / 2, top = b.y + 56 * u;
    const auto cap = [&](float x, float y, float w, const std::string& name, bool down, const Color& c) {
        pen.rect(x, y, w, key, down ? c : Color{58, 66, 76, 255});
        if (!down) pen.rect(x + 2 * u, y + 2 * u, w - 4 * u, key - 4 * u, kSlot);
        sayMid(o, big, x + w / 2, y + key / 2, name, down ? Color{12, 14, 18, 255} : kDim);
    };
    cap(left + key + gap, top, key, "W", now & kRaceForward, kFree);
    cap(left, top + key + gap, key, "A", now & kRaceLeft, kLeft);
    cap(left + key + gap, top + key + gap, key, "S", now & kRaceBack, kFree);
    cap(left + 2 * (key + gap), top + key + gap, key, "D", now & kRaceRight, kRight);
    cap(left + 3 * key + 2 * gap + 36 * u, top + key + gap, key * 3.2f, tr("JUMP"), now & kRaceJump, kJump);
    // What was pressed, and what comes: a red line is now.
    constexpr float kPast = 1.8f, kNext = 0.7f;
    const float x0 = b.x + 96 * u, w = b.w - 96 * u - m, y0 = top + 2 * key + gap + 34 * u, foot = line + 20 * u, row = (b.y + b.h - foot - y0) / 4, h = row * 0.8f;
    const auto across = [&](float at) { return x0 + (at - t + kPast) / (kPast + kNext) * w; };
    struct Row { std::string name; uint8_t key; Color color; };
    const Row rows[] = {{"W", kRaceForward, kFree}, {"A", kRaceLeft, kLeft}, {"D", kRaceRight, kRight}, {tr("JUMP"), kRaceJump, kJump}};
    for (size_t r = 0; r < 4; r++) {
        const float y = y0 + static_cast<float>(r) * row;
        sayEnd(o, font, x0 - 12 * u, std::round(y + (h - line) / 2), rows[r].name, kDim);
        pen.rect(x0, y, w, h, kSlot);
        for (size_t i = run_.stepAt(t - kPast); i < run_.steps.size() && run_.steps[i].t < t + kNext; i++) {
            if (!(run_.steps[i].keys & rows[r].key)) continue;
            size_t e = i;
            while (e < run_.steps.size() && (run_.steps[e].keys & rows[r].key)) e++;
            const float from = std::max(run_.steps[i].t, t - kPast), to = std::min(e < run_.steps.size() ? run_.steps[e].t : length(), t + kNext);
            if (from < t) pen.rect(across(from), y, across(std::min(to, t)) - across(from), h, rows[r].color);
            if (to > t) pen.rect(across(std::max(from, t)), y, across(to) - across(std::max(from, t)), h, faded(rows[r].color, 0.45f));
            i = e;
        }
    }
    for (const RaceJump& j : jumps_)
        if (j.t > t - kPast && j.t < t + kNext)
            for (float y = y0 - 6 * u; y < y0 + 4 * row; y += 9 * u) pen.rect(across(j.t), y, std::max(2 * u, 1.0f), 5 * u, kText);
    pen.rect(across(t) - 1.5f * u, y0 - 10 * u, std::max(3 * u, 1.0f), 4 * row + 6 * u, kBad);
    say(o, font, x0, b.y + b.h - line - 10 * u, tr("dashed: jump"), kDim);
    sayMid(o, font, across(t), b.y + b.h - line / 2 - 10 * u, tr("now"), kBad);
}

void RaceView::mouse(Overlay& o, const Font& font, const Box& b, float u, const Translate& tr) const {
    const Pen pen = penOf(o, b.x, b.y, b.w, b.h);
    const float m = 18 * u, line = static_cast<float>(font.lineHeight()), cell = b.w / 8, scale = cell / 15;  // 15 degrees a square
    const auto yawAt = [&](float at) {
        const size_t i = run_.stepAt(at), n = std::min(i + 1, run_.steps.size() - 1);
        const float span = run_.steps[n].t - run_.steps[i].t, f = span > 0 ? std::clamp((at - run_.steps[i].t) / span, 0.0f, 1.0f) : 0;
        return yaw_[i] + (yaw_[n] - yaw_[i]) * f;
    };
    // The middle of the picture is the mean of the second around now: it follows without shaking.
    float midYaw = 0, midPitch = 0;
    constexpr int kSamples = 32;
    for (int i = 0; i < kSamples; i++) {
        const float at = std::clamp(t + (static_cast<float>(i) + 0.5f) / kSamples - 0.5f, 0.0f, length());
        midYaw += yawAt(at) / kSamples, midPitch += run_.at(at).pitch / kSamples;
    }
    const auto place = [&](float yaw, float pitch) { return std::array<float, 2>{b.x + b.w / 2 - (yaw - midYaw) * scale, b.y + b.h / 2 + (pitch - midPitch) * scale}; };
    const Color grid{30, 37, 45, 255};
    const auto origin = place(0, 0);
    for (float x = b.x + std::fmod(std::fmod(origin[0] - b.x, cell) + cell, cell); x < b.x + b.w; x += cell) pen.rect(x, b.y, std::max(u, 1.0f), b.h, grid);
    for (float y = b.y + std::fmod(std::fmod(origin[1] - b.y, cell) + cell, cell); y < b.y + b.h; y += cell) pen.rect(b.x, y, b.w, std::max(u, 1.0f), grid);
    constexpr float kTrail = 1.6f;
    for (size_t i = run_.stepAt(t - kTrail), j = i + 1; j < run_.steps.size() && run_.steps[i].t < t; j++) {
        const bool last = run_.steps[j].t >= t;
        const float pitch = last ? run_.at(t).pitch : run_.steps[j].pitch, yaw = last ? yawAt(t) : yaw_[j];
        const auto from = place(yaw_[i], run_.steps[i].pitch), to = place(yaw, pitch);
        if (!last && std::hypot(to[0] - from[0], to[1] - from[1]) < 2 && run_.steps[i].keys == run_.steps[j].keys) continue;
        const float age = (t - run_.steps[i].t) / kTrail;
        pen.line(from[0], from[1], to[0], to[1], 5 * u, faded(strafeColor(run_.steps[i].keys), 1 - age * 0.8f));
        i = j;
    }
    for (const RaceJump& j : jumps_)
        if (j.t <= t && j.t > t - kTrail) {
            const auto p = place(yawAt(j.t), run_.at(j.t).pitch);
            pen.ring(p[0], p[1], 8 * u, 2.5f * u, kText);
        }
    const auto p = place(yawAt(t), run_.at(t).pitch);
    pen.dot(p[0], p[1], 9 * u, kText);
    say(o, font, b.x + m, b.y + m, tr("Mouse"), kText);
    const float before = std::max(t - 0.05f, 0.0f), after = std::min(t + 0.05f, length());
    if (after > before) sayEnd(o, font, b.x + b.w - m, b.y + m, number(std::fabs(yawAt(after) - yawAt(before)) / (after - before), 0) + " " + tr("degrees a second"), kDim);
    float x = b.x + m;
    const float y = b.y + b.h - line - 10 * u;
    const auto legend = [&](const std::string& s, const Color& c) { say(o, font, x, y, s, c); x += font.width(s) + 22 * u; };
    legend(tr("A held"), kLeft);
    legend(tr("D held"), kRight);
    legend(tr("no side key"), kFree);
    legend(tr("grid: 15 degrees"), kDim);
}

}  // namespace qw
