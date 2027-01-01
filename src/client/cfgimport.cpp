#include "client/cfgimport.h"

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <map>

#include "client/number.h"
#include "client/arsenal.h"  // rulesetNames
#include "client/console.h"
#include "client/settings.h"
#include "client/scene.h"  // safeSkinName
#include "client/script.h"

namespace qw {

// One cfg line into commands: ';' outside quotes separates them, '//' outside quotes starts a comment.
static std::string quote(const std::string& s) { return "\"" + s + "\""; }

// Settings with the name and the values they have in ezQuake.
static const char* const kSame[] = {"cl_hudswap", "gl_flashblend", "gl_simpleitems_orientation", "r_farclip", "con_funchars_mode", "cl_sayfilter_sendboth", "scr_cursor_sensitivity", "mvd_status",
    "sensitivity", "m_yaw", "m_pitch", "cl_maxfps", "cl_bob", "cl_nolerp", "r_dynamic", "r_fastsky",
                                    "r_fastturb", "scr_clock", "scr_autoid", "con_notifytime", "_con_notifylines", "scr_consize", "scr_conalpha", "team", "skin", "r_drawviewmodel",
                                    "sys_inactivesound", "gl_simpleitems", "gl_simpleitems_size", "gl_consolefont", "v_contentblend", "show_fps", "show_speed", "cl_r2g", "cl_safeswitch",
                                    "cl_nopred_weapon", "cl_predict_weaponsound", "cl_predict_projectiles", "cl_predict_beam", "cl_predict_buffer", "cl_predict_smoothview"};

// ezQuake paints with these only where r_fastturb or r_fastsky is on: without it they are a file's untouched defaults.
static const char* const kFlatColors[] = {"r_watercolor", "r_slimecolor", "r_lavacolor", "r_telecolor", "r_skycolor"};

CfgImport importEzCfg(const std::string& text, const std::vector<std::string>& known) {
    CfgImport r;
    int colors[4] = {-1, -1, -1, -1};  // teamtop, teambottom, enemytop, enemybottom
    bool sawColors[2] = {false, false};
    int own[2] = {-1, -1};  // topcolor, bottomcolor
    std::string startFov;   // default_fov: only where the file has no fov
    bool sawFov = false;
    bool flatTurb = false, flatSky = false;
    std::vector<std::string> flat;
    std::map<std::string, std::string> team;  // scr_teaminfo*, hud_teaminfo_show, scr_newhud, gl_textureless, r_drawflat: read together at the end
    std::vector<std::string> aliases;
    for (size_t at = 0, e; at < text.size(); at = e + 1) {  // the names first: a bind may come before its alias
        e = std::min(text.find('\n', at), text.size());
        const std::vector<std::string> w = Console::split(text.substr(at, std::min<size_t>(e - at, 100)));
        if (w.size() > 1 && lowerName(w[0]) == "alias") aliases.push_back(lowerName(w[1]));
    }
    const auto understood = [&](const std::string& command) {
        const std::string c = lowerName(command);
        return std::find(known.begin(), known.end(), c) != known.end() || std::find(aliases.begin(), aliases.end(), c) != aliases.end() || scriptDefaults().contains(c) ||
               std::find(std::begin(kSame), std::end(kSame), c) != std::end(kSame);
    };
    size_t at = 0;
    while (at < text.size()) {
        size_t e = text.find('\n', at);
        if (e == std::string::npos) e = text.size();
        std::string line = text.substr(at, e - at);
        at = e + 1;
        if (!line.empty() && line.back() == '\r') line.pop_back();
        for (const std::string& st : Console::statements(line)) {
            const std::vector<std::string> w = Console::split(st);
            if (w.empty()) continue;
            std::string key = w[0];
            std::transform(key.begin(), key.end(), key.begin(), [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
            const std::string v = w.size() > 1 ? w[1] : std::string();
            const bool on = qw::numberOf(v.c_str()) != 0;
            if (key == "con_notifylines") key = "_con_notifylines";  // its name in newer ezQuakes
            if (key == "r_fastturb") flatTurb = on;
            if (w.size() == 2 && (key.rfind("scr_teaminfo", 0) == 0 || key == "hud_teaminfo_show" || key == "scr_newhud" || key == "gl_textureless" || key == "r_drawflat")) team[key] = v;
            if (w.size() == 2 && (key.rfind("scr_teaminfo", 0) == 0 || key == "gl_textureless") && !scriptDefaults().contains(key)) continue;
            if (key == "r_fastsky") flatSky = on;
            if (int rgb = -1; w.size() == 2 && std::find(std::begin(kFlatColors), std::end(kFlatColors), key) != std::end(kFlatColors) && Settings::parseRgb(v, rgb) && rgb >= 0) {
                flat.push_back(key + " " + v);
                continue;
            }
            if (key == "bind" && w.size() == 3) {
                std::string k = w[1];
                const bool ok = Settings::keyName(k) && w[2].find_first_of("\r\n") == std::string::npos;
                bool known1 = true;
                for (const std::string& part : Console::statements(w[2])) {
                    const std::vector<std::string> pw = Console::split(part);
                    known1 = known1 && !pw.empty() && understood(pw[0]);
                }
                if (ok) r.commands.push_back("bind " + k + " " + quote(w[2]));
                if (!ok || !known1) ++r.binds;
            } else if (key == "bind" || key == "unbind" || key == "unbindall") ++r.binds;
            else if (key == "alias" && w.size() == 3 && Settings::scriptName(w[1]) && w[2].size() <= 4096) {
                r.commands.push_back("alias " + lowerName(w[1]) + " " + quote(w[2]));
                ++r.aliases;
            } else if ((key == "set" || key == "setinfo") && w.size() == 3 && Settings::scriptName(w[1])) r.commands.push_back(key + " " + w[1] + " " + quote(w[2]));
            else if ((key == "tp_took" || key == "tp_pickup" || key == "tp_point") && w.size() > 1) {  // names, one word each
                std::string names;
                for (size_t i = 1; i < w.size(); ++i) names += (i > 1 ? " " : "") + lowerName(w[i]);
                r.commands.push_back("set " + key + " " + quote(names));
            } else if (key == "cl_net_clientport" && std::atoi(v.c_str()) == 27001) {  // ezQuake's default, written in every file: nobody chose it
            } else if (w.size() == 2 && (scriptDefaults().contains(key) || key.rfind("loc_name_", 0) == 0)) r.commands.push_back("set " + key + " " + quote(v));
            else if ((key == "gl_particle_blood_color" || key == "r_explosion_color") && w.size() == 2) {  // "90 47 207" is only its default
                int rgb = -1;
                if (v.find(' ') != std::string::npos && v != "90 47 207" && Settings::parseRgb(v, rgb) && rgb >= 0)
                    r.commands.push_back((key[0] == 'g' ? "set fx_blood_color " : "set fx_explosion_color ") + quote(v));
            } else if (key == "r_part_density" && w.size() == 2) r.commands.push_back("set fx_amount " + quote(v));
            else if (key == "r_part_rain" && w.size() == 2) r.commands.push_back(std::string("set gl_weather_rain ") + (on ? "\"1\"" : "\"0\""));
            else if (key == "scr_newhud" && w.size() == 2) { if (on) r.commands.push_back("hud_style ezquake"); }
            else if ((key == "w_switch" || key == "b_switch") && w.size() == 2) r.commands.push_back("setinfo " + key + " " + quote(v));
            else if (key == "crosshair" && w.size() == 2) r.commands.push_back("crosshair " + std::to_string(std::clamp(std::atoi(v.c_str()), 0, 1)));  // the others are drawings of ezQuake's own
            else if ((key == "topcolor" || key == "bottomcolor") && w.size() == 2) own[key[0] == 'b'] = std::clamp(std::atoi(v.c_str()), 0, kLastColor);
            else if ((key == "mtu" || key == "gender") && w.size() == 2 && !v.empty()) r.commands.push_back("setinfo " + key + " " + quote(v));
            else if (key == "viewsize" && w.size() == 2) r.commands.push_back("set scr_viewsize " + quote(v));
            else if (key == "gl_contrast" && w.size() == 2) r.commands.push_back("set v_contrast " + quote(v));
            else if (key == "gl_colorlights" && w.size() == 2) r.commands.push_back(std::string("r_colorlights ") + (on ? "1" : "0"));
            else if (key == "cl_fakeshaft" && w.size() == 2) r.commands.push_back("cl_fakeshaft " + (qw::numberOf(v.c_str()) > 1 ? "1" : v));  // 2 is one more kind of its own
            else if (key == "ruleset" && w.size() == 2 && std::count(rulesetNames().begin(), rulesetNames().end(), lowerName(v))) r.commands.push_back("ruleset " + lowerName(v));
            else if (key == "cl_chasecam" && w.size() == 2) r.commands.push_back(std::string("cl_chasecam ") + (on ? "0" : "1"));  // the other way round there: 1 is through the eyes
            else if (key == "crosshairsize" && w.size() == 2) r.commands.push_back("crosshairsize " + v);
            else if (key == "crosshaircolor" && Settings::crossColorOf(v) >= Settings::kOwnColor) r.commands.push_back("crosshaircolor " + v);
            else if (key == "msg_trigger" && (w.size() == 3 || w.size() == 5)) r.commands.push_back("msg_trigger " + w[1] + " " + quote(w[2]) + (w.size() == 5 ? " " + w[3] + " " + w[4] : ""));
            else if (key == "alias") {}
            else if (key == "exec") ++r.execs;
            else if (key == "name" && w.size() > 1) r.commands.push_back("name " + quote(v));
            else if (key == "default_fov" && w.size() > 1) startFov = v;
            else if (key == "fov" && w.size() > 1) {
                sawFov = true;
                const int f = static_cast<int>(qw::numberOf(v.c_str()) + 0.5), c = std::clamp(f, 60, 140);
                if (c != f) r.notes.push_back("fov " + v + " -> " + std::to_string(c));
                r.commands.push_back("fov " + std::to_string(c));
            } else if (key == "vid_vsync" && w.size() > 1) r.commands.push_back(std::string("vsync ") + (on ? "1" : "0"));
            else if (key == "gl_gamma" && w.size() > 1) {
                char b[16];
                std::snprintf(b, sizeof b, "gamma %.2f", std::clamp(qw::numberOf(v.c_str()), 0.3, 1.0));
                r.commands.push_back(b);
            } else if (key == "vid_fullscreen" && w.size() > 1) r.commands.push_back(std::string("fullscreen ") + (on ? "1" : "0"));
            else if ((key == "volume" || key == "s_volume") && w.size() > 1) {
                const float f = std::clamp(static_cast<float>(qw::numberOf(v.c_str())), 0.0f, 1.0f);
                char b[16];
                std::snprintf(b, sizeof b, "%.2f", f);
                r.commands.push_back(std::string("volume ") + b);
            } else if (key == "gl_turbalpha" && w.size() > 1) {
                char b[24];
                std::snprintf(b, sizeof b, "r_wateralpha %.2f", std::clamp(qw::numberOf(v.c_str()), 0.1, 1.0));
                r.commands.push_back(b);
            } else if ((key == "gl_anisotropy" || key == "gl_multisamples" || key == "vid_framebuffer_multisample") && w.size() > 1) {
                const bool ani = key == "gl_anisotropy";
                int n = 1;
                while (n * 2 <= std::min(std::atoi(v.c_str()), ani ? 16 : 8)) n *= 2;
                r.commands.push_back((ani ? "r_anisotropy " : "r_msaa ") + std::to_string(!ani && n == 1 ? 0 : n));
            } else if (key == "gl_no24bit" && w.size() > 1) r.commands.push_back(std::string("r_newart ") + (on ? "0" : "1"));
            else if (key == "vid_framebuffer_scale" && w.size() > 1) r.commands.push_back("vid_framebuffer_scale " + v);
            else if (key == "noskins" && w.size() > 1) {
                if (v == "2") r.notes.push_back("noskins 2 -> 0 (QWNext does not separate \"show\" from \"download\")");
                r.commands.push_back(std::string("noskins ") + (v == "1" ? "1" : "0"));
            } else if (key == "teamskin" || key == "enemyskin") {
                const std::string n = safeSkinName(v);
                if (!v.empty() && n.empty()) r.notes.push_back(key + " " + quote(v) + " -> off (invalid name)");
                r.commands.push_back(key + " " + (n.empty() ? "off" : n));
            } else if (key == "teamtopcolor" || key == "teambottomcolor" || key == "enemytopcolor" || key == "enemybottomcolor") {
                const int i = (key[0] == 'e' ? 2 : 0) + (key.find("bottom") != std::string::npos ? 1 : 0);
                colors[i] = std::atoi(v.c_str());
                sawColors[i / 2] = true;
            } else if (w.size() == 2 && !v.empty() && v.find_first_of(" ;\"\r\n") == std::string::npos && std::find(std::begin(kSame), std::end(kSame), key) != std::end(kSame)) {
                r.commands.push_back(key + " " + v);
            } else if (std::find(r.ignored.begin(), r.ignored.end(), key) == r.ignored.end()) r.ignored.push_back(key);
        }
    }
    const auto is = [&](const char* k) { const auto it = team.find(k); return it != team.end() && qw::numberOf(it->second.c_str()) != 0; };
    if (is("scr_newhud") && is("hud_teaminfo_show")) r.commands.push_back("set hud_team \"3\"");
    else if (is("scr_teaminfo") && is("scr_newhud")) {  // the list that is not an element: the element in its place
        r.commands.push_back("set hud_team \"3\"");
        const auto put = [&](const std::string& k, const std::string& v) { r.commands.push_back("set hud_teaminfo_" + k + " " + quote(v)); };
        const auto had = [&](const char* k) { const auto it = team.find(k); return it == team.end() ? 0 : std::atoi(it->second.c_str()); };
        const bool right = !team.contains("scr_teaminfo_align_right") || is("scr_teaminfo_align_right");
        put("show", "1"); put("place", "screen"); put("align_x", right ? "right" : "left"); put("align_y", "center");
        put("pos_x", std::to_string(had("scr_teaminfo_x") + (right ? -8 : 8)));
        put("pos_y", std::to_string(had("scr_teaminfo_y") + 55));  // ponytail: its top at 60% of a screen 432 high, with three in the list
        for (const char* k : {"scale", "loc_width", "name_width", "low_health", "armor_style", "powerup_style", "flag_style", "weapon_style", "show_ammo", "show_countdown", "show_enemies", "show_self", "order"})
            if (const auto it = team.find(std::string("scr_teaminfo_") + k); it != team.end()) put(std::string(k) == "order" ? "layout" : k, it->second);
    } else if (is("scr_teaminfo")) r.commands.push_back(std::string("set hud_team ") + (!team.contains("scr_teaminfo_align_right") || is("scr_teaminfo_align_right") ? "\"2\"" : "\"1\""));  // our own list, on that side
    else if (team.contains("scr_teaminfo")) r.commands.push_back("set hud_team \"0\"");
    if (is("gl_textureless") && !is("r_drawflat"))  // one colour of each texture, without the tints of r_drawflat
        for (const char* c : {"set r_drawflat \"1\"", "set r_floorcolor \"\"", "set r_wallcolor \"\""}) r.commands.push_back(c);
    for (const std::string& f : flat)
        if (f.rfind("r_skycolor", 0) == 0 ? flatSky : flatTurb) r.commands.push_back(f);
    if (!sawFov && !startFov.empty()) r.commands.push_back("fov " + std::to_string(std::clamp(static_cast<int>(qw::numberOf(startFov.c_str()) + 0.5), 60, 140)));
    if (own[0] >= 0 || own[1] >= 0) r.commands.push_back("color " + std::to_string(own[0] < 0 ? own[1] : own[0]) + " " + std::to_string(own[1] < 0 ? own[0] : own[1]));
    for (int k = 0; k < 2; ++k) {
        if (!sawColors[k]) continue;
        const std::string cmd = k ? "enemycolor" : "teamcolor";
        int t = colors[2 * k], b = colors[2 * k + 1];
        if (t < 0 && b < 0) { r.commands.push_back(cmd + " off"); continue; }
        t = std::clamp(t < 0 ? b : t, 0, kLastColor);  // ezQuake keeps -1 per half; QWNext forces both halves
        b = std::clamp(b < 0 ? t : b, 0, kLastColor);
        if (t != colors[2 * k] || b != colors[2 * k + 1])
            r.notes.push_back(cmd + " " + std::to_string(colors[2 * k]) + " " + std::to_string(colors[2 * k + 1]) + " -> " + std::to_string(t) + " " + std::to_string(b));
        r.commands.push_back(cmd + " " + std::to_string(t) + " " + std::to_string(b));
    }
    return r;
}

}  // namespace qw
