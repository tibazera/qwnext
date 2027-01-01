// In-game HUD (M2 A5): a bottom bar with map, source, playback state and time, plus the tracked player.
// Builds overlay geometry only; the renderer draws it over the scene.
#pragma once
#include <array>
#include <string>
#include <vector>

#include "render/renderer.h"
#include "ui/font.h"

namespace qw {

struct HudState {
    bool crossDrawn = false;  // crosshairimage is on screen: no crosshair of ours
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
    struct Kill {  // the frag list (r_tracker); look: good, bad, team or self, as seen by the player shown
        std::string killer, weapon, victim, look;
        std::string left = "", right = "";  // colours of the two names, "#rrggbb"
    };
    std::vector<Kill> kills;
    bool killsRight = true;
    float killsScale = 1, killsIcons = 1, killsGap = 0;  // gap: more room between the rows, in letters
    bool killsWeaponFirst = false;
    bool killsNamed = false;  // r_tracker_images 0: weapons by name
    bool swapped = false;     // cl_hudswap: health on the right, ammo on the left
    std::array<std::string, 3> took;  // mvd_status: the player on camera, what they took, their lives; the first "" = not shown
    bool pain = false;    // hurt in the last 0.2 s
    double now = 0;       // seconds, for the weapons that flash when taken
    struct Frags {  // the four best, on Quake's bar: "[12]" for our own
        std::string frags, top, bottom, name = {};
        bool operator==(const Frags&) const = default;
    };
    std::vector<Frags> best;
    bool match = false;  // hud_match: the strip at the top, with one side or two, the time, and what the match waits for
    Frags sideA, sideB;
    std::string matchTime, matchNote, watching;  // note: "Warmup" and the like; watching: whom the camera follows, "" when playing
    bool freeCamera = false;  // watching a server, following nobody
    bool matchEnding = false;                    // the last minute, or past the limit
    struct Mate {  // hud_team: a teammate of the player shown
        std::string name, place, color;  // colour of the shirt
        int health = 0, armor = 0, items = 0;
        std::string placeColor = {};  // of the item the place is named after; "" = the usual
        bool operator==(const Mate&) const = default;
    };
    std::vector<Mate> team;
    bool teamRight = false;
    struct Cast {  // hud_broadcast: the HUD for viewers
        struct Player {
            std::string tag, name, health, healthLook, armor, armorLook, guns;  // tag: the number viewer_cam takes, or the powerup held
            bool me = false, dead = false;
            bool operator==(const Player&) const = default;
        };
        struct Team {
            std::string name, color;
            std::vector<Player> players;
            bool operator==(const Team&) const = default;
        };
        struct Mark {  // on the small map (viewer_map)
            std::string kind, text, left, top, color, turn;  // kind: its classes in broadcast.rml; turn: where a player looks, as a transform
            bool operator==(const Mark&) const = default;
        };
        struct View {  // cl_multiview: the caption of one view
            Player player;
            std::string gun, color, left, top, width, height;  // its part of the screen, in percent
            std::string look;  // classes: small (a window over the first view), bare (no caption), high (caption at the top), aim (a crosshair)
            bool operator==(const View&) const = default;
        };
        std::vector<View> views;
        std::string mapImage;  // "" = no small map
        std::string heatImage;  // over it, "" = none (viewer_heat)
        std::vector<Mark> marks;
        std::vector<Mark> hold;  // who holds the map, then each item: TEXT, the parts LEFT and TOP in percent, their colors COLOR and TURN; kind: "all", "free"
        bool on = false, ending = false;
        std::string off;  // viewer_hud: "no-PIECE " for each piece that is hidden
        Frags a, b;               // the two sides; b.frags "" = no such thing here
        std::string time, map, pov;
        std::vector<Team> teams;
        std::vector<Frags> powers;  // name, and the seconds left in FRAGS ("" = not known)
    } cast;
    bool scores = false;  // Tab held: the scoreboard
    bool stats = false;   // with kills, deaths, teammates and suicides
    std::string scoreFill = "#0a0d13f0";
    std::string scoreMove = "none", scoreLeft, scoreMargin, scoreFade;  // transform, left and margin-left of the scoreboard; what darkens the view behind it, "" = nothing
    bool scoreHead = true, scoreBorder = true;
    std::string scoreTitle, scoreInfo;  // the server's name; map, mode and state of the match
    bool grouped = false;     // two or more teams: rows go under a heading per team
    std::string spectators;   // their names, "" when none
    std::string spectatorLabel;  // what stands before them, "" for our own word
    struct Label {  // scr_autoid: a player's name over their head, in window pixels
        std::string name, left, top;  // left/top as "123px"
        std::string look = {};        // of the museum: "area", "rack", "aim", "use"
        bool operator==(const Label&) const = default;
    };
    std::vector<Label> labels;
    struct Row {
        std::string name, team, frags, ping, pl, minutes, top, bottom;  // top/bottom: shirt and pants colours as #rrggbb
        bool me = false;                                  // the tracked or own player
        bool head = false;                                // a team: its name, frags, mean ping and loss
        std::string kills, deaths, mates, self, fill = "transparent";
        std::string mark, markColor = "#eef1f6", nameColor = markColor;  // of who is logged in at the server; hud.rml's own color otherwise ("inherit" keeps the last one)
        bool lagging = false, losing = false;             // ping of 100 or more; any packet loss
        bool operator==(const Row&) const = default;
    };
    std::vector<Row> rows;  // best team first, then players by frags
};

// Appends a filled rectangle with a premultiplied colour (texture 0 = white).
void overlayRect(Overlay& o, float x, float y, float w, float h, const uint8_t rgba[4]);

void buildHud(Overlay& o, const Font& font, const HudState& s, int width, int height);

}  // namespace qw
