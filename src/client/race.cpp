#include "client/race.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <map>
#include <sstream>
#include <utility>

#include "proto/qwchar.h"

namespace qw {

namespace {
// The words of a line; "between quotes" is one, and // or # ends the line.
std::vector<std::string> words(const std::string& line) {
    std::vector<std::string> out;
    for (size_t i = 0; i < line.size();) {
        if (std::isspace(static_cast<unsigned char>(line[i]))) { ++i; continue; }
        if (line[i] == '#' || line.compare(i, 2, "//") == 0) break;
        const bool quoted = line[i] == '"';
        const size_t from = i + quoted;
        size_t e = from;
        while (e < line.size() && (quoted ? line[e] != '"' : !std::isspace(static_cast<unsigned char>(line[e])))) ++e;
        out.push_back(line.substr(from, e - from));
        i = e + quoted;
    }
    return out;
}
template <class A, class B> float distance(const A& a, const B& b) { return std::hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]); }
std::string title(const std::string& s) {  // "\\360" stands for the character 0360, as in the console of a server
    std::string out;
    const auto digit = [&](size_t i) { return i < s.size() && s[i] >= '0' && s[i] <= '7'; };
    for (size_t i = 0; i < s.size(); ++i) {
        if (s[i] == '\\' && digit(i + 1) && digit(i + 2) && digit(i + 3)) out += static_cast<char>((s[i + 1] - '0') * 64 + (s[i + 2] - '0') * 8 + (s[i + 3] - '0')), i += 3;
        else out += s[i];
    }
    return qwReadable(out);
}
std::string clean(std::string s) {  // one line of a file
    std::erase_if(s, [](char c) { return static_cast<unsigned char>(c) < 32; });
    return s;
}
}  // namespace

std::vector<RaceRoute> raceRoutes(const std::string& text) {
    std::vector<RaceRoute> out;
    std::map<size_t, std::string> about;
    bool open = false;
    std::istringstream in(text);
    for (std::string line; std::getline(in, line);) {
        const auto w = words(line);
        if (w.empty()) continue;
        if (w[0] == "race_route_add_start") out.emplace_back(), open = true;
        else if (w[0] == "race_route_add_end") open = false;
        else if (!open) continue;
        else if (w[0] == "race_add_route_node" && w.size() >= 4) out.back().nodes.push_back({std::strtof(w[1].c_str(), nullptr), std::strtof(w[2].c_str(), nullptr), std::strtof(w[3].c_str(), nullptr)});
        else if (w[0] == "race_set_route_name" && w.size() >= 2) {
            out.back().name = title(w[1]);
            about[out.size() - 1] = w.size() > 2 ? title(w[2]) : "";
        }
        else if (w[0] == "race_set_route_timeout" && w.size() >= 2) out.back().timeout = std::atoi(w[1].c_str());
    }
    // The nine courses of e1m2 are all called "e1m2": what tells them apart goes along, and their times do not mix.
    std::map<std::string, int> same;
    for (const RaceRoute& r : out) ++same[r.name];
    for (size_t i = 0; i < out.size(); ++i) if (same[out[i].name] > 1) out[i].name += ": " + (about[i].empty() ? std::to_string(i + 1) : about[i]);
    std::erase_if(out, [](const RaceRoute& r) { return r.nodes.size() < 2; });
    return out;
}

float RaceStep::speed() const { return std::hypot(velocity[0], velocity[1]); }

std::vector<RaceJump> RaceRun::jumps() const {
    // Holding the key, the player leaves the floor in the very move that lands, so "on the floor" is never seen. A jump is
    // what makes the vertical speed leap: 270 at once, which neither gravity nor a ramp does.
    std::vector<RaceJump> out;
    for (size_t i = 1; i < steps.size(); ++i) {
        const RaceStep &a = steps[i - 1], &b = steps[i];
        if (b.velocity[2] - a.velocity[2] < 150 || b.velocity[2] < 100 || !((a.keys | b.keys) & kRaceJump)) continue;
        if (!out.empty() && b.t - out.back().t < 0.1f) continue;
        out.push_back({b.t, b.speed(), {b.at[0], b.at[1], b.at[2]}});
    }
    return out;
}

size_t RaceRun::stepAt(float t) const {
    const auto it = std::upper_bound(steps.begin(), steps.end(), t, [](float v, const RaceStep& s) { return v < s.t; });
    return it == steps.begin() ? 0 : static_cast<size_t>(it - steps.begin()) - 1;
}

RaceStep RaceRun::at(float t) const {
    if (steps.empty()) return {};
    const size_t i = stepAt(t);
    RaceStep s = steps[i];
    if (i + 1 >= steps.size() || t <= s.t) return s;
    const RaceStep& n = steps[i + 1];
    const float f = std::clamp((t - s.t) / std::max(n.t - s.t, 1e-6f), 0.0f, 1.0f);
    for (int k = 0; k < 3; ++k) s.at[k] += (n.at[k] - s.at[k]) * f, s.velocity[k] += (n.velocity[k] - s.velocity[k]) * f;
    s.yaw += std::remainder(n.yaw - s.yaw, 360.0f) * f;
    s.pitch += (n.pitch - s.pitch) * f;
    s.t = t;
    return s;
}

