#include "app/startup.h"

#include <fstream>
#include <SDL3/SDL.h>

#include <algorithm>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <set>

#include "client/number.h"
#include "client/script.h"
#include "demo/qwd.h"
#include "fs/vfs.h"

bool Options::parse(int argc, const char* const* argv) {
    for (int i = 1; i < argc; i++) {
        auto need = [&](int n) { return i + n < argc; };
        if (!std::strcmp(argv[i], "--basedir") && need(1)) basedir = argv[++i];
        else if (!std::strcmp(argv[i], "--game") && need(1)) game = argv[++i];
        else if (!std::strcmp(argv[i], "--demo") && need(1)) demoPath = argv[++i];
        else if (!std::strcmp(argv[i], "--connect") && need(1)) server = argv[++i];
        else if (!std::strcmp(argv[i], "--font") && need(1)) uiFont = argv[++i];
        else if (!std::strcmp(argv[i], "--ui") && need(1)) uiDir = argv[++i];
        else if (!std::strcmp(argv[i], "--update-from") && need(1)) updateUrl = argv[++i];
        else if (!std::strcmp(argv[i], "--updated") && need(1)) updatedTo = argv[++i];
        else if (!std::strcmp(argv[i], "--track") && need(1)) track = std::atoi(argv[++i]);
        else if (!std::strcmp(argv[i], "--size") && need(1)) { sized = true; if (std::sscanf(argv[++i], "%dx%d", &w, &h) != 2) return false; }
        else if (!std::strcmp(argv[i], "--validation")) validation = true;
        else if (!std::strcmp(argv[i], "--selftest") && need(1)) selftest = qw::numberOf(argv[++i]);
        else if (!std::strcmp(argv[i], "--timedemo")) timedemo = true;
        else if (!std::strcmp(argv[i], "--capped")) capped = true;  // the selftest obeys cl_maxfps
        else if (!std::strcmp(argv[i], "--selftest-eof")) selftestEof = true;
        else if (!std::strcmp(argv[i], "--selftest-capture") && need(1)) captureOut = argv[++i];
        else if (!std::strcmp(argv[i], "--config") && need(1)) configPath = argv[++i];
        else if (!std::strcmp(argv[i], "--selftest-page") && need(2)) {
            pageName = argv[++i];
            if (const size_t c = pageName.find(':'); c != std::string::npos) { pageQuery = pageName.substr(c + 1); pageName.resize(c); }
            pageOut = argv[++i];
            if ((pageName != "home" && pageName != "servers" && pageName != "demos" && pageName != "jump" && pageName != "cast" && pageName != "league" && pageName != "settings" && pageName != "console") || pageOut.empty()) return false;
        }
        else if (!std::strcmp(argv[i], "--selftest-capture-first") && need(1)) captureFirst = argv[++i];
        else if (!std::strcmp(argv[i], "--selftest-ui") && need(1)) uiSource = argv[++i];
        else if (!std::strcmp(argv[i], "--selftest-scores")) selftestScores = true;
        else if (!std::strcmp(argv[i], "--selftest-bad") && need(1)) selftestBad.push_back(argv[++i]);
        else if (!std::strcmp(argv[i], "--selftest-do") && need(1)) {
            const char* line = std::strchr(argv[++i], ':');
            if (!line) return false;
            selftestDo.push_back({qw::numberOf(argv[i]), line + 1});
        }
        else if (const std::string go = qw::linkCommand(argv[i]); !go.empty()) startLines += (startLines.empty() ? "" : "\n") + go;  // a link clicked in the browser
        else if (!std::strncmp(argv[i], "qw:", 3)) std::fprintf(stderr, "qwnext: this link names no server\n");
        else if (argv[i][0] == '+' && argv[i][1]) {
            startLines += std::string(startLines.empty() ? "" : "\n") + (argv[i] + 1);
            while (i + 1 < argc && argv[i + 1][0] != '+' && std::strncmp(argv[i + 1], "--", 2) != 0) {
                const std::string word = argv[++i];
                startLines += word.empty() || word.find_first_of(" ;") != std::string::npos ? " \"" + word + "\"" : " " + word;
            }
        }
        else return false;
    }
    if ((!demoPath.empty() && !server.empty()) || w <= 0 || h <= 0 || (timedemo && (demoPath.empty() || selftest > 0))) return false;
    return true;
}

bool parseIntIn(const std::string& t, int lo, int hi, int& out) {  // the whole text an integer in lo..hi
    char* end = nullptr;
    const long v = std::strtol(t.c_str(), &end, 10);
    if (t.empty() || *end || v < lo || v > hi) return false;
    out = static_cast<int>(v);
    return true;
}

bool blank(std::string s) {  // only ASCII whitespace and no-break spaces (U+00A0)
    for (size_t p; (p = s.find("\xc2\xa0")) != std::string::npos;) s.erase(p, 2);
    return s.find_first_not_of(" \t\r\n\v\f") == std::string::npos;
}

bool isQwd(const std::string& path) {  // case-insensitive, shared by the Demos list and openSource
    const size_t dot = path.find_last_of('.');
    if (dot == std::string::npos || !dot) return false;
    std::string ext = path.substr(dot);
    for (char& c : ext) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return ext == ".qwd" || ext == ".mvd" || ext == ".mvdz";
}

std::string utf8(const std::filesystem::path& p) {
    const std::u8string s = p.generic_u8string();
    return {s.begin(), s.end()};
}

