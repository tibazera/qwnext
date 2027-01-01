// What the player may agree to send us: the hardware and how fast the game ran. No name, no server, no address, and nothing at
// all before they say yes. The answer is kept apart from the cfg: a cfg is given to others, and a yes is not theirs to give.
#pragma once
#include <array>
#include <cstdint>
#include <memory>
#include <string>
#include "net/https.h"

namespace qw {

struct SpeedReport {
    std::string version, os, cpu, gpu, preset, map;
    int ramMb = 0, width = 0, height = 0, scale = 100, cap = 0, vsync = 0, seconds = 0, fps = 0, low = 0;  // low: what 99% of the frames reach
};
std::string speedJson(const std::string& id, const SpeedReport& r);  // text cut to what the service takes

// Counts the frames of play. No memory asked, nothing written: it runs in every frame.
class SpeedMeter {
public:
    void frame(double ms);
    bool worth() const { return total_ >= 60000; }  // a minute of play
    void fill(SpeedReport& r) const;
    void clear() { *this = {}; }
private:
    std::array<uint32_t, 2000> slots_{};  // of 0.05 ms, the last one for all that is slower
    uint64_t frames_ = 0;
    double total_ = 0;
};

class Sharing {
public:
    enum class Say { Unasked, Yes, No };
    Sharing(std::string file, std::function<Web(std::function<bool()>)> web);
    ~Sharing();  // gives up what is on its way
    Say said() const { return said_; }
    void answer(bool yes);
    void send(const SpeedReport& r);   // in a thread; nothing without a yes, or with another on its way
    void forget();                     // no more, and what was sent is deleted there
    std::string news();                // the end of a forget(), once
private:
    struct Work;
    void keep() const;
    std::string file_, id_;
    Say said_ = Say::Unasked;
    std::function<Web(std::function<bool()>)> web_;
    std::unique_ptr<Work> work_;
};

}  // namespace qw
