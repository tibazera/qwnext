// ezQuake's element HUD (hud_NAME_show, _place, _align_x, _pos_x, _frame...): where each element goes and what it draws,
// in units of the 2D screen (window / vid_conscale). Rules after hud.c, hud_*.c and common_draw.c. No I/O: the client
// fills the state and draws the quads (ui/hud.h), and hud_editor changes the same cvars through HudEdit.
#pragma once
#include <array>
#include <cstdint>
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "client/script.h"

namespace qw {

struct HudQuad {
    std::string pic;  // "" = filled, "#" = a glyph of the charset, else a picture of gfx.wad / textures/wad
    float x = 0, y = 0, w = 0, h = 0;
    float uv[4] = {0, 0, 1, 1};
    std::array<uint8_t, 4> rgba{255, 255, 255, 255};
    std::array<float, 4> radius{};  // corners of a filled one: top left, top right, bottom right, bottom left
};
struct HudBox {  // an element as placed, frame included
    std::string name;
    int x = 0, y = 0, w = 0, h = 0;
};

struct HudPickups {
    int slot = -1, items = 0, server = -1;
    double last = -1;
    std::array<double, 3> taken{};
    std::array<int, 3> update(int who, int bits, int map, double now);
};

struct EzHudState {
    int width = 0, height = 0;   // the 2D screen
    int console = 0;             // how far down the console comes
    bool player = false;         // there is somebody to show: playing, or following a player
    int health = 0, armor = 0, ammo = 0, items = 0, active = 0;
    std::array<int, 4> counts{};                          // shells, nails, rockets, cells
    std::array<int, 7> flash{-1, -1, -1, -1, -1, -1, -1};  // 0 to 4 while a weapon just taken flashes
    bool pain = false;
    int lostHealth = 0, lostArmor = 0;      // of the last blows
    int healthFade = 0, armorFade = 0;      // 0 to 16, how visible the two are
    bool standby = false;                   // no match running
    int gameTime = 0, timeLimit = 0, demoTime = -1, connected = 0, uptime = 0;  // seconds; demoTime -1 = no demo
    long long clock = 0;                    // time_t
    bool blink = false;
    int fps = 0, minFps = 0;
    int ping = 0, minPing = 0, maxPing = 0, loss = 0, jitter = 0;  // jitter: tenths of ms, the standard deviation
    bool demo = false, netProblem = false, hidden = false;  // hidden: the scoreboard or the end of the match
    bool ourTeam = false;  // the teammates are in our own panel (hud_team): no teaminfo
    bool tracking = false;
    bool spectator = false, network = false;
    int speed = -1, speed3d = -1;
    int keys = -1;  // what we hold: attack 1, forward 2, jump 4, left 8, back 16, right 32; -1 = not playing
    std::array<int, 3> elapsed{-1, -1, -1};
    struct Due {                            // hud_itemsclock with a demo that tells: what comes back in LEFT seconds
        std::string name, place, by;        // by: who dropped the backpack
        int left = 0;
        bool pack = false;
        bool operator==(const Due&) const = default;
    };
    std::vector<Due> due;
    bool dueKnown = false;
    std::string ownFrag;
    double frameTime = 0, slowestFrame = 0;             // ms
    std::string center;                                 // the server's message in the middle, while it lasts
    std::string mapVote;                                // the map somebody asks for
    std::array<std::array<int, 2>, 8> weapons{};        // attacks and hits: axe sg ssg ng sng gl rl lg
    std::vector<std::string> tracker, notify;
    struct Dot {
        float x, y;
        uint32_t colour;
        bool self;
        bool operator==(const Dot&) const = default;
    };
    std::vector<Dot> radar;
    struct Hold {                           // what two sides hold: the map first, then its items
        std::string name;                   // "" = the map
        int share = -1;                     // of the first side, 0 to 100; -1 = nobody's
        bool operator==(const Hold&) const = default;
    };
    std::vector<Hold> hold;                 // empty = not known here
    std::array<std::string, 2> holdNames;
    std::array<uint32_t, 2> holdColours{};
    std::string name, team;                 // the followed player's, in Quake's characters
    bool teamplay = false;
    struct Score {
        std::string name;
        int frags = 0;
        bool mine = false;
        uint32_t top = 0, bottom = 0;       // 0xrrggbb
        std::string team;
        int items = 0, health = 0, armor = 0;  // of a player, while watching a game that tells everybody's
        int launchers = 0;                  // of a team: how many hold a rocket launcher
        bool operator==(const Score&) const = default;
    };
    std::vector<Score> players, teams;      // best first
    bool watching = false;                  // what everybody has is known
    struct Mate {
        std::string name, team, place;
        int items = 0, health = 0, armor = 0;
        std::array<int, 4> counts{};
        bool enemy = false, self = false;
        bool operator==(const Mate&) const = default;
    };
    std::vector<Mate> mates;
    bool operator==(const EzHudState&) const = default;
};

// scr_autoid: what is written over a player, around the point (x, y) over the head, in 2D units like the rest.
struct NameTag {
    float x = 0, y = 0;
    std::string name;  // in Quake's characters
    int health = 0, armor = 0, items = 0;
    bool known = false;  // the three above: a demo or QTV of everybody, or a teammate's //tinfo
    bool mate = false;   // seen while playing: scr_autoid_ingame's two short lines, not the bars
};
std::vector<HudQuad> nameTags(const std::vector<NameTag>& tags, int level, const Lookup& cvar);

// scr_damage_floating: the number that leaps from whom we hit, AGE seconds after. K: the side it leaps to, 0 to 3 in turn;
// NEARNESS: the distance to them / 300, 0.1 to 1. AT gets where it is (right and up from the hit), the result is its alpha.
float damageLeap(float age, uint64_t k, float nearness, float at[2]);
struct DamageTag { float x = 0, y = 0; std::string text; float alpha = 1; };
std::vector<HudQuad> damageTags(const std::vector<DamageTag>& tags, float scale);

// hud_weaponstats_format: %N the accuracy and #N the hits with weapon N, 1 (axe) to 8 (lg).
std::string weaponStatsText(const std::string& format, const std::array<std::array<int, 2>, 8>& weapons);
// "NAME suggests map dm3", "NAME would rather play on dm3" (KTX, readable text): dm3, or "".
std::string votedMap(const std::string& print);

// Every cvar of the elements that exist here, with ezQuake's defaults (part of scriptDefaults).
const std::map<std::string, std::string>& hudDefaults();
// Ready HUDs made of the elements (hud_preset): every hud_NAME_KEY that is not at its default; empty = no such one.
std::map<std::string, std::string> hudPreset(const std::string& name);
bool hudElementKey(const std::string& cvar);  // hud_health_pos_x, not hud_pictures

class EzHud {
public:
    void configure(const Lookup& cvar);  // reads the cvars: after any change
    // Lays everything out. editing: with sample values, and an area for elements that have nothing to show now.
    void build(const EzHudState& s, bool editing = false);
    std::vector<HudQuad> quads;
    std::vector<HudBox> boxes;  // in drawing order
    std::vector<std::string> names() const;
    std::string value(const std::string& element, const std::string& key) const;  // "" = no such thing
    bool shown(const std::string& element) const { return value(element, "show") != "0"; }
    const HudBox* box(const std::string& element) const;

private:
    struct Element {
        std::string name;
        std::map<std::string, std::string, std::less<>> v;
        double order = 0;
        bool grow = true, hideFrame = false;
        bool tried = false, drawn = false;                  // in this layout
        int x = 0, y = 0, w = 0, h = 0, side = 0, top = 0;  // the inside, and the frame's width around it
    };
    std::vector<Element> elements_;
    std::map<std::string, std::string> other_;  // cvars of the whole HUD
    struct Painter;
};

// hud_editor: the mouse and the keys turn into cvars. Coordinates in 2D units.
class HudEdit {
public:
    using Change = std::pair<std::string, std::string>;  // cvar and its new value
    std::string selected;
    bool placing = false;  // the next click chooses what the selected element hangs on
    std::string at(const EzHud& hud, float x, float y) const;  // the element on top there, "" = none
    std::vector<Change> press(const EzHud& hud, float x, float y);
    std::vector<Change> drag(const EzHud& hud, float x, float y);
    void release() { dragging_ = false; }
    std::vector<Change> wheel(const EzHud& hud, float dy, bool other) const;  // the size; other = the height of a group or bar
    // left, right, up, down, hide, show, align_x, align_y, frame, reset, place
    std::vector<Change> key(const EzHud& hud, const std::string& what);

private:
    bool dragging_ = false;
    float fromX_ = 0, fromY_ = 0;
    double startX_ = 0, startY_ = 0;
};

}  // namespace qw
