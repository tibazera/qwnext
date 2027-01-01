#include "client/mouse.h"
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <sstream>
#include <vector>

// After ezQuake's in_sdl3.c (IN_MouseMove) and cl_mouseaccel.c, whose curves are those of Raw Accel.
namespace qw {

namespace {

// m_accel_custom_points "speed,multiplier;speed,multiplier;...": straight lines between the points.
double customCurve(const std::string& text, double speed) {
    std::vector<std::pair<double, double>> p;
    std::istringstream in(text);
    for (std::string one; p.size() < 100 && std::getline(in, one, ';');)
        if (double x = 0, y = 0; std::sscanf(one.c_str(), "%lf,%lf", &x, &y) == 2) p.push_back({x, y});
    if (p.size() < 2) return 1;
    std::sort(p.begin(), p.end());
    if (speed <= p.front().first) return p.front().second;
    for (size_t i = 1; i < p.size(); i++)
        if (speed <= p[i].first && p[i].first > p[i - 1].first)
            return p[i - 1].second + (speed - p[i - 1].first) / (p[i].first - p[i - 1].first) * (p[i].second - p[i - 1].second);
    return p.back().second;
}

double log1pExp(double x) { return x > 0 ? x + std::log1p(std::exp(-x)) : std::log1p(std::exp(x)); }

}  // namespace

static double numberOf(const std::string& s) {  // "nan" and "inf" are 0
    const double v = std::strtod(s.c_str(), nullptr);
    return std::isfinite(v) ? v : 0;
}

double mouseAccel(double v, const MouseVar& var) {
    auto n = [&](const char* name) { return numberOf(var(name)); };
    auto old = [&](const char* now, const char* before) { const double x = n(now); return x > 0 ? x : n(before); };
    const bool capInput = n("m_accel_cap_type") == 1, legacy = n("m_accel_legacy") != 0;
    auto cap = [&](double limit, auto&& curve) {  // on the speed that goes in, or on the multiplier that comes out
        if (limit > 0 && capInput) return curve(std::min(v, limit));
        const double r = curve(v);
        return limit > 0 ? std::min(r, limit) : r;
    };
    double r = 1;
    if (v <= 0) return 1;
    switch (static_cast<int>(n("m_accel_type"))) {
    case 1: {  // classic
        const double offset = old("m_accel_classic_offset", "m_accel_offset"), accel = old("m_accel_classic_accel", "m_accel");
        const double power = old("m_accel_classic_exponent", "m_accel_power");
        if (accel > 0) r = cap(n("m_accel_classic_cap"), [&](double x) { return x <= offset ? 1 : 1 + std::pow(accel, power - 1) * std::pow(x - offset, power) / x; });
        break;
    }
    case 2:  // linear
        r = cap(n("m_accel_linear_cap"), [&](double x) { return 1 + n("m_accel_linear_accel") * std::max(0.0, x - n("m_accel_linear_offset")); });
        break;
    case 3: {  // natural: grows fast at first and settles at the limit
        const double offset = n("m_accel_natural_offset"), limit = n("m_accel_natural_limit") - 1, rate = n("m_accel_natural_accel");
        if (v <= offset || std::fabs(limit) < 0.001 || std::fabs(rate) < 1e-9) break;
        const double accel = rate / std::fabs(limit), past = offset - v, decay = std::exp(std::clamp(accel * past, -700.0, 700.0));
        r = legacy ? limit * (1 - (offset - decay * past) / v) + 1 : (limit * (decay / accel - past) - limit / accel) / v + 1;
        break;
    }
    case 4: {  // jump: one multiplier below a speed, another above it
        const double at = std::max(n("m_accel_jump_input"), 0.0001), to = n("m_accel_jump_output"), smooth = n("m_accel_jump_smooth");
        if (smooth <= 0) r = v < at ? 1 : to;
        else {
            const double k = 10 / (smooth * at);
            r = legacy ? 1 + (to - 1) / (1 + std::exp(std::min(700.0, k * (at - v))))
                       : 1 + (to - 1) * (log1pExp(k * (v - at)) - log1pExp(-k * at)) / k / v;
        }
        break;
    }
    case 5: {  // motivity: slower below the sync speed, faster above it
        const double sync = n("m_accel_sync_speed"), motivity = n("m_accel_sync_motivity"), smooth = n("m_accel_sync_smooth");
        if (sync <= 0 || motivity <= 0 || std::fabs(std::log(motivity)) < 1e-9) break;
        const double lm = std::log(motivity), x = n("m_accel_sync_gamma") / lm * (std::log(v) - std::log(sync));
        const double sharp = smooth > 0 ? 0.5 / smooth : 16;
        if (sharp >= 16) { r = std::exp(std::clamp(x, -1.0, 1.0) * lm); break; }
        r = std::exp(std::copysign(std::pow(std::tanh(std::pow(std::fabs(x), sharp)), 1 / sharp), x) * lm);
        if (const double low = n("m_accel_sync_min"); low > 0) r = std::max(r, low);
        if (const double high = n("m_accel_sync_max"); high > 0) r = std::min(r, high);
        break;
    }
    case 6: {  // power
        const double offset = n("m_accel_power_offset"), power = n("m_accel_power_exponent"), scale = n("m_accel_power_scale");
        r = cap(n("m_accel_power_cap"), [&](double x) {
            if (offset > 0 && x <= offset) return 1.0;
            return std::pow(scale * x, power) + (offset > 0 ? offset * power / (power + 1) / x : 0);
        });
        break;
    }
    case 7: r = customCurve(var("m_accel_custom_points"), v); break;
    }
    return std::isfinite(r) ? r : 1;
}

Mouse::Move Mouse::step(float dx, float dy, double seconds, float sensitivity, const MouseVar& var) {
    auto n = [&](const char* name) { return numberOf(var(name)); };
    const float part = static_cast<float>(std::clamp(n("m_filter"), 0.0, 1.0)) / 2;
    const float x = dx * (1 - part) + oldX_ * part, y = dy * (1 - part) + oldY_ * part;
    oldX_ = dx;
    oldY_ = dy;
    // The game draws more frames than the mouse sends reports. ezQuake divides a report by the frame it fell in, so there
    // the speed grows with the frame rate; here by the time since the report before it (10 ms at most: the mouse was still).
    idle_ += seconds;
    if (x == 0 && y == 0) return {};
    const double ms = std::clamp(idle_, seconds, std::max(seconds, 0.010)) * 1000;
    idle_ = 0;
    const double accel = n("m_accel"), top = n("m_accel_senscap");
    const bool curve = n("m_accel_type") >= 1;
    double s = sensitivity;
    if ((accel > 0 || curve) && ms > 0) {
        double v = (n("m_accel_distance_mode") == 2 && curve ? std::max(std::fabs(x), std::fabs(y)) : std::hypot(x, y)) / ms;
        if (curve) {
            const double half = n("m_accel_smooth_halflife"), blend = half > 0 ? 1 - std::exp2(-ms / half) : n("m_accel_smooth");
            if (blend > 0) v = smooth_ += (v - smooth_) * std::min(blend, 1.0);
            s *= mouseAccel(v, var);
        } else if ((v = (v - n("m_accel_offset"))) > 0) {
            const double power = n("m_accel_power");
            s = power > 1 ? s + std::pow(v * accel, power - 1) : 1;
        }
        if (top > 0) s = std::min(s, top);
    }
    return {static_cast<float>(x * s), static_cast<float>(y * s)};
}

void MouseRate::add(uint64_t ns, float dx, float dy) {
    constexpr uint64_t kWindow = 100000000, kStill = 12000000;  // a pause longer than a report of 125 Hz: the hand stopped
    constexpr size_t kMost = 600;
    if (!last_ || ns < last_ || ns - last_ > kStill) {
        begin_ = last_ = ns;
        gap_ = 0, reports_ = 0, moved_ = 0;
        return;
    }
    gap_ = std::max(gap_, ns - last_);
    last_ = ns;
    reports_++;
    moved_ += std::fabs(dx) + std::fabs(dy);
    if (ns - begin_ < kWindow) return;
    const Window w{static_cast<float>(reports_ * 1e9 / static_cast<double>(ns - begin_)), static_cast<float>(gap_) / 1e6f, moved_ >= 2.0 * reports_};
    if (windows_.size() < kMost) windows_.push_back(w);
    else windows_[next_++ % kMost] = w;
    begin_ = ns;
    gap_ = 0, reports_ = 0, moved_ = 0;
}

MouseRate::Result MouseRate::result() const {
    Result r;
    float top = 0;
    size_t quick = 0, full = 0;
    for (const Window& w : windows_) if (w.quick) quick++, top = std::max(top, w.hz), r.gap = std::max(r.gap, w.gap);
    if (quick < 5) return {};
    double off = 1e9;
    for (const int hz : {125, 250, 500, 1000, 2000, 4000, 8000})
        if (const double d = std::fabs(std::log(top / hz)); d < off) off = d, r.hz = hz;
    for (const Window& w : windows_) full += w.quick && w.hz >= 0.9f * static_cast<float>(r.hz);
    r.reached = static_cast<int>(std::lround(top));
    r.full = static_cast<int>(100 * full / quick);
    return r;
}

}  // namespace qw
