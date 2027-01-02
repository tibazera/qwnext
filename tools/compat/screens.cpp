// The rows of the settings as the C++ client makes them, for check_screens.py: what screens.cpp keeps to itself, printed.
#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <functional>
#include <iostream>
#include <map>
#include <memory>
#include <numeric>
#include <optional>
#include <set>
#include <sstream>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>
#include <RmlUi/Core.h>
#define private public
#include "ui/screens.cpp"
#undef private

// Each case of the file: "case TAB QUERY", the kit ("none" or "full"), then the settings up to a line "end".
int main(int argc, char** argv) {
    using namespace qw;
    if (argc < 3) return 2;
    std::string err;
    auto r = Renderer::create({}, err);
    if (!r) return std::fprintf(stderr, "screens: %s\n", err.c_str()), 1;
    auto screens = Screens::create(*r, argv[1], "", 1920, 1080, err);
    if (!screens) return std::fprintf(stderr, "screens: %s\n", err.c_str()), 1;
    Screens::Impl& m = *screens->impl_;
    std::ifstream in(argv[2], std::ios::binary);
    Menu menu;
    Console console;
    Overlay out;
    std::string line, lang = "en", theme = "classico";
    while (std::getline(in, line)) {
        std::istringstream head(line);
        std::string word, tab, kit, query, text;
        head >> word >> tab >> kit;
        std::getline(head >> std::ws, query);
        if (!head) query.clear();
        while (std::getline(in, line) && line != "end") text += line + "\n";
        const Settings s = Settings::parse(text);
        if (s.language != lang) screens->setLanguage(lang = s.language);
        if (s.menuTheme != theme) screens->setTheme(theme = s.menuTheme);
        screens->setFont(s.uiFont);
        const bool full = kit == "full";
        Display d;
        HudState hud;
        m.skinFiles.clear(), m.crossFiles.clear(), m.packs.clear(), m.skies.clear(), m.bodies.clear(), m.skins.clear(), m.frags.clear();
        m.charsets = {"off"}, m.hudPictures = {"wad"}, m.capture.clear(), m.artState.clear(), m.artPercent = 0, m.share = -1;
        m.museum = m.camquake = m.competitive = m.faithful = m.hasArt = full;
        if (full) {
            d.now = {2560, 1440, 359.98f};
            for (const auto& [w, h] : {std::pair{2560, 1440}, {1920, 1080}, {1280, 720}}) for (float hz : {359.98f, 240.f, 59.94f}) d.modes.push_back({w, h, hz});
            d.screens = {"", "A monitor with a long name"}, d.cards = {"NVIDIA GeForce RTX 4090", "AMD Radeon(TM) Graphics"}, d.mouseHz = 3994, d.dlss = d.tearFree = true;
            hud.map = "maps/Dm3.bsp";
            m.skinFiles = {{"blue", "game:skins/blue.png"}, {"red & co", "game:skins/red & co.tga"}};
            for (int i = 0; i < 70; i++) m.crossFiles.push_back({"c" + std::to_string(i), "game:crosshairs/c" + std::to_string(i) + ".png"});
            m.packs.resize(4);
            m.packs[0].map = "all", m.packs[0].name = "qwnext_complete", m.packs[1].map = "dm3", m.packs[1].name = "rock", m.packs[2].map = "dm2", m.packs[2].name = "rock", m.packs[3].map = "dm2", m.packs[3].name = "ice";
            m.skies = {"night", "stars"};
            const auto skin = [](std::string weapon, std::string id, std::string name, std::string author, int frags) { WeaponSkin k; k.weapon = weapon, k.id = id, k.name = name, k.author = author, k.frags = frags; return k; };
            m.bodies = {skin("player", "rune", "Rune", "", 0), skin("player", "forge", "Forge", "", 1000000)};
            m.skins = {skin("rl", "gold", "Gold", "somebody", 10), skin("rl", "iron", "Iron", "", 5000), skin("axe", "bone", "Bone", "somebody", 0)};
            m.frags = {{"rl", 120}, {"lg", 30}};
            m.charsets = {"off", "original", "21", "povo"}, m.hudPictures = {"wad", "original", "hud_remaster", "hud_wad_qwgfx14_3f36e7"};
            m.capture = tab == "assistir" ? "broadcast track next" : "+jump", m.artState = "busy", m.artPercent = 41, m.share = 1;
        }
        screens->setDisplay(d);
        m.page = "settings", m.stab = tab, m.cfgQuery = query, m.optsFresh = 2;
        screens->frame(menu, full ? &hud : nullptr, {}, false, s, console, out);
        std::printf("== %s %s %s\n", tab.c_str(), kit.c_str(), query.c_str());
        for (const Opt& o : m.opts) {
            std::string rml = rowRml(o);
            std::replace(rml.begin(), rml.end(), '\n', ' ');
            std::printf("%s\n  dec %s\n  inc %s\n", rml.c_str(), o.dec.c_str(), o.inc.c_str());
            for (const Swatch& w : o.swatches) std::printf("  %s\n", w.cmd.c_str());
        }
    }
}
