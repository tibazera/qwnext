#include "client/ezhud.h"
#include "client/number.h"

#include <sstream>
#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <string_view>

namespace qw {

// NAME|key=value..., following ezQuake's HUD_Register defaults.
static const char* const kElements[] = {
    "group1|show=0|place=screen|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group2|show=0|place=screen|align_x=center|align_y=top|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group3|show=0|place=screen|align_x=right|align_y=top|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group4|show=0|place=screen|align_x=left|align_y=center|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group5|show=0|place=screen|align_x=center|align_y=center|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group6|show=0|place=screen|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group7|show=0|place=screen|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group8|show=0|place=screen|align_x=center|align_y=bottom|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "group9|show=0|place=screen|align_x=right|align_y=bottom|pos_x=0|pos_y=0|frame=.5|frame_color=0 0 0|order=0|width=64|height=64",
    "face|show=1|place=screen|align_x=center|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1",
    "health|show=1|place=face|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3",
    "bar_health|show=0|place=health|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|height=16|width=64|direction=0|color_nohealth=128 128 128 64|color_normal=32 64 128 128|color_mega=64 96 128 128|color_twomega=128 128 255 128|color_unnatural=255 255 255 128",
    "healthdamage|show=0|place=health|align_x=left|align_y=before|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|duration=0.8",
    "armor|show=1|place=face|align_x=before|align_y=center|pos_x=-32|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|pent_666=1|hidezero=0|text_color_none=|text_color_ga_low=|text_color_ga_normal=|text_color_ya_low=|text_color_ya_normal=|text_color_ra_low=|text_color_ra_normal=",
    "iarmor|show=1|place=armor|align_x=before|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "bar_armor|show=0|place=armor|align_x=left|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|height=16|width=64|direction=1|color_noarmor=128 128 128 64|color_ga_over=48 160 0 128|color_ga=32 128 0 128|color_ya=192 128 0 128|color_ra=128 0 0 128|color_unnatural=255 255 255 128",
    "armordamage|show=0|place=armor|align_x=left|align_y=before|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|duration=0.8",
    "ammo|show=1|place=health|align_x=after|align_y=center|pos_x=32|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|show_always=0|text_color_low=|text_color_normal=",
    "ammo1|show=0|place=ibar|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|text_color_low=|text_color_normal=",
    "ammo2|show=0|place=ammo1|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|text_color_low=|text_color_normal=",
    "ammo3|show=0|place=ammo2|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|text_color_low=|text_color_normal=",
    "ammo4|show=0|place=ammo3|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=3|text_color_low=|text_color_normal=",
    "iammo|show=1|place=ammo|align_x=before|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|show_always=0",
    "iammo1|show=0|place=ibar|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=2|scale=1",
    "iammo2|show=0|place=iammo1|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=2|scale=1",
    "iammo3|show=0|place=iammo2|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=2|scale=1",
    "iammo4|show=0|place=iammo3|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=2|scale=1",
    "gun|show=0|place=ibar|align_x=center|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|wide=0|style=0|scale=1|frame_hide=0",
    "gun2|show=1|place=ibar|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun3|show=1|place=gun2|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun4|show=1|place=gun3|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun5|show=1|place=gun4|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun6|show=1|place=gun5|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun7|show=1|place=gun6|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1|frame_hide=0",
    "gun8|show=1|place=gun7|align_x=after|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|wide=0|style=0|scale=1|frame_hide=0",
    "key1|show=1|place=ibar|align_x=top|align_y=left|pos_x=0|pos_y=64|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "key2|show=1|place=key1|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "ring|show=1|place=key2|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "pent|show=1|place=ring|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "suit|show=1|place=pent|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "quad|show=1|place=suit|align_x=left|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "sigil1|show=0|place=ibar|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "sigil2|show=0|place=sigil1|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "sigil3|show=0|place=sigil2|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "sigil4|show=0|place=sigil3|align_x=after|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|style=0|scale=1",
    "clock|show=0|place=top|align_x=right|align_y=console|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=8|big=1|style=0|scale=1|blink=1|format=0|content=0",
    "gameclock|show=1|place=top|align_x=right|align_y=console|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=8|big=1|style=0|scale=1|blink=1|countdown=0|offset=0",
    "democlock|show=1|place=top|align_x=right|align_y=console|pos_x=0|pos_y=8|frame=0|frame_color=0 0 0|order=7|big=0|style=0|scale=1|blink=0",
    "fps|show=1|place=gameclock|align_x=center|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=9|show_min=0|style=0|title=1|scale=1|drop=70",
    "ping|show=0|place=screen|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=9|period=1|show_pl=1|show_min=0|show_max=0|show_dev=0|style=0|blink=1|scale=1",
    "netproblem|show=1|place=top|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1",
    "tracking|show=1|place=face|align_x=center|align_y=before|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=9|format=\xD4\xF2\xE1\xE3\xEB\xE9\xEE\xE7\xBA %t %n, \xCA\xD5\xCD\xD0 for next|scale=1",
    "score_team|show=0|place=screen|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0.5|frame_color=4 8 32|order=0|style=0|scale=1|align=right|digits=0|colorize=0",
    "score_enemy|show=0|place=score_team|align_x=after|align_y=bottom|pos_x=0|pos_y=0|frame=0.5|frame_color=32 4 0|order=0|style=0|scale=1|align=right|digits=0|colorize=0",
    "score_difference|show=0|place=score_enemy|align_x=after|align_y=bottom|pos_x=0|pos_y=0|frame=0.5|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=0|colorize=1",
    "score_position|show=0|place=score_difference|align_x=after|align_y=bottom|pos_x=0|pos_y=0|frame=0.5|frame_color=0 0 0|order=0|style=0|scale=1|align=right|digits=0|colorize=1",
    "score_bar|show=0|place=screen|align_x=center|align_y=console|pos_x=0|pos_y=0|frame=0.5|frame_color=0 0 0|order=0|style=0|scale=1|format_small=&c69f%T&r:%t &cf10%E&r:%e $[%D$]|format_big=%t:%e:%Z|format_reversed_big=|format_reversed_small=|frag_length=0",
    "frags|show=0|place=top|align_x=right|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|cell_width=32|cell_height=8|rows=1|cols=4|space_x=1|space_y=1|shownames=0|colors_alpha=1.0|maxname=16|scale=1|strip=1|vertical=0|showteams=0|padtext=1|fliptext=0|style=0|bignum=0|extra_spec_info=ALL|notintp=0|fixedwidth=0|showself_always=1|teamsort=0|hidefrags=0",
    "teamfrags|show=1|place=ibar|align_x=center|align_y=before|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|cell_width=32|cell_height=8|rows=1|cols=2|space_x=1|space_y=1|shownames=0|colors_alpha=1.0|maxname=16|scale=1|strip=1|vertical=0|padtext=1|fliptext=1|style=0|bignum=0|extra_spec_info=1",
    "teaminfo|show=0|place=|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=0.2|frame_color=20 20 20|order=0|layout=%p%n $x10%l$x11 %a/%H %w|align_right=0|loc_width=5|name_width=6|low_health=25|armor_style=3|weapon_style=0|show_ammo=0|show_countdown=1|show_enemies=0|show_self=1|show_headers=1|scale=1|powerup_style=1|flag_style=1|header_spacing=1",
    "net|show=0|place=top|align_x=left|align_y=center|pos_x=0|pos_y=0|frame=0.2|frame_color=0 0 0|order=7|scale=1",
    "speed|show=0|place=top|align_x=center|align_y=bottom|pos_x=0|pos_y=-5|frame=0|frame_color=0 0 0|order=7|xyz=0|width=160|height=15|opacity=1",
    "itemsclock|show=0|place=screen|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=1|scale=1|timelimit=5|style=0|filter=|backpacks=0",
    "ownfrags|show=1|place=screen|align_x=center|align_y=top|pos_x=0|pos_y=50|frame=0.2|frame_color=0 0 100|order=1|timeout=3|scale=1.5",
    "tracker|show=0|place=screen|align_x=left|align_y=top|pos_x=0|pos_y=48|frame=0|frame_color=0 0 0|order=0|scale=1|align_right=0",
    "notify|show=0|place=top|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=8|rows=4|cols=30|scale=1|time=4",
    "frametime|show=0|place=fps|align_x=center|align_y=after|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=9|show_max=1|style=0|title=1|scale=1|spike=10",
    "scoreclock|show=1|place=screen|align_x=center|align_y=bottom|pos_x=0|pos_y=-10|frame=0|frame_color=0 0 0|order=8|scale=1|format=%d-%m-%Y %H:%M:%S",
    "centerprint|show=0|place=screen|align_x=center|align_y=center|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1",
    "weaponstats|show=0|place=screen|align_x=center|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1|textalign=center|format=&c990sg&r:%2 &c099ssg&r:%3 &c900rl&r:#7 &c009lg&r:%8",
    "static_text|show=0|place=screen|align_x=left|align_y=top|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|scale=1|text=|textalign=left",
    "keys|show=0|place=screen|align_x=right|align_y=center|pos_x=0|pos_y=0|frame=0.5|frame_color=20 20 20|order=1|scale=2",
    "mapvote|show=1|place=screen|align_x=right|align_y=top|pos_x=0|pos_y=50|frame=0.2|frame_color=10 10 10 160|order=0|scale=1",
    "radar|show=0|place=top|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|width=30%|height=25%|opacity=0.5",
    "teamholdbar|show=0|place=top|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|opacity=0.8|width=200|height=8|vertical=0|vertical_text=0|show_text=1|onlytp=0|scale=1",
    "teamholdinfo|show=0|place=top|align_x=left|align_y=bottom|pos_x=0|pos_y=0|frame=0|frame_color=0 0 0|order=0|opacity=0.8|width=200|height=8|onlytp=0|style=1|itemfilter=quad ra ya ga mega pent rl quad|scale=1",
};

static const std::map<std::string, std::string> kWhole = {
    {"hud_digits_trim", "1"}, {"hud_tp_need", "0"}, {"hud_sortrules_includeself", "1"}, {"scr_teaminfo_mega_color", "9cf"}, {"scr_viewsize", "100"}, {"tp_name_rlg", "{&cf0frl&r}{&c0fflg&r}"},
    {"tp_need_health", "50"}, {"tp_need_ra", "120"}, {"tp_need_ya", "80"}, {"tp_need_ga", "60"}, {"tp_need_shells", "0"}, {"tp_need_nails", "0"}, {"tp_need_rockets", "5"}, {"tp_need_cells", "13"}};

std::string weaponStatsText(const std::string& format, const std::array<std::array<int, 2>, 8>& weapons) {
    std::string out;
    for (size_t i = 0; i < format.size(); i++) {
        const char c = format[i];
        if ((c != '%' && c != '#') || i + 1 == format.size()) { out += c; continue; }
        const char d = format[++i];
        if (d == c) { out += c; continue; }
        if (d < '1' || d > '8') continue;
        const auto& [attacks, hits] = weapons[static_cast<size_t>(d - '1')];
        char b[24];
        if (c == '#') std::snprintf(b, sizeof b, "%d", hits);
        else std::snprintf(b, sizeof b, "%.1f", attacks > 0 ? 100.0 * hits / attacks : 0.0);
        out += b;
    }
    return out;
}

std::string votedMap(const std::string& print) {
    for (const std::string what : {" suggests map ", " would rather play on "})
        if (const size_t at = print.find(what); at != std::string::npos) {
            const std::string map = print.substr(at + what.size(), 64);
            return map.substr(0, map.find_first_of(" \r\n"));
        }
    return "";
}

const std::map<std::string, std::string>& hudDefaults() {
    static const std::map<std::string, std::string> all = [] {
        // ours: vid_conscale 0 = as large as 432 lines need; hud_pictures: the folder of textures/ with the pictures, or "original"
        std::map<std::string, std::string> m{{"vid_conscale", "0"}, {"hud_pictures", "wad"}, {"hud_digits_trim", "1"}, {"hud_tp_need", "0"}, {"hud_sortrules_includeself", "1"}, {"scr_teaminfo_mega_color", "9cf"}, {"scr_viewsize", "100"}};
        for (const std::string line : kElements) {
            size_t at = line.find('|');
            const std::string head = "hud_" + line.substr(0, at) + "_";
            for (const auto& [k, v] : {std::pair{"draw", "1"}, {"item_opacity", "1"}, {"border", "0"}, {"border_color", "0 0 0"}, {"border_radius", ""}}) m[head + k] = v;
            while (at != std::string::npos) {
                const size_t e = line.find('|', at + 1), eq = line.find('=', at);
                m[head + line.substr(at + 1, eq - at - 1)] = line.substr(eq + 1, e == std::string::npos ? e : e - eq - 1);
                at = e;
            }
        }
        return m;
    }();
    return all;
}

bool hudElementKey(const std::string& cvar) {
    if (!hudDefaults().contains(cvar)) return false;
    for (size_t bar = cvar.find('_', 4); bar != std::string::npos; bar = cvar.find('_', bar + 1))  // bar_health has one in its name
        if (hudDefaults().contains(cvar.substr(0, bar + 1) + "draw")) return true;
    return false;
}

std::map<std::string, std::string> hudPreset(const std::string& name) {
    // Only what each one shows; positions in units of a screen 432 high.
    static const std::map<std::string, std::vector<const char*>> all = {
        // Health and armour at the left, ammunition and weapons at the right: the middle stays free.
        {"corners", {
            "health place=screen align_x=left align_y=bottom pos_x=14 pos_y=-14 scale=1.25 align=left", "bar_health place=screen align_x=left align_y=bottom pos_x=14 pos_y=-6 width=90 height=4",
            "armor place=screen align_x=left align_y=bottom pos_x=124 pos_y=-14 scale=1.25 align=left", "bar_armor place=screen align_x=left align_y=bottom pos_x=124 pos_y=-6 width=90 height=4 direction=0",
            "iarmor place=screen align_x=left align_y=bottom pos_x=218 pos_y=-14",
            "ammo place=screen align_x=right align_y=bottom pos_x=-14 pos_y=-14 scale=1.25", "iammo place=screen align_x=right align_y=bottom pos_x=-108 pos_y=-14",
            "gun8 place=screen align_x=right align_y=bottom pos_x=-14 pos_y=-56", "gun7 place=gun8 align_x=right align_y=before pos_y=-4", "gun6 place=gun7 align_x=right align_y=before pos_y=-4",
            "gun5 place=gun6 align_x=right align_y=before pos_y=-4", "gun4 place=gun5 align_x=right align_y=before pos_y=-4", "gun3 place=gun4 align_x=right align_y=before pos_y=-4",
            "quad place=screen align_x=left align_y=bottom pos_x=14 pos_y=-56", "pent place=screen align_x=left align_y=bottom pos_x=44 pos_y=-56", "ring place=screen align_x=left align_y=bottom pos_x=74 pos_y=-56",
            "suit place=screen align_x=left align_y=bottom pos_x=104 pos_y=-56", "key1 place=screen align_x=left align_y=bottom pos_x=134 pos_y=-56", "key2 place=screen align_x=left align_y=bottom pos_x=164 pos_y=-56"}},
        // One strip at the bottom, all of it in one look.
        {"strip", {
            "group8 place=screen align_x=center align_y=bottom pos_y=-6 width=420 height=34 frame=0.55",
            "iarmor place=group8 align_x=left align_y=center pos_x=6", "armor place=group8 align_x=left align_y=center pos_x=32", "health place=group8 align_x=center align_y=center align=center",
            "ammo place=group8 align_x=right align_y=center pos_x=-32", "iammo place=group8 align_x=right align_y=center pos_x=-6",
            "bar_armor place=group8 align_x=left align_y=bottom width=140 height=3", "bar_health place=group8 align_x=center align_y=bottom width=138 height=3",
            "gun5 place=group8 align_x=center align_y=before pos_y=-4", "gun4 place=gun5 align_x=before align_y=center pos_x=-6", "gun3 place=gun4 align_x=before align_y=center pos_x=-6",
            "gun6 place=gun5 align_x=after align_y=center pos_x=6", "gun7 place=gun6 align_x=after align_y=center pos_x=6", "gun8 place=gun7 align_x=after align_y=center pos_x=6", "gun2 place=gun3 align_x=before align_y=center pos_x=-6",
            "quad place=group8 align_x=after align_y=center pos_x=8", "pent place=group8 align_x=after align_y=center pos_x=38", "ring place=group8 align_x=after align_y=center pos_x=68", "suit place=group8 align_x=after align_y=center pos_x=98",
            "key1 place=group8 align_x=before align_y=center pos_x=-8", "key2 place=group8 align_x=before align_y=center pos_x=-38"}},
        // The numbers beside the crosshair, for who never looks down.
        {"focus", {
            "health place=screen align_x=center align_y=center pos_x=-84 pos_y=40 scale=0.75", "armor place=screen align_x=center align_y=center pos_x=-84 pos_y=62 scale=0.5",
            "ammo place=screen align_x=center align_y=center pos_x=84 pos_y=40 scale=0.75 align=left", "iammo place=screen align_x=center align_y=center pos_x=62 pos_y=64 scale=0.5",
            "gun7 place=screen align_x=center align_y=center pos_x=84 pos_y=64 scale=0.6", "gun8 place=gun7 align_x=after align_y=center pos_x=3 scale=0.6",
            "quad place=screen align_x=center align_y=center pos_x=-24 pos_y=64 scale=0.6", "pent place=screen align_x=center align_y=center pos_x=-8 pos_y=64 scale=0.6",
            "ring place=screen align_x=center align_y=center pos_x=8 pos_y=64 scale=0.6", "suit place=screen align_x=center align_y=center pos_x=24 pos_y=64 scale=0.6"}}};
    std::map<std::string, std::string> out;
    const auto it = all.find(name);
    if (it == all.end()) return out;
    for (const auto& [k, v] : hudDefaults())
        if (hudElementKey(k) && k.ends_with("_show") && v != "0" && k != "hud_netproblem_show" && k != "hud_tracking_show" && k != "hud_ownfrags_show") out[k] = "0";
    for (const std::string line : it->second) {
        std::istringstream in(line);
        std::string word, head;
        in >> word;
        head = "hud_" + word + "_";
        out[head + "show"] = "1";
        while (in >> word) out[head + word.substr(0, word.find('='))] = word.substr(word.find('=') + 1);
    }
    if (out.contains("hud_tracking_place") == false) out["hud_tracking_place"] = "screen", out["hud_tracking_align_y"] = "bottom", out["hud_tracking_pos_y"] = "-70";  // it hung on the face, which is not there
    return out;
}

void EzHud::configure(const Lookup& cvar) {
    elements_.clear();
    other_.clear();
    for (const auto& [k, v] : kWhole) other_[k] = cvar(k).value_or(v);
    for (const std::string line : kElements) {
        Element e;
        e.name = line.substr(0, line.find('|'));
        e.grow = e.name.rfind("group", 0) != 0;
        elements_.push_back(std::move(e));
    }
    for (const auto& [k, v] : hudDefaults()) {  // hud_NAME_KEY; no element's name has a '_' that another one could be taken for
        for (Element& e : elements_)
            if (k.size() > e.name.size() + 5 && k.compare(4, e.name.size(), e.name) == 0 && k[4 + e.name.size()] == '_') {
                e.v[k.substr(5 + e.name.size())] = cvar(k).value_or(v);
                break;
            }
    }
    for (Element& e : elements_) e.order = std::floor(qw::numberOf(e.v["order"].c_str()));
    std::stable_sort(elements_.begin(), elements_.end(), [](const Element& a, const Element& b) { return a.order < b.order; });
}

std::vector<std::string> EzHud::names() const {
    std::vector<std::string> out;
    for (const char* line : kElements) out.push_back(std::string(line).substr(0, std::string(line).find('|')));
    return out;
}

std::string EzHud::value(const std::string& element, const std::string& key) const {
    for (const Element& e : elements_)
        if (e.name == element)
            if (const auto it = e.v.find(key); it != e.v.end()) return it->second;
    return "";
}

const HudBox* EzHud::box(const std::string& element) const {
    for (const HudBox& b : boxes)
        if (b.name == element) return &b;
    return nullptr;
}

using Rgba = std::array<uint8_t, 4>;
static Rgba colour(const std::string& s) {  // "r g b [a]"
    int c[4] = {0, 0, 0, 255};
    std::sscanf(s.c_str(), "%d %d %d %d", &c[0], &c[1], &c[2], &c[3]);
    Rgba out;
    for (size_t k = 0; k < 4; k++) out[k] = static_cast<uint8_t>(std::clamp(c[k], 0, 255));
    return out;
}
static bool colourCode(const std::string& s, size_t i) {
    const auto hex = [&](size_t k) { return k < s.size() && std::isxdigit(static_cast<unsigned char>(s[k])); };
    return s[i] == '&' && i + 1 < s.size() && s[i + 1] == 'c' && hex(i + 2) && hex(i + 3) && hex(i + 4);
}
static bool colourEnd(const std::string& s, size_t i) { return s[i] == '&' && i + 1 < s.size() && s[i + 1] == 'r'; }
static int letters(const std::string& s) {
    int n = 0;
    for (size_t i = 0; i < s.size(); i++) {
        if (colourCode(s, i)) i += 4;
        else if (colourEnd(s, i)) i++;
        else n++;
    }
    return n;
}
enum : int { kShells = 256, kNails = 512, kRockets = 1024, kCells = 2048, kGreen = 8192, kYellow = 16384, kRed = 32768, kRing = 524288, kPent = 1048576, kQuad = 4194304 };
// SCR_DrawAutoID and SCR_DrawAutoIDStatus (hud_autoid.c)
// Quake's characters 8 K wide, with ezQuake's &cRGB colours in them.
static void writeText(std::vector<HudQuad>& out, const std::string& t, float x, float y, float k, float alpha = 1) {
    Rgba tint{255, 255, 255, static_cast<uint8_t>(alpha * 255 + 0.5f)};
    for (size_t i = 0; i < t.size(); i++) {
        if (colourCode(t, i)) {
            for (size_t c = 0; c < 3; c++) tint[c] = static_cast<uint8_t>(std::stoi(t.substr(i + 2 + c, 1), nullptr, 16) * 17);
            i += 4;
            continue;
        }
        const auto c = static_cast<unsigned char>(t[i]);
        const float u = static_cast<float>(c & 15) / 16, v = static_cast<float>(c >> 4) / 16;
        if ((c & 127) != 32) out.push_back({"#", x, y, 8 * k, 8 * k, {u, v, u + 1 / 16.f, v + 1 / 16.f}, tint, {}});
        x += 8 * k;
    }
}

// SCR_DamageInit and SCR_SetupDamageIndicators. ezQuake drops the number at half its 1.5 s; here it fades over the other half.
float damageLeap(float age, uint64_t k, float nearness, float at[2]) {
    if (age < 0 || age >= 1.5f) return 0;
    static constexpr float kSide[] = {250, -250, 250 / 3.f, -250 / 3.f};
    at[0] = kSide[k % 4] * nearness * age;
    at[1] = 200 * nearness * age - 200 * age * age;  // gravity 400
    return std::min(1.0f, 2 - 2 * age / 1.5f);
}

std::vector<HudQuad> damageTags(const std::vector<DamageTag>& tags, float scale) {
    std::vector<HudQuad> out;
    const float k = scale > 0 ? std::min(scale, 8.0f) : 1;
    for (const DamageTag& t : tags) writeText(out, t.text, t.x - 4 * k * static_cast<float>(letters(t.text)), t.y - 8 * k, k, t.alpha);
    return out;
}

std::vector<HudQuad> nameTags(const std::vector<NameTag>& tags, int level, const Lookup& cvar) {
    static const char* const kPic[] = {"inv_shotgun", "inv_sshotgun", "inv_nailgun", "inv_snailgun", "inv_rlaunch", "inv_srlaunch", "inv_lightng"};
    static const char* const kShort[] = {"SG", "BS", "NG", "SN", "GL", "RL", "LG"};
    std::vector<HudQuad> out;
    if (tags.empty()) return out;
    const auto text = [&](const std::string& n) { return cvar("scr_autoid" + n).value_or(""); };
    const auto num = [&](const std::string& n) { return std::atoi(text(n).c_str()); };
    const double wanted = qw::numberOf(text("_scale").c_str());
    const float k = wanted > 0 ? static_cast<float>(std::min(wanted, 8.0)) : 1;
    const auto fill = [&](float x, float y, float w, Rgba c) { if (w > 0 && c[3]) out.push_back({"", x, y, w, 4 * k, {0, 0, 1, 1}, c, {}}); };
    const auto write = [&](const std::string& t, float x, float y) { writeText(out, t, x, y, k); };
    const auto middle = [&](const std::string& t, float x, float y) { write(t, x - 4 * k * static_cast<float>(letters(t)), y); };
    const auto shortened = [](std::string n, int most) { if (most > 0 && n.size() > static_cast<size_t>(most)) n.resize(static_cast<size_t>(most)); return n; };
    const float nameUp = static_cast<float>(8 + num("_yoffset")) * k;
    for (const NameTag& t : tags) {
        const size_t armour = t.items & kGreen ? 1 : t.items & kYellow ? 2 : t.items & kRed ? 3 : 0;
        static const char* const kArmour[] = {"&cfff", "&c0f0", "&cff0", "&cf00"};
        if (t.mate) {
            if (num("_ingame_armor_health"))
                middle(kArmour[armour] + std::to_string(t.armor) + "&cfff/" + (t.health < 25 ? "&cf00" : t.health > 100 ? "&c9cf" : "&cfff") + std::to_string(t.health), t.x, t.y - 16 * k);
            std::string line = shortened(t.name, num("_ingame_namelength"));
            if (num("_ingame_weapon") && t.items & 96) line += (t.items & 96) == 96 ? " rlg" : t.items & 32 ? " rl" : " lg";
            middle(line, t.x, t.y - nameUp);
            continue;
        }
        const std::string name = shortened(t.name, num("_namelength"));
        middle(name, t.x, t.y - nameUp);
        if (!t.known || level < 2) continue;
        const float half = (num("_barlength") > 0 ? static_cast<float>(num("_barlength")) : 4 * static_cast<float>(letters(name))) * k;
        const float left = t.x - half, up = t.y - 16 * k;
        const auto bar = [&](int value, const char* c) { fill(left, up, 2 * half * static_cast<float>(std::clamp(value, 0, 100)) / 100, colour(text(c))); };
        fill(left, up, 2 * half, colour(text("_healthbar_bg_color")));
        bar(t.health, "_healthbar_normal_color");
        if (t.health > 250) bar(100, "_healthbar_unnatural_color");
        else if (t.health > 100) {
            bar(t.health - 100, "_healthbar_mega_color");
            if (t.health > 200) bar(t.health - 200, "_healthbar_two_mega_color");
        }
        if (armour) {
            Rgba c = colour(text(armour == 1 ? "_armorbar_green_armor" : armour == 2 ? "_armorbar_yellow_armor" : "_armorbar_red_armor"));
            fill(left, up - 5 * k, 2 * half * static_cast<float>(std::clamp(t.armor, 0, 100)) / 100, c);
            c[3] = 50;
            fill(left, up - 5 * k, 2 * half, c);
            if (level < 6 && level > 2) write(std::string(kArmour[armour]) + (armour == 1 ? "GA" : armour == 2 ? "YA" : "RA"), t.x - 8 * k, up - 15 * k);
        }
        if (level < 4 || num("_weapons") <= 0) continue;
        int best = -1;
        for (const char c : cvar("tp_weapon_order").value_or("") + "78654321")
            if (best < 0 && c >= '2' && c <= '8' && t.items & 1 << (c - '2')) best = c - '2';
        if (best < 0 || (level == 4 ? best != 5 : 1 << best < num("_weapons"))) continue;
        if (num("_weaponicon")) {
            out.push_back({kPic[best], left - 26 * k, up - 8 * k, 24 * k, 16 * k, {0, 0, best == 6 ? 0.5f : 1.f, 1}, {255, 255, 255, 255}, {}});  // the lightning gun's is twice as wide
        } else write(kShort[best], left - 18 * k, up - 4 * k);
    }
    return out;
}
static std::string minutes(int t) {
    char b[16];
    std::snprintf(b, sizeof b, "%02d:%02d", t / 60 % 60, t % 60);
    return b;
}


std::array<int, 3> HudPickups::update(int who, int bits, int map, double now) {
    // An inventory on entry or after a seek tells us nothing about pickup times.
    if (who < 0 || who != slot || server != map || now < last || last < 0) {
        taken.fill(-1);
        items = bits;
    }
    const int powers[] = {kQuad, kPent, kRing};
    std::array<int, 3> age{};
    for (size_t i = 0; i < age.size(); i++) {
        if (who >= 0 && (bits & ~items & powers[i])) taken[i] = now;
        age[i] = taken[i] < 0 ? -1 : static_cast<int>(now - taken[i]);
    }
    slot = who; items = bits; server = map; last = now;
    return age;
}

struct EzHud::Painter {
    EzHud& hud;
    const EzHudState& s;
    bool editing;
    double alpha = 1;  // of the element being drawn

