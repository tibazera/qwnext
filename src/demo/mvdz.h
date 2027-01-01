// MVDZ: a QuakeWorld MVD demo in about a fifth of its size, byte for byte the same when opened. The coder is the C library of
// github.com/galfthan/mvdz, pinned in CMakeLists.txt; here it meets memory and files. See docs/modulos/demo.md.
#pragma once
#include <atomic>
#include <cstdint>
#include <future>
#include <string>
#include <vector>

namespace qw {

bool isMvdz(const std::vector<uint8_t>& file);
std::vector<uint8_t> unpackMvdz(const std::vector<uint8_t>& file, std::string& why);  // empty, and why, when it is damaged

// NAME.mvd becomes NAME.mvdz, and back. The new file is read again and compared before the old one goes; on any trouble the old
// one stays as it was. "" when done, otherwise what went wrong. For a thread: a long demo takes a second.
std::string packDemo(const std::string& path, const std::atomic<bool>& stop);
std::string unpackDemo(const std::string& path, const std::atomic<bool>& stop);

// Many of them, one after the other, on a thread of its own.
class DemoPacker {
public:
    ~DemoPacker() { stop_ = true; }  // what is half written goes; the demo itself is still there
    bool busy() const { return job_.valid(); }
    void start(std::vector<std::string> files, bool unpack);
    int done() const { return done_; }
    struct Result { int files = 0, failed = 0; uint64_t before = 0, after = 0; std::string error; };
    bool poll(Result& r);  // every frame: true once, when it is over
private:
    std::atomic<bool> stop_{false};
    std::atomic<int> done_{0};
    std::future<Result> job_;  // last: its destructor waits for the thread, which uses the others
};

}  // namespace qw
