#include "fs/download.h"

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

#include <algorithm>
#include <cerrno>
#include <random>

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

Download::Download(const std::string& basedir, const std::string& gamedir, const std::string& name) : name_(name) {
    if (!mapDownloadName(name)) { fail("refusing to download " + name + " (only maps/*.bsp)"); return; }
    bool gameOk = !gamedir.empty() && safeRelativePath(gamedir) && gamedir.find('/') == std::string::npos;
    fs::path rel = fs::path(gameOk ? gamedir : std::string("qw")) / fs::path(name).parent_path();
    // Walk basedir -> destination with directory descriptors: every level is opened with
    // O_NOFOLLOW relative to its parent, so no path is re-resolved later and a swapped
    // symlink cannot redirect creation, publication or cleanup.
    int fd = ::open(basedir.c_str(), O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
    for (const auto& part : rel) {
        if (fd < 0) break;
        std::string c = part.string();
        if (::mkdirat(fd, c.c_str(), 0755) != 0 && errno != EEXIST) { ::close(fd); fd = -1; break; }
        int next = ::openat(fd, c.c_str(), O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
        ::close(fd);
        fd = next;
    }
    if (fd < 0) { fail("cannot open a contained directory for " + name); return; }
    dirfd_ = fd;
    finalName_ = fs::path(name).filename().string();
    final_ = fs::path(basedir) / rel / finalName_;
}

Download::~Download() {
    discard();
    if (dirfd_ >= 0) ::close(dirfd_);
}

void Download::discard() {
    if (f_) { std::fclose(f_); f_ = nullptr; }
    if (!tempName_.empty()) {
        ::unlinkat(dirfd_, tempName_.c_str(), 0);  // an unfinished file never takes the real name
        tempName_.clear();
    }
}

void Download::fail(const std::string& why) {
    discard();
    state_ = State::Failed;
    error_ = why;
}

bool Download::open() {
    // A fresh, exclusive temp file in the destination directory (ezQuake opens its temp exclusively too).
    std::random_device rd;
    for (int attempt = 0; attempt < 8 && dirfd_ >= 0; ++attempt) {
        std::string t = finalName_ + ".qwnext-" + std::to_string(rd()) + ".tmp";
        int fd = ::openat(dirfd_, t.c_str(), O_RDWR | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0644);
        if (fd < 0) {
            if (errno == EEXIST) continue;
            break;
        }
        f_ = ::fdopen(fd, "w+b");
        if (!f_) { ::close(fd); ::unlinkat(dirfd_, t.c_str(), 0); break; }
        tempName_ = t;
        return true;
    }
    fail("cannot create a temporary file next to " + final_.string());
    return false;
}

bool Download::write(int64_t offset, const uint8_t* data, size_t len) {
    if (!f_ && !open()) return false;
    if (std::fseek(f_, static_cast<long>(offset), SEEK_SET) != 0 || (len && std::fwrite(data, 1, len, f_) != len)) {
        fail("write error on " + final_.string() + " (temporary)");
        return false;
    }
    return true;
}

void Download::finish() {
    if (!f_ && !open()) return;
    // Check the file before it gets its real name: a supported BSP with every lump in bounds.
    std::vector<uint8_t> all(static_cast<size_t>(std::max<int64_t>(received_, 0)));
    std::rewind(f_);
    bool readOk = all.empty() || std::fread(all.data(), 1, all.size(), f_) == all.size();
    if (std::fclose(f_) != 0 || !readOk) { f_ = nullptr; fail("write error on " + final_.string() + " (temporary)"); return; }
    f_ = nullptr;
    if (!validBsp(all)) { fail("downloaded file is not a valid BSP: " + name_); return; }
    if (::renameat(dirfd_, tempName_.c_str(), dirfd_, finalName_.c_str()) != 0) {
        fail("cannot rename to " + final_.string());
        return;
    }
    tempName_.clear();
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
        return m.size > 0 || state_ != was;  // an empty block is not progress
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
