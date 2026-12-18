#include "client/settings.h"

#include <filesystem>
#include <fstream>
#include <sstream>

#include "demo/qwd.h"  // utf8Path

namespace qw {

std::string Settings::cleanName(const std::string& s) {
    std::string o;
    for (unsigned char c : s)
        if (c >= 32 && c < 127 && c != '"' && c != '\\' && o.size() < 15) o += static_cast<char>(c);
    return o;
}

Settings Settings::parse(const std::string& text) {
    Settings s;
    std::istringstream in(text);
    std::string line;
    while (std::getline(in, line)) {
        if (!line.empty() && line.back() == '\r') line.pop_back();
        const size_t sp = line.find(' ');
        if (sp == std::string::npos) continue;
        const std::string key = line.substr(0, sp), value = line.substr(sp + 1);
        if (key == "name") {
            if (std::string n = cleanName(value); !n.empty()) s.name = n;
        } else if (key == "fullscreen" && (value == "0" || value == "1")) s.fullscreen = value == "1";
        else if (key == "hud" && (value == "0" || value == "1")) s.showHud = value == "1";
    }
    return s;
}

std::string Settings::serialize() const {
    return "name " + name + "\nfullscreen " + (fullscreen ? "1" : "0") + "\nhud " + (showHud ? "1" : "0") + "\n";
}

Settings Settings::load(const std::string& path) {
    std::ifstream f(utf8Path(path), std::ios::binary);
    if (!f) return {};
    std::ostringstream ss;
    ss << f.rdbuf();
    return parse(ss.str());
}

bool Settings::save(const std::string& path) const {
    const std::filesystem::path p = utf8Path(path), tmp = utf8Path(path + ".tmp");
    {
        std::ofstream f(tmp, std::ios::binary | std::ios::trunc);
        if (!(f << serialize()) || !f.flush()) return false;
    }
    std::error_code ec;
    std::filesystem::rename(tmp, p, ec);
    return !ec;
}

}  // namespace qw
