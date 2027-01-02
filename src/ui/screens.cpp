#include "client/number.h"
#include "client/colors.h"
#include "ui/screens.h"

#include "demo/item_clock.h"

#include <RmlUi/Core.h>

#include <algorithm>
#include <cstdio>
#include <ctime>
#include <filesystem>
#include <fstream>
#include <functional>
#include <sstream>
#include <unordered_map>
#include <utility>

#include "client/sbar.h"
#include "client/crosshair.h"
#include "client/script.h"
#include "client/ezhud.h"
#include "client/scene.h"  // boltAlpha
#include "proto/qwchar.h"
#include "ui/font.h"
#include "ui/rml.h"
#include "ui/tint.h"

namespace qw {

// the 14 shirt colours of Quake's palette, one shade of each
static std::string shirtCss(int color) {
    char css[8];
    std::snprintf(css, sizeof css, "#%06x", static_cast<unsigned>(kPlayerColors[std::clamp(color, 0, kLastColor)].rgb));
    return css;
}
// Servidores page, right side: a player and a serverinfo line of the selected server.
struct Person {
    std::string name, team, frags, ping, top = {}, bottom = {};  // shirt and trousers; none for a line that is not a player
    bool operator==(const Person&) const = default;
};
struct Card {
    std::string addr, name, map, mode, players, ping, roster, state, watching;
    bool live = false, sel = false, fav = false, busy = false;  // busy: somebody is playing
    std::string shot = {}, tint = {}, pingColor = {}, fill = {};  // picture of the map and what shows without one, colour of the ping, share of the slots taken
    bool watch = false;  // it takes one more spectator
    std::string qtv = {};  // ServerInfo::qtv
    std::vector<Person> left = {}, right = {};  // who is playing, over the picture: the two teams, or two columns
    bool operator==(const Card&) const = default;
};

struct Rule {
    std::string key, value;
    bool operator==(const Rule&) const = default;
};

// A folder with more pictures than this is a list of names: each picture takes one of the menu's 1024 textures.
constexpr size_t kMostPictures = 64;

// One row of the Ajustes page: a label, the current value and the console lines the - and + (or toggle) buttons run.
struct Swatch {
    std::string css, cmd;  // colour shown, console line that chooses it
    bool on = false;
    std::string text = {};  // a word to pick in place of a colour
    bool locked = false;    // a weapon skin still to be earned
    std::string img = {};   // the picture that is the button
    std::string look = {};  // "letters" (a charset's), "mark" (a crosshair), "skin" (the front of a player's, with its name) or "font" (its name written in it)
    std::string font = "DejaVu Sans";
    std::string name = {};  // of the colour: the row says which one is on
    bool operator==(const Swatch&) const = default;
};
// Lines with ezQuake's colour codes, as the documents draw them.
std::vector<std::vector<TextRun>> runsOf(const std::vector<std::string>& lines, const char* normal) {
    std::vector<std::vector<TextRun>> out;
    for (const std::string& l : lines) out.push_back(colorRuns(l, normal));
    return out;
}
std::vector<std::vector<TextRun>> consoleTail(const Console& console) {
    const auto& all = console.lines();
    return runsOf({all.begin(), all.end()}, "#c8d0d8");
}
// A set's folder as a name: hud_wad_qwgfx14_3f36e7 is "qwgfx14".
std::string setName(std::string s) {
    for (const char* before : {"hud_", "wad_"}) if (s.rfind(before, 0) == 0) s.erase(0, 4);
    if (const size_t at = s.rfind('_'); at != std::string::npos && at && s.size() - at == 7 && s.find_first_not_of("0123456789abcdef", at + 1) == std::string::npos) s.resize(at);
    return s;
}
// What stands before the cursor: of a long line, the end, so that the cursor is always in sight.
std::string consoleHead(const Console& console) {
    std::string head = console.input.substr(0, console.cursor());
    if (head.size() <= 100) return head;
    size_t from = head.size() - 100;
    while (from < head.size() && (static_cast<unsigned char>(head[from]) & 0xC0) == 0x80) ++from;
    return "..." + head.substr(from);
}
void registerRuns(Rml::DataModelConstructor& c) {
    if (auto r = c.RegisterStruct<TextRun>()) {
        r.RegisterMember("css", &TextRun::css);
        r.RegisterMember("text", &TextRun::text);
    }
    c.RegisterArray<std::vector<TextRun>>();
    c.RegisterArray<std::vector<std::vector<TextRun>>>();
}

struct Opt {
    std::string tab, label, value, dec, inc;
    std::string id;    // element id of the toggle button (the command word; selftests click it)
    bool on = false;   // toggles: highlighted when on
    std::vector<Swatch> swatches = {};  // colours to pick from, in place of the value and its steps
    std::string cmd = {}, hint = {}, head = {};  // console command, what it does, title of the section it opens in a search
    bool sel = false;  // the row the arrow keys are on
    std::string icon = {};  // a picture before the name
    bool wide = false;      // swatches with words: more room for them
    bool bar = false;       // the swatches are the steps of one bar, as a volume control
    bool operator==(const Opt&) const = default;
};

// One line under a row, where the name does not say enough. nullptr: none.
const char* optionHint(const std::string& cmd) {
    static const std::unordered_map<std::string, const char*> kHints = {
        {"cl_predict_sound", "Your own jump and landing are heard at once, without waiting for the server."},
        {"cl_predict_knockback", "Your own rockets push you at once, without waiting for the server."},
        {"cl_predict_teleport", "You come out of a teleporter at once, without waiting for the server."},
        {"cl_predict_hook", "The grappling hook answers at once (servers that have it)."},
        {"cl_predict_players", "Other players are shown where they should be now, not where the last packet left them."},
        {"_cl_predict_lerp_time", "How long a corrected position takes to settle. Longer is smoother, shorter is truer."},
        {"teamcolor", "Sets shirt and pants colors for teammates on your screen."},
        {"enemycolor", "Sets shirt and pants colors for opponents on your screen."},
        {"r_teamskincolor", "Paints the whole teammate model one color. The server can forbid it."},
        {"r_enemyskincolor", "Paints the whole opponent model one color. The server can forbid it."},
        {"r_fullbrightskins", "Players shine in the dark. A server may limit it."},
        {"r_skincolormode", "How the single color covers the skin of the players above."},
        {"teamforceskins", "Each teammate wears a skin of their own, so you can tell who is who."},
        {"enemyforceskins", "Each opponent wears a skin of their own, so you can tell who is who."},
        {"teamskin", "The skin file that all your teammates wear on your screen."},
        {"enemyskin", "The skin file that all your opponents wear on your screen."},
        {"noskins", "Off: everybody wears the model's own skin."},
        {"v_contentblend", "How strongly the view takes the color of the water, slime or lava you are in."},
        {"vid_displayfrequency", "How many times a second the monitor draws, in fullscreen. The highest is the best for playing."},
        {"fx_size", "Smaller particles hide less of the opponent."},
        {"fx_time", "Shorter ones leave the view clear sooner."},
        {"r_drawviewmodel", "The weapon you hold, at the bottom of the screen."},
        {"r_shaftglow", "The light around the bolt. Less of it leaves the view clearer."},
        {"cl_rollangle", "The view tilts a little to the side you move to."},
        {"v_kicktime", "The view shakes for a moment when you are hit."},
        {"v_damagecshift", "The red on the screen when you are hit."},
        {"cl_bonusflash", "The yellow blink when you take an item."},
        {"v_gunkick", "The view jumps back a little with each shot."},
        {"cl_deadbodyfilter", "Hide the dead, so that they are not taken for the living."},
        {"cl_backpackfilter", "Hide the packs that the dead leave behind."},
        {"cl_gibfilter", "Hide the pieces of whoever blew up."},
        {"cl_muzzleflash", "The light of each shot."},
        {"r_dynamic", "Rockets, explosions and shots light up the walls near them."},
        {"fx_alpha", "Every effect of ours, fainter or as it was made."},
        {"fx_explosions_alpha", "How much an explosion hides of what is behind it."},
        {"gl_simpleitems", "Flat pictures are easy to tell apart from far. Those of nQuake are the ones of ezQuake's simple items."},
        {"gl_polyblend", "All the colors that cover the screen: hits, items, powerups, water."},
        {"cl_bob", "The view goes up and down with each step."},
        {"scr_autoid", "Name, life, armor and weapon over players, when you watch or see a demo."},
        {"scr_damage_floating", "The damage you did jumps off whoever you hit (servers that tell it)."},
        {"scr_damage_hitbeep", "A short beep at each hit (servers that tell it)."},
        {"r_tracker_streaks", "Shows who frags several times without dying."},
        {"show_speed", "Your speed in Quake units a second. Running is 320."},
        {"cl_smartjump", "Under water, the jump key also swims up."},
        {"m_accel", "Off: the same hand movement always turns the same."},
        {"mouse_test", "Move the mouse in quick circles for five seconds: how many reports a second really arrive, and whether some are missing."},
        {"m_hz", "The rate your mouse is set to. The mouse's own program sets it, no game can; with it chosen here, the test tells you when less arrives."},
        {"cl_weaponhide_axe", "What you hold after firing: whoever kills you gets less in your pack."},
        {"r_viewpreselgun", "The weapon in hand changes when you choose it, not when you fire."},
        {"s_ambientlevel", "The wind under the open sky and the water near a pool, as loud as the map says for the place you are in."},
        {"cl_staticsounds", "The hum of the map: torches, water, machines."},
        {"cl_confirmquit", "Asks before it closes the game."},
        {"con_timestamps", "The time of day before each message."},
        {"sys_inactivesleep", "Uses less of the PC while you are in another window."},
        {"match_auto_record", "A demo of each match, saved by itself in qwnext/demos."},
        {"match_auto_sshot", "A picture of the scoreboard at the end of each match."},
        {"r_newart_items", "Armor, health, ammo and powerups on the map."},
        {"r_playermodel", "Any player.mdl you have: put it in qwnext/progs/players under a name of your choice."},
        {"hud_preset", "A whole HUD in one click. Yours is kept: My own brings it back."},
        {"hud_pictures", "Numbers, faces and weapons of this HUD."},
        {"tp_loc_color", "In team messages the place wears the color of its item: red armour, quad, water."},
        {"cl_nopred", "Your view answers the keys at once. Off: only after your ping."},
        {"cl_predict_half", "Half: they overshoot less when they turn, but your aim must lead them."},
        {"cl_predict_scale", "Players who stand or start to move tremble less."},
        {"cl_predict_lerp", "What happens when a player was not where we guessed. Off: a jump to the right place."},
        {"cl_nopred_weapon", "Shots show at once instead of after your ping. Off turns off all of the weapon rows below."},
        {"cl_predict_weaponsound", "With antilag 1: only on servers that make up for your ping (sv_antilag 1)."},
        {"cl_predict_projectiles", "With antilag 1: only on servers that make up for your ping (sv_antilag 1)."},
        {"cl_predict_beam", "Your own lightning follows the crosshair without delay."},
        {"cl_predict_explosions", "Your rocket explodes on a wall without waiting for the server."},
        {"cl_predict_smoothview", "How slowly your view goes to the right place after a hit or a lost packet."},
        {"cl_predict_buffer", "More: fewer wrong guesses, later shots."},
        {"cl_predict_legacy", "For high pings: shows shots only as early as the server can make up for."},
        {"cl_csqc", "The module of KTX servers. Takes effect when you join again."},
        {"cl_pext_ezcsqc", "For antilag 1 servers without a module. Takes effect when you join again."},
        {"spectator", "Used by connect and the Home page. In the server list, Play and Watch decide."},
        {"ruleset", "ezQuake's. Limits effects and models while you play. Changes only outside a server."},
        {"gl_consolefont", "The letters of the console, the chat and the HUD. Off: the text font. More of them go in qw/textures/charsets."},
        {"teamcolor", "Paints your whole team in one color, only on your screen."},
        {"enemycolor", "Paints every enemy in one color, only on your screen."},
        {"video_test", "Tries the qualities above on a map, from the prettiest down, and stays with the first that runs smoothly here."},
        {"r_newart", "Map, weapons, items and players together."},
        {"cfg_reset", "Back to the defaults: keys, HUD, video, sound. Only your name stays."},
        {"vsync", "On avoids tearing, but adds mouse delay."},
        {"vid_width", "In fullscreen only."},
        {"scr_netwarning", "How long it has been silent, and when the game gives up (cl_timeout)."},
        {"r_netgraph", "Ping of each answer of the server, what was skipped or held back, and what it means. Only while connected."},
        {"cl_delay_packet_target", "Raises your ping to this one, to play even with someone far away. The others are told, and it cannot change during a match."},
        {"cl_c2sdupe", "Every packet already carries your last three moves. On a line that loses packets, copies help a little more, for more upload."},
        {"cl_autoshownick", "The server writes who it is, on servers that have shownick (KTX)."},
        {"sys_highpriority", "High helps when other programs are busy."},
        {"sys_disablewinkeys", "Pressed by accident it would leave the match. In the menu it always works."},
        {"cl_socd", "Anything but Stop helps to strafe: the others are told in the chat, and it cannot change during a match."},
        {"cl_steadysend", "With an FPS limit, your moves leave every 13 ms, not only when a frame is drawn."},
        {"fps_match", "Rates where the 77 steps a second of QuakeWorld and your monitor fall together. Pick one that your PC always reaches. The last one is for monitors with G-Sync or FreeSync turned on."},
        {"r_lowlatency", "Shortens the delay from the mouse to the screen, on any card. On does not lower the FPS in our tests. Maximum has the least delay and costs up to half of them when nothing limits them."},
        {"renderscale", "Below 100%: drawn smaller and enlarged by FSR, for older cards. Above: drawn larger, for a low resolution at a high refresh rate. HUD always sharp."},
        {"r_fsr", "FSR 1 sharpens the enlargement when the 3D resolution is below 100%. FSR 2 builds each picture from several frames: fewer jagged edges, at 100% too, for more work of the card. It takes the place of MSAA and FXAA."},
        {"vid_framebuffer_fxaa", "Much lighter than MSAA, a little softer. The HUD stays sharp."},
        {"r_shadows", "Soft and round, they show how high somebody is jumping."},
        {"gl_coronas", "A halo in front of the lamps in the walls and ceilings of the map."},
        {"r_refraction", "See-through water bends what lies under it, foams along the walls, and mirrors the room. Needs a water opacity below 100%."},
        {"gl_caustics", "The net of light that waves draw on walls and floors under water and slime."},
        {"gl_powerupshells", "A bright line around whoever carries them: blue, red, or purple for both."},
        {"r_msaa", "Smooths edges. High values cost fps."},
        {"gl_texturemode", "Smooth blends the dots of a texture up close; square shows each one."},
        {"gl_modulate", "Only walls and floors, lamps included. Gamma and contrast change everything."},
        {"r_fx_fog", "Things far away fade into a color. It hides distant players: off for a match."},
        {"gl_loadlitfiles", "Lamps, lava and slime light the walls in their own colors, in maps that come with them or have a .lit file beside."},
        {"gl_lumatextures", "Lamps, screens and gun lights keep their own light in the dark. Off, they are lit like the rest."},
        {"gl_smoothmodels", "The light on weapons, items and players comes from above and one side, so their shape shows. Even: every side the same."},
        {"gl_playermip", "Players in plainer colors stand out more. At the last step each one is almost a single color per part of the body."},
        {"gl_miptexlevel", "Less detail on walls and floors makes players easier to see. Shows most with Quake's own textures."},
        {"r_anisotropy", "Keeps floors and walls sharp far away. Costs almost no fps."},
        {"cfg_load", "One click puts all of it in use: keys, mouse, HUD, graphics. The files are in the folder qwnext/configs."},
        {"cfg_import", "Pick your config.cfg. What QWNext knows is brought over; the file itself is not touched."},
        {"cfg_save", "Type a name after cfg_save and press Enter. It shows in the list above."},
        {"cfg_reset undo", "Brings back what you had before the last load, import or reset."},
        {"cfg_reset", "Everything as QWNext comes, but your name."},
        {"cl_multiview", "Watch two or four players at once. Works where the server recorded everyone: .mvd demos and QTV."},
        {"hud_teamholdbar_show", "In demos and QTV, with the broadcast HUD or ezQuake's: a place is of the team that passed there last, for ten seconds. In a duel, of the player."},
        {"con_funchars_mode", "g r y b w: colored lights. Numbers: yellow. Also brackets, bars and arrows. For messages, in the console."},
        {"cl_sayfilter_sendboth", "Each teammate reads the one that their ezQuake filter asks for. Two messages count twice for the server's flood limit."},
        {"cl_hudswap", "With the steel plates and the League style. The ezQuake elements go anywhere with the editor."},
        {"cfg_folder", "In the user folder they stay when the game is deleted, and every QWNext of this user has the same ones. All of them are copied; what was there stays as .old."},
        {"gl_flashblend", "The ball needs QWNext's own effects."},
        {"r_bloom_tonemap", "Needs Bloom."},
        {"demo_mvdz", "Keeps demos of the hub and of QWLeague as .mvdz: nothing is lost, and they play the same. Other programs may not open them yet; demo_unpack NAME brings the .mvd back."},
        {"mvd_status", "Armors, mega healths, rocket launchers and lightning guns, deaths, and how long and how good their lives were. For .mvd demos."},
        {"freelook", "Walking: the mouse only turns; pushing it forward or back walks, as in the first years of Quake."},
        {"cl_mvinset", "Small windows: one player fills the screen and the others stay in a corner over it. Four players side by side are four quarters."},
        {"demo_getmaps", "When you open a demo of a map that you do not have, it comes from maps.quakeworld.nu and the demo starts."},
        {"demo_capture_fps", "Record video, in the buttons over a demo, or demo_capture start: an AVI in qwnext/capture, no frame lost however slow. Esc stops."},
        {"viewer_follow", "Entering a server to watch: behind a player at once, with their HUD, or with the camera free as in ezQuake. Attack changes between the two."},
        {"viewer_keys", "Your binds rest while a broadcast is on screen, and the keys below control it. They come back when you play. The free camera still flies with your keys."},
        {"viewer_panel", "Time line, split screen, cameras and pieces of the screen, as buttons over the game while you watch."},
        {"gl_spec_xray", "Watching a demo or QTV: players behind walls show in the color of their shirt."},
        {"viewer_heat", "Over the small map of a demo: where the player on camera, their team or everyone was during the whole match."},
        {"viewer_map", "The map in the corner of the broadcast HUD: who is where, where they look, and which items are up."},
        {"hud_broadcast", "The screen made for viewers: score, clock, both teams and the player on camera. For games opened on the Broadcast page; Watch in Servers keeps your own HUD."},
        {"hud_team", "While you play, only if the server sends it (KTX, team overlay). In demos and as a spectator of all, always. ezQuake's list needs the HUD style of ezQuake elements."},
        {"cl_maxfps", "No limit gives the lowest delay; a limit keeps the PC cooler."},
        {"r_texturecache", "Keeps a copy of the new textures as the card reads them: maps open sooner and take less video memory. Up to 4 GB of disk."},
        {"gl_max_size", "Largest side of a texture. 1024 takes less than half of the video memory; a small card never gets more than it holds."},
        {"r_newart_world", "Switches between the new QWNext art and the original Quake art."},
        {"r_sky3d", "Clouds with volume, in the colors of the map's sky."},
        {"cl_weaponpreselect", "With the shot: the key only chooses, and the weapon comes when you fire. Dying before that drops the smaller one."},
        {"cl_weaponhide", "The shotgun or the axe comes back by itself, so a death does not drop your rocket launcher."},
        {"ignore_flood", "Hides a line that somebody repeats within ignore_flood_duration seconds."},
        {"cl_fakename", "A short name that only your team reads before what you write. To go back to your own: cl_fakename \"\""},
        {"w_switch", "The server does it, for weapons on the floor and in backpacks. Off, you choose with the keys."},
        {"allow_scripts", "Keys and scripts that turn the view by themselves. Simple ones: no quick turns. Off: no quick looking up and down either."},
        {"rate", "For a slow connection. Each server has its own limit too."},
        {"cl_nolerp", "As it arrives shows each packet raw, in steps. Filled in moves smoothly from one to the next."},
        {"cl_rollspeed", "The speed to the side at which the view leans all the way."},
        {"scr_viewsize", "Elements placed on the bar or above it go along. In the console: sizeup and sizedown."},
        {"scr_coloredtext", "Off, colored messages come in plain letters."},
        {"msg_filter", "Your own lines are always shown, and so is what the server says."},
        {"s_desiredsamples", "Takes effect at once, and the console says the delay you got. If the sound crackles, choose a later one."},
        {"s_khz", "The same as the sound card saves it a conversion. Takes effect at once."},
        {"mvd_autotrack_lockteam", "The automatic camera changes player only inside the team you are watching."},
        {"log_readable", "Plain text opens well in any program."},
        {"cl_r2g", "Only the drawing changes: it flies and hits as a rocket."},
        {"exec", "Type the name of the file and press Enter. It is looked for in qwnext/configs, qwnext, qw and id1."},
        {"vid_flashonactivity", "While you are in another program: somebody wrote, or your match began."},
        {"texturepack", "Put each set in its own folder: qwnext/textures/packs/MAP/NAME, or packs/all/NAME for every map. What a set lacks comes from the choice above."},
        {"r_skyname", "A sky of pictures in place of clouds. More of them go in qwnext/env, six files each: NAMErt, NAMEbk, NAMElf, NAMEft, NAMEup and NAMEdn."},
        {"cl_sayfilter_coloredtext", "Some servers and older clients show the color codes as letters."},
        {"cfg_autosave", "Only when I ask: a bar in Settings offers Save or Undo. What was not saved when you quit stays in unsaved.cfg (cfg_load unsaved)."},
        {"cfg_backup", "qwnext.cfg.bak, beside your settings: as they were when the game opened, at most once a day."},
        {"vid_vulkan_device", "For a computer with two cards. The other one takes over the next time QWNext opens."},
        {"race_save", "Every run that gets to the end is saved with its time. The console command races lists them."},
        {"race_guide", "In a speed jump run, a green line on the floor shows the way of the best run, with an arrow where it jumped."},
        {"race_speeds", "In a speed jump run, a list at the right: each jump, what it gained and your record at the same jump."},
        {"cl_savehistory", "The arrow keys of the console bring back what you typed the last time you played. Lines with a password are never kept."},
        {"sys_disable_alt_enter", "Turn off if you press Alt and Enter while you play."},
        {"cl_window_caption", "The name of the window says the map and how many play."},
        {"cl_fakeshaft", "The server says where the bolt is a few times a second. Following your crosshair looks right as you turn."},
        {"qtv_buffertime", "Watching over QTV: seconds kept in hand, so that a slow moment of the network does not stop the picture."},
        {"demo_autoplay", "Five seconds after the final score. The commands demo_next and demo_prev change demo at any time."},
        {"scr_scoreboard_afk", "In the scoreboard: (chat) has the console, the menu or a message open, (afk) is in another window."},
        {"r_shaftlook", "The bolt itself. Ours is thin and covers less of the target."},
        {"menu_player_weapon", "What your player holds on the Home page, with the skin chosen in Weapons."},
        {"menu_player_ours", "Which of our Rangers stands on this page. Remaster is the closest to Quake's own. It changes nothing in the game."},
        {"menu_sounds", "Buttons, pages, a match found and the moment you enter a game."},
        {"menu_color", "Of the buttons and of what is chosen, in every theme. Pick one or mix yours below."},
        {"menu_pointer", "The shard of our Q, in the color of the menu. It lights up over what can be clicked, and a ring shows where you clicked."},
        {"menu_textsize", "Small letters change most and titles least, so everything keeps its place."},
        {"scr_textsize", "Chat, server messages and the words in the middle of the screen, in the font or the charset you use. The rest of the HUD stays as it is."},
        {"con_textsize", "Only the letters: the console keeps its height."},
        {"menu_sparks", "Behind your player, on the first page of the menu."},
        {"menu_logo", "The Q of the logo is our Quad: it turns, stands still, or is a flat drawing."},
        {"menu_league", "The page of qwleague.com: its ladder, its matches with their demos, your account and its queue."},
        {"share", "Graphics card, processor, memory, system, resolution, graphics, map and fps. No name, no server, no config. It helps us make the game faster."},
        {"share_forget", "Deletes it from our service and sends nothing more."},
        {"league_alert", "With a sound, over whatever you are doing: a match not accepted in time counts against you."},
        {"menu_player", "Your player on the Home page, in your colors and skin, with your name. He can look at the mouse, turn around, or stand still."},
        {"cl_chatstatus", "The same mark beside your own name, on the screens of the others."},
        {"cl_floodprot", "Servers silence whoever writes too much. This stops the message before it goes and says how long to wait (4 in 4 seconds: cl_fp_messages, cl_fp_persecond)."},
        {"cl_update", "Looks for a new version when the client opens. Never during a game; your settings, maps and art stay as they are."},
        {"r_fastsky", "One flat color, no clouds."},
        {"r_fastturb", "Water, lava and slime in one flat color, no waves."},
        {"gl_outline_use_player_color", "With outlines on models: each player and the weapon in hand get a line in the color of the shirt."},
        {"tp_tooksilent", "A message that says what you took ($took) is not sent when you took nothing lately."},
        {"tp_pointsilent", "A message that says what you point at ($point) is not sent when there is nothing there."},
        {"cl_onload", "The first thing on screen when the client opens without a server or a demo."},
        {"gl_outline", "Dark lines around players and items, and along the edges of the map."},
        {"r_drawflat", "The map in flat colors: everything, only floors and ceilings, or only walls."},
        {"r_floorcolor", "With \"Without textures\". The first one keeps the average color of each texture."},
        {"r_drawflat_mode", "With \"Without textures\": one color, the texture dyed in it, or the color with only the light and dark of the texture."},
        {"cl_safestrafe", "Stops for this many commands before strafing to the other side. Servers with safestrafe ask for it by themselves."},
        {"r_wallcolor", "With \"Without textures\". The first one keeps the average color of each texture."},
        {"r_fullbright", "Removes the shadows of the map."},
        {"r_wateralpha", "In a match, only as far as the server allows (watervis)."},
        {"r_watercolor", "Water surface. Another color: r_watercolor R G B in the console."},
        {"r_underwatercolor", "The tint of the screen when you dive."},
        {"r_particles", "Classic means Quake's little squares. The looks below are QWNext's own."},
        {"fx_*", "Changes every look below at once."},
        {"fx_amount", "Sparks, smoke, fire and drops. Fewer show more of the enemy and cost less."},
        {"gl_weather_rain", "It falls only where the map has sky straight above."},
        {"v_viewheight", "Where your eyes are. Other than Quake's own it also stops the view bob."},
        {"cl_smartspawn", "The attack key brings you back without a shot on arrival."},
        {"vid_minimize_on_focus_loss", "For full screen, when another window takes the keyboard."},
        {"fx_marks", "Glowing cracks, burns and blood that the new looks leave for a few seconds."},
        {"fx_explosions", "Plasma: glowing balls and waves. Fire and smoke: flames, smoke and sparks."},
        {"fov_natural", "A wide field of view without stretched sides: what is at the edge keeps its shape, and the middle grows. It draws more pixels, so it costs FPS."},
        {"r_bloom", "Explosions and strong lights spread a glow around them."},
        {"cl_bestroute", "For far servers. Asks the QuakeWorld proxies of the world for a shorter way; takes about two seconds when connecting."},
        {"cl_net_clientport", "Always the same UDP port, for a router with a rule for it. With one, no best route is looked for. The next connection uses it; cl_net_clientport takes any number."},
        {"cl_portpingprobe_enable", "Tries 24 ports of yours for less than a second and keeps the one with the lowest ping."},
        {"cl_run", "Always moves at full speed."},
    };
    const auto it = kHints.find(cmd);
    return it == kHints.end() ? nullptr : it->second;
}

// The status bar's weapon strip: QW IT_ bits of stats[15], highlighted on stats[10] (STAT_ACTIVEWEAPON).
struct Weapon {
    std::string key, name, ammo, icon;
    bool owned = false, active = false;
    bool operator==(const Weapon&) const = default;
};

struct Segment {  // a piece of a demo's length on the Demos page
    std::string cmd;
    bool past = false;
    std::string high = "4dp";  // how many frags fell in it
    bool operator==(const Segment&) const = default;
};
struct Moment {  // of a demo, below its timeline
    std::string cmd, time, kind, who, what, left;  // left: its place on the line
    bool past = false;
    bool operator==(const Moment&) const = default;
};
struct Piece2 {  // of the screen for viewers: a button that turns it on and off
    std::string name, cmd;
    bool on = false;
    bool operator==(const Piece2&) const = default;
};
struct WatchView {
    bool on = false, live = false, demo = false, automatic = false, free = false, paused = false;
    std::string title, time, length, speed;
    bool canSplit = false;
    int views = 1;
    bool director = false;
    std::string split;
    bool hud = false;
    int heat = -1, xray = -1;
    bool map3d = false;
    bool operator==(const WatchView&) const = default;
};

struct Screens::Impl {
    WatchView watch;
    std::vector<Piece2> hudPieces;
    bool freeCamera = false;
    std::vector<std::string> dropped;  // pictures to let go of once nothing shows them
    std::vector<Moment> itemTicks;     // red armors and mega healths, below the time line
    Rml::ElementDocument* viewerDoc = nullptr;
    Rml::ElementDocument* editDoc = nullptr;  // the HUD editor
    struct Edit {
        std::string name, size, back, round, clear, look, x = "0px", y = "0px";
        bool undo = false, redo = false, starts = false, left = true, busy = false;
        bool operator==(const Edit&) const = default;
    } edit;
    std::vector<HudEditPage::Piece> editPieces;
    std::string editAbout;  // what the one under the mouse, in the list, shows
    std::vector<WatchState::Player> watchPlayers;
    std::vector<Segment> segments;
    std::vector<Moment> moments, events;  // the ticks; the list below them
    std::string eventKind;                // of the list: "" the moments, "mine" the deaths with the player on camera, "all" every death
    std::vector<Card> cards, tiles, crowd;  // Servidores, as a list and as pictures; Início
    Card quick;                             // the closest server with people and a place left
    std::string view;                       // menu_serverview: cards or list
    std::map<std::string, std::string> shots;  // by map, "game:..." or empty
    const std::string& shotOf(const std::string& map) {
        const auto [it, fresh] = shots.try_emplace(map);
        if (fresh && files && !map.empty() && map.find_first_not_of("abcdefghijklmnopqrstuvwxyz0123456789_-") == std::string::npos)
            for (const char* ext : {".jpg", ".png", ".tga"})
                if (it->second.empty() && files("textures/levelshots/" + map + ext)) it->second = "game:textures/levelshots/" + map + ext;
        return it->second;
    }
    Rml::String filter = "all";  // servers page: all, 1on1, 2on2, 4on4, ffa, or "players" (someone playing); UI-only state
    std::string query, sort = "players", selected;  // search text, column sorted by, address of the selected row
    bool sortUp = false, scrollToSel = false, listRead = false;
    Card sel;  // the selected server, empty address when none
    std::vector<Person> people;
    std::vector<Rule> rules;
    std::string watchers;
    std::vector<DemoFile> demos, allDemos;  // the rows that match the search; every demo found
    std::vector<DemoFile> recent;           // Início: the newest ones
    std::vector<std::string> maps;          // every map of this computer
    std::vector<Card> mapTiles;             // Início: those of the chosen set that match what was typed
    std::string mapSet = "played", mapFirst, mapsFor = "-";  // the set, the map that Enter opens, what the tiles were made for
    int mapsMore = 0, mapsShown = 48;
    // Servidores: under a mouse about to click nothing changes place, or the click would go to another server.
    std::vector<std::string> order;  // the rows as they are
    std::string orderFor;            // the page, filter, search and column they are for
    std::chrono::steady_clock::time_point freeUntil{}, aimedAt{};
    bool aiming = false;
    void makeMaps(const std::string& typed);
    void showShots();
    size_t shotsNext = 0;
    std::vector<WeaponSkin> skins;
    std::map<std::string, int> frags;
    std::string me;                         // Início: the player's name and team
    bool demoHub = false;
    std::string demoQuery, demoSel;         // search text, path of the selected demo
    std::vector<JumpCourse> jumps, allJumps;  // the rows that match the search; every course
    std::vector<JumpRun> jumpRuns;
    LeagueView league;
    bool leagueTab = true;
    JumpCourse jumpNow;
    std::string jumpQuery;
    std::string& typed() { return page == "jump" ? jumpQuery : page == "settings" && !cfgNaming.empty() ? cfgName : page == "settings" ? cfgQuery : page == "demos" ? demoQuery : query; }
    void typedChanged() {
        optsFresh = 4;
        if (!cfgNaming.empty()) {  // as cfg_save takes it
            std::string ok;
            for (const char c : cfgName)
                if (std::isalnum(static_cast<unsigned char>(c)) || c == '-' || c == '_') ok += static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
                else if (c == ' ') ok += '-';
            cfgName = ok.substr(0, 32);
        }
        for (const char* v : {"query", "cfg_query", "demo_query", "jump_query", "cfg_name"}) menuModel.DirtyVariable(v);
        if (page == "demos") filterDemos();
        if (page == "jump") filterJumps();
    }
    void filterJumps() {
        jumps.clear();
        for (const JumpCourse& j : allJumps) if (wordsMatch(j.map + ' ' + j.name, jumpQuery)) jumps.push_back(j);
        menuModel.DirtyVariable("jumps");
    }
    void filterDemos() {
        demos.clear();
        for (const DemoFile& d : allDemos)
            if (wordsMatch(d.name + ' ' + d.folder + ' ' + d.date, demoQuery)) demos.push_back(d);
        auto at = std::find_if(demos.begin(), demos.end(), [&](const DemoFile& d) { return d.path == demoSel; });
        if (at == demos.end()) at = demos.begin();
        if (at != demos.end()) at->sel = true;
        menuModel.DirtyVariable("demos");
    }
    std::string browse;  // line above the cards: counting or empty
    std::string chosen, command, stab = "cfgs", capture;
    std::string cfgQuery;  // search text of the Ajustes page
    std::string cfgNaming, cfgName;  // My configs: "+" while the name of a new one is typed, or the config being renamed
    std::string cfgDoomed;           // the one whose Delete was pressed once
    std::string nameLine() const {
        if (cfgNaming.empty() || cfgName.empty()) return "";
        return cfgNaming == "+" ? "cfg_new " + cfgName : cfgNaming == cfgName ? "" : "cfg_rename " + cfgNaming + " " + cfgName;
    }
    bool named(const std::vector<Screens::Config>& files) const {  // what was asked happened: the name is new in the list
        const auto in = [&](const std::vector<Screens::Config>& l) { return std::any_of(l.begin(), l.end(), [&](const Screens::Config& c) { return c.name == cfgName; }); };
        return in(files) && !in(configs);
    }
    void nameConfig(const std::string& what) {
        cfgNaming = what;
        cfgName = what == "+" ? "" : what;
        cfgDoomed.clear();
        for (const char* v : {"cfg_naming", "cfg_name"}) menuModel.DirtyVariable(v);
    }
    std::string optSel;    // command of the row the arrow keys are on, empty until one is pressed
    bool scrollToOpt = false;
    std::vector<Opt> opts;
    bool noOpts = false;
    int optsFresh = 0;  // frames in which the rows are worked out whatever the clock says: something was just clicked or typed
    std::chrono::steady_clock::time_point optsAt{};
    bool optsDue() {
        const auto now = std::chrono::steady_clock::now();
        if (optsFresh <= 0 && now - optsAt < std::chrono::milliseconds(100)) return false;
        if (optsFresh > 0) optsFresh--;
        optsAt = now;
        return true;
    }
    // The rows of the settings page are elements made here, each with only what it shows. As a data-for, with every kind of
    // control hidden in each button, changing section took up to 0.3 s.
    struct RowClick : Rml::EventListener {
        Impl* m = nullptr;
        std::string held;  // the bar the button went down on: it follows the mouse until the button is up
        void ProcessEvent(Rml::Event& ev) override;
    } rowClick;
    void showRows(std::vector<Opt> now);
    std::unique_ptr<RmlUi> ui;
    Rml::ElementDocument* menuDoc = nullptr;
    std::string uiDir, theme = "classico", lang = "en", font = "DejaVu Sans";
    std::string charset;  // its font family, empty = the text font
    std::vector<std::string> charsets = {"off"}, hudPictures = {"wad"};
    std::vector<Screens::Config> configs;
    std::string configLoaded;
    std::vector<WeaponSkin> bodies;
    bool museum = false;  // its map is here
    bool camquake = false;  // its models are here
    bool competitive = false;  // the walls made for matches are installed
    bool faithful = false;  // and the pictures of the remaster
    bool testOffer = false, shareAsk = false;
    int share = -1;
    std::string versionHere, versionThere, versionState;
    std::string updState, updVersion, updText;
    int updPercent = 0;
    std::string artState, artSize;
    int artPercent = 0;
    bool artVisible = false;
    std::vector<std::pair<std::string, std::string>> skinFiles;   // the same of skins/
    std::vector<std::string> skies;  // r_skyname
    std::vector<TexturePack> packs;
    std::string quitText = "Quit";
    int color = kMenuBlue;  // menu_color
    std::vector<std::pair<std::string, std::string>> crossFiles;  // name, where RmlUi finds it
    std::vector<std::string> fonts = {"DejaVu Sans", "Oxanium"};
    void applyFont() {
        for (Rml::ElementDocument* d : {menuDoc, conDoc, hudDoc, viewerDoc, editDoc})
            if (d) d->SetClass("league", theme == "qwleague"), d->SetClass("charset", d != menuDoc && d != viewerDoc && d != editDoc && !charset.empty()), d->SetClass("plain", d == menuDoc || d == viewerDoc || d == editDoc || charset.empty()), d->SetProperty("font-family", d != menuDoc && d != viewerDoc && d != editDoc && !charset.empty() ? charset : font);  // one family: RmlUi's fallback faces (DejaVu, CJK) fill missing glyphs
        textSizes();
    }
    std::unordered_map<std::string, std::string> tr;  // the same table RmlUi uses, for text built here
    const std::string& t(const std::string& s) const {
        const auto it = tr.find(s);
        return it == tr.end() ? s : it->second;
    }
    // Before and after a document is closed. RmlUi 6.3 runs the data views of a closed document once more if a variable
    // changes before the next update; the rows they make leave aliases behind, and later rows show the values of others.
    void settle() { ui->context().Update(); }
    Rml::ElementDocument* hudDoc = nullptr;
    Rml::ElementDocument* conDoc = nullptr;
    Rml::DataModelHandle conModel;
    std::vector<std::vector<TextRun>> conLines, notify, center;  // lines of coloured pieces
    std::vector<HudState::Label> labels;
    bool stats = false;
    std::string scoreFill = "#0a0d13f0";
    std::string scoreTitle, scoreInfo, scoreMove = "none", scoreLeft, scoreMargin, scoreFade;
    bool scoreHead = true, scoreBorder = true;
    bool grouped = false, dense = false;
    std::string spectators, spectatorLabel, speed, crossColor = "#ffffffd0", crossSize = "22dp";
    std::string conInput, conAfter;
    Rml::DataModelHandle menuModel, hudModel;
    // Bound copies: RmlUi reads these; frame() copies the client state in and marks what changed.
    bool myPlayer = true, logoModel = false, sparks = true;
    std::string cue;                  // what the menu should sound like now: a file of ui/sounds
    const void* under = nullptr;      // what can be pressed under the mouse; only compared, it may be gone
    std::string myTeam;
    std::string input, status, state, source, map, clock, player, fps, cross, rtc, rtcPlace, rtcBeside;
    int conSize = -1, conAlpha = -1;
    std::string conText, hudText;  // con_textsize and scr_textsize in use
    static float percent(const std::string& s) { return std::clamp(qw::realOf(s.c_str()), 50.0f, 300.0f); }
    void textSizes() {  // a charset takes its size from the family too, so that it grows by any share and not by whole pixels only
        const auto put = [&](Rml::ElementDocument* d, const char* id, float base, const std::string& size) {
            Rml::Element* e = d && !size.empty() ? d->GetElementById(id) : nullptr;
            if (!e) return;
            const float by = percent(size);
            e->SetProperty("font-size", std::to_string(base * by / 100) + "dp");
            if (charset.empty() || by == 100) e->RemoveProperty("font-family");
            else e->SetProperty("font-family", charset + "x" + std::to_string(static_cast<int>(by)));
        };
        put(conDoc, "con", 15, conText), put(hudDoc, "notify", 15, hudText), put(hudDoc, "center", 20, hudText);
    }
    std::string conBack;  // the picture behind the console
    bool bar = false;  // a source is open: the status bar shows
    int health = -1, armor = 0, ammo = 0, items = 0, active = 0, shells = 0, nails = 0, rockets = 0, cells = 0;
    bool scores = false;
    std::vector<HudState::Row> rows;
    std::vector<Weapon> weapons;
    struct Power {
        std::string icon, name;
        bool operator==(const Power&) const = default;
    };
    std::vector<Power> powers;
    struct Piece {  // of Quake's status bar
        std::string src, left, top, width, height;
        bool operator==(const Piece&) const = default;
    };
    struct Kill {
        std::string killer, icon, how, after, victim, look, left, right;  // icon: the weapon's picture, or how: the death in words
        bool operator==(const Kill&) const = default;
    };
    std::vector<Kill> kills;
    std::string killsSide = "right", killsSize = "15dp", killsGap = "0.2em", killsIconW = "2.93em", killsIconH = "1.33em";
    std::vector<Piece> pieces;
    std::vector<HudState::Frags> best;
    struct Mate {
        std::string name, place, color, look, health, armor, armorKind, bar, armorBar, gun, gun2, power;
        std::string placeColor = "#ffb060";
        bool operator==(const Mate&) const = default;
    };
    std::vector<Mate> team;
    HudState::Cast cast;
    std::string castGun;  // the weapon in hand
    std::string teamSide = "left";
    bool match = false, matchEnding = false;
    HudState::Frags sideA, sideB;
    bool alone = false;  // no menu, no console in the last frame
    bool rests = false;  // due() said no
    std::string matchTime, matchNote, matchWatching;
    int heldItems = -1;  // to see which weapons are new
    std::array<double, 7> since{};
    bool swapped = false, inServer = false, watches = false, gameRow = true;
    std::array<std::string, 3> took;
    std::string neo, healthFill = "0%", armorFill = "0%", ammoFill = "0%", ammoKind;  // hud_style arena, edge and core
    bool art = false, hasArt = false, flat = false;  // the HUD of steel plates; whether its pictures are there; hud_style league: the same pieces as flat panels
    std::string healthIcon, armorIcon, ammoIcon;
    std::function<std::optional<std::vector<uint8_t>>(const std::string&)> files;
    std::map<std::string, std::string> iconSkins;   // the skins weaponIcons was made for
    std::map<std::string, std::string> weaponIcons;  // by weapon, "game:..."
    void findIcons(const std::map<std::string, std::string>& worn) {
        if (!weaponIcons.empty() && worn == iconSkins) return;
        iconSkins = worn;
        for (const WeaponSet& w : qw::weapons()) {
            const auto it = worn.find(w.id);
            const std::string skin = it == worn.end() ? "" : "arsenal/" + std::string(w.id) + "/" + it->second + "/icon.png";
            weaponIcons[w.id] = "game:" + (!skin.empty() && files && files(skin) ? skin : "textures/hud/" + std::string(w.id) + ".png");
        }
    }
    std::string armorClass;  // green/yellow/red/""
    Display display;
    bool local = false;  // the maps of this computer, in the themes whose Home is a menu of words
    std::string page = "home";  // menu page (set by the document itself)
    bool unsaved = false, canResume = false, fullscreen = false, showHud = true, vsync = true;
    int fov = 90, scale = 100;
    std::string teamColor = "off", enemyColor = "off";
    std::string name;
    Menu::Action pending = Menu::Action::None;
};

namespace {
const std::pair<const char*, const char*> kPresets[] = {{"minimo", "Fastest"}, {"competitivo", "Fast (classic)"}, {"classico", "Faithful (classic)"}, {"limpo", "Competitive remastered"}, {"medio", "Medium"}, {"eyecandy", "Eyecandy"}, {"higheyecandy", "High eyecandy"}, {"maximo", "Maximum"}};  // from the plainest to the prettiest
const char* const kCrossColor[] = {"#ffffffd0", "#ff3b3b", "#3bff6a", "#ffe23b", "#3bd8ff", "#ff3bd8"};
static int menuColor(const std::string& text) {
    int c = -1;
    return Settings::parseRgb(text, c) && c >= 0 ? c : kMenuBlue;
}
static std::string rgbCss(int c) {
    char css[8];
    std::snprintf(css, sizeof css, "#%06x", static_cast<unsigned>(c & 0xffffff));
    return css;
}
const char* const kCrossColorName[] = {"White", "Red", "Green", "Yellow", "Cyan", "Pink"};
const char* const kCrossName[] = {"Off", "Cross", "Dot", "Circle"};
// cl_maxfps steps in the settings row: 0 (no cap) and the usual caps
int fpsStep(int cur, int d) {
    static const int steps[] = {0, 60, 77, 120, 144, 165, 240, 360, 500, 1000};
    int i = 0;
    for (int k = 0; k < 10; k++)
        if (steps[k] <= cur) i = k;
    return steps[std::clamp(i + d, 0, 9)];
}

std::string cycle(const std::vector<std::string>& list, const std::string& cur, int d) {
    if (list.empty()) return cur;
    size_t i = 0;
    for (size_t k = 0; k < list.size(); k++)
        if (list[k] == cur) i = k;
    return list[(i + list.size() + d) % list.size()];
}

template <class T>
void sync(Rml::DataModelHandle& m, const char* name, T& bound, const T& value) {
    if (bound == value) return;
    bound = value;
    m.DirtyVariable(name);
}
const char* actionId(Menu::Action a) {
    switch (a) {
        case Menu::Action::Open: return "open";
        case Menu::Action::Resume: return "resume";
        case Menu::Action::Quit: return "quit";
        case Menu::Action::Refresh: return "refresh";
        case Menu::Action::ToggleFullscreen: return "fullscreen";
        case Menu::Action::ToggleHud: return "hud";
        case Menu::Action::ToggleVsync: return "vsync";
        case Menu::Action::FovDown: return "fov-down";
        case Menu::Action::FovUp: return "fov-up";
        case Menu::Action::TeamColor: return "teamcolor";
        case Menu::Action::ScaleDown: return "scale-down";
        case Menu::Action::ScaleUp: return "scale-up";
        case Menu::Action::EnemyColor: return "enemycolor";
        default: return "";
    }
}
}  // namespace

std::unique_ptr<Screens> Screens::create(Renderer& r, const std::string& uiDir, const std::string& font, int width, int height,
                                         std::string& err) {
    std::unique_ptr<Screens> s(new Screens);
    s->impl_ = std::make_unique<Impl>();
    Impl& m = *s->impl_;
    // an explicit font wins; else the selected UI folder's DejaVu; else the system font (never the working directory)
    std::string mainFont = font.empty() ? defaultFontPath() : font;
    if (FILE* f = font.empty() ? std::fopen((uiDir + "/fonts/DejaVuSans.ttf").c_str(), "rb") : nullptr) {
        std::fclose(f);
        mainFont = uiDir + "/fonts/DejaVuSans.ttf";
    }
    m.ui = RmlUi::create(r, mainFont, width, height, err, uiDir + "/fonts");
    if (!m.ui) return nullptr;
    Rml::Context& ctx = m.ui->context();

    Rml::DataModelConstructor mc = ctx.CreateDataModel("menu");
    mc.Bind("input", &m.input);
    mc.Bind("status", &m.status);
    mc.Bind("can_resume", &m.canResume);
    mc.Bind("local", &m.local);
    mc.Bind("in_server", &m.inServer);
    mc.Bind("watches", &m.watches);
    mc.Bind("game_row", &m.gameRow);
    mc.Bind("test_offer", &m.testOffer);
    mc.Bind("share_ask", &m.shareAsk);
    mc.Bind("version_here", &m.versionHere);
    mc.Bind("version_there", &m.versionThere);
    mc.Bind("version_state", &m.versionState);
    mc.Bind("upd_state", &m.updState);
    mc.Bind("upd_version", &m.updVersion);
    mc.Bind("upd_text", &m.updText);
    mc.Bind("upd_percent", &m.updPercent);
    mc.Bind("art_state", &m.artState);
    mc.Bind("art_size", &m.artSize);
    mc.Bind("art_percent", &m.artPercent);
    mc.Bind("art_visible", &m.artVisible);
    mc.Bind("unsaved", &m.unsaved);
    mc.Bind("page", &m.page);
    mc.Bind("quit_text", &m.quitText);
    mc.Bind("browse", &m.browse);
    mc.Bind("name", &m.name);
    mc.Bind("fullscreen", &m.fullscreen);
    mc.Bind("show_hud", &m.showHud);
    mc.Bind("vsync", &m.vsync);
    mc.Bind("fov", &m.fov);
    mc.Bind("teamcolor", &m.teamColor);
    mc.Bind("scale", &m.scale);
    mc.Bind("enemycolor", &m.enemyColor);
    if (auto p = mc.RegisterStruct<Person>()) {
        p.RegisterMember("name", &Person::name);
        p.RegisterMember("team", &Person::team);
        p.RegisterMember("frags", &Person::frags);
        p.RegisterMember("ping", &Person::ping);
        p.RegisterMember("top", &Person::top);
        p.RegisterMember("bottom", &Person::bottom);
    }
    mc.RegisterArray<std::vector<Person>>();
    if (auto c = mc.RegisterStruct<Card>()) {
        c.RegisterMember("addr", &Card::addr);
        c.RegisterMember("name", &Card::name);
        c.RegisterMember("map", &Card::map);
        c.RegisterMember("mode", &Card::mode);
        c.RegisterMember("players", &Card::players);
        c.RegisterMember("ping", &Card::ping);
        c.RegisterMember("live", &Card::live);
        c.RegisterMember("roster", &Card::roster);
        c.RegisterMember("state", &Card::state);
        c.RegisterMember("watching", &Card::watching);
        c.RegisterMember("sel", &Card::sel);
        c.RegisterMember("fav", &Card::fav);
        c.RegisterMember("busy", &Card::busy);
        c.RegisterMember("shot", &Card::shot);
        c.RegisterMember("tint", &Card::tint);
        c.RegisterMember("pcol", &Card::pingColor);
        c.RegisterMember("fill", &Card::fill);
        c.RegisterMember("watch", &Card::watch);
        c.RegisterMember("qtv", &Card::qtv);
        c.RegisterMember("left", &Card::left);
        c.RegisterMember("right", &Card::right);
    }
    mc.RegisterArray<std::vector<Card>>();
    if (auto r2 = mc.RegisterStruct<Rule>()) {
        r2.RegisterMember("key", &Rule::key);
        r2.RegisterMember("value", &Rule::value);
    }
    mc.RegisterArray<std::vector<Rule>>();
    mc.Bind("query", &m.query);
    mc.Bind("sort", &m.sort);
    mc.Bind("sort_up", &m.sortUp);
    mc.Bind("sel", &m.sel);
    mc.Bind("people", &m.people);
    mc.Bind("rules", &m.rules);
    mc.Bind("watchers", &m.watchers);
    mc.Bind("servers", &m.cards);
    mc.Bind("tiles", &m.tiles);
    mc.Bind("quick", &m.quick);
    mc.Bind("view", &m.view);
    mc.Bind("crowd", &m.crowd);
    mc.Bind("filter", &m.filter);
    if (auto d = mc.RegisterStruct<DemoFile>()) {
        d.RegisterMember("path", &DemoFile::path);
        d.RegisterMember("name", &DemoFile::name);
        d.RegisterMember("folder", &DemoFile::folder);
        d.RegisterMember("date", &DemoFile::date);
        d.RegisterMember("size", &DemoFile::size);
        d.RegisterMember("sel", &DemoFile::sel);
    }
    mc.RegisterArray<std::vector<DemoFile>>();
    mc.Bind("demos", &m.demos);
    if (auto j = mc.RegisterStruct<JumpCourse>()) {
        j.RegisterMember("map", &JumpCourse::map);
        j.RegisterMember("name", &JumpCourse::name);
        j.RegisterMember("best", &JumpCourse::best);
        j.RegisterMember("runs", &JumpCourse::runs);
        j.RegisterMember("pick", &JumpCourse::pick);
        j.RegisterMember("play", &JumpCourse::play);
        j.RegisterMember("watch", &JumpCourse::watch);
        j.RegisterMember("speeds", &JumpCourse::speeds);
        j.RegisterMember("last", &JumpCourse::last);
        j.RegisterMember("missing", &JumpCourse::missing);
        j.RegisterMember("sel", &JumpCourse::sel);
    }
    mc.RegisterArray<std::vector<JumpCourse>>();
    if (auto j = mc.RegisterStruct<JumpRun>()) {
        j.RegisterMember("place", &JumpRun::place);
        j.RegisterMember("time", &JumpRun::time);
        j.RegisterMember("gap", &JumpRun::gap);
        j.RegisterMember("date", &JumpRun::date);
        j.RegisterMember("top", &JumpRun::top);
        j.RegisterMember("cmd", &JumpRun::cmd);
    }
    mc.RegisterArray<std::vector<JumpRun>>();
    mc.Bind("jumps", &m.jumps);
    mc.Bind("jump_runs", &m.jumpRuns);
    mc.Bind("jump_now", &m.jumpNow);
    mc.Bind("jump_query", &m.jumpQuery);
    mc.Bind("recent", &m.recent);
    mc.RegisterArray<std::vector<std::string>>();
    if (auto l = mc.RegisterStruct<LeaguePlayer>()) {
        l.RegisterMember("place", &LeaguePlayer::place);
        l.RegisterMember("name", &LeaguePlayer::name);
        l.RegisterMember("country", &LeaguePlayer::country);
        l.RegisterMember("rating", &LeaguePlayer::rating);
        l.RegisterMember("record", &LeaguePlayer::record);
        l.RegisterMember("rate", &LeaguePlayer::rate);
        l.RegisterMember("form", &LeaguePlayer::form);
        l.RegisterMember("me", &LeaguePlayer::me);
    }
    mc.RegisterArray<std::vector<LeaguePlayer>>();
    if (auto l = mc.RegisterStruct<LeagueGame>()) {
        l.RegisterMember("id", &LeagueGame::id);
        l.RegisterMember("left", &LeagueGame::left);
        l.RegisterMember("right", &LeagueGame::right);
        l.RegisterMember("score", &LeagueGame::score);
        l.RegisterMember("mode", &LeagueGame::mode);
        l.RegisterMember("maps", &LeagueGame::maps);
        l.RegisterMember("date", &LeagueGame::date);
        l.RegisterMember("won", &LeagueGame::won);
        l.RegisterMember("demo", &LeagueGame::demo);
    }
    mc.RegisterArray<std::vector<LeagueGame>>();
    if (auto l = mc.RegisterStruct<LeagueCup>()) {
        l.RegisterMember("name", &LeagueCup::name);
        l.RegisterMember("mode", &LeagueCup::mode);
        l.RegisterMember("state", &LeagueCup::state);
        l.RegisterMember("teams", &LeagueCup::teams);
    }
    mc.RegisterArray<std::vector<LeagueCup>>();
    if (auto l = mc.RegisterStruct<LeagueQueue>()) {
        l.RegisterMember("mode", &LeagueQueue::mode);
        l.RegisterMember("title", &LeagueQueue::title);
        l.RegisterMember("waiting", &LeagueQueue::waiting);
    }
    mc.RegisterArray<std::vector<LeagueQueue>>();
    if (auto l = mc.RegisterStruct<LeagueView::Mode>()) {
        l.RegisterMember("id", &LeagueView::Mode::id);
        l.RegisterMember("title", &LeagueView::Mode::title);
        l.RegisterMember("on", &LeagueView::Mode::on);
    }
    mc.RegisterArray<std::vector<LeagueView::Mode>>();
    if (auto l = mc.RegisterStruct<LeagueView::Map>()) {
        l.RegisterMember("name", &LeagueView::Map::name);
        l.RegisterMember("picks", &LeagueView::Map::picks);
        l.RegisterMember("bans", &LeagueView::Map::bans);
        l.RegisterMember("shot", &LeagueView::Map::shot);
        l.RegisterMember("mine", &LeagueView::Map::mine);
    }
    mc.RegisterArray<std::vector<LeagueView::Map>>();
    if (auto l = mc.RegisterStruct<LeagueSeat>()) {
        l.RegisterMember("name", &LeagueSeat::name);
        l.RegisterMember("rating", &LeagueSeat::rating);
        l.RegisterMember("team", &LeagueSeat::team);
        l.RegisterMember("ready", &LeagueSeat::ready);
        l.RegisterMember("me", &LeagueSeat::me);
    }
    mc.RegisterArray<std::vector<LeagueSeat>>();
    mc.Bind("lg_step", &m.league.step);
    mc.Bind("lg_busy", &m.league.busy);
    mc.Bind("lg_who", &m.league.who);
    mc.Bind("lg_pass", &m.league.pass);
    mc.Bind("lg_field", &m.league.field);
    mc.Bind("lg_me", &m.league.me);
    mc.Bind("lg_rating", &m.league.rating);
    mc.Bind("lg_home", &m.league.home);
    mc.Bind("lg_cap", &m.league.cap);
    mc.Bind("lg_clock", &m.league.clock);
    mc.Bind("lg_what", &m.league.what);
    mc.Bind("lg_left", &m.league.left);
    mc.Bind("lg_quick", &m.league.quick);
    mc.Bind("lg_accepted", &m.league.accepted);
    mc.Bind("lg_modes", &m.league.modes);
    mc.Bind("lg_seats", &m.league.seats);
    mc.Bind("lg_pool", &m.league.pool);
    mc.Bind("lg_tab", &m.leagueTab);
    mc.Bind("lg_ladder", &m.league.news.ladder);
    mc.Bind("lg_games", &m.league.news.games);
    mc.Bind("lg_cups", &m.league.news.cups);
    mc.Bind("lg_queues", &m.league.news.queues);
    mc.Bind("lg_season", &m.league.news.season);
    mc.Bind("lg_open", &m.league.news.open);
    mc.Bind("lg_mode", &m.league.mode);
    mc.Bind("lg_region", &m.league.region);
    mc.Bind("lg_state", &m.league.state);
    mc.Bind("lg_join", &m.league.join);
    mc.Bind("lg_note", &m.league.note);
    mc.Bind("maps", &m.mapTiles);
    mc.Bind("map_set", &m.mapSet);
    mc.Bind("map_first", &m.mapFirst);
    mc.Bind("maps_more", &m.mapsMore);
    mc.Bind("me", &m.me);
    mc.Bind("my_player", &m.myPlayer);
    mc.Bind("logo_model", &m.logoModel);
    mc.Bind("sparks", &m.sparks);
    mc.Bind("my_team", &m.myTeam);
    mc.Bind("no_opts", &m.noOpts);
    mc.Bind("stab", &m.stab);
    mc.Bind("cfg_query", &m.cfgQuery);
    if (auto c = mc.RegisterStruct<Screens::Config>()) {
        c.RegisterMember("name", &Screens::Config::name);
        c.RegisterMember("when", &Screens::Config::when);
        c.RegisterMember("on", &Screens::Config::on);
        c.RegisterMember("asked", &Screens::Config::asked);
    }
    mc.RegisterArray<std::vector<Screens::Config>>();
    mc.Bind("configs", &m.configs);
    mc.Bind("cfg_now", &m.configLoaded);
    mc.Bind("cfg_naming", &m.cfgNaming);
    mc.Bind("cfg_name", &m.cfgName);
    mc.Bind("demo_query", &m.demoQuery);
    mc.Bind("demo_hub", &m.demoHub);
    if (auto w = mc.RegisterStruct<WatchView>()) {
        w.RegisterMember("on", &WatchView::on);
        w.RegisterMember("live", &WatchView::live);
        w.RegisterMember("demo", &WatchView::demo);
        w.RegisterMember("auto_on", &WatchView::automatic);
        w.RegisterMember("free", &WatchView::free);
        w.RegisterMember("paused", &WatchView::paused);
        w.RegisterMember("title", &WatchView::title);
        w.RegisterMember("time", &WatchView::time);
        w.RegisterMember("length", &WatchView::length);
        w.RegisterMember("speed", &WatchView::speed);
        w.RegisterMember("can_split", &WatchView::canSplit);
        w.RegisterMember("views", &WatchView::views);
        w.RegisterMember("director", &WatchView::director);
        w.RegisterMember("split", &WatchView::split);
        w.RegisterMember("hud", &WatchView::hud);
        w.RegisterMember("heat", &WatchView::heat);
        w.RegisterMember("xray", &WatchView::xray);
        w.RegisterMember("map3d", &WatchView::map3d);
    }
    if (auto p = mc.RegisterStruct<WatchState::Player>()) {
        p.RegisterMember("name", &WatchState::Player::name);
        p.RegisterMember("cmd", &WatchState::Player::cmd);
        p.RegisterMember("frags", &WatchState::Player::frags);
        p.RegisterMember("health", &WatchState::Player::health);
        p.RegisterMember("armor", &WatchState::Player::armor);
        p.RegisterMember("arms", &WatchState::Player::arms);
        p.RegisterMember("on", &WatchState::Player::on);
        p.RegisterMember("head", &WatchState::Player::head);
        p.RegisterMember("dead", &WatchState::Player::dead);
    }
    mc.RegisterArray<std::vector<WatchState::Player>>();
    if (auto s = mc.RegisterStruct<Segment>()) {
        s.RegisterMember("cmd", &Segment::cmd);
        s.RegisterMember("past", &Segment::past);
        s.RegisterMember("high", &Segment::high);
    }
    mc.RegisterArray<std::vector<Segment>>();
    if (auto s = mc.RegisterStruct<Moment>()) {
        s.RegisterMember("cmd", &Moment::cmd);
        s.RegisterMember("time", &Moment::time);
        s.RegisterMember("kind", &Moment::kind);
        s.RegisterMember("who", &Moment::who);
        s.RegisterMember("what", &Moment::what);
        s.RegisterMember("left", &Moment::left);
        s.RegisterMember("past", &Moment::past);
    }
    mc.RegisterArray<std::vector<Moment>>();
    mc.Bind("moments", &m.moments);
    mc.Bind("events", &m.events);
    mc.Bind("item_ticks", &m.itemTicks);
    mc.Bind("event_kind", &m.eventKind);
    if (auto h = mc.RegisterStruct<Piece2>()) {
        h.RegisterMember("name", &Piece2::name);
        h.RegisterMember("cmd", &Piece2::cmd);
        h.RegisterMember("on", &Piece2::on);
    }
    mc.RegisterArray<std::vector<Piece2>>();
    mc.Bind("hud_pieces", &m.hudPieces);
    if (auto h = mc.RegisterStruct<Screens::Impl::Edit>()) {
        using E = Screens::Impl::Edit;
        for (auto [name, member] : {std::pair{"name", &E::name}, {"size", &E::size}, {"back", &E::back}, {"round", &E::round}, {"clear", &E::clear}, {"look", &E::look}, {"x", &E::x}, {"y", &E::y}}) h.RegisterMember(name, member);
        for (auto [name, member] : {std::pair{"undo", &E::undo}, {"redo", &E::redo}, {"starts", &E::starts}, {"left", &E::left}, {"busy", &E::busy}}) h.RegisterMember(name, member);
    }
    mc.Bind("he", &m.edit);
    if (auto h = mc.RegisterStruct<HudEditPage::Piece>()) {
        h.RegisterMember("id", &HudEditPage::Piece::id);
        h.RegisterMember("name", &HudEditPage::Piece::name);
        h.RegisterMember("head", &HudEditPage::Piece::head);
        h.RegisterMember("about", &HudEditPage::Piece::about);
        h.RegisterMember("on", &HudEditPage::Piece::on);
        h.RegisterMember("sel", &HudEditPage::Piece::sel);
    }
    mc.RegisterArray<std::vector<HudEditPage::Piece>>();
    mc.Bind("he_pieces", &m.editPieces);
    mc.Bind("he_about", &m.editAbout);
    mc.Bind("watch", &m.watch);
    mc.Bind("watch_players", &m.watchPlayers);
    mc.Bind("segments", &m.segments);
    Impl* ip = &m;
    mc.BindEventCallback("action", [ip](Rml::DataModelHandle, Rml::Event& ev, const Rml::VariantList& args) {
        const Rml::String a = args.empty() ? "" : args[0].Get<Rml::String>();
        if (a == "cmd") {  // an Ajustes row: the client runs the line like a console command
            if (ev.GetType() == "dblclick" && ev.GetTargetElement() && ev.GetTargetElement()->GetTagName() == "button") return;  // Watch in a picture whose double click plays
            ip->command = args.size() > 1 ? args[1].Get<Rml::String>() : "";
            return;
        }
        if (a == "events") {
            ip->eventKind = args.size() > 1 ? args[1].Get<Rml::String>() : "";
            ip->menuModel.DirtyVariable("event_kind");
            return;
        }
        ip->optsFresh = 4;
        if (a == "configs") {  // from any page
            ip->page = "settings";
            ip->stab = "cfgs";
            ip->cfgQuery.clear();
            for (const char* v : {"page", "stab", "cfg_query"}) ip->menuModel.DirtyVariable(v);
            return;
        }
        if (a == "cfg-name") { ip->nameConfig(args.size() > 1 ? args[1].Get<Rml::String>() : ""); return; }
        if (a == "cfg-delete") {  // twice
            const std::string n = args.size() > 1 ? args[1].Get<Rml::String>() : "";
            if (ip->cfgDoomed == n) ip->command = "cfg_delete " + n;
            ip->cfgDoomed = ip->cfgDoomed == n ? "" : n;
            for (Screens::Config& c : ip->configs) c.asked = c.name == ip->cfgDoomed;
            ip->menuModel.DirtyVariable("configs");
            return;
        }
        if (a == "cfg-ok") { ip->command = ip->nameLine(); return; }
        if (a == "stab") {
            ip->nameConfig("");
            ip->stab = args.size() > 1 ? args[1].Get<Rml::String>() : "jogador";
            ip->cfgQuery.clear();
            ip->optSel.clear();
            ip->menuModel.DirtyVariable("stab");
            ip->menuModel.DirtyVariable("cfg_query");
            return;
        }
        if (a == "select") {
            ip->selected = args.size() > 1 ? args[1].Get<Rml::String>() : "";
            return;
        }
        if (a == "sort") {  // the same column again turns it around
            const std::string by = args.size() > 1 ? args[1].Get<Rml::String>() : "players";
            ip->sortUp = by == ip->sort ? !ip->sortUp : by != "players";
            ip->sort = by;
            ip->command = "set menu_serversort " + by + (ip->sortUp ? "+" : "-");
            ip->menuModel.DirtyVariable("sort");
            ip->menuModel.DirtyVariable("sort_up");
            return;
        }
        if (a == "clear-search") {
            ip->typed().clear();
            ip->typedChanged();
            return;
        }
        if (a == "maps") {
            const std::string v = args.size() > 1 ? args[1].Get<Rml::String>() : "";
            if (v == "more") ip->mapsShown += 48;
            else { ip->mapSet = v; ip->mapsShown = 48; ip->menuModel.DirtyVariable("map_set"); }
            ip->mapsFor = "-";
            return;
        }
        if (a == "filter") {  // a view choice, not a client action
            ip->filter = args.size() > 1 ? args[1].Get<Rml::String>() : "all";
            ip->command = "set menu_serverfilter " + ip->filter;
            ip->menuModel.DirtyVariable("filter");
            return;
        }
        ip->pending = a == "open" ? Menu::Action::Open : a == "resume" ? Menu::Action::Resume : a == "quit" ? Menu::Action::Quit
                    : a == "refresh" ? Menu::Action::Refresh : a == "fullscreen" ? Menu::Action::ToggleFullscreen
                    : a == "hud" ? Menu::Action::ToggleHud : a == "vsync" ? Menu::Action::ToggleVsync : a == "fov-down" ? Menu::Action::FovDown : a == "fov-up" ? Menu::Action::FovUp : a == "teamcolor" ? Menu::Action::TeamColor : a == "scale-down" ? Menu::Action::ScaleDown : a == "scale-up" ? Menu::Action::ScaleUp : a == "enemycolor" ? Menu::Action::EnemyColor : a == "pick" ? Menu::Action::Open : Menu::Action::None;
        ip->chosen = a == "pick" && args.size() > 1 ? args[1].Get<Rml::String>() : "";
        if (a == "pick" && ip->chosen.empty()) ip->pending = Menu::Action::None;  // never fall back to the typed field
    });
    m.menuModel = mc.GetModelHandle();

    Rml::DataModelConstructor hc = ctx.CreateDataModel("hud");
    for (auto [name, ptr] : {std::pair{"state", &m.state}, {"map", &m.map}, {"clock", &m.clock}, {"player", &m.player}, {"fps", &m.fps}, {"cross", &m.cross}, {"rtc", &m.rtc}, {"rtc_place", &m.rtcPlace}, {"crosscolor", &m.crossColor}, {"crosssize", &m.crossSize}})
        hc.Bind(name, ptr);
    hc.Bind("bar", &m.bar);
    for (auto [name, ptr] : {std::pair{"health", &m.health}, {"armor", &m.armor}, {"ammo", &m.ammo}, {"items", &m.items}, {"active", &m.active},
                             {"shells", &m.shells}, {"nails", &m.nails}, {"rockets", &m.rockets}, {"cells", &m.cells}})
        hc.Bind(name, ptr);
    hc.Bind("scores", &m.scores);
    registerRuns(hc);
    hc.Bind("notify", &m.notify);
    hc.Bind("center", &m.center);
    if (auto l = hc.RegisterStruct<HudState::Label>()) {
        l.RegisterMember("name", &HudState::Label::name);
        l.RegisterMember("left", &HudState::Label::left);
        l.RegisterMember("top", &HudState::Label::top);
        l.RegisterMember("look", &HudState::Label::look);
    }
    hc.RegisterArray<std::vector<HudState::Label>>();
    hc.Bind("labels", &m.labels);
    hc.Bind("score_title", &m.scoreTitle);
    hc.Bind("score_info", &m.scoreInfo);
    hc.Bind("score_move", &m.scoreMove);
    hc.Bind("score_left", &m.scoreLeft);
    hc.Bind("score_margin", &m.scoreMargin);
    hc.Bind("score_fade", &m.scoreFade);
    hc.Bind("score_head", &m.scoreHead);
    hc.Bind("score_border", &m.scoreBorder);
    hc.Bind("grouped", &m.grouped);
    hc.Bind("dense", &m.dense);
    hc.Bind("stats", &m.stats);
    hc.Bind("score_fill", &m.scoreFill);
    hc.Bind("spectators", &m.spectators);
    hc.Bind("spectator_label", &m.spectatorLabel);
    hc.Bind("speed", &m.speed);
    if (auto r = hc.RegisterStruct<HudState::Row>()) {
        r.RegisterMember("name", &HudState::Row::name);
        r.RegisterMember("team", &HudState::Row::team);
        r.RegisterMember("frags", &HudState::Row::frags);
        r.RegisterMember("ping", &HudState::Row::ping);
        r.RegisterMember("pl", &HudState::Row::pl);
        r.RegisterMember("minutes", &HudState::Row::minutes);
        r.RegisterMember("kills", &HudState::Row::kills);
        r.RegisterMember("deaths", &HudState::Row::deaths);
        r.RegisterMember("mates", &HudState::Row::mates);
        r.RegisterMember("self", &HudState::Row::self);
        r.RegisterMember("fill", &HudState::Row::fill);
        r.RegisterMember("mark", &HudState::Row::mark);
        r.RegisterMember("mark_color", &HudState::Row::markColor);
        r.RegisterMember("name_color", &HudState::Row::nameColor);
        r.RegisterMember("head", &HudState::Row::head);
        r.RegisterMember("me", &HudState::Row::me);
        r.RegisterMember("lagging", &HudState::Row::lagging);
        r.RegisterMember("losing", &HudState::Row::losing);
        r.RegisterMember("top", &HudState::Row::top);
        r.RegisterMember("bottom", &HudState::Row::bottom);
        r.RegisterMember("me", &HudState::Row::me);
    }
    hc.RegisterArray<std::vector<HudState::Row>>();
    hc.Bind("rows", &m.rows);
    if (auto w = hc.RegisterStruct<Weapon>()) {
        w.RegisterMember("key", &Weapon::key);
        w.RegisterMember("name", &Weapon::name);
        w.RegisterMember("ammo", &Weapon::ammo);
        w.RegisterMember("icon", &Weapon::icon);
        w.RegisterMember("owned", &Weapon::owned);
        w.RegisterMember("active", &Weapon::active);
    }
    hc.RegisterArray<std::vector<Weapon>>();
    hc.Bind("weapons", &m.weapons);
    if (auto p = hc.RegisterStruct<Screens::Impl::Power>()) {
        p.RegisterMember("icon", &Screens::Impl::Power::icon);
        p.RegisterMember("name", &Screens::Impl::Power::name);
    }
    hc.RegisterArray<std::vector<Screens::Impl::Power>>();
    hc.Bind("powers", &m.powers);
    if (auto p = hc.RegisterStruct<Screens::Impl::Piece>()) {
        p.RegisterMember("src", &Screens::Impl::Piece::src);
        p.RegisterMember("left", &Screens::Impl::Piece::left);
        p.RegisterMember("top", &Screens::Impl::Piece::top);
        p.RegisterMember("width", &Screens::Impl::Piece::width);
        p.RegisterMember("height", &Screens::Impl::Piece::height);
    }
    hc.RegisterArray<std::vector<Screens::Impl::Piece>>();
    hc.Bind("pieces", &m.pieces);
    if (auto p = hc.RegisterStruct<Screens::Impl::Kill>()) {
        p.RegisterMember("killer", &Screens::Impl::Kill::killer);
        p.RegisterMember("icon", &Screens::Impl::Kill::icon);
        p.RegisterMember("how", &Screens::Impl::Kill::how);
        p.RegisterMember("after", &Screens::Impl::Kill::after);
        p.RegisterMember("victim", &Screens::Impl::Kill::victim);
        p.RegisterMember("look", &Screens::Impl::Kill::look);
        p.RegisterMember("left", &Screens::Impl::Kill::left);
        p.RegisterMember("right", &Screens::Impl::Kill::right);
    }
    hc.RegisterArray<std::vector<Screens::Impl::Kill>>();
    hc.Bind("kills", &m.kills);
    hc.Bind("kills_side", &m.killsSide);
    hc.Bind("kills_size", &m.killsSize);
    hc.Bind("kills_gap", &m.killsGap);
    hc.Bind("kills_iw", &m.killsIconW);
    hc.Bind("kills_ih", &m.killsIconH);
    if (auto p = hc.RegisterStruct<HudState::Frags>()) {
        p.RegisterMember("frags", &HudState::Frags::frags);
        p.RegisterMember("top", &HudState::Frags::top);
        p.RegisterMember("bottom", &HudState::Frags::bottom);
        p.RegisterMember("name", &HudState::Frags::name);
    }
    hc.RegisterArray<std::vector<HudState::Frags>>();
    hc.Bind("best", &m.best);
    if (auto t = hc.RegisterStruct<Screens::Impl::Mate>()) {
        using T = Screens::Impl::Mate;
        t.RegisterMember("place_color", &T::placeColor);
        for (const auto& [name, member] : {std::pair{"name", &T::name}, {"place", &T::place}, {"color", &T::color}, {"look", &T::look}, {"health", &T::health}, {"armor", &T::armor},
                                           {"armor_kind", &T::armorKind}, {"bar", &T::bar}, {"armor_bar", &T::armorBar}, {"gun", &T::gun}, {"gun2", &T::gun2}, {"power", &T::power}})
            t.RegisterMember(name, member);
    }
    hc.RegisterArray<std::vector<Screens::Impl::Mate>>();
    hc.Bind("team", &m.team);
    if (auto p = hc.RegisterStruct<HudState::Cast::Player>()) {
        using P = HudState::Cast::Player;
        for (const auto& [name, member] : {std::pair{"tag", &P::tag}, {"name", &P::name}, {"health", &P::health}, {"health_look", &P::healthLook}, {"armor", &P::armor}, {"armor_look", &P::armorLook}, {"guns", &P::guns}})
            p.RegisterMember(name, member);
        p.RegisterMember("me", &P::me);
        p.RegisterMember("dead", &P::dead);
    }
    hc.RegisterArray<std::vector<HudState::Cast::Player>>();
    if (auto t = hc.RegisterStruct<HudState::Cast::Team>()) {
        t.RegisterMember("name", &HudState::Cast::Team::name);
        t.RegisterMember("color", &HudState::Cast::Team::color);
        t.RegisterMember("players", &HudState::Cast::Team::players);
    }
    hc.RegisterArray<std::vector<HudState::Cast::Team>>();
    if (auto k = hc.RegisterStruct<HudState::Cast::Mark>()) {
        using K = HudState::Cast::Mark;
        for (const auto& [name, member] : {std::pair{"kind", &K::kind}, {"text", &K::text}, {"left", &K::left}, {"top", &K::top}, {"color", &K::color}, {"turn", &K::turn}}) k.RegisterMember(name, member);
    }
    hc.RegisterArray<std::vector<HudState::Cast::Mark>>();
    if (auto v = hc.RegisterStruct<HudState::Cast::View>()) {
        using V = HudState::Cast::View;
        v.RegisterMember("p", &V::player);
        for (const auto& [name, member] : {std::pair{"gun", &V::gun}, {"color", &V::color}, {"left", &V::left}, {"top", &V::top}, {"width", &V::width}, {"height", &V::height}, {"look", &V::look}})
            v.RegisterMember(name, member);
    }
    hc.RegisterArray<std::vector<HudState::Cast::View>>();
    hc.Bind("bc_views", &m.cast.views);
    hc.Bind("bc_marks", &m.cast.marks);
    hc.Bind("bc_hold", &m.cast.hold);
    hc.Bind("bc_mapimage", &m.cast.mapImage);
    hc.Bind("bc_heat", &m.cast.heatImage);
    hc.Bind("bc_on", &m.cast.on);
    hc.Bind("bc_off", &m.cast.off);
    hc.Bind("bc_ending", &m.cast.ending);
    hc.Bind("bc_a", &m.cast.a);
    hc.Bind("bc_b", &m.cast.b);
    hc.Bind("bc_teams", &m.cast.teams);
    hc.Bind("bc_powers", &m.cast.powers);
    for (auto [name, ptr] : {std::pair{"bc_time", &m.cast.time}, {"bc_map", &m.cast.map}, {"bc_pov", &m.cast.pov}, {"bc_gun", &m.castGun}}) hc.Bind(name, ptr);
    hc.Bind("team_side", &m.teamSide);
    hc.Bind("match", &m.match);
    hc.Bind("match_ending", &m.matchEnding);
    hc.Bind("side_a", &m.sideA);
    hc.Bind("side_b", &m.sideB);
    hc.Bind("match_time", &m.matchTime);
    hc.Bind("match_note", &m.matchNote);
    hc.Bind("match_watching", &m.matchWatching);
    hc.Bind("free_camera", &m.freeCamera);
    hc.Bind("art", &m.art);
    hc.Bind("flat", &m.flat);
    for (auto [name, ptr] : {std::pair{"neo", &m.neo}, {"health_fill", &m.healthFill}, {"armor_fill", &m.armorFill}, {"ammo_fill", &m.ammoFill}, {"ammo_kind", &m.ammoKind}}) hc.Bind(name, ptr);
    hc.Bind("swapped", &m.swapped);
    hc.Bind("took_name", &m.took[0]);
    hc.Bind("took_items", &m.took[1]);
    hc.Bind("took_lives", &m.took[2]);
    hc.Bind("health_icon", &m.healthIcon);
    hc.Bind("armor_icon", &m.armorIcon);
    hc.Bind("ammo_icon", &m.ammoIcon);
    hc.Bind("armor_class", &m.armorClass);
    m.hudModel = hc.GetModelHandle();

    Rml::DataModelConstructor cc = ctx.CreateDataModel("console");
    registerRuns(cc);
    cc.Bind("lines", &m.conLines);
    cc.Bind("input", &m.conInput);
    cc.Bind("after", &m.conAfter);
    m.conModel = cc.GetModelHandle();

    ctx.SetDefaultScrollBehavior(Rml::ScrollBehavior::Instant, 1.f);  // the console's at-bottom check sees the whole step
    m.uiDir = uiDir;
    {  // text fonts: each file under its stem's family, bold by name
        std::error_code ec;
        std::vector<std::filesystem::path> files;
        for (const auto& e : std::filesystem::directory_iterator(uiDir + "/fonts/text", ec))
            if (e.path().extension() == ".ttf" || e.path().extension() == ".otf") files.push_back(e.path());
        std::sort(files.begin(), files.end());
        for (const auto& f : files) {
            const std::string stem = f.stem().string(), family = stem.substr(0, stem.find('-'));
            const bool bold = stem.find("Bold") != std::string::npos;
            if (Rml::LoadFontFace(f.string(), family, Rml::Style::FontStyle::Normal, bold ? Rml::Style::FontWeight::Bold : Rml::Style::FontWeight::Normal) &&
                std::find(m.fonts.begin(), m.fonts.end(), family) == m.fonts.end())
                m.fonts.push_back(family);
        }
    }
    m.menuDoc = ctx.LoadDocument(uiDir + "/rml/menu.rml");
    m.conDoc = ctx.LoadDocument(uiDir + "/rml/console.rml");
    m.hudDoc = ctx.LoadDocument(uiDir + "/rml/hud.rml");
    m.viewerDoc = ctx.LoadDocument(uiDir + "/rml/viewer.rml");
    m.editDoc = ctx.LoadDocument(uiDir + "/rml/hudedit.rml");
    if (!m.editDoc || !m.viewerDoc || !m.menuDoc || !m.hudDoc || !m.conDoc) {
        err = "cannot load the UI documents from " + uiDir + "/rml";
        return nullptr;
    }
    return s;
}

Screens::~Screens() = default;

bool Screens::setFont(const std::string& family) {
    Impl& m = *impl_;
    if (std::find(m.fonts.begin(), m.fonts.end(), family) == m.fonts.end()) return false;
    m.font = family;
    m.applyFont();
    return true;
}
void Screens::setFiles(std::function<std::optional<std::vector<uint8_t>>(const std::string&)> read) {
    impl_->files = read;
    impl_->shots.clear();
    impl_->hasArt = read("textures/hud/painel.png") && read("textures/hud/rl.png");
    impl_->ui->setFiles(std::move(read));
}
void Screens::setPictures(std::function<std::optional<Picture>(const std::string&, bool)> read) { impl_->ui->setPictures(std::move(read)); }
void Screens::setVersion(const std::string& here, const std::string& there, const std::string& state) {
    sync(impl_->menuModel, "version_here", impl_->versionHere, here);
    sync(impl_->menuModel, "version_there", impl_->versionThere, there);
    sync(impl_->menuModel, "version_state", impl_->versionState, state);
}
void Screens::setUpdate(const std::string& state, const std::string& version, const std::string& text, int percent) {
    sync(impl_->menuModel, "upd_state", impl_->updState, state);
    sync(impl_->menuModel, "upd_version", impl_->updVersion, version);
    sync(impl_->menuModel, "upd_text", impl_->updText, text);
    sync(impl_->menuModel, "upd_percent", impl_->updPercent, percent);
}
void Screens::setArtDownload(const std::string& state, int percent, bool visible, const std::string& size) {
    sync(impl_->menuModel, "art_size", impl_->artSize, size);
    sync(impl_->menuModel, "art_state", impl_->artState, state);
    sync(impl_->menuModel, "art_percent", impl_->artPercent, percent);
    sync(impl_->menuModel, "art_visible", impl_->artVisible, visible);
}
void Screens::setTestOffer(bool on) {
    impl_->testOffer = on;
    impl_->menuModel.DirtyVariable("test_offer");
}
void Screens::setShare(int said) {
    impl_->share = said;
    sync(impl_->menuModel, "share_ask", impl_->shareAsk, said == 0);
}
std::string Screens::presetName(const std::string& id) const {
    for (size_t k = 0; k < std::size(kPresets); k++)
        if (id == kPresets[k].first) return impl_->t(kPresets[k].second);
    return id;
}
void Screens::setCamquake(bool here) { impl_->camquake = here; }
void Screens::setFaithful(bool here) { impl_->faithful = here; }
void Screens::setCompetitive(bool here) { impl_->competitive = here; }
void Screens::setMuseum(bool here) { impl_->museum = here; }
void Screens::setBodies(std::vector<WeaponSkin> bodies) { impl_->bodies = std::move(bodies); }
void Screens::setSkins(std::vector<std::string> names) {
    impl_->skinFiles.clear();
    std::vector<std::pair<std::string, std::vector<uint8_t>>> ahead;
    for (const std::string& n : names)
        for (const char* ext : {".png", ".tga", ".jpg"})
            if (auto b = impl_->files ? impl_->files("skins/" + n + ext) : std::nullopt) {
                impl_->skinFiles.push_back({n, "game:skins/" + n + ext});
                ahead.emplace_back("skins/" + n + ext, std::move(*b));
                break;
            }
    if (impl_->skinFiles.size() <= kMostPictures) impl_->ui->prefetch(std::move(ahead), 256);  // shown in a small button
}
void Screens::setTexturePacks(std::vector<TexturePack> packs) { impl_->packs = std::move(packs); }
void Screens::setSkies(std::vector<std::string> names) { impl_->skies = std::move(names); }
void Screens::setCrosshairs(std::vector<std::string> names) {
    impl_->crossFiles.clear();
    std::vector<std::pair<std::string, std::vector<uint8_t>>> ahead;
    for (const std::string& n : names)
        for (const char* ext : {".png", ".tga", ".jpg"})
            if (auto b = !n.empty() && impl_->files ? impl_->files("crosshairs/" + n + ext) : std::nullopt) {
                impl_->crossFiles.push_back({n, "game:crosshairs/" + n + ext});
                ahead.emplace_back("crosshairs/" + n + ext, std::move(*b));
                break;
            }
    if (impl_->crossFiles.size() <= kMostPictures) impl_->ui->prefetch(std::move(ahead), 256);
}
void Screens::setConfigs(std::vector<Config> files, const std::string& loaded) {
    Impl& m = *impl_;
    for (Config& c : files) c.on = c.name == loaded, c.asked = c.name == m.cfgDoomed;
    if (!m.cfgNaming.empty() && m.named(files)) m.nameConfig("");  // it is there: done
    sync(m.menuModel, "configs", m.configs, files);
    sync(m.menuModel, "cfg_now", m.configLoaded, loaded);
}
std::string Screens::nameLine() const { return impl_->nameLine(); }
void Screens::showSettings(const std::string& tab) {
    Impl& m = *impl_;
    m.cfgQuery.clear();
    m.stab = tab;
    sync(m.menuModel, "page", m.page, std::string("settings"));
    for (const char* v : {"stab", "cfg_query"}) m.menuModel.DirtyVariable(v);
    m.optsFresh = 4;
}

void Screens::setHudPictures(std::vector<std::string> names) { impl_->hudPictures = std::move(names); }
void Screens::setCharsets(std::vector<std::string> names) {
    std::vector<std::pair<std::string, std::vector<uint8_t>>> ahead;
    if (names.size() <= kMostPictures) for (const std::string& n : names)
        if (auto b = impl_->files ? impl_->files("textures/charsets/" + n + ".png") : std::nullopt) ahead.emplace_back("textures/charsets/" + n + ".png", std::move(*b));
    impl_->ui->prefetch(std::move(ahead), 0);
    impl_->charsets = std::move(names);
}
void Screens::setMenuCharset(Picture p) {
    impl_->ui->setMenuCharset(std::move(p));
    if (impl_->theme == "classico") impl_->menuDoc->ReloadStyleSheet();
}
void Screens::setCharset(std::optional<Picture> p) {
    impl_->charset = p ? impl_->ui->setCharset(std::move(*p)) : std::string();
    impl_->applyFont();
}
const std::vector<std::string>& Screens::fonts() const { return impl_->fonts; }

bool Screens::setLanguage(const std::string& lang) {
    Impl& m = *impl_;
    if (lang == m.lang) return true;
    std::unordered_map<std::string, std::string> table;
    if (lang != "en") {
        std::ifstream f(m.uiDir + "/lang/" + lang + ".txt");
        if (!f) return false;
        for (std::string line; std::getline(f, line);) {
            if (!line.empty() && line.back() == '\r') line.pop_back();
            const size_t eq = line.find(" = ");
            if (line.empty() || line[0] == '#' || eq == std::string::npos) continue;
            table[line.substr(0, eq)] = line.substr(eq + 3);
        }
    }
    m.tr = table;
    m.ui->setTranslations(std::move(table));
    m.lang = lang;
    // Text is translated as documents load: reload all three, keeping what was visible.
    m.settle();
    auto reload = [&](Rml::ElementDocument*& doc, const std::string& path) {
        Rml::ElementDocument* d = m.ui->context().LoadDocument(path);
        if (!d) return;
        if (doc->IsVisible()) d->Show();
        doc->Close();
        doc = d;
    };
    reload(m.menuDoc, m.theme == "classico" ? m.uiDir + "/rml/menu.rml" : m.uiDir + "/themes/" + m.theme + "/menu.rml");
    reload(m.conDoc, m.uiDir + "/rml/console.rml");
    m.conSize = -1;
    m.conText.clear();
    reload(m.hudDoc, m.uiDir + "/rml/hud.rml");
    reload(m.viewerDoc, m.uiDir + "/rml/viewer.rml");
    reload(m.editDoc, m.uiDir + "/rml/hudedit.rml");
    m.settle();
    m.applyFont();
    return true;
}

void Screens::setLook(const std::string& color, int letters) {
    Impl& m = *impl_;
    if (!m.ui->setLook(menuColor(color), std::clamp(letters, 80, 120))) return;
    for (Rml::ElementDocument* d : {m.menuDoc, m.conDoc, m.hudDoc, m.viewerDoc, m.editDoc})  // the style alone: the page stays where it is
        if (d) d->ReloadStyleSheet();
}

bool Screens::setTheme(const std::string& name) {
    Impl& m = *impl_;
    if (name == m.theme) return true;
    const std::string path = name == "classico" ? m.uiDir + "/rml/menu.rml" : m.uiDir + "/themes/" + name + "/menu.rml";
    if (FILE* f = std::fopen(path.c_str(), "rb")) std::fclose(f);
    else return false;  // RmlUi would log an error; a missing theme just keeps the current one
    m.settle();
    Rml::ElementDocument* doc = m.ui->context().LoadDocument(path);
    if (!doc) return false;
    if (m.menuDoc->IsVisible()) doc->Show();
    m.menuDoc->Close();
    m.menuDoc = doc;
    m.settle();
    m.theme = name;
    m.applyFont();
    return true;
}

void Screens::resize(int width, int height) {
    Rml::Element* log = impl_->conDoc->GetElementById("log");
    const bool atBottom = log && log->GetScrollTop() + log->GetClientHeight() >= log->GetScrollHeight() - 2;
    impl_->ui->resize(width, height);
    if (log && atBottom && impl_->conDoc->IsVisible()) {  // a console at the bottom stays there across the relayout
        impl_->ui->context().Update();
        log->SetScrollTop(log->GetScrollHeight());
    }
}

// Filling the documents and walking them costs 80 us, more than any other part of a frame at 2500 fps.
bool Screens::due(const Menu& menu, const Console& console, bool everyFrame) {
    const bool alone = !menu.open && !console.open;
    return !(impl_->rests = std::exchange(impl_->alone, alone) && alone && !everyFrame && impl_->ui->fresh(0.004));
}

void Screens::frame(Menu& menu, const HudState* hud, const std::vector<ServerInfo>& servers, bool browsing, const Settings& settings, const Console& console,
                    Overlay& out) {
    Impl& m = *impl_;
    if (std::exchange(m.rests, false) && !menu.open && !console.open && m.ui->again(out)) return;
    if (settings.conSize != m.conSize || settings.conAlpha != m.conAlpha) {  // scr_consize / scr_conalpha
        if (Rml::Element* con = m.conDoc->GetElementById("con")) {
            con->SetProperty("height", std::to_string(settings.conSize) + "%");
            char b[16];
            std::snprintf(b, sizeof b, "#070a0e%02x", settings.conAlpha * 255 / 100);
            con->SetProperty("background-color", b);
        }
        m.conSize = settings.conSize;
        m.conAlpha = settings.conAlpha;
    }
    sync(m.menuModel, "name", m.name, settings.name);
    sync(m.menuModel, "fullscreen", m.fullscreen, settings.fullscreen);
    sync(m.menuModel, "show_hud", m.showHud, settings.showHud);
    sync(m.menuModel, "vsync", m.vsync, settings.vsync);
    sync(m.menuModel, "fov", m.fov, settings.fov);
    sync(m.menuModel, "scale", m.scale, settings.renderScale);
    sync(m.menuModel, "teamcolor", m.teamColor, Settings::colorsText(settings.teamColor));
    sync(m.menuModel, "enemycolor", m.enemyColor, Settings::colorsText(settings.enemyColor));
    const auto var = [&](const std::string& n) {
        if (const auto it = settings.vars.find(n); it != settings.vars.end()) return it->second;
        const auto it = scriptDefaults().find(n);
        return it == scriptDefaults().end() ? std::string() : it->second;
    };
    if (const std::string con = var("con_textsize"), over = var("scr_textsize"); con != m.conText || over != m.hudText) m.conText = con, m.hudText = over, m.textSizes();
    if (console.open) {  // scr_conback 2: the map being played, behind the text
        const std::string shot = var("scr_conback") == "2" && hud ? m.shotOf(std::filesystem::path(hud->map).stem().string()) : "";
        if (shot != m.conBack)
            if (Rml::Element* back = m.conDoc->GetElementById("back")) {
                m.conBack = shot;
                back->SetInnerRML(shot.empty() ? "" : "<img src=\"" + shot + "\"/>");
            }
    }
     if (m.page == "settings" && m.optsDue()) {
       const std::string pictures = var("hud_pictures"), crossImage = var("crosshairimage");
       const bool desk = var("vid_usedesktopres") != "0";  // the fullscreen mode is the desktop's
       const int wide = desk ? m.display.now.w : std::atoi(var("vid_width").c_str()), high = desk ? m.display.now.h : std::atoi(var("vid_height").c_str());
       const auto screenMode = [](const ScreenMode& d) {
           return "vid_usedesktopres 0; vid_width " + std::to_string(d.w) + "; vid_height " + std::to_string(d.h) + "; vid_displayfrequency " + std::to_string(std::lround(d.hz));
       };
       const bool built = std::atoi(var("crosshairvec").c_str()) != 0;
        auto num = [](float v, const char* fmt) {
            char b[32];
            std::snprintf(b, sizeof b, fmt, v);
            return std::string(b);
        };
        auto toggle = [&m](const char* tab, const char* label, const char* cmd, bool v, const char* onText, const char* offText) {
            return Opt{tab, m.t(label), m.t(v ? onText : offText), "", std::string(cmd) + (v ? " 0" : " 1"), cmd, v};
        };
        auto step = [&m](const char* tab, const char* label, std::string value, const std::string& dec, const std::string& inc) {
            return Opt{tab, m.t(label), std::move(value), dec, inc, "", false};
        };
        auto colors = [&m](const char* tab, const char* label, const char* cmd, std::vector<Swatch> s) {
            Opt o{tab, m.t(label), "", "", "", "", false};
            for (const Swatch& w : s)
                if (w.on && !w.name.empty()) o.label += ": " + m.t(w.name);
            o.swatches = std::move(s);
            o.cmd = cmd;
            return o;
        };
        auto words = [&m](const char* tab, const char* label, const char* cmd, std::vector<Swatch> s) {
            Opt o{tab, m.t(label), "", "", "", "", false};
            o.swatches = std::move(s);
            o.cmd = cmd;
            o.wide = true;
            return o;
        };
        // A few values, all in sight: what each is called and the value its command takes.
        auto pick = [&](const char* tab, const char* label, const std::string& cmd, const std::string& now, const std::vector<std::pair<const char*, std::string>>& choices) {
            std::vector<Swatch> s;
            for (const auto& [text, v] : choices) {
                static const std::map<std::string, const char*> kTrail = {{"Its own", "#b8a888"}, {"Grenade's", "#8a8a8a"}, {"Rocket's", "#ff9a3c"}, {"Thin", "#d8d0c0"}, {"Smoky", "#9a9a9a"}, {"Plasma, blue", "#4aa3ff"}, {"Lava", "#ff5a1a"},
                    {"Fuel rod, green", "#5fe04a"}, {"Spiral", "#c08cff"}, {"Light blood", "#d86a5a"}, {"Blood", "#b01818"}, {"Tracer, green", "#a8e04a"}, {"Tracer, orange", "#ffa030"}};
                const auto tint = kTrail.find(text);
                const bool trail = tint != kTrail.end() && (cmd == "r_rockettrail" || cmd == "r_grenadetrail");
                s.push_back({trail ? tint->second : "transparent", cmd + " " + v, v == now, m.t(text)});
            }
            for (size_t i = 0; i < choices.size(); i++)  // nothing at all comes first in every row
                if (!std::strcmp(choices[i].first, "Off") || !std::strcmp(choices[i].first, "None")) std::rotate(s.begin(), s.begin() + static_cast<std::ptrdiff_t>(i), s.begin() + static_cast<std::ptrdiff_t>(i) + 1);
            return words(tab, label, cmd.c_str(), std::move(s));
        };
        // An effect's strength, as a volume control: nothing at the left end, TOP at the right one, and FULL is what reads 100%.
        // SWITCH: the command that turns the effect off and on, where its strength is another one's.
        constexpr int kSteps = 20;
        auto bar = [&](const char* tab, const char* label, const std::string& cmd, float now, float top, float full = 1, const std::string& onOff = "", bool on = true) {
            Opt o{tab, m.t(label), "", "", "", "", false};
            if (!on) now = 0;
            const int at = now <= 0 ? 0 : std::clamp(static_cast<int>(std::lround(now / top * kSteps)), 1, kSteps);
            for (int i = 0; i <= kSteps; i++) {
                std::string line = cmd + " " + num(top * static_cast<float>(i) / kSteps, "%g");
                if (!onOff.empty()) line = i == 0 ? onOff + " 0" : on ? line : onOff + " 1; " + line;
                Swatch w{"transparent", line, i ? i <= at : at == 0};
                w.look = "seg";
                o.swatches.push_back(std::move(w));
            }
            o.value = now <= 0 ? m.t("Off") : num(now / full * 100, "%.0f") + "%";
            o.cmd = onOff.empty() ? cmd : onOff;
            o.wide = o.bar = true;
            return o;
        };
        const auto real = [&](const char* name) { return qw::realOf(var(name).c_str()); };
        const auto letters = [&](const char* label, const char* cmd, std::vector<int> sizes) {
            std::vector<Swatch> s;
            const int now = std::atoi(var(cmd).c_str());
            if (std::find(sizes.begin(), sizes.end(), now) == sizes.end() && now > 0) sizes.insert(std::lower_bound(sizes.begin(), sizes.end(), now), now);
            for (const int v : sizes) s.push_back({"transparent", std::string(cmd) + " " + std::to_string(v), v == now, std::to_string(v) + "%"});
            return words("interface", label, cmd, std::move(s));
        };
        m.color = menuColor(var("menu_color"));
        const auto mix = [&](const char* label, int shift) {  // how much of one light there is in the color of the menu
            const int now = m.color >> shift & 255;
            Opt o = bar("interface", label, "menu_color", static_cast<float>(now), 255);
            for (int i = 0; i <= kSteps; i++) o.swatches[static_cast<size_t>(i)].cmd = "menu_color \"" + Settings::rgbText((m.color & ~(255 << shift)) | (i * 255 / kSteps) << shift) + "\"";
            o.value = std::to_string(now);
            return o;
        };
        auto presetRow = [&] {  // one row: the button of each, and below the name what the one in use does
            static const char* const kWhat[] = {
                "For weak PCs. Walls in plain colors, no particles, no weapon in hand, everything bright.",
                "High FPS with Quake's original art, simple sky and water, and no moving lights.",
                "As Quake was: its art, dots as particles, its sky and water, no glow.",
                "Remastered textures with classic lighting: no bloom, colored lights, moving sky, or effects that cover opponents.",
                "New art and plasma effects, without glow and colored lights.",
                "Medium with glow, colored lights, moving sky and shells on powerups. High FPS.",
                "Eyecandy with smooth edges, shadows, halos, moving light in water and a brighter lightning gun. Lower FPS.",
                "High eyecandy with the smoothest edges (MSAA 8x). The heaviest."};
            const std::string worn = settings.gfxPreset == "qwnext" ? "eyecandy" : settings.gfxPreset == "alto" ? "higheyecandy" : settings.gfxPreset;  // the older names
            Opt o = words("video", "Quality", "gfx_preset", {});
            o.hint = m.t("From the lightest to the prettiest. Each one sets everything below at once.");
            for (size_t k = 0; k < std::size(kPresets); k++) {
                o.swatches.push_back({"transparent", std::string("gfx_preset ") + kPresets[k].first, worn == kPresets[k].first, m.t(kPresets[k].second)});
                if (worn == kPresets[k].first) o.hint = m.t(kWhat[k]);
            }
            return o;
        };
        const auto mod = [&](const char* n) { const auto it = settings.module.find(n); return it == settings.module.end() ? std::string() : it->second; };
        auto wear = [&](const char* label, const char* cmd, const std::string& now) {
            const bool mine = !std::strcmp(cmd, "skin");
            std::vector<Swatch> s{{"transparent", std::string(cmd) + " off", now.empty(), m.t(mine ? "Default" : "Their own")}};
            const bool many = m.skinFiles.size() > kMostPictures;
            for (const auto& [name, file] : m.skinFiles) s.push_back({"transparent", std::string(cmd) + " " + name, name == now, name, false, many ? "" : file, many ? "" : "skin"});
            if (mine) {  // the others may have files that this folder lacks: any name can be typed
                const bool listed = now.empty() || std::any_of(s.begin(), s.end(), [](const Swatch& w) { return w.on; });
                s.insert(s.begin() + 1, {"transparent", "edit skin " + now, !listed, listed ? m.t("Type a name") : now});
            }
            return words(mine ? "jogador" : "time", label, cmd, std::move(s));
        };
        auto power = [&](const char* label, const std::string& cmd) {
            const std::string now = var(cmd);
            return step("time", label, now.empty() ? m.t("As without it") : now, "", "edit " + cmd + " " + now);
        };
        auto art = [&](const char* label, const std::string& cmd, int v) {
            std::vector<std::pair<const char*, std::string>> all{{"Classic", "0"}, {"nQuake", "3"}, {"camQuake", "4"}, {"QWNext", "1"}};
            if (v != 4 && (!m.camquake || cmd == "r_newart_world")) all.erase(all.begin() + 2);  // it has models only
            if (cmd == "r_newart_players") std::erase_if(all, [&](const auto& a) { return (a.second == "3" || a.second == "4") && a.second != std::to_string(v); });  // the same man as Quake's
            if (cmd != "r_newart_world" && cmd != "r_newart_players" && (v == 5 || m.faithful)) all.insert(all.begin() + 1, {"Remaster", "5"});
            if (cmd == "r_newart_world" && (v == 6 || m.competitive)) all.push_back({"Competitive", "6"});
            return pick("mundo", label, cmd, std::to_string(v), all);
        };
        auto quakeColors = [](int now, const std::function<std::string(int)>& line) {
            std::vector<Swatch> s;
            for (int c = 0; c <= kLastColor; c++) {
                s.push_back({shirtCss(c), line(c), c == now});
                s.back().name = kPlayerColors[c].name;
            }
            return s;
        };
        const auto tints = [&](const char* tab, const char* label, const std::string& cmd) {
            const std::string now = var(cmd);
            std::vector<Swatch> s{{"transparent", cmd + " \"\"", now.empty()}};
            bool known = now.empty();
            for (const char* c : {"255 0 0", "255 128 0", "255 255 0", "0 255 0", "0 255 255", "0 80 255", "255 0 255", "255 255 255"}) {
                int rgb = 0;
                Settings::parseRgb(c, rgb);
                known = known || now == c;
                s.push_back({rgbCss(rgb), cmd + " \"" + c + "\"", now == c});
            }
            for (int c = 17; c <= kLastColor; c++) {  // unezQuake's
                const std::string v = Settings::rgbText(static_cast<int>(kPlayerColors[c].rgb));
                if (std::any_of(s.begin(), s.end(), [&](const Swatch& w) { return w.cmd == cmd + " \"" + v + "\""; })) continue;
                known = known || now == v;
                s.push_back({shirtCss(c), cmd + " \"" + v + "\"", now == v});
            }
            if (int rgb = -1; !known && Settings::parseRgb(now, rgb) && rgb >= 0) s.push_back({rgbCss(rgb), cmd + " \"" + now + "\"", true});
            return colors(tab, label, cmd.c_str(), std::move(s));
        };
        const auto jolt = [&](const char* label, const char* cmd) {  // 100% is Quake's 0.6; any strength also turns the jolt on
            const bool on = var("v_kicktime") != "0";
            Opt b = bar("efeitos", label, cmd, on ? real(cmd) : 0, 1.2f, 0.6f);
            if (!on) for (size_t i = 1; i < b.swatches.size(); i++) b.swatches[i].cmd += "; v_kicktime 0.5";
            return b;
        };
        const auto gunPlace = [&](const char* label, int axis) {  // r_viewmodeloffset "right down forward"; shown with up as the positive side
            float at[3] = {0, 0, 0};
            std::sscanf(var("r_viewmodeloffset").c_str(), "%f %f %f", &at[0], &at[1], &at[2]);
            for (float& v : at) v = v > -50 && v < 50 ? v : 0;
            const float sign = axis == 1 ? -1.f : 1.f;
            const auto to = [&](float by) {
                float v[3] = {at[0], at[1], at[2]};
                v[axis] = std::clamp(v[axis] + by * sign, -20.0f, 20.0f);
                return "r_viewmodeloffset \"" + num(v[0], "%g") + " " + num(v[1], "%g") + " " + num(v[2], "%g") + "\"";
            };
            return step("efeitos", label, num(at[axis] * sign + 0.f, "%g"), to(-1), to(1));
        };
        const std::string none = "transparent";  // drawn as an empty box: no colour of our own
        auto teamColors = [&](const std::string& cmd, int now) {
            std::vector<Swatch> s = quakeColors(now >= 0 && topOf(now) == bottomOf(now) ? topOf(now) : -1, [&](int c) { return cmd + " " + std::to_string(c); });
            s.insert(s.begin(), {none, cmd + " off", now < 0});
            return s;
        };
        auto mapColors = [&](const char* label, size_t which) {
            static const int kChoice[] = {0x145aff, 0x00beDC, 0x28b446, 0x8c8c3c, 0x823cdc, 0xe646a0, 0xd21e1e, 0xff7814, 0xe6b432, 0xffffff, 0x969696, 0x0a0a0a};
            const std::string cmd = Settings::kColorKeys[which];
            const int now = settings.mapColors[which];
            std::vector<Swatch> s = {{none, cmd + " off", now < 0}};
            bool listed = now < 0;
            auto add = [&](int c, bool on) {
                char css[8];
                std::snprintf(css, sizeof css, "#%06x", static_cast<unsigned>(c));
                s.push_back({css, cmd + " " + Settings::rgbText(c), on});
            };
            for (int c : kChoice) { add(c, c == now); listed |= c == now; }
            if (!listed) add(now, true);  // a colour typed in the console
            return colors("cores", label, cmd.c_str(), std::move(s));
        };
        const float sens = settings.sensitivity, gam = settings.gamma, vol = settings.volume;
        std::vector<Opt> o = {
            step("jogador", "Name", plainName(settings.sendName()), "", "edit name " + settings.name),
            step("jogador", "Team", settings.team.empty() ? m.t("None") : settings.team, "", "edit team " + settings.team),
            wear("Skin", "skin", settings.skin),
            colors("jogador", "Shirt color", "color", quakeColors(settings.topColor, [&](int c) { return "color " + std::to_string(c) + " " + std::to_string(settings.bottomColor); })),
            colors("jogador", "Pants color", "color", quakeColors(settings.bottomColor, [&](int c) { return "color " + std::to_string(settings.topColor) + " " + std::to_string(c); })),
            step("jogador", "Rules (ruleset)", settings.ruleset, "ruleset " + cycle(rulesetNames(), settings.ruleset, -1), "ruleset " + cycle(rulesetNames(), settings.ruleset, 1)),
            step("jogador", "Name in team messages", var("cl_fakename").empty() ? m.t("My own name") : var("cl_fakename"), "", "edit cl_fakename " + var("cl_fakename")),
            pick("jogador", "After that name", "cl_fakename_suffix", "\"" + var("cl_fakename_suffix") + "\"", {{"name: text", "\": \""}, {"name> text", "\"> \""}, {"name - text", "\" - \""}, {"name text", "\" \""}}),
            [&] {
                const auto info = [&](const char* n) { const auto it = settings.info.find(n); return it == settings.info.end() ? std::string() : it->second; };
                Opt g = pick("jogador", "How death messages speak of me", "setinfo gender", info("gender"), {{"Not said", "\"\""}, {"He", "m"}, {"She", "f"}, {"It", "n"}});
                if (info("gender").empty()) g.swatches[0].on = true;
                g.cmd = "gender";
                return g;
            }(),
            [&] {  // the same two values as ezQuake's menu, for a weapon found and for one in a backpack
                const auto most = [&](const char* n) { const auto it = settings.info.find(n); return it == settings.info.end() ? 8 : std::atoi(it->second.c_str()); };
                const int gun = most("w_switch"), pack = most("b_switch");
                const bool on = gun > 2 || !gun || pack > 2 || !pack;
                return words("controles", "Switch to a better weapon when I take it", "w_switch", {{"transparent", "w_switch 8; b_switch 8", on, m.t("On")}, {"transparent", "w_switch 1; b_switch 1", !on, m.t("Off")}});
            }(),
            pick("controles", "Movement scripts", "allow_scripts", var("allow_scripts"), {{"Off", "0"}, {"Simple ones", "1"}, {"All", "2"}}),
            step("controles", "Mouse left and right", num(settings.mYaw, "%.3g"), "m_yaw " + num(std::max(0.001f, settings.mYaw - 0.001f), "%.3g"), "m_yaw " + num(settings.mYaw + 0.001f, "%.3g")),
            pick("jogador", "Most the server may send a second", "rate", var("rate"), {{"10 KB", "10000"}, {"25 KB", "25000"}, {"50 KB", "50000"}, {"100 KB", "100000"}}),
            toggle("predicao", "Movement between two packets", "cl_nolerp", settings.noLerp, "As it arrives", "Filled in"),
            toggle("jogador", "Look for the best route when connecting", "cl_portpingprobe_enable", var("cl_portpingprobe_enable") != "0", "On", "Off"),
            pick("jogador", "Network port of this computer", "cl_net_clientport", var("cl_net_clientport"), {{"Automatic", "0"}, {"27001", "27001"}, {"27005", "27005"}}),
            toggle("jogador", "Go through proxies when that is faster", "cl_bestroute", var("cl_bestroute") != "0", "On", "Off"),
            pick("predicao", "Predict my movement", "cl_nopred", mod("cl_nopred"), {{"On", "0"}, {"Off", "1"}}),
            pick("predicao", "Predict my weapons", "cl_nopred_weapon", mod("cl_nopred_weapon"), {{"On", "0"}, {"Off", "1"}}),
            pick("predicao", "Weapon sounds", "cl_predict_weaponsound", mod("cl_predict_weaponsound"), {{"Off", "0"}, {"With antilag 1", "1"}, {"Always", "2"}}),
            pick("predicao", "Rockets, grenades and nails", "cl_predict_projectiles", mod("cl_predict_projectiles"), {{"Off", "0"}, {"With antilag 1", "1"}, {"Always", "2"}}),
            toggle("predicao", "Lightning beam", "cl_predict_beam", mod("cl_predict_beam") != "0", "On", "Off"),
            toggle("predicao", "Explosions of my rockets", "cl_predict_explosions", mod("cl_predict_explosions") != "0", "On", "Off"),
            toggle("predicao", "Jump and landing sounds", "cl_predict_sound", mod("cl_predict_sound") != "0", "On", "Off"),
            toggle("predicao", "Knockback", "cl_predict_knockback", mod("cl_predict_knockback") != "0", "On", "Off"),
            toggle("predicao", "Teleports", "cl_predict_teleport", mod("cl_predict_teleport") != "0", "On", "Off"),
            toggle("predicao", "Grappling hook", "cl_predict_hook", mod("cl_predict_hook") != "0", "On", "Off"),
            pick("predicao", "Smooth corrections", "cl_predict_smoothview", mod("cl_predict_smoothview"), {{"Off", "0"}, {"Short", "0.5"}, {"Normal", "1"}, {"Long", "2"}}),
            pick("predicao", "Commands to wait before a shot shows", "cl_predict_buffer", mod("cl_predict_buffer"), {{"0", "0"}, {"1", "1"}, {"2", "2"}, {"3", "3"}}),
            toggle("predicao", "Timing of the old antilag", "cl_predict_legacy", mod("cl_predict_legacy") != "0", "On", "Off"),
            toggle("predicao", "Other players ahead of the packets", "cl_predict_players", mod("cl_predict_players") != "0", "On", "Off"),
            pick("predicao", "How far ahead", "cl_predict_half", mod("cl_predict_half"), {{"Where the server has them", "0"}, {"Half of the way", "1"}}),
            toggle("predicao", "Less for slow players", "cl_predict_scale", mod("cl_predict_scale") != "0", "On", "Off"),
            pick("predicao", "Smooth the other players", "cl_predict_lerp", mod("cl_predict_lerp"), {{"Off", "0"}, {"Evenly", "1"}, {"Fast, then slowly", "2"}}),
            pick("predicao", "Time to smooth them", "_cl_predict_lerp_time", mod("_cl_predict_lerp_time"), {{"20 ms", "20"}, {"40 ms", "40"}, {"80 ms", "80"}}),
            toggle("predicao", "Server's game module (CSQC)", "cl_csqc", mod("cl_csqc") != "0", "On", "Off"),
            toggle("predicao", "Built-in prediction (EZCSQC)", "cl_pext_ezcsqc", mod("cl_pext_ezcsqc") != "0", "On", "Off"),
            toggle("jogador", "Join servers as", "spectator", settings.spectator, "Spectator", "Player"),
            colors("time", "Team model color", "teamcolor", teamColors("teamcolor", settings.teamColor)),
            colors("time", "Enemy model color", "enemycolor", teamColors("enemycolor", settings.enemyColor)),
            pick("time", "Fullbright skins", "r_fullbrightskins", num(qw::realOf(var("r_fullbrightskins").c_str()), "%g"), {{"Off", "0"}, {"50%", "0.5"}, {"Full", "1"}}),
            toggle("time", "Team message with nothing taken", "tp_tooksilent", var("tp_tooksilent") == "0", "Sent", "Kept quiet"),
            toggle("time", "Team message with nothing in sight", "tp_pointsilent", var("tp_pointsilent") == "0", "Sent", "Kept quiet"),
            toggle("time", "Places in color", "tp_loc_color", var("tp_loc_color") != "0", "On", "Off"),
            tints("time", "Tint team models", "r_teamskincolor"),
            tints("time", "Tint enemy models", "r_enemyskincolor"),
            pick("time", "Tint method", "r_skincolormode", var("r_skincolormode"), {{"Alone", "0"}, {"Over the skin", "5"}, {"Added", "4"}, {"Inverted", "2"}}),
            wear("Team skin", "teamskin", settings.teamSkin),
            wear("Enemy skin", "enemyskin", settings.enemySkin),
            pick("time", "Skin per teammate", "teamforceskins", var("teamforceskins"), {{"Off", "0"}, {"By name", "1"}, {"By userid", "2"}, {"t1, t2, t3...", "3"}}),
            pick("time", "Skin per enemy", "enemyforceskins", var("enemyforceskins"), {{"Off", "0"}, {"By name", "1"}, {"By userid", "2"}, {"e1, e2, e3...", "3"}}),
            power("Team skin with quad", "teamquadskin"),
            power("Enemy skin with quad", "enemyquadskin"),
            power("Team skin with pentagram", "teampentskin"),
            power("Enemy skin with pentagram", "enemypentskin"),
            power("Team skin with both", "teambothskin"),
            power("Enemy skin with both", "enemybothskin"),
            toggle("time", "Player skins", "noskins", settings.noSkins, "Off (noskins)", "On"),
            // from the prettiest to the plainest
            step("video", "Choose for this PC", m.t("Test"), "", "video_test"),
            presetRow(),
            words("video", "All the art", "r_newart", [&] {
                std::vector<Swatch> s;
                for (int n : {0, 5, 3, 4, 1})
                    if ((n != 4 || m.camquake) && (n != 5 || m.faithful)) s.push_back({"transparent", "r_newart " + std::to_string(n), settings.newWorld == (n == 5 ? 1 : n) && settings.newWeapons == n && settings.newItems == n && settings.newPlayers == (n == 5 ? 1 : n),
                                 m.t(n == 3 ? "nQuake" : n == 4 ? "camQuake" : n == 5 ? "Remaster" : n ? "QWNext" : "Classic")});
                return s;
            }()),
            mapColors("Water", 0),
            mapColors("Under water", 5),
            bar("cores", "Tint inside liquids", "v_contentblend", settings.contentBlend / 100.f, 1),
            mapColors("Sky", 4),
            mapColors("Slime", 1),
            mapColors("Lava", 2),
            mapColors("Teleporter", 3),
            toggle("video", "Fullscreen", "fullscreen", settings.fullscreen, "On", "Off"),
            words("video", "Monitor", "vid_displaynumber", [&] {
                std::vector<Swatch> s{{"transparent", "vid_displaynumber -1", var("vid_displaynumber") == "-1", m.t("Automatic")}};
                for (size_t i = 0; i < m.display.screens.size(); i++)
                    s.push_back({"transparent", "vid_displaynumber " + std::to_string(i), var("vid_displaynumber") == std::to_string(i), std::to_string(i + 1) + (m.display.screens[i].empty() ? "" : ": " + m.display.screens[i].substr(0, 14))});
                return s;
            }()),
            words("video", "Graphics card", "vid_vulkan_device", [&] {
                std::vector<Swatch> s{{"transparent", "vid_vulkan_device -1", std::atoi(var("vid_vulkan_device").c_str()) < 0, m.t("Automatic")}};
                for (size_t i = 0; i < m.display.cards.size(); i++) {
                    std::string card = m.display.cards[i];
                    for (const char* maker : {"AMD ", "NVIDIA ", "Intel(R) ", "Radeon(TM) ", "Radeon ", "GeForce "}) if (card.rfind(maker, 0) == 0) card.erase(0, std::strlen(maker));
                    if (!card.empty()) s.push_back({"transparent", "vid_vulkan_device " + std::to_string(i), var("vid_vulkan_device") == std::to_string(i), card.substr(0, 14)});
                }
                return s;
            }()),
            toggle("video", "Window frame", "vid_win_borderless", var("vid_win_borderless") != "0", "None", "Normal"),
            toggle("video", "Window opens where it was", "vid_win_save_pos", var("vid_win_save_pos") != "0", "On", "Off"),
            toggle("video", "Window opens as large as it was", "vid_win_save_size", var("vid_win_save_size") != "0", "On", "Off"),
            toggle("video", "Flash on the taskbar", "vid_flashonactivity", var("vid_flashonactivity") != "0", "On", "Off"),
            words("video", "Resolution", "vid_width", [&] {
                std::vector<Swatch> s{{"transparent", "vid_usedesktopres 1", desk, m.t("As the desktop")}};
                for (const ScreenMode& d : m.display.modes) {
                    const std::string size = std::to_string(d.w) + "x" + std::to_string(d.h);
                    if (s.size() < 9 && std::none_of(s.begin(), s.end(), [&](const Swatch& o) { return o.text == size; }))
                        s.push_back({"transparent", screenMode(d), !desk && size == var("vid_width") + "x" + var("vid_height"), size});
                }
                return s;
            }()),
            words("video", "Refresh rate", "vid_displayfrequency", [&] {
                std::vector<Swatch> s;
                for (const ScreenMode& d : m.display.modes) {
                    const std::string rate = std::to_string(std::lround(d.hz)) + " Hz";
                    if (d.w == wide && d.h == high && s.size() < 8 && std::none_of(s.begin(), s.end(), [&](const Swatch& o) { return o.text == rate; }))
                        s.push_back({"transparent", screenMode(d), std::lround(d.hz) == std::lround(desk ? m.display.now.hz : qw::numberOf(var("vid_displayfrequency").c_str())), rate});
                }
                return s;
            }()),
            words("video", "Smoothest FPS for this screen", "fps_match", [&] {
                std::vector<Swatch> s{{"transparent", "cl_maxfps 0", !settings.maxFps, m.t("No limit")}};
                for (const int f : smoothFps(m.display.now.hz)) s.push_back({"transparent", "vsync 0; cl_maxfps " + std::to_string(f), !settings.vsync && settings.maxFps == f, std::to_string(f)});
                if (const int v = variableFps(m.display.now.hz); v >= 30)
                    s.push_back({"transparent", "vsync 1; cl_maxfps " + std::to_string(v), settings.vsync && settings.maxFps == v, "G-Sync / FreeSync: " + std::to_string(v)});
                return s;
            }()),
            step("video", "FPS cap", settings.maxFps ? std::to_string(settings.maxFps) : m.t("Uncapped"),
                 "cl_maxfps " + std::to_string(fpsStep(settings.maxFps, -1)), "cl_maxfps " + std::to_string(fpsStep(settings.maxFps, 1))),
            words("video", "V-sync", "vsync", [&] {
                const bool tearFree = var("vid_tearfree") != "0";
                std::vector<Swatch> s{{"transparent", "vsync 0; vid_tearfree 0", !settings.vsync && !(tearFree && m.display.tearFree), m.t("Off (lower latency)")}};
                if (m.display.tearFree) s.push_back({"transparent", "vsync 0; vid_tearfree 1", !settings.vsync && tearFree, m.t("Fast: no tearing, free FPS")});
                s.push_back({"transparent", "vsync 1", settings.vsync, m.t("On")});
                return s;
            }()),
            pick("video", "Low latency", "r_lowlatency", std::to_string(settings.lowLatency), {{"Off", "0"}, {"On", "1"}, {"Maximum", "2"}}),
            step("video", "Field of view", std::to_string(settings.fov) + "°", "fov " + std::to_string(settings.fov - 5), "fov " + std::to_string(settings.fov + 5)),
            bar("video", "Natural wide view", "fov_natural_scale", real("fov_natural_scale"), 1, 1, "fov_natural", var("fov_natural") != "0"),
            words("video", "Upscaling and sharpness", "renderscale", [&] {
                std::vector<Swatch> s;
                for (const auto& [name, v] : {std::pair{"Performance", 50}, std::pair{"Balanced", 59}, std::pair{"Quality", 67}, std::pair{"Ultra quality", 77}, std::pair{"Native", 100}, std::pair{"Sharper", 150}, std::pair{"Sharpest", 200}})
                    s.push_back({"transparent", std::string(v < 100 && !settings.fsr ? "r_fsr 1; " : "") + "renderscale " + std::to_string(v), settings.renderScale == v && (v >= 100 || settings.fsr), m.t(name) + " " + std::to_string(v) + "%"});
                return s;
            }()),
            step("video", "3D resolution", std::to_string(settings.renderScale) + "%", "renderscale " + std::to_string(settings.renderScale - 5),
                 "renderscale " + std::to_string(settings.renderScale + 5)),
            m.display.dlss ? pick("video", "FSR and DLSS", "r_fsr", std::to_string(settings.fsr), {{"Off", "0"}, {settings.renderScale < 100 ? "FSR 1 (lightest)" : "FSR 1 (needs 3D below 100%)", "1"}, {"FSR 2 (smoothest)", "2"}, {"DLSS", "3"}})
                           : pick("video", "FSR", "r_fsr", std::to_string(std::min(settings.fsr, 2)), {{"Off", "0"}, {settings.renderScale < 100 ? "FSR 1 (lightest)" : "FSR 1 (needs 3D below 100%)", "1"}, {"FSR 2 (smoothest)", "2"}}),
            step("video", "Gamma (lower is brighter)", num(gam, "%.2f"), "gamma " + num(std::max(0.3f, gam - 0.05f), "%.2f"),
                 "gamma " + num(std::min(1.f, gam + 0.05f), "%.2f")),
            toggle("hud", "HUD", "hud", settings.showHud, "Visible", "Hidden"),
            pick("hud", "Look of the HUD", "hud_preset", [&]() -> std::string {  // a style set by hand in the console counts too
                const std::string ready = var("hud_ready"), style = !m.hasArt && (settings.hudStyle == "placas" || settings.hudStyle == "league") ? "simples" : settings.hudStyle;
                if (!ready.empty() && qw::hudPresetStyle(ready) == style) return ready;
                return style == "ezquake" ? "mine" : style == "simples" ? "bar" : style == "placas" ? "plates" : style;
            }(), [&] {
                std::vector<std::pair<const char*, std::string>> all;
                if (!var("hud_ready").empty() || settings.hudStyle == "ezquake") all.push_back({"My own", "mine"});
                all.insert(all.end(), {{"Arena", "arena"}, {"Edge", "edge"}, {"Core", "core"}, {"Corners", "corners"}, {"Strip", "strip"}, {"Near the crosshair", "focus"}});
                if (m.hasArt) all.insert(all.end(), {{"League", "league"}, {"Steel plates", "plates"}});
                all.push_back({"Quake's bar, remade", "bar"});
                if (std::find(m.hudPictures.begin(), m.hudPictures.end(), "hud_remaster") != m.hudPictures.end()) all.push_back({"Quake's bar, Remaster", "remaster"});
                all.insert(all.end(), {{"Quake's bar, Classic", "original"}, {"ezQuake's", "ezquake"}});
                return all;
            }()),
            pick("hud", "Teammates (health, armor, weapon, place)", "hud_team", var("hud_team"), {{"Off", "0"}, {"On the left", "1"}, {"On the right", "2"}, {"ezQuake's list", "3"}}),
            pick("hud", "Score and time at the top", "hud_match", var("hud_match"), {{"Off", "0"}, {"With our HUDs", "1"}, {"Always", "2"}}),
            pick("hud", "Broadcast HUD", "hud_broadcast", var("hud_broadcast"), {{"Off", "0"}, {"In Broadcast", "1"}, {"Demos too", "2"}}),
            pick("hud", "Split screen in demos and QTV", "cl_multiview", var("cl_multiview"), {{"One player", "0"}, {"Two players", "2"}, {"Four players", "4"}}),
            toggle("hud", "How much of the map each team holds", "hud_teamholdbar_show", var("hud_teamholdbar_show") != "0", "Shown", "Hidden"),
            toggle("hud", "Which team holds each item", "hud_teamholdinfo_show", var("hud_teamholdinfo_show") != "0", "Shown", "Hidden"),
            pick("hud", "Split screen: how", "cl_mvinset", var("cl_mvinset"), {{"Side by side", "0"}, {"One above the other", "2"}, {"Small windows", "1"}}),
            pick("hud", "Small windows: where", "cl_mvinset_corner", var("cl_mvinset_corner"), {{"Bottom right", "bottomright"}, {"Top right", "topright"}, {"Top left", "topleft"}, {"Bottom left", "bottomleft"}}),
            pick("hud", "Small windows: size", "cl_mvinset_size", var("cl_mvinset_size"), {{"Small", "0.2"}, {"Normal", "0.25"}, {"Large", "0.33"}}),
            pick("hud", "Player's name and health in each view", "cl_mvdisplayhud", var("cl_mvdisplayhud"), {{"Off", "0"}, {"At the bottom", "1"}, {"At the top", "2"}}),
            toggle("hud", "The same in the small windows", "cl_mvinsethud", var("cl_mvinsethud") != "0", "On", "Off"),
            toggle("hud", "Crosshair in each view", "cl_mvinsetcrosshair", var("cl_mvinsetcrosshair") != "0", "On", "Off"),
            pick("hud", "Watching a server starts", "viewer_follow", var("viewer_follow"), {{"Behind a player", "1"}, {"Free camera", "0"}}),
            pick("hud", "Buttons over a demo or a broadcast", "viewer_panel", var("viewer_panel"), {{"Never", "0"}, {"On mouse move", "1"}, {"Always", "2"}}),
            pick("hud", "Small map in the broadcast HUD", "viewer_map", var("viewer_map"), {{"Off", "0"}, {"From above", "1"}, {"3D model", "2"}}),
            toggle("hud", "Players through walls, in demos and QTV", "gl_spec_xray", var("gl_spec_xray") != "0", "On", "Off"),
            pick("hud", "Heat map over it, in demos", "viewer_heat", var("viewer_heat"), {{"Off", "0"}, {"Player on camera", "1"}, {"Their team", "2"}, {"Everyone", "3"}}),
            step("hud", "Move and resize the HUD", m.t("Open"), "", "hud_editor"),
            words("hud", "Pictures of the elements", "hud_pictures", [&] {
                std::vector<Swatch> s;
                for (const std::string& p : m.hudPictures)
                    s.push_back({"transparent", "hud_pictures " + p, p == pictures, p == "wad" ? m.t("New") : p == "original" ? m.t("Classic") : p == "hud_remodelado" ? m.t("Symbols, remade") : p == "hud_simples" ? m.t("Simple weapons") : p == "hud_remaster" ? m.t("Remaster") : setName(p)});
                return s;
            }()),
            pick("efeitos", "Particles", "r_particles", std::to_string(settings.particles), {{"Off", "0"}, {"Classic", "1"}, {"QWNext effects", "2"}}),
            words("efeitos", "Look of all the effects", "fx_*", [&] {
                std::vector<Swatch> s;
                for (const auto& [name, v] : {std::pair{"Plasma", "1"}, std::pair{"Fire and smoke", "2"}}) {
                    Swatch w{"transparent", "", settings.particles == 2, m.t(name)};
                    for (const char* c : {"fx_explosions", "fx_trails", "fx_impacts", "fx_blood", "fx_teleports", "fx_lightning"}) {
                        w.cmd += std::string(c) + " " + v + "; ";
                        w.on = w.on && var(c) == v;
                    }
                    w.cmd += "r_particles 2";
                    s.push_back(w);
                }
                return s;
            }()),
            pick("efeitos", "Explosion look", "fx_explosions", var("fx_explosions"), {{"Plasma", "1"}, {"Fire and smoke", "2"}, {"Off", "0"}}),
            pick("efeitos", "Rocket and grenade trail look", "fx_trails", var("fx_trails"), {{"Plasma", "1"}, {"Fire and smoke", "2"}, {"Off", "0"}}),
            pick("efeitos", "Shots on walls", "fx_impacts", var("fx_impacts"), {{"Plasma", "1"}, {"Fire and smoke", "2"}, {"Off", "0"}}),
            pick("efeitos", "Blood look", "fx_blood", var("fx_blood"), {{"New", "1"}, {"Drops", "2"}, {"Off", "0"}}),
            pick("efeitos", "Teleport look", "fx_teleports", var("fx_teleports"), {{"Plasma", "1"}, {"Sparks", "2"}, {"Off", "0"}}),
            pick("efeitos", "Lightning on walls", "fx_lightning", var("fx_lightning"), {{"Plasma", "1"}, {"Sparks", "2"}, {"Off", "0"}}),
            bar("efeitos", "Effects: how visible", "fx_alpha", real("fx_alpha"), 1),
            bar("efeitos", "Explosions: how visible", "fx_explosions_alpha", real("fx_explosions_alpha"), 1),
            bar("efeitos", "Particles: how many", "fx_amount", real("fx_amount"), 3),
            pick("efeitos", "Particles: size", "fx_size", var("fx_size"), {{"Tiny", "0.4"}, {"Small", "0.7"}, {"Normal", "1"}, {"Large", "1.5"}}),
            pick("efeitos", "Particles: how long", "fx_time", var("fx_time"), {{"Brief", "0.4"}, {"Shorter", "0.7"}, {"Normal", "1"}, {"Longer", "1.6"}}),
            tints("efeitos", "Color of explosions", "fx_explosion_color"),
            tints("efeitos", "Color of rocket and grenade trails", "fx_trail_color"),
            tints("efeitos", "Color of blood", "fx_blood_color"),
            toggle("efeitos", "Marks on walls and floors", "fx_marks", var("fx_marks") != "0", "On", "Off"),
            bar("efeitos", "Weapon in hand", "r_drawviewmodel", settings.drawViewModel, 1),
            pick("efeitos", "Eye height", "v_viewheight", var("v_viewheight"), {{"Lower", "-4"}, {"As in Quake", "0"}, {"Higher", "4"}}),
            step("efeitos", "Weapon length", num(qw::realOf(var("r_viewmodelsize").c_str()), "%.1f"), "r_viewmodelsize " + num(std::max(0.f, qw::realOf(var("r_viewmodelsize").c_str()) - 0.1f), "%.1f"),
                 "r_viewmodelsize " + num(std::min(1.f, qw::realOf(var("r_viewmodelsize").c_str()) + 0.1f), "%.1f")),
            toggle("efeitos", "Weapon shown in demos", "r_viewmodellastfired", var("r_viewmodellastfired") != "0", "Last one fired", "The one held"),
            pick("efeitos", "My lightning bolt follows", "cl_fakeshaft", num(settings.fakeShaft, "%g"), {{"The server", "0"}, {"In between", "0.5"}, {"My crosshair", "1"}}),
            pick("efeitos", "Lightning bolt", "r_shaftlook", var("r_shaftlook"), {{"Thick, the first one", "0"}, {"Thin, the new one", "1"}}),
            bar("efeitos", "Glow of the lightning gun", "r_shaftglow", real("r_shaftglow"), 1),
            pick("efeitos", "Lightning opacity", "r_shaftalpha", num(std::round(boltAlpha(real("r_shaftalpha")) * 4) / 4, "%g"), {{"25%", "0.25"}, {"50%", "0.5"}, {"75%", "0.75"}, {"100%", "1"}}),  // never off: the bolt must be seen
            tints("efeitos", "Color of rockets", "gl_custom_rocket_color"),
            tints("efeitos", "Color of grenades", "gl_custom_grenade_color"),
            tints("efeitos", "Color of nails", "gl_custom_spike_color"),
            tints("efeitos", "Color of the lightning", "gl_custom_lg_color"),
            toggle("efeitos", "Nails in flight", "cl_hidenails", var("cl_hidenails") != "0", "Hidden", "Shown"),
            toggle("efeitos", "Rockets in flight", "cl_hiderockets", var("cl_hiderockets") != "0", "Hidden", "Shown"),
            bar("efeitos", "Blood", "r_blood", real("r_blood"), 3),
            words("efeitos", "Lean when strafing", "cl_rollangle", [&] {
                std::vector<Swatch> s;
                for (int v : {0, 1, 2, 5}) s.push_back({"transparent", "cl_rollangle " + std::to_string(v), qw::realOf(var("cl_rollangle").c_str()) == static_cast<float>(v), v ? std::to_string(v) + "°" : m.t("Off")});
                return s;
            }()),
            words("efeitos", "Jolt when hurt", "v_kicktime", {
                {"transparent", "v_kicktime 0", var("v_kicktime") == "0", m.t("Off")},
                {"transparent", "v_kicktime 0.5; v_kickroll 0.6; v_kickpitch 0.6", var("v_kicktime") != "0", m.t("As in Quake")}}),
            pick("efeitos", "Lean: how soon", "cl_rollspeed", var("cl_rollspeed"), {{"At a slow step", "100"}, {"As in Quake", "200"}, {"At full speed", "320"}}),
            jolt("Jolt when hurt: up and down", "v_kickpitch"),
            jolt("Jolt when hurt: to the sides", "v_kickroll"),
            gunPlace("Weapon: left and right", 0),
            gunPlace("Weapon: down and up", 1),
            gunPlace("Weapon: back and forward", 2),
            pick("efeitos", "Explosions", "r_explosiontype", var("r_explosiontype"), {{"Full", "0"}, {"Big", "7"}, {"Green", "8"}, {"Fireball only", "1"}, {"Sparks only", "9"}, {"Teleport splash", "2"}, {"Small", "3"}, {"Blood", "4"}, {"Gunshots", "5"}, {"Blob", "6"}, {"None", "10"}}),
            bar("efeitos", "Flash when you take damage", "v_damagecshift", real("v_damagecshift"), 0.5f, 0.5f),
            bar("efeitos", "Flash when you take an item", "cl_bonusflash", real("cl_bonusflash"), 1),
            toggle("efeitos", "Outline of quad and pentagram", "gl_powerupshells", var("gl_powerupshells") != "0", "On", "Off"),
            toggle("efeitos", "The outline on my weapon too", "gl_powerupshells_weapon", var("gl_powerupshells_weapon") != "0", "On", "Off"),
            bar("efeitos", "Glow of quad and pentagram", "r_powerupglow_scale", real("r_powerupglow_scale"), 1, 1, "r_powerupglow", var("r_powerupglow") != "0"),
            toggle("efeitos", "Weapon recoil", "v_gunkick", var("v_gunkick") != "0", "On", "Off"),
            toggle("efeitos", "Dead bodies", "cl_deadbodyfilter", var("cl_deadbodyfilter") != "0", "Hidden", "Shown"),
            toggle("efeitos", "Backpacks", "cl_backpackfilter", var("cl_backpackfilter") != "0", "Hidden", "Shown"),
            toggle("efeitos", "Gibs", "cl_gibfilter", var("cl_gibfilter") != "0", "Hidden", "Shown"),
            bar("efeitos", "Muzzle flashes", "cl_muzzleflash_scale", real("cl_muzzleflash_scale"), 1, 1, "cl_muzzleflash", var("cl_muzzleflash") != "0"),
            bar("efeitos", "Rocket light", "r_rocketlight", real("r_rocketlight"), 1),
            bar("efeitos", "Explosion light", "r_explosionlight", real("r_explosionlight"), 1),
            pick("efeitos", "Rocket trail", "r_rockettrail", var("r_rockettrail"), {{"Off", "0"}, {"Its own", "1"}, {"Grenade's", "2"}, {"Thin", "3"}, {"Smoky", "12"}, {"Plasma, blue", "8"}, {"Lava", "9"}, {"Fuel rod, green", "10"}, {"Spiral", "11"}, {"Light blood", "4"}, {"Blood", "5"}, {"Tracer, green", "6"}, {"Tracer, orange", "7"}}),
            pick("efeitos", "Grenade trail", "r_grenadetrail", var("r_grenadetrail"), {{"Off", "0"}, {"Its own", "1"}, {"Rocket's", "2"}, {"Thin", "3"}, {"Smoky", "12"}, {"Plasma, blue", "8"}, {"Lava", "9"}, {"Fuel rod, green", "10"}, {"Spiral", "11"}, {"Light blood", "4"}, {"Blood", "5"}, {"Tracer, green", "6"}, {"Tracer, orange", "7"}}),
            toggle("efeitos", "Torch flames", "r_drawflame", var("r_drawflame") != "0", "On", "Off"),
            bar("efeitos", "Dynamic lights", "r_dynamic_scale", real("r_dynamic_scale"), 1, 1, "r_dynamic", settings.dynamicLights),
            bar("efeitos", "Rain under the open sky", "gl_weather_rain", real("gl_weather_rain"), 2.5f),
            pick("efeitos", "Shadows on the floor", "r_shadows", var("r_shadows"), {{"Off", "0"}, {"Players", "1"}, {"Players and items", "2"}}),
            bar("efeitos", "Shadows: how dark", "r_shadows_scale", real("r_shadows_scale"), 1),
            bar("efeitos", "Glow around lamps", "gl_coronas", real("gl_coronas"), 2),
            pick("mundo", "Water surface", "r_refraction", var("r_refraction"), {{"Simple", "0"}, {"Refraction", "1"}, {"Refraction and reflections", "2"}}),
            bar("efeitos", "Light moving under water", "gl_caustics", real("gl_caustics"), 2),
            toggle("efeitos", "Colored lights", "r_colorlights", settings.colorLights, "On", "Off"),
            art("Map textures", "r_newart_world", settings.newWorld),
            [&] { Opt w = bar("mundo", "Water opacity", "r_wateralpha", settings.waterAlpha / 100.f, 1); w.swatches.erase(w.swatches.begin(), w.swatches.begin() + 2); return w; }(),  // from 10%
            toggle("video", "Smooth edges (FXAA)", "vid_framebuffer_fxaa", var("vid_framebuffer_fxaa") != "0", "On", "Off"),
            step("video", "Anti-aliasing (MSAA)", settings.msaa > 1 ? std::to_string(settings.msaa) + "x" : m.t("Off"), "r_msaa " + std::to_string(settings.msaa > 2 ? settings.msaa / 2 : 0),
                 "r_msaa " + std::to_string(std::clamp(settings.msaa * 2, 2, 8))),
            toggle("video", "Fast textures", "r_texturecache", var("r_texturecache") != "0", "On", "Off"),
            pick("video", "Texture size", "gl_max_size", var("gl_max_size"), {{"256", "256"}, {"512", "512"}, {"1024", "1024"}, {"Full", "2048"}}),
            pick("video", "Texture pixels", "gl_texturemode", var("gl_texturemode").rfind("gl_nearest", 0) == 0 ? "gl_nearest_mipmap_linear" : "gl_linear_mipmap_linear", {{"Smooth", "gl_linear_mipmap_linear"}, {"Square", "gl_nearest_mipmap_linear"}}),
            toggle("mundo", "Colored light of the map", "gl_loadlitfiles", var("gl_loadlitfiles") != "0", "On", "Off"),
            toggle("mundo", "Glowing parts", "gl_lumatextures", var("gl_lumatextures") != "0", "On", "Off"),
            pick("mundo", "Light on models", "gl_smoothmodels", var("gl_smoothmodels"), {{"Soft", "1"}, {"Facets", "0"}, {"Even", "2"}}),
            pick("mundo", "Skin detail", "gl_playermip", var("gl_playermip"), {{"Full", "0"}, {"Less", "2"}, {"Little", "3"}, {"Plain blocks", "5"}}),
            pick("mundo", "Texture detail", "gl_miptexlevel", var("gl_miptexlevel"), {{"Full", "0"}, {"Less", "1"}, {"Little", "2"}, {"Plain blocks", "3"}}),
            step("video", "Texture sharpness", settings.anisotropy > 1 ? std::to_string(settings.anisotropy) + "x" : m.t("Off"), "r_anisotropy " + std::to_string(std::max(settings.anisotropy / 2, 1)),
                 "r_anisotropy " + std::to_string(std::clamp(settings.anisotropy * 2, 2, 16))),
            step("mundo", "The Museum (old and new models side by side)", m.t("Open"), "", "map museum"),
            step("mundo", "QWNext art", m.artState == "ready" ? m.t("Installed") : m.artState == "busy" ? std::to_string(m.artPercent) + "%" : m.artState == "part" ? m.t("Get what is missing") : m.t("Download"), "", "art_download"),
            toggle("mundo", "Simple liquids", "r_fastturb", settings.fastTurb, "On", "Off"),
            pick("mundo", "Outlines", "gl_outline", var("gl_outline"), {{"Off", "0"}, {"Models", "1"}, {"Map edges", "2"}, {"Both", "3"}}),
            toggle("mundo", "Outline of players in their shirt color", "gl_outline_use_player_color", var("gl_outline_use_player_color") != "0", "On", "Off"),
            pick("mundo", "Without textures", "r_drawflat", var("r_drawflat"), {{"Off", "0"}, {"All", "1"}, {"Floors", "2"}, {"Walls", "3"}}),
            pick("mundo", "Without textures: how", "r_drawflat_mode", var("r_drawflat_mode"), {{"One color", "0"}, {"Tinted texture", "1"}, {"Color and light", "2"}}),
            tints("cores", "Color of the floors", "r_floorcolor"),
            tints("cores", "Color of the walls", "r_wallcolor"),
            toggle("mundo", "3D sky", "r_sky3d", settings.sky3d, "On", "Off"),
            words("mundo", "Sky pictures", "r_skyname", [&] {
                const std::string now = var("r_skyname");
                std::vector<Swatch> s = {{"transparent", "r_skyname off", now == "off", m.t("Off")}, {"transparent", "r_skyname \"\"", now.empty(), m.t("As the map asks")}};
                for (const std::string& n : m.skies) s.push_back({"transparent", "r_skyname " + n, now == n, n});
                return s;
            }()),
            art("Weapons", "r_newart_weapons", settings.newWeapons),
            pick("mundo", "Simple items stand", "gl_simpleitems_orientation", var("gl_simpleitems_orientation"), {{"Flat to the screen", "2"}, {"Upright", "0"}, {"Upright, turned to you", "1"}, {"Upright, spinning", "3"}}),
            words("mundo", "Items on the map", "gl_simpleitems", [&] {
                std::vector<Swatch> s{{"transparent", "gl_simpleitems 0", !settings.simpleItems, m.t("3D models")}};
                for (const auto& [name, v] : {std::pair{"nQuake pictures", "3"}, {"Our signs", "1"}, {"Little models", "2"}, {"My own pictures", "0"}})
                    s.push_back({"transparent", std::string("gl_simpleitems 1; gl_simpleitems_ours ") + v, settings.simpleItems && var("gl_simpleitems_ours") == v, m.t(name)});
                return s;
            }()),
            art("Items", "r_newart_items", settings.newItems),
            words("mundo", "Player model of my own", "r_playermodel", [&] {
                const std::string now = var("r_playermodel");
                std::vector<Swatch> s{{"transparent", "r_playermodel \"\"", now.empty(), m.t("None")}};
                for (const WeaponSkin& b : m.bodies) {
                    const bool locked = fragsFor(m.frags, "player") < b.frags;
                    s.push_back({"transparent", "r_playermodel " + b.id, b.id == now, b.name + (locked ? "  " + m.t("Lv") + " " + std::to_string(playerLevel(b.frags)) : ""), locked});
                }
                return s;
            }()),
            toggle("mundo", "Simple sky", "r_fastsky", settings.fastSky, "On", "Off"),
            toggle("mundo", "Fullbright world", "r_fullbright", settings.fullbright, "On", "Off"),
            bar("efeitos", "Bloom", "r_bloom_scale", real("r_bloom_scale"), 1, 1, "r_bloom", settings.bloom),
            toggle("mundo", "Items rise and fall", "cl_model_bobbing", var("cl_model_bobbing") != "0", "On", "Off"),
            bar("efeitos", "Screen tints (hits, powerups, liquids)", "gl_cshiftpercent", real("gl_cshiftpercent"), 100, 100, "gl_polyblend", var("gl_polyblend") != "0"),
            toggle("arsenal", "Show the weapon chosen for the next shot", "r_viewpreselgun", var("r_viewpreselgun") != "0", "On", "Off"),
            pick("efeitos", "View bob", "cl_bob", bobText(settings.viewBob), {{"Off", "0"}, {"A little", "0.01"}, {"As in Quake", "0.02"}, {"Strong", "0.04"}}),
            pick("jogador", "Send each move again (against packet loss)", "cl_c2sdupe", var("cl_c2sdupe"), {{"Off", "0"}, {"Once", "1"}, {"Twice", "2"}, {"Three times", "3"}}),
            pick("jogador", "Play with the ping of", "cl_delay_packet_target", var("cl_delay_packet_target"), {{"My own", "0"}, {"25 ms", "25"}, {"50 ms", "50"}, {"75 ms", "75"}, {"100 ms", "100"}, {"150 ms", "150"}}),
            toggle("jogador", "Steady sending to the server", "cl_steadysend", var("cl_steadysend") != "0", "On", "Off"),
            toggle("jogador", "When the player you watch dies", "cl_track_killer", var("cl_track_killer") != "0", "Go to the killer", "Stay"),
            toggle("jogador", "Spectator camera", "cl_chasecam", settings.chaseCam, "Behind the player", "First person"),
            pick("hud", "Over players", "scr_autoid", std::to_string(settings.autoId), {{"Nothing", "0"}, {"Name", "1"}, {"+ bars", "2"}, {"+ armor", "3"}, {"+ RL", "4"}, {"+ weapon", "5"}}),
            pick("hud", "Teammate in the crosshair", "cl_autoshownick", var("cl_autoshownick"), {{"Off", "0"}, {"Name and health", "1"}, {"Short", "2"}}),
            toggle("hud", "Over teammates in a match", "scr_autoid_ingame", var("scr_autoid_ingame") == "1", "Shown", "Hidden"),
            pick("hud", "Size of the frag list", "r_tracker_scale", var("r_tracker_scale"), {{"Small", "0.8"}, {"Normal", "1"}, {"Large", "1.4"}, {"Huge", "2"}}),
            pick("hud", "Frags in the list", "r_tracker_frags", var("r_tracker_frags"), {{"None", "0"}, {"Only mine", "1"}, {"Everyone's", "2"}}),
            pick("hud", "Most lines in the frag list", "r_tracker_messages", var("r_tracker_messages"), {{"4", "4"}, {"8", "8"}, {"12", "12"}, {"20", "20"}}),
            pick("hud", "Each frag stays for", "r_tracker_time", var("r_tracker_time"), {{"2 s", "2"}, {"4 s", "4"}, {"6 s", "6"}, {"10 s", "10"}}),
            pick("hud", "Room for Quake's bar (ezQuake elements)", "scr_viewsize", var("scr_viewsize").empty() ? "100" : var("scr_viewsize"), {{"Whole bar", "100"}, {"Without ammo", "110"}, {"None", "120"}}),
            toggle("hud", "Newest frag", "r_tracker_reverse", var("r_tracker_reverse") != "0", "On top", "At the bottom"),
            toggle("hud", "Weapon in the frag list", "r_tracker_weapon_first", var("r_tracker_weapon_first") != "0", "Before the names", "Between the names"),
            tints("hud", "Color of our frags", "r_tracker_color_myfrag"),
            tints("hud", "Color when we are fragged", "r_tracker_color_fragonme"),
            tints("hud", "Name of who frags with quad", "r_tracker_color_quadfrag"),
            pick("hud", "Size of the weapons in it", "r_tracker_images_scale", var("r_tracker_images_scale"), {{"Small", "0.8"}, {"Normal", "1"}, {"Large", "1.3"}}),
            toggle("hud", "Flags in the frag list (CTF)", "r_tracker_flags", var("r_tracker_flags") != "0", "Shown", "Hidden"),
            toggle("hud", "Items taken in the frag list (demos)", "r_tracker_pickups", var("r_tracker_pickups") != "0", "Shown", "Hidden"),
            toggle("hud", "Weapons in the frag list", "r_tracker_images", var("r_tracker_images") != "0", "Pictures", "Names"),
            toggle("hud", "Health and ammo", "cl_hudswap", var("cl_hudswap") == "0", "Health on the left", "Health on the right"),
            toggle("hud", "What the player on camera took, in demos", "mvd_status", var("mvd_status") != "0", "Shown", "Hidden"),
            toggle("hud", "Damage numbers", "scr_damage_floating", var("scr_damage_floating") != "0", "Over whom you hit", "Off"),
            pick("hud", "Size of the damage numbers", "scr_damage_scale", var("scr_damage_scale"), {{"Small", "0.75"}, {"Normal", "1"}, {"Large", "1.5"}, {"Huge", "2"}}),
            toggle("som", "Sound when you hit somebody", "scr_damage_hitbeep", var("scr_damage_hitbeep") != "0", "On", "Off"),
            toggle("hud", "Frag streaks in the frag list", "r_tracker_streaks", var("r_tracker_streaks") != "0", "Shown", "Hidden"),
            toggle("hud", "Kills and deaths on the scoreboard", "scr_scoreboard_showfrags", var("scr_scoreboard_showfrags") != "0", "Shown", "Hidden"),
            toggle("hud", "Scoreboard rows", "scr_scoreboard_fillcolored", var("scr_scoreboard_fillcolored") != "0", "In the shirt's color", "Plain"),
            toggle("hud", "Player colors on the scoreboard", "scr_scoreboard_forcecolors", var("scr_scoreboard_forcecolors") != "0", "Team and enemy colors", "As each player chose"),
            pick("hud", "Scoreboard size", "scr_scoreboard_scale", var("scr_scoreboard_scale"), {{"75%", "0.75"}, {"100%", "1"}, {"125%", "1.25"}, {"150%", "1.5"}}),
            pick("hud", "Darker view behind the scoreboard", "scr_scoreboard_fadescreen", var("scr_scoreboard_fadescreen"), {{"Off", "0"}, {"A little", "0.4"}, {"Much", "0.75"}}),
            toggle("hud", "Names of logged in players", "scr_scoreboard_login_names", var("scr_scoreboard_login_names") != "0", "Of the account", "Of the game"),
            tints("hud", "Color of logged in names", "scr_scoreboard_login_color"),
            toggle("hud", "Whom each spectator follows", "scr_scoreboard_showtracking", var("scr_scoreboard_showtracking") != "0", "Shown", "Hidden"),
            toggle("hud", "Who watches over QTV, on the scoreboard", "scr_scoreboard_showqtvusers", var("scr_scoreboard_showqtvusers") != "0", "Shown", "Hidden"),
            toggle("hud", "Time of day on the scoreboard", "scr_scoreboard_showclock", var("scr_scoreboard_showclock") != "0", "Shown", "Hidden"),
            toggle("hud", "Speedometer", "show_speed", settings.showSpeed, "Visible", "Hidden"),
            pick("hud", "Time of day", "scr_clock", settings.showClock ? "1; scr_clock_place " + var("scr_clock_place") : "0", {{"Off", "0"}, {"Beside the FPS", "1; scr_clock_place fps"}, {"Top left", "1; scr_clock_place topleft"},
                 {"Top right", "1; scr_clock_place topright"}, {"Bottom left", "1; scr_clock_place bottomleft"}, {"Bottom right", "1; scr_clock_place bottomright"}}),
            toggle("controles", "Always run", "cl_run", settings.alwaysRun, "On", "Off"),
            pick("controles", "Mouse up and down does", "freelook", var("freelook"), {{"Looks", "1"}, {"Walks", "0"}}),
            toggle("controles", "Invert mouse", "invertmouse", settings.invertMouse, "On", "Off"),
            toggle("controles", "Windows key while playing", "sys_disablewinkeys", var("sys_disablewinkeys") != "0", "Blocked", "Works"),
            pick("controles", "Weapon keys", "cl_weaponpreselect", var("cl_weaponpreselect"), {{"Switch at once", "0"}, {"With the shot", "1"}, {"At once if firing", "2"}, {"Shot, only 1on1", "3"}, {"1on1, or if firing", "4"}}),
            pick("controles", "After the shot, hide the weapon", "cl_weaponhide", var("cl_weaponhide"), {{"Off", "0"}, {"On", "1"}, {"Only in 1on1", "2"}}),
            toggle("controles", "Hide it behind the", "cl_weaponhide_axe", var("cl_weaponhide_axe") != "0", "Axe", "Shotgun"),
            toggle("controles", "Attack when dead", "cl_smartspawn", var("cl_smartspawn") != "0", "Only respawns", "As in Quake"),
            toggle("controles", "Jump swims up in water", "cl_smartjump", var("cl_smartjump") != "0", "On", "Off"),
            pick("controles", "Left and right held together", "cl_socd", var("cl_socd"), {{"Stop", "0"}, {"Last one wins", "1"}, {"Left wins", "2"}, {"Right wins", "3"}}),
            pick("controles", "Pause between strafes", "cl_safestrafe", var("cl_safestrafe"), {{"Off", "0"}, {"1 command", "1"}, {"2 commands", "2"}, {"3 commands", "3"}}),
            step("controles", "Mouse sensitivity", num(sens, "%.1f"), "sensitivity " + num(std::max(0.1f, sens - 0.5f), "%.1f"),
                 "sensitivity " + num(sens + 0.5f, "%.1f")),
            [&] {  // against m_yaw, which each player sets; an inverted mouse stays inverted
                const auto times = [&](float k) { return num((settings.invertMouse ? -k : k) * std::fabs(settings.mYaw), "%.3g"); };
                return pick("controles", "Mouse up and down", "m_pitch", num(settings.invertMouse ? -settings.mPitch : settings.mPitch, "%.3g"), {{"Half", times(0.5f)}, {"Slower", times(0.75f)}, {"Same as sideways", times(1)}, {"Faster", times(1.35f)}});
            }(),
            step("controles", "Mouse rate that arrives", m.display.mouseHz ? std::to_string(m.display.mouseHz) + " Hz" : m.t("Test"), "", "mouse_test"),
            pick("controles", "Mouse rate I set", "m_hz", var("m_hz"), {{"Any", "0"}, {"1000 Hz", "1000"}, {"2000 Hz", "2000"}, {"4000 Hz", "4000"}, {"8000 Hz", "8000"}}),
            pick("controles", "Mouse acceleration", "m_accel", var("m_accel") + "; m_accel_type " + var("m_accel_type"), {{"Off", "0; m_accel_type 0"}, {"A little", "0.05; m_accel_type 0"}, {"Medium", "0.15; m_accel_type 0"}, {"Strong", "0.4; m_accel_type 0"}}),
            bar("som", "Volume", "volume", vol, 1),
            bar("som", "Volume of the menu", "menu_sounds", real("menu_sounds"), 1),
            bar("som", "Volume of everybody's messages", "s_mm1_volume", real("s_mm1_volume"), 1),
            bar("som", "Volume of team messages", "s_mm2_volume", real("s_mm2_volume"), 1),
            bar("som", "Volume of spectators' messages", "s_spec_volume", real("s_spec_volume"), 1),
            bar("som", "Volume of other messages", "s_otherchat_volume", real("s_otherchat_volume"), 1),
            toggle("som", "Ambient sounds", "cl_staticsounds", var("cl_staticsounds") != "0", "On", "Off"),
            pick("som", "Wind and water around you", "s_ambientlevel", var("s_ambientlevel"), {{"Off", "0"}, {"Soft", "0.15"}, {"As in Quake", "0.3"}, {"Loud", "0.6"}}),
            toggle("som", "Other runners in a race", "s_silent_racing", var("s_silent_racing") == "0", "Heard", "Silent"),
            pick("som", "Sound of messages", "s_chat_custom", var("s_chat_custom"), {{"Off", "0"}, {"All", "1"}, {"Team only", "2"}}),
            toggle("interface", "Messages of who watches on QTV", "ignore_qtv", var("ignore_qtv") != "0", "Hidden", "Shown"),
            pick("interface", "Messages of spectators", "ignore_spec", var("ignore_spec"), {{"Shown", "0"}, {"Hidden when I play", "1"}, {"Always hidden", "2"}}),
            pick("interface", "Messages of opponents", "ignore_opponents", var("ignore_opponents"), {{"Shown", "0"}, {"Hidden", "1"}}),
            pick("interface", "The same message again and again", "ignore_flood", var("ignore_flood"), {{"Shown", "0"}, {"Hidden", "1"}, {"Hidden, team too", "2"}}),
            pick("interface", "The same message counts as again within", "ignore_flood_duration", var("ignore_flood_duration"), {{"2 s", "2"}, {"4 s", "4"}, {"10 s", "10"}, {"30 s", "30"}}),
            toggle("interface", "Colors in messages I read", "scr_coloredtext", var("scr_coloredtext") != "0", "On", "Off"),
            pick("interface", "Silence", "msg_filter", var("msg_filter"), {{"Off", "0"}, {"Only my team talks", "1"}, {"Nobody talks", "3"}, {"Hide my team", "2"}}),
            toggle("interface", "Messages of who watches through a proxy", "ignore_qizmo_spec", var("ignore_qizmo_spec") != "0", "Hidden", "Shown"),
            pick("interface", "Console opens", "scr_conspeed", var("scr_conspeed"), {{"At once", "9999"}, {"Sliding, fast", "1400"}, {"Sliding, slow", "500"}}),
            pick("interface", "Picture of the map behind the console", "scr_conback", var("scr_conback") == "2" ? "2" : "1", {{"Off", "1"}, {"On", "2"}}),
            pick("interface", "Names that Tab finds in the console", "con_completion_format", var("con_completion_format"), {{"Names only", "0"}, {"With their values", "2"}, {"And the default, if changed", "4"}, {"And the default, always", "1"}}),
            letters("Letters of the menu", "menu_textsize", {80, 90, 100, 110, 120}),
            letters("Letters of the messages in the game", "scr_textsize", {70, 85, 100, 115, 130, 150, 175, 200}),
            letters("Letters of the console", "con_textsize", {70, 85, 100, 115, 130, 150, 175, 200}),
#ifndef _WIN32  // Windows hands out its shortest, 10 ms, whatever is asked
            pick("som", "Sound reaches you", "s_desiredsamples", var("s_desiredsamples"), {{"As the system asks", "0"}, {"Soonest", "128"}, {"Soon", "256"}, {"Safer", "1024"}}),
#endif
            pick("som", "Sound quality", "s_khz", var("s_khz"), {{"44 kHz", "44"}, {"48 kHz", "48"}, {"96 kHz", "96"}}),
            toggle("hud", "Automatic camera stays with one team", "mvd_autotrack_lockteam", var("mvd_autotrack_lockteam") != "0", "On", "Off"),
            toggle("interface", "Saved consoles", "log_readable", var("log_readable") != "0", "Plain text", "With color codes"),
            toggle("hud", "Side of the frag list", "r_tracker_align_right", var("r_tracker_align_right") != "0", "Right", "Left"),
            toggle("efeitos", "My rockets look like", "cl_r2g", mod("cl_r2g") != "0", "Grenades", "Rockets"),
            toggle("interface", "Show who is typing or away", "scr_scoreboard_afk", var("scr_scoreboard_afk") != "0", "On", "Off"),
            toggle("interface", "QWLeague page", "menu_league", var("menu_league") != "0", "On", "Off"),
            toggle("interface", "QWLeague match found", "league_alert", var("league_alert") != "0", "Opens the page", "Only in the menu"),
            toggle("interface", "Sparks on Home", "menu_sparks", var("menu_sparks") != "0", "On", "Off"),
            pick("interface", "Logo", "menu_logo", var("menu_logo"), {{"Turning", "1"}, {"Still", "2"}, {"Flat", "0"}}),
            pick("interface", "My player on Home", "menu_player", var("menu_player"), {{"Off", "0"}, {"Follows the mouse", "3"}, {"Turning", "1"}, {"Still", "2"}}),
            pick("interface", "Who stands on Home", "menu_player_ours", var("menu_player_ours"), {{"Remaster", "4"}, {"Rune", "1"}, {"Forge", "2"}, {"Arena", "3"}, {"The one I play with", "0"}}),
            pick("interface", "Weapon on Home", "menu_player_weapon", var("menu_player_weapon"),
                 {{"Axe", "axe"}, {"SG", "sg"}, {"SSG", "ssg"}, {"NG", "ng"}, {"SNG", "sng"}, {"GL", "gl"}, {"RL", "rl"}, {"LG", "lg"}}),
            toggle("interface", "Tell others when I am", "cl_chatstatus", var("cl_chatstatus") != "0", "On", "Off"),
            pick("interface", "Console text", "cl_chatmode", var("cl_chatmode"), {{"Automatic chat", "2"}, {"Always chat", "1"}, {"Commands only", "0"}}),
            pick("interface", "Hold back too many messages", "cl_floodprot", var("cl_floodprot"), {{"Off", "0"}, {"On", "1"}}),
            toggle("interface", "Colors in messages I send", "cl_sayfilter_coloredtext", var("cl_sayfilter_coloredtext") == "0", "Kept", "Removed"),
            toggle("interface", "Map and players on the taskbar", "cl_window_caption", var("cl_window_caption") != "0", "On", "Off"),
            pick("interface", "Open the client at", "cl_onload", var("cl_onload"), {{"Home", "menu"}, {"Servers", "browser"}, {"Demos", "demos"}, {"Console", "console"}}),
            words("interface", "Server links of web pages (qw://)", "register_qwurl_protocol", {{"transparent", "register_qwurl_protocol", false, m.t("Open them here")}}),
            toggle("interface", "Keep my speed jump runs", "race_save", var("race_save") != "0", "On", "Off"),
            toggle("interface", "Line of the best run, while I run", "race_guide", var("race_guide") != "0", "On", "Off"),
            toggle("interface", "Speed at each jump, while I run", "race_speeds", var("race_speeds") != "0", "On", "Off"),
            toggle("interface", "Remember what I type in the console", "cl_savehistory", var("cl_savehistory") != "0", "On", "Off"),
            toggle("interface", "Alt+Enter changes full screen", "sys_disable_alt_enter", var("sys_disable_alt_enter") == "0", "On", "Off"),
            pick("interface", "My configs are kept in", "cfg_folder", var("cfg_folder"), {{"The game's folder", "game"}, {"My user folder", "home"}}),
            toggle("interface", "Ready, join and leave on the first page", "menu_ingame", var("menu_ingame") != "0", "Shown", "Hidden"),
            pick("interface", "Mouse arrow", "menu_pointer", var("menu_pointer"), {{"Of the system", "0"}, {"Ours", "1"}, {"Ours, large", "2"}}),
            pick("interface", "Pointer speed in the menu", "scr_cursor_sensitivity", var("scr_cursor_sensitivity"), {{"Slow", "0.5"}, {"Of the system", "1"}, {"Fast", "1.5"}, {"Very fast", "2"}}),
            pick("interface", "Colored symbols in what I type", "con_funchars_mode", var("con_funchars_mode"), {{"Ctrl and the key", "0"}, {"Ctrl+Y turns them on", "1"}}),
            toggle("interface", "Team messages with colors", "cl_sayfilter_sendboth", var("cl_sayfilter_sendboth") != "0", "Also without them", "Sent once"),
            toggle("interface", "Save my settings", "cfg_autosave", var("cfg_autosave") != "0", "At every change", "Only when I ask"),
            toggle("interface", "Daily copy of my settings", "cfg_backup", var("cfg_backup") != "0", "On", "Off"),
            pick("interface", "Quit asks again", "cl_confirmquit", var("cl_confirmquit"), {{"Never", "0"}, {"During a match", "2"}, {"Always", "1"}}),
            pick("interface", "New versions of QWNext", "cl_update", var("cl_update"), {{"Off", "0"}, {"Install by itself", "1"}, {"Ask me", "2"}}),
            step("cfgs", "Import from ezQuake or unezQuake", m.t("Choose the file"), "", "cfg_import"),
            [&] { Opt o = step("cfgs", "Undo the last load", m.t("Undo"), "", "cfg_reset undo"); o.cmd = "cfg_reset undo"; return o; }(),
            step("cfgs", "All settings at their defaults", m.t("Reset"), "", "cfg_reset"),
            step("cfgs", "Run a script (.cfg)", m.t("Type the name"), "", "edit exec"),
            step("interface", "Look for a new version now", m.t("Update"), "", "update"),
            toggle("interface", "Help with my hardware and fps", "share", m.share == 1, "Sent", "Not sent"),
            step("interface", "Delete what I have sent", m.t("Delete"), "", "share_forget"),
            step("interface", "Something is missing? Check the files", m.t("Repair"), "", "repair"),
            pick("interface", "Time beside messages", "con_timestamps", var("con_timestamps"), {{"Off", "0"}, {"12:30", "1"}, {"12:30:59", "2"}}),
            pick("video", "How far the map is drawn", "r_farclip", qw::realOf(var("r_farclip").c_str()) >= 65536 ? "65536" : qw::realOf(var("r_farclip").c_str()) >= 32768 ? "32768" : "16384", {{"Normal", "16384"}, {"Huge maps", "32768"}, {"Farthest", "65536"}}),
            pick("efeitos", "Very bright light", "r_bloom_tonemap", var("r_bloom_tonemap"), {{"Burns to white", "0"}, {"Keeps its color", "1"}}),
            pick("efeitos", "Light of shots and explosions", "gl_flashblend", var("gl_flashblend") == "0" ? "0" : "1", {{"On walls and floors", "0"}, {"A ball of light, cheaper", "1"}}),
            pick("video", "Light of the map", "gl_modulate", var("gl_modulate"), {{"Darker", "0.7"}, {"As the map is", "1"}, {"Brighter", "1.5"}, {"Much brighter", "2"}, {"Brightest", "3"}}),
            pick("mundo", "Fog", "r_fx_fog", var("r_fx_fog"), {{"Off", "0"}, {"Under water only", "2"}, {"Everywhere", "1"}}),
            pick("mundo", "Fog: how thick", "r_fx_fog_density", var("r_fx_fog_density"), {{"Light", "0.05"}, {"Medium", "0.125"}, {"Thick", "0.25"}, {"Very thick", "0.5"}}),
            pick("mundo", "Fog: color in the air", "r_fx_fog_color_air", "\"" + var("r_fx_fog_color_air") + "\"", {{"Dust", "\"153 128 103\""}, {"Mist", "\"150 160 170\""}, {"Night", "\"20 24 40\""}, {"Swamp", "\"70 90 50\""}, {"Hell", "\"110 30 10\""}}),
            toggle("video", "Map in screenshot names", "sshot_autoname", var("sshot_autoname") != "0", "On", "Off"),
            pick("video", "When you switch window", "vid_minimize_on_focus_loss", var("vid_minimize_on_focus_loss"), {{"Automatic", ""}, {"Minimize", "1"}, {"Stay open", "0"}}),
            toggle("video", "Download the map a demo needs", "demo_getmaps", var("demo_getmaps") != "0", "On", "Off"),
            pick("video", "Frames per second of a demo's video", "demo_capture_fps", var("demo_capture_fps"), {{"30", "30"}, {"60", "60"}, {"120", "120"}, {"240", "240"}, {"480", "480"}}),
            pick("video", "Screenshots saved as", "sshot_format", var("sshot_format"), {{"PNG", "png"}, {"JPG", "jpg"}, {"TGA", "tga"}}),
            pick("video", "Contrast", "v_contrast", var("v_contrast"), {{"Normal", "1"}, {"A little", "1.2"}, {"More", "1.5"}, {"Strong", "2"}}),
            pick("video", "Priority in Windows", "sys_highpriority", var("sys_highpriority"), {{"Normal", "0"}, {"High", "1"}, {"Below normal", "-1"}}),
            toggle("video", "Slow down when unfocused", "sys_inactivesleep", var("sys_inactivesleep") != "0", "On", "Off"),
            toggle("som", "Sound when unfocused", "sys_inactivesound", settings.inactiveSound, "On", "Muted"),
            pick("interface", "QTV delay", "qtv_buffertime", var("qtv_buffertime"), {{"Half a second", "0.5"}, {"1 second", "1"}, {"3 seconds", "3"}, {"6 seconds", "6"}}),
            pick("interface", "When a demo ends", "demo_autoplay", var("demo_autoplay"), {{"Stay at the score", "0"}, {"Next in the folder", "1"}, {"Play it again", "2"}}),
            pick("interface", "Record my matches", "match_auto_record", var("match_auto_record"), {{"Off", "0"}, {"Kept if I save", "1"}, {"Always", "2"}}),
            toggle("interface", "Picture of the final score", "match_auto_sshot", var("match_auto_sshot") != "0", "On", "Off"),
            toggle("interface", "Save the console of each match", "match_auto_logconsole", var("match_auto_logconsole") != "0", "On", "Off"),
            toggle("interface", "Also when spectating", "match_auto_spectating", var("match_auto_spectating") != "0", "On", "Off"),
            toggle("interface", "Downloaded demos in small files", "demo_mvdz", var("demo_mvdz") != "0", "A fifth of the size", "As they come"),
            step("interface", "Folder for the demos", var("demo_dir").empty() ? "qwnext/demos" : var("demo_dir"), "", "edit demo_dir " + var("demo_dir")),
            step("interface", "Folder for the screenshots", var("sshot_dir").empty() ? "qwnext/screenshots" : var("sshot_dir"), "", "edit sshot_dir " + var("sshot_dir")),
            step("interface", "Folder for the saved consoles", var("log_dir").empty() ? "qwnext/logs" : var("log_dir"), "", "edit log_dir " + var("log_dir")),
            step("interface", "On-screen messages (seconds)", std::to_string(settings.notifyTime), "con_notifytime " + std::to_string(std::max(1, settings.notifyTime - 1)),
                 "con_notifytime " + std::to_string(std::min(20, settings.notifyTime + 1))),
            step("interface", "On-screen messages (lines)", std::to_string(settings.notifyLines), "_con_notifylines " + std::to_string(std::max(0, settings.notifyLines - 1)),
                 "_con_notifylines " + std::to_string(std::min(16, settings.notifyLines + 1))),
            step("interface", "Console height", std::to_string(settings.conSize) + "%", "scr_consize " + num(std::max(10, settings.conSize - 5) / 100.f, "%.2f"),
                 "scr_consize " + num(std::min(100, settings.conSize + 5) / 100.f, "%.2f")),
            bar("interface", "Console opacity", "scr_conalpha", settings.conAlpha / 100.f, 1),
            pick("interface", "Names in death messages", "scr_coloredfrags", var("scr_coloredfrags"), {{"Plain", "0"}, {"Shirt color", "1"}, {"Friend and enemy", "2"}}),
            toggle("interface", "Messages: no weapon", "ignore_no_weapon", var("ignore_no_weapon") != "0", "Hidden", "Shown"),
            toggle("interface", "Messages: not enough ammo", "ignore_not_enough_ammo", var("ignore_not_enough_ammo") != "0", "Hidden", "Shown"),
            toggle("hud", "Tell when the server stops answering", "scr_netwarning", var("scr_netwarning") != "0", "On", "Off"),
            pick("hud", "Net graph", "r_netgraph", var("r_netgraph"), {{"Off", "0"}, {"Graph", "1"}, {"Graph and numbers", "2"}}),
            pick("hud", "Net graph corner", "r_netgraph_corner", var("r_netgraph_corner"), {{"Bottom right", "0"}, {"Bottom left", "1"}, {"Top right", "2"}, {"Top left", "3"}}),
            pick("hud", "Net graph size", "r_netgraph_scale", var("r_netgraph_scale"), {{"75%", "0.75"}, {"100%", "1"}, {"125%", "1.25"}, {"150%", "1.5"}}),
            toggle("hud", "Ping", "show_ping", settings.showPing, "Visible", "Hidden"),
            toggle("hud", "FPS counter", "show_fps", settings.showFps, "Visible", "Hidden"),
            words("mira", "Crosshair", "crosshair", [&] {
                std::vector<Swatch> s;
                for (int n = 0; n < 4; n++) s.push_back({"transparent", "crosshairvec 0; crosshair " + std::to_string(n) + (n ? "; crosshairimage \"\"" : ""), !built && settings.crosshair == n && (!n || crossImage.empty()), m.t(kCrossName[n])});
                return s;
            }()),
            words("mira", "Crosshair picture", "crosshairimage", [&] {
                std::vector<Swatch> s;
                const bool many = m.crossFiles.size() > kMostPictures;
                for (const auto& [name, file] : m.crossFiles)
                    s.push_back({"transparent", "crosshairvec 0; crosshairimage \"" + name + "\"" + (settings.crosshair ? "" : "; crosshair 1"), !built && settings.crosshair && crossImage == name, many ? name : "", false, many ? "" : file, many ? "" : "mark"});
                return s;
            }()),
            words("mira", "Crosshair size", "crosshairsize", [&] {
                std::vector<Swatch> s;
                for (const int n : {50, 75, 100, 150, 200, 300}) s.push_back({"transparent", "crosshairsize " + num(static_cast<float>(n) / 100, "%.2f"), std::lround(settings.crossSize * 100) == n, std::to_string(n) + "%"});
                return s;
            }()),
            bar("mira", "Crosshair opacity", "crosshairalpha", real("crosshairalpha"), 1),
            words("mira", "Built crosshair", "crosshairvec", [&] {  // the shapes to start from; the rows below change any of them
                static const std::pair<const char*, std::vector<const char*>> kShapes[] = {  // lines, gap, thickness, dot, ring, inner ring, rotate, segments, segment gap, segment rotate
                    {"", {"0.4", "0.2", "0.125", "0", "0", "0", "0", "0", "0.4", "0"}}, {"", {"0.4", "0.3", "0.125", "0.2", "0", "0", "0", "0", "0.4", "0"}},
                    {"", {"0", "0.2", "0.125", "0.4", "0", "0", "0", "0", "0.4", "0"}}, {"", {"0", "0", "0.125", "0.2", "0.75", "0", "0", "0", "0.4", "0"}},
                    {"", {"0.25", "0.5", "0.125", "0", "0.75", "0", "0", "0", "0.4", "0"}}, {"", {"0.4", "0.3", "0.125", "0.2", "0", "0", "45", "0", "0.4", "0"}},
                    {"", {"0", "0", "0.15", "0.2", "0.75", "0", "0", "4", "0.4", "45"}}, {"", {"0", "0", "0.15", "0.2", "0.75", "0", "0", "3", "0.5", "30"}}};
                static constexpr const char* kNumbers[] = {"gap", "thickness", "dot", "ring", "innerring", "rotate", "segments", "segmentgap", "segmentrotate"};
                std::vector<Swatch> s;
                bool known = false;
                for (const auto& shape : kShapes) {
                    std::map<std::string, std::string> v{{"outline", "0"}};
                    for (const char* side : {"up", "down", "left", "right"}) v[side] = shape.second[0];
                    for (size_t i = 0; i < std::size(kNumbers); i++) v[kNumbers[i]] = shape.second[i + 1];
                    const std::string file = "wad:" + vectorCrossName([&](const std::string& n) { return v[n.substr(13)]; }, 96, false);
                    std::string cmd = "crosshairvec 1";
                    bool on = built;
                    for (const auto& [n, value] : v) if (n != "outline") cmd += "; crosshairvec_" + n + " " + value, on = on && qw::numberOf(var("crosshairvec_" + n).c_str()) == qw::numberOf(value.c_str());
                    known = known || on;
                    s.push_back({"transparent", std::move(cmd), on, "", false, file, "mark"});
                }
                if (built && !known) s.push_back({"transparent", "crosshairvec 1", true, m.t("Mine"), false, "wad:" + vectorCrossName(var, 96, false), "mark"});
                return s;
            }()),
            colors("mira", "Crosshair color", "crosshaircolor", [&] {
                std::vector<Swatch> s;
                for (int n = 0; n < 6; n++) s.push_back({kCrossColor[n], "crosshaircolor " + std::to_string(n), settings.crossColor == n});
                if (settings.crossColor > 5) s.push_back({rgbCss(settings.crossColor), "crosshaircolor " + Settings::crossColorText(settings.crossColor), true});
                return s;
            }()),
            pick("interface", "Language", "language", m.lang, {{"English", "en"}, {"Português (Brasil)", "pt-BR"}}),
            words("letras", "Text font", "ui_font", [&] {
                std::vector<Swatch> s;
                for (const std::string& f : m.fonts) s.push_back({"transparent", "ui_font " + f, m.font == f, "", false, "", "font", f});
                return s;
            }()),
            words("letras", "Quake letters (charset)", "gl_consolefont", {
                {"transparent", "gl_consolefont off", settings.charset == "off", m.t("Off")},
                {"transparent", "gl_consolefont original", settings.charset == "original", m.t("Classic")}}),
            words("letras", "Choose a charset", "gl_consolefont", [&] {
                std::vector<Swatch> s;
                const bool many = m.charsets.size() > kMostPictures;
                for (const std::string& c : m.charsets)
                    if (c != "off" && c != "original") s.push_back({"transparent", "gl_consolefont " + c, settings.charset == c, many ? c : "", false, "game:textures/charsets/" + c + ".png", "letters"});
                return s;
            }()),
            pick("interface", "Menu theme", "menu_theme", m.theme, {{"Classic", "classico"}, {"Cinematic", "cinematica"}, {"Esports", "esports"}, {"Industrial", "industrial"}, {"League", "qwleague"}}),
            [&] {
                std::vector<Swatch> s;
                for (const int c : {kMenuBlue, 0x00b4d8, 0x14b88a, 0x3fae3f, 0xe0a800, 0xf07a14, 0xd83a3a, 0xe0409a, 0x8a4df0, 0x8a94a3}) s.push_back({rgbCss(c), "menu_color \"" + Settings::rgbText(c) + "\"", c == m.color});
                if (std::none_of(s.begin(), s.end(), [](const Swatch& w) { return w.on; })) s.push_back({rgbCss(m.color), "menu_color \"" + Settings::rgbText(m.color) + "\"", true});
                return colors("interface", "Menu color", "menu_color", std::move(s));
            }(),
            mix("Menu color: red", 16), mix("Menu color: green", 8), mix("Menu color: blue", 0),
        };
        if (!m.museum) std::erase_if(o, [](const Opt& x) { return x.inc == "map museum"; });  // a package without art has no such map
        {   // the player's sets of map textures, under the art of the map: one choice for every map and one for the map being played
            std::vector<Opt> rows;
            const std::string here = hud ? lowerName(std::filesystem::path(hud->map).stem().string()) : std::string(), all = var("r_texturepack_all");
            for (const std::string& map : {std::string("all"), here}) {
                const bool any = map == "all";
                std::vector<std::string> names;
                for (const TexturePack& p : m.packs)
                    if ((any || p.map == map || p.map == "all") && std::find(names.begin(), names.end(), p.name) == names.end()) names.push_back(p.name);
                if (map.empty() || names.empty()) continue;
                const std::string now = var("r_texturepack_" + map);
                std::vector<Swatch> s = {{"transparent", "texturepack off " + map, now == "off" || (now.empty() && (any || all.empty() || all == "off")), m.t("None")}};
                if (!any && !all.empty() && all != "off") s.push_back({"transparent", "texturepack default " + map, now.empty(), m.t("As every map")});
                for (const std::string& name : names) s.push_back({"transparent", "texturepack \"" + name + "\" " + map, now == name, name == "qwnext_complete" ? "QWNext" : name});
                rows.push_back(words("mundo", any ? "Extra textures, on every map" : "Extra textures", "texturepack", std::move(s)));
                if (!any) rows.back().label += ": " + map;
            }
            rows.push_back(step("mundo", "Folders of map textures", m.t("Look again"), "", "texturepack refresh"));
            const auto at = std::find_if(o.begin(), o.end(), [](const Opt& x) { return x.cmd == "r_newart_world"; });
            o.insert(at == o.end() ? at : at + 1, rows.begin(), rows.end());
        }
        if (built) {  // its numbers, only while it is the one in use
            const auto part = [&](const char* label, const std::vector<std::string>& names, float by, float most, bool whole = false) {
                const float v = qw::realOf(var("crosshairvec_" + names[0]).c_str());
                const auto to = [&](float next) {
                    std::string cmd;
                    for (const std::string& n : names) cmd += (cmd.empty() ? "" : "; ") + ("crosshairvec_" + n) + " " + num(std::clamp(next, 0.0f, most), "%.3g");
                    return cmd;
                };
                o.push_back(step("mira", label, whole ? num(v, "%.0f") : num(v * 100, "%.0f%%"), to(v - by), to(v + by)));
            };
            part("Lines", {"up", "down", "left", "right"}, 0.05f, 1);
            part("Gap in the middle", {"gap"}, 0.05f, 0.95f);
            part("Thickness", {"thickness"}, 0.025f, 1);
            part("Dot", {"dot"}, 0.05f, 1);
            part("Ring", {"ring"}, 0.05f, 1);
            part("Inner ring", {"innerring"}, 0.05f, 1);
            part("Ring cut into", {"segments"}, 1, 64, true);
            part("Rotation", {"rotate"}, 15, 360, true);
            part("Rotation of the ring", {"segmentrotate"}, 15, 360, true);
            part("Outline of the crosshair", {"outline"}, 0.0125f, 0.5f);
        }
        for (Opt& row : o)
            if (row.cmd == "r_playermodel") {
                const int have = fragsFor(m.frags, "player"), level = playerLevel(have);
                row.hint = m.t("Your level") + ": " + std::to_string(level) + "   (" + std::to_string(have) + " / " + std::to_string(levelFrags(level + 1)) + " frags)";
            }
        // Arsenal: the look of all the weapons, then a row for each with every skin it has in sight. One not earned yet can be
        // chosen; the hint says what is missing, and the common look shows until then.
        {
            std::vector<Swatch> s;
            const char* const kLooks[] = {"Classic", "QWNext", "", "nQuake", "camQuake", "Remaster"};
            for (int i : {0, 5, 3, 4, 1}) if ((i != 4 || m.camquake || settings.newWeapons == 4) && (i != 5 || m.faithful || settings.newWeapons == 5)) s.push_back({"transparent", "r_newart_weapons " + std::to_string(i), settings.newWeapons == i, m.t(kLooks[i])});
            o.push_back(words("arsenal", "All weapons", "", std::move(s)));
            o.back().hint = m.t("The look of every weapon. Below, one can have another.");
        }
        if (m.museum) {
            std::erase_if(o, [](const Opt& row) { return (row.cmd == "crosshairimage" || row.cmd == "gl_consolefont") && row.swatches.empty(); });
            if (settings.hudStyle != "ezquake") std::erase_if(o, [](const Opt& row) { return row.cmd == "hud_pictures"; });  // the other HUDs have no use for it  // no pictures in this folder
            o.push_back(words("arsenal", "Choose by walking", "", {{"transparent", "map museum", false, m.t("Open the museum")}, {"transparent", "model_art off", false, m.t("Forget choices")}}));
            o.back().hint = m.t("A hall with every look side by side: weapons, nails, rockets, lightning, armour, boxes. Aim at one and press attack to use it. It is saved.");
        }
        for (const WeaponSet& w : weapons()) {
            std::vector<WeaponSkin> all = {{w.id, "qwnext", m.t("Same as all"), "", 0}, {w.id, "quake", m.t("Classic"), "", 0}, {w.id, "nquake", "nQuake", "", 0}, {w.id, "remastered", m.t("QWNext"), "", 0}};
            if (m.camquake) all.insert(all.begin() + 3, {w.id, "camquake", "camQuake", "", 0});
            if (m.faithful) all.insert(all.begin() + 2, {w.id, "faithful", m.t("Remaster"), "", 0});
            for (const WeaponSkin& s : m.skins)
                if (s.weapon == w.id) all.push_back(s);
            const auto worn = settings.weaponSkins.find(w.id);
            const size_t n = all.size();
            size_t at = 0;
            for (size_t i = 0; i < n; i++)
                if (worn != settings.weaponSkins.end() && all[i].id == worn->second) at = i;
            const int have = m.frags.contains(w.id) ? m.frags.at(w.id) : 0;
            std::vector<Swatch> s;
            for (size_t i = 0; i < n; i++) s.push_back({"transparent", std::string("weapon_skin ") + w.id + " " + all[i].id, i == at, m.t(all[i].name) + (have < all[i].frags ? "  " + std::to_string(have) + "/" + std::to_string(all[i].frags) : ""), have < all[i].frags});
            Opt row = words("arsenal", w.name, "", std::move(s));
            if (have < all[at].frags) row.hint = m.t("Locked") + ": " + std::to_string(have) + " / " + std::to_string(all[at].frags) + " frags";
            else if (!all[at].author.empty()) row.hint = m.t("Author") + ": " + all[at].author;
            o.push_back(std::move(row));
        }
        // Action rows: the keys that run each command now (own binds, else play defaults); clicking waits for a key.
        static const std::pair<const char*, const char*> kActions[] = {
            {"Attack", "+attack"}, {"Jump", "+jump"}, {"Move forward", "+forward"}, {"Move back", "+back"},
            {"Strafe left", "+moveleft"}, {"Strafe right", "+moveright"}, {"Axe", "impulse 1"}, {"Shotgun", "impulse 2"},
            {"Super shotgun", "impulse 3"}, {"Nailgun", "impulse 4"}, {"Super nailgun", "impulse 5"}, {"Grenade launcher", "impulse 6"},
            {"Rocket launcher", "impulse 7"}, {"Lightning gun", "impulse 8"}, {"Next weapon", "impulse 10"}, {"Previous weapon", "impulse 12"},
            {"Zoom (hold)", "+zoom"}, {"Walk (hold)", "+speed"}, {"Turning keys and mouse go sideways (hold)", "+strafe"}, {"Scoreboard (hold)", "+showscores"}, {"Chat", "messagemode"}, {"Team chat", "messagemode2"},
            {"Turn left", "+left"}, {"Turn right", "+right"}, {"Look up", "+lookup"}, {"Look down", "+lookdown"}, {"Look straight ahead", "centerview"}, {"Jump / swim up", "+moveup"}, {"Swim down", "+movedown"},
            {"Console", "toggleconsole"}, {"Screenshot", "screenshot"}, {"Reconnect", "reconnect"}, {"Pause", "pause"}, {"Leave the server or the demo", "disconnect"}, {"Quit the game", "quit"}, {"Sound on and off", "mutesound"}, {"Respawn (kill)", "kill"}, {"Ready", "ready"}, {"Break", "break"},
            {"Team: report status", "tp_msgreport"}, {"Team: item taken", "tp_msgtook"}, {"Team: lost the place", "tp_msglost"}, {"Team: point at", "tp_msgpoint"},
            {"Team: safe", "tp_msgsafe"}, {"Team: help", "tp_msghelp"}, {"Team: coming", "tp_msgcoming"}, {"Team: I need", "tp_msgneed"}, {"Team: enemy powerup", "tp_msgenemypwr"},
            {"Team: yes", "tp_msgyesok"}, {"Team: get quad", "tp_msggetquad"}, {"Team: get pentagram", "tp_msggetpent"}, {"Team: quad is dead", "tp_msgquaddead"},
            {"Team: you take it", "tp_msgutake"}, {"Team: waiting", "tp_msgwaiting"}, {"Team: enemy slipped by", "tp_msgslipped"}, {"Team: replace me", "tp_msgreplace"}, {"Team: trick here", "tp_msgtrick"}};
        // What a key ends up doing: its line, or a script of the player that leads to cmd. For a weapon the first of "weapon 7 3".
        std::function<bool(const std::string&, const std::string&, int)> leads = [&](const std::string& line, const std::string& cmd, int deep) {
            if (line == cmd) return true;
            std::istringstream all(line);
            for (std::string part; std::getline(all, part, ';');) {
                std::istringstream words(part);
                std::string verb, first;
                words >> verb >> first;
                if (verb + (first.empty() ? "" : " ") + first == cmd) return true;
                if (cmd.rfind("impulse ", 0) == 0 && (verb == "weapon" || verb == "+fire" || verb == "+fire_ar") && first == cmd.substr(8)) return true;
                if (const auto a = settings.aliases.find(lowerName(verb)); deep && a != settings.aliases.end() && leads(a->second, cmd, deep - 1)) return true;
            }
            return false;
        };
        const std::string waitText = m.t("Press a key (Esc cancels, Backspace clears)");
        auto keysFor = [&](const std::string& cmd) {
            std::string keys;
            auto add = [&](const std::string& k) { keys += (keys.empty() ? "" : ", ") + k; };
            for (const auto& [k, line] : settings.binds)
                if (leads(line, cmd, 3)) add(k);
            if (keys.empty())  // defaults count only while no own bind runs the command (the client's bindFor rule)
                for (const auto& [k, line] : Settings::defaultBinds())
                    if (line == cmd && !settings.binds.count(k)) add(k);
            return keys.empty() ? std::string("—") : keys;
        };
        for (const auto& [label, cmd] : kActions) {
            std::string id = std::string("bind-") + cmd;
            for (char& c : id)
                if (c == ' ' || c == '+') c = c == ' ' ? '-' : 'x';
            const bool waiting = m.capture == cmd;
            o.push_back({"controles", m.t(label), waiting ? waitText : keysFor(cmd), "",
                         std::string("capture ") + cmd, id, waiting});
        }
        o.push_back(toggle("assistir", "Keys of their own while broadcasting", "viewer_keys", var("viewer_keys") != "0", "On", "Off"));
        for (const Settings::CastAction& a : Settings::castActions()) {
            const std::string keys = settings.castKeys(a.cmd);
            const bool waiting = m.capture == std::string("broadcast ") + a.cmd;
            o.push_back({"assistir", m.t(a.label), waiting ? waitText : keys.empty() ? std::string("—") : keys, "", std::string("capture_broadcast ") + a.cmd, "", waiting});
        }
        if (!m.cfgQuery.empty())  // any command at all: what was typed in the search
            o.push_back({"controles", m.t("Bind a key to this command"), m.capture == m.cfgQuery ? waitText : keysFor(m.cfgQuery), "", "capture " + m.cfgQuery, "bind-typed", m.capture == m.cfgQuery});
        for (const auto& [key, line] : settings.binds) {
            bool listed = line.empty();
            for (const auto& a : kActions) listed |= line == a.second;
            if (!listed) o.push_back({"controles", m.t("Key") + " " + key, line, "unbind " + key, "", "", false});
        }
        // Where every row goes: the sections in the order of the menu, their blocks and the commands in each. A row is found by
        // its command, whatever section it was made for; "*" takes those of the section that are named nowhere.
        struct Block { const char *tab, *title; std::vector<std::string> cmds; };
        static const std::vector<Block> kBlocks = {
            {"cfgs", "From another Quake, or from the start", {"cfg_import", "cfg_reset undo", "cfg_reset", "exec", "*"}},
            {"jogador", "", {"name", "team", "color", "skin", "cl_fakename", "cl_fakename_suffix", "*"}},
            {"controles", "Mouse", {"sensitivity", "invertmouse", "freelook", "m_yaw", "m_pitch", "m_accel", "mouse_test", "m_hz"}},
            {"controles", "Moving", {"cl_run", "+forward", "+back", "+moveleft", "+moveright", "+jump", "+speed", "+moveup", "+movedown"}},
            {"controles", "Weapons", {"+attack", "impulse 1", "impulse 2", "impulse 3", "impulse 4", "impulse 5", "impulse 6", "impulse 7", "impulse 8", "impulse 10", "impulse 12", "+zoom", "cl_weaponpreselect", "cl_weaponhide", "cl_weaponhide_axe", "w_switch"}},
            {"controles", "Talking, and the match", {"messagemode", "messagemode2", "+showscores", "ready", "break", "pause", "kill", "reconnect", "disconnect", "quit", "screenshot", "toggleconsole", "mutesound"}},
            {"controles", "Messages to the team", {"tp_msgreport", "tp_msgtook", "tp_msglost", "tp_msgpoint", "tp_msgsafe", "tp_msghelp", "tp_msgcoming", "tp_msgneed", "tp_msgenemypwr", "tp_msgyesok", "tp_msggetquad", "tp_msggetpent", "tp_msgquaddead", "tp_msgutake", "tp_msgwaiting", "tp_msgslipped", "tp_msgreplace", "tp_msgtrick"}},
            {"controles", "Other keys", {"*", "+left", "+right", "+lookup", "+lookdown", "centerview", "+strafe"}},
            {"controles", "Fine points", {"cl_smartjump", "cl_smartspawn", "cl_socd", "cl_safestrafe", "allow_scripts", "sys_disablewinkeys", "sys_disable_alt_enter"}},
            {"mira", "", {"*"}},
            {"time", "Model colors", {"teamcolor", "enemycolor", "r_teamskincolor", "r_enemyskincolor", "r_skincolormode", "r_fullbrightskins"}},
            {"time", "Skins", {"noskins", "teamforceskins", "enemyforceskins", "*"}},
            {"time", "Messages to the team", {"tp_tooksilent", "tp_pointsilent", "tp_loc_color"}},
            {"video", "Graphics", {"gfx_preset", "video_test", "r_newart"}},
            {"video", "Screen", {"fullscreen", "vid_width", "vid_displayfrequency", "vsync", "vid_displaynumber", "vid_win_borderless"}},
            {"video", "Picture", {"fov", "fov_natural_scale", "gamma", "v_contrast", "gl_modulate", "r_farclip"}},
            {"video", "FPS", {"cl_maxfps", "fps_match", "renderscale", "r_fsr", "r_lowlatency", "vid_vulkan_device", "sys_highpriority", "sys_inactivesleep"}},
            {"video", "Sharpness", {"r_msaa", "vid_framebuffer_fxaa", "r_anisotropy", "gl_texturemode", "gl_max_size", "r_texturecache", "*"}},
            {"video", "Window", {"vid_win_save_pos", "vid_win_save_size", "vid_minimize_on_focus_loss", "vid_flashonactivity", "cl_window_caption"}},
            {"mundo", "Textures", {"art_download", "gl_miptexlevel", "gl_lumatextures", "gl_loadlitfiles", "texturepack", "*"}},
            {"mundo", "To see better", {"r_fullbright", "gl_outline", "gl_outline_use_player_color", "r_drawflat", "r_drawflat_mode", "r_floorcolor", "r_wallcolor"}},
            {"mundo", "Water, sky and fog", {"r_refraction", "r_wateralpha", "v_contentblend", "r_fastturb", "gl_caustics", "r_watercolor", "r_slimecolor", "r_lavacolor", "r_telecolor", "r_underwatercolor", "r_sky3d", "r_skyname", "r_fastsky", "r_skycolor", "gl_weather_rain", "r_fx_fog", "r_fx_fog_density", "r_fx_fog_color_air"}},
            {"mundo", "Items and players", {"gl_simpleitems", "gl_simpleitems_ours", "gl_simpleitems_orientation", "cl_model_bobbing", "r_playermodel", "gl_smoothmodels", "gl_playermip", "map"}},
            {"arsenal", "Look of the weapons", {"*"}},
            {"arsenal", "Weapon in hand", {"r_drawviewmodel", "r_viewmodelsize", "r_viewmodeloffset", "v_gunkick", "r_viewpreselgun", "r_viewmodellastfired"}},
            {"arsenal", "Lightning gun", {"cl_fakeshaft", "r_shaftlook", "r_shaftglow", "r_shaftalpha", "gl_custom_lg_color"}},
            {"arsenal", "Shots in flight", {"cl_r2g", "cl_hiderockets", "cl_hidenails", "gl_custom_rocket_color", "gl_custom_grenade_color", "gl_custom_spike_color"}},
            {"efeitos", "Look", {"r_particles", "fx_*", "fx_explosions", "fx_trails", "fx_impacts", "fx_blood", "fx_teleports", "fx_lightning"}},
            {"efeitos", "How strong", {"fx_alpha", "fx_explosions_alpha", "fx_amount", "fx_size", "fx_time", "fx_marks", "fx_explosion_color", "fx_trail_color", "fx_blood_color"}},
            {"efeitos", "Light and shadow", {"r_bloom_scale", "r_bloom_tonemap", "gl_flashblend", "r_dynamic_scale", "r_colorlights", "r_rocketlight", "r_explosionlight", "cl_muzzleflash_scale", "gl_coronas", "r_drawflame", "r_shadows", "r_shadows_scale"}},
            {"efeitos", "Quad and pentagram", {"gl_powerupshells", "gl_powerupshells_weapon", "r_powerupglow_scale"}},
            {"efeitos", "The view shakes and flashes", {"v_damagecshift", "cl_bonusflash", "gl_cshiftpercent", "v_kicktime", "v_kickpitch", "v_kickroll", "cl_bob", "cl_rollangle", "cl_rollspeed", "v_viewheight"}},
            {"efeitos", "Quake's own effects", {"r_explosiontype", "r_rockettrail", "r_grenadetrail", "r_blood", "*"}},
            {"efeitos", "Things to hide", {"cl_gibfilter", "cl_deadbodyfilter", "cl_backpackfilter"}},
            {"hud", "The HUD", {"hud", "hud_preset", "cl_hudswap", "hud_pictures", "hud_editor", "scr_viewsize"}},
            {"hud", "Also on the screen", {"hud_match", "hud_team", "show_fps", "show_ping", "show_speed", "scr_clock", "scr_damage_floating", "scr_damage_scale", "*"}},
            {"hud", "Names over the players", {"scr_autoid", "scr_autoid_ingame", "cl_autoshownick"}},
            {"hud", "Connection on the screen", {"scr_netwarning", "r_netgraph", "r_netgraph_corner", "r_netgraph_scale"}},
            {"placar", "Frag list", {"r_tracker_frags", "r_tracker_messages", "r_tracker_time", "r_tracker_scale", "r_tracker_align_right", "r_tracker_reverse", "r_tracker_weapon_first", "r_tracker_images", "r_tracker_images_scale", "r_tracker_streaks", "r_tracker_flags", "r_tracker_pickups", "r_tracker_color_myfrag", "r_tracker_color_fragonme", "r_tracker_color_quadfrag", "scr_coloredfrags"}},
            {"placar", "Scoreboard", {"scr_scoreboard_scale", "scr_scoreboard_showfrags", "scr_scoreboard_fillcolored", "scr_scoreboard_forcecolors", "scr_scoreboard_fadescreen", "scr_scoreboard_showclock", "scr_scoreboard_login_names", "scr_scoreboard_login_color", "scr_scoreboard_showtracking", "scr_scoreboard_showqtvusers", "scr_scoreboard_afk"}},
            {"chat", "Whose messages you see", {"msg_filter", "ignore_opponents", "ignore_spec", "ignore_qtv", "ignore_qizmo_spec", "ignore_flood", "ignore_flood_duration"}},
            {"chat", "On the screen", {"con_notifytime", "_con_notifylines", "con_timestamps", "scr_coloredtext", "ignore_no_weapon", "ignore_not_enough_ammo"}},
            {"chat", "What you send", {"cl_chatmode", "cl_chatstatus", "cl_floodprot", "cl_sayfilter_coloredtext", "cl_sayfilter_sendboth", "con_funchars_mode"}},
            {"assistir", "Camera", {"viewer_follow", "cl_chasecam", "cl_track_killer", "mvd_autotrack_lockteam", "gl_spec_xray"}},
            {"assistir", "Split screen", {"cl_multiview", "cl_mvinset", "cl_mvinset_corner", "cl_mvinset_size", "cl_mvdisplayhud", "cl_mvinsethud", "cl_mvinsetcrosshair"}},
            {"assistir", "Broadcast", {"hud_broadcast", "hud_teamholdbar_show", "hud_teamholdinfo_show", "mvd_status", "viewer_map", "viewer_heat", "viewer_panel", "qtv_buffertime"}},
            {"assistir", "Broadcast keys", {"viewer_keys", "capture_broadcast"}},
            {"assistir", "Demos", {"demo_autoplay", "demo_getmaps", "demo_capture_fps"}},
            {"assistir", "Recording your matches", {"match_auto_record", "match_auto_sshot", "match_auto_logconsole", "match_auto_spectating", "demo_mvdz", "demo_dir", "log_dir", "log_readable"}},
            {"som", "Volume", {"volume", "menu_sounds", "s_mm1_volume", "s_mm2_volume", "s_spec_volume", "s_otherchat_volume"}},
            {"som", "What you hear", {"scr_damage_hitbeep", "s_chat_custom", "cl_staticsounds", "s_ambientlevel", "s_silent_racing", "sys_inactivesound", "s_desiredsamples", "s_khz", "*"}},
            {"predicao", "Shown at once, without waiting for the server", {"cl_nopred", "cl_nopred_weapon", "cl_predict_projectiles", "cl_predict_beam", "cl_predict_explosions", "cl_predict_weaponsound", "cl_predict_sound", "cl_predict_knockback", "cl_predict_teleport", "cl_predict_hook"}},
            {"predicao", "Other players", {"cl_nolerp", "cl_predict_players", "cl_predict_half", "cl_predict_scale", "cl_predict_lerp", "_cl_predict_lerp_time"}},
            {"predicao", "Way to the server", {"cl_portpingprobe_enable", "cl_bestroute", "cl_c2sdupe", "cl_steadysend", "rate", "cl_delay_packet_target", "cl_net_clientport"}},
            {"predicao", "Fine points", {"cl_predict_smoothview", "cl_predict_buffer", "cl_predict_legacy", "cl_csqc", "cl_pext_ezcsqc", "*"}},
            {"interface", "Menu", {"language", "menu_theme", "menu_color", "menu_pointer", "menu_league", "league_alert", "menu_logo", "menu_sparks", "menu_player", "menu_player_ours", "menu_player_weapon", "cl_onload", "cl_confirmquit"}},
            {"interface", "Letters", {"menu_textsize", "scr_textsize", "con_textsize", "ui_font", "gl_consolefont"}},
            {"interface", "Console", {"scr_consize", "scr_conalpha", "scr_conspeed", "scr_conback", "con_completion_format", "cl_savehistory"}},
            {"interface", "Speed Jump", {"race_guide", "race_speeds", "race_save"}},
            {"interface", "Settings and new versions", {"cfg_autosave", "cfg_backup", "cfg_folder", "cl_update", "update", "repair", "share", "share_forget"}},
            {"interface", "Files and links", {"sshot_format", "sshot_autoname", "sshot_dir", "register_qwurl_protocol", "*"}}};
        static const auto kPlaces = [] {  // command, or "*" and the section, to its block and its turn there
            std::unordered_map<std::string, std::pair<size_t, size_t>> at;
            for (size_t i = 0; i < kBlocks.size(); i++)
                for (size_t k = 0; k < kBlocks[i].cmds.size(); k++) at[kBlocks[i].cmds[k] == "*" ? std::string("*") + kBlocks[i].tab : kBlocks[i].cmds[k]] = {i, k};
            return at;
        }();
        // The rows of the section on screen, or in a search those of every section that match it.
        static const std::unordered_map<std::string, const char*> kSections = {{"cfgs", "My configs"}, {"jogador", "Player"}, {"controles", "Controls"}, {"mira", "Crosshair"}, {"time", "Player models"}, {"video", "Video"},
            {"mundo", "Map and models"}, {"arsenal", "Weapons"}, {"efeitos", "Effects"}, {"hud", "HUD"}, {"placar", "Frags and scores"}, {"chat", "Messages"}, {"assistir", "Watch and demos"}, {"som", "Sound"},
            {"predicao", "Connection"}, {"interface", "Interface"}};
        std::vector<std::pair<std::pair<size_t, size_t>, Opt>> shown;
        if (m.share < 0) std::erase_if(o, [](const Opt& row) { return row.cmd == "share" || row.inc.rfind("share", 0) == 0; });
        for (Opt& row : o) {
            if (row.cmd.empty()) {  // from the line it runs: "r_bloom 1", "edit team x", "capture +jump"
                std::istringstream line(row.inc.empty() ? row.dec : row.inc);
                line >> row.cmd;
                if (row.cmd == "capture") std::getline(line >> std::ws, row.cmd);
                else if (row.cmd == "edit") line >> row.cmd;
                else if (row.cmd == "unbind") row.cmd = row.dec;
            }
            auto place = kPlaces.find(row.cmd);
            if (row.cmd == "capture_broadcast") row.cmd = row.inc.substr(18);
            if (place == kPlaces.end()) place = kPlaces.find("*" + row.tab);
            if (place == kPlaces.end()) { std::fprintf(stderr, "qwnext: menu: no block for %s\n", row.cmd.c_str()); continue; }
            const Block& block = kBlocks[place->second.first];
            if (m.cfgQuery.empty() && m.stab != block.tab) continue;
            if (const char* h = optionHint(row.cmd); h && row.hint.empty()) row.hint = m.t(h);
            if (row.cmd.starts_with("fx_") && row.cmd != "fx_marks")  // chosen in a preset with Quake's dots: our effects come on with it
                for (Swatch& w : row.swatches) w.on = w.on && settings.particles == 2, w.cmd += "; r_particles 2";
            if (!m.cfgQuery.empty()) {
                std::string all = row.label + ' ' + row.cmd + ' ' + row.hint + ' ' + m.t(kSections.at(block.tab)) + ' ' + m.t(block.title);
                if (row.cmd == "gfx_preset") for (const Swatch& w : row.swatches) all += ' ' + w.text;
                if (!wordsMatch(all, m.cfgQuery)) continue;
            }
            row.sel = !m.optSel.empty() && row.cmd + row.label == m.optSel;
            shown.push_back({place->second, std::move(row)});
        }
        std::stable_sort(shown.begin(), shown.end(), [](const auto& x, const auto& y) { return x.first < y.first; });
        o.clear();
        for (size_t before = kBlocks.size(); auto& [place, row] : shown) {
            const Block& block = kBlocks[place.first];
            if (std::exchange(before, place.first) != place.first) {
                row.head = m.t(block.title);
                if (!m.cfgQuery.empty()) row.head = m.t(kSections.at(block.tab)) + (row.head.empty() ? "" : ": " + row.head);
            }
            o.push_back(std::move(row));
        }
        m.showRows(std::move(o));
        if (m.scrollToOpt) {
            m.scrollToOpt = false;
            m.ui->context().Update();
            if (Rml::Element* e = m.menuDoc->QuerySelector(".cfg-row.sel")) e->ScrollIntoView(Rml::ScrollIntoViewOptions(Rml::ScrollAlignment::Nearest));
        }
    }
    if (m.page == "home") m.makeMaps(menu.input), m.showShots();
    if (m.page == "servers" || m.page == "cast" || m.page == "league") {
        const bool league = m.page == "league", cast = m.page == "cast" || league, home = cast;  // the broadcast page lists where people are playing, whatever the search says
        auto favourite = [&](const std::string& a) { return std::find(settings.favourites.begin(), settings.favourites.end(), a) != settings.favourites.end(); };
        auto watching = [](const ServerInfo& s) { return std::count_if(s.people.begin(), s.people.end(), [](const auto& p) { return p.spectator; }); };
        struct Row { const ServerInfo* s; std::string addr; bool fav; };
        if (!m.listRead) {  // as it was left the last time
            m.listRead = true;
            const std::string filter = var("menu_serverfilter"), sort = var("menu_serversort"), by = sort.substr(0, sort.find_last_not_of("+-") + 1);
            for (const char* f : {"players", "fav", "1on1", "2on2", "4on4", "ffa"}) if (filter == f) sync(m.menuModel, "filter", m.filter, Rml::String(f));
            for (const char* f : {"name", "map", "mode", "state", "ping", "players"}) if (by == f) sync(m.menuModel, "sort", m.sort, std::string(f)), sync(m.menuModel, "sort_up", m.sortUp, sort.ends_with('+'));
        }
        sync(m.menuModel, "view", m.view, std::string(var("menu_serverview") == "list" ? "list" : "cards"));
        const bool tiles = !home && m.view == "cards";
        const ServerInfo* best = nullptr;
        const auto clock = std::chrono::steady_clock::now();
        if (const std::string what = m.page + '|' + m.view + '|' + m.filter + '|' + m.query + '|' + m.sort + (m.sortUp ? '+' : '-'); what != m.orderFor) {
            m.orderFor = what;
            m.order.clear();
            m.freeUntil = clock + std::chrono::seconds(3);  // the answers are still coming
        }
        const bool held = !m.order.empty() && m.aiming && (clock > m.freeUntil || clock - m.aimedAt < std::chrono::seconds(1));
        const auto place = [&](const std::string& a) { return std::find(m.order.begin(), m.order.end(), a) - m.order.begin(); };
        std::vector<Row> up;
        size_t answered = 0, playing = 0;
        for (const ServerInfo& s : servers) {
            if (s.pingMs < 0 || s.map.empty()) continue;  // no map: a QTV or a proxy, nowhere to play
            if (league && lowerName(s.name + ' ' + s.named).find("qwleague") == std::string::npos) continue;
            ++answered;
            playing += static_cast<size_t>(s.players);
            Row row{&s, s.named.empty() ? s.addr.str() : s.named, false};
            row.fav = favourite(row.addr);
            if (s.players > 0 && s.players < s.maxPlayers && (!best || s.pingMs < best->pingMs)) best = &s;
            if (held && place(row.addr) < static_cast<std::ptrdiff_t>(m.order.size())) { up.push_back(std::move(row)); continue; }
            if (tiles && m.filter == "all" && m.query.empty() && !s.players && !row.fav) continue;  // pictures: where people are; the search and the list have them all
            if (home ? s.players == 0 && (cast || !row.fav)
                     : (m.filter == "players" ? s.players == 0 : m.filter == "fav" ? !row.fav : m.filter != "all" && s.mode != m.filter) || !serverMatches(s, m.query))
                continue;
            up.push_back(std::move(row));
        }
        const std::string by = home ? "players" : tiles ? "ping" : m.sort;
        const bool asc = tiles || (!home && m.sortUp);
        std::stable_sort(up.begin(), up.end(), [&](const Row& x, const Row& y) {
            if (x.fav != y.fav) return x.fav;  // favourites stay on top
            const ServerInfo &p = *(asc ? x : y).s, &q = *(asc ? y : x).s;  // descending: compare the other way round
            const int c = by == "name" ? p.name.compare(q.name) : by == "map" ? p.map.compare(q.map) : by == "mode" ? p.mode.compare(q.mode)
                        : by == "state" ? p.matchStatus.compare(q.matchStatus) : by == "ping" ? p.pingMs - q.pingMs : p.players - q.players;
            return c ? c < 0 : x.s->pingMs < y.s->pingMs;
        });
        if (held) std::stable_sort(up.begin(), up.end(), [&](const Row& x, const Row& y) { return place(x.addr) < place(y.addr); });
        constexpr size_t kShown = 150;  // ponytail: elements for the first 150 rows; the search reaches the rest
        const size_t shown = std::min(up.size(), home ? size_t{12} : tiles ? size_t{48} : kShown);
        // the row the user chose; until then, or when the search hides it, the first one
        const auto here = [&](const std::string& a) { return std::any_of(up.begin(), up.end(), [&](const Row& x) { return x.addr == a; }); };
        const std::string current = here(m.selected) ? m.selected : held && here(m.sel.addr) ? m.sel.addr : up.empty() ? "" : up[0].addr;
        if (!held) m.order.clear();
        for (size_t i = held ? m.order.size() : 0; i < std::min(up.size(), shown); i++) m.order.push_back(up[i].addr);
        const auto stateText = [&](const std::string& state) {  // KTX: "Standby", "Countdown", "7 min left"
            const size_t at = state.find("min left");
            return at == std::string::npos ? m.t(state) : state.substr(0, at) + m.t("min left") + state.substr(at + 8);
        };
        std::vector<Card> cards;
        Card sel;
        for (size_t i = 0; i < up.size(); ++i) {
            const Row& row = up[i];
            const ServerInfo* s = row.s;
            const bool isSel = !home && row.addr == current;
            if (i >= shown && !isSel) continue;
            const auto w = watching(*s);
            Card c{row.addr, s->name.empty() ? row.addr : s->name, s->map, s->mode, std::to_string(s->players) + "/" + std::to_string(s->maxPlayers),
                   std::to_string(s->pingMs) + " ms", s->roster, stateText(s->matchStatus), w ? std::to_string(w) : "",
                   s->matchStatus.find("left") != std::string::npos || s->matchStatus.find("Countdown") != std::string::npos, isSel, row.fav, s->players > 0};
            const auto seats = s->rules.find("maxspectators");
            c.watch = seats != s->rules.end() && w < std::atoi(seats->second.c_str());  // a server that takes none does not say it
            c.qtv = s->qtv;
            c.pingColor = s->pingMs < 40 ? "#5fd38a" : s->pingMs < 80 ? "#bfd159" : s->pingMs < 140 ? "#f2a640" : "#ff6b5e";
            const auto person = [](const ServerInfo::Person& p) { return Person{p.name, p.team, std::to_string(p.frags), std::to_string(p.ping), shirtCss(p.top), shirtCss(p.bottom)}; };
            if (tiles || isSel) c.shot = m.shotOf(s->map);
            if (tiles) {
                char tint[8];
                const size_t h = std::hash<std::string>{}(s->map);
                std::snprintf(tint, sizeof tint, "#%02x%02x%02x", static_cast<unsigned>(24 + h % 40), static_cast<unsigned>(24 + h / 40 % 32), static_cast<unsigned>(30 + h / 1280 % 40));
                c.tint = tint;
                c.fill = std::to_string(s->maxPlayers ? 100 * s->players / s->maxPlayers : 0) + "%";
                std::vector<std::string> teams;
                std::vector<const ServerInfo::Person*> in;
                for (const auto& p : s->people)
                    if (!p.spectator) {
                        in.push_back(&p);
                        if (std::find(teams.begin(), teams.end(), p.team) == teams.end()) teams.push_back(p.team);
                    }
                const bool two = teams.size() == 2 && !teams[0].empty() && !teams[1].empty();
                constexpr size_t kLines = 4;
                size_t left = 0;
                for (size_t k = 0; k < in.size(); k++) {
                    auto& side = two ? (in[k]->team == teams[0] ? c.left : c.right) : c.left.size() < kLines ? c.left : c.right;
                    if (side.size() < kLines) side.push_back(person(*in[k]));
                    else left++;
                }
                if (left) (c.right.empty() ? c.left : c.right).back() = Person{"+" + std::to_string(left + 1) + " " + m.t("more"), "", "", ""};
            }
            if (isSel) {
                sel = c;
                std::vector<Person> people;
                std::string watchers;
                for (const auto& p : s->people) {
                    if (p.spectator) watchers += (watchers.empty() ? "" : ", ") + p.name;
                    else people.push_back(person(p));
                }
                std::vector<Rule> rules;
                auto rule = [&](const char* label, const char* key, const char* unit = "") {
                    if (const auto it = s->rules.find(key); it != s->rules.end() && !it->second.empty()) rules.push_back({m.t(label), it->second + unit});
                };
                rule("Time limit", "timelimit", " min");
                rule("Frag limit", "fraglimit");
                rule("Deathmatch", "deathmatch");
                rule("Teamplay", "teamplay");
                rule("Max FPS", "maxfps");
                rule("Antilag", "sv_antilag");
                rule("Spectator slots", "maxspectators");
                rule("KTX", "ktxver");
                rule("Server", "*version");
                rule("Administrator", "*admin");
                sync(m.menuModel, "people", m.people, people);
                sync(m.menuModel, "watchers", m.watchers, watchers);
                sync(m.menuModel, "rules", m.rules, rules);
            }
            if (i < shown) cards.push_back(std::move(c));
        }
        // Rows a search leaves out stay as empty ones, not shown: taking elements away stops the game for a tenth of a second.
        // Each page has its own list, or going from one to the other would make every row again.
        std::vector<Card>& rows = home ? m.crowd : tiles ? m.tiles : m.cards;
        if (!home && cards.size() < rows.size()) cards.resize(rows.size());
        if (cards != rows) {
            rows = std::move(cards);
            m.menuModel.DirtyVariable(home ? "crowd" : tiles ? "tiles" : "servers");
        }
        Card quick;
        if (best) quick.addr = best->addr.str(), quick.map = best->map, quick.mode = best->mode, quick.ping = std::to_string(best->pingMs) + " ms";
        if (!held || m.quick.addr.empty()) sync(m.menuModel, "quick", m.quick, quick);
        sync(m.menuModel, "sel", m.sel, sel);
        if (m.scrollToSel) {
            m.scrollToSel = false;
            m.ui->context().Update();
            if (Rml::Element* e = m.menuDoc->QuerySelector(m.view == "cards" ? "card.tile.sel" : "card.sel")) e->ScrollIntoView(Rml::ScrollIntoViewOptions(Rml::ScrollAlignment::Nearest));
        }
        std::string browse = browsing && !answered ? m.t("Querying servers...")
                           : servers.empty() ? m.t("No servers: check the network and click Refresh.")
                           : std::to_string(answered) + " " + m.t("servers") + ", " + std::to_string(playing) + " " + m.t("playing");
        if (!home && answered && up.size() != answered) browse = std::to_string(up.size()) + " " + m.t("in this search") + "  ·  " + browse;  // first: a narrow window cuts the end
        if (!home && up.size() > kShown) browse += " (" + m.t("showing") + " " + std::to_string(kShown) + ")";
        sync(m.menuModel, "browse", m.browse, browse);
    }
    sync(m.menuModel, "lg_tab", m.leagueTab, var("menu_league") != "0");
    sync(m.menuModel, "sparks", m.sparks, var("menu_sparks") != "0");
    sync(m.menuModel, "my_player", m.myPlayer, var("menu_player") != "0");
    sync(m.menuModel, "my_team", m.myTeam, settings.team);
    sync(m.menuModel, "me", m.me, plainName(settings.name) + (settings.team.empty() ? "" : "  ·  " + settings.team));
    sync(m.menuModel, "input", m.input, menu.input);
    sync(m.menuModel, "status", m.status, menu.status);
    sync(m.menuModel, "can_resume", m.canResume, menu.canResume);
    sync(m.menuModel, "in_server", m.inServer, menu.inServer);
    sync(m.menuModel, "watches", m.watches, menu.watches);
    sync(m.menuModel, "game_row", m.gameRow, var("menu_ingame") != "0");
    sync(m.menuModel, "unsaved", m.unsaved, menu.unsaved);
    sync(m.menuModel, "quit_text", m.quitText, std::string(m.t(menu.quitAsked ? "Really quit?" : "Quit")));
    if (!hud) sync(m.hudModel, "notify", m.notify, {}), sync(m.hudModel, "cross", m.cross, std::string());
    if (hud) {
        std::string rtc;
        if (settings.showClock) {
            const std::time_t now = std::time(nullptr);
            char b[16];
            std::strftime(b, sizeof b, "%H:%M", std::localtime(&now));
            rtc = b;
        }
        std::string place = var("scr_clock_place");
        const bool beside = place == "fps" && !m.fps.empty();
        if (place != "topleft" && place != "bottomleft" && place != "topright") place = "bottomright";
        m.rtcBeside = beside ? std::exchange(rtc, "") : "";
        sync(m.hudModel, "rtc_place", m.rtcPlace, place);
        sync(m.hudModel, "rtc", m.rtc, rtc);
        static const char* const kCross[] = {"", "+", "\u2022", "\u25CB"};
        sync(m.hudModel, "crosssize", m.crossSize, std::to_string(std::lround(22 * std::clamp(settings.crossSize, 0.2f, 10.0f))) + "dp");
        {
            std::string css = settings.crossColor > 5 ? rgbCss(settings.crossColor) : std::string(kCrossColor[settings.crossColor]);
            const float own = css.size() == 9 ? static_cast<float>(std::strtol(css.c_str() + 7, nullptr, 16)) : 255.0f;  // #rrggbbaa
            char seen[4];
            std::snprintf(seen, sizeof seen, "%02x", static_cast<unsigned>(own * std::clamp(qw::realOf(var("crosshairalpha").c_str()), 0.0f, 1.0f) + 0.5f) & 255u);
            sync(m.hudModel, "crosscolor", m.crossColor, css.substr(0, 7) + seen);
        }
        sync(m.hudModel, "cross", m.cross, std::string(menu.open || hud->crossDrawn ? "" : kCross[std::clamp(settings.crosshair, 0, 3)]));
        sync(m.hudModel, "state", m.state, hud->state);
        {
            std::vector<std::vector<TextRun>> lines;
            for (size_t a = 0, b; !menu.open && a < hud->center.size(); a = b + 1) {
                b = hud->center.find('\n', a);
                if (b == std::string::npos) b = hud->center.size();
                lines.push_back(colorRuns(hud->center.substr(a, b - a), "#f4f6fa"));
            }
            sync(m.hudModel, "center", m.center, lines);
        }
        sync(m.hudModel, "labels", m.labels, hud->labels);
        sync(m.hudModel, "score_title", m.scoreTitle, hud->scoreTitle);
        sync(m.hudModel, "score_info", m.scoreInfo, hud->scoreInfo);
        sync(m.hudModel, "score_move", m.scoreMove, hud->scoreMove);
        sync(m.hudModel, "score_left", m.scoreLeft, hud->scoreLeft);
        sync(m.hudModel, "score_margin", m.scoreMargin, hud->scoreMargin);
        sync(m.hudModel, "score_fade", m.scoreFade, hud->scoreFade);
        sync(m.hudModel, "score_head", m.scoreHead, hud->scoreHead);
        sync(m.hudModel, "score_border", m.scoreBorder, hud->scoreBorder);
        sync(m.hudModel, "grouped", m.grouped, hud->grouped);
        sync(m.hudModel, "dense", m.dense, hud->rows.size() > 18);
        sync(m.hudModel, "stats", m.stats, hud->stats);
        sync(m.hudModel, "score_fill", m.scoreFill, hud->scoreFill);
        sync(m.hudModel, "spectators", m.spectators, hud->spectators);
        sync(m.hudModel, "spectator_label", m.spectatorLabel, hud->spectatorLabel);
        sync(m.hudModel, "speed", m.speed, menu.open ? std::string() : hud->speed);
        sync(m.hudModel, "notify", m.notify, menu.open ? std::vector<std::vector<TextRun>>{} : runsOf(hud->notify, "#e8edf4"));
        sync(m.hudModel, "map", m.map, hud->map);
        sync(m.hudModel, "clock", m.clock, hud->clock);
        sync(m.hudModel, "player", m.player, hud->player);
        sync(m.hudModel, "health", m.health, hud->health);
        sync(m.hudModel, "armor", m.armor, hud->armor);
        sync(m.hudModel, "ammo", m.ammo, hud->ammo);
        sync(m.hudModel, "items", m.items, hud->items);
        sync(m.hudModel, "active", m.active, hud->active);
        sync(m.hudModel, "shells", m.shells, hud->shells);
        sync(m.hudModel, "nails", m.nails, hud->nails);
        sync(m.hudModel, "rockets", m.rockets, hud->rockets);
        sync(m.hudModel, "cells", m.cells, hud->cells);
        sync(m.hudModel, "scores", m.scores, hud->scores);
        sync(m.hudModel, "rows", m.rows, hud->rows);
        static const struct { int bit; const char* name; int ammo; } kWeapons[] = {
            {4096, "AXE", -1}, {1, "SG", 0}, {2, "SSG", 0}, {4, "NG", 1}, {8, "SNG", 1}, {16, "GL", 2}, {32, "RL", 2}, {64, "LG", 3}};
        m.findIcons(settings.weaponSkins);
        const int ammoOf[4] = {hud->shells, hud->nails, hud->rockets, hud->cells};
        static const std::map<std::string, const char*> kHow = {{"tele", "telefrag"}, {"stomp", "stomp"}, {"squish", "squish"}, {"rail", "rail"}, {"water", "drowned"},
            {"slime", "slime"}, {"lava", "lava"}, {"fall", "fall"}, {"trap", "trap"}, {"team", "team kill"}, {"", "death"}};
        std::vector<Impl::Kill> kills;
        if (!menu.open)
            for (const HudState::Kill& k : hud->kills) {
                const auto w = m.weaponIcons.find(k.weapon);
                const auto how = kHow.find(k.weapon);
                const bool pic = m.hasArt && !hud->killsNamed && w != m.weaponIcons.end();
                const bool last = hud->killsWeaponFirst && k.look.find("streak") == std::string::npos;  // the weapon, then both names
                kills.push_back({last ? "" : k.killer, pic ? w->second : "", pic ? "" : m.t(how != kHow.end() ? how->second : k.weapon), last ? k.killer : "", k.victim, k.look, k.left, k.right});
            }
        sync(m.hudModel, "kills", m.kills, kills);
        sync(m.hudModel, "swapped", m.swapped, hud->swapped);
        static constexpr const char* kTook[] = {"took_name", "took_items", "took_lives"};
        for (size_t k = 0; k < 3; k++) sync(m.hudModel, kTook[k], m.took[k], menu.open ? std::string() : hud->took[k]);
        sync(m.hudModel, "kills_size", m.killsSize, std::to_string(static_cast<int>(15 * hud->killsScale + 0.5f)) + "dp");
        const auto em = [](float v) { char t[16]; std::snprintf(t, sizeof t, "%.2fem", v); return std::string(t); };
        sync(m.hudModel, "kills_gap", m.killsGap, em(0.2f + hud->killsGap));
        sync(m.hudModel, "kills_iw", m.killsIconW, em(2.93f * hud->killsIcons));
        sync(m.hudModel, "kills_ih", m.killsIconH, em(1.33f * hud->killsIcons));
        sync(m.hudModel, "kills_side", m.killsSide, std::string(hud->killsRight ? "right" : "left"));
        std::vector<Weapon> ws;
        for (int k = 0; k < 8; k++) {
            const auto& w = kWeapons[k];
            std::string id = w.name;
            for (char& ch : id) ch = static_cast<char>(ch | 32);
            ws.push_back({std::to_string(k + 1), w.name, w.ammo < 0 ? "" : std::to_string(ammoOf[w.ammo]), m.weaponIcons[id], k == 0 || (hud->items & w.bit) != 0,
                          hud->active == w.bit});
        }
        sync(m.hudModel, "weapons", m.weapons, ws);
        const int it = hud->items;
        sync(m.hudModel, "armor_class", m.armorClass, std::string(it & 32768 ? "red" : it & 16384 ? "yellow" : it & 8192 ? "green" : ""));
        auto icon = [](const char* n) { return std::string("game:textures/hud/") + n + ".png"; };
        sync(m.hudModel, "art", m.art, m.hasArt && (settings.hudStyle == "placas" || settings.hudStyle == "league"));
        sync(m.hudModel, "flat", m.flat, settings.hudStyle == "league");
        sync(m.hudModel, "health_icon", m.healthIcon, icon(hud->health > 100 ? "mega" : "health"));
        sync(m.hudModel, "armor_icon", m.armorIcon, icon(it & 32768 ? "armor_red" : it & 16384 ? "armor_yellow" : "armor_green"));
        std::string shot;
        static const char* const kAmmo[] = {"shells", "nails", "rockets", "cells"};
        for (const auto& w : kWeapons)
            if (w.bit == hud->active && w.ammo >= 0) shot = icon(kAmmo[w.ammo]);
        sync(m.hudModel, "ammo_icon", m.ammoIcon, shot);
        const bool neo = Settings::bareHud(settings.hudStyle);
        sync(m.hudModel, "neo", m.neo, neo ? settings.hudStyle + (hud->swapped ? " neoswap" : "") : std::string());
        if (neo) {
            const auto share = [](int v, int most) { return std::to_string(std::clamp(v * 100 / most, 0, 100)) + "%"; };
            std::string kind;
            for (const auto& w : kWeapons) if (w.bit == hud->active && w.ammo >= 0) kind = kAmmo[w.ammo];
            sync(m.hudModel, "health_fill", m.healthFill, share(hud->health, 100));
            sync(m.hudModel, "armor_fill", m.armorFill, share(hud->armor, it & 32768 ? 200 : it & 16384 ? 150 : 100));
            sync(m.hudModel, "ammo_fill", m.ammoFill, share(hud->ammo, kind == "nails" ? 200 : 100));
            sync(m.hudModel, "ammo_kind", m.ammoKind, kind);
        }
        std::vector<Impl::Power> powers;
        if (it & 4194304) powers.push_back({icon("quad"), "QUAD"});
        if (it & 1048576) powers.push_back({icon("pent"), "PENT"});
        if (it & 524288) powers.push_back({icon("ring"), "RING"});
        if (it & 2097152) powers.push_back({icon("suit"), "SUIT"});
        sync(m.hudModel, "powers", m.powers, powers);
        for (size_t k = 0; k < m.since.size(); k++)
            if (m.heldItems < 0) m.since[k] = hud->now - 9;
            else if (it & ~m.heldItems & 1 << k) m.since[k] = hud->now;
        m.heldItems = it;
        std::vector<Impl::Piece> pieces;
        if (!m.art && !neo) {
            SbarState s{hud->health, hud->armor, hud->ammo, it, hud->active, {hud->shells, hud->nails, hud->rockets, hud->cells}, {}, hud->pain};
            for (size_t k = 0; k < m.since.size(); k++) s.since[k] = hud->now - m.since[k];
            auto dp = [](int units) { return std::to_string(units * 5 / 2) + (units & 1 ? ".5dp" : "dp"); };
            for (const SbarPiece& p : classicBar(s))
                pieces.push_back({(settings.hudStyle == "original" ? "wad0:" : settings.hudStyle == "remaster" ? "wad:remaster/" : "wad:") + p.pic, dp(p.x), dp(p.y), dp(p.w), dp(p.h)});
        }
        sync(m.hudModel, "pieces", m.pieces, pieces);
        sync(m.hudModel, "best", m.best, hud->best);
        std::vector<Impl::Mate> mates;
        for (const HudState::Mate& t : hud->team) {
            Impl::Mate o{t.name, t.place, t.color};
            if (!t.placeColor.empty()) o.placeColor = t.placeColor;
            const bool dead = t.health <= 0;
            o.look = dead ? "dead" : t.health < 40 ? "weak" : "";
            o.health = dead ? "-" : std::to_string(t.health);
            o.armor = dead || t.armor <= 0 ? "" : std::to_string(t.armor);
            o.armorKind = t.items & 32768 ? "red" : t.items & 16384 ? "yellow" : "green";
            o.bar = std::to_string(std::clamp(t.health, 0, 100)) + "%";
            o.armorBar = std::to_string(dead ? 0 : std::clamp(t.armor / 2, 0, 100)) + "%";
            // The rocket launcher and the lightning gun decide a match: both show. Without them, the best of the rest.
            std::vector<std::string> guns;
            for (const auto& [bit, id] : {std::pair{32, "rl"}, {64, "lg"}, {16, "gl"}, {8, "sng"}, {2, "ssg"}, {4, "ng"}, {1, "sg"}})
                if (!dead && (t.items & bit) && (bit == 32 || bit == 64 || guns.empty())) guns.push_back(m.hasArt ? m.weaponIcons[id] : "");
            if (!guns.empty()) o.gun = guns[0];
            if (guns.size() > 1) o.gun2 = guns[1];
            for (const auto& [bit, id] : {std::pair{4194304, "Q"}, {1048576, "P"}, {524288, "R"}})
                if (!dead && (t.items & bit)) o.power += id;
            mates.push_back(std::move(o));
        }
        sync(m.hudModel, "team", m.team, mates);
        sync(m.hudModel, "team_side", m.teamSide, std::string(hud->teamRight ? "right" : "left"));
        sync(m.hudModel, "side_a", m.sideA, hud->sideA);
        sync(m.hudModel, "side_b", m.sideB, hud->sideB);
        sync(m.hudModel, "match_time", m.matchTime, hud->matchTime);
        sync(m.hudModel, "match_ending", m.matchEnding, hud->matchEnding);
        sync(m.hudModel, "match_note", m.matchNote, m.t(hud->matchNote.c_str()));
        sync(m.hudModel, "match_watching", m.matchWatching, hud->watching);
        sync(m.hudModel, "free_camera", m.freeCamera, hud->freeCamera);
    }
    const bool cast = hud && hud->cast.on && !menu.open;
    sync(m.hudModel, "bc_on", m.cast.on, cast);
    if (cast) {
        const HudState::Cast& c = hud->cast;
        sync(m.hudModel, "bc_ending", m.cast.ending, c.ending);
        sync(m.hudModel, "bc_off", m.cast.off, c.off);
        sync(m.hudModel, "bc_a", m.cast.a, c.a);
        sync(m.hudModel, "bc_b", m.cast.b, c.b);
        sync(m.hudModel, "bc_teams", m.cast.teams, c.teams);
        sync(m.hudModel, "bc_views", m.cast.views, c.views);
        sync(m.hudModel, "bc_hold", m.cast.hold, c.hold);
        sync(m.hudModel, "bc_powers", m.cast.powers, c.powers);
        std::vector<HudState::Cast::Mark> marks = c.marks;  // the list only grows, with hidden ones at the end: RmlUi complains of each row of a shorter one
        if (marks.size() < m.cast.marks.size()) marks.resize(m.cast.marks.size(), {"off", "", "0", "0", "#ffffff", "none"});
        sync(m.hudModel, "bc_marks", m.cast.marks, marks);
        sync(m.hudModel, "bc_mapimage", m.cast.mapImage, c.mapImage);
        sync(m.hudModel, "bc_heat", m.cast.heatImage, c.heatImage);
        sync(m.hudModel, "bc_time", m.cast.time, c.time);
        sync(m.hudModel, "bc_map", m.cast.map, c.map);
        sync(m.hudModel, "bc_pov", m.cast.pov, c.pov);
        std::string gun = "AXE";
        for (const Weapon& w : m.weapons) if (w.active) gun = w.name;
        sync(m.hudModel, "bc_gun", m.castGun, gun);
    }
    sync(m.hudModel, "match", m.match, hud != nullptr && !cast && settings.showHud && hud->match);
    sync(m.hudModel, "bar", m.bar, hud != nullptr && !hud->cast.on && settings.showHud && settings.hudStyle != "ezquake");
    const bool hudOn = true;  // the FPS counter is always there; the bar follows "bar"
    if (hudOn && !m.hudDoc->IsVisible()) m.hudDoc->Show(Rml::ModalFlag::None, Rml::FocusFlag::None);
    if (!hudOn && m.hudDoc->IsVisible()) m.hudDoc->Hide();
    if (menu.open && !m.menuDoc->IsVisible()) m.menuDoc->Show();
    if (!menu.open && m.menuDoc->IsVisible()) m.menuDoc->Hide();
    Rml::Element* log = m.conDoc->GetElementById("log");
    if (console.open) m.ui->context().Update();  // queued wheel scrolling lands before the at-bottom check
    const bool opening = console.open && !m.conDoc->IsVisible();
    const bool atBottom = log && log->GetScrollTop() + log->GetClientHeight() >= log->GetScrollHeight() - 2;
    bool newLines = false;
    if (console.open) {
        sync(m.conModel, "input", m.conInput, consoleHead(console));
        sync(m.conModel, "after", m.conAfter, console.input.substr(console.cursor()));
        const auto tail = consoleTail(console);
        newLines = tail != m.conLines;
        sync(m.conModel, "lines", m.conLines, tail);
    }
    if (opening) {
        if (Rml::Element* con = m.conDoc->GetElementById("con")) {  // scr_conspeed, in ezQuake's measure: 320 is a whole screen in a second
            const float speed = qw::realOf(var("scr_conspeed").c_str()), seconds = speed > 0 ? std::min(static_cast<float>(settings.conSize) / 100 * 320 / speed, 1.0f) : 0;
            con->RemoveProperty("transform");
            if (seconds > 0.03f) {
                const auto up = Rml::Transform::MakeProperty({Rml::Transforms::TranslateY(-100, Rml::Unit::PERCENT)}), down = Rml::Transform::MakeProperty({Rml::Transforms::TranslateY(0, Rml::Unit::PERCENT)});
                con->SetProperty("transform", up.ToString());
                con->Animate("transform", down, seconds, Rml::Tween(Rml::Tween::Cubic, Rml::Tween::Out), 1, false, 0, &up);
            }
        }
        m.conDoc->Show(Rml::ModalFlag::None, Rml::FocusFlag::None);
    }
    if (console.open) m.conDoc->PullToFront();  // over the menu, which Show() may have raised this frame
    // Follow the newest line when the console opens, or when output arrives while already at the bottom; otherwise
    // leave the user's scroll alone. The model and layout update first, so the height includes the new lines.
    if (log && (opening || (newLines && atBottom))) {
        m.ui->context().Update();
        log->SetScrollTop(log->GetScrollHeight());
    }
    if (!console.open && m.conDoc->IsVisible()) m.conDoc->Hide();
    m.ui->render(out);
    for (const std::string& name : m.dropped) Rml::ReleaseTexture(name);
    m.dropped.clear();
}

void Screens::showConsole(const Console& console) {
    Impl& m = *impl_;
    Rml::ElementDocument* d = m.conDoc;
    if (!console.open) {
        if (d->IsVisible()) d->Hide();
        m.ui->context().Update();
        return;
    }
    // opening: current lines, layout, then the newest line, all before the rest of this event batch is routed
    const auto tail = consoleTail(console);
    sync(m.conModel, "lines", m.conLines, tail);
    sync(m.conModel, "input", m.conInput, consoleHead(console));
    sync(m.conModel, "after", m.conAfter, console.input.substr(console.cursor()));
    if (!d->IsVisible()) d->Show(Rml::ModalFlag::None, Rml::FocusFlag::None);
    d->PullToFront();
    m.ui->context().Update();
    if (Rml::Element* log = d->GetElementById("log")) log->SetScrollTop(log->GetScrollHeight());
}

void Screens::scrollConsole(int pages) {
    if (Rml::Element* log = impl_->conDoc->GetElementById("log")) log->SetScrollTop(log->GetScrollTop() + static_cast<float>(pages) * log->GetClientHeight() * 0.8f);
}

bool Screens::consoleShown() const {
    // equal z-index: the context draws documents in order, so the console must come after the menu
    Rml::Context& ctx = impl_->ui->context();
    int con = -1, menu = -1;
    for (int i = 0; i < ctx.GetNumDocuments(); ++i) {
        if (ctx.GetDocument(i) == impl_->conDoc) con = i;
        if (ctx.GetDocument(i) == impl_->menuDoc) menu = i;
    }
    return impl_->conDoc->IsVisible() && (!impl_->menuDoc->IsVisible() || con > menu);
}

void Screens::setFps(const std::string& text) { sync(impl_->hudModel, "fps", impl_->fps, text.empty() || impl_->rtcBeside.empty() ? text : text + "   " + impl_->rtcBeside); }

const std::string& Screens::page() const { return impl_->page; }

// The Início page: a picture of each map of this computer.
// The pictures of the map cards come two a frame: reading all 48 at once held the first menu of a match for 0.13 s.
void Screens::Impl::showShots() {
    if (shotsNext >= mapTiles.size()) return;
    for (int k = 0; k < 2 && shotsNext < mapTiles.size(); k++, shotsNext++)
        if (!mapTiles[shotsNext].map.empty()) mapTiles[shotsNext].shot = shotOf(mapTiles[shotsNext].map);
    menuModel.DirtyVariable("maps");
}

void Screens::Impl::makeMaps(const std::string& typed) {
    struct Known { const char *name, *title, *mode; };
    static const Known kKnown[] = {  // the usual ones first, in this order
        {"museum", "Old and new models", "models"},  // our own hall (client/gallery.h)
        {"undertow", "Undertow, our own", "4on4"},
        {"dm3", "The Abandoned Base", "4on4"}, {"dm2", "Claustrophobopolis", "4on4"}, {"e1m2", "Castle of the Damned", "4on4"}, {"schloss", "Schloss Adler, by Zaka", "4on4"}, {"phantombase", "Phantom Base", "4on4"}, {"cmt4", "Andromeda Nine, by Slayer", "4on4"},
        {"aerowalk", "Aerowalk", "1on1"}, {"ztndm3", "Blood Run", "1on1"}, {"dm4", "The Bad Place", "1on1"}, {"dm6", "The Dark Zone", "1on1"}, {"bravado", "Bravado, by foogs", "1on1"}, {"skull", "Skull Hunt, by Zaka", "1on1"}, {"metron", "Megatron, by alice", "1on1"}, {"catalyst", "The Catalyst, by thct", "1on1"},
        {"toxicity", "Toxicity, by thefury", "1on1"}, {"shifter", "Shifter, by foogs", "1on1"}, {"pocket", "Pocket Infinity", "1on1"}, {"povdmm4", "DMM4 Arena, by Povo-Hat", "dmm4"}, {"obsidian", "Obsidian, by queen", "4on4"}, {"dad2", "Dad's Playground 2", "1on1"}, {"sacredb1", "Sacred", ""}, {"rwild", "Running Wild, by qurnel", ""}, {"genocide", "XL Genocide Crush", ""}, {"nova", "Nova, by alice", ""}, {"outpost", "The Outpost, by Bugsy", ""},
        {"cpm1qw", "Wicked, by SamoN", ""}, {"q3dm6qw", "The Campgrounds, by SamoN", ""}, {"kjdm7", "MeatPacker, by killjoy", ""}, {"cmt1b", "Silverdome, by Zaka", ""}, {"cmt3", "DeutschMaschine", ""}, {"travelert6", "Le voyageur cosmique", ""}, {"qobblestone", "Qobblestone", ""}, {"dm1", "Place of Two Deaths", ""}, {"dm5", "The Cistern", ""}};
    const bool address = typed.find_first_of(".:/\\") != std::string::npos;  // a server or a demo: not a search
    const std::string search = address ? "" : typed;
    const std::string what = mapSet + '|' + search;
    if (what == mapsFor) return;
    if (mapsFor.rfind(what, 0) != 0 && mapsFor != "-") mapsShown = 48;
    mapsFor = what;
    const auto id = [](const std::string& n) {  // the maps that come with the game
        return n == "start" || n == "end" || (n.size() == 4 && n[0] == 'e' && std::isdigit(static_cast<unsigned char>(n[1])) && n[2] == 'm') || (n.size() == 3 && n[0] == 'd' && n[1] == 'm' && n[2] <= '6');
    };
    std::vector<Card> out;
    const auto put = [&](const std::string& name, const char* title, const char* mode) {
        if (!wordsMatch(name + ' ' + title + ' ' + mode, search)) return;
        Card c;
        c.addr = c.map = name;
        c.name = *title ? t(title) : id(name) ? "Quake" : t("Custom map");
        c.mode = mode;
        out.push_back(std::move(c));
    };
    const auto has = [&](const std::string& n) { return std::find(maps.begin(), maps.end(), n) != maps.end(); };
    for (const Known& k : kKnown)
        if (has(k.name) && (mapSet != "quake" || !search.empty() || id(k.name) || &k == kKnown)) put(k.name, k.title, k.mode);
    if (mapSet != "played" || !search.empty())  // a search looks everywhere
        for (const std::string& n : maps)
            if (std::none_of(std::begin(kKnown), std::end(kKnown), [&](const Known& k) { return n == k.name; }) && (mapSet == "all" || !search.empty() || id(n))) put(n, "", "");
    std::string first;
    if (!search.empty()) {
        for (const Card& c : out) if (first.empty() || c.map == search) first = c.map;
    }
    // ponytail: 48 pictures at a time, each is a texture of its own
    const int more = std::max(0, static_cast<int>(out.size()) - mapsShown);
    out.resize(out.size() - static_cast<size_t>(more));
    for (Card& c : out) {
        const size_t h = std::hash<std::string>{}(c.map);
        char tint[8];
        std::snprintf(tint, sizeof tint, "#%02x%02x%02x", static_cast<unsigned>(24 + h % 40), static_cast<unsigned>(24 + h / 40 % 32), static_cast<unsigned>(30 + h / 1280 % 40));
        c.tint = tint;
    }
    const size_t shown = std::exchange(shotsNext, 0);  // the cards that stay keep theirs
    for (size_t k = 0; k < out.size() && k < shown && out[k].map == mapTiles[k].map; k++) out[k].shot = mapTiles[k].shot, shotsNext = k + 1;
    if (out.size() < mapTiles.size()) out.resize(mapTiles.size());  // as in the server list: an empty one is only hidden
    sync(menuModel, "maps", mapTiles, out);
    sync(menuModel, "map_first", mapFirst, first);
    sync(menuModel, "maps_more", mapsMore, more);
}

const std::string& Screens::firstMap() const { return impl_->mapFirst; }

// The names of a folder, too many to show together: one at a time, with an arrow on each side.
static bool turns(const Opt& o) {
    return (o.swatches.size() > 16 || o.cmd == "hud_preset") && std::all_of(o.swatches.begin(), o.swatches.end(), [](const Swatch& s) { return (s.look.empty() && s.img.empty() && !s.text.empty()) || (s.look == "letters" && !s.text.empty()); });
}

// What stands between the arrows: none chosen is a dash, not the first of the list.
static std::string turnText(const Opt& o) {
    const auto on = std::find_if(o.swatches.begin(), o.swatches.end(), [](const Swatch& s) { return s.on; });
    return on == o.swatches.end() ? "—" : on->text;
}

// Two rows of a charset in a frame of their own, so that no piece of the third one shows.
static std::string strip(const std::string& img) { return "<strip><img src=\"" + img + "\"/></strip>"; }

// A row as RML. What was clicked is found by its place in the page and by "n": inc, dec or the number of the button.
static std::string rowRml(const Opt& o) {
    const auto e = [](std::string t) {
        for (size_t at = 0; (at = t.find("{{", at)) != std::string::npos;) t.insert(++at, " ");  // no data expressions from a name
        return Rml::StringUtilities::EncodeRml(t);
    };
    const auto cls = [](std::initializer_list<std::pair<const char*, bool>> all) {
        std::string c;
        for (const auto& [name, on] : all) if (on) c += (c.empty() ? "" : " ") + std::string(name);
        return c.empty() ? c : " class=\"" + c + "\"";
    };
    std::string r;
    if (!o.head.empty()) r += "<div class=\"cfg-head\">" + e(o.head) + "</div>";
    r += "<div" + cls({{"cfg-row", true}, {"sel", o.sel}, {"wide", o.wide}}) + ">";
    if (!o.icon.empty()) r += "<img class=\"cfg-icon\" src=\"" + e(o.icon) + "\"/>";
    r += "<div class=\"cfg-text\"><div class=\"cfg-label\">" + e(o.label) + "</div>";
    if (!o.hint.empty()) r += "<div class=\"cfg-hint\">" + e(o.hint) + "</div>";
    r += "</div>";
    if (!o.wide) r += "<span class=\"cfg-cmd\">" + e(o.cmd) + "</span>";
    r += "<div class=\"cfg-ctl\">";
    const size_t count = o.swatches.size();
    const bool turn = turns(o);
    if (turn) {
        const auto on = std::find_if(o.swatches.begin(), o.swatches.end(), [](const Swatch& s) { return s.on; });
        const size_t at = on - o.swatches.begin();
        r += "<button n=\"" + std::to_string((at < count ? at + count - 1 : count - 1) % count) + "\" class=\"step\">◀</button><span class=\"cfg-value turn\">" + e(turnText(o)) + "</span><button n=\"" +
             std::to_string(at < count ? (at + 1) % count : 0) + "\" class=\"step\">▶</button>";
        if (at < count && !o.swatches[at].img.empty()) r += "<glyphs class=\"letters shown\">" + strip(e(o.swatches[at].img)) + "</glyphs>";
    }
    for (size_t i = 0; i < count && !turn; i++) {
        const Swatch& s = o.swatches[i];
        const std::string n = " n=\"" + std::to_string(i) + "\"";
        r += "<sw" + cls({{"letters", s.look == "letters"}, {"mark", s.look == "mark"}, {"skin", s.look == "skin"}, {"seg", s.look == "seg"}}) + ">";
        if (s.look == "seg") r += "<seg" + n + cls({{"none", i == 0}, {"on", s.on}}) + "></seg>";
        if (!s.img.empty()) r += "<glyphs" + n + cls({{"letters", s.look == "letters"}, {"mark", s.look == "mark"}, {"skin", s.look == "skin"}, {"on", s.on}}) + ">" + (s.look == "letters" ? strip(e(s.img)) : "<img src=\"" + e(s.img) + "\"/>") + (s.look == "skin" ? "<b>" + e(s.text) + "</b>" : "") + "</glyphs>";
        if (s.look == "font") r += "<chip" + n + cls({{"font", true}, {"on", s.on}}) + ">" + e(s.font) + "</chip>";
        if (s.look.empty() && !s.text.empty()) r += "<chip" + n + cls({{"on", s.on}, {"locked", s.locked}}) + ">" + (s.css.empty() || s.css == "transparent" ? "" : "<tint style=\"background-color: " + e(s.css) + ";\"></tint>") + e(s.text) + "</chip>";
        if (s.look.empty() && s.text.empty())
            r += "<swatch" + n + cls({{"on", s.on}}) + " style=\"background-color: " + (s.css.empty() ? "transparent" : e(s.css)) + ";\">" + (s.css == "transparent" ? "×" : "") + "</swatch>";
        r += "</sw>";
    }
    const std::string value = e(o.value);
    if (o.bar) r += "<span class=\"cfg-value\">" + value + "</span>";
    if (!o.id.empty()) r += "<button n=\"inc\" id=\"" + e(o.id) + "\"" + cls({{"toggle", true}, {"on", o.on}}) + ">" + value + "</button>";
    else if (o.dec.empty() && !o.inc.empty()) r += std::string("<button n=\"inc\" class=\"") + (o.inc.ends_with("_test") ? "toggle" : "cfg-edit") + "\">" + value + "</button>";
    if (!o.dec.empty() && !o.inc.empty()) r += "<button n=\"dec\" class=\"step\">−</button>";
    if (!o.dec.empty()) r += "<span class=\"cfg-value\">" + value + "</span>";
    if (!o.dec.empty()) r += o.inc.empty() ? "<button n=\"dec\" class=\"step\">×</button>" : "<button n=\"inc\" class=\"step\">+</button>";
    return r + "</div></div>";
}

void Screens::Impl::RowClick::ProcessEvent(Rml::Event& ev) {
    Rml::Element *host = ev.GetCurrentElement(), *at = ev.GetTargetElement();
    if (!at || (ev.GetType() == "mouseover" && held.empty()) || (ev.GetType() != "click") != (at->GetTagName() == "seg")) return;
    std::string n;
    for (; at && at->GetParentNode() != host; at = at->GetParentNode())
        if (n.empty()) n = at->GetAttribute<Rml::String>("n", "");
    if (!at || n.empty()) return;
    for (int i = 0; i < host->GetNumChildren() && i < static_cast<int>(m->opts.size()); i++) {
        if (host->GetChild(i) != at) continue;
        const Opt& o = m->opts[static_cast<size_t>(i)];
        const size_t k = static_cast<size_t>(std::atoi(n.c_str()));
        if (ev.GetType() == "mousedown") held = o.cmd + o.label;
        else if (ev.GetType() == "mouseover" && held != o.cmd + o.label) return;
        m->command = n == "inc" ? o.inc : n == "dec" ? o.dec : k < o.swatches.size() ? o.swatches[k].cmd : std::string();
        m->optsFresh = 4;
        return;
    }
}

void Screens::Impl::showRows(std::vector<Opt> now) {
    Rml::Element* host = menuDoc->GetElementById("cfg-rows");
    if (!host) return;
    if (!host->HasAttribute("wired")) {  // the first time, or another theme's page
        host->SetAttribute("wired", true);
        rowClick.m = this;
        for (const char* what : {"click", "mousedown", "mouseover"}) host->AddEventListener(what, &rowClick);
    }
    const bool fresh = host->GetNumChildren() != static_cast<int>(opts.size());
    while (host->GetNumChildren() > static_cast<int>(now.size())) host->RemoveChild(host->GetLastChild());
    for (size_t i = 0; i < now.size(); i++) {
        const bool made = static_cast<int>(i) < host->GetNumChildren();
        if (made && !fresh && i < opts.size() && opts[i] == now[i]) continue;
        Rml::Element* item = made ? host->GetChild(static_cast<int>(i)) : host->AppendChild(menuDoc->CreateElement("div"));
        item->SetClassNames("cfg-item");
        if (made && !fresh && i < opts.size()) {  // only another choice in the same row: its button changes colour, nothing is made again
            Opt same = opts[i];
            same.sel = now[i].sel;
            bool alike = same.swatches.size() == now[i].swatches.size() && !same.swatches.empty();
            if (same.bar && now[i].bar) same.value = now[i].value;
            for (size_t k = 0; alike && k < same.swatches.size(); k++) same.swatches[k].on = now[i].swatches[k].on, same.swatches[k].cmd = now[i].swatches[k].cmd;
            Rml::ElementList buttons;
            if (alike && same == now[i]) item->GetElementsByTagName(buttons, "sw");
            if (alike && buttons.size() == same.swatches.size()) {
                for (size_t k = 0; k < buttons.size(); k++)
                    if (Rml::Element* b = buttons[k]->GetFirstChild()) b->SetClass("on", now[i].swatches[k].on);
                if (Rml::Element* v = now[i].bar ? item->QuerySelector(".cfg-value") : nullptr) v->SetInnerRML(Rml::StringUtilities::EncodeRml(now[i].value));
                if (Rml::Element* row = item->QuerySelector(".cfg-row")) row->SetClass("sel", now[i].sel);
                continue;
            }
        }
        item->SetInnerRML(rowRml(now[i]));
        item->RemoveAttribute("fitted");
    }
    // A word too long for its button takes two columns, so that the others stay in theirs. Known once the row was laid out, and again with another font.
    const float column = 168 * menuDoc->GetContext()->GetDensityIndependentPixelRatio();
    for (int i = 0; i < host->GetNumChildren(); i++) {
        Rml::Element* item = host->GetChild(i);
        if (!now[i].wide || item->GetAttribute<Rml::String>("fitted", "") == font) continue;
        Rml::ElementList words;
        item->GetElementsByTagName(words, "sw");
        if (!words.empty() && words[0]->GetOffsetWidth() <= 0) continue;  // made in this frame
        for (Rml::Element* w : words) if (!w->IsClassSet("seg") && w->GetFirstChild() && w->GetFirstChild()->GetTagName() == "chip") w->SetClass("two", w->GetFirstChild()->GetScrollWidth() > column - 8 + 0.5f || w->GetOffsetWidth() > column + 0.5f);
        item->SetAttribute("fitted", font);
    }
    opts = std::move(now);
    sync(menuModel, "no_opts", noOpts, opts.empty());
}

bool Screens::mainMenu() {
    Impl& m = *impl_;
    if (m.theme != "classico" || (m.page == "home" && !m.local)) return false;
    setPage("home");
    sync(m.menuModel, "local", m.local, false);
    return true;
}
void Screens::showLocal() { sync(impl_->menuModel, "local", impl_->local, true); }
static Rml::ElementList wordsOf(Rml::ElementDocument* d) {
    Rml::ElementList all;
    d->QuerySelectorAll(all, "nav.main tab");
    std::erase_if(all, [](Rml::Element* e) { return !e->IsVisible(true); });
    return all;
}
void Screens::moveWord(int by) {
    const Rml::ElementList all = wordsOf(impl_->menuDoc);
    if (all.empty()) return;
    const int n = static_cast<int>(all.size());
    const int now = static_cast<int>(std::find_if(all.begin(), all.end(), [](Rml::Element* e) { return e->IsClassSet("cur"); }) - all.begin());
    for (Rml::Element* e : all) e->SetClass("cur", false);
    all[static_cast<size_t>(now == n ? (by > 0 ? 0 : n - 1) : (now + by + n) % n)]->SetClass("cur", true);
    impl_->cue = "hover";
}
bool Screens::pressWord() {
    for (Rml::Element* e : wordsOf(impl_->menuDoc))
        if (e->IsClassSet("cur")) { impl_->cue = "page"; e->Click(); return true; }
    return false;
}

void Screens::setPage(const std::string& page) { impl_->optsFresh = 4; sync(impl_->menuModel, "page", impl_->page, page); }

void Screens::setJumps(std::vector<JumpCourse> courses, std::vector<JumpRun> runs) {
    const auto at = std::find_if(courses.begin(), courses.end(), [](const JumpCourse& j) { return j.sel; });
    sync(impl_->menuModel, "jump_now", impl_->jumpNow, at == courses.end() ? JumpCourse{} : *at);
    sync(impl_->menuModel, "jump_runs", impl_->jumpRuns, std::move(runs));
    impl_->allJumps = std::move(courses);
    impl_->filterJumps();
}

void Screens::setLeague(LeagueView v) {
    LeagueView& now = impl_->league;
    Rml::DataModelHandle& to = impl_->menuModel;
    sync(to, "lg_ladder", now.news.ladder, std::move(v.news.ladder));
    sync(to, "lg_games", now.news.games, std::move(v.news.games));
    sync(to, "lg_cups", now.news.cups, std::move(v.news.cups));
    sync(to, "lg_queues", now.news.queues, std::move(v.news.queues));
    sync(to, "lg_season", now.news.season, std::move(v.news.season));
    sync(to, "lg_open", now.news.open, bool{v.news.open});
    sync(to, "lg_mode", now.mode, std::move(v.mode));
    sync(to, "lg_region", now.region, std::move(v.region));
    sync(to, "lg_state", now.state, std::move(v.state));
    sync(to, "lg_join", now.join, std::move(v.join));
    sync(to, "lg_note", now.note, std::move(v.note));
    sync(to, "lg_step", now.step, v.step);
    sync(to, "lg_busy", now.busy, v.busy);
    sync(to, "lg_who", now.who, v.who);
    sync(to, "lg_pass", now.pass, v.pass);
    sync(to, "lg_field", now.field, v.field);
    sync(to, "lg_me", now.me, v.me);
    sync(to, "lg_rating", now.rating, v.rating);
    sync(to, "lg_home", now.home, v.home);
    sync(to, "lg_cap", now.cap, v.cap);
    sync(to, "lg_clock", now.clock, v.clock);
    sync(to, "lg_what", now.what, v.what);
    sync(to, "lg_left", now.left, v.left);
    sync(to, "lg_quick", now.quick, v.quick);
    sync(to, "lg_accepted", now.accepted, v.accepted);
    sync(to, "lg_modes", now.modes, v.modes);
    sync(to, "lg_seats", now.seats, v.seats);
    for (LeagueView::Map& p : v.pool) p.shot = impl_->shotOf(p.name);
    sync(to, "lg_pool", now.pool, v.pool);
}

void Screens::setDemos(std::vector<DemoFile> demos, bool hub) {
    impl_->allDemos = std::move(demos);
    impl_->filterDemos();
    impl_->demoHub = hub;
    impl_->menuModel.DirtyVariable("demo_hub");
    if (hub) return;
    const auto& all = impl_->allDemos;
    impl_->recent.assign(all.begin(), all.begin() + static_cast<long>(std::min<size_t>(all.size(), 4)));
    impl_->menuModel.DirtyVariable("recent");
}
void Screens::setArsenal(std::vector<WeaponSkin> skins, std::map<std::string, int> frags) {
    impl_->skins = std::move(skins);
    impl_->frags = std::move(frags);
}
void Screens::setMaps(std::vector<std::string> maps) {
    impl_->maps = std::move(maps);
    impl_->mapsFor = "-";
}
void Screens::setWatch(const WatchState& w) {
    Impl& m = *impl_;
    const auto clock = [](double s) {
        char b[24];
        std::snprintf(b, sizeof b, "%d:%02d", static_cast<int>(s) / 60, static_cast<int>(s) % 60);
        return std::string(b);
    };
    char speed[24];
    std::snprintf(speed, sizeof speed, "%gx", w.speed);
    WatchView v{w.live || w.demo, w.live, w.demo, w.automatic, w.free, w.paused, w.title, clock(w.time), clock(w.length), speed, w.canSplit, w.views, w.director, w.views > 1 ? w.split : "", w.hud, w.heat, w.xray, w.map3d};
    std::vector<Piece2> pieces;
    for (const auto& [id, name] : {std::pair{"score", "Score"}, {"clock", "Clock"}, {"feed", "Kills"}, {"team", "Teams"}, {"stats", "Health"}, {"weapons", "Weapons"}, {"ammo", "Ammo"}, {"powerup", "Powerups"}, {"pov", "Name"}, {"map", "Map"}})
        pieces.push_back({m.t(name), std::string("viewer_hud ") + id, w.hudOff.find(std::string(" ") + id + " ") == std::string::npos});
    sync(m.menuModel, "hud_pieces", m.hudPieces, pieces);
    std::vector<Segment> line;
    for (int k = 0; w.demo && w.length > 0 && k < 40; k++) line.push_back({"demo_jump " + std::to_string(static_cast<int>(w.length * k / 40)), w.time >= w.length * k / 40});
    sync(m.menuModel, "watch", m.watch, v);
    sync(m.menuModel, "watch_players", m.watchPlayers, w.players);
    std::vector<Moment> moments;
    if (w.moments && !line.empty()) {
        std::vector<int> count(line.size());
        for (const DemoDeath& d : w.moments->deaths) count[std::min(static_cast<size_t>(std::max(d.time, 0.0) / w.length * static_cast<double>(line.size())), line.size() - 1)]++;
        const int most = std::max(1, *std::max_element(count.begin(), count.end()));
        for (size_t k = 0; k < line.size(); k++) line[k].high = std::to_string(4 + 34 * count[k] / most) + "dp";
        for (const DemoMoment& e : w.moments->moments) {
            char left[24];
            std::snprintf(left, sizeof left, "%.2f%%", std::clamp(e.time / w.length, 0.0, 1.0) * 100);
            const char* name = e.kind == 'q' ? "Quad" : e.kind == 'p' ? "Pentagram" : e.kind == 'r' ? "Ring" : e.kind == 'm' ? "Mark" : "";
            std::string what = m.t(name);
            if (e.frags) what += (what.empty() ? "" : ", ") + std::to_string(e.frags) + " " + m.t(e.frags == 1 ? "frag" : "frags");
            moments.push_back({"demo_jump_moment " + std::to_string(moments.size()), clock(e.time), std::string(1, e.kind), e.who, what, left, w.time >= e.time});
        }
    }
    sync(m.menuModel, "segments", m.segments, line);
    std::vector<Moment> events;
    std::vector<Moment> ticks;
    if (w.moments && !line.empty())
        for (const DemoTaken& t : w.moments->taken) {
            const ItemKind& item = kItemKinds[t.item];
            const std::string key = item.key;
            char left[24];
            std::snprintf(left, sizeof left, "%.2f%%", std::clamp(t.time / w.length, 0.0, 1.0) * 100);
            const char* name = key == "ra" ? "Red armour" : key == "ya" ? "Yellow armour" : key == "ga" ? "Green armour" : key == "mh" ? "Mega health" : key == "rl" ? "Rocket launcher" : "Lightning gun";
            Moment e{"demo_jump " + std::to_string(std::max(0, static_cast<int>(t.time) - 3)), clock(t.time), "i-" + key, t.who, m.t(name), left, w.time >= t.time};
            if (key == "ra" || key == "mh") ticks.push_back(e);
            if (m.eventKind == "items") events.push_back(std::move(e));
        }
    sync(m.menuModel, "item_ticks", m.itemTicks, ticks);
    if (m.eventKind == "items") {}
    else if (m.eventKind.empty()) events = moments;
    else if (w.moments && !line.empty()) {
        std::string me;
        for (const WatchState::Player& p : w.players) if (p.on) me = p.name;
        for (size_t k = 0; k < w.moments->deaths.size(); k++) {
            const auto& [time, how] = w.moments->deaths[k];
            if (m.eventKind == "mine" && (me.empty() || (how.killer != me && how.victim != me))) continue;
            std::string gun = how.weapon;
            if (gun.size() < 4 && gun != "axe") for (char& ch : gun) if (ch >= 'a' && ch <= 'z') ch = static_cast<char>(ch - 32);
            const std::string whom = how.killer.empty() || how.suicide ? "" : how.victim.empty() ? m.t("teammate") : how.victim;
            events.push_back({"demo_jump_kill " + std::to_string(k), clock(time), m.eventKind == "mine" && how.killer != me ? "p" : "k",
                              how.killer.empty() ? how.victim : how.killer, gun + (gun.empty() || whom.empty() ? "" : "  ") + whom, "", w.time >= time});
        }
    }
    sync(m.menuModel, "moments", m.moments, moments);
    sync(m.menuModel, "events", m.events, events);
}
void Screens::moveDemo(int by) {
    Impl& m = *impl_;
    if (m.demos.empty()) return;
    int at = 0;
    for (size_t i = 0; i < m.demos.size(); i++)
        if (m.demos[i].sel) at = static_cast<int>(i);
    m.demoSel = m.demos[std::clamp(at + by, 0, static_cast<int>(m.demos.size()) - 1)].path;
    m.filterDemos();
    m.ui->context().Update();
    if (Rml::Element* e = m.menuDoc->QuerySelector(".dm-list card.sel")) e->ScrollIntoView(Rml::ScrollIntoViewOptions(Rml::ScrollAlignment::Nearest));
}
const std::string& Screens::selectedDemo() const {
    static const std::string none;
    for (const DemoFile& d : impl_->demos)
        if (d.sel) return d.path;
    return none;
}

std::string Screens::takeChosen() { return std::exchange(impl_->chosen, {}); }
std::string Screens::takeCommand() { return std::exchange(impl_->command, {}); }
void Screens::search(const std::string& typed) {
    std::string& q = impl_->typed();
    if (q.size() + typed.size() > 64) return;
    q += typed;
    impl_->typedChanged();
}
bool Screens::searchBack(bool all) {
    std::string& q = impl_->typed();
    if (all && impl_->page == "settings" && !impl_->cfgNaming.empty()) { impl_->nameConfig(""); return true; }
    if (q.empty()) return false;
    if (all) q.clear();
    else popUtf8(q);
    impl_->typedChanged();
    return true;
}
bool Screens::optionsShown() const {
    Rml::Element* host = impl_->menuDoc->GetElementById("cfg-rows");
    if (!host || host->GetNumChildren() != static_cast<int>(impl_->opts.size()) || impl_->opts.empty()) return false;
    bool straight = true;
    for (size_t i = 0; i < impl_->opts.size(); i++) {
        const Opt& o = impl_->opts[i];
        Rml::Element* row = host->GetChild(static_cast<int>(i));
        Rml::ElementList all;
        if (o.wide) row->GetElementsByTagName(all, "chip");  // the words of every row stand in the same columns, 168dp apart
        const float column = 168 * host->GetContext()->GetDensityIndependentPixelRatio();
        for (Rml::Element* c : all) {
            const float at = (c->GetAbsoluteLeft() - c->GetParentNode()->GetParentNode()->GetAbsoluteLeft()) / column - 8 / 168.f;
            if (std::abs(at - std::round(at)) * column > 1.5f || c->GetScrollWidth() > c->GetClientWidth() + 1) std::printf("qwnext: out of its column: %s: %s\n", o.label.c_str(), c->GetInnerRML().c_str()), straight = false;
        }
        all.clear();
        row->GetElementsByTagName(all, turns(o) ? "button" : "sw");
        if (all.size() != (turns(o) ? 2 : o.swatches.size())) return false;
        const Rml::Element* v = row->QuerySelector(".cfg-value, .toggle, .cfg-edit");
        if (turns(o)) {
            if (!v || v->GetInnerRML() != Rml::StringUtilities::EncodeRml(turnText(o))) return false;
        } else if (v ? v->GetInnerRML() != Rml::StringUtilities::EncodeRml(o.value) : !o.value.empty()) return false;
    }
    return straight;
}
void Screens::moveOption(int by) {
    Impl& m = *impl_;
    if (m.opts.empty()) return;
    int at = by > 0 ? -1 : 0;
    for (size_t i = 0; i < m.opts.size(); i++)
        if (m.opts[i].sel) at = static_cast<int>(i);
    const Opt& o = m.opts[std::clamp(at + by, 0, static_cast<int>(m.opts.size()) - 1)];
    m.optSel = o.cmd + o.label;
    m.scrollToOpt = true;
    m.optsFresh = 4;
}
std::string Screens::optionLine(int dir) const {
    for (const Opt& o : impl_->opts) {
        if (!o.sel) continue;
        const int n = static_cast<int>(o.swatches.size());
        if (o.bar) {  // full up to where it is, and it stops at both ends
            int at = 0;
            for (int i = 1; i < n; i++) if (o.swatches[i].on) at = i;
            return o.swatches[std::clamp(at + dir, 0, n - 1)].cmd;
        }
        for (int i = 0; i < n; i++)
            if (o.swatches[i].on) return o.swatches[(i + dir + n) % n].cmd;
        return n ? o.swatches[0].cmd : dir < 0 && !o.dec.empty() ? o.dec : o.inc;
    }
    return {};
}
void Screens::moveServer(int by) {
    Impl& m = *impl_;
    const std::vector<Card>& list = m.view == "cards" ? m.tiles : m.cards;
    const int rows = static_cast<int>(std::count_if(list.begin(), list.end(), [](const Card& c) { return !c.addr.empty(); }));
    if (!rows) return;
    int at = 0;
    for (size_t i = 0; i < list.size(); i++)
        if (list[i].sel) at = static_cast<int>(i);
    m.selected = list[std::clamp(at + by, 0, rows - 1)].addr;
    m.scrollToSel = true;
}
const std::string& Screens::selectedServer() const { return impl_->sel.addr; }
std::string Screens::hint(const std::string& command) const { const char* h = optionHint(command); return h ? impl_->t(h) : std::string(); }
std::string Screens::translated(const std::string& english) const { return impl_->t(english); }
void Screens::setDisplay(Display d) { impl_->display = std::move(d); }
void Screens::setCapture(const std::string& command) { impl_->capture = command; }

void Screens::dropPicture(const std::string& name) { impl_->dropped.push_back("wad:" + name); }

void Screens::showViewer(bool on) {
    Rml::ElementDocument* d = impl_->viewerDoc;
    if (on && !d->IsVisible()) d->Show(Rml::ModalFlag::None, Rml::FocusFlag::None);
    if (!on && d->IsVisible()) d->Hide();
}

void Screens::showHudEdit(const HudEditPage* p) {
    Impl& m = *impl_;
    if (!p) { if (m.editDoc->IsVisible()) m.editDoc->Hide(); return; }
    if (!m.editDoc->IsVisible()) m.editDoc->Show(Rml::ModalFlag::None, Rml::FocusFlag::None);
    std::vector<HudEditPage::Piece> pieces = p->pieces;
    for (auto& x : pieces) x.name = m.t(x.name), x.head = m.t(x.head), x.about = m.t(x.about);
    sync(m.menuModel, "he_pieces", m.editPieces, pieces);
    Impl::Edit e{m.t(p->name), p->size, p->back == "0%" ? m.t("None") : p->back, p->round == "0" ? m.t("No") : p->round, p->clear, p->look, "0px", "0px", p->undo, p->redo, p->starts, p->left, p->busy};
    // The tools go beside the piece: over it, else under it, and never under the other two panels.
    Rml::Context& ctx = m.ui->context();
    const float dp = ctx.GetDensityIndependentPixelRatio(), w = static_cast<float>(ctx.GetDimensions().x), h = static_cast<float>(ctx.GetDimensions().y), tw = 472 * dp, th = 170 * dp, room = 14 * dp;
    const float from = p->left ? 310 * dp : room, to = w - tw - (p->left ? room : 310 * dp), top = (p->starts ? 145 : 105) * dp;
    const float x = std::clamp(p->x + p->w / 2 - tw / 2, from, std::max(from, to));
    float y = p->y - th - room;
    if (y < top) y = p->y + p->h + room;
    y = std::clamp(y, top, std::max(top, h - th - room));
    e.x = std::to_string(static_cast<int>(x)) + "px", e.y = std::to_string(static_cast<int>(y)) + "px";
    sync(m.menuModel, "he", m.edit, e);
}

bool Screens::overHudEdit(float x, float y) {
    Rml::Context& ctx = impl_->ui->context();
    ctx.ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0);
    const Rml::Element* e = ctx.GetHoverElement();
    return impl_->editDoc->IsVisible() && e && e != impl_->editDoc && e->GetOwnerDocument() == impl_->editDoc;
}

