// In-game HUD (M2 A5): a bottom bar with map, source, playback state and time, plus the tracked player.
// Builds overlay geometry only; the renderer draws it over the scene.
#pragma once
#include <string>
#include <vector>

#include "render/renderer.h"
#include "ui/font.h"

namespace qw {

struct HudState {
    std::string map;     // e.g. "maps/dm4.bsp"
    std::string source;  // "demo pub1b.qwd" or "live 1.2.3.4:27500"
    std::string state;   // "playing", "paused", "end", "connecting", "spectating"
    std::string clock;   // "m:ss.s", empty for live
    std::string player;  // tracked player name, empty for the free camera
    std::vector<std::string> notify;
    std::string center;
    std::string speed;  // show_speed: horizontal speed of the followed player, "" when off  // svc_centerprint text while it lasts (scr_centertime), lines split by '\n'  // recent server prints (chat, frags), oldest first (con_notifytime)
    // The tracked or own player's QW stats; health < 0 = none (free camera, not connected).
    int health = -1, armor = 0, ammo = 0, items = 0, active = 0;
    int shells = 0, nails = 0, rockets = 0, cells = 0;
    bool scores = false;  // Tab held: the scoreboard
    struct Team {  // team games: frags summed per team, best first
        std::string name, frags, players;
        bool operator==(const Team&) const = default;
    };
    std::vector<Team> teams;  // empty unless two or more teams are playing
    std::string spectators;   // how many spectators, "" when none
    struct Label {  // scr_autoid: a player's name over their head, in window pixels
        std::string name, left, top;  // left/top as "123px"
        bool operator==(const Label&) const = default;
    };
    std::vector<Label> labels;
    struct Row {
        std::string name, team, frags, ping, top, bottom;  // top/bottom: shirt and pants colours as #rrggbb
        bool me = false;                                  // the tracked or own player
        bool operator==(const Row&) const = default;
    };
    std::vector<Row> rows;  // players by frags, highest first
};

// Appends a filled rectangle with a premultiplied colour (texture 0 = white).
void overlayRect(Overlay& o, float x, float y, float w, float h, const uint8_t rgba[4]);

void buildHud(Overlay& o, const Font& font, const HudState& s, int width, int height);

}  // namespace qw
