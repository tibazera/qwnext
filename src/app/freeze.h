// What the main loop was doing when it stopped: a line in configs/freeze.txt, for a freeze nobody can reproduce.
#pragma once
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <ctime>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <thread>
#include "render/renderer.h"  // gDoing

namespace qw {

class FreezeWatch {
public:
    static constexpr int kTick = 250, kTicks = 12;  // 3 s. Counted in our own ticks: a computer that slept did not freeze
    explicit FreezeWatch(std::filesystem::path file, int tick = kTick) : file_(std::move(file)), tick_(tick), thread_([this] { run(); }) {}
    ~FreezeWatch() {
        { std::lock_guard lock(mutex_); stop_ = true; }
        wake_.notify_all();
        thread_.join();
    }
    void beat() { beats_.fetch_add(1, std::memory_order_relaxed); }

private:
    void run() {
        uint64_t seen = 0;
        int still = 0, lines = 0;
        std::unique_lock lock(mutex_);
        while (!wake_.wait_for(lock, std::chrono::milliseconds(tick_), [this] { return stop_; })) {
            if (const uint64_t now = beats_.load(std::memory_order_relaxed); now != seen) {
                if (still >= kTicks && lines <= 40) write("it went on after " + std::to_string(still * tick_ / 1000) + " s");
                seen = now, still = 0;
            } else if (seen && ++still == kTicks && ++lines <= 40) write(std::string("stopped while: ") + gDoing.load());
        }
    }
    void write(const std::string& what) {
        const std::time_t t = std::time(nullptr);
        char at[32];
        std::strftime(at, sizeof at, "%Y-%m-%d %H:%M:%S ", std::localtime(&t));
        std::ofstream(file_, std::ios::app) << at << what << '\n';
    }
    std::filesystem::path file_;
    int tick_;
    std::atomic<uint64_t> beats_{0};
    std::mutex mutex_;
    std::condition_variable wake_;
    bool stop_ = false;
    std::thread thread_;  // last: it uses all of the above
};

}  // namespace qw