bool Screens::overViewer(float x, float y) {
    Rml::Context& ctx = impl_->ui->context();
    ctx.ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0);
    const Rml::Element* e = ctx.GetHoverElement();
    return impl_->viewerDoc->IsVisible() && e && e != impl_->viewerDoc && e->GetOwnerDocument() == impl_->viewerDoc;
}

namespace {
Rml::Element* pressable(Rml::Element* e) {  // what answers a click: the documents say it, and the settings' rows name their controls
    while (e && !e->HasAttribute("data-event-click") && !e->HasAttribute("n")) e = e->GetParentNode();
    return e;
}
}  // namespace

bool Screens::overButton() const { return impl_->under && impl_->menuDoc->IsVisible(); }
int Screens::color() const { return impl_->ui->color(); }
std::string Screens::takeCue() { return std::exchange(impl_->cue, {}); }

void Screens::hover(float x, float y) {
    Rml::Context& ctx = impl_->ui->context();
    ctx.ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0);
    if (const void* now = impl_->menuDoc->IsVisible() ? pressable(ctx.GetHoverElement()) : nullptr; now != impl_->under) {
        impl_->under = now;
        if (now && impl_->cue.empty()) impl_->cue = "hover";
    }
    impl_->aimedAt = std::chrono::steady_clock::now();
    impl_->aiming = false;
    for (Rml::Element* e = ctx.GetHoverElement(); e && !impl_->aiming; e = e->GetParentNode())
        impl_->aiming = e->GetTagName() == "card" || e->IsClassSet("sv-side") || e->GetId() == "sv-quick";
}

