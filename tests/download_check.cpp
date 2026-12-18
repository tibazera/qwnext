// Map download containment checks that run on Windows and POSIX alike (the unit suite is POSIX-only).
// qwnext-dlcheck: prints DLCHECK: PASS or exits non-zero at the first failed check.
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "fs/download.h"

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
