// Synthetic config/console/script/import corpus runner against the real C++ qwcore client code.
#include <iostream>
#include <string>
#include <vector>

#include "client/cfgimport.h"
#include "client/console.h"
#include "client/script.h"
#include "client/settings.h"

int main() {
    auto stmts = qw::Console::statements("name \"a;b\"; fov 110 // ignored");
    std::cout << "stmts\t" << stmts.size() << "\n";
    auto w0 = qw::Console::split(stmts[0]);
    std::cout << "split0\t" << w0.size() << "\t" << w0[0] << "\t" << w0[1] << "\n";

    auto lookup = [](const std::string& k) -> std::optional<std::string> {
        if (k == "qt") return "\"";
        if (k == "x") return "5";
        return std::nullopt;
    };
    std::cout << "expand\t" << qw::expandNames("$qtdm2$qt", lookup) << "\n";
    auto ev = qw::evaluate("2 + 3 * x", lookup);
    std::cout << "eval\t" << (ev ? *ev : "-") << "\n";
    auto ic = qw::ifCommand({"if", "5", ">", "2", "then", "echo", "ok", "else", "no"});
    std::cout << "if\t" << (ic ? *ic : "-") << "\n";
    std::cout << "link\t" << qw::linkCommand("qw://example.com:27500/join") << "\n";

    const char* ez =
        "fov 150\n"
        "cl_chasecam 1\n"
        "noskins 2\n"
        "teamtopcolor 4\n"
        "teambottomcolor -1\n"
        "bind w \"+forward\"\n"
        "alias myshot \"impulse 7\"\n"
        "exec other.cfg\n"
        "mvd_status 1\ncl_hudswap 1\nvolume 1e999\nvid_vsync nan\ngl_gamma 0x1.8p-1\n"
        "unknown_cvar 42\n";
    auto imp = qw::importEzCfg(ez, {"+forward", "impulse"});
    std::cout << "imp_counts\t" << imp.commands.size() << "\t" << imp.notes.size() << "\t"
              << imp.aliases << "\t" << imp.binds << "\t" << imp.execs << "\t" << imp.ignored.size() << "\n";
    for (const auto& c : imp.commands) std::cout << "imp_cmd\t" << c << "\n";
    for (const auto& n : imp.notes) std::cout << "imp_note\t" << n << "\n";
    for (const auto& ig : imp.ignored) std::cout << "imp_ign\t" << ig << "\n";

    auto s = qw::Settings::parse("name tibazera\nfov 115\ncl_chasecam 1\nteamcolor 4 13\nbind f +forward\n");
    std::cout << "settings\t" << s.name << "\t" << s.fov << "\t" << (s.chaseCam ? 1 : 0) << "\t"
              << qw::Settings::colorsText(s.teamColor) << "\t" << s.binds["f"] << "\n";
    auto cast = qw::Settings::parse("r_lowlatency 2\nweapon_skin ng moderno-ouro\nmodel_art armor new\nbind_broadcast j autotrack\n");
    std::cout << "cast\t" << cast.lowLatency << '\t' << cast.weaponSkins["ng"] << '\t' << cast.modelArt["armor"] << '\t' << cast.castLine("j") << '\t' << cast.castLine("a") << '\n';
    for (const char* pattern : {"^(dm2|dm3)$", "e1m2|dm[23]", "^d{1,3}m\\d$", "(?=dm)dm3", "(?!dm)dm3", "(dm)\\1", "(", "[^a-z]+$", "(a+)+$"})
        std::cout << "regex\t" << qw::ifCommand({"if", "dm3", "=~", pattern, "then", "yes", "else", "no"}).value_or("-") << '\n';
    return 0;
}