    // cvars of an element
    const std::string& str(const Element& e, std::string_view key) const {
        static const std::string none;
        const auto it = e.v.find(key);
        return it == e.v.end() ? none : it->second;
    }
    double num(const Element& e, std::string_view key) const { return qw::numberOf(str(e, key).c_str()); }
    int whole(const Element& e, std::string_view key) const { return static_cast<int>(std::clamp(num(e, key), -1e6, 1e6)); }
    float scale(const Element& e) const { return static_cast<float>(std::clamp(num(e, "scale"), 0.01, 100.0)); }
    double wide(const char* name) const { const auto it = hud.other_.find(name); return it == hud.other_.end() ? 0 : qw::numberOf(it->second.c_str()); }

    // drawing
    Rgba faded(Rgba c, double by = 1) const { c[3] = static_cast<uint8_t>(std::clamp(c[3] * alpha * by, 0.0, 255.0) + 0.5); return c; }
    void fill(float x, float y, float w, float h, Rgba c, std::array<float, 4> radius = {}) {
        c = faded(c);
        if (w > 0 && h > 0 && c[3]) hud.quads.push_back({"", x, y, w, h, {0, 0, 1, 1}, c, radius});
    }
    void picture(const std::string& name, float x, float y, float w, float h, double by = 1) { hud.quads.push_back({name, x, y, w, h, {0, 0, 1, 1}, faded({255, 255, 255, 255}, by), {}}); }
    void letter(unsigned char c, float x, float y, float size, Rgba tint = {255, 255, 255, 255}) {
        if ((c & 127) == 32) return;
        const float u = static_cast<float>(c & 15) / 16, v = static_cast<float>(c >> 4) / 16;
        hud.quads.push_back({"#", x, y, size, size, {u, v, u + 1 / 16.f, v + 1 / 16.f}, faded(tint), {}});
    }
    // Text with &cRGB and &r, 8 units a letter; brown: the second half of the charset; most: letters that fit (0 = all).
    void text(const std::string& t, float x, float y, float size, bool brown = false, Rgba tint = {255, 255, 255, 255}, int most = 0) {
        const Rgba plain = tint;
        int n = 0;
        for (size_t i = 0; i < t.size(); i++) {
            if (colourCode(t, i)) {
                for (size_t k = 0; k < 3; k++) tint[k] = static_cast<uint8_t>(std::stoi(t.substr(i + 2 + k, 1), nullptr, 16) * 17);
                i += 4;
            } else if (colourEnd(t, i)) tint = plain, i++;
            else {
                if (most && n >= most) return;
                letter(static_cast<unsigned char>(t[i] | (brown ? 128 : 0)), x, y, 8 * size, tint);
                x += 8 * size;
                n++;
            }
        }
    }
    void aligned(const std::string& t, float x, float y, float size, int cells, bool right, double by = 1) {
        const double was = alpha;
        alpha *= by;
        const int n = std::min(letters(t), cells);
        text(t, x + (right ? static_cast<float>(cells - n) * 8 * size : 0), y, size, false, {255, 255, 255, 255}, cells);
        alpha = was;
    }

