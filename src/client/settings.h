// Client settings (Ajustes page), saved as "key value" lines in <basedir>/qwnext/configs/qwnext.cfg. Our own file: the ezQuake
// cfg import comes later (docs/decisoes-pendentes.md). Unknown keys and bad values are ignored on load.
#pragma once
#include "client/number.h"
#include "client/chatfilter.h"

#include <atomic>
#include <cstdint>
#include <map>
#include <array>
#include <string>
#include <vector>

namespace qw {

// cl_bob in Quake's numbers, 0 to 0.1; from 0.5 up it was an on/off switch of ours: Quake's own 0.02.
inline float bobSize(const std::string& v) {
    const float f = qw::realOf(v.c_str());
    return !(f > 0) ? 0.0f : f >= 0.5f ? 0.02f : f > 0.1f ? 0.1f : f;
}
inline std::string bobText(float f) {
    char b[24];
    std::snprintf(b, sizeof b, "%g", static_cast<double>(f));
    return b;
}

// The variables that are not a field of Settings, by name. version is another number after every change, and never the number
// of other contents: who keeps something made from them compares it.
class Vars {
public:
    using Map = std::map<std::string, std::string>;
    std::string& operator[](const std::string& n) { change(); return map_[n]; }
    size_t erase(const std::string& n) { change(); return map_.erase(n); }
    template <class Test> size_t eraseIf(Test test) { change(); return std::erase_if(map_, test); }
    operator const Map&() const { return map_; }
    friend bool operator==(const Vars& a, const Map& b) { return a.map_ == b; }
    Map::const_iterator begin() const { return map_.begin(); }
    Map::const_iterator end() const { return map_.end(); }
    Map::const_iterator find(const std::string& n) const { return map_.find(n); }
    const std::string& at(const std::string& n) const { return map_.at(n); }
    bool contains(const std::string& n) const { return map_.contains(n); }
    size_t size() const { return map_.size(); }
    bool empty() const { return map_.empty(); }
    uint64_t version() const { return version_; }

private:
    void change() { static std::atomic<uint64_t> last{0}; version_ = ++last; }
    Map map_;
    uint64_t version_ = 0;
};

struct Settings {
    std::string name = "qwnext";  // player name sent to servers, printable ASCII, at most 15 characters
    bool fullscreen = false;
    bool showHud = true;
    bool vsync = false;  // off: the answer to the mouse comes first
    int lowLatency = 1;  // r_lowlatency: 0 off, 1 less delay at no measurable cost in frames, 2 the least delay for many of them
    int fov = 90;  // horizontal, degrees, kFovMin..kFovMax
    static constexpr int kFovMin = 60, kFovMax = 140;
    static bool parseFov(const std::string& text, int& out);  // whole text an integer in range
    int renderScale = 100;  // percent of the window the 3D scene is drawn at, kScaleMin..kScaleMax
    static constexpr int kScaleMin = 25, kScaleMax = 200;
    static bool parseScale(const std::string& text, int& out);
    bool noSkins = false;                  // ezQuake noskins: model skin for everyone
    std::string teamSkin, enemySkin;       // forced skins/NAME.pcx, empty = off (safe names only)
    int teamColor = -1, enemyColor = -1;  // forced colorPair, -1 = off (ezQuake teamcolor/enemycolor)
    static bool parseColors(const std::string& text, int& out);  // "off", "TOP BOTTOM" or "BOTH", each 0..kLastColor
    static std::string colorsText(int c);  // inverse of parseColors
    float volume = 0.7f;  // master sound volume 0..1 (ezQuake "volume")
    static bool parseVolume(const std::string& text, float& out);  // a number 0..1
    bool spectator = false;  // connect as a spectator (1) or join as a player (0); used at the next connect
    float gamma = 0.7f;  // 3D scene brightness curve, 0.3..1 (ezQuake gamma: lower is brighter)
    static bool parseGamma(const std::string& text, float& out);
    float sensitivity = 3;  // mouse look, Quake "sensitivity" (degrees = pixels * sensitivity * 0.022)
    static bool parseSensitivity(const std::string& text, float& out);  // a number 0.1..50
    std::string language = "en";  // UI language: en (as written) or pt-BR (ui/lang/pt-BR.txt)
    std::string menuTheme = "qwleague";  // ui/themes/NAME/menu.rml; "classico" = ui/rml/menu.rml
    std::string uiFont = "DejaVu Sans";    // text font of the UI: a family from ui/fonts/text (file stem before "-")
    std::string team, skin;                // userinfo team (4 chars, name rules) and skin (safe skin name), empty = none
    int topColor = 0, bottomColor = 0;     // userinfo topcolor / bottomcolor, 0..kLastColor (Quake "color TOP BOTTOM")
    bool showFps = true;
    bool showClock = false;
    float viewBob = 0.02f;  // cl_bob: how far the view rises and falls with the steps, 0 = not
    bool noLerp = false;  // cl_nolerp: players and entities jump from packet to packet, as they come
    float fakeShaft = 1;  // cl_fakeshaft: 0 = lightning where the server last said, 1 = where the shooter looks now
    int autoId = 5;                         // scr_autoid: 1 names, 2 bars too, 3 the armour, 4 a rocket launcher, 5 the best weapon
    int notifyTime = 4, notifyLines = 4;   // ezQuake con_notifytime (1..20 s) / _con_notifylines (0..16) for on-screen prints
    float mYaw = 0.022f;                   // Quake m_yaw: degrees per pixel per sensitivity unit, sideways (negative inverts)
    bool chaseCam = false;
    bool fastSky = false;
    bool fastTurb = false;
    bool showPing = false;                 // show_ping: own ping next to the fps counter
    bool showSpeed = false;                // ezQuake show_speed: speedometer on the HUD                 // ezQuake r_fastturb: plain liquids
    std::string gfxPreset = "qwnext";      // the last gfx_preset applied (the menu shows it)                 // ezQuake r_drawflat: plain-colour walls                  // ezQuake r_fastsky: flat sky                 // ezQuake cl_chasecam: spectator camera behind the followed player                    // ezQuake scr_autoid: names over visible players
    bool inactiveSound = true;             // ezQuake sys_inactivesound: keep playing sound without focus
    bool alwaysRun = true;                 // QWNext cl_run: 400 movement speed (ezQuake "always run"), else 200
    bool dynamicLights = true;             // ezQuake r_dynamic: rocket, explosion and powerup lights
    bool fullbright = false;               // ezQuake r_fullbright: the world without lightmaps
    bool colorLights = true;               // r_colorlights: warm explosions, blue quad, red pent
    bool sky3d = true;                     // r_sky3d: clouds with volume, in the colours of the map's sky
    // r_newart_*: what takes new art (texture packs, .md3) in place of Quake's own. newArt gives the switch of a key, or null.
    // Which art: 0 Quake's own, 1 remastered (the same look in high quality), 3 nQuake, 4 camQuake, 5 faithful (Quake's own models with new pictures; of the map that is 1), 6 competitive (the map only: calm walls that players stand out from). r_newart_world and so on.
    int newWorld = 1, newWeapons = 1, newItems = 1, newPlayers = 1;
    int* newArt(const std::string& key);
    bool setNewArt(const std::string& key, const std::string& value);  // 2 was the empty "New": 1; the map and the players have no 5: 1
    std::map<std::string, std::string> weaponSkins;  // weapon_skin: weapon -> skin id, "quake" = the original; none = our own set
    std::map<std::string, int> modelArt;  // model_art: one model alone (v_axe, s_spike, armor) -> 0 Quake's, 1 remastered, 3 nQuake, 4 camQuake, 5 faithful
    bool setModelArt(const std::string& text);      // "s_spike new"; "s_spike off" follows the others again
    bool setWeaponSkin(const std::string& text);     // "rl moderno"; "rl qwnext" goes back to ours
    bool simpleItems = false;                         // gl_simpleitems: a picture in place of each item, as in ezQuake
    float simpleSize = 16;                            // gl_simpleitems_size, 1 to 16
    static bool bareHud(const std::string& style) { return style == "arena" || style == "edge" || style == "core"; }
    std::string hudStyle = "arena";  // arena, edge and core (ours, without pictures of weapons) or
                       // hud_style: placas (steel plates, our icons), league (the same pieces as flat panels), simples (Quake's bar, our art), original (Quake's own) or ezquake (elements: client/ezhud.h)
    std::string charset = "off";                     // gl_consolefont: see charsetNames in client/textures.h
    std::string ruleset = "default";                 // ezQuake's ruleset, see Ruleset in client/arsenal.h
    int waterAlpha = 60;                   // r_wateralpha as a percent (10..100); 100 = Quake's own opaque water
    // Own colours for parts of the map, "R G B" (0..255) or "off" = as the map has them. r_underwatercolor tints the view
    // while the eye is in water; the others change the surface. Same names as ezQuake where it has them.
    static constexpr const char* kColorKeys[] = {"r_watercolor", "r_slimecolor", "r_lavacolor", "r_telecolor", "r_skycolor", "r_underwatercolor"};
    std::array<int, 6> mapColors = {-1, -1, -1, -1, -1, -1};  // 0xRRGGBB, -1 = off; in the order of kColorKeys
    int* mapColor(const std::string& key);                    // nullptr: not one of kColorKeys
    static bool parseRgb(const std::string& text, int& out);
    static std::string rgbText(int c);
    int contentBlend = 50;  // v_contentblend as a percent: how strong the view is tinted inside a liquid (100 = Quake's own)
    static bool parseWaterAlpha(const std::string& text, int& out);  // 0.1..1
    std::vector<std::string> favourites;  // fav_server lines: addresses the server list keeps on top
    static bool address(const std::string& s);  // looks like host:port (letters, digits, . - :)
    int fsr = 1;                           // r_fsr: 1 = AMD FSR 1 when renderscale is below 100, 2 = FSR 2, at 100 too, 3 = DLSS (FSR 2 where there is none)
    int msaa = 0;                          // r_msaa: samples per pixel at the edges, 0 (none), 2, 4 or 8
    int anisotropy = 16;                   // r_anisotropy: textures seen at an angle stay sharp, 1 (none), 2, 4, 8 or 16
    static bool parsePower(const std::string& text, int most, int& out);  // 0 or 1 (none), 2, 4 ... most
    bool bloom = true;                     // r_bloom: fire, sparks and fullbright texels glow
    int particles = 2;                     // r_particles: 0 off, 1 Quake's own squares, 2 QWNext effects                   // Quake cl_bob: view and weapon bob while walking (0 = still)                // ezQuake scr_clock: local time on the HUD
    int conSize = 45, conAlpha = 95;       // ezQuake scr_consize / scr_conalpha as percents (10..100, 0..100)
    float drawViewModel = 1;               // r_drawviewmodel: the weapon in hand, 0 = hidden, below 1 see-through                   // ezQuake show_fps
    int maxFps = 0;                        // ezQuake cl_maxfps: frame cap, 0 = uncapped, else 30..10000
    bool invertMouse = false;              // ezQuake negative m_pitch
    float mPitch = 0.022f;                 // the size of m_pitch, never negative: degrees per pixel per sensitivity unit, up and down
    float crossSize = 1;                   // crosshairsize: times its size, 0.1 to 20
    int crossColor = 0;                    // crosshaircolor: index into the HUD palette (0 white .. 5 pink), or kOwnColor | RRGGBB
    static constexpr int kOwnColor = 1 << 24;
    static int crossColorOf(const std::string& v);  // "0" to "5" or "R G B"; -1 = neither
    static std::string crossColorText(int c);
    int crosshair = 1;                     // ezQuake crosshair: 0 off, 1 cross, 2 dot, 3 circle
    static bool parseConsole(const std::string& key, const std::string& text, Settings& s);  // scr_consize 0.1..1, scr_conalpha 0..1
    static bool parseMaxFps(const std::string& text, int& out);  // 0, or 30..10000
    static bool parseTheme(const std::string& text, std::string& out);  // lower-case letters only, 1..24
    // Play defaults used when a key has no bind of its own (WASD, space, mouse1, 1-8, wheel).
    static const std::map<std::string, std::string>& defaultBinds();
    // The keyboard of who broadcasts (viewer_keys): the binds of the game rest while a broadcast is on screen.
    struct CastAction { const char *label, *cmd, *key; };  // the key it has until the player chooses another
    static const std::vector<CastAction>& castActions();
    std::string castLine(const std::string& key) const;       // what the key runs in a broadcast; empty: nothing
    std::string castKeys(const std::string& cmd) const;       // "a, f3", empty when no key runs it
    void bindCast(const std::string& cmd, const std::string& key);  // one key per action; no key: none at all
    // For scripts (client/script.h): set NAME VALUE, alias NAME COMMANDS (the player's own, not the server's), setinfo KEY VALUE.
    std::vector<MsgTrigger> triggers;  // msg_trigger
    // From the words of the command, "msg_trigger ALIAS TEXT [-l LEVEL]": made, or changed if the alias has one. False: not valid.
    bool setTrigger(const std::vector<std::string>& words);
    std::map<std::string, std::string> aliases, info;
    Vars vars;
    static bool scriptName(const std::string& s);   // no spaces, quotes, ';' or control characters, 1..63
    static bool infoText(const std::string& s);     // fit for the userinfo: no backslash, quote or line break, up to 63
    std::map<std::string, std::string> cvars() const;  // every setting as it is saved, by name
    std::map<std::string, std::string> castBinds;  // the same for a broadcast (bind_broadcast)
    std::map<std::string, std::string> binds;  // Quake key name (lower case) -> console line, ';' separates commands
    // cl_csqc: run the game module a server offers. The rest is read by such a module (KTX's): what it predicts, where the gun is.
    std::map<std::string, std::string> module = {{"cl_csqc", "1"}, {"cl_nopred_weapon", "0"}, {"cl_predict_weaponsound", "1"}, {"cl_predict_projectiles", "1"},
        {"cl_predict_beam", "1"}, {"cl_predict_hook", "1"}, {"cl_predict_knockback", "1"}, {"cl_predict_teleport", "1"}, {"cl_predict_smoothview", "1"},
        {"cl_predict_sound", "1"}, {"cl_predict_buffer", "1"}, {"cl_predict_debug", "0"}, {"cl_pext_ezcsqc", "1"}, {"cl_predict_players", "1"}, {"cl_predict_half", "0"}, {"cl_predict_scale", "1"}, {"cl_predict_lerp", "2"}, {"_cl_predict_lerp_time", "40"}, {"cl_nopred", "0"}, {"cl_predict_explosions", "1"}, {"cl_predict_legacy", "0"}, {"cl_r2g", "0"}, {"cl_gunx", "0"}, {"cl_guny", "0"}, {"cl_gunz", "0"},
        {"cl_gunanglex", "0"}, {"cl_gunangley", "0"}, {"cl_gunanglez", "0"}};
    bool setModule(const std::string& key, const std::string& value);  // a known key and a number
    std::string moduleCvar(const std::string& name) const;             // any setting such a module may read; "" = not ours
    static bool keyName(std::string& name);    // lower-cases a Quake key name (a, 1, tab, f1, kp_enter...); false if unknown

    static Settings parse(const std::string& text);
    std::string lines() const;  // every setting, a line each
    std::string serialize() const;  // in the parts of cfgParts(), each under its title
    // The parts of the saved settings, in the order of the file: a word for cfg_save and the title.
    static const std::vector<std::pair<std::string, std::string>>& cfgParts();
    static size_t cfgPart(const std::string& line);  // which one a line of the file belongs to
    std::string partOf(const std::string& word) const;  // one part as a file of its own ("" = no such part)
    static bool cfgName(const std::string& name);    // can a config be saved under it: letters, digits, - and _, not the file in use
    static bool isPart(const std::string& path);     // a file that cfg_save NAME PART wrote
    static constexpr const char* kPartMark = "// QWNext, one part: ";  // how such a file starts; cfg_load lays it over the rest
    std::string sendName() const;  // the name to send: "qwnext" when empty or blank
    static std::string cleanName(const std::string& s);  // what parse keeps of a name: printable ASCII, 15 max

    static Settings load(const std::string& path, const Settings& under);  // a file with one part only goes over "under"
    static Settings load(const std::string& path);  // defaults when missing or unreadable
    bool save(const std::string& path) const;  // unique sibling temp file, checked write and close, then rename
};

}  // namespace qw
