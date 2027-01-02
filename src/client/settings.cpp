#include "client/colors.h"
#include "client/number.h"
#include "client/settings.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdlib>
#include <charconv>
#include <filesystem>
#include <fstream>
#include <cstdio>
#include <cstring>
#include <random>
#include <sstream>

#include "client/arsenal.h"
#include "client/console.h"
#include "client/script.h"
#include "client/scene.h"  // safeSkinName
#include "demo/qwd.h"  // utf8Path

namespace qw {

static bool parseRange(const std::string& text, int lo, int hi, int& out) {
    int v = 0;
    auto [p, ec] = std::from_chars(text.data(), text.data() + text.size(), v);
    if (ec != std::errc() || p != text.data() + text.size() || v < lo || v > hi) return false;
    out = v;
    return true;
}

bool Settings::parseFov(const std::string& text, int& out) { return parseRange(text, kFovMin, kFovMax, out); }
bool Settings::parseScale(const std::string& text, int& out) { return parseRange(text, kScaleMin, kScaleMax, out); }

bool Settings::parseColors(const std::string& text, int& out) {
    if (text == "off") { out = -1; return true; }
    int t = 0, b = 0;
    const char* end = text.data() + text.size();
    auto [p, ec] = std::from_chars(text.data(), end, t);
    if (ec != std::errc() || (p != end && *p != ' ')) return false;
    b = t;  // one number: both, like ezQuake
    if (p != end) {
        auto [q, ec2] = std::from_chars(p + 1, end, b);
        if (ec2 != std::errc() || q != end) return false;
    }
    if (t < 0 || t > kLastColor || b < 0 || b > kLastColor) return false;
    out = colorPair(t, b);
    return true;
}

std::string Settings::colorsText(int c) {
    return c < 0 ? "off" : std::to_string(topOf(c)) + " " + std::to_string(bottomOf(c));
}

std::string Settings::cleanName(const std::string& s) {
    std::string o;
    for (unsigned char c : s)
        if (c >= 32 && c < 127 && !std::strchr("\"\\$;#", c) && o.size() < 15)  // MVDSV drops or replaces $ ; #
            o += static_cast<char>(c);
    return o;
}

bool Settings::parseVolume(const std::string& text, float& out) {
    char* end = nullptr;
    const float v = std::strtof(text.c_str(), &end);
    if (text.empty() || *end || !(v >= 0 && v <= 1)) return false;
    out = v;
    return true;
}

bool Settings::keyName(std::string& name) {
    static const char* const named[] = {"tab", "enter", "escape", "space", "backspace", "uparrow", "downarrow", "leftarrow", "rightarrow",
                                        "alt", "ctrl", "shift", "ins", "del", "pgdn", "pgup", "home", "end", "pause", "capslock",
                                        "kp_home", "kp_uparrow", "kp_pgup", "kp_leftarrow", "kp_5", "kp_rightarrow", "kp_end",
                                        "kp_downarrow", "kp_pgdn", "kp_enter", "kp_ins", "kp_del", "kp_slash", "kp_minus", "kp_plus",
                                        "kp_star", "mouse1", "mouse2", "mouse3", "mouse4", "mouse5", "mwheelup", "mwheeldown", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12"};
    std::string n;
    for (unsigned char c : name) n += static_cast<char>(std::tolower(c));
    // one printable character, except the ones the console and the settings file give a meaning (quote, ';', space, '`')
    const bool single = n.size() == 1 && n[0] > ' ' && n[0] < 127 && n[0] != '"' && n[0] != ';' && n[0] != '`';
    if (!single && std::find(std::begin(named), std::end(named), n) == std::end(named)) return false;
    name = n;
    return true;
}

// ezQuake writes these as fractions (scr_consize 0.45); kept as whole percents here
static std::string pct(int p) { char b[16]; std::snprintf(b, sizeof b, "%.2f", p / 100.0); return b; }

bool Settings::parseConsole(const std::string& key, const std::string& text, Settings& s) {
    char* end = nullptr;
    const double v = std::strtod(text.c_str(), &end);
    if (text.empty() || *end || !(v >= 0 && v <= 1)) return false;
    const int p = static_cast<int>(v * 100 + 0.5);
    if (key == "scr_consize") { if (p < 10) return false; s.conSize = p; }
    else s.conAlpha = p;
    return true;
}

bool Settings::parseMaxFps(const std::string& text, int& out) {
    char* end = nullptr;
    const long v = std::strtol(text.c_str(), &end, 10);
    if (text.empty() || *end || (v != 0 && (v < 30 || v > 10000))) return false;
    out = static_cast<int>(v);
    return true;
}

bool Settings::parseGamma(const std::string& text, float& out) {
    char* end = nullptr;
    const float v = std::strtof(text.c_str(), &end);
    if (text.empty() || *end || !(v >= 0.3f && v <= 1)) return false;
    out = v;
    return true;
}

bool Settings::parseSensitivity(const std::string& text, float& out) {
    char* end = nullptr;
    const float v = std::strtof(text.c_str(), &end);
    if (text.empty() || *end || !(v >= 0.1f && v <= 50)) return false;
    out = v;
    return true;
}

bool Settings::setWeaponSkin(const std::string& text) {
    const size_t sp = text.find(' ');
    if (sp == std::string::npos) return false;
    const std::string weapon = text.substr(0, sp), id = text.substr(sp + 1);
    if (!skinId(id) || std::none_of(weapons().begin(), weapons().end(), [&](const WeaponSet& w) { return weapon == w.id; })) return false;
    if (id == "qwnext") weaponSkins.erase(weapon); else weaponSkins[weapon] = id == "moderno-ouro" ? "moderno" : id == "new" ? "remastered" : id;  // Modern Gold is retired: the same gun, unpainted
    return true;
}

bool Settings::setModelArt(const std::string& text) {
    const size_t sp = text.find(' ');
    if (sp == std::string::npos) return false;
    const std::string model = text.substr(0, sp), art = text.substr(sp + 1);
    if (!skinId(model)) return false;
    if (art == "off") modelArt.erase(model);
    else if (art == "quake" || art == "remastered" || art == "new" || art == "nquake" || art == "camquake" || art == "faithful") modelArt[model] = art == "quake" ? 0 : art == "nquake" ? 3 : art == "camquake" ? 4 : art == "faithful" ? 5 : 1;  // "new" had no models: it is the remastered now
    else return false;
    return true;
}

bool Settings::scriptName(const std::string& s) {
    return !s.empty() && s.size() < 64 && std::none_of(s.begin(), s.end(), [](unsigned char c) { return c <= ' ' || c == '"' || c == ';' || c == '$' || c == '\\'; });
}

bool Settings::infoText(const std::string& s) { return s.size() < 64 && s.find_first_of("\\\"\r\n") == std::string::npos; }

std::map<std::string, std::string> Settings::cvars() const {
    std::map<std::string, std::string> m;
    std::istringstream lines(this->lines());
    for (std::string l; std::getline(lines, l);) {
        const size_t sp = l.find(' ');
        const std::string k = l.substr(0, sp);
        if (k.empty()) continue;
        if (k != "bind" && k != "alias" && k != "set" && k != "setinfo" && k != "fav_server" && k != "weapon_skin" && k != "model_art") m[k] = sp == std::string::npos ? "" : l.substr(sp + 1);
    }
    return m;
}

bool Settings::setTrigger(const std::vector<std::string>& w) {
    if ((w.size() != 3 && w.size() != 5) || !scriptName(w[1]) || w[1].size() > 31 || w[2].empty() || w[2].size() > 63 || w[2].find_first_of("\"\r\n") != std::string::npos) return false;
    if (w.size() == 5 && (w[3] != "-l" || w[4].size() != 1 || w[4][0] < '0' || w[4][0] > '3')) return false;
    auto it = std::find_if(triggers.begin(), triggers.end(), [&](const MsgTrigger& t) { return t.alias == w[1]; });
    if (it == triggers.end()) {
        if (triggers.size() >= 256) return false;
        it = triggers.insert(it, {w[1], "", 2});
    }
    it->text = w[2];
    if (w.size() == 5) it->level = w[4][0] - '0';
    return true;
}

bool Settings::setNewArt(const std::string& key, const std::string& value) {
    int* art = newArt(key);
    if (!art || value.size() != 1 || value[0] < '0' || value[0] > (art == &newWorld ? '6' : '5')) return false;
    *art = value == "2" || (value == "5" && (art == &newWorld || art == &newPlayers)) ? 1 : value[0] - '0';
    return true;
}

int* Settings::newArt(const std::string& key) {
    return key == "r_newart_world" ? &newWorld : key == "r_newart_weapons" ? &newWeapons : key == "r_newart_items" ? &newItems
         : key == "r_newart_players" ? &newPlayers : nullptr;
}

// The presets with QWNext's own effects: an old file that lacks one of those switches takes it from here.
static bool ownLook(const std::string& preset) { return preset == "qwnext" || preset == "alto" || preset == "maximo"; }

bool Settings::address(const std::string& s) {
    const size_t c = s.find(':');
    return s.size() < 128 && c != std::string::npos && c > 0 && c + 1 < s.size() && s.find_first_not_of("0123456789", c + 1) == std::string::npos &&
           s.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-") == c;
}

Settings Settings::parse(const std::string& text) {
    Settings s;
    if (!text.empty()) s.newWorld = s.newWeapons = s.newItems = s.newPlayers = text.find("gfx_preset ") == std::string::npos || text.find("gfx_preset qwnext") != std::string::npos || text.find("gfx_preset maximo") != std::string::npos;
    bool sawBloom = false, sawParticles = false, sawColor = false, sawWater = false, sawSky = false, sawAniso = false;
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
        else if (key == "vsync" && (value == "0" || value == "1")) s.vsync = value == "1";
        else if (key == "fov") parseFov(value, s.fov);
        else if (key == "renderscale") parseScale(value, s.renderScale);
        else if (key == "teamcolor") parseColors(value, s.teamColor);
        else if (key == "noskins" && (value == "0" || value == "1")) s.noSkins = value == "1";
        else if (key == "team") s.team = cleanName(value).substr(0, 4);
        else if (key == "skin") s.skin = safeSkinName(value);
        else if (key == "color") { int c; if (parseColors(value, c) && c >= 0) { s.topColor = topOf(c); s.bottomColor = bottomOf(c); } }
        else if (key == "show_fps" && (value == "0" || value == "1")) s.showFps = value == "1";
        else if ((key == "r_dynamic" || key == "r_fullbright") && (value == "0" || value == "1"))
            (key == "r_dynamic" ? s.dynamicLights : s.fullbright) = value == "1";
        else if (key == "r_particles" && value.size() == 1 && value[0] >= '0' && value[0] <= '2') { s.particles = value[0] - '0'; sawParticles = true; }
        else if (key == "r_colorlights" && (value == "0" || value == "1")) { s.colorLights = value == "1"; sawColor = true; }
        else if (key == "r_sky3d" && (value == "0" || value == "1")) { s.sky3d = value == "1"; sawSky = true; }
        else if (key == "weapon_skin") s.setWeaponSkin(value);
        else if (key == "model_art") s.setModelArt(value);
        else if (key == "gl_simpleitems") s.simpleItems = std::strtod(value.c_str(), nullptr) != 0;
        else if (key == "gl_simpleitems_size") {
            const float v = qw::realOf(value.c_str());
            if (std::isfinite(v)) s.simpleSize = std::clamp(v, 1.0f, 16.0f);
        } else if (key == "hud_style" && (bareHud(value) || value == "placas" || value == "league" || value == "simples" || value == "remaster" || value == "original" || value == "ezquake")) s.hudStyle = value;
        else if (key == "gl_consolefont" && !value.empty() && value.size() <= 40 && value.find_first_of("\\/\" ") == std::string::npos) s.charset = value;
        else if (key == "ruleset" && std::count(rulesetNames().begin(), rulesetNames().end(), value)) s.ruleset = value;
        else if (s.newArt(key)) s.setNewArt(key, value);
        else if (key == "r_lowlatency" && (value == "0" || value == "1" || value == "2")) s.lowLatency = value[0] - '0';
        else if (key == "fav_server" && address(value) && s.favourites.size() < 128 && std::find(s.favourites.begin(), s.favourites.end(), value) == s.favourites.end())
            s.favourites.push_back(value);
        else if (key == "r_fsr" && (value == "0" || value == "1" || value == "2" || value == "3")) s.fsr = value[0] - '0';
        else if (key == "r_msaa") parsePower(value, 8, s.msaa);
        else if (key == "r_anisotropy") sawAniso = parsePower(value, 16, s.anisotropy) || sawAniso;
        else if (key == "r_wateralpha") sawWater = parseWaterAlpha(value, s.waterAlpha) || sawWater;
        else if (int* rgb = s.mapColor(key)) parseRgb(value, *rgb);
        else if (key == "v_contentblend") {
            char* e = nullptr;
            const float v = std::strtof(value.c_str(), &e);
            if (!value.empty() && !*e && v >= 0 && v <= 1) s.contentBlend = static_cast<int>(v * 100 + 0.5f);
        }
        else if (key == "r_bloom" && (value == "0" || value == "1")) { s.bloom = value == "1"; sawBloom = true; }
        else if (key == "scr_autoid" && value.size() == 1 && value[0] >= '0' && value[0] <= '6') s.autoId = value[0] - '0';
        else if (key == "con_notifytime" || key == "_con_notifylines") {
            char* e = nullptr;
            const long v = std::strtol(value.c_str(), &e, 10);
            if (!value.empty() && !*e && v >= (key[0] == '_' ? 0 : 1) && v <= (key[0] == '_' ? 16 : 20))
                (key[0] == '_' ? s.notifyLines : s.notifyTime) = static_cast<int>(v);
        } else if (key == "m_yaw") {
            char* e = nullptr;
            const float v = std::strtof(value.c_str(), &e);
            if (!value.empty() && !*e && std::fabs(v) >= 0.001f && std::fabs(v) <= 1) s.mYaw = v;
        } else if (key == "m_pitch") {  // its sign is invertmouse
            char* e = nullptr;
            const float v = std::strtof(value.c_str(), &e);
            if (!value.empty() && !*e && std::fabs(v) >= 0.0001f && std::fabs(v) <= 1) s.mPitch = std::fabs(v);
        }
        else if (key == "cl_chasecam" && (value == "0" || value == "1")) s.chaseCam = value == "1";
        else if (key == "r_fastsky" && (value == "0" || value == "1")) s.fastSky = value == "1";
        else if (key == "r_drawflat") { if (value == "1") s.vars[key] = value; }  // files from when it was a setting of its own
        else if (key == "r_fastturb" && (value == "0" || value == "1")) s.fastTurb = value == "1";
        else if (key == "show_ping" && (value == "0" || value == "1")) s.showPing = value == "1";
        else if (key == "show_speed" && (value == "0" || value == "1")) s.showSpeed = value == "1";
        else if (key == "gfx_preset" && (value == "competitivo" || value == "classico" || value == "qwnext" || value == "maximo" || value == "minimo" || value == "medio" || value == "alto" || value == "limpo" || value == "eyecandy" || value == "higheyecandy")) s.gfxPreset = value;
        else if ((key == "sys_inactivesound" || key == "cl_run") && (value == "0" || value == "1"))
            (key == "cl_run" ? s.alwaysRun : s.inactiveSound) = value == "1";
        else if (key == "cl_bob") s.viewBob = bobSize(value);
        else if (key == "cl_nolerp") s.noLerp = std::strtod(value.c_str(), nullptr) != 0;
        else if (key == "cl_fakeshaft") { const float f = qw::realOf(value.c_str()); if (f >= 0 && f <= 1) s.fakeShaft = f; }
        else if (key == "scr_clock" && (value == "0" || value == "1")) s.showClock = value == "1";
        else if (key == "scr_consize" || key == "scr_conalpha") parseConsole(key, value, s);
        else if (key == "r_drawviewmodel") { const float f = qw::realOf(value.c_str()); if (f >= 0 && f <= 1) s.drawViewModel = f; }
        else if (key == "invertmouse" && (value == "0" || value == "1")) s.invertMouse = value == "1";
        else if (key == "cl_maxfps") parseMaxFps(value, s.maxFps);
        else if (key == "crosshairsize") {
            const float f = qw::realOf(value.c_str());
            if (value.find('.') == std::string::npos) { if (f >= 1 && f <= 4) s.crossSize = f / 2; }  // files of before: steps of 50%
            else if (f >= 0.1f && f <= 20) s.crossSize = f;
        }
        else if (key == "crosshaircolor") { if (const int c = crossColorOf(value); c >= 0) s.crossColor = c; }
        else if (key == "crosshair" && value.size() == 1 && value[0] >= '0' && value[0] <= '3') s.crosshair = value[0] - '0';
        else if (key == "teamskin") s.teamSkin = safeSkinName(value);
        else if (key == "enemyskin") s.enemySkin = safeSkinName(value);
        else if (key == "enemycolor") parseColors(value, s.enemyColor);
        else if (key == "volume") parseVolume(value, s.volume);
        else if (key == "spectator" && (value == "0" || value == "1")) s.spectator = value == "1";
        else if (key == "sensitivity") parseSensitivity(value, s.sensitivity);
        else if (key == "gamma") parseGamma(value, s.gamma);
        else if (key == "menu_theme") parseTheme(value, s.menuTheme);
        else if (key == "ui_font" && !value.empty() && value.size() <= 40 && value.find_first_of("\\/\"") == std::string::npos) s.uiFont = value;
        else if (key == "language" && (value == "en" || value == "pt-BR")) s.language = value;
        else if (s.module.contains(key)) s.setModule(key, value);
        else if (key == "set" || key == "alias" || key == "setinfo") {  // KEY NAME "TEXT"
            const size_t ns = value.find(' ');
            const std::string n = value.substr(0, ns);
            std::string t = ns == std::string::npos ? "" : value.substr(ns + 1);
            if (t.size() >= 2 && t.front() == '"' && t.back() == '"') t = t.substr(1, t.size() - 2);
            const auto put = [&](auto& to) { if (scriptName(n) && t.size() <= 4096 && to.size() < 4096 && (key != "setinfo" || infoText(t))) to[n] = t; };
            if (key == "set") put(s.vars);
            else put(key == "alias" ? s.aliases : s.info);
        }
        else if (key == "msg_trigger") s.setTrigger(Console::split("msg_trigger " + value));
        else if (key == "bind" || key == "bind_broadcast") {  // "bind KEY LINE"
            const size_t ks = value.find(' ');
            std::string k = value.substr(0, ks);
            if (keyName(k)) (key == "bind" ? s.binds : s.castBinds)[k] = ks == std::string::npos || value.find_first_not_of(' ', ks) == std::string::npos ? "" : value.substr(ks + 1);  // empty: a default key that does nothing
        }
        else if (scriptDefaults().contains(key) && value.size() <= 4096)  // a variable written by hand without "set"
            s.vars[key] = value.size() >= 2 && value.front() == '"' && value.back() == '"' ? value.substr(1, value.size() - 2) : value;
    }
    if (!text.empty() && !sawColor) s.colorLights = ownLook(s.gfxPreset);  // same rule as r_bloom below
    if (!text.empty() && !sawAniso) s.anisotropy = ownLook(s.gfxPreset) ? 16 : 1;
    if (!text.empty() && !sawSky) s.sky3d = ownLook(s.gfxPreset);
    if (!text.empty() && !sawWater) s.waterAlpha = ownLook(s.gfxPreset) ? 60 : 100;
    if (!text.empty() && !sawBloom) {  // a file from before r_bloom: the qwnext preset gains the new effects, others stay as they were
        s.bloom = ownLook(s.gfxPreset);
        if (!sawParticles) s.particles = 1;  // the default back then
        if (s.bloom && s.particles == 1) s.particles = 2;
    }
    return s;
}

bool Settings::setModule(const std::string& key, const std::string& value) {
    char* end = nullptr;
    const float x = std::strtof(value.c_str(), &end);
    const auto it = module.find(key);
    if (it == module.end() || value.empty() || *end || !(std::fabs(x) <= 1000)) return false;
    it->second = value;
    return true;
}

std::string Settings::moduleCvar(const std::string& name) const {
    if (const auto it = module.find(name); it != module.end()) return it->second;
    if (name == "r_drawviewmodel") return bobText(drawViewModel);
    if (name == "cl_nolerp") return noLerp ? "1" : "0";
    if (name == "r_drawviewmodelinvis" || name == "r_drawviewmodel_invisible") return "1";  // the first is FTE's name for it
    if (name == "cl_fakeshaft") return bobText(fakeShaft);
    if (name == "cl_fakeshaft_extra_updates") return "1";  // the bolt follows the crosshair on every frame
    if (name == "fov") return bobText(fov);
    if (const auto it = vars.find(name); it != vars.end()) return it->second;
    return "";  // cl_independentPhysics too: the command being typed is in the replay, so the module need not smooth the steps
}

std::string Settings::sendName() const {
    return name.find_first_not_of(' ') == std::string::npos ? "qwnext" : name;
}

const std::vector<std::pair<std::string, std::string>>& Settings::cfgParts() {
    static const std::vector<std::pair<std::string, std::string>> kParts = {
        {"player", "Player and connection"}, {"prediction", "Prediction"}, {"team", "Team and enemy"}, {"mouse", "Mouse and movement"}, {"video", "Video"},
        {"world", "Map, weapons and models"}, {"colors", "Map colors"}, {"effects", "Effects"}, {"hud", "HUD"}, {"crosshair", "Crosshair"}, {"sound", "Sound"},
        {"interface", "Menu, console and letters"}, {"chat", "Chat and team messages"}, {"match", "Demos and matches"}, {"servers", "Favourite servers"},
        {"other", "Your own variables"}, {"scripts", "Aliases and triggers"}, {"keys", "Keys"}};
    return kParts;
}

size_t Settings::cfgPart(const std::string& line) {
    // The first that fits: a whole name, or the start of one when it ends in '*'.
    static const std::vector<std::pair<std::string, std::vector<const char*>>> kWhere = {
        {"keys", {"bind", "bind_broadcast", "viewer_keys"}}, {"scripts", {"alias", "msg_trigger"}}, {"servers", {"fav_server"}},
        {"prediction", {"cl_predict_*", "_cl_predict_*", "cl_nopred*", "cl_csqc", "cl_pext_*"}},
        {"team", {"team", "teamcolor", "enemycolor", "teamskin", "enemyskin", "teamquadskin", "teampentskin", "teambothskin", "enemyquadskin", "enemypentskin", "enemybothskin", "teamforceskins", "enemyforceskins", "noskins", "r_skincolormode*", "r_teamskincolor", "r_enemyskincolor", "r_fullbrightskins"}},
        {"player", {"name", "skin", "color", "setinfo", "spectator", "ruleset", "rate", "cl_bestroute", "cl_portpingprobe*", "cl_proxyaddr", "cl_steadysend", "cl_chasecam", "cl_track_killer", "cl_fakename*", "allow_*", "cl_restrictions", "cl_timeout", "cl_c2s*"}},
        {"mouse", {"sensitivity", "invertmouse", "m_*", "cl_run", "cl_forwardspeed", "cl_backspeed", "cl_sidespeed", "cl_upspeed", "cl_pitchspeed", "cl_yawspeed", "cl_anglespeedkey", "cl_smartjump", "cl_socd", "cl_safestrafe", "cl_weapon*", "cl_safestrafe", "cl_iDrive"}},
        {"video", {"fov", "default_fov", "fullscreen", "vsync", "renderscale", "gamma", "gfx_preset", "cl_maxfps*", "fps_*", "vid_*", "r_fsr", "r_msaa", "r_anisotropy", "r_lowlatency", "r_texturecache", "gl_max_size", "gl_texturemode", "gl_loadlitfiles", "gl_lumatextures", "gl_smoothmodels", "gl_playermip", "gl_miptexlevel", "gl_modulate", "v_contrast", "sys_inactivesleep", "sys_highpriority"}},
        {"crosshair", {"crosshair*"}},
        {"hud", {"hud*", "r_netgraph*", "r_tracker*", "scr_scoreboard*", "scr_autoid*", "scr_teaminfo*", "scr_damage*", "scr_clock*", "scr_gameclock*", "scr_viewsize", "scr_coloredfrags*", "scr_centertime", "show_*", "sb_*", "con_fragmessages", "cl_sbar"}},
        {"colors", {"r_wateralpha", "r_watercolor", "r_slimecolor", "r_lavacolor", "r_telecolor", "r_skycolor", "r_skyname", "r_fx_fog*", "r_underwatercolor", "r_wallcolor", "r_floorcolor", "v_contentblend", "gl_watershed*"}},
        {"world", {"weapon_skin", "model_art", "r_newart*", "r_texturepack*", "gl_simpleitems*", "r_drawviewmodel*", "r_viewmodel*", "r_viewpreselgun", "cl_gun*", "cl_r2g", "cl_model_*", "r_drawvweps", "cl_novweps", "r_sky3d", "r_fastsky", "r_fastturb", "r_drawflat*", "r_fullbright", "gl_outline*", "cl_nolerp", "gl_noinlinergb"}},
        {"effects", {"fx_*", "gl_weather_rain", "gl_coronas", "gl_caustics", "gl_powerupshells*", "r_*", "v_*", "gl_custom_*", "gl_polyblend", "gl_cshiftpercent", "cl_bob*", "cl_roll*", "cl_muzzleflash*", "cl_bonusflash", "cl_fakeshaft*", "cl_deadbodyfilter", "cl_gibfilter", "cl_backpackfilter", "cl_hide*"}},
        {"sound", {"volume", "s_*", "cl_staticsounds", "sys_inactivesound"}},
        {"match", {"demo_dir", "demo_autoplay", "qtv_buffertime", "log_dir", "sshot_dir", "sshot_format", "image_jpeg_quality_level", "match_*", "cl_demospeed", "demo_capture_*", "demo_getmaps", "demo_mvdz", "mvd_*", "scr_autotrack*"}},
        {"interface", {"cl_update", "cl_savehistory", "race_save", "race_speeds", "race_guide", "scr_netwarning", "sys_disable_alt_enter", "cl_window_caption", "cfg_autosave", "cfg_backup", "cl_confirmquit", "language", "menu_*", "ui_*", "gl_consolefont", "scr_con*", "con_*", "_con_*", "scr_coloredtext"}},
        {"chat", {"cl_chatstatus", "tp_*", "loc_name_*", "ignore_*", "cl_say*", "cl_floodprot*", "cl_fp_*", "k_*"}},
    };
    static const std::map<std::string, size_t> kIndex = [] {
        std::map<std::string, size_t> m;
        for (size_t i = 0; i < cfgParts().size(); i++) m[cfgParts()[i].first] = i;
        return m;
    }();
    std::istringstream words(line);
    std::string key;
    words >> key;
    if (key == "set") words >> key;
    for (const auto& [part, names] : kWhere)
        for (const std::string_view n : names)
            if (n.back() == '*' ? key.compare(0, n.size() - 1, n, 0, n.size() - 1) == 0 : key == n) return kIndex.at(part);
    return kIndex.at("other");
}

namespace {
std::vector<std::string> inParts(const std::string& lines) {
    std::vector<std::string> parts(Settings::cfgParts().size());
    std::istringstream in(lines);
    for (std::string l; std::getline(in, l);)
        if (!l.empty()) parts[Settings::cfgPart(l)] += l + "\n";
    return parts;
}
}  // namespace

std::string Settings::partOf(const std::string& word) const {
    const auto parts = inParts(lines());
    for (size_t i = 0; i < parts.size(); i++)
        if (cfgParts()[i].first == word) return kPartMark + cfgParts()[i].second + "\n" + parts[i];
    return "";
}

std::string Settings::serialize() const {
    const auto parts = inParts(lines());
    std::string out = "// QWNext settings. The client writes this file; change it only while the client is closed.\n";
    for (size_t i = 0; i < parts.size(); i++)
        if (!parts[i].empty()) out += "\n// ======== " + cfgParts()[i].second + " ========\n" + parts[i];
    return out;
}

std::string Settings::lines() const {
    return "name " + name + "\nfullscreen " + (fullscreen ? "1" : "0") + "\nhud " + (showHud ? "1" : "0") + "\nvsync " + (vsync ? "1" : "0") + "\nfov " + std::to_string(fov) + "\nrenderscale " + std::to_string(renderScale) + "\nteamcolor " + colorsText(teamColor) + "\nenemycolor " + colorsText(enemyColor) + "\nnoskins " + (noSkins ? "1" : "0") + "\nteamskin " + teamSkin + "\nenemyskin " + enemySkin + "\nvolume " + [&] {
        char b[16];
        std::snprintf(b, sizeof b, "%.2f", volume);
        return std::string(b);
    }() + "\nspectator " + (spectator ? "1" : "0") + "\nmenu_theme " + menuTheme + "\nui_font " + uiFont + "\nteam " + team + "\nskin " + skin + "\ncolor " + std::to_string(topColor) + " " + std::to_string(bottomColor) + "\nshow_fps " + (showFps ? "1" : "0") + "\nscr_clock " + (showClock ? "1" : "0") + "\ncl_bob " + bobText(viewBob) + "\ncl_nolerp " + (noLerp ? "1" : "0") + "\ncl_fakeshaft " + [&] { char b[16]; std::snprintf(b, sizeof b, "%g", fakeShaft); return std::string(b); }() + "\nscr_autoid " + std::to_string(autoId) + "\ncon_notifytime " + std::to_string(notifyTime) +
           "\n_con_notifylines " + std::to_string(notifyLines) + "\nm_yaw " + [&] { char b[16]; std::snprintf(b, sizeof b, "%g", mYaw); return std::string(b); }() + "\nm_pitch " + [&] { char b[16]; std::snprintf(b, sizeof b, "%g", mPitch); return std::string(b); }() + "\ncl_chasecam " + (chaseCam ? "1" : "0") + "\nr_fastsky " + (fastSky ? "1" : "0") + "\nr_fastturb " + (fastTurb ? "1" : "0") + "\nshow_speed " + (showSpeed ? "1" : "0") + "\nshow_ping " + (showPing ? "1" : "0") + "\ngfx_preset " + gfxPreset + "\nsys_inactivesound " + (inactiveSound ? "1" : "0") + "\ncl_run " + (alwaysRun ? "1" : "0") + "\nr_dynamic " + (dynamicLights ? "1" : "0") +
           "\nr_fullbright " + (fullbright ? "1" : "0") + "\nr_particles " + std::to_string(particles) + "\nr_bloom " + (bloom ? "1" : "0") + "\nr_fsr " + std::to_string(fsr) + "\nr_lowlatency " + std::to_string(lowLatency) + "\nr_msaa " + std::to_string(msaa) + "\nr_anisotropy " + std::to_string(anisotropy) + "\nr_wateralpha " + pct(waterAlpha) + [&] {
        std::string t;
        for (size_t i = 0; i < mapColors.size(); i++) t += std::string("\n") + kColorKeys[i] + " " + rgbText(mapColors[i]);
        return t;
    }() + "\nv_contentblend " + pct(contentBlend) + "\nr_colorlights " + (colorLights ? "1" : "0") + "\nr_sky3d " + (sky3d ? "1" : "0") + "\nr_newart_world " + std::to_string(newWorld) + "\nr_newart_weapons " + std::to_string(newWeapons) +
           "\nr_newart_items " + std::to_string(newItems) + "\nr_newart_players " + std::to_string(newPlayers) + "\nscr_consize " + pct(conSize) + "\nscr_conalpha " + pct(conAlpha) + "\nr_drawviewmodel " + bobText(drawViewModel) + "\ninvertmouse " + (invertMouse ? "1" : "0") +
           "\ncl_maxfps " + std::to_string(maxFps) + "\ncrosshair " + std::to_string(crosshair) + "\ncrosshaircolor " + crossColorText(crossColor) + "\ncrosshairsize " + std::to_string(crossSize) + "\nlanguage " + language + "\ngamma " + [&] {
        char b[16];
        std::snprintf(b, sizeof b, "%g", gamma);
        return std::string(b);
    }() + "\nsensitivity " + [&] {
        char b[16];
        std::snprintf(b, sizeof b, "%g", sensitivity);
        return std::string(b);
    }() + "\n" + [&] {
        std::string b;
        for (const auto& [w, id] : weaponSkins) b += "weapon_skin " + w + " " + id + "\n";
        for (const auto& [n, art] : modelArt) b += "model_art " + n + (art == 0 ? " quake\n" : art == 1 ? " remastered\n" : art == 3 ? " nquake\n" : art == 5 ? " faithful\n" : " camquake\n");
        b += "ruleset " + ruleset + "\ngl_simpleitems " + (simpleItems ? "1" : "0") + "\ngl_simpleitems_size " + std::to_string(simpleSize) + "\nhud_style " + hudStyle + "\ngl_consolefont " + charset + "\n";
        for (const auto& [k, v] : module) b += k + " " + v + "\n";
        for (const auto& [k, v] : vars) b += "set " + k + " \"" + v + "\"\n";
        for (const auto& [k, v] : aliases) b += "alias " + k + " \"" + v + "\"\n";
        for (const MsgTrigger& t : triggers) b += "msg_trigger " + t.alias + " \"" + t.text + "\" -l " + std::to_string(t.level) + "\n";
        for (const auto& [k, v] : info) b += "setinfo " + k + " \"" + v + "\"\n";
        for (const auto& [k, line] : binds) b += "bind " + k + " " + line + "\n";
        for (const auto& [k, line] : castBinds) b += "bind_broadcast " + k + " " + line + "\n";
        for (const std::string& a : favourites) b += "fav_server " + a + "\n";
        return b;
    }();
}

bool Settings::cfgName(const std::string& name) {
    return !name.empty() && name.size() <= 64 && name != "qwnext" && name.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-") == std::string::npos;
}

bool Settings::isPart(const std::string& path) {
    std::ifstream f(utf8Path(path), std::ios::binary);
    std::string start(std::strlen(kPartMark), 0);
    return f.read(start.data(), static_cast<std::streamsize>(start.size())) && start == kPartMark;
}

Settings Settings::load(const std::string& path, const Settings& under) {
    std::ifstream f(utf8Path(path), std::ios::binary);
    const std::string text{std::istreambuf_iterator<char>(f), {}};
    return parse(text.compare(0, std::strlen(kPartMark), kPartMark) == 0 ? under.serialize() + text : text);
}

Settings Settings::load(const std::string& path) {
    std::ifstream f(utf8Path(path), std::ios::binary);
    if (!f) return {};
    std::ostringstream ss;
    ss << f.rdbuf();
    return parse(ss.str());
}

bool Settings::save(const std::string& path) const {
    // a random suffix per save: two clients on one basedir never share the temp file
    char suffix[24];
    std::snprintf(suffix, sizeof suffix, ".%016llx.tmp", static_cast<unsigned long long>(std::random_device{}()) << 32 ^ std::random_device{}());
    const std::filesystem::path p = utf8Path(path), tmp = utf8Path(path + suffix);
    std::error_code ec;
    {
        std::ofstream f(tmp, std::ios::binary | std::ios::trunc);
        f << serialize();
        f.close();
        if (!f) {
            std::filesystem::remove(tmp, ec);
            return false;
        }
    }
    std::filesystem::rename(tmp, p, ec);
    if (!ec) return true;
    std::error_code cleanup;  // the rename failure stands, whatever the cleanup does
    std::filesystem::remove(tmp, cleanup);
    return false;
}

}  // namespace qw

