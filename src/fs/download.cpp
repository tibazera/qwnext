#include "fs/download.h"

#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#include <windows.h>
#else
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#endif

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
#ifdef _WIN32
    // Walk basedir -> destination: create each level, refuse reparse points (symlinks, junctions), and keep a
    // handle on every level opened without FILE_SHARE_DELETE, so no level can be renamed or replaced later.
    fs::path at = fs::path(basedir);
    auto pin = [&](const fs::path& p) -> bool {
        DWORD attr = GetFileAttributesW(p.c_str());
        if (attr == INVALID_FILE_ATTRIBUTES || !(attr & FILE_ATTRIBUTE_DIRECTORY) || (attr & FILE_ATTRIBUTE_REPARSE_POINT)) return false;
        HANDLE h = CreateFileW(p.c_str(), FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING,
                               FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
        if (h == INVALID_HANDLE_VALUE) return false;
        dirHandles_.push_back(h);
        return true;
    };
    bool ok = pin(at);
    for (const auto& part : rel) {
        if (!ok) break;
        at /= part;
        if (!CreateDirectoryW(at.c_str(), nullptr) && GetLastError() != ERROR_ALREADY_EXISTS) { ok = false; break; }
        ok = pin(at);
    }
    if (!ok) { fail("cannot open a contained directory for " + name); return; }
    dirPath_ = at;
#else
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
#endif
    finalName_ = fs::path(name).filename().string();
    final_ = fs::path(basedir) / rel / finalName_;
}

bool Download::dirOk() const {
#ifdef _WIN32
    return !dirPath_.empty();
#else
    return dirfd_ >= 0;
#endif
}

std::FILE* Download::createExclusive(const std::string& t, bool& exists) {
    exists = false;
#ifdef _WIN32
    HANDLE h = CreateFileW((dirPath_ / t).c_str(), GENERIC_READ | GENERIC_WRITE, 0, nullptr, CREATE_NEW,
                           FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
    if (h == INVALID_HANDLE_VALUE) { exists = GetLastError() == ERROR_FILE_EXISTS; return nullptr; }
    int fd = _open_osfhandle(reinterpret_cast<intptr_t>(h), _O_RDWR | _O_BINARY);
    if (fd < 0) { CloseHandle(h); unlinkTemp(t); return nullptr; }
    std::FILE* f = _fdopen(fd, "w+b");
    if (!f) { _close(fd); unlinkTemp(t); }
    return f;
#else
    int fd = ::openat(dirfd_, t.c_str(), O_RDWR | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0644);
    if (fd < 0) { exists = errno == EEXIST; return nullptr; }
    std::FILE* f = ::fdopen(fd, "w+b");
    if (!f) { ::close(fd); unlinkTemp(t); }
    return f;
#endif
}

bool Download::unlinkTemp(const std::string& t) {
#ifdef _WIN32
    return DeleteFileW((dirPath_ / t).c_str()) != 0;
#else
    return ::unlinkat(dirfd_, t.c_str(), 0) == 0;
#endif
}

bool Download::renameTemp() {
#ifdef _WIN32
    return MoveFileExW((dirPath_ / tempName_).c_str(), (dirPath_ / finalName_).c_str(), MOVEFILE_REPLACE_EXISTING) != 0;
#else
    return ::renameat(dirfd_, tempName_.c_str(), dirfd_, finalName_.c_str()) == 0;
#endif
}

Download::~Download() {
    discard();
#ifdef _WIN32
    for (void* h : dirHandles_) CloseHandle(static_cast<HANDLE>(h));
#else
    if (dirfd_ >= 0) ::close(dirfd_);
#endif
}

void Download::discard() {
    if (f_) { std::fclose(f_); f_ = nullptr; }
    if (!tempName_.empty()) {
        unlinkTemp(tempName_);  // an unfinished file never takes the real name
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
    for (int attempt = 0; attempt < 8 && dirOk(); ++attempt) {
        std::string t = finalName_ + ".qwnext-" + std::to_string(rd()) + ".tmp";
        bool exists = false;
        f_ = createExclusive(t, exists);
        if (!f_) {
            if (exists) continue;
            break;
        }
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
    if (!renameTemp()) {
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