void Screens::button(float x, float y, bool down) {
    Rml::Context& ctx = impl_->ui->context();
    ctx.ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0);
    if (down) ctx.ProcessMouseButtonDown(0, 0);
    else ctx.ProcessMouseButtonUp(0, 0);
}

void Screens::wheel(float dy) { impl_->ui->context().ProcessMouseWheel(-dy, 0); }

void Screens::release() { impl_->rowClick.held.clear(); }

Menu::Action Screens::click(float x, float y) {
    Rml::Context& ctx = impl_->ui->context();
    impl_->pending = Menu::Action::None;
    impl_->chosen.clear();
    ctx.ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0);
    if (const Rml::Element* e = impl_->menuDoc->IsVisible() ? pressable(ctx.GetHoverElement()) : nullptr) impl_->cue = e->GetTagName() == "tab" ? "page" : "click";  // before the click: it may take the element away
    ctx.ProcessMouseButtonDown(0, 0);
    ctx.ProcessMouseButtonUp(0, 0);
    return impl_->pending;
}

namespace {
bool centre(Rml::Element* e, float& x, float& y) {
    if (!e || !e->IsVisible(true)) return false;
    const Rml::Vector2f p = e->GetAbsoluteOffset(Rml::BoxArea::Border);
    const Rml::Vector2f sz = e->GetBox().GetSize(Rml::BoxArea::Border);
    x = p.x + sz.x / 2;
    y = p.y + sz.y / 2;
    return true;
}
}  // namespace

