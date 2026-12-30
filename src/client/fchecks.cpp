#include "client/fchecks.h"

#include <algorithm>
#include <array>
#include <cctype>
#include <cstring>
#if defined(__x86_64__) || defined(__i386__)
#include <cpuid.h>
#endif

namespace qw {

std::string fRequest(const std::string& chat) {
    for (const char* f : {"f_version", "f_system", "f_modified", "f_ruleset", "f_server"}) {
        if (chat.rfind(f, 0) != 0) continue;
        const std::string rest = chat.substr(std::strlen(f));
        const bool plain = std::all_of(rest.begin(), rest.end(), [](unsigned char c) { return std::isdigit(c) || std::isspace(c); });
        return plain ? f : "";
    }
    return {};
}

std::string cpuName() {
#if defined(__x86_64__) || defined(__i386__)
    std::array<unsigned, 12> r{};
    for (unsigned i = 0; i < 3; i++)
        if (!__get_cpuid(0x80000002u + i, &r[i * 4], &r[i * 4 + 1], &r[i * 4 + 2], &r[i * 4 + 3])) return "unknown CPU";
    std::string s(reinterpret_cast<const char*>(r.data()), sizeof r);
    s.resize(std::strlen(s.c_str()));
    s.erase(0, s.find_first_not_of(' '));
    while (!s.empty() && s.back() == ' ') s.pop_back();
    return s;
#else
    return "unknown CPU";
#endif
}

std::string fReply(const std::string& request, const FFacts& f) {
    const auto clean = [](std::string s, size_t most) {  // names from the system go into a console line
        std::erase_if(s, [](unsigned char c) { return c < 32 || c > 126 || std::strchr("\"\\;$%&{}", c); });
        return s.substr(0, most);
    };
    const std::string head = "{&cf80QWNext " + clean(f.version, 16) + "&r &cfd0Experimental&r";  // braces: ezQuake paints the codes only inside them
    if (request == "f_version") return head + " &c0ff" + clean(f.build, 32) + "&r &c6cf" + clean(f.platform, 16) + "&r:&c888Vulkan&r}";
    if (request == "f_system")
        return head + " &c6cf" + clean(f.platform, 16) + "&r, &c0f8" + clean(f.cpu, 48) + "&r, " + std::to_string((f.ramMb + 512) / 1024) + " GB, &cf6f" + clean(f.gpu, 48) + "&r}";
    if (request == "f_modified") {
        std::string list;
        for (const auto& [on, name] : {std::pair{f.weapons, "weapons"}, std::pair{f.skins, "weapon skins"}, std::pair{f.items, "items"}, std::pair{f.players, "players"}, std::pair{f.world, "map textures"}})
            if (on) list += (list.empty() ? "" : ", ") + std::string(name);
        return head + " " + (list.empty() ? "&c0f0game's own looks chosen&r" : "&cf44modified looks:&r " + list) + " &c888(files not checked)&r}";
    }
    if (request == "f_ruleset") return head + " ruleset &c0ff" + clean(f.ruleset, 24) + "&r &c888(not certified)&r}";
    if (request == "f_server" && !f.server.empty()) return head + " server &c0ff" + clean(f.server, 64) + "&r}";
    return {};
}

}  // namespace qw