    // HUD_PrepareDraw: puts a w x h element where its cvars say, with its frame. False = nothing to be drawn in it.
    bool put(Element& e, int w, int h, int& x, int& y) {
        const double frame = num(e, "frame");
        const bool framed = frame > 0 && frame <= 1;
        e.side = framed && e.grow ? (w > 8 ? 4 : 2) : 0;
        e.top = framed && e.grow ? (h > 8 ? 4 : 2) : 0;
        const int fw = w + 2 * e.side, fh = h + 2 * e.top;
        const double view = wide("scr_viewsize");
        const int bar = view >= 120 ? 0 : view >= 110 ? 24 : 48, inventory = std::max(bar - 24, 0);
        std::string place = str(e, "place");
        int ax = 0, ay = 0, aw = s.width, ah = s.height;
        const bool outside = !place.empty() && place[0] == '@';
        if (outside) place.erase(0, 1);
        if (place == "top" || place == "view") ah -= bar;
        else if (place == "sbar" || place == "sfree") ay = ah - bar, ah = bar;
        else if (place == "ibar" || place == "ifree") ay = ah - bar, ah = inventory;
        else if (place == "hbar" || place == "hfree") ay = ah - std::min(24, bar), ah = std::min(24, bar);
        if (place == "sbar" || place == "ibar" || place == "hbar") aw = 320;
        if (place == "sfree" || place == "ifree" || place == "hfree") ax = 320, aw -= 320;
        if (const Element* on = parent(e)) {
            const int out = outside ? 1 : 0;
            ax = on->x - out * on->side; ay = on->y - out * on->top;
            aw = on->w + 2 * out * on->side; ah = on->h + 2 * out * on->top;
        }
        const std::string &alx = str(e, "align_x"), &aly = str(e, "align_y");
        x = alx == "center" ? ax + (aw - fw) / 2 : alx == "right" ? ax + aw - fw : alx == "before" ? ax - fw : alx == "after" ? ax + aw : ax;
        y = aly == "center" ? ay + (ah - fh) / 2 : aly == "bottom" ? ay + ah - fh : aly == "before" ? ay - fh : aly == "after" ? ay + ah : aly == "console" ? std::max(ay, s.console) : ay;
        x = static_cast<int>(x + std::clamp(num(e, "pos_x"), -1e5, 1e5));
        y = static_cast<int>(y + std::clamp(num(e, "pos_y"), -1e5, 1e5));
        const bool draw = str(e, "draw") != "0";
        if (draw && !e.hideFrame) {
            float r[4] = {};
            const int n = std::sscanf(str(e, "border_radius").c_str(), "%f %f %f %f", &r[0], &r[1], &r[2], &r[3]);  // as in CSS
            const std::array<float, 4> round = n <= 0 ? std::array<float, 4>{} : n == 1 ? std::array{r[0], r[0], r[0], r[0]} : n == 2 ? std::array{r[0], r[1], r[0], r[1]}
                                             : n == 3 ? std::array{r[0], r[1], r[2], r[1]} : std::array{r[0], r[1], r[2], r[3]};
            const float left = static_cast<float>(x), up = static_cast<float>(y), gw = static_cast<float>(fw), gh = static_cast<float>(fh);
            if (framed) {
                Rgba c = colour(str(e, "frame_color"));
                c[3] = static_cast<uint8_t>(255 * frame);
                fill(left, up, gw, gh, c, round);
            }
            if (const float b = static_cast<float>(std::min(std::abs(whole(e, "border")), 64)); b > 0) {
                const Rgba c = colour(str(e, "border_color"));
                for (const std::array<float, 4> q : {std::array{left, up, gw, b}, {left, up + gh - b, gw, b}, {left, up + b, b, gh - 2 * b}, {left + gw - b, up + b, b, gh - 2 * b}}) fill(q[0], q[1], q[2], q[3], c);
            }
        }
        hud.boxes.push_back({e.name, x, y, fw, fh});
        x += e.side; y += e.top;
        e.x = x; e.y = y; e.w = w; e.h = h;
        e.drawn = true;  // hidden by _draw 0 it still holds its children: they are the reason to use it
        return draw;
    }
    Element* parent(const Element& e) {
        std::string_view on = str(e, "place");
        if (!on.empty() && on[0] == '@') on.remove_prefix(1);
        for (Element& p : hud.elements_)
            if (p.name == on) return &p;
        return nullptr;
    }

