// Map download containment checks that run on Windows and POSIX alike (the unit suite is POSIX-only).
// qwnext-dlcheck: prints DLCHECK: PASS or exits non-zero at the first failed check.
#include <cstdio>
#include <cstring>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "fs/download.h"

#ifdef _WIN32
#include <windows.h>
#endif

using namespace qw;
namespace fs = std::filesystem;

static int failures = 0;
static void check(bool ok, const char* what) {
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}

static std::vector<uint8_t> bsp(size_t size, bool valid) {
    std::vector<uint8_t> f(size);
    for (size_t i = 0; i < f.size(); ++i) f[i] = static_cast<uint8_t>(i * 7);
    for (size_t i = 0; i < 4 + 15 * 8; ++i) f[i] = 0;
    f[0] = valid ? 29 : 99;
    return f;
}

// Runs a whole chunked download of `file` and returns the final state.
static Download::State fetch(const fs::path& base, const std::string& game, const std::string& name, const std::vector<uint8_t>& file) {
    Download d(base.string(), game, name);
    DownloadMsg a; a.chunked = true; a.chunk = -1; a.total = static_cast<int>(file.size()); a.name = name;
    d.onMessage(a);
    std::vector<uint8_t> b;
    for (int n = 0; n * kChunkSize < static_cast<int>(file.size()) && d.state() == Download::State::Active; ++n) {
        b.assign(kChunkSize, 0);
        for (int i = 0; i < kChunkSize && n * kChunkSize + i < static_cast<int>(file.size()); ++i) b[i] = file[n * kChunkSize + i];
        DownloadMsg m; m.chunked = true; m.chunk = n; m.data = b.data(); m.len = b.size();
        d.onMessage(m);
    }
    if (d.state() == Download::State::Failed) std::printf("      (%s: %s)\n", name.c_str(), d.error().c_str());
    return d.state();
}

static bool onlyFinalFiles(const fs::path& dir) {  // no *.tmp left behind
    if (!fs::exists(dir)) return true;
    for (auto& e : fs::directory_iterator(dir))
        if (e.path().extension() == ".tmp") return false;
    return true;
}

