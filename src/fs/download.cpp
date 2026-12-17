#include "fs/download.h"

#include <algorithm>
#include <system_error>

#include "fs/vfs.h"

namespace qw {
namespace fs = std::filesystem;

Download::Download(const std::string& basedir, const std::string& gamedir, const std::string& name) : name_(name) {
    if (!safeRelativePath(name)) { fail("unsafe download name: " + name); return; }
    bool gameOk = !gamedir.empty() && safeRelativePath(gamedir) && gamedir.find('/') == std::string::npos;
    root_ = fs::path(basedir);
    final_ = root_ / (gameOk ? gamedir : std::string("qw")) / name;
    temp_ = final_;
    temp_ += ".qwnext-tmp";
    std::error_code ec;
    fs::create_directories(final_.parent_path(), ec);
    if (ec || !insideRoot(root_, final_.parent_path())) fail("cannot create " + final_.parent_path().string());
}

Download::~Download() {
    if (f_) {
        std::fclose(f_);
        std::error_code ec;
        fs::remove(temp_, ec);  // an unfinished file never takes the real name
    }
}

void Download::fail(const std::string& why) {
    if (f_) {
        std::fclose(f_);
        f_ = nullptr;
        std::error_code ec;
        fs::remove(temp_, ec);
    }
    state_ = State::Failed;
    error_ = why;
}

bool Download::write(int64_t offset, const uint8_t* data, size_t len) {
    if (!f_) {
        f_ = std::fopen(temp_.string().c_str(), "w+b");
        if (!f_) { fail("cannot open " + temp_.string()); return false; }
    }
    if (std::fseek(f_, static_cast<long>(offset), SEEK_SET) != 0 || std::fwrite(data, 1, len, f_) != len) {
        fail("write error on " + temp_.string());
        return false;
    }
    return true;
}

void Download::finish() {
    if (!f_ && !write(0, nullptr, 0)) return;  // an empty file still gets created
    if (std::fclose(f_) != 0) { f_ = nullptr; fail("write error on " + temp_.string()); return; }
    f_ = nullptr;
    std::error_code ec;
    fs::rename(temp_, final_, ec);
    if (ec) { fail("cannot rename to " + final_.string()); return; }
    percent_ = 100;
    state_ = State::Done;
}

int Download::percent() const { return percent_; }

void Download::onMessage(const DownloadMsg& m) {
    if (state_ == State::Done || state_ == State::Failed) return;
    if (!m.chunked) {
        if (m.size == -1) { fail("file not found on the server: " + name_); return; }
        state_ = State::Active;
        if (received_ + m.size > kMaxSize) { fail("download too large: " + name_); return; }
        if (m.len && !write(received_, m.data, m.len)) return;
        received_ += m.size;
        percent_ = m.percent;
        if (m.percent == 100) finish();
        else wantsNextdl_ = true;
        return;
    }
    if (m.chunk < 0) {
        if (state_ != State::Waiting) { fail("server announced a second download"); return; }
        if (m.total < 0) {
            fail(std::string(m.total == -2 ? "server denied " : m.total == -3 ? "server cancelled " : "file not found on the server: ") + name_);
            return;
        }
        if (m.total > kMaxSize) { fail("download too large: " + name_); return; }
        total_ = m.total;
        asked_.assign(static_cast<size_t>((total_ + kChunkSize - 1) / kChunkSize), 0);
        state_ = State::Active;
        if (asked_.empty()) finish();
        return;
    }
    if (state_ != State::Active) return;  // a block before the announcement, or after the end
    size_t i = static_cast<size_t>(m.chunk);
    if (i >= asked_.size() || asked_[i] < 0) return;  // out of range or duplicate: ignored, like ezQuake
    int64_t off = static_cast<int64_t>(i) * kChunkSize;
    size_t len = static_cast<size_t>(std::min<int64_t>(kChunkSize, total_ - off));  // last block is padded
    if (!write(off, m.data, len)) return;
    asked_[i] = -1;
    received_ += static_cast<int64_t>(len);
    percent_ = static_cast<int>(received_ * 100 / total_);
    if (received_ == total_) finish();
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
