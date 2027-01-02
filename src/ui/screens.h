// The client's screens as RmlUi documents (D3): ui/rml/menu.rml and ui/rml/hud.rml, bound to qw::Menu and
// qw::HudState through data models. SDL-free: the client forwards pointer positions and clicks.
#pragma once

#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "render/renderer.h"
#include "client/arsenal.h"
#include "client/console.h"
#include "client/league_account.h"
#include "client/pacing.h"
#include "client/settings.h"
#include "client/textures.h"
#include "net/browser.h"
#include "demo/moments.h"
#include "ui/hud.h"
#include "ui/menu.h"

namespace qw {

struct DemoFile {
    std::string path, name, folder, date, size;
    bool sel = false;  // the row the arrow keys are on (set by Screens)
    bool operator==(const DemoFile&) const = default;
};

// The Speed Jump page.
struct JumpCourse {
    std::string map, name, best, runs, pick, play, watch, speeds, last;  // pick, play, watch, last: command lines; last: the newest run, if not the record
    bool missing = false, sel = false;                             // the map is not on this computer; the chosen one
    bool operator==(const JumpCourse&) const = default;
};
// The QWLeague page. state: "", "loading" or "failed"; join: the server of a copied match line, "" when there is none.
struct LeagueView {
    LeagueNews news;
    std::string mode, region, state, join, note;
    // The account. step: "out", "idle", "search", "ready", "maps", "server" or "play"; busy: what is on its way, "" for nothing.
    struct Mode { std::string id, title; bool on = false; bool operator==(const Mode&) const = default; };
    struct Map { std::string name, picks, bans, shot; int mine = 0; bool operator==(const Map&) const = default; };
    std::string step = "out", busy, who, pass, me, rating, home, cap, clock, what, left;  // who, pass: as typed, pass already in dots
    int field = 0;  // 1 who, 2 pass: where the keys go
    bool quick = false, accepted = false;
    std::vector<Mode> modes;
    std::vector<LeagueSeat> seats;
    std::vector<Map> pool;
};
struct JumpRun { std::string place, time, gap, date, top, cmd; bool operator==(const JumpRun&) const = default; };

// What is being watched, for the Demos and Transmissão pages.
struct WatchState {
    struct Player {
        std::string name, cmd, frags, health, armor, arms;
        bool on = false, head = false, dead = false;  // followed; the line of a team
        bool operator==(const Player&) const = default;
    };
    bool live = false, demo = false, automatic = false, free = false, paused = false;
    std::string title;
    double time = 0, length = 0, speed = 1;  // of a demo
    bool canSplit = false;  // cl_multiview works here
    int views = 1;
    bool director = false;   // viewer_auto: whom to follow and how many views
    std::string split;       // viewer_split
    bool hud = false;        // the screen for viewers is on
    int heat = -1;           // viewer_heat; -1 = not here
    int xray = -1;           // gl_spec_xray; -1 = not here
    bool map3d = false;      // the small map is the model, which turns
    std::string hudOff;      // its hidden pieces, each between spaces
    std::vector<Player> players;
    const DemoMoments* moments = nullptr;  // of the demo, null while they are looked for
};

// The HUD editor as its page shows it (rml/hudedit.rml).
struct HudEditPage {
    struct Piece {
        std::string id, name, about, head;  // head: the title over it, when it opens a group
        bool on = false, sel = false;
        bool operator==(const Piece&) const = default;
    };
    std::vector<Piece> pieces;
    std::string name, size, back, round, clear, look;  // of what is chosen; name "" = nothing
    bool undo = false, redo = false, starts = false, left = true;
    bool busy = false;                   // the mouse is moving something: nothing in the way
    float x = 0, y = 0, w = 0, h = 0;    // where it is, in pixels
};

class Screens {
public:
    // uiDir: the folder holding rml/ and rcss/. Returns nullptr and fills err on failure.
    static std::unique_ptr<Screens> create(Renderer& r, const std::string& uiDir, const std::string& font, int width, int height,
                                           std::string& err);
    ~Screens();
    void resize(int width, int height);
    // Pushes the state into the documents and draws the visible ones into `out`.
    // servers/browsing: the Servidores page (cards sorted by players, then ping).
    void frame(Menu& menu, const HudState* hud, const std::vector<ServerInfo>& servers, bool browsing, const Settings& settings, const Console& console,
               Overlay& out);
    // Once in a frame, before the HudState is filled. False: frame() will show the last drawing again, whatever it is given.
    // The HUD of a game with no menu or console over it is made anew 250 times a second, unless everyFrame.
    bool due(const Menu& menu, const Console& console, bool everyFrame = false);
    const std::string& page() const;
    void setFps(const std::string& text);  // the frame counter, always on screen (top right)
    void setPage(const std::string& page);
    // The menu of words of the Classic theme. mainMenu: back to it, false = there already, or another theme.
    bool mainMenu();
    void showLocal();
    void moveWord(int by);
    bool pressWord();
    void dropPicture(const std::string& name);  // of setPictures: nothing shows it from the next frame on
    void showViewer(bool on);           // the buttons over the game while watching (rml/viewer.rml)
    void showHudEdit(const HudEditPage* page);  // null: the editor is closed
    bool overHudEdit(float x, float y);  // as overViewer
    bool overViewer(float x, float y);  // moves the pointer there; true: on those buttons
    std::string hint(const std::string& command) const;  // the menu's one line about it, empty = none
    std::string translated(const std::string& english) const;
    void setDisplay(Display d);  // for the rows of resolution, refresh rate and FPS
    // Swaps the menu document for ui/themes/NAME/menu.rml ("classico": ui/rml/menu.rml). False (old menu kept) if missing.
    bool setTheme(const std::string& name);
    void setLook(const std::string& color, int letters);  // in every theme: "R G B" of the buttons and of what is chosen (menu_color), and the size of the letters in percent (menu_textsize)
    // "pt-BR" loads ui/lang/pt-BR.txt ("English = Português" lines) and reloads the documents; "en" shows the text as
    // written. False if the language file is missing.
    bool setLanguage(const std::string& lang);
    // Text font for every document (font-family on each body). Families: "DejaVu Sans", "Oxanium" and one per file stem
    // in ui/fonts/text ("Rajdhani-Bold.ttf" -> "Rajdhani"). False if unknown.
    bool setFont(const std::string& family);
    const std::vector<std::string>& fonts() const;
    // The game's files, for the HUD's pictures (textures/hud, arsenal/WEAPON/ID/icon.png). Without them the HUD is text.
    void setPictures(std::function<std::optional<Picture>(const std::string&, bool)> read);  // see RmlUi
    void setFiles(std::function<std::optional<std::vector<uint8_t>>(const std::string&)> read);
    // Console, chat and HUD in a Quake charset; no picture = the text font again. The menu keeps its font (accents).
    void setCharset(std::optional<Picture> p);
    void setMenuCharset(Picture p);  // the letters of the Classic menu
    // The version, on the Home page: the newer one there is ("" = none known); state: "busy", "last" (looked, nothing newer), "source" (cannot update itself), "".
    void setVersion(const std::string& here, const std::string& there, const std::string& state);
    // The box of an update over the menu; state: "" (none), "found", "busy", "ready", "failed"; percent -1: not known.
    void setUpdate(const std::string& state, const std::string& version, const std::string& text, int percent);
    void setArtDownload(const std::string& state, int percent, bool visible, const std::string& size);  // size: of what is missing
    void setTestOffer(bool on);                          // the Home page asks whether to choose the graphics for this PC (video_test)
    void setShare(int said);                             // hardware and fps sent to us: -1 no service, 0 not asked yet (Home asks), 1 yes, 2 no
    std::string presetName(const std::string& id) const;  // "7/8  High eyecandy"
    void setCompetitive(bool here);
    void setFaithful(bool here);                         // the pictures of the remaster are there, the same
    void setCamquake(bool here);                         // its models are there: without them the menu does not offer them
    void setMuseum(bool here);                           // maps/museum.bsp is there: without it the menu does not offer it
    void setBodies(std::vector<WeaponSkin> bodies);      // progs/players, for r_playermodel
    void setSkins(std::vector<std::string> names);        // the pictures of skins/, for teamskin and enemyskin
    void setTexturePacks(std::vector<TexturePack> packs);  // the player's sets of map textures
    void setSkies(std::vector<std::string> names);        // the values of r_skyname
    void setCrosshairs(std::vector<std::string> names);   // the values of crosshairimage, "" first
    struct Config {
        std::string name, when;
        bool on = false, asked = false;  // in use; its Delete was pressed once
        bool operator==(const Config&) const = default;
    };
    std::string nameLine() const;  // My configs, a name being typed: the line that Enter runs, "" = none is
    void showSettings(const std::string& tab);  // "cfgs": My configs
    void setConfigs(std::vector<Config> files, const std::string& loaded);  // what cfg_load can open, and the last one it did
    void setHudPictures(std::vector<std::string> names);  // the values of hud_pictures
    void setCharsets(std::vector<std::string> names);  // those the settings offer
    void showConsole(const Console& console);  // at once (open or close), so later events in the same batch already hit it  // at once, so input later in the same event batch already hits it
    void scrollConsole(int pages);  // PageUp -1, PageDown 1
    bool consoleShown() const;  // the console document is visible and in front (selftest)
    void setJumps(std::vector<JumpCourse> courses, std::vector<JumpRun> runs);  // every course, and the times on the chosen one
    void setLeague(LeagueView view);
    void setDemos(std::vector<DemoFile> demos, bool hub = false);  // the Demos page list, newest first; hub: the ones of hub.quakeworld.nu
    // After click() returned Open from a server card: the address chosen ("" when the Open came from the field).
    std::string takeChosen();
    std::string takeCommand();
    bool logoBox(float& x, float& y, float& side) const;  // the square at the left of the logo, for the model that turns there
    void setLogoModel(bool on);                             // the picture of the logo leaves that square empty
    bool figureBox(float& x, float& y, float& w, float& h) const;  // where the Home page leaves room for the player, in pixels
    // The Servidores page's keyboard: typing searches, arrows move the selection.
    void search(const std::string& typed);  // adds to the query
    bool searchBack(bool all);              // removes its last letter, or all of it; false if it was empty
    void moveServer(int by);
    void setArsenal(std::vector<WeaponSkin> skins, std::map<std::string, int> frags);  // the Arsenal section of Ajustes
    void setMaps(std::vector<std::string> maps);  // the Início page: maps of this computer to play on
    const std::string& firstMap() const;          // the one that what was typed there finds; empty: nothing typed, or an address
    void setWatch(const WatchState& w);  // each frame the menu is open
    void moveDemo(int by);                    // the Demos page: arrows choose a row,
    const std::string& selectedDemo() const;  // "" when the list is empty
    bool optionsShown() const;                // selftest: every row on the page shows its own value
    void moveOption(int by);                  // the Ajustes page: arrows choose a row,
    std::string optionLine(int dir) const;    // left (-1) and right (1) give the console line that changes it, "" without a row
    const std::string& selectedServer() const;  // host:port, "" with an empty list
    void setCapture(const std::string& command);  // Controles: the action waiting for a key ("" = none)  // a console line an Ajustes row asked for, once ("" if none)
    void hover(float x, float y);
    bool overButton() const;  // the mouse is on something of the menu that answers a click
    int color() const;  // what setLook left
    std::string takeCue();  // the sound the last move or click asks for: hover, click, page; empty = none
    void button(float x, float y, bool down);  // raw left button, for dragging (console scrollbar)
    void wheel(float dy);  // SDL wheel units, positive = away from the user
    void release();  // the left button came up: a bar of Settings stops following the mouse (click presses and lets go at once)
    Menu::Action click(float x, float y);  // pixels; the action of the button hit, if any
    bool buttonCentre(Menu::Action a, float& x, float& y);
    bool firstCentre(const char* tag, float& x, float& y);  // first element of that tag in the menu (page selftest)

private:
    Screens() = default;
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

}  // namespace qw
