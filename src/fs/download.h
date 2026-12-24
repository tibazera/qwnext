// One map or skin download from the server, classic QW or FTE chunked, written atomically
// under basedir/<gamedir> (or basedir/qw). Protocol decoding is in SvcParser; this class
// only keeps the transfer state and the file. Reference: ezQuake cl_parse.c
// (CL_ParseDownload, CL_ParseChunkedDownload, CL_RequestADownloadChunk).
#pragma once
#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <map>
#include <optional>
#include <string>
#include <vector>

#include "proto/svc.h"

namespace qw {

// True for "maps/<name>.bsp" or "skins/<name>.pcx" with a name that is safe both as a path and as a protocol argument.
bool mapDownloadName(const std::string& name);

// The client-side QuakeC module a server offers (*csprogs, *csprogssize, *csprogsname in the serverinfo).
struct CsqcFile {
    std::string remote;  // the server's name for it: a plain NAME.dat, only used to ask for it and to look for a local copy
    uint32_t checksum = 0;  // blockChecksum of the file
    int64_t size = 0;
    std::string path() const;  // csprogsvers/<checksum>_<size>.dat, never steered by the server's name
    bool matches(const std::vector<uint8_t>& data) const;
};
std::optional<CsqcFile> csqcOffer(const std::map<std::string, std::string>& serverinfo);

class Download {
public:
    enum class State { Waiting, Active, Done, Failed };
    static constexpr int64_t kMaxSize = 64 << 20;      // ponytail: maps are a few MiB; raise for big pk3s
    static constexpr int64_t kRetryMs = 1000;          // re-request a missing chunk after this long

    // `name` is the map we ask for ("maps/dm6.bsp"); anything but mapDownloadName() fails.
    // Directories are created one level at a time inside basedir; data goes to an exclusive
    // temp file that is checked as a BSP and only then renamed to the real name.
    Download(const std::string& basedir, const std::string& gamedir, const std::string& name);
    // The CSQC module: saved as file.path(), and only if size and checksum match.
    Download(const std::string& basedir, const std::string& gamedir, const CsqcFile& file) : csqc_(file) { start(basedir, gamedir, file.path()); }
    ~Download();
    Download(const Download&) = delete;
    Download& operator=(const Download&) = delete;

    // Returns true when the message made progress (data, announcement, end or failure);
    // ignored blocks (duplicate, out of range, early) return false.
    bool onMessage(const DownloadMsg& m);
    // Chunked: up to `max` block numbers to ask for now (nextdl). Empty when nothing is due.
    std::vector<int> due(int max, int64_t nowMs);

    State state() const { return state_; }
    const std::string& error() const { return error_; }
    const std::string& name() const { return name_; }
    int percent() const;
    int64_t total() const { return total_; }  // bytes, 0 until the server says it
    // Classic transfers need a reliable "nextdl" after each block that is not the last.
    bool wantsNextdl() { bool w = wantsNextdl_; wantsNextdl_ = false; return w; }

private:
    void start(const std::string& basedir, const std::string& gamedir, const std::string& name);
    void fail(const std::string& why);
    void finish();
    bool open();
    void discard();
    bool write(int64_t offset, const uint8_t* data, size_t len);

    std::string name_, error_;
    std::optional<CsqcFile> csqc_;
    std::filesystem::path final_;     // for messages only; all I/O goes through the pinned directory
    std::string finalName_, tempName_;
    // POSIX: a descriptor on the destination directory (all I/O is *at() relative to it).
    // Windows: handles on every directory from basedir down (each opened relative to its parent, reparse points
    // refused by handle); the temp file is created, published and deleted through handles only.
    int dirfd_ = -1;
    std::vector<void*> dirHandles_;
    static bool deleteByHandle(void* h);
    bool dirOk() const;
    bool unlinkTemp(const std::string& name);
    bool renameTemp();
    std::FILE* createExclusive(const std::string& name, bool& exists);
    std::FILE* f_ = nullptr;
    State state_ = State::Waiting;
    int64_t total_ = 0, received_ = 0;
    int percent_ = 0;
    bool wantsNextdl_ = false;
    std::vector<int64_t> asked_;   // chunked: last request time per block, -1 = received
    size_t cursor_ = 0;
};

}  // namespace qw
