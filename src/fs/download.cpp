#include "fs/download.h"

#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#include <windows.h>
#include <winternl.h>
#else
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#endif

#include <algorithm>
#include <iterator>
#include <cctype>
#include <cstdio>
#include <cerrno>
#include <random>

#include "fs/vfs.h"
#include "demo/qwd.h"  // utf8Path
#include "proto/checksum.h"
#include "world/mdl.h"  // loadPcxSkin

namespace qw {
namespace fs = std::filesystem;

bool mapDownloadName(const std::string& name) {
    // Only "maps/<name>.bsp" or "skins/<name>.pcx", with a name that is also a safe protocol argument
    // (no spaces, quotes, separators or control characters).
    const bool map = name.compare(0, 5, "maps/") == 0, skin = name.compare(0, 6, "skins/") == 0;
    const size_t pre = map ? 5 : 6;
    if ((!map && !skin) || name.size() < pre + 5 || name.compare(name.size() - 4, 4, map ? ".bsp" : ".pcx") != 0) return false;
    for (size_t i = pre; i < name.size() - 4; ++i) {
        char c = name[i];
        if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-' ||
              c == '.' || c == '+'))
            return false;
    }
    // Windows device names (con, nul, com1, ...) and a stem ending in '.' resolve to something else there;
    // refused everywhere so a name means the same file on every platform.
    std::string stem = name.substr(pre, name.size() - pre - 4);
    for (auto& ch : stem) ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
    std::string base = stem.substr(0, stem.find('.'));
    static const char* reserved[] = {"con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
                                     "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9"};
    for (const char* r : reserved)
        if (base == r) return false;
    if (stem.back() == '.') return false;
    return safeRelativePath(name);
}

std::string CsqcFile::path() const {
    char b[64];
    std::snprintf(b, sizeof b, "csprogsvers/%x_%lld.dat", checksum, static_cast<long long>(size));
    return b;
}

bool CsqcFile::matches(const std::vector<uint8_t>& data) const {
    return static_cast<int64_t>(data.size()) == size && blockChecksum(data.data(), data.size()) == checksum;
}

std::optional<CsqcFile> csqcOffer(const std::map<std::string, std::string>& serverinfo) {
    // Both numbers must be whole ("0x5a183265", "209738"); without them nothing could be checked, so nothing is loaded.
    auto number = [&](const char* key) -> uint32_t {
        auto it = serverinfo.find(key);
        if (it == serverinfo.end() || it->second.empty() || !std::isdigit(static_cast<unsigned char>(it->second[0]))) return 0;
        char* end = nullptr;
        const unsigned long long v = std::strtoull(it->second.c_str(), &end, 0);
        return *end || v > 0xffffffffu ? 0 : static_cast<uint32_t>(v);
    };
    CsqcFile f;
    f.checksum = number("*csprogs");
    f.size = number("*csprogssize");
    if (!f.checksum || f.size <= 0 || f.size > Download::kMaxSize) return std::nullopt;
    f.remote = "csprogs.dat";
    if (auto it = serverinfo.find("*csprogsname"); it != serverinfo.end()) {
        const std::string& n = it->second;
        const bool plain = n.size() > 4 && n.size() < 64 && n[0] != '.' && n.compare(n.size() - 4, 4, ".dat") == 0 && n.find("..") == std::string::npos &&
                           std::all_of(n.begin(), n.end(), [](unsigned char c) { return c < 128 && (std::isalnum(c) || c == '_' || c == '-' || c == '.'); });
        if (plain) f.remote = n;
    }
    return f;
}