int main() {
    fs::path base = fs::temp_directory_path() / "qwnext-dlcheck";
    std::error_code ec;
    fs::remove(base / "root" / "linked", ec);  // the link itself first, never what it points to
    fs::remove_all(base, ec);
    fs::create_directories(base / "outside");
    fs::create_directories(base / "root");
    fs::path root = base / "root";

    auto good = bsp(2500, true);
    check(fetch(root, "ktx", "maps/a.bsp", good) == Download::State::Done, "valid map published");
    {
        std::ifstream in(root / "ktx/maps/a.bsp", std::ios::binary);
        std::vector<uint8_t> got((std::istreambuf_iterator<char>(in)), {});
        check(got == good, "published bytes are the validated bytes");
    }
    check(fetch(root, "ktx", "maps/a.bsp", bsp(1800, true)) == Download::State::Done, "existing map replaced");
    check(fetch(root, "ktx", "maps/bad.bsp", bsp(2000, false)) == Download::State::Failed && !fs::exists(root / "ktx/maps/bad.bsp"),
          "invalid BSP refused and not published");
    check(onlyFinalFiles(root / "ktx/maps"), "no temporary file left");
    for (const char* n : {"maps/con.bsp", "maps/NUL.bsp", "maps/com1.x.bsp", "maps/a..bsp", "maps/../x.bsp", "maps/a:b.bsp"})
        check(fetch(root, "ktx", n, good) == Download::State::Failed, (std::string("refused ") + n).c_str());
    check(fetch(root, "evil.", "maps/g.bsp", good) == Download::State::Done && fs::exists(root / "qw/maps/g.bsp"),
          "gamedir with a trailing dot falls back to qw");

#ifdef _WIN32
    {  // While a download lives, nobody may open its directories for writing or deleting (no in-place reparse
       // point, no rename/replace of a level); after it ends they are free again.
        auto canWrite = [](const fs::path& p) {
            HANDLE h = CreateFileW(p.c_str(), FILE_WRITE_ATTRIBUTES | FILE_WRITE_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                                   nullptr, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
            if (h == INVALID_HANDLE_VALUE) return false;
            CloseHandle(h);
            return true;
        };
        auto canDelete = [](const fs::path& p) {
            HANDLE h = CreateFileW(p.c_str(), DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING,
                                   FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
            if (h == INVALID_HANDLE_VALUE) return false;
            CloseHandle(h);
            return true;
        };
        // Turn a directory into a junction to `target` in place (what an attacker with write access would try).
        auto makeJunction = [](const fs::path& dir, const fs::path& target) {
            HANDLE h = CreateFileW(dir.c_str(), GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING,
                                   FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
            if (h == INVALID_HANDLE_VALUE) return false;
            std::wstring sub = L"\\??\\" + fs::absolute(target).wstring();
            std::vector<uint8_t> buf(8 + 8 + (sub.size() + 2) * sizeof(wchar_t), 0);
            auto u16 = [&](size_t at, size_t v) { buf[at] = static_cast<uint8_t>(v); buf[at + 1] = static_cast<uint8_t>(v >> 8); };
            const uint32_t tag = 0xA0000003;  // IO_REPARSE_TAG_MOUNT_POINT
            std::memcpy(buf.data(), &tag, 4);
            u16(4, buf.size() - 8);                        // ReparseDataLength
            u16(8, 0); u16(10, sub.size() * 2);            // SubstituteName offset, length
            u16(12, (sub.size() + 1) * 2); u16(14, 0);     // PrintName offset, length (empty)
            std::memcpy(buf.data() + 16, sub.data(), sub.size() * 2);
            DWORD out = 0;
            BOOL ok = DeviceIoControl(h, 0x000900A4 /* FSCTL_SET_REPARSE_POINT */, buf.data(), static_cast<DWORD>(buf.size()), nullptr, 0, &out, nullptr);
            CloseHandle(h);
            return ok != 0;
        };
        fs::create_directories(base / "victim");
        check(makeJunction(base / "victim", base / "outside"), "junction helper works on an empty directory");
        fs::remove(base / "victim", ec);
        {
            Download d(root.string(), "ktx", "maps/w.bsp");
            DownloadMsg a; a.chunked = true; a.chunk = -1; a.total = 2500; a.name = "maps/w.bsp";
            d.onMessage(a);
            std::vector<uint8_t> b(kChunkSize, 1);
            DownloadMsg m; m.chunked = true; m.chunk = 0; m.data = b.data(); m.len = b.size();
            d.onMessage(m);  // the temp file now exists in the destination
            check(!makeJunction(root / "ktx" / "maps", base / "outside"), "destination with our temp file cannot become a junction");
            check(!canWrite(root / "ktx") && !canWrite(root), "parent directories locked against writers during a download");
            check(!canDelete(root / "ktx" / "maps") && !canDelete(root / "ktx"), "directories locked against rename during a download");
        }
        check(canWrite(root / "ktx") && canDelete(root / "ktx" / "maps"), "directories released after the download");
        {  // The gap before the temp exists: the empty destination becomes a junction after its check. The temp is
           // created through the pinned handle, the recheck sees the reparse point, nothing lands outside.
            fs::create_directories(base / "outside2");
            fs::create_directories(root / "ktx2" / "maps");  // existing and empty (another live Download above holds the basedir)
            Download d(root.string(), "ktx2", "maps/g.bsp");
            check(d.state() != Download::State::Failed, "destination opened before the attack");
            DownloadMsg a; a.chunked = true; a.chunk = -1; a.total = 2500; a.name = "maps/g.bsp";
            d.onMessage(a);
            check(makeJunction(root / "ktx2" / "maps", base / "outside2"), "empty destination turned into a junction mid-download");
            std::vector<uint8_t> b(kChunkSize, 1);
            DownloadMsg m; m.chunked = true; m.chunk = 0; m.data = b.data(); m.len = b.size();
            d.onMessage(m);
            check(d.state() == Download::State::Failed, "download refused after the destination became a junction");
            std::printf("      reason: %s\n", d.error().c_str());
            check(fs::is_empty(base / "outside2"), "nothing written through the junction");
        }
        fs::remove(root / "ktx2" / "maps", ec);  // the junction itself, so remove_all never walks through it
    }
#endif

    // A gamedir that is a link (junction on Windows, symlink on POSIX) to a directory outside the basedir.
#ifdef _WIN32
    std::string cmd = "cmd /c mklink /J \"" + (root / "linked").string() + "\" \"" + (base / "outside").string() + "\" >nul";
    bool made = std::system(cmd.c_str()) == 0;
#else
    fs::create_directory_symlink(base / "outside", root / "linked", ec);
    bool made = !ec;
#endif
    check(made, "test link created");
    if (made) {
        check(fetch(root, "linked", "maps/l.bsp", good) == Download::State::Failed, "download through a linked gamedir refused");
        check(!fs::exists(base / "outside/maps"), "nothing written outside the basedir");
    }
    fs::remove(root / "linked", ec);
    fs::remove_all(base, ec);
    std::printf(failures ? "DLCHECK: FAIL (%d)\n" : "DLCHECK: PASS\n", failures);
    return failures ? 1 : 0;
}