std::string demoBeside(const std::string& path, int by) {
    std::vector<std::string> all;
    std::error_code ec;
    for (std::filesystem::directory_iterator it(qw::utf8Path(path).parent_path(), ec), end; !ec && it != end; it.increment(ec))
        if (const std::string p = utf8(it->path()); isQwd(p)) all.push_back(p);
    std::sort(all.begin(), all.end());
    const auto at = std::find(all.begin(), all.end(), utf8(qw::utf8Path(path)));
    if (at == all.end()) return {};
    const long n = static_cast<long>(all.size());
    return all[static_cast<size_t>(((at - all.begin() + by) % n + n) % n)];
}

std::vector<qw::DemoFile> listDemos(const std::string& basedir, const std::string& demoDir) {
    namespace fs = std::filesystem;
    const fs::path base = qw::utf8Path(basedir);
    std::vector<std::pair<fs::file_time_type, qw::DemoFile>> found;
    std::set<std::string> seen;
    // increment(ec), never operator++: a read error mid-scan must not throw out of the frame loop
    const auto add = [&](auto it) {
        std::error_code ec;
        for (const decltype(it) end; it != end; it.increment(ec)) {
            if (ec) return;
            const fs::directory_entry& f = *it;
            std::error_code fec;
            if (!isQwd(utf8(f.path())) || !f.is_regular_file(fec) || !seen.insert(utf8(f.path())).second) continue;
            const auto bytes = f.file_size(fec);
            if (fec) continue;
            const auto when = f.last_write_time(fec);
            if (fec) continue;
            char size[32], date[32] = "";
            std::snprintf(size, sizeof size, "%.1f MB", bytes / 1048576.0);
            const std::string rel = utf8(fs::relative(f.path().parent_path(), base, fec));
            const std::time_t secs = std::chrono::system_clock::to_time_t(std::chrono::time_point_cast<std::chrono::system_clock::duration>(std::chrono::file_clock::to_sys(when)));
            if (const std::tm* lt = std::localtime(&secs)) std::strftime(date, sizeof date, "%Y-%m-%d %H:%M", lt);
            found.push_back({when, {utf8(f.path()), utf8(f.path().filename()), rel, date, size}});
        }
    };
    std::error_code ec;
    for (fs::directory_iterator gi(base, ec), end; !ec && gi != end; gi.increment(ec)) {
        std::error_code gec;
        if (!gi->is_directory(gec)) continue;
        add(fs::directory_iterator(gi->path(), gec));
        add(fs::recursive_directory_iterator(gi->path() / "demos", gec));
    }
    if (demoDir.find('/') != std::string::npos) add(fs::recursive_directory_iterator(base / qw::utf8Path(demoDir), ec));  // the matches' folders are inside
    std::sort(found.begin(), found.end(), [](const auto& a, const auto& b) { return a.first > b.first; });
    std::vector<qw::DemoFile> out;
    for (auto& [t, d] : found)
        if (out.size() < 300) out.push_back(std::move(d));
    return out;
}

std::filesystem::path gameConfigs(const std::string& basedir) { return qw::utf8Path(basedir) / qw::kOwnFolder / "configs"; }

std::filesystem::path homeConfigs() {
#ifdef _WIN32
    const wchar_t* at = _wgetenv(L"APPDATA");
    return at && *at ? std::filesystem::path(at) / "QWNext" / "configs" : std::filesystem::path();
#else
    if (const char* at = std::getenv("XDG_CONFIG_HOME"); at && *at == '/') return std::filesystem::path(at) / "qwnext" / "configs";
    const char* home = std::getenv("HOME");
    return home && *home ? std::filesystem::path(home) / ".config" / "qwnext" / "configs" : std::filesystem::path();
#endif
}

bool copyConfigs(const std::filesystem::path& from, const std::filesystem::path& to) {
    namespace fs = std::filesystem;
    const auto text = [](const fs::path& p) { std::ifstream f(p, std::ios::binary); return std::string(std::istreambuf_iterator<char>(f), {}); };
    std::error_code ec;
    fs::create_directories(to, ec);
    if (ec) return false;
    for (fs::directory_iterator it(from, ec), end; !ec && it != end; it.increment(ec)) {
        std::error_code e;
        if (!it->is_regular_file(e) || it->path().extension() == ".old" || it->path().filename() == "in-home.txt") continue;
        const fs::path there = to / it->path().filename();
        if (fs::exists(there, e)) {
            if (text(there) == text(it->path())) continue;
            fs::path old = there;
            old += ".old";
            fs::copy_file(there, old, fs::copy_options::overwrite_existing, e);
            if (e) return false;
        }
        fs::copy_file(it->path(), there, fs::copy_options::overwrite_existing, e);
        if (e) return false;
    }
    return !ec;
}

std::string settingsFile(const std::string& basedir) {
    namespace fs = std::filesystem;
    const fs::path base = qw::utf8Path(basedir), dir = base / qw::kOwnFolder / "configs";
    std::error_code ec;
    fs::create_directories(dir, ec);
    if (!fs::exists(dir / "qwnext.cfg", ec))
        for (const char* f : {"arsenal.txt", "qwnext.cfg"}) fs::copy_file(base / f, dir / f, fs::copy_options::skip_existing, ec);
    if (const fs::path home = homeConfigs(); !home.empty() && fs::exists(dir / "in-home.txt", ec) && (fs::exists(home / "qwnext.cfg", ec) || copyConfigs(dir, home))) return utf8(home / "qwnext.cfg");
    return utf8(dir / "qwnext.cfg");
}

std::string findBasedir() {
    std::error_code ec;
    for (std::string c : {std::string("."), std::string(SDL_GetBasePath() ? SDL_GetBasePath() : "")})
        if (!c.empty() && std::filesystem::is_regular_file(qw::anyCase(qw::anyCase(qw::utf8Path(c), "id1"), "pak0.pak"), ec)) return c;
    return {};
}