bool RaceRun::before(const RaceRun& other) const {
    if (finished() != other.finished()) return finished();
    return finished() ? time < other.time : date > other.date;
}

float RaceRun::topSpeed() const {
    float top = 0;
    for (const RaceStep& s : steps) top = std::max(top, s.speed());
    return top;
}

std::string RaceRun::text() const {
    char row[200];
    std::snprintf(row, sizeof row, "time %.3f\n", static_cast<double>(time));
    std::string out = "qwnext run 1\nmap " + clean(map) + "\nroute " + clean(route) + "\nplayer " + clean(player) + "\ndate " + clean(date) + "\n" + row + "steps\n";
    for (const RaceStep& s : steps) {
        std::snprintf(row, sizeof row, "%.3f %.1f %.1f %.1f %.0f %.0f %.0f %.2f %.2f %d\n", static_cast<double>(s.t), static_cast<double>(s.at[0]), static_cast<double>(s.at[1]),
                      static_cast<double>(s.at[2]), static_cast<double>(s.velocity[0]), static_cast<double>(s.velocity[1]), static_cast<double>(s.velocity[2]),
                      static_cast<double>(s.yaw), static_cast<double>(s.pitch), s.keys);
        out += row;
    }
    return out;
}

std::optional<RaceRun> RaceRun::parse(const std::string& text) {
    std::istringstream in(text);
    std::string line;
    if (!std::getline(in, line) || line.rfind("qwnext run 1", 0) != 0) return std::nullopt;
    RaceRun r;
    while (std::getline(in, line)) {
        if (!line.empty() && line.back() == '\r') line.pop_back();
        const size_t sp = line.find(' ');
        const std::string key = line.substr(0, sp), value = sp == std::string::npos ? "" : line.substr(sp + 1);
        if (key == "map") r.map = value;
        else if (key == "route") r.route = value;
        else if (key == "player") r.player = value;
        else if (key == "date") r.date = value;
        else if (key == "time") r.time = std::strtof(value.c_str(), nullptr);
        else if (key == "steps") break;
    }
    while (std::getline(in, line)) {
        RaceStep s;
        int keys = 0;
        if (std::sscanf(line.c_str(), "%f %f %f %f %f %f %f %f %f %d", &s.t, &s.at[0], &s.at[1], &s.at[2], &s.velocity[0], &s.velocity[1], &s.velocity[2], &s.yaw, &s.pitch, &keys) != 10) break;
        const float all = s.t + s.at[0] + s.at[1] + s.at[2] + s.velocity[0] + s.velocity[1] + s.velocity[2] + s.yaw + s.pitch;
        if (!std::isfinite(all) || (!r.steps.empty() && s.t < r.steps.back().t) || r.steps.size() > 200000) break;  // a file somebody else wrote
        s.keys = static_cast<uint8_t>(keys & 31);
        r.steps.push_back(s);
    }
    if (!std::isfinite(r.time) || r.time < 0 || r.map.empty()) return std::nullopt;
    return r;
}

const RaceRoute* raceRouteOf(const std::vector<RaceRoute>& routes, const RaceRun& run) {
    if (run.steps.empty()) return nullptr;
    const RaceRoute* best = nullptr;
    float least = 0;
    for (const RaceRoute& r : routes) {
        const float begin = distance(run.steps.front().at, r.nodes.front());
        if (begin > 160) continue;  // the start is a place to stand on: the ping moves it a little
        const float all = begin + (run.time > 0 ? distance(run.steps.back().at, r.nodes.back()) : 0);
        if (!best || all < least) best = &r, least = all;
    }
    return best;
}

std::string ownRoute(const std::vector<RaceRun>& known, const RaceRun& run, const std::string& map) {
    const auto name = [&](int n) { return n < 2 ? map : map + " (" + std::to_string(n) + ")"; };
    int n = 1;
    for (bool taken = true; taken; n += taken) {
        taken = false;
        for (const RaceRun& r : known) {
            if (r.route != name(n) || r.steps.empty() || run.steps.empty()) continue;
            if (distance(r.steps.front().at, run.steps.front().at) < 160 && (run.time <= 0 || distance(r.steps.back().at, run.steps.back().at) < 160)) return r.route;
            taken = true;
        }
    }
    return name(n);
}

bool RaceRecorder::line(const std::string& text, double now) {
    if (text.rfind("//ktx race ", 0) != 0) return false;
    const std::string what = text.substr(11);
    if (what.rfind("start", 0) == 0) {
        drop();  // the server says nothing when a run fails: the next one just starts
        on_ = true;
        began_ = now;
        int weapon = 0, early = 0;
        char date[32] = "";
        if (std::sscanf(what.c_str(), "start %d %d %31s", &weapon, &early, date) == 3) run_.date = date;
    } else if (what.rfind("end", 0) == 0 && on_) {
        float time = 0;
        if (std::sscanf(what.c_str(), "end %f", &time) != 1 || !std::isfinite(time) || time <= 0) return drop(), true;
        on_ = false;
        run_.time = time;
        done_ = std::move(run_);
        run_ = {};
    }
    return true;
}