    // SCR_HUD_DrawNum2: 24-unit digits (red when low) or, style 1 and 3, letters.
    void number(Element& e, int value, bool low, bool content = true, const std::string& low_ = "", const std::string& normal = "") {
        value = std::clamp(value, -99999, 999999);
        const int style = whole(e, "style"), digits = std::clamp(whole(e, "digits"), 0, 6);
        const float k = scale(e);
        std::string t = std::to_string(style == 2 || style == 3 ? value : std::abs(value));
        const size_t room = static_cast<size_t>(digits);
        if (digits && t.size() > room && wide("hud_digits_trim") == 0) {
            const std::string sign = value < 0 && t[0] == '-' ? "-" : "";
            t = sign + std::string(room - (digits > 1 ? sign.size() : 0), '9');
        }
        const float fit = digits && t.size() > room ? static_cast<float>(digits) / static_cast<float>(t.size()) : 1;  // ezQuake drops the first digits, and the 1000 of a warmup reads 000
        const bool small = style == 1 || style == 3;
        const float size = small ? 8.f : 24.f;
        const int n = static_cast<int>(t.size()), w = static_cast<int>((digits ? digits : n) * size * k), h = static_cast<int>(size * k);
        int x = 0, y = 0;
        if (!put(e, w, h, x, y) || !content) return;
        const char side = static_cast<char>(std::tolower(static_cast<unsigned char>(str(e, "align").empty() ? 'l' : str(e, "align")[0])));
        const float each = size * k * fit, top = static_cast<float>(y) + size * k * (1 - fit) / 2;
        const float spare = static_cast<float>(w) - static_cast<float>(n) * each;
        float at = static_cast<float>(x) + (side == 'r' ? spare : side == 'c' ? spare / 2 : 0);
        const std::string& own = low ? low_ : normal;
        for (char c : t) {
            if (small) {
                if (style == 3 && c != '-') c = static_cast<char>(c - '0' + 18);  // the gold ones
                letter(static_cast<unsigned char>(c | (low && own.empty() && style == 1 ? 128 : 0)), at, top, each, own.empty() ? Rgba{255, 255, 255, 255} : colour(own));
            } else picture(std::string(low ? "anum_" : "num_") + (c == '-' ? "minus" : std::string(1, c)), at, top, each, each);
            at += each;
        }
    }
    void icon(Element& e, const std::string& pic, int size, float u = 1) {
        const int side = static_cast<int>(static_cast<float>(size) * scale(e));
        int x = 0, y = 0;
        if (put(e, side, side, x, y) && !pic.empty()) picture(pic, static_cast<float>(x), static_cast<float>(y), static_cast<float>(size) * scale(e) * u, static_cast<float>(size) * scale(e));
    }
    void line(Element& e, const std::string& t, bool brown = false) {
        int x = 0, y = 0;
        if (put(e, static_cast<int>(static_cast<float>(letters(t) * 8) * scale(e)), static_cast<int>(8 * scale(e)), x, y)) text(t, static_cast<float>(x), static_cast<float>(y), scale(e), brown);
    }
    void bar(const Element& e, int x, int y, double value, double most, const char* colourKey) {
        const int w = whole(e, "width"), h = whole(e, "height"), dir = whole(e, "direction");
        const float part = static_cast<float>(std::round(std::abs((dir >= 2 ? h : w) * std::min(value, most) / most)));
        const float left = static_cast<float>(x), up = static_cast<float>(y), fw = static_cast<float>(w), fh = static_cast<float>(h);
        const Rgba c = colour(str(e, colourKey));
        if (dir == 0) fill(left, up, part, fh, c);
        else if (dir == 1) fill(left + fw - part, up, part, fh, c);
        else if (dir == 2) fill(left, up + fh - part, fw, part, c);
        else fill(left, up, fw, part, c);
    }
    void clock(Element& e, const std::string& t) {
        const float k = scale(e);
        const int style = whole(e, "style");
        const bool dots = !s.blink || whole(e, "blink") == 0;
        int x = 0, y = 0;
        if (whole(e, "big")) {
            int w = 0;
            for (const char c : t) w += static_cast<int>((c == ':' ? 16 : 24) * k);
            if (!put(e, w, static_cast<int>(24 * k), x, y)) return;
            float at = static_cast<float>(x);
            for (const char c : t) {
                const float up = static_cast<float>(y);
                if (c >= '0' && c <= '9') picture((style > 0 ? "anum_" : "num_") + std::string(1, c), at, up, 24 * k, 24 * k);
                else if (c == ':') { if (dots) picture("num_colon", at, up, 16 * k, 24 * k); }
                else letter(static_cast<unsigned char>(c | (style > 0 ? 128 : 0)), at, up, 24 * k);
                at += (c == ':' ? 16 : 24) * k;
            }
            return;
        }
        std::string out;
        for (const char c : t) {
            if (c >= '0' && c <= '9') out += static_cast<char>(style == 1 ? c | 128 : style >= 2 ? c - 30 : c);
            else if (c == ':') out += !dots ? ' ' : static_cast<char>(style == 1 || style == 3 ? c | 128 : c);
            else out += c;
        }
        line(e, out);
    }

    static int gunOf(int active) {  // 1 axe to 8 lightning, 0 = none
        for (int k = 0; k < 7; k++)
            if (active == 1 << k) return k + 2;
        return active == 4096 ? 1 : 0;
    }
    int ammoKind() const { return s.items & kShells ? 1 : s.items & kNails ? 2 : s.items & kRockets ? 3 : s.items & kCells ? 4 : 0; }
    bool ammoLow(int kind) const {
        static const char* const kNeed[] = {"tp_need_shells", "tp_need_nails", "tp_need_rockets", "tp_need_cells"};
        return kind > 0 && s.counts[static_cast<size_t>(kind - 1)] <= (wide("hud_tp_need") != 0 ? wide(kNeed[kind - 1]) : 10);
    }
    void gun(Element& e, int n) {
        static const char* const kPic[] = {"shotgun", "sshotgun", "nailgun", "snailgun", "rlaunch", "srlaunch", "lightng"};
        static const char* const kShort[] = {"sg", "bs", "ng", "sn", "gl", "rl", "lg"};
        const size_t i = static_cast<size_t>(n - 2);
        const bool has = s.items & 1 << i, held = s.active == 1 << i;
        const int style = whole(e, "style");
        const float k = scale(e);
        e.hideFrame = whole(e, "frame_hide") && !has;
        int x = 0, y = 0;
        if (style == 2 || style == 4) {
            if (put(e, static_cast<int>(8 * k), static_cast<int>(8 * k), x, y) && has) letter(static_cast<unsigned char>('0' + n + (held == (style == 4) ? 128 : 0)), static_cast<float>(x), static_cast<float>(y), 8 * k);
        } else if (style) {  // ponytail: 5 to 8 (the tp_name colours) drawn as 1 and 3
            if (put(e, static_cast<int>(16 * k), static_cast<int>(8 * k), x, y) && has) text(kShort[i], static_cast<float>(x), static_cast<float>(y), k, held == (style == 3 || style == 6));
        } else {
            const bool full = whole(e, "wide");
            const float w = full ? 48 * k : 24 * k;
            if (!put(e, static_cast<int>(w), static_cast<int>(16 * k), x, y) || !has) return;
            const int flash = s.flash[i];
            picture((flash >= 0 ? "inva" + std::to_string(flash + 1) : held ? "inv2" : "inv") + std::string("_") + kPic[i], static_cast<float>(x), static_cast<float>(y), full && n != 8 ? 24 * k : w, 16 * k);
            if (n == 8 && !full) hud.quads.back().uv[2] = 0.5f;  // its picture is twice as wide
        }
    }
    void ammo(Element& e, int kind) {
        const bool current = kind == 0;
        if (current) kind = ammoKind();
        const bool content = kind || !current || whole(e, "show_always");
        const int style = whole(e, "style"), value = current ? s.ammo : s.counts[static_cast<size_t>(kind - 1)];
        if (style < 2 || style == 3) return number(e, value, style != 3 && ammoLow(kind), content, str(e, "text_color_low"), str(e, "text_color_normal"));
        const float k = scale(e);
        int x = 0, y = 0;
        if (!put(e, static_cast<int>(42 * k), static_cast<int>(11 * k), x, y) || !content) return;
        const float left = static_cast<float>(x), up = static_cast<float>(y);
        if (kind) {  // its piece of the inventory bar
            picture("ibar", left, up, 42 * k, 11 * k);
            const float u = static_cast<float>(3 + (kind - 1) * 48) / 320;
            float* uv = hud.quads.back().uv;
            uv[0] = u; uv[2] = u + 42.f / 320; uv[3] = 11.f / 24;
        }
        std::string t = std::to_string(std::clamp(value, 0, 999));
        for (char& c : t) c = static_cast<char>(c - '0' + 18);
        const char side = str(e, "align").empty() ? 'r' : static_cast<char>(std::tolower(static_cast<unsigned char>(str(e, "align")[0])));
        const float spare = 30 * k - static_cast<float>(t.size()) * 8 * k;
        text(t, left + (side == 'l' ? 0 : side == 'c' ? spare / 2 : spare), up, k);
    }
    void ammoIcon(Element& e, int kind) {
        static const char* const kPic[] = {"sb_shells", "sb_nails", "sb_rocket", "sb_cells"};
        if (!whole(e, "style")) return icon(e, kind ? kPic[kind - 1] : "", 24);
        mark(e, kind ? "snrc"[kind - 1] : 0);
    }
    void mark(Element& e, char c) {
        int x = 0, y = 0;
        if (put(e, static_cast<int>(8 * scale(e)), static_cast<int>(8 * scale(e)), x, y) && c) letter(static_cast<unsigned char>(c | 128), static_cast<float>(x), static_cast<float>(y), 8 * scale(e));
    }