bool qw::Settings::parsePower(const std::string& text, int most, int& out) {
    for (int v = 0; v <= most; v = v ? v * 2 : 1)
        if (text == std::to_string(v)) { out = v; return true; }
    return false;
}

int* qw::Settings::mapColor(const std::string& key) {
    for (size_t i = 0; i < mapColors.size(); i++)
        if (key == kColorKeys[i]) return &mapColors[i];
    return nullptr;
}

bool qw::Settings::parseRgb(const std::string& text, int& out) {
    std::istringstream in(text);
    std::string word, extra;
    if (!(in >> word)) return false;
    if (word == "off") {
        if (in >> extra) return false;
        out = -1;
        return true;
    }
    int c = 0;
    for (int i = 0; i < 3; i++) {
        if (i && !(in >> word)) return false;
        if (word.size() > 3 || word.find_first_not_of("0123456789") != std::string::npos || std::stoi(word) > 255) return false;
        c = c << 8 | std::stoi(word);
    }
    if (in >> extra) return false;
    out = c;
    return true;
}

int qw::Settings::crossColorOf(const std::string& v) {
    if (v.size() == 1 && v[0] >= '0' && v[0] <= '5') return v[0] - '0';
    int c = -1;
    return parseRgb(v, c) && c >= 0 ? kOwnColor | c : -1;
}

