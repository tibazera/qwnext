// Builtins of the client VM that need nothing of the game. Behaviour follows ezQuake's src/csqc_builtins.c (GPLv2+).
#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>

#include "csqc/vm.h"

namespace qw::csqc {

namespace {

using Vec = std::array<float, 3>;
constexpr double kPi = 3.14159265358979323846;
constexpr int R = Vm::kReturn;
constexpr int arg(int n) { return Vm::kParm + 3 * n; }

int toInt(float x) { return x >= -2147483648.0f && x < 2147483648.0f ? static_cast<int>(x) : 0; }

std::string format(const char* f, double x) { char b[512]; std::snprintf(b, sizeof b, f, x); return b; }

std::string ftos(float x) {
    if (x == static_cast<float>(toInt(x))) return std::to_string(toInt(x));
    if (!std::isfinite(x)) return std::isnan(x) ? "nan" : x < 0 ? "-inf" : "inf";
    const int digits = 8 - static_cast<int>(std::ilogb(x) * 0.30102999957f);
    if (digits <= 0) return format("%.0f", x);
    char b[128];
    std::snprintf(b, sizeof b, "%.*f", std::min(digits, 60), x);
    std::string s = b;
    s.erase(s.find_last_not_of('0') + 1);
    if (!s.empty() && s.back() == '.') s.pop_back();
    return s;
}

Vec angles(const Vec& d) {  // pitch as models have it: up is positive
    if (d[0] == 0 && d[1] == 0) return {d[2] > 0 ? 90.0f : 270.0f, 0, 0};
    const double yaw = std::atan2(d[1], d[0]) * 180 / kPi, pitch = std::atan2(d[2], std::hypot(d[0], d[1])) * 180 / kPi;
    return {static_cast<float>(pitch < 0 ? pitch + 360 : pitch), static_cast<float>(yaw < 0 ? yaw + 360 : yaw), 0};
}

std::string joined(Vm& vm, int from) {
    std::string all;
    for (int n = from; n < vm.argc(); n++) all += vm.s(arg(n));
    return all;
}

std::string sprintfOf(Vm& vm) {
    const std::string in = vm.s(arg(0));
    const int argc = std::min(vm.argc(), 8);
    std::string out;
    int n = 1;
    for (size_t p = 0; p < in.size() && out.size() < 65536; p++) {
        if (in[p] != '%') { out += in[p]; continue; }
        if (++p >= in.size()) break;
        if (in[p] == '%') { out += '%'; continue; }
        std::string spec = "%";
        for (; p < in.size() && std::strchr("#0- +", in[p]); p++) if (spec.find(in[p], 1) == std::string::npos) spec += in[p];
        auto number = [&] {
            int x = 0;
            for (; p < in.size() && std::isdigit(static_cast<unsigned char>(in[p])); p++) x = std::min(x * 10 + in[p] - '0', 200);
            return x;
        };
        if (p < in.size() && in[p] >= '1' && in[p] <= '9') spec += std::to_string(number());
        if (p < in.size() && in[p] == '.') { p++; spec += "." + std::to_string(number()); }
        int asFloat = -1;  // h: the argument is a float; l: an integer
        for (; p < in.size() && std::strchr("hlLqjzt", in[p]); p++) if (in[p] == 'h') asFloat = 1; else if (in[p] == 'l' || in[p] == 'L') asFloat = 0;
        if (p >= in.size()) break;
        const char conv = in[p];
        if (asFloat < 0) asFloat = conv != 'i';
        const int at = arg(n);
        const bool have = n < argc;
        n++;
        auto real = [&](int k) { return !have ? 0.0 : asFloat ? static_cast<double>(vm.f(at + k)) : static_cast<double>(vm.i(at + k)); };
        char b[1024];
        if (conv == 's') {
            const std::string t = have ? vm.s(at) : "";
            if (spec == "%") out += t;
            else { std::snprintf(b, sizeof b, (spec + "s").c_str(), t.c_str()); out += b; }
        } else if (conv == 'v') {
            for (int k = 0; k < 3; k++) { std::snprintf(b, sizeof b, (spec + "g").c_str(), real(k)); out += (k ? " " : "") + std::string(b); }
        } else if (conv == 'f' || conv == 'g' || conv == 'e') {
            std::snprintf(b, sizeof b, (spec + conv).c_str(), real(0));
            out += b;
        } else if (conv == 'c') {
            out += static_cast<char>(static_cast<int64_t>(std::clamp(real(0), -1e9, 1e9)));
        } else if (std::strchr("diuxX", conv)) {
            const double x = real(0);
            const long long whole = std::isfinite(x) ? static_cast<long long>(std::clamp(x, -9e18, 9e18)) : 0;
            std::snprintf(b, sizeof b, (spec + "ll" + (conv == 'i' ? 'd' : conv)).c_str(), whole);
            out += b;
        } else break;
    }
    return out;
}

std::vector<std::string> tokenize(const std::string& s) {
    std::vector<std::string> out;
    const auto single = [](char c) { return std::strchr("{}()[]':,;", c) != nullptr && c; };
    for (size_t p = 0; p < s.size() && out.size() < 128;) {
        if (static_cast<unsigned char>(s[p]) <= ' ') { p++; continue; }
        if (s.compare(p, 2, "//") == 0) { p = std::min(s.find('\n', p), s.size()); continue; }
        std::string t;
        if (s[p] == '"' || s[p] == '\'') {
            const char q = s[p++];
            for (; p < s.size(); p++) {
                if (s[p] != q) t += s[p];
                else if (p + 1 < s.size() && s[p + 1] == q) t += s[p++];
                else { p++; break; }
            }
        } else if (single(s[p])) t = s[p++];
        else while (p < s.size() && static_cast<unsigned char>(s[p]) > ' ' && !single(s[p])) t += s[p++];
        out.push_back(std::move(t));
    }
    return out;
}

}  // namespace

void addPureBuiltins(Vm& vm) {
    auto num = [&](int n, float (*op)(float)) { vm.builtin(n, [op](Vm& m) { m.setF(R, op(m.f(arg(0)))); }); };
    num(36, [](float x) { return x > 0 ? std::floor(x + 0.5f) : std::ceil(x - 0.5f); });
    num(37, [](float x) { return std::floor(x); });
    num(38, [](float x) { return std::ceil(x); });
    num(43, [](float x) { return std::fabs(x); });
    num(60, [](float x) { return std::sin(x); });
    num(61, [](float x) { return std::cos(x); });
    num(62, [](float x) { return x > 0 ? std::sqrt(x) : 0; });
    num(471, [](float x) { return std::asin(x); });
    num(472, [](float x) { return std::acos(x); });
    num(473, [](float x) { return std::atan(x); });
    num(475, [](float x) { return std::tan(x); });
    num(102, [](float x) { return x - 360 * std::floor(x / 360); });
    vm.builtin(97, [](Vm& m) { m.setF(R, std::pow(m.f(arg(0)), m.f(arg(1)))); });
    vm.builtin(474, [](Vm& m) { m.setF(R, std::atan2(m.f(arg(0)), m.f(arg(1)))); });
    vm.builtin(94, [](Vm& m) { float x = m.f(arg(0)); for (int n = 1; n < m.argc(); n++) x = std::min(x, m.f(arg(n))); m.setF(R, x); });
    vm.builtin(95, [](Vm& m) { float x = m.f(arg(0)); for (int n = 1; n < m.argc(); n++) x = std::max(x, m.f(arg(n))); m.setF(R, x); });
    vm.builtin(96, [](Vm& m) { const float lo = m.f(arg(0)), x = m.f(arg(1)), hi = m.f(arg(2)); m.setF(R, x < lo ? lo : x > hi ? hi : x); });
    vm.builtin(7, [](Vm& m) {
        float x = (static_cast<float>(std::rand() & 0x7fff) + 0.5f) / 0x8000;
        if (m.argc() == 1) x *= m.f(arg(0));
        else if (m.argc() >= 2) x = m.f(arg(0)) + x * (m.f(arg(1)) - m.f(arg(0)));
        m.setF(R, x);
    });

    vm.builtin(1, [](Vm& m) {
        const Vec a = m.v(arg(0));
        const double p = a[0] * kPi / 180, y = a[1] * kPi / 180, r = a[2] * kPi / 180;
        const double sp = std::sin(p), cp = std::cos(p), sy = std::sin(y), cy = std::cos(y), sr = std::sin(r), cr = std::cos(r);
        auto put = [&](const char* name, double x, double yy, double z) { if (const int g = m.global(name); g >= 0) m.setV(g, {static_cast<float>(x), static_cast<float>(yy), static_cast<float>(z)}); };
        put("v_forward", cp * cy, cp * sy, -sp);
        put("v_right", -sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp);
        put("v_up", cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp);
    });
    vm.builtin(9, [](Vm& m) { const Vec x = m.v(arg(0)); const float l = std::sqrt(x[0] * x[0] + x[1] * x[1] + x[2] * x[2]); m.setV(R, l > 0 ? Vec{x[0] / l, x[1] / l, x[2] / l} : Vec{}); });
    vm.builtin(12, [](Vm& m) { const Vec x = m.v(arg(0)); m.setF(R, std::sqrt(x[0] * x[0] + x[1] * x[1] + x[2] * x[2])); });
    vm.builtin(13, [](Vm& m) { const Vec x = m.v(arg(0)); const float y = std::trunc(static_cast<float>(std::atan2(x[1], x[0]) * 180 / kPi)); m.setF(R, y < 0 ? y + 360 : y); });
    vm.builtin(51, [](Vm& m) { m.setV(R, angles(m.v(arg(0)))); });

    vm.builtin(10, [](Vm& m) { throw VmError("csqc: error(): " + joined(m, 0)); });
    vm.builtin(26, [](Vm& m) { m.setS(R, ftos(m.f(arg(0)))); });
    vm.builtin(27, [](Vm& m) { const Vec x = m.v(arg(0)); char b[192]; std::snprintf(b, sizeof b, "'%f %f %f'", x[0], x[1], x[2]); m.setS(R, b); });
    vm.builtin(81, [](Vm& m) { m.setF(R, static_cast<float>(std::strtod(m.s(arg(0)).c_str(), nullptr))); });
    vm.builtin(114, [](Vm& m) { m.setF(R, static_cast<float>(m.s(arg(0)).size())); });
    vm.builtin(115, [](Vm& m) { m.setS(R, joined(m, 0)); });
    vm.builtin(118, [](Vm& m) { m.setS(R, joined(m, 0)); });
    vm.builtin(119, [](Vm&) {});  // strings go away when nothing holds them
    vm.builtin(116, [](Vm& m) {
        const std::string s = m.s(arg(0));
        const int64_t size = static_cast<int64_t>(s.size());
        int64_t start = toInt(m.f(arg(1))), len = toInt(m.f(arg(2)));
        if (start < 0) start += size;
        if (len < 0) len = size - start + len + 1;
        start = std::max<int64_t>(start, 0);
        m.setS(R, start >= size || len <= 0 ? "" : s.substr(static_cast<size_t>(start), static_cast<size_t>(len)));
    });
    vm.builtin(221, [](Vm& m) {
        const std::string s = m.s(arg(0));
        const int from = m.argc() > 2 ? toInt(m.f(arg(2))) : 0;
        const size_t at = from < 0 || from > static_cast<int>(s.size()) ? std::string::npos : s.find(m.s(arg(1)), from);
        m.setF(R, at == std::string::npos ? -1.0f : static_cast<float>(at));
    });
    vm.builtin(627, [](Vm& m) { m.setS(R, sprintfOf(m)); });
    auto tokens = std::make_shared<std::vector<std::string>>();
    vm.builtin(441, [tokens](Vm& m) { *tokens = tokenize(m.s(arg(0))); m.setF(R, static_cast<float>(tokens->size())); });
    vm.builtin(442, [tokens](Vm& m) {
        int64_t n = toInt(m.f(arg(0)));
        const int64_t size = static_cast<int64_t>(tokens->size());
        if (n < 0) n += size;
        m.setS(R, n < 0 || n >= size ? "" : (*tokens)[static_cast<size_t>(n)]);
    });

    vm.builtin(14, [](Vm& m) { m.setI(R, m.spawn()); });
    vm.builtin(15, [](Vm& m) { m.remove(m.i(arg(0))); });
    vm.builtin(98, [](Vm& m) {
        const int field = m.i(arg(1)), want = m.i(arg(2));
        int e = m.i(arg(0)) + 1;
        for (; e > 0 && e < m.edictCount(); e++) if (m.alive(e) && m.ei(e, field) == want) break;
        m.setI(R, e > 0 && e < m.edictCount() ? e : 0);
    });
}

}  // namespace qw::csqc
