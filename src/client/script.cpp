#include "client/script.h"

#include "client/ezhud.h"
#include "proto/qwchar.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <regex>

namespace qw {

std::string lowerName(std::string s) {
    for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string expandNames(const std::string& line, const Lookup& value) {
    std::string out;
    bool quoted = false;
    for (size_t i = 0; i < line.size();) {
        if (line[i] == '"') quoted = !quoted;
        if (line[i] != '$' || quoted) { out += line[i++]; continue; }
        size_t e = ++i;
        while (e < line.size() && static_cast<unsigned char>(line[e]) > 32 && line[e] != '$') ++e;
        const std::string name = lowerName(line.substr(i, e - i));
        std::optional<std::string> v;
        size_t n = std::min<size_t>(name.size(), 64);
        for (; n > 0 && !v; --n) v = value(name.substr(0, n));
        out += v ? *v + line.substr(i + n + 1, e - i - n - 1) : "$" + line.substr(i, e - i);
        i = e;
        if (out.size() > 4096) return out.substr(0, 4096);
    }
    return out;
}

static bool number(const std::string& s, double& v) {
    char* end = nullptr;
    v = std::strtod(s.c_str(), &end);
    return !s.empty() && !*end && std::isfinite(v);
}

static std::optional<bool> compare(const std::string& a, const std::string& op, const std::string& b) {
    double x = 0, y = 0;
    const bool numbers = number(a, x) & number(b, y);
    if (!numbers) x = std::strtod(a.c_str(), nullptr), y = std::strtod(b.c_str(), nullptr);
    bool yes;
    if (op == "=" || op == "==") yes = numbers ? x == y : a == b;
    else if (op == "!=" || op == "<>") yes = numbers ? x != y : a != b;
    else if (op == ">") yes = x > y;
    else if (op == "<") yes = x < y;
    else if (op == ">=") yes = x >= y;
    else if (op == "<=") yes = x <= y;
    else if (op == "isin") yes = b.find(a) != std::string::npos;
    else if (op == "!isin") yes = b.find(a) == std::string::npos;
    else if (op == "=~" || op == "!~") {
        if (a.size() > 512 || b.size() > 128) return std::nullopt;  // std::regex recurses with the length
        try { yes = std::regex_search(a, std::regex(b)) == (op == "=~"); } catch (const std::regex_error&) { return std::nullopt; }
    } else return std::nullopt;
    return yes;
}

std::optional<std::string> ifCommand(const std::vector<std::string>& w) {
    if (w.size() < 3) return std::nullopt;
    size_t i = 4;
    std::optional<bool> result;
    if (w[1][0] == '(') {  // tokens up to the ')' that closes the first '('
        std::vector<std::string> t;
        int depth = 0;
        char quoted = 0;
        for (i = 1; i < w.size() && (i == 1 || depth > 0); ++i) {
            bool fresh = !quoted;
            if (quoted) t.back() += ' ';
            for (const char c : w[i]) {
                if (quoted) { if (c == quoted) quoted = 0, fresh = true; else t.back() += c; continue; }
                if (c == '\'') { quoted = c; t.emplace_back(); continue; }
                if (c == '(' || c == ')') { depth += c == '(' ? 1 : -1; fresh = true; continue; }
                if (fresh) t.emplace_back(), fresh = false;
                t.back() += c;
            }
        }
        // ponytail: "and" and "or" from left to right; brackets inside the condition do not group
        for (size_t k = 0; k + 2 < t.size() && depth == 0; k += 4) {
            const auto one = compare(t[k], t[k + 1], t[k + 2]);
            if (!one) return std::nullopt;
            const std::string join = k ? lowerName(t[k - 1]) : "";
            if (k && join != "and" && join != "&&" && join != "or" && join != "||") return std::nullopt;
            result = !k ? *one : join == "or" || join == "||" ? *result || *one : *result && *one;
        }
    } else if (w.size() >= 5) result = compare(w[1], w[2], w[3]);
    if (!result || i >= w.size()) return std::nullopt;
    const bool yes = *result;
    if (yes) { if (lowerName(w[i]) == "then") ++i; }
    else {
        while (i < w.size() && lowerName(w[i]) != "else") ++i;
        ++i;
    }
    std::string out;
    for (; i < w.size() && !(yes && lowerName(w[i]) == "else"); ++i) out += (out.empty() ? "" : " ") + w[i];
    return out;
}

std::string numberText(double v) {
    char b[64];
    std::snprintf(b, sizeof b, "%.6f", v);
    std::string s = b;
    s.erase(s.find_last_not_of('0') + 1);
    if (!s.empty() && s.back() == '.') s.pop_back();
    return s == "-0" ? "0" : s;
}

std::optional<std::string> calculate(const std::vector<std::string>& w) {
    double a = 0, b = 0;
    if (w.empty() || !number(w[0], a)) return std::nullopt;
    if (w.size() == 1) return numberText(a);
    if (w.size() != 3 || !number(w[2], b)) return std::nullopt;
    const std::string op = lowerName(w[1]);
    double r;
    if (op == "+") r = a + b;
    else if (op == "-") r = a - b;
    else if (op == "*") r = a * b;
    else if (op == "and") r = a != 0 && b != 0;
    else if (op == "or") r = a != 0 || b != 0;
    else if ((op == "/" || op == "div" || op == "%" || op == "mod") && b != 0) r = op == "/" ? a / b : op == "div" ? std::trunc(a / b) : std::fmod(a, b);
    else return std::nullopt;
    if (!std::isfinite(r) || std::fabs(r) > 1e15) return std::nullopt;
    return numberText(r);
}

std::string funChars(const std::string& s, bool chat) {
    static const std::map<char, int> kMarks = {{'\\', 0x0d}, {':', 0x0a}, {'[', 0x10}, {']', 0x11}, {'G', 0x86}, {'R', 0x87}, {'Y', 0x88}, {'B', 0x89}, {'W', 0x84},
                                               {'(', 0x80}, {'=', 0x81}, {')', 0x82}, {'a', 0x83}, {'<', 0x1d}, {'-', 0x1e}, {'>', 0x1f}, {',', 0x1c}, {'.', 0x9c},
                                               {'b', 0x8b}, {'c', 0x8d}, {'d', 0x8d}, {'$', '$'}, {'^', '^'}};
    std::string out;
    for (size_t i = 0; i < s.size(); ++i) {
        const auto at = [&](size_t k) { return k < s.size() ? static_cast<unsigned char>(s[k]) : 0; };
        if (s[i] == '$' && s[i + 1 < s.size() ? i + 1 : i] == 'x' && std::isxdigit(at(i + 2)) && std::isxdigit(at(i + 3))) {
            const int c = std::stoi(s.substr(i + 2, 2), nullptr, 16);
            out += static_cast<char>(c ? c : ' ');
            i += 3;
        } else if (s[i] == '$' && std::isdigit(at(i + 1))) out += static_cast<char>(s[++i] - '0' + 0x12);
        else if (const auto m = kMarks.find(static_cast<char>(at(i + 1))); s[i] == '$' && m != kMarks.end()) out += static_cast<char>(m->second), ++i;
        else if (!chat && s[i] == '^' && at(i + 1) > ' ') out += static_cast<char>(s[++i] | 0x80);
        else out += s[i];
    }
    return out;
}

std::vector<TextRun> colorRuns(const std::string& s, const std::string& normal) {
    std::vector<TextRun> out{{normal, ""}};
    const auto colour = [&](const std::string& css) {
        if (out.back().text.empty()) out.back().css = css;
        else if (out.back().css != css) out.push_back({css, ""});
    };
    for (size_t i = 0; i < s.size(); ++i) {
        const auto hex = [&](size_t k) { return k < s.size() && std::isxdigit(static_cast<unsigned char>(s[k])); };
        if (s[i] == '&' && i + 1 < s.size() && s[i + 1] == 'c' && hex(i + 2) && hex(i + 3) && hex(i + 4)) {
            colour({'#', s[i + 2], s[i + 2], s[i + 3], s[i + 3], s[i + 4], s[i + 4]});
            i += 4;
        } else if (s[i] == '&' && i + 1 < s.size() && s[i + 1] == 'r') colour(normal), ++i;
        else out.back().text += s[i];
    }
    if (out.size() > 1 && out.back().text.empty()) out.pop_back();
    return out;
}

std::string plainText(const std::string& s) {
    std::string out;
    for (const TextRun& r : colorRuns(s, "")) out += r.text;
    std::erase_if(out, [](char c) { return c == '{' || c == '}'; });
    return out;
}

std::string aliasArguments(const std::string& body, const std::vector<std::string>& w) {
    std::string out;
    for (size_t i = 0; i < body.size(); ++i) {
        const char n = body[i] == '%' && i + 1 < body.size() ? body[i + 1] : '\0';
        if (n >= '0' && n <= '9') { if (static_cast<size_t>(n - '0') < w.size()) out += w[static_cast<size_t>(n - '0')]; }
        else if (n == '*') for (size_t k = 1; k < w.size(); ++k) out += (k > 1 ? " " : "") + w[k];
        else { out += body[i]; continue; }
        ++i;
    }
    return out;
}

std::string printLine(int level, const std::string& s) {
    std::string raw = s;
    if (level == 3) {  // a carriage return: a nick in place of the name
        if (raw.find("#inlay#") != std::string::npos) return {};  // ezQuake's table of the team, sent as chat
        if (const size_t cr = raw.rfind('\r'); cr != std::string::npos && raw.find_first_not_of("\r\n", cr) != std::string::npos) raw.erase(0, cr + 1);
        std::erase_if(raw, [](char c) { return c == '{' || c == '}'; });
    }
    return qwReadable(raw);  // drops the line breaks too
}

std::array<float, 4> screenTint(int items, double damage, bool armour, double bonus, const std::function<double(const char*)>& strength) {
    std::array<float, 4> out{};  // V_CalcBlend: each colour over the ones before
    const auto add = [&](float r, float g, float b, double percent) {
        const float a2 = static_cast<float>(std::clamp(percent, 0.0, 255.0) / 255);
        if (a2 <= 0) return;
        const float a = out[3] + a2 * (1 - out[3]), t = a2 / a;
        const float c[3] = {r, g, b};
        for (size_t k = 0; k < 3; ++k) out[k] = out[k] * (1 - t) + c[k] / 255 * t;
        out[3] = a;
    };
    const auto power = [&](const char* cvar) { return std::clamp(strength(cvar), 0.0, 1.0); };
    add(255, armour ? 60.0f : 0.0f, armour ? 60.0f : 0.0f, damage);
    add(215, 186, 69, bonus);
    if (items & 4194304) add(0, 0, 255, 30 * power("v_quadcshift"));
    else if (items & 2097152) add(0, 255, 0, 20 * power("v_suitcshift"));
    else if (items & 524288) add(100, 100, 100, 100 * power("v_ringcshift"));
    else if (items & 1048576) add(255, 255, 0, 30 * power("v_pentcshift"));
    return out;
}

const std::map<std::string, std::string>& scriptDefaults() {
    static const std::map<std::string, std::string> d = [] {
    std::map<std::string, std::string> all = {
        {"scr_coloredText", "1"}, {"ignore_mode", "0"}, {"ignore_spec", "0"}, {"ignore_opponents", "0"}, {"ignore_flood", "0"}, {"ignore_flood_duration", "4"}, {"tp_msgtriggers", "1"}, {"cl_restrictions", "0"}, {"cl_novweps", "0"}, {"r_drawvweps", "1"}, {"m_filter", "0"}, {"m_accel", "0"}, {"m_accel_offset", "0"}, {"m_accel_power", "2"}, {"m_accel_senscap", "0"}, {"m_accel_type", "0"}, {"m_accel_legacy", "0"},
        {"m_accel_classic_offset", "0"}, {"m_accel_classic_accel", "0"}, {"m_accel_classic_exponent", "2.0"}, {"m_accel_classic_cap", "0"}, {"m_accel_linear_offset", "0"}, {"m_accel_linear_accel", "0"}, {"m_accel_linear_cap", "0"},
        {"m_accel_natural_offset", "0"}, {"m_accel_natural_accel", "0"}, {"m_accel_natural_limit", "2.0"}, {"m_accel_jump_input", "0"}, {"m_accel_jump_output", "2.0"}, {"m_accel_jump_smooth", "0.5"},
        {"m_accel_sync_speed", "6.0"}, {"m_accel_sync_motivity", "1.5"}, {"m_accel_sync_smooth", "0.5"}, {"m_accel_sync_gamma", "1.0"}, {"m_accel_sync_min", "0.1"}, {"m_accel_sync_max", "5.0"},
        {"m_accel_power_scale", "1.0"}, {"m_accel_power_exponent", "0.05"}, {"m_accel_power_offset", "0"}, {"m_accel_power_cap", "0"}, {"m_accel_custom_points", ""}, {"m_accel_smooth", "0"}, {"m_accel_smooth_halflife", "0"},
        {"m_accel_cap_type", "0"}, {"m_accel_distance_mode", "0"},
        {"gl_simpleitems_ours", "1"}, {"cl_deadbodyfilter", "0"}, {"cl_gibfilter", "0"}, {"cl_backpackfilter", "0"}, {"cl_muzzleflash", "1"}, {"cl_staticsounds", "1"},
        {"r_drawflame", "1"}, {"r_powerupglow", "1"}, {"r_explosionlight", "1"}, {"r_rocketlight", "1"}, {"r_rockettrail", "1"}, {"r_grenadetrail", "1"}, {"r_telesplash", "1"},
        {"r_viewmodelsize", "1"}, {"r_viewmodeloffset", ""}, {"crosshairimage", ""}, {"crosshairalpha", "1"}, {"cl_crossx", "0"}, {"cl_crossy", "0"},
         {"cl_weaponpreselect", "0"}, {"cl_weaponforgetorder", "0"}, {"cl_weaponhide", "0"}, {"cl_weaponhide_axe", "0"}, {"nick", ""}, {"cl_smartjump", "1"}, {"r_tracker", "1"}, {"r_tracker_frags", "2"}, {"r_tracker_messages", "20"}, {"r_tracker_time", "4"}, {"r_tracker_align_right", "1"}, {"con_fragmessages", "1"}, {"cl_forwardspeed", "400"}, {"cl_backspeed", "400"}, {"cl_sidespeed", "400"}, {"cl_upspeed", "400"}, {"cl_yawspeed", "140"}, {"cl_pitchspeed", "150"},
        {"v_damagecshift", "0.2"}, {"v_quadcshift", "0.5"}, {"v_suitcshift", "0.5"}, {"v_ringcshift", "0.5"}, {"v_pentcshift", "0.5"}, {"cl_bonusflash", "0"}, {"rcon_password", ""}, {"cl_fakename", ""}, {"cl_fakename_suffix", ": "},
        {"tp_name_axe", "axe"}, {"tp_name_sg", "sg"}, {"tp_name_ssg", "ssg"}, {"tp_name_ng", "ng"}, {"tp_name_sng", "sng"}, {"tp_name_gl", "gl"},
        {"tp_name_rl", "{&cf13rl&cfff}"}, {"tp_name_lg", "{&c2aalg&cfff}"}, {"tp_name_rlg", "{&cf13rl&cfff}{&c2aag&cfff}"},
        {"tp_name_armortype_ra", "{&cf00r&cfff}"}, {"tp_name_armortype_ya", "{&cff0y&cfff}"}, {"tp_name_armortype_ga", "{&c0b0g&cfff}"},
        {"tp_name_ra", "{&cf00ra&cfff}"}, {"tp_name_ya", "{&cff0ya&cfff}"}, {"tp_name_ga", "{&c0b0ga&cfff}"},
        {"tp_name_quad", "{&c05fquad&cfff}"}, {"tp_name_pent", "{&cf00pent&cfff}"}, {"tp_name_ring", "{&cff0ring&cfff}"}, {"tp_name_suit", "suit"},
        {"tp_name_shells", "shells"}, {"tp_name_nails", "nails"}, {"tp_name_rockets", "rox"}, {"tp_name_cells", "cells"}, {"tp_name_mh", "{&c0a0mega&cfff}"},
        {"tp_name_health", "health"}, {"tp_name_armor", "armor"}, {"tp_name_weapon", "weapon"}, {"tp_name_backpack", "{&cf2apack&cfff}"}, {"tp_name_flag", "flag"},
        {"tp_name_teammate", ""}, {"tp_name_enemy", "{&cf00enemy&cfff}"}, {"tp_name_eyes", "{&cff0eyes&cfff}"}, {"tp_name_quaded", "{&c05fquaded&cfff}"},
        {"tp_name_pented", "{&cf00pented&cfff}"}, {"tp_name_nothing", "nothing"}, {"tp_name_someplace", "someplace"}, {"tp_name_at", "at"}, {"tp_name_none", ""},
        {"tp_name_separator", "/"}, {"tp_weapon_order", "78654321"}, {"tp_name_status_green", "$G"}, {"tp_name_status_yellow", "$Y"}, {"tp_name_status_red", "$R"},
        {"tp_name_status_blue", "$B"}, {"tp_name_status_white", "$W"}, {"tp_need_ra", "120"}, {"tp_need_ya", "80"}, {"tp_need_ga", "60"}, {"tp_need_health", "50"},
        {"tp_need_weapon", "87"}, {"tp_need_rl", "1"}, {"tp_need_rockets", "5"}, {"tp_need_cells", "13"}, {"tp_need_nails", "0"}, {"tp_need_shells", "0"},
        {"tp_poweruptextstyle", "0"}, {"tp_tooktimeout", "15"}, {"tp_pointtimeout", "15"}};
    all.insert(hudDefaults().begin(), hudDefaults().end());
    return all;
    }();
    return d;
}

int bestWeapon(const WeaponOrder& order, const std::array<int, 32>& st, int otherwise) {
    static const struct { int item, ammo, needs; } kGuns[9] = {{}, {4096, -1, 0}, {1, 6, 1}, {2, 6, 2}, {4, 7, 1}, {8, 7, 2}, {16, 8, 1}, {32, 8, 1}, {64, 9, 1}};
    for (const int n : order)
        if (n >= 1 && n <= 8 && (st[15] & kGuns[n].item) && (kGuns[n].ammo < 0 || st[static_cast<size_t>(kGuns[n].ammo)] >= kGuns[n].needs)) return n;
    return otherwise;
}

int heldWeapon(const std::array<int, 32>& st) {
    static const int kItems[8] = {4096, 1, 2, 4, 8, 16, 32, 64};
    for (int k = 0; k < 8; ++k)
        if (st[10] == kItems[k]) return k + 1;
    return 0;
}

bool readWeapons(const std::vector<std::string>& w, const std::array<int, 32>& st, WeaponOrder& order) {
    if (w.size() < 2) return false;
    WeaponOrder next{};
    for (size_t i = 1; i < w.size() && i <= next.size(); ++i) {
        double v = 0;
        if (!number(w[i], v) || v < 0 || v > 255) return false;
        next[i - 1] = static_cast<int>(v);
    }
    if (next[0] == 10 || next[0] == 12) {  // the next or the previous one that can fire
        const int from = bestWeapon(order, st, order[0]), step = next[0] == 10 ? 1 : 7;
        for (int k = 0; k < 8; ++k) next[static_cast<size_t>(k)] = (from - 1 + step * (k + 1) + 64) % 8 + 1;
        next = {bestWeapon(next, st, 1)};
    }
    order = next;
    return true;
}

}  // namespace qw