    // SCR_Hud_GetScores: the first of the list and who comes next to compare, ours first with hud_sortrules_includeself 1.
    struct Two { EzHudState::Score a, b; int position = 1; bool swapped = false; };
    Two scores() const {
        const auto& list = s.teamplay ? s.teams : s.players;
        Two r;
        r.a.name = "T"; r.b.name = "E";
        size_t me = 0;
        for (size_t k = 0; k < list.size(); k++) if (list[k].mine) me = k;
        const int self = static_cast<int>(wide("hud_sortrules_includeself"));
        if (!list.empty()) r.a = list[0];
        if (list.size() > 1) {
            r.b = list[self >= 1 && me > 0 ? me : 1];
            r.swapped = self == 1 && me > 0;
        }
        if (r.swapped) std::swap(r.a, r.b);
        for (const auto& t : list) r.position += t.frags > r.a.frags;
        return r;
    }
    void scoreBar(Element& e) {
        const Two t = scores();
        const bool big = whole(e, "style") == 1;
        const std::string back = str(e, big ? "format_reversed_big" : "format_reversed_small");
        const std::string f = funChars(t.swapped && !back.empty() ? back : str(e, big ? "format_big" : "format_small"), false);
        const int diff = t.a.frags - t.b.frags, wideAs = std::clamp(whole(e, "frag_length"), 1, 4);
        if (!big) {
            std::string out;
            const auto padded = [&](int v) { char b[16]; std::snprintf(b, sizeof b, "%*d", wideAs, v); return std::string(b); };
            for (size_t i = 0; i < f.size(); i++) {
                if (f[i] != '%' || i + 1 >= f.size()) { out += f[i]; continue; }
                const char c = f[++i];
                if (c == 'D') { char b[16]; std::snprintf(b, sizeof b, "%+d", diff); out += b; }
                else out += c == 't' ? padded(t.a.frags) : c == 'e' ? padded(t.b.frags) : c == 'd' ? std::to_string(diff) : c == 'p' ? std::to_string(t.position) : c == 'T' ? t.a.name : c == 'E' ? t.b.name : c == '%' ? "%" : std::string("%") + c;
            }
            return line(e, out);
        }
        struct Digit { std::string pic; float w; };
        std::vector<Digit> out;
        const auto add = [&](int v, bool red) { for (const char c : std::to_string(v)) out.push_back({std::string(red ? "anum_" : "num_") + (c == '-' ? "minus" : std::string(1, c)), c == '-' ? 16.f : 24.f}); };
        for (size_t i = 0; i < f.size(); i++) {
            if (f[i] == ':' || f[i] == '/') out.push_back({f[i] == ':' ? "num_colon" : "num_slash", 16});
            else if (f[i] == '-') out.push_back({"num_minus", 16});
            else if (f[i] == ' ') out.push_back({"", 16});
            else if (f[i] == '%' && i + 1 < f.size()) {
                const char c = f[++i];
                if (c == 't' || c == 'T') add(t.a.frags, c == 'T');
                if (c == 'e' || c == 'E') add(t.b.frags, c == 'E');
                if (c == 'd' || c == 'D') add(diff, c == 'D');
                if (c == 'z' || c == 'Z') add(std::abs(diff), (c == 'z') == (diff < 0));
                if (c == 'p') add(t.position, false);
            }
        }
        const float k = scale(e);
        float w = 0;
        for (const Digit& d : out) w += d.w * k;
        int x = 0, y = 0;
        if (!put(e, static_cast<int>(w), static_cast<int>(24 * k), x, y)) return;
        float at = static_cast<float>(x);
        for (const Digit& d : out) {
            const bool minus = d.pic.find("minus") != std::string::npos;
            if (!d.pic.empty()) picture(d.pic, at - (minus ? 4 * k : 0), static_cast<float>(y), minus ? 24 * k : d.w * k, 24 * k);
            at += d.w * k;
        }
    }
    // frags and teamfrags: one cell for each, with names, and with what they hold while a game is watched.
    void fragList(Element& e, std::vector<EzHudState::Score> list, bool teams) {
        const float k = scale(e), cellScale = teams ? 1 : k, unit = 8 * k;  // ezQuake: the scale of teamfrags is of its letters only
        const auto sized = [&](const char* key, int least, int most) { return std::clamp(static_cast<int>(num(e, key) * cellScale), least, most); };
        const int cw = sized("cell_width", teams ? 28 : 0, 128), ch = sized("cell_height", 7, 32), sx = sized("space_x", 0, 128), sy = sized("space_y", 0, 128);
        const int rows = std::clamp(whole(e, "rows"), 1, 32), cols = std::clamp(whole(e, "cols"), 1, 32), vertical = whole(e, "vertical"), style = whole(e, "style"), flips = whole(e, "fliptext");
        if (!teams && s.teamplay && whole(e, "teamsort")) {
            const auto place = [&](const EzHudState::Score& p) { return std::find_if(s.teams.begin(), s.teams.end(), [&](const auto& t) { return t.name == p.team; }) - s.teams.begin(); };
            std::stable_sort(list.begin(), list.end(), [&](const auto& a, const auto& b) { return place(a) < place(b); });
        }
        const int count = static_cast<int>(std::min<size_t>(list.size(), 32)), n = std::max(count, editing ? 1 : 0);
        int across = cols, down = rows;
        if (whole(e, "strip")) {
            if (vertical == 2 && !teams) across = std::clamp(static_cast<int>(s.teams.size()), 1, cols), down = std::min(rows, (n + across - 1) / across);
            else if (vertical) across = std::min((n + rows - 1) / rows, cols), down = std::min(rows, n);
            else down = std::min((n + cols - 1) / cols, rows), across = std::min(cols, n);
        }
        // how many letters the names take
        const bool names = whole(e, "shownames") && !teams, sides = teams ? whole(e, "shownames") : whole(e, "showteams") && s.teamplay, pad = whole(e, "padtext");
        const int most = std::clamp(whole(e, "maxname"), 0, 32);
        const auto cells = [&](bool wanted, auto&& of) {
            int longest = 0;
            for (const auto& p : list) longest = std::max(longest, static_cast<int>(of(p).size()));
            return !wanted ? 0 : teams ? longest + 1 : whole(e, "fixedwidth") ? most + 1 : std::min(most, longest + 1) + 1;
        };
        const int nameCells = cells(names, [](const auto& p) -> const std::string& { return p.name; }), teamCells = cells(sides, [&](const auto& p) -> const std::string& { return teams ? p.name : p.team; });
        const int nameWide = static_cast<int>(static_cast<float>(nameCells) * unit), teamWide = static_cast<int>(static_cast<float>(teamCells) * unit);
        // what they hold
        std::string extra = str(e, "extra_spec_info");
        std::transform(extra.begin(), extra.end(), extra.begin(), [](unsigned char c) { return static_cast<char>(std::toupper(c)); });
        const auto asks = [&](const char* what) { return !teams && s.watching && (extra.find(what) != std::string::npos || extra.find("ALL") != std::string::npos); };
        const bool rl = asks("RL"), lg = asks("LG"), armor = asks("ARMOR"), health = asks("HEALTH"), powers = asks("POWERUP"), words = extra.find("TEXT") != std::string::npos;
        const int launchers = teams && s.watching ? std::clamp(std::atoi(extra.c_str()), 0, 4) : 0;
        const int guns = !(rl || lg || armor || powers) ? 0 : rl && lg ? (words ? 48 : 72) : rl || words ? 24 : 48;
        const int held = teams ? std::array{0, 34, 25, 9, 25}[static_cast<size_t>(launchers)] : (rl || lg || armor || powers || health ? guns + 2 : 0) + (health ? 5 : 0);
        const int step = cw + sx + (names ? nameWide + sx : 0) + (sides ? teamWide + sx : 0) + held + sx;
        const bool plain = !names && !sides && !held;
        const int gap = plain ? cw + sx : step;
        int x0 = 0, y0 = 0;
        if (n < 1 || (!teams && s.teamplay && whole(e, "notintp"))) { put(e, 0, 0, x0, y0); return; }
        if (!put(e, across * gap + sx, down * (ch + sy) + sy, x0, y0)) return;
        const auto shade = [](uint32_t rgb, double a) { return Rgba{static_cast<uint8_t>(rgb >> 16), static_cast<uint8_t>(rgb >> 8), static_cast<uint8_t>(rgb), static_cast<uint8_t>(std::clamp(a, 0.0, 1.0) * 255)}; };
        const Rgba red{127, 0, 0, 255};
        const auto outline = [&](float x, float y, float w, float h) { fill(x, y, w, 1, red); fill(x, y + h - 1, w, 1, red); fill(x, y + 1, 1, h - 2, red); fill(x + w - 1, y + 1, 1, h - 2, red); };
        const float w = static_cast<float>(cw), h = static_cast<float>(ch);
        const int seen = std::min(count, across * down);
        float x = 0, y = 0;
        for (int i = 0; i < seen; i++) {
            size_t who = static_cast<size_t>(i);
            if (!teams && i == seen - 1 && whole(e, "showself_always"))  // the last place is ours if we would be left out
                for (size_t m = who; m < list.size(); m++) if (list[m].mine) who = m;
            const auto& p = list[who];
            const int column = vertical ? i / down : i % across, row = vertical ? i % down : i / across;
            if (vertical || !column) x = static_cast<float>(x0 + sx + column * gap);
            y = static_cast<float>(y0 + sy + row * (ch + sy));
            const float left = x, middle = y + (h - unit) / 2;
            const bool first = flips == 1 || (flips == 2 && column % 2 == 0) || (flips == 3 && column % 2 == 1);  // the name before the number
            if (!plain && style >= 4 && style <= 8) {
                const float bw = w + static_cast<float>(sx + (names ? nameWide + sx : 0) + (sides ? teamWide + sx : 0) + held), by = y - static_cast<float>(sy / 2), bh = h + static_cast<float>(sy);
                fill(left - 1, by, bw, bh, shade(style >= 7 ? 0x7f0000 : p.bottom, p.mine ? 0.7 : style % 2 ? 0.3 : 0));
                if (p.mine && style <= 6) outline(left - 1, by - 1, bw + 1, bh + 2);
            }
            const auto write = [&](const std::string& t, int room, int wide) {
                const int shown = std::min(letters(t), std::max(room - 1, 0));
                text(t, x + (pad && first ? static_cast<float>(wide) - static_cast<float>(shown) * unit : 0), middle, k, false, {255, 255, 255, 255}, std::max(shown, 1));
                x += (pad ? static_cast<float>(wide) : static_cast<float>(shown) * unit) + static_cast<float>(sx);
            };
            const auto called = [&] {
                const std::string& side = teams ? p.name : p.team;
                if (first && names) write(p.name, nameCells, nameWide);
                if (sides) write(side, teamCells, teamWide);
                if (!first && names) write(p.name, nameCells, nameWide);
            };
            const auto holds = [&] {
                if (!held) return;
                if (teams) {
                    const std::string many = std::to_string(p.launchers);
                    const float up = y + h / 2 - 4;
                    if (p.launchers && launchers == 4) text("&ce00RL&cfff" + many, x, up, 1);
                    else if (p.launchers) {
                        if (launchers != 3) picture("inv_rlaunch", x + (launchers == 1 ? 9.f : 0.f), y + h / 2 - 8, 24, 16);
                        text(many, x + (launchers == 2 ? 11.f : 0.f), up, 1);
                    }
                    x += static_cast<float>(held);
                    return;
                }
                const auto life = [&] {
                    if (!health) return;
                    const float hp = static_cast<float>(std::clamp(p.health, 0, 250));
                    const auto bar = [&](float part, Rgba c) { const float tall = std::min(std::ceil(h * part), h); if (part > 0) fill(x, y + h - tall, 3, tall, c); };
                    bar(std::min(hp, 100.f) / 100, {190, 40, 30, 255});
                    bar((hp - 100) / 100, {255, 140, 40, 255});
                    bar((hp - 200) / 100, {255, 230, 90, 255});
                    x += 5;
                };
                if (first) life();
                const float up = y + h / 2;
                if (armor && p.items & (8192 | 16384 | 32768)) {
                    const int kind = p.items & 32768 ? 2 : p.items & 16384 ? 1 : 0;
                    const float tall = std::round(h * std::clamp(static_cast<float>(p.armor) / std::array{100.f, 150.f, 200.f}[static_cast<size_t>(kind)], 0.f, 1.f));
                    fill(x, y + h - tall, static_cast<float>(guns), tall, shade(std::array{0x30c030u, 0xf0d020u, 0xe03020u}[static_cast<size_t>(kind)], 0.3));
                }
                if (p.health > 0 && rl && p.items & 32) { if (words) text("RL", x + 4, up - 4, 1); else picture("inv_rlaunch", x, up - 8, 24, 16); }
                if (p.health > 0 && lg && p.items & 64) {
                    const float at = x + (words ? (rl ? 28.f : 4.f) : rl ? 48.f : 0.f);
                    if (words) text("LG", at, up - 4, 1);
                    else hud.quads.push_back({"inv_lightng", at, up - 8, 24, 16, {0, 0, 0.5f, 1}, faded({255, 255, 255, 255}), {}});  // its picture is twice as wide
                }
                if (powers) {
                    const std::string t = std::string(p.items & 4194304 ? "&c0ffQ" : "") + (p.items & 1048576 ? "&cf00P" : "") + (p.items & 524288 ? "&cff0R" : "");
                    text(t, x + static_cast<float>(guns) / 2 - static_cast<float>(letters(t)) * 4, y, 1);
                }
                x += static_cast<float>(guns + 2);
                if (!first) life();
            };
            if (first) called(); else holds();
            const double alphaOf = num(e, "colors_alpha");
            fill(x, y, w, std::floor(h / 2), shade(p.top, alphaOf));
            fill(x, y + std::floor(h / 2), w, h - std::floor(h / 2), shade(p.bottom, alphaOf));
            const std::string t = std::to_string(p.frags);
            const float big = static_cast<float>(std::clamp(num(e, "bignum"), 0.0, 10.0)), digit = big > 0 ? std::round(24 * big) : unit;
            const float at = x + std::max((w - static_cast<float>(t.size()) * digit) / 2, big > 0 ? 0.f : -1e4f), mid = y + (h - digit) / 2;
            if (!teams && whole(e, "hidefrags")) {}
            else if (big > 0) for (size_t c = 0; c < t.size(); c++) picture(std::string("num_") + (t[c] == '-' ? "minus" : std::string(1, t[c])), at + static_cast<float>(c) * digit, std::max(mid, y), digit, digit);
            else text(t, at, mid, k);
            if (p.mine && cw) {
                if (style == 1) letter(13, x - unit / 2, middle, unit);
                else if (style == 2) outline(x, y - 1, w, h + 2);
                else if (style != 3) { const float in = cw >= 32 ? 0.f : 1.f; letter(16, x - 2 - 2 * in, middle, unit); letter(17, x + w - unit + 1 + in, middle, unit); }
            }
            x += static_cast<float>(cw + sx);
            if (first) holds(); else called();
            if (!vertical && !plain) x += static_cast<float>(sx);
        }
    }

