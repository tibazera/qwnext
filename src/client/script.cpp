#include "client/script.h"

#include "client/ezhud.h"
#include "proto/qwchar.h"

#include <map>
#include <cstring>
#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <functional>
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
    return !s.empty() && end == s.c_str() + s.size() && std::isfinite(v);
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
        // __polynomial (libstdc++): "(a+)+$" takes the plain matcher twice as long with each letter. It has no \1.
        try { yes = std::regex_search(a, std::regex(b, std::regex::ECMAScript | std::regex_constants::__polynomial)) == (op == "=~"); } catch (const std::regex_error&) { return std::nullopt; }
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

bool validPlace(const std::string& element, const std::string& target, const Lookup& value) {
    if (element.size() > 48 || target.size() > 48) return false;
    const auto name = lowerName(element);
    if (!hudDefaults().contains("hud_" + name + "_place")) return false;
    static const std::vector<std::string> areas = {"screen", "top", "view", "sbar", "sfree", "ibar", "ifree", "hbar", "hfree"};
    std::string on = lowerName(target);
    // A parent must not depend on the element being moved.
    for (int depth = 0; depth < 64; ++depth) {
        if (std::find(areas.begin(), areas.end(), on) != areas.end()) return true;
        if (on.starts_with('@')) on.erase(0, 1);
        const auto key = "hud_" + on + "_place";
        if (on == name || !hudDefaults().contains(key)) return false;
        on = value(key).value_or(hudDefaults().at(key));
    }
    return false;
}

bool validRate(const std::string& s) {
    return s.size() >= 3 && s.size() <= 6 && s.find_first_not_of("0123456789") == std::string::npos &&
           std::atoi(s.c_str()) >= 500 && std::atoi(s.c_str()) <= 300000;
}

std::optional<double> demoMultiplier(const std::string& percent) {
    double v;
    if (percent.size() > 32 || !number(percent, v) || v < 10 || v > 1600) return std::nullopt;
    return v / 100;
}

std::optional<std::vector<std::string>> matchingNames(const std::string& pattern, const std::map<std::string, std::string>& vars) {
    // Keep the regex stack small and rule out nested or competing repetitions.
    if (pattern.empty() || pattern.size() > 128 || pattern.find_first_of("(){}") != std::string::npos) return std::nullopt;
    bool repeat = false;
    for (size_t i = 0; i < pattern.size(); ++i) {
        const char c = pattern[i];
        if (c == '\\') {
            if (++i == pattern.size() || std::isdigit(static_cast<unsigned char>(pattern[i]))) return std::nullopt;
        } else if (c == '*' || c == '+' || c == '?') {
            if (repeat) return std::nullopt;
            repeat = true;
        }
    }
    std::vector<std::string> names;
    try {
        const std::regex re(pattern);
        for (const auto& [n, _] : vars)
            if (n.size() <= 128 && std::regex_search(n, re)) names.push_back(n);
    } catch (const std::regex_error&) { return std::nullopt; }
    return names;
}

bool recordName(const std::string& name) {
    if (name.empty() || name.size() > 128 || name.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_- ") != std::string::npos ||
        name.front() == ' ' || name.back() == ' ') return false;
    const auto n = lowerName(name);
    return n != "con" && n != "prn" && n != "aux" && n != "nul" &&
           !(n.size() == 4 && (n.starts_with("com") || n.starts_with("lpt")) && n[3] >= '0' && n[3] <= '9');
}

