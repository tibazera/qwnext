#include "client/cfgimport.h"

#include <algorithm>
#include <cctype>
#include <cstdlib>

#include "client/console.h"
#include "client/scene.h"  // safeSkinName

namespace qw {

// One cfg line into commands: ';' outside quotes separates them, '//' outside quotes starts a comment.
static std::vector<std::string> statements(const std::string& line) {
    std::vector<std::string> out(1);
    bool quoted = false;
    for (size_t i = 0; i < line.size(); ++i) {
        const char c = line[i];
        if (c == '"') quoted = !quoted;
        if (!quoted && c == '/' && i + 1 < line.size() && line[i + 1] == '/') break;
        if (!quoted && c == ';') { out.emplace_back(); continue; }
        out.back() += c;
    }
    return out;
}

static std::string quote(const std::string& s) { return "\"" + s + "\""; }

CfgImport importEzCfg(const std::string& text) {
    CfgImport r;
    int colors[4] = {-1, -1, -1, -1};  // teamtop, teambottom, enemytop, enemybottom
    bool sawColors[2] = {false, false};
    size_t at = 0;
    while (at < text.size()) {
        size_t e = text.find('\n', at);
        if (e == std::string::npos) e = text.size();
        std::string line = text.substr(at, e - at);
        at = e + 1;
        if (!line.empty() && line.back() == '\r') line.pop_back();
        for (const std::string& st : statements(line)) {
            const std::vector<std::string> w = Console::split(st);
            if (w.empty()) continue;
            std::string key = w[0];
            std::transform(key.begin(), key.end(), key.begin(), [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
            const std::string v = w.size() > 1 ? w[1] : std::string();
            const bool on = std::atof(v.c_str()) != 0;
            if (key == "bind" || key == "unbind" || key == "unbindall") ++r.binds;
            else if (key == "alias") ++r.aliases;
            else if (key == "exec") ++r.execs;
            else if (key == "name" && w.size() > 1) r.commands.push_back("name " + quote(v));
            else if (key == "fov" && w.size() > 1) {
                const int f = static_cast<int>(std::atof(v.c_str()) + 0.5), c = std::clamp(f, 60, 130);
                if (c != f) r.notes.push_back("fov " + v + " -> " + std::to_string(c));
                r.commands.push_back("fov " + std::to_string(c));
            } else if (key == "vid_vsync" && w.size() > 1) r.commands.push_back(std::string("vsync ") + (on ? "1" : "0"));
            else if (key == "vid_fullscreen" && w.size() > 1) r.commands.push_back(std::string("fullscreen ") + (on ? "1" : "0"));
            else if (key == "vid_framebuffer_scale" && w.size() > 1) r.commands.push_back("vid_framebuffer_scale " + v);
            else if (key == "noskins" && w.size() > 1) {
                if (v == "2") r.notes.push_back("noskins 2 -> 0 (o QWNext não separa \"mostrar\" de \"baixar\")");
                r.commands.push_back(std::string("noskins ") + (v == "1" ? "1" : "0"));
            } else if (key == "teamskin" || key == "enemyskin") {
                const std::string n = safeSkinName(v);
                if (!v.empty() && n.empty()) r.notes.push_back(key + " " + quote(v) + " -> off (nome inválido)");
                r.commands.push_back(key + " " + (n.empty() ? "off" : n));
            } else if (key == "teamtopcolor" || key == "teambottomcolor" || key == "enemytopcolor" || key == "enemybottomcolor") {
                const int i = (key[0] == 'e' ? 2 : 0) + (key.find("bottom") != std::string::npos ? 1 : 0);
                colors[i] = std::atoi(v.c_str());
                sawColors[i / 2] = true;
            } else if (std::find(r.ignored.begin(), r.ignored.end(), key) == r.ignored.end()) r.ignored.push_back(key);
        }
    }
    for (int k = 0; k < 2; ++k) {
        if (!sawColors[k]) continue;
        const std::string cmd = k ? "enemycolor" : "teamcolor";
        int t = colors[2 * k], b = colors[2 * k + 1];
        if (t < 0 && b < 0) { r.commands.push_back(cmd + " off"); continue; }
        t = std::clamp(t < 0 ? b : t, 0, 13);  // ezQuake keeps -1 per half; QWNext forces both halves
        b = std::clamp(b < 0 ? t : b, 0, 13);
        if (t != colors[2 * k] || b != colors[2 * k + 1])
            r.notes.push_back(cmd + " " + std::to_string(colors[2 * k]) + " " + std::to_string(colors[2 * k + 1]) + " -> " + std::to_string(t) + " " + std::to_string(b));
        r.commands.push_back(cmd + " " + std::to_string(t) + " " + std::to_string(b));
    }
    return r;
}

}  // namespace qw