std::string qw::Settings::crossColorText(int c) { return c >= kOwnColor ? rgbText(c & 0xffffff) : std::to_string(c); }

std::string qw::Settings::rgbText(int c) {
    return c < 0 ? "off" : std::to_string(c >> 16 & 255) + " " + std::to_string(c >> 8 & 255) + " " + std::to_string(c & 255);
}

bool qw::Settings::parseWaterAlpha(const std::string& text, int& out) {
    char* e = nullptr;
    const float v = std::strtof(text.c_str(), &e);
    if (e == text.c_str() || *e || !(v >= 0.1f && v <= 1)) return false;
    out = static_cast<int>(v * 100 + 0.5f);
    return true;
}

bool qw::Settings::parseTheme(const std::string& text, std::string& out) {
    std::string t = text;
    while (!t.empty() && (t.back() == ' ' || t.back() == '\r' || t.back() == '\t')) t.pop_back();
    while (!t.empty() && (t.front() == ' ' || t.front() == '\t')) t.erase(0, 1);
    if (t.empty() || t.size() > 24) return false;
    for (char c : t)
        if (c < 'a' || c > 'z') return false;  // a folder name: no paths, no dots
    out = t;
    return true;
}

const std::vector<qw::Settings::CastAction>& qw::Settings::castActions() {
    static const std::vector<CastAction> k = {
        {"Player 1", "viewer_cam 1", "1"}, {"Player 2", "viewer_cam 2", "2"}, {"Player 3", "viewer_cam 3", "3"}, {"Player 4", "viewer_cam 4", "4"},
        {"Player 5", "viewer_cam 5", "5"}, {"Player 6", "viewer_cam 6", "6"}, {"Player 7", "viewer_cam 7", "7"}, {"Player 8", "viewer_cam 8", "8"},
        {"Next player", "track next", "e"}, {"Previous player", "track prev", "q"}, {"Who killed this player", "trackkiller", "k"},
        {"Automatic camera", "autotrack", "a"}, {"Automatic, with split", "viewer_auto", "s"}, {"Free camera", "track off", "f"},
        {"One view", "viewer_split off", "z"}, {"Two views", "viewer_split 2", "x"}, {"Four, both teams", "viewer_split mix", "c"}, {"Team 1", "viewer_split a", "v"}, {"Team 2", "viewer_split b", "b"},
        {"Broadcast HUD", "viewer_broadcast", "h"}, {"Small map", "viewer_hud map", "m"}, {"Through walls", "toggle gl_spec_xray", "w"}, {"Scoreboard (hold)", "+showscores", "tab"},
        {"Pause", "viewer_pause", "p"}, {"Previous kill", "demo_jump_kill back", "j"}, {"Next kill", "demo_jump_kill", "l"}, {"Screenshot", "screenshot", "f12"}};
    return k;
}

