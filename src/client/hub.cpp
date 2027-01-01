#include "client/hub.h"

#include "demo/mvdz.h"

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <ctime>
#include <filesystem>
#include <fstream>
#include <map>

#include "client/updater.h"
#include "proto/qwchar.h"
#include "demo/qwd.h"

namespace qw {
namespace fs = std::filesystem;
namespace {
constexpr uintmax_t kMostList = 4u << 20, kMostDemo = 256u << 20;
double seconds() { return std::chrono::duration<double>(std::chrono::steady_clock::now().time_since_epoch()).count(); }

// A string of JSON from its opening quote on; at is left behind the closing one. False: the text ended first.
bool text(const std::string& s, size_t& at, std::string& out) {
    out.clear();
    for (++at; at < s.size(); ++at) {
        if (s[at] == '"') return ++at, true;
        if (s[at] != '\\') { out += s[at]; continue; }
        if (++at >= s.size()) return false;
        if (s[at] == 'u') { at += 4; out += '?'; }  // no name of a file that we would write has one
        else out += s[at] == 'n' || s[at] == 't' || s[at] == 'r' || s[at] == 'b' || s[at] == 'f' ? ' ' : s[at];
    }
    return false;
}
bool safeName(const std::string& n) {
    if (n.size() < 5 || n.size() > 160 || n[0] == '.' || n[0] == '-' || n[0] == ' ' || n.find_first_of("/\\:*?\"<>|") != std::string::npos) return false;
    if (std::any_of(n.begin(), n.end(), [](unsigned char c) { return c < ' ' || c > '~'; })) return false;
    const std::string end = n.substr(n.size() - 4);
    return end == ".mvd" || end == ".qwd";
}
std::string escaped(const std::string& s) {
    std::string o;
    for (const unsigned char c : s) {
        char b[4];
        if (std::isalnum(c) || c == '-' || c == '_' || c == '.' || c == '~') o += static_cast<char>(c);
        else std::snprintf(b, sizeof b, "%%%02X", c), o += b;
    }
    return o;
}
std::string localTime(const std::string& iso) {  // "2026-12-24T01:11:00Z"
    int y, mo, d, h, mi;
    if (std::sscanf(iso.c_str(), "%4d-%2d-%2dT%2d:%2d", &y, &mo, &d, &h, &mi) != 5) return "";
    const std::chrono::year_month_day day{std::chrono::year(y), std::chrono::month(static_cast<unsigned>(mo)), std::chrono::day(static_cast<unsigned>(d))};
    if (!day.ok()) return "";
    const std::time_t t = std::chrono::system_clock::to_time_t(std::chrono::sys_days(day) + std::chrono::hours(h) + std::chrono::minutes(mi));
    char b[32] = "";
    if (const std::tm* l = std::localtime(&t)) std::strftime(b, sizeof b, "%Y-%m-%d %H:%M", l);
    return b;
}
}  // namespace

std::vector<HubDemo> parseHubDemos(const std::string& s) {  // [{"filename": "...", "download_url": "...", "time": "...", ...}, ...]
    std::vector<HubDemo> out;
    std::map<std::string, std::string> one;
    std::string key, value;
    for (size_t at = 0; at < s.size() && out.size() < 500;) {
        if (s[at] == '{') one.clear(), key.clear(), ++at;
        else if (s[at] == '"') {
            if (!text(s, at, value)) break;
            while (at < s.size() && std::isspace(static_cast<unsigned char>(s[at]))) ++at;
            if (at < s.size() && s[at] == ':') key = value, ++at;
            else if (!key.empty()) one[key] = value, key.clear();
        } else if (s[at++] == '}') {
            HubDemo d{one["filename"], one["download_url"], "", "", localTime(one["time"])};
            one.clear();
            const size_t slash = d.url.find_last_of('/');
            if (!safeName(d.file) || d.url.size() > 500 || (d.url.rfind("http://", 0) != 0 && d.url.rfind("https://", 0) != 0) || slash < 8) continue;
            if (d.url.substr(slash + 1) != d.file || std::any_of(d.url.begin(), d.url.end(), [](unsigned char c) { return c <= ' ' || c > '~'; })) continue;
            d.url = d.url.substr(0, slash + 1) + escaped(d.file);
            const size_t open = d.file.find('['), close = d.file.find(']', open), bar = d.file.find('_');  // MODE_A_vs_B[MAP]DATE.mvd
            if (open != std::string::npos && close != std::string::npos && bar < open) {
                d.players = d.file.substr(bar + 1, open - bar - 1);
                if (const size_t vs = d.players.find("_vs_"); vs != std::string::npos) d.players.replace(vs, 4, " vs ");
                d.match = d.file.substr(0, bar) + ", " + d.file.substr(open + 1, close - open - 1);
            } else d.players = d.file;
            d.players = plainName(d.players);
            out.push_back(std::move(d));
        }
    }
    return out;
}

bool plainMapName(const std::string& map) {
    if (map.size() < 10 || map.size() > 80 || map.rfind("maps/", 0) != 0 || map.substr(map.size() - 4) != ".bsp" || map[5] == '.' || map[5] == '-') return false;
    return std::all_of(map.begin() + 5, map.end(), [](unsigned char c) { return (c < 128 && std::isalnum(c)) || c == '_' || c == '-' || c == '.'; });
}
std::string fetchMap(const std::function<bool(const std::vector<std::string>&)>& run, const std::string& map, const std::string& basedir) {
    if (!plainMapName(map)) return "a map with this name is not asked for: " + map;
    std::error_code ec;
    const fs::path to = utf8Path(basedir) / "qw" / map;
    fs::path part = to;
    part += ".part";
    fs::create_directories(to.parent_path(), ec);
    bool good = run(downloadArgs("https://maps.quakeworld.nu/all/" + map.substr(5), part, "300", kMostDemo));
    if (good) {
        char id[4] = {};
        std::ifstream(part, std::ios::binary).read(id, 4);
        const std::string kind(id, 4);
        good = kind == std::string("\x1d\0\0\0", 4) || kind == "BSP2" || kind == "2PSB";
    }
    if (good) fs::rename(part, to, ec);
    if (good && !ec) return "";
    fs::remove(part, ec);
    return "maps.quakeworld.nu does not have " + map.substr(5);
}

void Hub::refresh(const std::string& folder) {
    if (list_.valid() || seconds() - asked_ < 60) return;
    asked_ = seconds();
    list_ = std::async(std::launch::async, [run = run_, folder]() -> List {
        std::error_code ec;
        fs::create_directories(utf8Path(folder), ec);
        const fs::path to = utf8Path(folder) / "list.part";
        List l;
        if (run(downloadArgs("https://hubapi.quakeworld.nu/v2/demos", to, "20", kMostList))) {
            std::ifstream f(to, std::ios::binary);
            const std::string all((std::istreambuf_iterator<char>(f)), {});
            l.ok = !all.empty() && all[0] == '[';
            l.demos = parseHubDemos(all);
        }
        fs::remove(to, ec);
        return l;
    });
}

std::string hubSaved(const std::string& folder, const std::string& file) {
    std::error_code ec;
    for (const std::string& name : {file, file + "z"}) if (fs::exists(utf8Path(folder) / name, ec)) return folder + "/" + name;
    return "";
}

void Hub::fetch(const HubDemo& d, const std::string& folder, bool pack) {
    if (file_.valid()) return;
    file_ = std::async(std::launch::async, [run = run_, d, folder, pack]() -> std::string {
        std::error_code ec;
        const fs::path to = utf8Path(folder) / d.file, part = utf8Path(folder) / (d.file + ".part");
        const std::string whole = folder + "/" + d.file;
        if (const std::string here = hubSaved(folder, d.file); !here.empty()) return here;
        fs::create_directories(utf8Path(folder), ec);
        const bool got = run(downloadArgs(d.url, part, "300", kMostDemo)) && fs::file_size(part, ec) > 0 && !ec;
        if (got) fs::rename(part, to, ec);
        if (got && !ec) {
            static const std::atomic<bool> never{false};
            return pack && d.file.ends_with(".mvd") && packDemo(whole, never).empty() ? whole + "z" : whole;  // not packed: the demo as it came
        }
        fs::remove(part, ec);
        return "";
    });
}

bool Hub::poll() {
    const auto done = [](const auto& f) { return f.valid() && f.wait_for(std::chrono::seconds(0)) == std::future_status::ready; };
    bool news = false;
    if (done(list_)) {
        List l = list_.get();
        error_ = l.ok ? "" : "The hub did not answer.";
        if (l.ok) demos_ = std::move(l.demos);
        else asked_ = -1e9;
        news = true;
    }
    if (done(file_)) {
        ready_ = file_.get();
        error_ = ready_.empty() ? "Could not download this demo." : "";
        news = true;
    }
    return news;
}

}  // namespace qw