    // SCR_HudDrawTeamInfoPlayer. mate null = only the width.
    int mateRow(const Element& e, const EzHudState::Mate* m, int x0, int y0, int nameCells) {
        const float k = scale(e), cell = 8 * k, y = static_cast<float>(y0);
        const std::string f = funChars(str(e, "layout"), false);
        const int place = std::clamp(whole(e, "loc_width"), 0, 100);
        const bool dead = m && m->health <= 0;
        const double by = dead ? 0.25 : 1;
        const int guns = m ? m->items : 0;
        int best = 0;
        for (const int i : {6, 5, 4, 3, 2, 1, 0}) if (!best && guns & 1 << i) best = i + 2;
        const int shots = !m ? 0 : m->counts[best == 8 ? 3 : best >= 6 ? 2 : best >= 4 ? 1 : 0];
        float x = static_cast<float>(x0);
        const auto show = [&](const std::string& t, int cells, bool right) { if (m) aligned(t, x, y, k, cells, right, by); x += static_cast<float>(cells) * cell; };
        static const char* const kPic[] = {"inv2_shotgun", "inv2_sshotgun", "inv2_nailgun", "inv2_snailgun", "inv2_rlaunch", "inv2_srlaunch", "inv2_lightng"};
        static const char* const kShort[] = {"sg", "ssg", "ng", "sng", "gl", "rl", "lg"};
        for (size_t i = 0; i < f.size(); i++) {
            if (f[i] != '%' || i + 1 >= f.size()) {
                if (m) letter(static_cast<unsigned char>(f[i]), x, y, cell);
                x += cell;
                continue;
            }
            const char c = f[++i];
            switch (c) {
            case 'n': show(m ? m->name : "", nameCells, true); break;
            case 'l': show(!m ? "" : dead ? "dead" : m->place.empty() ? "unknown" : m->place, place, true); break;
            case 'h': case 'H': show(!m ? "" : dead ? "--" : (m->health < whole(e, "low_health") ? "&cf00" : m->health > 100 ? "&c" + hud.other_["scr_teaminfo_mega_color"] : "") + std::to_string(m->health), 3, c == 'h'); break;
            case 'a': case 'A': {
                const int style = whole(e, "armor_style"), kind = guns & kRed ? 3 : guns & kYellow ? 2 : guns & kGreen ? 1 : 0;
                if (style == 1 || style == 4) {
                    if (m && kind && style == 1) picture("sb_armor" + std::to_string(kind), x, y, cell, cell, by);
                    if (m && kind && style == 4) letter(static_cast<unsigned char>(" gyr"[kind]), x, y, cell);
                    x += cell;
                }
                static const char* const kCode[] = {"", "&c0f0", "&cff0", "&cf00"};
                show(!m ? "" : dead ? "--" : (style == 3 ? kCode[kind] : "") + std::to_string(m->armor), 3, c == 'a');
                break;
            }
            case 'w': case 'W':
                if (whole(e, "weapon_style") == 1) show(!m || !best || dead ? "--" : (guns & 96) == 96 ? "rlg" : kShort[best - 2], 3, c == 'W');
                else {
                    if (m && best && !dead) { picture(kPic[best - 2], x, y, 12 * k, 8 * k, by); if (best == 8) hud.quads.back().uv[2] = 0.5f; }
                    x += 2 * cell;
                }
                if (whole(e, "show_ammo")) show(m && !dead ? ":" + std::to_string(shots) : "", 4, false);
                break;
            case 'k': case 'K': show(m ? std::to_string(shots) : "", 3, false); break;
            case 'r': case 'R': x += 2 * cell; break;
            case 'p':
                for (const auto& [bit, pic, face, code] : {std::tuple{kQuad, "sb_quad", "face_quad", "&c03fQ"}, {kPent, "sb_invuln", "face_invul2", "&cf00P"}, {kRing, "sb_invis", "face_invis", "&cff0R"}}) {
                    if (guns & bit) {
                        if (whole(e, "powerup_style") == 3) text(code, x, y, k);
                        else picture(whole(e, "powerup_style") == 2 ? face : pic, x, y, cell, cell);
                    }
                    x += cell;
                }
                break;
            case 'c':
                if (guns & (131072 | 262144)) picture(guns & 131072 ? "sb_key1" : "sb_key2", x, y, cell, cell);
                x += cell;
                break;
            default: show(c == '%' ? "%" : std::string("%") + c, c == '%' ? 1 : 2, false);
            }
        }
        return static_cast<int>(x) - x0;
    }
    void teamInfo(Element& e) {
        std::vector<const EzHudState::Mate*> list;
        const bool enemies = s.demo && whole(e, "show_enemies"), heads = enemies && whole(e, "show_headers");
        size_t longest = 0;
        for (const auto& m : s.mates) {
            if ((m.enemy && !enemies) || (m.self && !whole(e, "show_self"))) continue;
            list.push_back(&m);
            longest = std::max(longest, m.name.size());
        }
        if (enemies) std::stable_sort(list.begin(), list.end(), [](const auto* a, const auto* b) { return !a->enemy && b->enemy; });
        if ((list.empty() || !s.teamplay) && !editing) return;
        const int cells = static_cast<int>(std::min<size_t>(longest, static_cast<size_t>(std::max(whole(e, "name_width"), 0)))), row = static_cast<int>(8 * scale(e));
        const int teams = heads ? (list.empty() ? 0 : list.front()->enemy == list.back()->enemy ? 1 : 2) : 0;
        int x = 0, y = 0;
        if (!put(e, mateRow(e, nullptr, 0, 0, cells), row * (std::max(static_cast<int>(list.size()), 1) + teams), x, y)) return;
        std::string last;
        for (const auto* m : list) {
            if (heads && (m->team != last || m == list.front())) {
                last = m->team;
                text(m->team, static_cast<float>(x), static_cast<float>(y), scale(e), true);
                y += row;
            }
            mateRow(e, m, x, y, cells);
            y += row;
        }
    }