void RaceRecorder::drop() {
    // Who stood there is not running: the server starts one course after the other by itself.
    if (on_ && run_.length() >= 1 && std::any_of(run_.steps.begin(), run_.steps.end(), [&](const RaceStep& s) { return distance(s.at, run_.steps.front().at) > 64; })) done_ = std::move(run_);
    on_ = false;
    run_ = {};
}

void RaceRecorder::frame(double now, const float* at, const float* velocity, float yaw, float pitch, uint8_t keys) {
    if (!on_) return;
    const float t = static_cast<float>(now - began_);
    if (t > kLongest) return drop();
    // Fell or gave up: the server puts the player back at the start.
    if (!run_.steps.empty() && distance(run_.steps.back().at, at) > 200 && distance(run_.steps.front().at, at) < 160) return drop();
    if (!run_.steps.empty() && keys == run_.steps.back().keys && t - run_.steps.back().t < kEvery) return;
    RaceStep s;
    s.t = std::max(t, 0.0f);
    std::copy(at, at + 3, s.at);
    std::copy(velocity, velocity + 3, s.velocity);
    s.yaw = yaw;
    s.pitch = pitch;
    s.keys = keys;
    run_.steps.push_back(s);
}

std::optional<RaceRun> RaceRecorder::take() {
    return std::exchange(done_, std::nullopt);
}

RaceGuide::RaceGuide(RaceRun run, const std::function<float(const float*)>& floor) : run_(std::move(run)) {
    const auto land = [&](std::array<float, 3>& at) {
        const float down = floor(at.data());
        at[2] -= std::max(down, 0.0f);
        return down >= 0;
    };
    for (const RaceStep& s : run_.steps) {
        const std::array<float, 3> at{s.at[0], s.at[1], s.at[2] - kFeet};
        if (points_.empty() || std::hypot(at[0] - points_.back().at[0], at[1] - points_.back().at[1], at[2] - points_.back().at[2]) >= 20) points_.push_back({at, s.t, points_.empty() ? 0 : points_.back().along + std::hypot(at[0] - points_.back().at[0], at[1] - points_.back().at[1])});
    }
    for (Point& p : points_) p.ground = land(p.at);
    for (const RaceJump& j : run_.jumps()) {
        const RaceStep s = run_.at(j.t), after = run_.at(j.t + 0.2f);
        const float v = std::max(s.speed(), 1.0f);
        const bool left = after.keys & kRaceLeft, right = after.keys & kRaceRight;
        marks_.push_back({{j.at[0], j.at[1], j.at[2] - kFeet}, j.t, std::max_element(points_.begin(), points_.end(), [&](const Point& a, const Point& b) { return (a.t <= j.t ? a.t : -1) < (b.t <= j.t ? b.t : -1); })->along, j.speed, s.velocity[0] / v, s.velocity[1] / v, left == right ? "" : left ? "A" : "D"});
        land(marks_.back().at);
    }
}

float RaceGuide::until() const {
    const auto last = std::find_if(points_.begin() + static_cast<std::ptrdiff_t>(at_), points_.end(), [&](const Point& p) { return p.t > points_[at_].t + kAhead; });
    return std::max(points_[at_].along + kFar, last == points_.end() ? points_.back().along : last->along);
}

bool RaceGuide::startsAt(const float* at) const {
    return !points_.empty() && std::hypot(points_[0].at[0] - at[0], points_[0].at[1] - at[1], points_[0].at[2] + kFeet - at[2]) < 160;
}

void RaceGuide::follow(double now, const float* at, const std::function<bool(const float*)>& clear) {
    if (points_.empty() || (looked_ >= 0 && now >= looked_ && now - looked_ < 1.0 / 60)) return;
    looked_ = now;
    const auto far = [&](size_t i) { return std::hypot(points_[i].at[0] - at[0], points_[i].at[1] - at[1], points_[i].at[2] + kFeet - at[2]); };
    // The way may cross itself: what comes next counts, and only who is far from it is looked for everywhere.
    size_t best = at_;
    for (size_t i = at_ > 3 ? at_ - 3 : 0; i < points_.size() && points_[i].t < points_[at_].t + 1.5f; i++) if (far(i) < far(best)) best = i;
    if (far(best) > 400) for (size_t i = 0; i < points_.size(); i++) if (far(i) < far(best)) best = i;
    at_ = best;
    const float from = points_[at_].along, end = until();
    for (size_t i = at_; i < points_.size() && points_[i].along < end; i++) points_[i].seen = points_[i].ground && clear(points_[i].at.data());
    for (Mark& m : marks_) if (m.along > from - 30 && m.along < end) m.seen = clear(m.at.data());
}

}  // namespace qw
