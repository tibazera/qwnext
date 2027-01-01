#include "client/share.h"
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <filesystem>
#include <fstream>
#include <future>
#include "client/json.h"
#include "client/updater.h"
#include "demo/qwd.h"
#include "net/signin.h"

namespace qw {
namespace {
bool goodId(const std::string& s) { return s.size() == 32 && s.find_first_not_of("0123456789abcdef") == std::string::npos; }
std::string newId() {  // random: it says nothing of the player or the PC
    const std::string r = randomText();
    return r.empty() ? "" : sha256({r.begin(), r.end()}).substr(0, 32);
}
std::string plain(const std::string& s, size_t most) {
    std::string out;
    for (const char c : s) if (c >= 0x20 && c < 0x7f && out.size() < most) out += c;
    return out;
}
}  // namespace

std::string speedJson(const std::string& id, const SpeedReport& r) {
    const auto text = [](const char* k, const std::string& v, size_t most) { return std::string(",\"") + k + "\":" + jsonText(plain(v, most)); };
    const auto number = [](const char* k, int v, int most) { return std::string(",\"") + k + "\":" + std::to_string(std::clamp(v, 0, most)); };
    return "{\"id\":" + jsonText(id) + text("version", r.version, 20) + text("os", r.os, 40) + text("cpu", r.cpu, 80) + text("gpu", r.gpu, 80) + text("preset", r.preset, 32) + text("map", r.map, 64) +
           number("ram", r.ramMb, 1 << 24) + number("width", r.width, 16384) + number("height", r.height, 16384) + number("scale", r.scale, 400) + number("cap", r.cap, 100000) + number("vsync", r.vsync, 2) +
           number("seconds", r.seconds, 86400) + number("fps", r.fps, 100000) + number("low", r.low, 100000) + "}";
}

void SpeedMeter::frame(double ms) {
    if (!(ms > 0) || ms > 1000) return;  // a map loading, a window dragged
    ++frames_, total_ += ms;
    ++slots_[std::min(static_cast<size_t>(ms * 20), slots_.size() - 1)];
}
void SpeedMeter::fill(SpeedReport& r) const {
    if (!frames_) return;
    r.seconds = static_cast<int>(total_ / 1000), r.fps = static_cast<int>(std::lround(static_cast<double>(frames_) * 1000 / total_));
    uint64_t slow = 0;
    size_t i = slots_.size();
    while (i > 0 && (slow += slots_[--i]) * 100 < frames_) {}
    r.low = static_cast<int>(1000 / ((static_cast<double>(i) + 0.5) / 20));
}

struct Sharing::Work {
    std::atomic<bool> stop{false}, told{false};
    std::future<int> report, gone;
};

Sharing::Sharing(std::string file, std::function<Web(std::function<bool()>)> web) : file_(std::move(file)), web_(std::move(web)), work_(std::make_unique<Work>()) {
    std::ifstream f(utf8Path(file_));
    std::string word;
    f >> word >> id_;
    if (word == "no") said_ = Say::No;
    else if (word == "yes" && goodId(id_)) said_ = Say::Yes;
    if (!goodId(id_)) id_.clear();
}
Sharing::~Sharing() { work_->stop = true; }  // the futures wait for their threads

void Sharing::keep() const {
    std::ofstream(utf8Path(file_), std::ios::trunc) << (said_ == Say::Yes ? "yes " : "no ") << id_ << '\n';
}
void Sharing::answer(bool yes) {
    if (yes && id_.empty()) id_ = newId();
    said_ = yes && !id_.empty() ? Say::Yes : Say::No;
    keep();
}
void Sharing::send(const SpeedReport& r) {
    Work& w = *work_;
    if (said_ != Say::Yes || (w.report.valid() && w.report.wait_for(std::chrono::seconds(0)) != std::future_status::ready)) return;
    w.report = std::async(std::launch::async, [&w, web = web_, body = speedJson(id_, r)] { return web([&w] { return w.stop.load(); })({"POST", "/v1/report", body, "", ""}).status; });
}
void Sharing::forget() {
    Work& w = *work_;
    if (w.gone.valid()) return;
    said_ = Say::No;
    keep();
    if (w.report.valid()) w.report.wait();  // or it would arrive after
    w.gone = std::async(std::launch::async, [&w, web = web_, id = id_] { return id.empty() ? 200 : web([&w] { return w.stop.load(); })({"POST", "/v1/forget", "{\"id\":" + jsonText(id) + "}", "", ""}).status; });
}
std::string Sharing::news() {
    Work& w = *work_;
    if (!w.gone.valid() || w.gone.wait_for(std::chrono::seconds(0)) != std::future_status::ready) return "";
    if (w.gone.get() != 200) return "Your data could not be deleted now. Try again later.";  // the id stays, for that
    id_.clear();
    keep();
    return "What you had sent was deleted.";
}

}  // namespace qw