std::string easyRecordName(const std::string& date, const std::string& map, const std::vector<std::string>& players) {
    auto part = [](const std::string& s) {
        std::string out;
        for (char c : s.substr(0, 24))
            out += (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' ? c : '_';
        return out.empty() ? std::string("unknown") : out;
    };
    std::string name = part(date) + "_" + part(map);
    for (const auto& p : players) {
        if (name.size() + 25 > 128) break;
        name += "_" + part(p);
    }
    return name;
}

std::optional<std::string> calculate(const std::vector<std::string>& w, const Lookup& value) {
    double a = 0, b = 0;
    for (const auto& word : w) if (word.size() > 1024) return std::nullopt;
    if (w.size() == 2 && lowerName(w[0]) == "strlen") return std::to_string(w[1].size());
    if (w.size() == 2 && lowerName(w[0]) == "int" && number(w[1], a) && std::fabs(a) <= 1e15) return numberText(std::trunc(a));
    if ((w.size() == 3 || w.size() == 4) && lowerName(w[0]) == "substr") {
        const auto s = value ? value(lowerName(w[1])).value_or(w[1]) : w[1];
        b = 1;
        if (!number(w[2], a) || (w.size() == 4 && !number(w[3], b)) || a < 0 || a > s.size() || b < 0 || b > 1024 ||
            a != std::trunc(a) || b != std::trunc(b)) return std::nullopt;
        return s.substr(static_cast<size_t>(a), static_cast<size_t>(b));
    }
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

std::optional<std::string> evaluate(const std::string& text, const Lookup& value) {
    struct Wrong {};
    size_t i = 0;
    int depth = 0;
    const auto space = [&] { while (i < text.size() && std::isspace(static_cast<unsigned char>(text[i]))) ++i; };
    const auto named = [&](size_t k) { return k < text.size() && (std::isalnum(static_cast<unsigned char>(text[k])) || text[k] == '_' || text[k] == '.'); };
    const auto took = [&](std::string_view op) {
        space();
        if (text.compare(i, op.size(), op) != 0 || (std::isalpha(static_cast<unsigned char>(op[0])) && named(i + op.size()))) return false;
        i += op.size();
        return true;
    };
    std::function<double(int)> level = [&](int n) -> double {  // 0 or, 1 and, 2 comparisons, 3 + -, 4 * / %, 5 one value
        struct Deep { int& d; explicit Deep(int& x) : d(x) { if (++d > 400) throw Wrong{}; } ~Deep() { --d; } } deep(depth);
        if (n == 5) {
            if (took("-")) return -level(5);
            if (took("!")) return level(5) == 0;
            if (took("(")) {
                const double v = level(0);
                if (!took(")")) throw Wrong{};
                return v;
            }
            space();
            const size_t from = i;
            while (named(i)) ++i;
            const std::string word = text.substr(from, i - from);
            double v = 0;
            if (number(word, v)) return v;
            const auto held = value && !word.empty() ? value(lowerName(word)) : std::nullopt;
            if (!held || !number(*held, v)) throw Wrong{};
            return v;
        }
        double a = level(n + 1);
        for (;;) {
            if (n == 0) { if (!took("||") && !took("or")) return a; const double b = level(1); a = a != 0 || b != 0; }
            else if (n == 1) { if (!took("&&") && !took("and")) return a; const double b = level(2); a = a != 0 && b != 0; }
            else if (n == 2) {
                if (took("<=")) a = a <= level(3);
                else if (took(">=")) a = a >= level(3);
                else if (took("==")) a = a == level(3);
                else if (took("!=")) a = a != level(3);
                else if (took("<")) a = a < level(3);
                else if (took(">")) a = a > level(3);
                else return a;
            } else if (n == 3) {
                if (took("+")) a += level(4);
                else if (took("-")) a -= level(4);
                else return a;
            } else {
                const bool times = took("*"), over = !times && took("/");
                if (!times && !over && !took("%")) return a;
                const double b = level(5);
                if (!times && b == 0) throw Wrong{};
                a = times ? a * b : over ? a / b : std::fmod(a, b);
            }
        }
    };
    if (text.size() > 1024) return std::nullopt;
    try {
        const double v = level(0);
        space();
        if (i != text.size() || !std::isfinite(v) || std::fabs(v) > 1e15) return std::nullopt;
        return numberText(v);
    } catch (const Wrong&) { return std::nullopt; }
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

std::string funKey(char key) {
    static const std::map<char, const char*> kKeys = {{'g', "$G"}, {'r', "$R"}, {'y', "$Y"}, {'b', "$B"}, {'w', "$W"}, {'a', "$a"}, {'B', "$b"}, {'C', "$c"}};
    if (key >= '0' && key <= '9') return std::string("$") + key;
    if (const auto it = kKeys.find(key); it != kKeys.end()) return it->second;
    return key && std::string("[]()=<>-,.").find(key) != std::string::npos ? std::string("$") + key : "";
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

std::optional<std::string> spliced(std::string text, const std::string& piece, int options, bool in) {
    const size_t at = text.find(piece);
    if (in) return options & 2 && at != std::string::npos ? std::nullopt : std::optional(options & 1 ? text + piece : piece + text);
    if (at == std::string::npos) return std::nullopt;
    if (!(options & 1)) text.erase(at, piece.size());
    return text;
}

std::string translatedParts(const std::string& s, const std::function<std::string(const std::string&)>& t) {
    if (const std::string whole = t(s); whole != s) return whole;
    std::string out;
    for (size_t at = 0; at < s.size();) {
        size_t end = std::min(s.find(": ", at), s.find(". ", at));
        if (end == std::string::npos) end = s.size();
        const std::string part = s.substr(at, end - at);
        std::string said = t(part);
        for (size_t cut = part.rfind(' '); said == part && cut != std::string::npos && cut; cut = part.rfind(' ', cut - 1)) {
            const std::string words = part.substr(0, cut);
            if (std::count(words.begin(), words.end(), ' ') < 2) break;  // one or two words may be the label of something else
            if (const std::string known = t(words); known != words) said = known + part.substr(cut);
        }
        out += said + s.substr(end, 2);
        at = end + 2;
    }
    return out;
}

std::string plainText(const std::string& s) {
    std::string out;
    for (const TextRun& r : colorRuns(s, "")) out += r.text;
    std::erase_if(out, [](char c) { return c == '{' || c == '}'; });
    return out;
}

std::string linkCommand(const std::string& url) {
    if (url.size() > 200 || lowerName(url.substr(0, 5)) != "qw://") return {};
    const size_t slash = url.find('/', 5);
    const std::string to = url.substr(5, slash == std::string::npos ? slash : slash - 5);
    std::string what = slash == std::string::npos ? "" : url.substr(slash + 1), word;
    const auto plain = [](const std::string& s, const char* also) {
        return std::all_of(s.begin(), s.end(), [&](unsigned char c) { return c < 128 && (std::isalnum(c) || std::strchr(also, c)) && c; });
    };
    if (const size_t end = what.find('/'); end != std::string::npos) word = what.substr(end + 1), what.resize(end);
    if (!word.empty() && word.back() == '/') word.pop_back();
    what = lowerName(what.substr(0, what.find('?')));
    if (to.empty() || to[0] == '-' || !plain(to, ".:-_@") || !plain(word, ".-_")) return {};
    if (what == "qtv" || what == "qtvplay") return "qtvplay " + to + (word.empty() ? "" : " " + word);
    if (to.find('@') != std::string::npos) return what.empty() ? "qtvplay " + to : "";
    if (what.empty() || what == "join" || what == "connect" || what == "challenge") return "join " + to;
    return what == "observe" || what == "spectate" ? "observe " + to : "";
}

std::string aliasArguments(const std::string& body, const std::vector<std::string>& w) {
    std::string out;
    for (size_t i = 0; i < body.size(); ++i) {
        const char n = body[i] == '%' && i + 1 < body.size() ? body[i + 1] : '\0';
        if (n >= '1' && n <= '9') { if (static_cast<size_t>(n - '0') < w.size()) out += w[static_cast<size_t>(n - '0')]; }
        else if (n == '*' || n == '0') for (size_t k = 1; k < w.size(); ++k) out += (k > 1 ? " " : "") + w[k];
        else { out += body[i]; continue; }
        ++i;
        // alias a "a %0 %0" doubles itself on every turn: gigabytes before the limit of commands sees it
        if (out.size() > 8192) return "echo alias: the line got too long. Does an alias call itself?";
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

bool graphicsName(const std::string& name) {
    for (const char* p : {"gl_", "vid_", "r_", "scr_", "hud_", "con_", "sys_", "cl_", "fs_", "sb_", "qtv_", "demo_", "match_", "in_", "v_", "m_", "s_", "tp_"})
        if (name.rfind(p, 0) == 0) return true;
    return false;
}

const std::map<std::string, std::string>& scriptDefaults() {
    static const std::map<std::string, std::string> d = [] {
    std::map<std::string, std::string> all = {
        {"cl_chatmode", "2"},
        {"demo_dir", ""}, {"log_dir", ""}, {"sshot_dir", ""}, {"match_auto_record", "0"}, {"match_auto_minlength", "30"}, {"match_auto_sshot", "0"}, {"match_auto_logconsole", "0"}, {"match_auto_spectating", "0"},
        {"match_format_solo", "solo/%n - [%M]"}, {"match_format_coop", "coop/%n - [%C_player_coop] - [%M]"}, {"match_format_duel", "duel/%n - %p%v%e - [dmm%D] - [%M]"}, {"match_format_ffa", "ffa/%n - [%C_player_ffa] - [%M]"},
        {"match_format_2on2", "2on2/%n - [%k%v%l] - [%M]"}, {"match_format_3on3", "tdm/%n - [%Oon%E_%t%v%e] - [%M]"}, {"match_format_4on4", "tdm/%n - [%Oon%E_%t%v%e] - [%M]"}, {"match_format_tdm", "tdm/%n - [%Oon%E_%t%v%e] - [%M]"},
        {"match_format_multiteam", "tdm/%n - [%a_%b] - [%M]"}, {"match_format_arena", "arena/%n - %p%v%e - [%F_frags] - [%M]"}, {"match_name_and", "_&_"}, {"match_name_versus", "_vs_"}, {"match_name_on", "on"}, {"match_name_nick", ""}, {"match_name_spec", "(SPEC)"},
        {"scr_coloredtext", "1"}, {"msg_filter", "0"}, {"ignore_qizmo_spec", "0"}, {"log_readable", "1"}, {"scr_conspeed", "9999"}, {"con_textsize", "100"}, {"scr_textsize", "100"}, {"menu_textsize", "100"}, {"s_khz", "44"}, {"s_desiredsamples", "0"}, {"mvd_autotrack_lockteam", "0"}, {"cl_mvinset", "0"}, {"cl_mvinset_corner", "bottomright"}, {"cl_mvinset_size", "0.25"}, {"cl_mvdisplayhud", "1"}, {"cl_mvinsethud", "1"}, {"cl_mvinsetcrosshair", "0"}, {"menu_serverview", "cards"}, {"menu_serverfilter", "all"}, {"menu_serversort", "players-"}, {"ignore_mode", "0"}, {"ignore_spec", "0"}, {"ignore_qtv", "0"}, {"cl_warnexec", "1"}, {"ignore_opponents", "0"}, {"ignore_flood", "0"}, {"ignore_flood_duration", "4"}, {"tp_msgtriggers", "1"}, {"allow_f_system", "1"}, {"r_blood", "1"}, {"cl_rollangle", "0"}, {"cl_rollspeed", "200"}, {"cl_rollalpha", "20"}, {"v_kicktime", "0"}, {"v_kickroll", "0"}, {"v_kickpitch", "0"}, {"v_gunkick", "0"}, {"v_viewheight", "0"}, {"cl_restrictions", "0"}, {"cl_novweps", "0"}, {"r_drawvweps", "1"}, {"m_filter", "0"}, {"m_accel", "0"}, {"m_accel_offset", "0"}, {"m_accel_power", "2"}, {"m_accel_senscap", "0"}, {"m_accel_type", "0"}, {"m_accel_legacy", "0"},
        {"m_accel_classic_offset", "0"}, {"m_accel_classic_accel", "0"}, {"m_accel_classic_exponent", "2.0"}, {"m_accel_classic_cap", "0"}, {"m_accel_linear_offset", "0"}, {"m_accel_linear_accel", "0"}, {"m_accel_linear_cap", "0"},
        {"m_accel_natural_offset", "0"}, {"m_accel_natural_accel", "0"}, {"m_accel_natural_limit", "2.0"}, {"m_accel_jump_input", "0"}, {"m_accel_jump_output", "2.0"}, {"m_accel_jump_smooth", "0.5"},
        {"m_accel_sync_speed", "6.0"}, {"m_accel_sync_motivity", "1.5"}, {"m_accel_sync_smooth", "0.5"}, {"m_accel_sync_gamma", "1.0"}, {"m_accel_sync_min", "0.1"}, {"m_accel_sync_max", "5.0"},
        {"m_hz", "0"}, {"m_accel_power_scale", "1.0"}, {"m_accel_power_exponent", "0.05"}, {"m_accel_power_offset", "0"}, {"m_accel_power_cap", "0"}, {"m_accel_custom_points", ""}, {"m_accel_smooth", "0"}, {"m_accel_smooth_halflife", "0"},
        {"m_accel_cap_type", "0"}, {"m_accel_distance_mode", "0"},
        {"gl_simpleitems_ours", "1"}, {"cl_deadbodyfilter", "0"}, {"cl_gibfilter", "0"}, {"cl_backpackfilter", "0"}, {"cl_hidenails", "0"}, {"cl_hiderockets", "0"}, {"gl_custom_lg_color", ""}, {"gl_custom_lg_fullbright", "1"}, {"gl_custom_rocket_color", ""}, {"gl_custom_rocket_fullbright", "1"}, {"gl_custom_grenade_color", ""}, {"gl_custom_grenade_fullbright", "1"}, {"gl_custom_spike_color", ""}, {"gl_custom_spike_fullbright", "1"}, {"cl_muzzleflash", "1"}, {"cl_staticsounds", "1"}, {"s_ambientlevel", "0"}, {"s_ambientfade", "100"},
        {"r_drawflat", "0"}, {"r_drawflat_mode", "0"}, {"cl_safestrafe", "0"}, {"r_floorcolor", ""}, {"r_wallcolor", ""}, {"s_silent_racing", "0"}, {"s_chat_custom", "1"}, {"s_mm1_file", "misc/talk.wav"}, {"s_mm1_volume", "1"}, {"s_mm2_file", "misc/talk.wav"}, {"s_mm2_volume", "1"}, {"s_spec_file", "misc/talk.wav"}, {"s_spec_volume", "1"},
        {"s_otherchat_file", "misc/talk.wav"}, {"s_otherchat_volume", "1"}, {"con_timestamps", "0"},
        {"hud_ready", ""}, {"r_playermodel", "ranger"}, {"hud_team", "1"}, {"hud_broadcast", "1"}, {"viewer_keys", "1"}, {"viewer_map", "2"}, {"viewer_panel", "1"}, {"viewer_heat", "0"}, {"viewer_follow", "1"}, {"demo_getmaps", "1"}, {"demo_mvdz", "0"}, {"demo_capture_fps", "60"}, {"demo_capture_dir", "qwnext/capture"}, {"demo_capture_quality", "90"}, {"gl_spec_xray", "0"}, {"gl_spec_xray_distance", "1500"}, {"viewer_hud_off", ""}, {"cl_multiview", "0"}, {"cl_track_killer", "0"}, {"cl_bestroute", "0"}, {"cl_proxyaddr", ""}, {"r_netgraph", "0"}, {"r_netgraph_corner", "0"}, {"r_netgraph_scale", "1"}, {"scr_coloredfrags", "0"}, {"scr_coloredfrags_team", ""}, {"scr_coloredfrags_enemy", ""}, {"ignore_no_weapon", "0"}, {"ignore_not_enough_ammo", "0"}, {"cl_steadysend", "1"}, {"vid_usedesktopres", "1"}, {"vid_width", "0"}, {"vid_height", "0"}, {"vid_displayfrequency", "0"}, {"vid_tearfree", "0"}, {"cl_portpingprobe_enable", "0"}, {"gl_texturemode", "gl_linear_mipmap_linear"}, {"gl_miptexlevel", "0"}, {"gl_loadlitfiles", "1"}, {"gl_lumatextures", "1"}, {"gl_smoothmodels", "1"}, {"gl_playermip", "0"}, {"v_contrast", "1"}, {"r_shadows", "0"}, {"gl_caustics", "0"}, {"r_refraction", "0"}, {"vid_framebuffer_fxaa", "0"}, {"gl_powerupshells", "0"}, {"gl_powerupshells_weapon", "1"}, {"gl_modulate", "1"}, {"r_fx_fog", "0"}, {"r_fx_fog_model", "2"}, {"r_fx_fog_density", "0.125"}, {"r_fx_fog_start", "50"}, {"r_fx_fog_end", "800"}, {"r_fx_fog_sky", "0.3"}, {"r_fx_fog_color_air", "153 128 103"}, {"r_fx_fog_color_water", "32 64 128"}, {"r_fx_fog_color_slime", "128 255 0"}, {"r_fx_fog_color_lava", "255 64 0"}, {"sshot_format", "png"}, {"image_jpeg_quality_level", "90"}, {"vid_displaynumber", "-1"}, {"vid_win_borderless", "0"}, {"vid_win_save_pos", "1"}, {"vid_win_save_size", "1"}, {"vid_win_width", ""}, {"vid_win_height", ""}, {"vid_xpos", ""}, {"vid_ypos", ""}, {"vid_flashonactivity", "1"}, {"cl_confirmquit", "2"}, {"fx_explosions", "1"}, {"fx_trails", "1"}, {"fx_impacts", "1"}, {"fx_blood", "1"}, {"fx_teleports", "1"}, {"fx_lightning", "1"}, {"fx_marks", "1"}, {"gl_weather_rain", "0"}, {"gl_coronas", "0"}, {"fx_amount", "1"}, {"fx_size", "1"}, {"fx_time", "1"}, {"fx_explosion_color", ""}, {"fx_trail_color", ""}, {"fx_blood_color", ""}, {"cl_bobcycle", "0.6"}, {"cl_bobup", "0.5"},
        {"cfg_autosave", "0"}, {"cl_savehistory", "1"}, {"race_save", "1"}, {"vid_vulkan_device", "-1"}, {"m_side", "0.8"}, {"m_forward", "1"}, {"freelook", "1"}, {"con_funchars_mode", "0"}, {"cl_sayfilter_sendboth", "0"}, {"scr_cursor_sensitivity", "1"}, {"menu_ingame", "1"}, {"mvd_status", "0"}, {"cl_hudswap", "0"}, {"r_tracker_images", "1"}, {"r_farclip", "16384"}, {"gl_simpleitems_orientation", "2"}, {"gl_flashblend", "0"}, {"r_bloom_tonemap", "0"}, {"cfg_folder", "game"}, {"con_completion_format", "4"}, {"scr_conback", "1"}, {"cl_net_clientport", "0"}, {"race_speeds", "1"}, {"race_guide", "1"}, {"menu_logo", "1"}, {"menu_sounds", "0.5"}, {"menu_sparks", "1"}, {"menu_color", "0 112 240"}, {"menu_pointer", "1"}, {"menu_league", "1"}, {"league_alert", "1"}, {"league_modes", "1on1"}, {"league_quick", "0"}, {"league_mode", "1on1"}, {"league_region", "sa"}, {"scr_netwarning", "1"}, {"sys_disable_alt_enter", "0"}, {"r_dynamic_scale", "1"}, {"r_bloom_scale", "0.5"}, {"r_powerupglow_scale", "1"}, {"cl_muzzleflash_scale", "1"}, {"r_shadows_scale", "1"}, {"fx_alpha", "1"}, {"fx_explosions_alpha", "1"}, {"qtv_buffertime", "1"}, {"cl_update", "1"}, {"cl_floodprot", "0"}, {"scr_clock_place", "fps"}, {"cl_chatstatus", "1"}, {"menu_player", "3"}, {"r_shaftlook", "1"}, {"menu_player_weapon", "rl"}, {"menu_player_ours", "1"}, {"demo_autoplay", "0"}, {"cl_sayfilter_coloredtext", "0"}, {"cl_window_caption", "1"}, {"cfg_backup", "1"}, {"cl_fp_messages", "4"}, {"cl_fp_persecond", "4"}, {"r_drawflame", "1"}, {"r_skyname", ""}, {"r_powerupglow", "1"}, {"r_explosionlight", "1"}, {"r_rocketlight", "1"}, {"r_rockettrail", "1"}, {"r_grenadetrail", "1"}, {"r_telesplash", "1"}, {"r_explosiontype", "0"},
        {"scr_scoreboard_showfrags", "1"}, {"scr_scoreboard_teamsort", "1"}, {"scr_scoreboard_highlightself", "1"}, {"scr_scoreboard_fillcolored", "0"}, {"scr_scoreboard_fillalpha", "0.94"}, {"scr_scoreboard_afk", "1"}, {"scr_scoreboard_afk_style", "1"}, {"scr_scoreboard_forcecolors", "1"}, {"scr_scoreboard_drawtitle", "1"}, {"scr_scoreboard_centered", "1"}, {"scr_scoreboard_posx", "0"},
        {"scr_scoreboard_posy", "0"}, {"scr_scoreboard_scale", "1"}, {"scr_scoreboard_fadescreen", "0"}, {"scr_scoreboard_borderless", "0"}, {"scr_scoreboard_showclock", "0"}, {"scr_scoreboard_spectator_name", ""}, {"scr_scoreboard_showtracking_format", " (%n)"}, {"scr_scoreboard_showtracking_namewidth", "15"}, {"cl_maxfps_menu", "0"}, {"hud_match", "1"}, {"allow_scripts", "2"}, {"scr_scoreboard_showtracking", "0"}, {"scr_scoreboard_login_names", "1"}, {"scr_scoreboard_login_indicator", "&cffc*&r"}, {"scr_scoreboard_login_color", "255 255 192"},
        {"scr_autoid_weapons", "2"}, {"scr_autoid_namelength", "0"}, {"scr_autoid_barlength", "16"}, {"scr_autoid_weaponicon", "1"}, {"scr_autoid_scale", "1"}, {"scr_autoid_yoffset", "0"},
        {"scr_autoid_ingame", "0"}, {"scr_autoid_ingame_namelength", "6"}, {"scr_autoid_ingame_weapon", "1"}, {"scr_autoid_ingame_armor_health", "1"},
        {"scr_autoid_healthbar_bg_color", "180 115 115 100"}, {"scr_autoid_healthbar_normal_color", "80 0 0 255"}, {"scr_autoid_healthbar_mega_color", "255 0 0 255"},
        {"scr_autoid_healthbar_two_mega_color", "255 100 0 255"}, {"scr_autoid_healthbar_unnatural_color", "255 255 255 255"}, {"scr_autoid_armorbar_green_armor", "25 170 0 255"},
        {"scr_autoid_armorbar_yellow_armor", "255 220 0 255"}, {"scr_autoid_armorbar_red_armor", "255 0 0 255"}, {"gl_outline", "0"}, {"gl_max_size", "2048"}, {"r_texturecache", "1"}, {"r_teamskincolor", ""}, {"r_enemyskincolor", ""}, {"r_skincolormode", "0"}, {"r_skincolormodedead", "-1"}, {"gl_outline_scale_model", "1"}, {"gl_outline_scale_world", "1"}, {"gl_outline_color_model", "0 0 0"}, {"gl_outline_color_world", "0 0 0"}, {"gl_outline_color_team", ""}, {"gl_outline_color_enemy", ""}, {"teamforceskins", "0"}, {"enemyforceskins", "0"}, {"sys_inactivesleep", "1"},
        {"r_viewmodelsize", "1"}, {"r_viewmodellastfired", "0"}, {"r_viewpreselgun", "0"}, {"cl_model_bobbing", "1"}, {"cl_model_height", "0"}, {"gl_polyblend", "1"}, {"gl_cshiftpercent", "100"}, {"cl_timeout", "60"}, {"r_shaftalpha", "1"}, {"r_fullbrightskins", "1"}, {"teamquadskin", ""}, {"teampentskin", ""}, {"teambothskin", ""}, {"enemyquadskin", ""}, {"enemypentskin", ""}, {"enemybothskin", ""}, {"r_viewmodeloffset", ""}, {"crosshairimage", ""}, {"crosshairalpha", "1"}, {"crosshairscale", "0"}, {"crosshairscalemethod", "0"}, {"crosshairvec", "0"}, {"crosshairvec_up", "0.25"}, {"crosshairvec_down", "0.25"}, {"crosshairvec_left", "0.25"}, {"crosshairvec_right", "0.25"}, {"crosshairvec_gap", "0.5"}, {"crosshairvec_thickness", "0.125"}, {"crosshairvec_dot", "0"}, {"crosshairvec_ring", "0.75"}, {"crosshairvec_innerring", "0"}, {"crosshairvec_rotate", "0"}, {"crosshairvec_segments", "0"}, {"crosshairvec_segmentgap", "0.4"}, {"crosshairvec_segmentrotate", "0"}, {"crosshairvec_outline", "0.0625"}, {"crosshairvec_outline_color", "0 0 0 255"}, {"cl_crossx", "0"}, {"cl_crossy", "0"},
        {"rate", "25000"}, {"cl_safeswitch", "0"},
         {"cl_weaponpreselect", "0"}, {"cl_weaponforgetorder", "0"}, {"cl_weaponhide", "0"}, {"cl_weaponhide_axe", "0"}, {"nick", ""}, {"cl_smartjump", "1"}, {"cl_smartspawn", "0"}, {"sshot_autoname", "0"}, {"vid_minimize_on_focus_loss", ""}, {"cl_socd", "0"}, {"sys_disablewinkeys", "1"}, {"sys_highpriority", "0"}, {"cl_autoshownick", "0"}, {"r_shaftglow", "0.3"}, {"scr_scoreboard_showqtvusers", "1"}, {"cl_c2sdupe", "0"}, {"r_tracker", "1"}, {"r_tracker_frags", "2"}, {"r_tracker_messages", "20"}, {"r_tracker_streaks", "0"}, {"r_tracker_flags", "0"}, {"r_tracker_pickups", "0"}, {"scr_damage_floating", "0"}, {"scr_damage_hitbeep", "0"}, {"scr_damage_scale", "1"}, {"scr_damage_offset_spectator", "28"}, {"scr_damage_offset_ingame", "14"}, {"r_tracker_positive_enemy_suicide", "1"}, {"r_tracker_positive_enemy_vs_enemy", ""}, {"r_tracker_row_spacing", "0"}, {"r_tracker_images_scale", "1"}, {"r_tracker_inconsole", "0"}, {"r_tracker_string_inconsole_prefix", ""}, {"r_tracker_scale", "1"}, {"r_tracker_reverse", "0"}, {"r_tracker_name_width", "0"}, {"r_tracker_string_teammate", "teammate"}, {"r_tracker_string_suicides", ""}, {"r_tracker_string_died", ""}, {"r_tracker_own_frag_prefix", "You fragged "}, {"r_tracker_weapon_first", "0"}, {"r_tracker_color_quadfrag", ""}, {"r_tracker_color_quadfrag_colorfix", "0"}, {"r_tracker_color_good", ""}, {"r_tracker_color_bad", ""}, {"r_tracker_color_tkgood", ""}, {"r_tracker_color_tkbad", ""}, {"r_tracker_color_myfrag", ""}, {"r_tracker_color_fragonme", ""}, {"r_tracker_color_suicide", ""}, {"r_tracker_time", "4"}, {"r_tracker_align_right", "1"}, {"con_fragmessages", "1"}, {"cl_forwardspeed", "400"}, {"cl_backspeed", "400"}, {"cl_sidespeed", "400"}, {"cl_upspeed", "400"}, {"cl_yawspeed", "140"}, {"cl_pitchspeed", "150"},
        {"v_damagecshift", "0.2"}, {"v_quadcshift", "0.5"}, {"v_suitcshift", "0.5"}, {"v_ringcshift", "0.5"}, {"v_pentcshift", "0.5"}, {"cl_bonusflash", "0"}, {"cl_crypt_rcon", "1"}, {"fov_natural", "0"}, {"fov_natural_scale", "1"}, {"cl_delay_packet", "0"}, {"cl_delay_packet_target", "0"}, {"rcon_password", ""}, {"cl_fakename", ""}, {"cl_fakename_suffix", ": "},
        {"tp_loc_color", "1"}, {"tp_name_axe", "axe"}, {"tp_name_sg", "sg"}, {"tp_name_ssg", "ssg"}, {"tp_name_ng", "ng"}, {"tp_name_sng", "sng"}, {"tp_name_gl", "gl"},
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
        {"tp_poweruptextstyle", "0"}, {"tp_tooktimeout", "15"}, {"tp_tooksilent", "0"}, {"tp_pointsilent", "0"}, {"cl_onload", "menu"}, {"gl_outline_use_player_color", "0"}, {"tp_took", "default"}, {"tp_pickup", "default"}, {"tp_point", "default"}, {"tp_tookpriorities", "0"}, {"tp_pointpriorities", "0"}, {"tp_pointtimeout", "15"}};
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

std::optional<StatusSearch> StatusSearch::parse(const std::vector<std::string>& words, std::string& wrong) {
    static const std::map<std::string, int> held = {{"sg", 1}, {"ssg", 2}, {"ng", 4}, {"sng", 8}, {"gl", 16}, {"rl", 32}, {"lg", 64}, {"axe", 4096}, {"ga", 8192},
                                                    {"ya", 16384}, {"ra", 32768}, {"ring", 1 << 19}, {"pent", 1 << 20}, {"suit", 1 << 21}, {"quad", 1 << 22}};
    static const std::map<char, int> amounts = {{'h', 0}, {'a', 4}, {'s', 6}, {'n', 7}, {'r', 8}, {'c', 9}};
    StatusSearch out;
    bool either = false;
    for (size_t k = 1; k < words.size(); k++) {
        std::string t = lowerName(words[k]);
        wrong = words[k];
        if (t == "or") {
            if (out.all.empty() || either) return std::nullopt;
            either = true;
            continue;
        }
        Term term;
        if (t[0] == '!') term.negated = true, t.erase(0, 1);
        const bool hand = t[0] == '+';
        const auto item = held.find(hand ? t.substr(1) : t);
        if (item != held.end() && (!hand || item->second <= 64 || item->second == 4096)) term.stat = hand ? 10 : 15, term.how = hand ? '=' : '&', term.value = item->second;
        else {
            if (t.size() < 3 || !amounts.contains(t[0]) || !std::strchr("<>=", t[1]) || t.find_first_not_of("0123456789", t[2] == '-' ? 3 : 2) != std::string::npos) return std::nullopt;
            term.stat = amounts.at(t[0]), term.how = t[1], term.value = std::atoi(t.c_str() + 2);
        }
        if (either) out.all.back().push_back(term);
        else out.all.push_back({term});
        either = false;
    }
    if (either || out.all.empty()) return std::nullopt;
    return out;
}

bool StatusSearch::holds(const std::array<int, 32>& stats) const {
    return std::all_of(all.begin(), all.end(), [&](const std::vector<Term>& any) {
        return std::any_of(any.begin(), any.end(), [&](const Term& t) {
            const int v = stats[static_cast<size_t>(t.stat)];
            return (t.how == '&' ? (v & t.value) != 0 : t.how == '<' ? v < t.value : t.how == '>' ? v > t.value : v == t.value) != t.negated;
        });
    });
}

}  // namespace qw