bool Screens::logoBox(float& x, float& y, float& side) const {
    if (!impl_->menuDoc->IsVisible() || impl_->artVisible || !impl_->updState.empty()) return false;
    Rml::Element* e = impl_->menuDoc->GetElementById("brand");
    if (!e) e = impl_->menuDoc->GetElementById("logo");
    if (!e || !e->IsVisible(true)) return false;
    const Rml::Vector2f p = e->GetAbsoluteOffset(Rml::BoxArea::Content), size = e->GetBox().GetSize(Rml::BoxArea::Content);
    constexpr float kAspect = 1010.0f / 205;  // of logo.png and logo-next.png
    side = std::min(size.y, size.x / kAspect);
    x = p.x + (size.x - side * kAspect) / 2, y = p.y + (size.y - side) / 2;
    return side > 8;
}

void Screens::setLogoModel(bool on) { sync(impl_->menuModel, "logo_model", impl_->logoModel, on); }

bool Screens::figureBox(float& x, float& y, float& w, float& h) const {
    if (impl_->artVisible || !impl_->updState.empty()) return false;
    Rml::Element* e = impl_->menuDoc->IsVisible() ? impl_->menuDoc->GetElementById("hm-figure") : nullptr;
    if (!e || !e->IsVisible(true)) return false;
    const Rml::Vector2f p = e->GetAbsoluteOffset(Rml::BoxArea::Content), size = e->GetBox().GetSize(Rml::BoxArea::Content);
    x = p.x, y = p.y, w = size.x, h = size.y;
    return w > 1 && h > 1;
}

bool Screens::buttonCentre(Menu::Action a, float& x, float& y) {
    return impl_->menuDoc->IsVisible() && centre(impl_->menuDoc->GetElementById(actionId(a)), x, y);
}

bool Screens::firstCentre(const char* tag, float& x, float& y) {
    if (!impl_->menuDoc->IsVisible()) return false;
    Rml::ElementList all;  // the first one shown: hidden pages may hold the same tag
    impl_->menuDoc->QuerySelectorAll(all, tag);
    return std::any_of(all.begin(), all.end(), [&](Rml::Element* e) { return centre(e, x, y); });
}

}  // namespace qw