    void lines(Element& e, const std::vector<std::string>& list) {
        if (list.empty()) return;
        int x, y, cols = 0;
        for (const auto& t : list) cols = std::max(cols, letters(t));
        const float cell = 8 * scale(e);
        if (!put(e, static_cast<int>(cols * cell), static_cast<int>(list.size() * cell), x, y)) return;
        float up = static_cast<float>(y);
        for (const auto& t : list) {
            text(t, x + (whole(e, "align_right") ? cols - letters(t) : 0) * cell, up, scale(e));
            up += cell;
        }
    }
    void radar(Element& e) {
        if ((!s.demo && !s.spectator) || s.radar.empty()) return;
        const auto dim = [&](const char* key, int span) {
            const int size = whole(e, key);
            return std::clamp(str(e, key).ends_with('%') ? span * std::clamp(size, 0, 100) / 100 : size, 10, 4096);
        };
        int x, y;
        const int w = dim("width", s.width), h = dim("height", s.height);
        if (!put(e, w, h, x, y)) return;
        fill(x, y, w, h, {0, 0, 0, static_cast<uint8_t>(255 * std::clamp(num(e, "opacity"), 0.0, 1.0))});
        // Keep both axes at the same scale, with room for the marker on each edge.
        const auto [left, right] = std::minmax_element(s.radar.begin(), s.radar.end(), [](auto a, auto b) { return a.x < b.x; });
        const auto [low, high] = std::minmax_element(s.radar.begin(), s.radar.end(), [](auto a, auto b) { return a.y < b.y; });
        const float unit = std::min((w - 8) / std::max(1.f, right->x - left->x), (h - 8) / std::max(1.f, high->y - low->y));
        for (const auto& p : s.radar) {
            const float cx = x + w * .5f + (p.x - (left->x + right->x) * .5f) * unit;
            const float cy = y + h * .5f - (p.y - (low->y + high->y) * .5f) * unit;
            if (p.self) fill(cx - 4, cy - 4, 8, 8, {255, 255, 255, 255});
            fill(cx - 2, cy - 2, 4, 4, {static_cast<uint8_t>(p.colour >> 16), static_cast<uint8_t>(p.colour >> 8), static_cast<uint8_t>(p.colour), 255});
        }
    }
    // One bar for two sides; text: the part of each, in numbers, where it fits.
    void holdBar(float x, float y, float w, float h, int share, double opacity, bool upright, bool numbers, float size) {
        const auto of = [&](size_t k) { const uint32_t c = s.holdColours[k]; return Rgba{static_cast<uint8_t>(c >> 16), static_cast<uint8_t>(c >> 8), static_cast<uint8_t>(c), static_cast<uint8_t>(255 * std::clamp(opacity, 0.0, 1.0))}; };
        if (share < 0) { fill(x, y, w, h, {0, 0, 0, static_cast<uint8_t>(127 * std::clamp(opacity, 0.0, 1.0))}); return; }
        const float part = std::round((upright ? h : w) * static_cast<float>(share) / 100);
        if (upright) fill(x, y, w, part, of(0)), fill(x, y + part, w, h - part, of(1));
        else fill(x, y, part, h, of(0)), fill(x + part, y, w - part, h, of(1));
        for (size_t k = 0; numbers && k < 2; k++) {
            const std::string t = std::to_string(k ? 100 - share : share) + "%";
            const float room = k ? (upright ? h : w) - part : part, tw = static_cast<float>(t.size()) * 8 * size, th = 8 * size;
            if (room < (upright ? th : tw) || (upright ? w : h) < (upright ? tw : th)) continue;
            const float middle = (k ? part : 0) + room / 2;
            text(t, upright ? x + (w - tw) / 2 : x + middle - tw / 2, upright ? y + middle - th / 2 : y + (h - th) / 2, size);
        }
    }
    void body(Element& e) {  // the draw function of each element; those that place nothing take their children with them
        const std::string& n = e.name;
        const bool alive = s.health > 0, pent = s.items & kPent;
        int x = 0, y = 0;
        if (n.rfind("group", 0) == 0) { put(e, std::max(whole(e, "width"), 1), std::max(whole(e, "height"), 1), x, y); return; }
        if (n == "clock") {
            static const char* const kFormat[] = {"%H:%M:%S", "%I:%M %p", "%I:%M:%S %p", "%H:%M"};
            const int what = whole(e, "content");
            const std::time_t t = static_cast<std::time_t>(s.clock);
            char b[32] = "";
            if (const std::tm* now = std::localtime(&t)) std::strftime(b, sizeof b, kFormat[std::clamp(whole(e, "format"), 0, 3)], now);
            return clock(e, what == 1 ? minutes(s.uptime) : what == 2 ? "00:" + minutes(s.connected) : b);
        }
        if (n == "gameclock") {
            const int limit = whole(e, "countdown") ? s.timeLimit + 1 : 0;
            return clock(e, minutes(s.standby ? limit : std::abs(limit - s.gameTime + whole(e, "offset"))));
        }
        if (n == "democlock") { if (s.demoTime >= 0 || editing) clock(e, minutes(std::max(s.demoTime, 0))); else put(e, 0, 0, x, y); return; }
        if (n == "fps") {
            char b[48];
            if (whole(e, "show_min")) std::snprintf(b, sizeof b, "%3d\x0f%3d", s.minFps, s.fps);
            else std::snprintf(b, sizeof b, "%3d", s.fps);
            const int style = whole(e, "style"), drop = whole(e, "drop");
            const std::string t = std::string(b) + (whole(e, "title") ? " fps" : "");
            return line(e, style >= 2 && s.fps > drop && !editing ? std::string(t.size(), ' ') : t, style == 1 || style == 3);
        }
        if (n == "ping") {
            char dev[24];
            std::snprintf(dev, sizeof dev, " (%d.%d)", s.jitter / 10, s.jitter % 10);
            const std::string t = std::string(whole(e, "blink") ? s.blink ? "\x8f" : " " : "") + (whole(e, "show_min") ? std::to_string(s.minPing) + "\x0f" : "") + std::to_string(s.ping) +
                                  (whole(e, "show_max") ? "\x0f" + std::to_string(s.maxPing) : "") + " ms" + (whole(e, "show_dev") ? dev : "") + (whole(e, "show_pl") ? " \x8f " + std::to_string(s.loss) + "%" : "");
            if (!s.demo || editing) line(e, t, whole(e, "style"));
            return;
        }
        if (n == "net") {
            if (!s.network && !editing) return;
            char b[96];
            std::snprintf(b, sizeof b, "%d/%d/%d ms  +/- %d.%d ms  %d%% loss", s.minPing, s.ping, s.maxPing, s.jitter / 10, s.jitter % 10, s.loss);
            return line(e, b);
        }
        if (n == "speed") {
            const int v = whole(e, "xyz") ? s.speed3d : s.speed;
            if (v < 0 && !editing) return;
            const std::string t = std::to_string(v < 0 ? 320 : v);
            const int tw = letters(t) * 8, w = std::max(tw, whole(e, "width")), h = std::max(8, whole(e, "height"));
            if (!put(e, w, h, x, y)) return;
            alpha *= std::clamp(num(e, "opacity"), 0.0, 1.0);
            fill(x, y, w, h, {0, 0, 0, 128});
            text(t, x + (w - tw) * .5f, y + (h - 8) * .5f, 1);
            return;
        }
        if (n == "itemsclock") {
            if (!s.demo && !s.spectator) return;
            const char* names[] = {"Quad", "Pent", "Ring"};
            std::vector<std::string> rows;
            if (s.dueKnown) {
                // ponytail: styles 3 (pictures), 6 and 7 (bars) come out as 0
                const int style = whole(e, "style");
                for (const auto& d : s.due) {
                    std::string t = style == 5 && !d.pack && !d.place.empty() ? (d.name[0] == '&' ? d.name.substr(0, 5) : "") + d.place + "&r" : d.name;
                    if (style == 4 || style == 5)
                        if (const size_t n = letters(t); n < 9) t.insert(0, 9 - n, ' ');
                    if (d.pack) t += " " + d.place + (d.by.empty() ? "" : " (" + d.by + ")");
                    else if (d.left <= 0) t += " spawn";
                    else t += style == 5 && d.left >= 60 ? " " + minutes(d.left) : (d.left < 10 && whole(e, "timelimit") >= 10 ? "  " : " ") + std::to_string(d.left);
                    if (style == 4 && !d.pack && !d.place.empty()) t += " \x10" + d.place + "\x11";
                    rows.push_back(std::move(t));
                }
                return lines(e, rows);
            }
            for (size_t i = 0; i < s.elapsed.size(); i++)
                if (s.elapsed[i] >= 0) rows.push_back(names[i] + std::string(" +") + minutes(s.elapsed[i]));
            return lines(e, rows);
        }
        if (n == "frametime") {
            char b[48];
            if (whole(e, "show_max")) std::snprintf(b, sizeof b, "%3.1f\x0f%3.1f", s.slowestFrame, s.frameTime);
            else std::snprintf(b, sizeof b, "%3.1f", s.frameTime);
            const int style = whole(e, "style");
            if (style >= 2 && s.slowestFrame < num(e, "spike") && !editing) return;
            return line(e, std::string(b) + (whole(e, "title") ? " ms" : ""), style == 1 || style == 3);
        }
        if (n == "scoreclock") {  // only over the scoreboard and at the end
            if (!s.hidden && !editing) return;
            const std::time_t t = static_cast<std::time_t>(s.clock);
            const std::string& f = str(e, "format");
            char b[128] = "";
            // strftime may do anything with a letter it does not know, and this text comes from a file
            for (size_t i = f.find('%'); i != std::string::npos; i = f.find('%', i + 2))
                if (i + 1 >= f.size() || !std::strchr("aAbBcdHIjmMpSUwWxXyYZ%", f[i + 1])) return;
            if (const std::tm* now = std::localtime(&t)) std::strftime(b, sizeof b, f.c_str(), now);
            if (*b) line(e, b);
            return;
        }
        if (n == "centerprint") {  // 40 letters by 12 lines, as ezQuake keeps for it
            if (s.center.empty()) return;
            const float cell = 8 * scale(e);
            if (!put(e, static_cast<int>(std::ceil(40 * cell)), static_cast<int>(std::ceil(12 * cell)), x, y)) return;
            float up = static_cast<float>(y);
            for (size_t a = 0, z; a <= s.center.size(); a = z + 1, up += cell) {
                z = std::min(s.center.find('\n', a), s.center.size());
                const std::string t = s.center.substr(a, z - a);
                text(t, x + (40 - std::min(letters(t), 40)) * cell * .5f, up, scale(e), false, {255, 255, 255, 255}, 40);
            }
            return;
        }
        if (n == "keys") {
            if (s.keys < 0 && !editing) return;
            const float cell = 8 * scale(e);
            if (!put(e, static_cast<int>(3 * cell), static_cast<int>(2 * cell), x, y)) return;
            for (int i = 0; i < 6; i++)
                text(std::string(1, "x^J<_>"[i]), static_cast<float>(x) + static_cast<float>(i % 3) * cell, static_cast<float>(y) + static_cast<float>(i / 3) * cell, scale(e), s.keys > 0 && s.keys >> i & 1);
            return;
        }
        if (n == "weaponstats" || n == "static_text") {
            const bool fixed = n == "static_text";
            if (!(fixed ? s.demo || s.spectator : s.player) && !editing) return;
            const std::string& side = str(e, "textalign");
            std::vector<std::string> rows{""};
            const std::string t = fixed ? funChars(str(e, "text"), false) : weaponStatsText(funChars(str(e, "format"), false), s.weapons);
            if (t.empty() && !editing) return;
            for (const char c : t) if (c == '\n' || c == '\r') rows.emplace_back(); else rows.back() += c;
            int cols = 0;
            for (const auto& r : rows) cols = std::max(cols, letters(r));
            const float cell = 8 * scale(e);
            if (!put(e, static_cast<int>(static_cast<float>(cols) * cell), static_cast<int>(static_cast<float>(rows.size()) * cell), x, y)) return;
            float up = static_cast<float>(y);
            for (const auto& r : rows) {
                const float room = static_cast<float>(cols - letters(r)) * cell;
                text(r, static_cast<float>(x) + (side == "right" ? room : side == "center" ? room * .5f : 0), up, scale(e));
                up += cell;
            }
            return;
        }
        if (n == "mapvote") {
            if (s.mapVote.empty()) return;
            return lines(e, {"map vote for " + s.mapVote, "use /agree to vote"});
        }
        if (n == "ownfrags") { if (!s.ownFrag.empty()) line(e, s.ownFrag); return; }
        if (n == "tracker") return lines(e, s.tracker);
        if (n == "notify") {
            const size_t cols = static_cast<size_t>(std::clamp(whole(e, "cols"), 1, 256));
            const size_t rows = static_cast<size_t>(std::clamp(whole(e, "rows"), 1, 32));
            std::vector<std::string> out;
            for (const auto& t : s.notify) {
                size_t start = 0, count = 0;
                for (size_t i = 0; i < t.size(); i++) {
                    if (colourCode(t, i)) i += 4;
                    else if (colourEnd(t, i)) i++;
                    else if (++count == cols) {
                        out.push_back(t.substr(start, i + 1 - start));
                        start = i + 1;
                        count = 0;
                    }
                }
                if (count) out.push_back(t.substr(start));
            }
            if (out.size() > rows) out.erase(out.begin(), out.end() - rows);
            return lines(e, out);
        }
        if (n == "radar") return radar(e);
        if (n == "teamholdbar" || n == "teamholdinfo") {
            if (s.hold.empty() || (whole(e, "onlytp") && !s.teamplay && !editing)) { put(e, 0, 0, x, y); return; }
            const int w = std::clamp(whole(e, "width"), 1, 4096), h = std::clamp(whole(e, "height"), 1, 4096);
            const double opacity = num(e, "opacity");
            if (n == "teamholdbar") {
                if (put(e, w, h, x, y)) holdBar(x, y, w, h, s.hold[0].share, opacity, whole(e, "vertical"), whole(e, "show_text"), scale(e));
                return;
            }
            const float line = 8 * scale(e);
            size_t longest = 0;
            for (const auto& i : s.hold) longest = std::max(longest, i.name.size());
            const float names = static_cast<float>(longest + 1) * line;
            if (!put(e, w, std::max(static_cast<int>(line * static_cast<float>(s.hold.size() - 1)), 1), x, y)) return;
            float up = static_cast<float>(y);
            for (size_t k = 1; k < s.hold.size(); k++, up += line) {
                const auto& i = s.hold[k];
                text("&cff0" + i.name, static_cast<float>(x), up, scale(e));
                if (whole(e, "style")) holdBar(x + names, up + line / 8, std::max(w - names, 1.f), line * .75f, i.share, opacity, false, false, scale(e));
                else if (i.share >= 0 && i.share != 50) text(s.holdNames[i.share < 50], x + names, up, scale(e));
            }
            return;
        }
        if (n == "netproblem") { if (s.netProblem || editing) icon(e, "net", 32); return; }
        if (n == "tracking") {
            std::string t;
            const std::string& f = str(e, "format");
            for (size_t i = 0; i < f.size(); i++) {
                if (f[i] == '%' && i + 1 < f.size() && (f[i + 1] == 'n' || f[i + 1] == 't')) t += f[++i] == 'n' ? s.name : s.teamplay ? s.team : "";
                else t += f[i];
            }
            return line(e, s.tracking || editing ? t : std::string(t.size(), ' '));
        }
        if (n == "score_bar") return scoreBar(e);
        if (n.rfind("score_", 0) == 0) {
            const Two t = scores();
            const int v = n == "score_team" ? t.a.frags : n == "score_enemy" ? t.b.frags : n == "score_difference" ? t.a.frags - t.b.frags : t.position, c = whole(e, "colorize");
            return number(e, v, c && (c > 1 || (n == "score_position" ? v != 1 : v < 0)));
        }
        if (n == "frags") return fragList(e, s.players, false);
        if (n == "teamfrags") { if (s.teamplay || editing) fragList(e, s.teams, true); else put(e, 0, 0, x, y); return; }
        if (n == "teaminfo") { if (s.ourTeam && !editing) put(e, 0, 0, x, y); else teamInfo(e); return; }
        if (!s.player) return;  // the rest is the inventory of somebody
        if (n == "health") return number(e, std::max(s.health, 0), s.health <= (wide("hud_tp_need") != 0 ? wide("tp_need_health") : 25));
        if (n == "armor") {
            const int kind = s.items & kGreen ? 1 : s.items & kYellow ? 2 : s.items & kRed ? 3 : 0;
            static const char* const kNeed[] = {"", "tp_need_ga", "tp_need_ya", "tp_need_ra"};
            const bool shield = alive && pent && whole(e, "pent_666");
            const int v = !alive ? 0 : shield ? 666 : s.armor;
            if (!v && whole(e, "hidezero") && !editing) return;
            const bool low = !alive || shield || (wide("hud_tp_need") != 0 && kind && v > 0 ? v <= wide(kNeed[kind]) : v <= 25);
            const std::string own = kind ? std::string("text_color_") + " gyr"[kind] + "a_" : "";
            return number(e, v, low, true, str(e, kind ? own + "low" : "text_color_none"), str(e, kind ? own + "normal" : "text_color_none"));
        }
        if (n == "iarmor") {
            if (whole(e, "style")) return mark(e, pent ? '@' : s.items & kRed ? 'r' : s.items & kYellow ? 'y' : s.items & kGreen ? 'g' : 0);
            return icon(e, pent ? "disc" : s.items & kRed ? "sb_armor3" : s.items & kYellow ? "sb_armor2" : s.items & kGreen ? "sb_armor1" : "", 24);
        }
        if (n == "bar_health") {
            if (!put(e, whole(e, "width"), whole(e, "height"), x, y)) return;
            const int h = s.health;
            if (h > 250) return bar(e, x, y, 1, 1, "color_unnatural");
            bar(e, x, y, 1, 1, h > 100 ? "color_normal" : "color_nohealth");
            if (h > 200) { bar(e, x, y, 1, 1, "color_mega"); bar(e, x, y, h - 200, 100, "color_twomega"); }
            else if (h > 100) bar(e, x, y, h - 100, 100, "color_mega");
            else if (h > 0) bar(e, x, y, h, 100, "color_normal");
            return;
        }
        if (n == "bar_armor") {
            if (!put(e, whole(e, "width"), whole(e, "height"), x, y)) return;
            if (pent && alive) return bar(e, x, y, 1, 1, "color_unnatural");
            const bool over = alive && s.items & kGreen && s.armor > 100;
            bar(e, x, y, 1, 1, over ? "color_ga" : "color_noarmor");
            if (!alive) return;
            if (s.items & kRed) bar(e, x, y, s.armor, 200, "color_ra");
            else if (s.items & kYellow) bar(e, x, y, s.armor, 150, "color_ya");
            else if (s.items & kGreen) bar(e, x, y, over ? s.armor - 100 : s.armor, 100, over ? "color_ga_over" : "color_ga");
            return;
        }
        if (n == "healthdamage" || n == "armordamage") {
            const bool life = n == "healthdamage";
            const int fade = editing ? 16 : life ? s.healthFade : s.armorFade;
            if (!fade) return;
            alpha *= fade / 16.0;
            return number(e, life ? s.lostHealth : s.lostArmor, true);
        }
        if (n == "face") {
            const int part = s.health >= 100 ? 4 : std::max(s.health, 0) / 20;
            return icon(e, pent && s.items & kRing ? "face_inv2" : s.items & kQuad ? "face_quad" : s.items & kRing ? "face_invis" : pent ? "face_invul2" : (s.pain ? "face_p" : "face") + std::to_string(5 - part), 24);
        }
        if (n == "gun") { if (const int g = gunOf(s.active); g > 1) gun(e, g); return; }
        if (n.rfind("gun", 0) == 0) return gun(e, n[3] - '0');
        if (n.rfind("ammo", 0) == 0) return ammo(e, n.size() > 4 ? n[4] - '0' : 0);
        if (n.rfind("iammo", 0) == 0) return ammoIcon(e, n.size() > 5 ? n[5] - '0' : ammoKind());
        if (n.rfind("sigil", 0) == 0) {
            const int k = n[5] - '1';
            const bool has = static_cast<unsigned>(s.items) & 1u << (28 + k);
            if (whole(e, "style") == 1) return mark(e, has ? static_cast<char>('1' + k) : 0);
            if (put(e, static_cast<int>(8 * scale(e)), static_cast<int>(16 * scale(e)), x, y) && has) picture("sb_sigil" + std::to_string(k + 1), static_cast<float>(x), static_cast<float>(y), 8 * scale(e), 16 * scale(e));
            return;
        }
        static const struct { const char* name; const char* pic; char mark; } kItems[] = {{"key1", "sb_key1", '1'}, {"key2", "sb_key2", '2'}, {"ring", "sb_invis", 'r'}, {"pent", "sb_invuln", 'p'}, {"suit", "sb_suit", 's'}, {"quad", "sb_quad", 'q'}};
        for (int k = 0; k < 6; k++)
            if (n == kItems[k].name) {
                const bool has = s.items & 1 << (17 + k);
                if (!whole(e, "style")) icon(e, has ? kItems[k].pic : "", 16);
                else mark(e, has ? kItems[k].mark : 0);
            }
    }
    void object(Element& e) {
        if (e.tried) return;
        e.tried = true;
        if (str(e, "show") == "0" || str(e, "show") == "2") return;  // 2 = only when playing alone, 3 = only against others
        if (Element* on = parent(e)) {
            object(*on);
            if (!on->drawn) return;
        }
        alpha = std::clamp(num(e, "item_opacity"), 0.0, 1.0);
        body(e);
    }
};

void EzHud::build(const EzHudState& state, bool editing) {
    quads.clear();
    boxes.clear();
    EzHudState sample = state;
    if (editing) {  // something in every element
        sample.spectator = true;
        if (sample.elapsed[0] < 0) sample.elapsed[0] = 8;
        if (sample.due.empty()) sample.dueKnown = false;
        if (sample.ownFrag.empty()) sample.ownFrag = "player > other";
        if (sample.center.empty()) sample.center = "Center message";
        if (sample.mapVote.empty()) sample.mapVote = "dm3";
        if (sample.tracker.empty()) sample.tracker = {"player [rl] other"};
        if (sample.notify.empty()) sample.notify = {"Message"};
        if (sample.hold.empty()) sample.hold = {{"", 60}, {"QUAD", 100}, {"RA", 30}, {"RL", -1}}, sample.holdNames = {"red", "blue"}, sample.holdColours = {0xd33f3f, 0x3f5fd3};
        if (sample.radar.empty()) sample.radar = {{-1, 1, 0xd33f3f, true}, {1, -1, 0x3f5fd3, false}};
        if (!sample.player || sample.health <= 0) sample.player = true, sample.health = 100, sample.armor = 150, sample.items = kYellow | kRockets, sample.active = 32, sample.ammo = 25, sample.counts = {50, 80, 25, 60};
        sample.items |= 127 | 131072 | 262144 | kRing | kPent | kQuad | 2097152;
        sample.items &= ~(kRing | kPent | kQuad) | state.items;
        if (!sample.lostHealth) sample.lostHealth = 25;
        if (!sample.lostArmor) sample.lostArmor = 50;
        if (sample.name.empty()) sample.name = "player";
        if (sample.mates.empty()) sample.mates = {{"mate", "red", "ra", kRed | 32, 100, 200, {25, 0, 30, 0}, false, false}, {"other", "red", "quad", kYellow | 64, 40, 90, {10, 0, 0, 50}, false, false}};
        if (sample.teams.empty()) sample.teams = {{"red", 20, true, 0xd33f3f, 0xd33f3f}, {"blue", 15, false, 0x3f5fd3, 0x3f5fd3}};
        if (sample.players.empty()) sample.players = {{"player", 20, true, 0xd33f3f, 0xd33f3f}, {"other", 15, false, 0x3f5fd3, 0x3f5fd3}};
    }
    for (Element& e : elements_) e.tried = e.drawn = e.hideFrame = false;
    Painter p{*this, sample, editing};
    for (Element& e : elements_)
        if (!state.hidden || editing || e.name == "scoreclock") p.object(e);  // the scoreboard is up: only its clock
}

// The editor

static std::string tidy(double v) {
    char b[32];
    std::snprintf(b, sizeof b, "%.2f", v);
    std::string s = b;
    while (s.back() == '0') s.pop_back();
    if (s.back() == '.') s.pop_back();
    return s == "-0" ? "0" : s;
}
static std::string name(const std::string& e, const char* key) { return "hud_" + e + "_" + key; }

std::string HudEdit::at(const EzHud& hud, float x, float y) const {
    const HudBox* best = nullptr;  // the smallest: groups are under what hangs on them
    for (const HudBox& b : hud.boxes) {
        const float room = b.w < 8 || b.h < 8 ? 3.f : 0.f;
        if (x < static_cast<float>(b.x) - room || y < static_cast<float>(b.y) - room || x >= static_cast<float>(b.x + b.w) + room || y >= static_cast<float>(b.y + b.h) + room) continue;
        if (!best || b.w * b.h <= best->w * best->h) best = &b;
    }
    return best ? best->name : "";
}

std::vector<HudEdit::Change> HudEdit::press(const EzHud& hud, float x, float y) {
    const std::string hit = at(hud, x, y);
    if (placing) {
        placing = false;
        const auto hangsOn = [&](std::string e) {  // e is the selected one or hangs on it: that would be a circle
            for (int k = 0; k < 64 && !e.empty(); k++) {
                if (e == selected) return true;
                e = hud.value(e, "place");
                if (!e.empty() && e[0] == '@') e.erase(0, 1);
            }
            return false;
        };
        const HudBox *me = hud.box(selected), *to = hud.box(hit);
        if (!me || hangsOn(hit)) return {};
        return {{name(selected, "place"), hit.empty() ? "screen" : "@" + hit}, {name(selected, "align_x"), "left"}, {name(selected, "align_y"), "top"},
                {name(selected, "pos_x"), std::to_string(me->x - (to ? to->x : 0))}, {name(selected, "pos_y"), std::to_string(me->y - (to ? to->y : 0))}};  // it stays where it is
    }
    selected = hit;
    dragging_ = !hit.empty();
    fromX_ = x; fromY_ = y;
    startX_ = qw::numberOf(hud.value(hit, "pos_x").c_str());
    startY_ = qw::numberOf(hud.value(hit, "pos_y").c_str());
    return {};
}

std::vector<HudEdit::Change> HudEdit::drag(const EzHud& hud, float x, float y) {
    if (!dragging_ || !hud.box(selected)) return {};
    const std::string px = tidy(startX_ + std::round(x - fromX_)), py = tidy(startY_ + std::round(y - fromY_));
    if (px == hud.value(selected, "pos_x") && py == hud.value(selected, "pos_y")) return {};
    return {{name(selected, "pos_x"), px}, {name(selected, "pos_y"), py}};
}

std::vector<HudEdit::Change> HudEdit::wheel(const EzHud& hud, float dy, bool other) const {
    if (const std::string s = hud.value(selected, "scale"); !s.empty()) return {{name(selected, "scale"), tidy(std::clamp(qw::numberOf(s.c_str()) + (dy > 0 ? 0.1 : -0.1), 0.2, 10.0))}};
    const char* key = other ? "height" : "width";
    if (const std::string s = hud.value(selected, key); !s.empty()) {
        const bool percent = s.ends_with('%');
        return {{name(selected, key), tidy(std::clamp(qw::numberOf(s.c_str()) + (dy > 0 ? 2 : -2), 2.0, percent ? 100.0 : 2000.0)) + (percent ? "%" : "")}};
    }
    return {};
}

std::vector<HudEdit::Change> HudEdit::key(const EzHud& hud, const std::string& what) {
    if (selected.empty()) return {};
    const auto move = [&](const char* key, int by) { return std::vector<Change>{{name(selected, key), tidy(qw::numberOf(hud.value(selected, key).c_str()) + by)}}; };
    if (what == "left" || what == "right") return move("pos_x", what == "left" ? -1 : 1);
    if (what == "up" || what == "down") return move("pos_y", what == "up" ? -1 : 1);
    if (what == "hide" || what == "show") return {{name(selected, "show"), what == "show" ? "1" : "0"}};
    if (what == "place") { placing = !placing; return {}; }
    if (what == "reset") {
        std::vector<Change> out;
        const std::string head = "hud_" + selected + "_";
        for (const auto& [k, v] : hudDefaults())
            if (k.rfind(head, 0) == 0) out.push_back({k, k == head + "show" ? "1" : v});
        return out;
    }
    const auto next = [&](const char* key, std::vector<std::string> list) {
        const auto it = std::find(list.begin(), list.end(), hud.value(selected, key));
        return std::pair{name(selected, key), it == list.end() || it + 1 == list.end() ? list.front() : *(it + 1)};
    };
    if (what == "align_x") return {next("align_x", {"left", "center", "right", "before", "after"}), {name(selected, "pos_x"), "0"}};
    if (what == "align_y") return {next("align_y", {"top", "center", "bottom", "before", "after"}), {name(selected, "pos_y"), "0"}};
    if (what == "frame") return {next("frame", {"0", "0.25", "0.5", "0.75", "1"})};
    return {};
}

}  // namespace qw