#ifdef _WIN32
namespace {
// openat() for Windows: NtCreateFile relative to an open directory handle, never following a reparse point.
NTSTATUS openAt(HANDLE root, const std::wstring& name, ACCESS_MASK access, ULONG share, ULONG disposition, ULONG options, HANDLE* out) {
    UNICODE_STRING us;
    us.Buffer = const_cast<PWSTR>(name.c_str());
    us.Length = us.MaximumLength = static_cast<USHORT>(name.size() * sizeof(wchar_t));
    OBJECT_ATTRIBUTES oa;
    InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, root, nullptr);
    IO_STATUS_BLOCK io{};
    return NtCreateFile(out, access | SYNCHRONIZE, &oa, &io, nullptr, FILE_ATTRIBUTE_NORMAL, share, disposition,
                        options | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT, nullptr, 0);
}
// The handle itself (not a name) is a plain directory: not a symlink, junction or other reparse point.
bool plainDirectory(HANDLE h) {
    // Not FileAttributeTagInfo: exFAT and FAT32 have no reparse tags and answer it with ERROR_INVALID_PARAMETER.
    BY_HANDLE_FILE_INFORMATION t{};
    return GetFileInformationByHandle(h, &t) && (t.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) &&
           !(t.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT);
}
constexpr ULONG kFileOpenIf = 3, kFileCreate = 2;          // FILE_OPEN_IF, FILE_CREATE
constexpr ULONG kDirectoryFile = 0x1, kNonDirectoryFile = 0x40;
// Rename goes through ntdll's NtSetInformationFile: SetFileInformationByHandle refuses a RootDirectory.
constexpr auto kFileRenameInformation = static_cast<FILE_INFORMATION_CLASS>(10);  // FileRenameInformation
constexpr NTSTATUS kNameCollision = static_cast<NTSTATUS>(0xC0000035L);  // STATUS_OBJECT_NAME_COLLISION
}  // namespace
#endif

Download::Download(const std::string& basedir, const std::string& gamedir, const std::string& name) {
    start(basedir, gamedir, name);
}

