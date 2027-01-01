#include "demo/mvdz.h"

#include "client/script.h"
#include "demo/player.h"

#include <algorithm>
#include <cstring>
#include <filesystem>
#include <fstream>

#include <mvdz.h>

namespace qw {
namespace {
constexpr size_t kMost = size_t{1} << 30;  // of an open demo: a small file can claim to hold anything

struct Source {
    const std::vector<uint8_t>& bytes;
    size_t at = 0;
    static ptrdiff_t read(void* self, uint8_t* to, size_t len) {
        Source& s = *static_cast<Source*>(self);
        const size_t n = std::min(len, s.bytes.size() - s.at);
        if (n) std::memcpy(to, s.bytes.data() + s.at, n);
        s.at += n;
        return static_cast<ptrdiff_t>(n);
    }
};
struct Target {
    std::vector<uint8_t> bytes;
    const std::atomic<bool>* stop = nullptr;
    static bool write(void* self, const uint8_t* piece, size_t len) {
        Target& t = *static_cast<Target*>(self);
        if (len > kMost - t.bytes.size() || (t.stop && *t.stop)) return false;
        t.bytes.insert(t.bytes.end(), piece, piece + len);
        return true;
    }
};

std::vector<uint8_t> whole(const std::filesystem::path& p) {
    std::ifstream f(p, std::ios::binary | std::ios::ate);
    const std::streamoff size = f ? static_cast<std::streamoff>(f.tellg()) : 0;
    if (size <= 0 || static_cast<uint64_t>(size) > kMost) return {};
    std::vector<uint8_t> all(static_cast<size_t>(size));
    f.seekg(0).read(reinterpret_cast<char*>(all.data()), size);
    if (!f) return {};
    return all;
}

// `bytes` in the place of `from`, under the name `to`: written beside, read back, and only then is the old one removed.
std::string replace(const std::filesystem::path& from, const std::filesystem::path& to, const std::vector<uint8_t>& bytes) {
    namespace fs = std::filesystem;
    std::error_code ec;
    if (fs::exists(to, ec) || ec) return "there is already a file with the new name";
    fs::path part = to;
    part += ".part";
    {
        std::ofstream f(part, std::ios::binary | std::ios::trunc);
        f.write(reinterpret_cast<const char*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
        f.close();
        if (!f || whole(part) != bytes) { fs::remove(part, ec); return "could not write the new file"; }
    }
    const auto when = fs::last_write_time(from, ec);
    if (!ec) fs::last_write_time(part, when, ec);  // the list goes by the date
    fs::rename(part, to, ec);
    if (ec) { std::error_code no; fs::remove(part, no); return "could not write the new file"; }
    fs::remove(from, ec);
    if (ec) { std::error_code no; fs::remove(to, no); return "the demo is open somewhere else"; }
    return "";
}
}  // namespace

bool isMvdz(const std::vector<uint8_t>& f) { return f.size() >= 4 && !std::memcmp(f.data(), "MVDZ", 4); }

static std::vector<uint8_t> decode(const std::vector<uint8_t>& file, std::string& why, const std::atomic<bool>* stop) {
    Source from{file};
    Target to;
    to.stop = stop;
    const mvdz_error e = mvdz_decode(Source::read, &from, Target::write, &to);
    if (e.kind == MVDZ_OK && !to.bytes.empty()) return std::move(to.bytes);
    why = e.kind == MVDZ_OK ? "an empty demo" : e.message ? e.message : "damaged";
    return {};
}
std::vector<uint8_t> unpackMvdz(const std::vector<uint8_t>& file, std::string& why) { return decode(file, why, nullptr); }

std::string packDemo(const std::string& path, const std::atomic<bool>& stop) {
    const std::filesystem::path from = utf8Path(path);
    const std::vector<uint8_t> demo = gunzip(whole(from));  // sites serve some that are a gzip inside
    if (demo.empty()) return "could not read it";
    if (isMvdz(demo)) return "it is small already";
    Source in{demo};
    Target out;
    out.stop = &stop;
    const mvdz_error e = mvdz_encode(Source::read, &in, Target::write, &out);
    if (stop) return "stopped";
    if (e.kind != MVDZ_OK) return e.message ? e.message : "could not pack it";
    std::error_code ec;
    if (out.bytes.size() >= std::filesystem::file_size(from, ec)) return "it would not get smaller";
    std::string why;
    if (decode(out.bytes, why, &stop) != demo) return stop ? "stopped" : "the packed demo is not the same";
    std::filesystem::path to = from;
    return replace(from, to.replace_extension(".mvdz"), out.bytes);
}

std::string unpackDemo(const std::string& path, const std::atomic<bool>& stop) {
    const std::filesystem::path from = utf8Path(path);
    std::string why;
    const std::vector<uint8_t> demo = decode(whole(from), why, &stop);
    if (stop) return "stopped";
    if (demo.empty()) return why;
    std::filesystem::path to = from;
    return replace(from, to.replace_extension(".mvd"), demo);
}

void DemoPacker::start(std::vector<std::string> files, bool unpack) {
    if (busy()) return;
    done_ = 0;
    job_ = std::async(std::launch::async, [this, files = std::move(files), unpack] {
        Result r;
        for (const std::string& f : files) {
            if (stop_) break;
            std::error_code ec;
            const std::filesystem::path p = utf8Path(f);
            const uint64_t before = std::filesystem::file_size(p, ec);
            const std::string why = ec ? "could not read it" : unpack ? unpackDemo(f, stop_) : packDemo(f, stop_);
            ++done_;
            if (!why.empty()) { ++r.failed; r.error = f.substr(f.find_last_of("/\\") + 1) + ": " + why; continue; }
            std::filesystem::path now = p;
            r.before += before;
            r.after += std::filesystem::file_size(now.replace_extension(unpack ? ".mvd" : ".mvdz"), ec);
            ++r.files;
        }
        return r;
    });
}

bool DemoPacker::poll(Result& r) {
    if (!job_.valid() || job_.wait_for(std::chrono::seconds(0)) != std::future_status::ready) return false;
    r = job_.get();
    return true;
}

}  // namespace qw