std::string qw::Settings::castLine(const std::string& key) const {
    if (const auto b = castBinds.find(key); b != castBinds.end()) return b->second;
    for (const CastAction& a : castActions())
        if (key == a.key) return castKeys(a.cmd) == key ? a.cmd : "";  // moved to another key: its first one is free
    if (const auto b = binds.find(key); b != binds.end())  // what serves both worlds
        for (const char* both : {"screenshot", "toggleconsole", "togglemenu", "+showscores"}) if (b->second == both) return both;
    return "";
}

std::string qw::Settings::castKeys(const std::string& cmd) const {
    std::string keys;
    for (const auto& [k, line] : castBinds) if (line == cmd) keys += (keys.empty() ? "" : ", ") + k;
    if (keys.empty())
        for (const CastAction& a : castActions()) if (cmd == a.cmd && !castBinds.contains(a.key)) keys = a.key;
    return keys;
}

void qw::Settings::bindCast(const std::string& cmd, const std::string& key) {
    std::erase_if(castBinds, [&](const auto& b) { return b.second == cmd; });
    if (!key.empty()) { castBinds[key] = cmd; return; }
    for (const CastAction& a : castActions()) if (cmd == a.cmd && !castBinds.contains(a.key)) castBinds[a.key] = "";
}

const std::map<std::string, std::string>& qw::Settings::defaultBinds() {
    static const std::map<std::string, std::string> k = {
        {"w", "+forward"}, {"s", "+back"}, {"a", "+moveleft"}, {"d", "+moveright"}, {"space", "+jump"}, {"mouse1", "+attack"},
        {"1", "impulse 1"}, {"2", "impulse 2"}, {"3", "impulse 3"}, {"4", "impulse 4"}, {"5", "impulse 5"}, {"6", "impulse 6"},
        {"7", "impulse 7"}, {"8", "impulse 8"}, {"mwheelup", "impulse 10"}, {"mwheeldown", "impulse 12"},
        {"t", "messagemode"}, {"y", "messagemode2"}, {"tab", "+showscores"}};
    return k;
}
