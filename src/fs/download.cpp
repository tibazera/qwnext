#include "fs/download.h"

#include <fcntl.h>
#include <unistd.h>

#include <algorithm>
#include <random>
#include <system_error>

#include "fs/vfs.h"

namespace qw {
namespace fs = std::filesystem;

bool mapDownloadName(const std::string& name) {
    // Only "maps/<name>.bsp", with a name that is also a safe protocol argument
    // (no spaces, quotes, separators or control characters).
    if (name.size() < 10 || name.compare(0, 5, "maps/") != 0 || name.compare(name.size() - 4, 4, ".bsp") != 0)
        return false;
    for (size_t i = 5; i < name.size() - 4; ++i) {
        char c = name[i];
        if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-' ||
              c == '.' || c == '+'))
            return false;
    }
    return safeRelativePath(name);
}

namespace {
// Creates root/<parts...> one level at a time, refusing symlinks and anything that
// resolves outside root, so nothing is ever created outside it.
bool makeContainedDirs(const fs::path& root, const fs::path& rel) {
    std::error_code ec;
    fs::path cur = root;
    if (!fs::is_directory(root, ec) || fs::is_symlink(root, ec)) return false;
    for (const auto& part : rel) {
        cur /= part;
        if (fs::is_symlink(cur, ec)) return false;
        if (!fs::exists(cur, ec)) {
            if (!fs::create_directory(cur, ec) || ec) return false;
        }
        if (!fs::is_directory(cur, ec) || !insideRoot(root, cur)) return false;
    }
    return true;
}
}  // namespace

Download::Download(const std::string& basedir, const std::string& gamedir, const std::string& name) : name_(name) {
    if (!mapDownloadName(name)) { fail("refusing to download " + name + " (only maps/*.bsp)"); return; }
    bool gameOk = !gamedir.empty() && safeRelativePath(gamedir) && gamedir.find('/') == std::string::npos;
    root_ = fs::path(basedir);
    fs::path rel = fs::path(gameOk ? gamedir : std::string("qw")) / fs::path(name).parent_path();
    if (!makeContainedDirs(root_, rel)) { fail("cannot create a contained directory for " + name); return; }
    final_ = root_ / rel / fs::path(name).filename();
}

Download::~Download() { discard(); }

void Download::discard() {
    if (f_) { std::fclose(f_); f_ = nullptr; }
    if (!temp_.empty()) {
        std::error_code ec;
        fs::remove(temp_, ec);  // an unfinished file never takes the real name
        temp_.clear();
    }
}

void Download::fail(const std::string& why) {
    discard();
    state_ = State::Failed;
    error_ = why;
}

bool Download::open() {
    // A fresh, exclusive temp file in the destination directory: O_EXCL never follows a
    // symlink or truncates an existing file (ezQuake opens its temp file exclusively too).
    std::random_device rd;
    for (int attempt = 0; attempt < 8; ++attempt) {
        fs::path t = final_;
        t += ".qwnext-" + std::to_string(rd()) + ".tmp";
        int fd = ::open(t.string().c_str(), O_RDWR | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0644);
        if (fd < 0) {
            if (errno == EEXIST) continue;
            break;
        }
        f_ = ::fdopen(fd, "w+b");
        if (!f_) { ::close(fd); std::error_code ec; fs::remove(t, ec); break; }
        temp_ = t;
        return true;
    }
    fail("cannot create a temporary file next to " + final_.string());
    return false;
}

bool Download::write(int64_t offset, const uint8_t* data, size_t len) {
    if (!f_ && !open()) return false;
    if (std::fseek(f_, static_cast<long>(offset), SEEK_SET) != 0 || (len && std::fwrite(data, 1, len, f_) != len)) {
        fail("write error on " + temp_.string());
        return false;
    }
    return true;
}

void Download::finish() {
    if (!f_ && !open()) return;
    // Check the file before it gets its real name: it must be a BSP whose checksum we can compute.
    std::vector<uint8_t> all(static_cast<size_t>(std::max<int64_t>(received_, 0)));
    std::rewind(f_);
    bool readOk = all.empty() || std::fread(all.data(), 1, all.size(), f_) == all.size();
    if (std::fclose(f_) != 0 || !readOk) { f_ = nullptr; fail("write error on " + temp_.string()); return; }
    f_ = nullptr;
    if (!mapChecksums(all)) { fail("downloaded file is not a valid BSP: " + name_); return; }
    std::error_code ec;
    fs::rename(temp_, final_, ec);
    if (ec) { fail("cannot rename to " + final_.string()); return; }
    temp_.clear();
    percent_ = 100;
    state_ = State::Done;
}

int Download::percent() const { return percent_; }

bool Download::onMessage(const DownloadMsg& m) {
    if (state_ == State::Done || state_ == State::Failed) return false;
    int64_t before = received_;
    State was = state_;
    if (!m.chunked) {
        if (m.size == -1) { fail("file not found on the server: " + name_); return true; }
        state_ = State::Active;
        if (received_ + m.size > kMaxSize) { fail("download too large: " + name_); return true; }
        if (m.len && !write(received_, m.data, m.len)) return true;
        received_ += m.size;
        percent_ = m.percent;
        if (m.percent == 100) finish();
        else wantsNextdl_ = true;
        return true;
    }
    if (m.chunk < 0) {
        if (state_ != State::Waiting) { fail("server announced a second download"); return true; }
        if (m.total < 0) {
            fail(std::string(m.total == -2 ? "server denied " : m.total == -3 ? "server cancelled " : "file not found on the server: ") + name_);
            return true;
        }
        if (m.total > kMaxSize) { fail("download too large: " + name_); return true; }
        total_ = m.total;
        asked_.assign(static_cast<size_t>((total_ + kChunkSize - 1) / kChunkSize), 0);
        state_ = State::Active;
        if (asked_.empty()) finish();
        return true;
    }
    if (state_ != State::Active) return false;  // a block before the announcement, or after the end
    size_t i = static_cast<size_t>(m.chunk);
    if (i >= asked_.size() || asked_[i] < 0) return false;  // out of range or duplicate: ignored, like ezQuake
    int64_t off = static_cast<int64_t>(i) * kChunkSize;
    size_t len = static_cast<size_t>(std::min<int64_t>(kChunkSize, total_ - off));  // last block is padded
    if (!write(off, m.data, len)) return true;
    asked_[i] = -1;
    received_ += static_cast<int64_t>(len);
    percent_ = static_cast<int>(received_ * 100 / total_);
    if (received_ == total_) finish();
    return received_ != before || state_ != was;
}

std::vector<int> Download::due(int max, int64_t nowMs) {
    std::vector<int> out;
    if (state_ != State::Active || asked_.empty()) return out;
    size_t start = cursor_;  // round-robin from where the last call stopped
    for (size_t n = 0; n < asked_.size() && static_cast<int>(out.size()) < max; ++n) {
        size_t i = (start + n) % asked_.size();
        if (asked_[i] < 0) continue;
        if (asked_[i] && nowMs - asked_[i] < kRetryMs) continue;
        asked_[i] = nowMs ? nowMs : 1;
        out.push_back(static_cast<int>(i));
        cursor_ = i + 1;
    }
    return out;
}

}  // namespace qw