void Download::start(const std::string& basedir, const std::string& gamedir, const std::string& name) {
    name_ = name;
    if (!csqc_ && !mapDownloadName(name)) { fail("refusing to download " + name + " (only maps/*.bsp and skins/*.pcx)"); return; }
    bool gameOk = !gamedir.empty() && gamedir != kOwnFolder && safeRelativePath(gamedir) && gamedir.find('/') == std::string::npos &&
                  gamedir.back() != '.' && gamedir.back() != ' ';  // Windows strips trailing dots and spaces
    fs::path rel = fs::path(gameOk ? gamedir : std::string("qw")) / fs::path(name).parent_path();
#ifdef _WIN32
    // Walk basedir -> destination by handle: each level is opened (or created) relative to its parent's handle
    // without following reparse points, and the opened handle is checked to be a plain directory. Later file
    // operations are relative to the last handle, so no path is resolved again. Handles stay open until the end,
    // never shared for deletion (no level can be renamed or replaced). Every level but the destination is shared
    // for reading only, so nobody can open it for writing, which setting a reparse point needs. The destination
    // must allow write opens (the rename into it opens it for writing), but it is never empty while it matters:
    // our temp file sits in it from creation to publication, and a non-empty directory cannot become a reparse point.
    HANDLE h = CreateFileW(utf8Path(basedir).c_str(), FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES, FILE_SHARE_READ, nullptr,
                           OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
    bool ok = h != INVALID_HANDLE_VALUE;
    if (ok) dirHandles_.push_back(h);
    ok = ok && plainDirectory(h);
    const ULONG destShare = FILE_SHARE_READ | FILE_SHARE_WRITE;
    for (const auto& part : rel) {
        if (!ok) break;
        HANDLE next = nullptr;
        NTSTATUS st = openAt(static_cast<HANDLE>(dirHandles_.back()), part.wstring(), FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES | FILE_ADD_FILE |
                                   FILE_ADD_SUBDIRECTORY, &part == &*std::prev(rel.end()) ? destShare : FILE_SHARE_READ, kFileOpenIf, kDirectoryFile, &next);
        ok = NT_SUCCESS(st);
        if (!ok) std::fprintf(stderr, "download: cannot open %s (NTSTATUS 0x%08lx)\n", part.string().c_str(), static_cast<unsigned long>(st));
        if (ok) dirHandles_.push_back(next);
        ok = ok && plainDirectory(next);
        if (!ok) std::fprintf(stderr, "download: %s is not a plain directory\n", part.string().c_str());
    }
    if (!ok) { fail("cannot open a contained directory for " + name); return; }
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
    final_ = utf8Path(basedir) / rel / finalName_;
}

bool Download::dirOk() const {
#ifdef _WIN32
    return !dirHandles_.empty() && state_ != State::Failed;
#else
    return dirfd_ >= 0;
#endif
}

std::FILE* Download::createExclusive(const std::string& t, bool& exists) {
    exists = false;
#ifdef _WIN32
    HANDLE h = nullptr;
    NTSTATUS st = openAt(static_cast<HANDLE>(dirHandles_.back()), fs::path(t).wstring(), GENERIC_READ | GENERIC_WRITE | DELETE, 0,
                         kFileCreate, kNonDirectoryFile, &h);
    if (!NT_SUCCESS(st)) { exists = st == kNameCollision; return nullptr; }
    // Close the gap between the destination's reparse check and this create: the temp now sits in the directory,
    // so from here on it cannot become a reparse point (NTFS refuses a non-empty one). If it became one before,
    // refuse, and delete the temp by its handle.
    if (!plainDirectory(static_cast<HANDLE>(dirHandles_.back()))) {
        std::fprintf(stderr, "download: destination directory changed into a link while downloading\n");
        deleteByHandle(h);
        CloseHandle(h);
        return nullptr;
    }
    int fd = _open_osfhandle(reinterpret_cast<intptr_t>(h), _O_RDWR | _O_BINARY);
    if (fd < 0) { deleteByHandle(h); CloseHandle(h); return nullptr; }
    std::FILE* f = _fdopen(fd, "w+b");
    if (!f) { deleteByHandle(h); _close(fd); }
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
    (void)t;  // Windows deletes through the open temp handle (closeTemp)
    return true;
#else
    return ::unlinkat(dirfd_, t.c_str(), 0) == 0;
#endif
}

#ifdef _WIN32
bool Download::deleteByHandle(void* h) {
    FILE_DISPOSITION_INFO d{TRUE};
    return SetFileInformationByHandle(static_cast<HANDLE>(h), FileDispositionInfo, &d, sizeof d) != 0;
}
#endif

// Publishes the validated temp file under its final name and closes it. Windows renames the very file that was
// validated (by its still-open handle, into the pinned directory); POSIX renames by name inside the pinned dirfd.
bool Download::renameTemp() {
#ifdef _WIN32
    HANDLE h = reinterpret_cast<HANDLE>(_get_osfhandle(_fileno(f_)));
    std::wstring target = fs::path(finalName_).wstring();
    std::vector<uint8_t> buf(sizeof(FILE_RENAME_INFO) + target.size() * sizeof(wchar_t));
    auto* ri = reinterpret_cast<FILE_RENAME_INFO*>(buf.data());
    ri->ReplaceIfExists = TRUE;
    ri->RootDirectory = static_cast<HANDLE>(dirHandles_.back());
    ri->FileNameLength = static_cast<DWORD>(target.size() * sizeof(wchar_t));
    std::copy(target.begin(), target.end(), ri->FileName);
    IO_STATUS_BLOCK io{};
    NTSTATUS st = 0;
    bool ok = std::fflush(f_) == 0 &&
              NT_SUCCESS(st = NtSetInformationFile(h, &io, ri, static_cast<ULONG>(buf.size()), kFileRenameInformation));
    if (!ok) {
        std::fprintf(stderr, "download: publish failed (NTSTATUS 0x%08lx)\n", static_cast<unsigned long>(st));
        deleteByHandle(h);
    }
    bool closed = std::fclose(f_) == 0;
    f_ = nullptr;
    return ok && closed;
#else
    bool closed = std::fclose(f_) == 0;
    f_ = nullptr;
    return closed && ::renameat(dirfd_, tempName_.c_str(), dirfd_, finalName_.c_str()) == 0;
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
    // An unfinished file never takes the real name. Windows marks the open temp file for deletion by handle;
    // POSIX unlinks the name inside the pinned directory.
#ifdef _WIN32
    if (f_) deleteByHandle(reinterpret_cast<HANDLE>(_get_osfhandle(_fileno(f_))));
#endif
    if (f_) { std::fclose(f_); f_ = nullptr; }
    if (!tempName_.empty()) {
        if (!unlinkTemp(tempName_)) std::fprintf(stderr, "download: could not remove the temporary %s\n", tempName_.c_str());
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
    if (!readOk) { fail("write error on " + final_.string() + " (temporary)"); return; }
    // The temp stays open (and exclusive on Windows) from validation to publication.
    const bool skin = name_.compare(0, 6, "skins/") == 0;
    if (csqc_ && !csqc_->matches(all)) { fail("the downloaded CSQC module does not match the server's checksum"); return; }
    if (csqc_) {
    } else if (skin ? !loadPcxSkin(all, 296, 194) : !validBsp(all)) { fail("downloaded file is not a valid " + std::string(skin ? "PCX skin: " : "BSP: ") + name_); return; }
    if (!renameTemp()) {
        fail("cannot publish " + final_.string());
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
