// What the settings offer: every row, where it goes and its one line of help. The C++ client has the same in ui/screens.cpp.
use super::rows::{
    MOST_PICTURES, Maker, Opt, Swatch, css, first, fps_step, g, quake_colors, set_name, sig,
    team_colors,
};
use qwcore::{
    client::{
        arsenal::{frags_for, player_level},
        number::number_of,
        pacing::{smooth_fps, variable_fps},
        scene::bolt_alpha,
        settings::{RULESETS, Settings, bob_text},
    },
    proto::plain_name,
    ui::tint::MENU_BLUE,
};

/// One line under a row, where the name does not say enough.
#[rustfmt::skip]
pub(super) fn hint(cmd: &str) -> &'static str {
    match cmd {
        "cl_predict_sound" => "Your own jump and landing are heard at once, without waiting for the server.",
        "cl_predict_knockback" => "Your own rockets push you at once, without waiting for the server.",
        "cl_predict_teleport" => "You come out of a teleporter at once, without waiting for the server.",
        "cl_predict_hook" => "The grappling hook answers at once (servers that have it).",
        "cl_predict_players" => "Other players are shown where they should be now, not where the last packet left them.",
        "_cl_predict_lerp_time" => "How long a corrected position takes to settle. Longer is smoother, shorter is truer.",
        "teamcolor" => "Sets shirt and pants colors for teammates on your screen.",
        "enemycolor" => "Sets shirt and pants colors for opponents on your screen.",
        "r_teamskincolor" => "Paints the whole teammate model one color. The server can forbid it.",
        "r_enemyskincolor" => "Paints the whole opponent model one color. The server can forbid it.",
        "r_fullbrightskins" => "Players shine in the dark. A server may limit it.",
        "r_skincolormode" => "How the single color covers the skin of the players above.",
        "teamforceskins" => "Each teammate wears a skin of their own, so you can tell who is who.",
        "enemyforceskins" => "Each opponent wears a skin of their own, so you can tell who is who.",
        "teamskin" => "The skin file that all your teammates wear on your screen.",
        "enemyskin" => "The skin file that all your opponents wear on your screen.",
        "noskins" => "Off: everybody wears the model's own skin.",
        "v_contentblend" => "How strongly the view takes the color of the water, slime or lava you are in.",
        "vid_displayfrequency" => "How many times a second the monitor draws, in fullscreen. The highest is the best for playing.",
        "fx_size" => "Smaller particles hide less of the opponent.",
        "fx_time" => "Shorter ones leave the view clear sooner.",
        "r_drawviewmodel" => "The weapon you hold, at the bottom of the screen.",
        "r_shaftglow" => "The light around the bolt. Less of it leaves the view clearer.",
        "cl_rollangle" => "The view tilts a little to the side you move to.",
        "v_kicktime" => "The view shakes for a moment when you are hit.",
        "v_damagecshift" => "The red on the screen when you are hit.",
        "cl_bonusflash" => "The yellow blink when you take an item.",
        "v_gunkick" => "The view jumps back a little with each shot.",
        "cl_deadbodyfilter" => "Hide the dead, so that they are not taken for the living.",
        "cl_backpackfilter" => "Hide the packs that the dead leave behind.",
        "cl_gibfilter" => "Hide the pieces of whoever blew up.",
        "cl_muzzleflash" => "The light of each shot.",
        "r_dynamic" => "Rockets, explosions and shots light up the walls near them.",
        "fx_alpha" => "Every effect of ours, fainter or as it was made.",
        "fx_explosions_alpha" => "How much an explosion hides of what is behind it.",
        "gl_simpleitems" => "Flat pictures are easy to tell apart from far. Those of nQuake are the ones of ezQuake's simple items.",
        "gl_polyblend" => "All the colors that cover the screen: hits, items, powerups, water.",
        "cl_bob" => "The view goes up and down with each step.",
        "scr_autoid" => "Name, life, armor and weapon over players, when you watch or see a demo.",
        "scr_damage_floating" => "The damage you did jumps off whoever you hit (servers that tell it).",
        "scr_damage_hitbeep" => "A short beep at each hit (servers that tell it).",
        "r_tracker_streaks" => "Shows who frags several times without dying.",
        "show_speed" => "Your speed in Quake units a second. Running is 320.",
        "cl_smartjump" => "Under water, the jump key also swims up.",
        "m_accel" => "Off: the same hand movement always turns the same.",
        "mouse_test" => "Move the mouse in quick circles for five seconds: how many reports a second really arrive, and whether some are missing.",
        "m_hz" => "The rate your mouse is set to. The mouse's own program sets it, no game can; with it chosen here, the test tells you when less arrives.",
        "cl_weaponhide_axe" => "What you hold after firing: whoever kills you gets less in your pack.",
        "r_viewpreselgun" => "The weapon in hand changes when you choose it, not when you fire.",
        "s_ambientlevel" => "The wind under the open sky and the water near a pool, as loud as the map says for the place you are in.",
        "cl_staticsounds" => "The hum of the map: torches, water, machines.",
        "cl_confirmquit" => "Asks before it closes the game.",
        "con_timestamps" => "The time of day before each message.",
        "sys_inactivesleep" => "Uses less of the PC while you are in another window.",
        "match_auto_record" => "A demo of each match, saved by itself in qwnext/demos.",
        "match_auto_sshot" => "A picture of the scoreboard at the end of each match.",
        "r_newart_items" => "Armor, health, ammo and powerups on the map.",
        "r_playermodel" => "Any player.mdl you have: put it in qwnext/progs/players under a name of your choice.",
        "hud_preset" => "A whole HUD in one click. Yours is kept: My own brings it back.",
        "hud_pictures" => "Numbers, faces and weapons of this HUD.",
        "tp_loc_color" => "In team messages the place wears the color of its item: red armour, quad, water.",
        "cl_nopred" => "Your view answers the keys at once. Off: only after your ping.",
        "cl_predict_half" => "Half: they overshoot less when they turn, but your aim must lead them.",
        "cl_predict_scale" => "Players who stand or start to move tremble less.",
        "cl_predict_lerp" => "What happens when a player was not where we guessed. Off: a jump to the right place.",
        "cl_nopred_weapon" => "Shots show at once instead of after your ping. Off turns off all of the weapon rows below.",
        "cl_predict_weaponsound" => "With antilag 1: only on servers that make up for your ping (sv_antilag 1).",
        "cl_predict_projectiles" => "With antilag 1: only on servers that make up for your ping (sv_antilag 1).",
        "cl_predict_beam" => "Your own lightning follows the crosshair without delay.",
        "cl_predict_explosions" => "Your rocket explodes on a wall without waiting for the server.",
        "cl_predict_smoothview" => "How slowly your view goes to the right place after a hit or a lost packet.",
        "cl_predict_buffer" => "More: fewer wrong guesses, later shots.",
        "cl_predict_legacy" => "For high pings: shows shots only as early as the server can make up for.",
        "cl_csqc" => "The module of KTX servers. Takes effect when you join again.",
        "cl_pext_ezcsqc" => "For antilag 1 servers without a module. Takes effect when you join again.",
        "spectator" => "Used by connect and the Home page. In the server list, Play and Watch decide.",
        "ruleset" => "ezQuake's. Limits effects and models while you play. Changes only outside a server.",
        "gl_consolefont" => "The letters of the console, the chat and the HUD. Off: the text font. More of them go in qw/textures/charsets.",
        "video_test" => "Tries the qualities above on a map, from the prettiest down, and stays with the first that runs smoothly here.",
        "r_newart" => "Map, weapons, items and players together.",
        "cfg_reset" => "Back to the defaults: keys, HUD, video, sound. Only your name stays.",
        "vsync" => "On avoids tearing, but adds mouse delay.",
        "vid_width" => "In fullscreen only.",
        "scr_netwarning" => "How long it has been silent, and when the game gives up (cl_timeout).",
        "r_netgraph" => "Ping of each answer of the server, what was skipped or held back, and what it means. Only while connected.",
        "cl_delay_packet_target" => "Raises your ping to this one, to play even with someone far away. The others are told, and it cannot change during a match.",
        "cl_c2sdupe" => "Every packet already carries your last three moves. On a line that loses packets, copies help a little more, for more upload.",
        "cl_autoshownick" => "The server writes who it is, on servers that have shownick (KTX).",
        "sys_highpriority" => "High helps when other programs are busy.",
        "sys_disablewinkeys" => "Pressed by accident it would leave the match. In the menu it always works.",
        "cl_socd" => "Anything but Stop helps to strafe: the others are told in the chat, and it cannot change during a match.",
        "cl_steadysend" => "With an FPS limit, your moves leave every 13 ms, not only when a frame is drawn.",
        "fps_match" => "Rates where the 77 steps a second of QuakeWorld and your monitor fall together. Pick one that your PC always reaches. The last one is for monitors with G-Sync or FreeSync turned on.",
        "r_lowlatency" => "Shortens the delay from the mouse to the screen, on any card. On does not lower the FPS in our tests. Maximum has the least delay and costs up to half of them when nothing limits them.",
        "renderscale" => "Below 100%: drawn smaller and enlarged by FSR, for older cards. Above: drawn larger, for a low resolution at a high refresh rate. HUD always sharp.",
        "r_fsr" => "FSR 1 sharpens the enlargement when the 3D resolution is below 100%. FSR 2 builds each picture from several frames: fewer jagged edges, at 100% too, for more work of the card. It takes the place of MSAA and FXAA.",
        "vid_framebuffer_fxaa" => "Much lighter than MSAA, a little softer. The HUD stays sharp.",
        "r_shadows" => "Soft and round, they show how high somebody is jumping.",
        "gl_coronas" => "A halo in front of the lamps in the walls and ceilings of the map.",
        "r_refraction" => "See-through water bends what lies under it, foams along the walls, and mirrors the room. Needs a water opacity below 100%.",
        "gl_caustics" => "The net of light that waves draw on walls and floors under water and slime.",
        "gl_powerupshells" => "A bright line around whoever carries them: blue, red, or purple for both.",
        "r_msaa" => "Smooths edges. High values cost fps.",
        "gl_texturemode" => "Smooth blends the dots of a texture up close; square shows each one.",
        "gl_modulate" => "Only walls and floors, lamps included. Gamma and contrast change everything.",
        "r_fx_fog" => "Things far away fade into a color. It hides distant players: off for a match.",
        "gl_loadlitfiles" => "Lamps, lava and slime light the walls in their own colors, in maps that come with them or have a .lit file beside.",
        "gl_lumatextures" => "Lamps, screens and gun lights keep their own light in the dark. Off, they are lit like the rest.",
        "gl_smoothmodels" => "The light on weapons, items and players comes from above and one side, so their shape shows. Even: every side the same.",
        "gl_playermip" => "Players in plainer colors stand out more. At the last step each one is almost a single color per part of the body.",
        "gl_miptexlevel" => "Less detail on walls and floors makes players easier to see. Shows most with Quake's own textures.",
        "r_anisotropy" => "Keeps floors and walls sharp far away. Costs almost no fps.",
        "cfg_load" => "One click puts all of it in use: keys, mouse, HUD, graphics. The files are in the folder qwnext/configs.",
        "cfg_import" => "Pick your config.cfg. What QWNext knows is brought over; the file itself is not touched.",
        "cfg_save" => "Type a name after cfg_save and press Enter. It shows in the list above.",
        "cfg_reset undo" => "Brings back what you had before the last load, import or reset.",
        "cl_multiview" => "Watch two or four players at once. Works where the server recorded everyone: .mvd demos and QTV.",
        "hud_teamholdbar_show" => "In demos and QTV, with the broadcast HUD or ezQuake's: a place is of the team that passed there last, for ten seconds. In a duel, of the player.",
        "con_funchars_mode" => "g r y b w: colored lights. Numbers: yellow. Also brackets, bars and arrows. For messages, in the console.",
        "cl_sayfilter_sendboth" => "Each teammate reads the one that their ezQuake filter asks for. Two messages count twice for the server's flood limit.",
        "cl_hudswap" => "With the steel plates and the League style. The ezQuake elements go anywhere with the editor.",
        "cfg_folder" => "In the user folder they stay when the game is deleted, and every QWNext of this user has the same ones. All of them are copied; what was there stays as .old.",
        "gl_flashblend" => "The ball needs QWNext's own effects.",
        "r_bloom_tonemap" => "Needs Bloom.",
        "demo_mvdz" => "Keeps demos of the hub and of QWLeague as .mvdz: nothing is lost, and they play the same. Other programs may not open them yet; demo_unpack NAME brings the .mvd back.",
        "mvd_status" => "Armors, mega healths, rocket launchers and lightning guns, deaths, and how long and how good their lives were. For .mvd demos.",
        "freelook" => "Walking: the mouse only turns; pushing it forward or back walks, as in the first years of Quake.",
        "cl_mvinset" => "Small windows: one player fills the screen and the others stay in a corner over it. Four players side by side are four quarters.",
        "demo_getmaps" => "When you open a demo of a map that you do not have, it comes from maps.quakeworld.nu and the demo starts.",
        "demo_capture_fps" => "Record video, in the buttons over a demo, or demo_capture start: an AVI in qwnext/capture, no frame lost however slow. Esc stops.",
        "viewer_follow" => "Entering a server to watch: behind a player at once, with their HUD, or with the camera free as in ezQuake. Attack changes between the two.",
        "viewer_keys" => "Your binds rest while a broadcast is on screen, and the keys below control it. They come back when you play. The free camera still flies with your keys.",
        "viewer_panel" => "Time line, split screen, cameras and pieces of the screen, as buttons over the game while you watch.",
        "gl_spec_xray" => "Watching a demo or QTV: players behind walls show in the color of their shirt.",
        "viewer_heat" => "Over the small map of a demo: where the player on camera, their team or everyone was during the whole match.",
        "viewer_map" => "The map in the corner of the broadcast HUD: who is where, where they look, and which items are up.",
        "hud_broadcast" => "The screen made for viewers: score, clock, both teams and the player on camera. For games opened on the Broadcast page; Watch in Servers keeps your own HUD.",
        "hud_team" => "While you play, only if the server sends it (KTX, team overlay). In demos and as a spectator of all, always. ezQuake's list needs the HUD style of ezQuake elements.",
        "cl_maxfps" => "No limit gives the lowest delay; a limit keeps the PC cooler.",
        "r_texturecache" => "Keeps a copy of the new textures as the card reads them: maps open sooner and take less video memory. Up to 4 GB of disk.",
        "gl_max_size" => "Largest side of a texture. 1024 takes less than half of the video memory; a small card never gets more than it holds.",
        "r_newart_world" => "Switches between the new QWNext art and the original Quake art.",
        "r_sky3d" => "Clouds with volume, in the colors of the map's sky.",
        "cl_weaponpreselect" => "With the shot: the key only chooses, and the weapon comes when you fire. Dying before that drops the smaller one.",
        "cl_weaponhide" => "The shotgun or the axe comes back by itself, so a death does not drop your rocket launcher.",
        "ignore_flood" => "Hides a line that somebody repeats within ignore_flood_duration seconds.",
        "cl_fakename" => "A short name that only your team reads before what you write. To go back to your own: cl_fakename \"\"",
        "w_switch" => "The server does it, for weapons on the floor and in backpacks. Off, you choose with the keys.",
        "allow_scripts" => "Keys and scripts that turn the view by themselves. Simple ones: no quick turns. Off: no quick looking up and down either.",
        "rate" => "For a slow connection. Each server has its own limit too.",
        "cl_nolerp" => "As it arrives shows each packet raw, in steps. Filled in moves smoothly from one to the next.",
        "cl_rollspeed" => "The speed to the side at which the view leans all the way.",
        "scr_viewsize" => "Elements placed on the bar or above it go along. In the console: sizeup and sizedown.",
        "scr_coloredtext" => "Off, colored messages come in plain letters.",
        "msg_filter" => "Your own lines are always shown, and so is what the server says.",
        "s_desiredsamples" => "Takes effect at once, and the console says the delay you got. If the sound crackles, choose a later one.",
        "s_khz" => "The same as the sound card saves it a conversion. Takes effect at once.",
        "mvd_autotrack_lockteam" => "The automatic camera changes player only inside the team you are watching.",
        "log_readable" => "Plain text opens well in any program.",
        "cl_r2g" => "Only the drawing changes: it flies and hits as a rocket.",
        "exec" => "Type the name of the file and press Enter. It is looked for in qwnext/configs, qwnext, qw and id1.",
        "vid_flashonactivity" => "While you are in another program: somebody wrote, or your match began.",
        "texturepack" => "Put each set in its own folder: qwnext/textures/packs/MAP/NAME, or packs/all/NAME for every map. What a set lacks comes from the choice above.",
        "r_skyname" => "A sky of pictures in place of clouds. More of them go in qwnext/env, six files each: NAMErt, NAMEbk, NAMElf, NAMEft, NAMEup and NAMEdn.",
        "cl_sayfilter_coloredtext" => "Some servers and older clients show the color codes as letters.",
        "cfg_autosave" => "Only when I ask: a bar in Settings offers Save or Undo. What was not saved when you quit stays in unsaved.cfg (cfg_load unsaved).",
        "cfg_backup" => "qwnext.cfg.bak, beside your settings: as they were when the game opened, at most once a day.",
        "vid_vulkan_device" => "For a computer with two cards. The other one takes over the next time QWNext opens.",
        "race_save" => "Every run that gets to the end is saved with its time. The console command races lists them.",
        "race_guide" => "In a speed jump run, a green line on the floor shows the way of the best run, with an arrow where it jumped.",
        "race_speeds" => "In a speed jump run, a list at the right: each jump, what it gained and your record at the same jump.",
        "cl_savehistory" => "The arrow keys of the console bring back what you typed the last time you played. Lines with a password are never kept.",
        "sys_disable_alt_enter" => "Turn off if you press Alt and Enter while you play.",
        "cl_window_caption" => "The name of the window says the map and how many play.",
        "cl_fakeshaft" => "The server says where the bolt is a few times a second. Following your crosshair looks right as you turn.",
        "qtv_buffertime" => "Watching over QTV: seconds kept in hand, so that a slow moment of the network does not stop the picture.",
        "demo_autoplay" => "Five seconds after the final score. The commands demo_next and demo_prev change demo at any time.",
        "scr_scoreboard_afk" => "In the scoreboard: (chat) has the console, the menu or a message open, (afk) is in another window.",
        "r_shaftlook" => "The bolt itself. Ours is thin and covers less of the target.",
        "menu_player_weapon" => "What your player holds on the Home page, with the skin chosen in Weapons.",
        "menu_player_ours" => "Which of our Rangers stands on this page. Remaster is the closest to Quake's own. It changes nothing in the game.",
        "menu_sounds" => "Buttons, pages, a match found and the moment you enter a game.",
        "menu_color" => "Of the buttons and of what is chosen, in every theme. Pick one or mix yours below.",
        "menu_pointer" => "The shard of our Q, in the color of the menu. It lights up over what can be clicked, and a ring shows where you clicked.",
        "menu_textsize" => "Small letters change most and titles least, so everything keeps its place.",
        "scr_textsize" => "Chat, server messages and the words in the middle of the screen, in the font or the charset you use. The rest of the HUD stays as it is.",
        "con_textsize" => "Only the letters: the console keeps its height.",
        "menu_sparks" => "Behind your player, on the first page of the menu.",
        "menu_logo" => "The Q of the logo is our Quad: it turns, stands still, or is a flat drawing.",
        "menu_league" => "The page of qwleague.com: its ladder, its matches with their demos, your account and its queue.",
        "share" => "Graphics card, processor, memory, system, resolution, graphics, map and fps. No name, no server, no config. It helps us make the game faster.",
        "share_forget" => "Deletes it from our service and sends nothing more.",
        "league_alert" => "With a sound, over whatever you are doing: a match not accepted in time counts against you.",
        "menu_player" => "Your player on the Home page, in your colors and skin, with your name. He can look at the mouse, turn around, or stand still.",
        "cl_chatstatus" => "The same mark beside your own name, on the screens of the others.",
        "cl_floodprot" => "Servers silence whoever writes too much. This stops the message before it goes and says how long to wait (4 in 4 seconds: cl_fp_messages, cl_fp_persecond).",
        "cl_update" => "Looks for a new version when the client opens. Never during a game; your settings, maps and art stay as they are.",
        "r_fastsky" => "One flat color, no clouds.",
        "r_fastturb" => "Water, lava and slime in one flat color, no waves.",
        "gl_outline_use_player_color" => "With outlines on models: each player and the weapon in hand get a line in the color of the shirt.",
        "tp_tooksilent" => "A message that says what you took ($took) is not sent when you took nothing lately.",
        "tp_pointsilent" => "A message that says what you point at ($point) is not sent when there is nothing there.",
        "cl_onload" => "The first thing on screen when the client opens without a server or a demo.",
        "gl_outline" => "Dark lines around players and items, and along the edges of the map.",
        "r_drawflat" => "The map in flat colors: everything, only floors and ceilings, or only walls.",
        "r_floorcolor" => "With \"Without textures\". The first one keeps the average color of each texture.",
        "r_drawflat_mode" => "With \"Without textures\": one color, the texture dyed in it, or the color with only the light and dark of the texture.",
        "cl_safestrafe" => "Stops for this many commands before strafing to the other side. Servers with safestrafe ask for it by themselves.",
        "r_wallcolor" => "With \"Without textures\". The first one keeps the average color of each texture.",
        "r_fullbright" => "Removes the shadows of the map.",
        "r_wateralpha" => "In a match, only as far as the server allows (watervis).",
        "r_watercolor" => "Water surface. Another color: r_watercolor R G B in the console.",
        "r_underwatercolor" => "The tint of the screen when you dive.",
        "r_particles" => "Classic means Quake's little squares. The looks below are QWNext's own.",
        "fx_*" => "Changes every look below at once.",
        "fx_amount" => "Sparks, smoke, fire and drops. Fewer show more of the enemy and cost less.",
        "gl_weather_rain" => "It falls only where the map has sky straight above.",
        "v_viewheight" => "Where your eyes are. Other than Quake's own it also stops the view bob.",
        "cl_smartspawn" => "The attack key brings you back without a shot on arrival.",
        "vid_minimize_on_focus_loss" => "For full screen, when another window takes the keyboard.",
        "fx_marks" => "Glowing cracks, burns and blood that the new looks leave for a few seconds.",
        "fx_explosions" => "Plasma: glowing balls and waves. Fire and smoke: flames, smoke and sparks.",
        "fov_natural" => "A wide field of view without stretched sides: what is at the edge keeps its shape, and the middle grows. It draws more pixels, so it costs FPS.",
        "r_bloom" => "Explosions and strong lights spread a glow around them.",
        "cl_bestroute" => "For far servers. Asks the QuakeWorld proxies of the world for a shorter way; takes about two seconds when connecting.",
        "cl_net_clientport" => "Always the same UDP port, for a router with a rule for it. With one, no best route is looked for. The next connection uses it; cl_net_clientport takes any number.",
        "cl_portpingprobe_enable" => "Tries 24 ports of yours for less than a second and keeps the one with the lowest ping.",
        "cl_run" => "Always moves at full speed.",
        _ => "",
    }
}

/// What a key can be given, and the line it then runs.
#[rustfmt::skip]
pub(super) const ACTIONS: &[(&str, &str)] = &[
    ("Attack", "+attack"),
    ("Jump", "+jump"),
    ("Move forward", "+forward"),
    ("Move back", "+back"),
    ("Strafe left", "+moveleft"),
    ("Strafe right", "+moveright"),
    ("Axe", "impulse 1"),
    ("Shotgun", "impulse 2"),
    ("Super shotgun", "impulse 3"),
    ("Nailgun", "impulse 4"),
    ("Super nailgun", "impulse 5"),
    ("Grenade launcher", "impulse 6"),
    ("Rocket launcher", "impulse 7"),
    ("Lightning gun", "impulse 8"),
    ("Next weapon", "impulse 10"),
    ("Previous weapon", "impulse 12"),
    ("Zoom (hold)", "+zoom"),
    ("Walk (hold)", "+speed"),
    ("Turning keys and mouse go sideways (hold)", "+strafe"),
    ("Scoreboard (hold)", "+showscores"),
    ("Chat", "messagemode"),
    ("Team chat", "messagemode2"),
    ("Turn left", "+left"),
    ("Turn right", "+right"),
    ("Look up", "+lookup"),
    ("Look down", "+lookdown"),
    ("Look straight ahead", "centerview"),
    ("Jump / swim up", "+moveup"),
    ("Swim down", "+movedown"),
    ("Console", "toggleconsole"),
    ("Screenshot", "screenshot"),
    ("Reconnect", "reconnect"),
    ("Pause", "pause"),
    ("Leave the server or the demo", "disconnect"),
    ("Quit the game", "quit"),
    ("Sound on and off", "mutesound"),
    ("Respawn (kill)", "kill"),
    ("Ready", "ready"),
    ("Break", "break"),
    ("Team: report status", "tp_msgreport"),
    ("Team: item taken", "tp_msgtook"),
    ("Team: lost the place", "tp_msglost"),
    ("Team: point at", "tp_msgpoint"),
    ("Team: safe", "tp_msgsafe"),
    ("Team: help", "tp_msghelp"),
    ("Team: coming", "tp_msgcoming"),
    ("Team: I need", "tp_msgneed"),
    ("Team: enemy powerup", "tp_msgenemypwr"),
    ("Team: yes", "tp_msgyesok"),
    ("Team: get quad", "tp_msggetquad"),
    ("Team: get pentagram", "tp_msggetpent"),
    ("Team: quad is dead", "tp_msgquaddead"),
    ("Team: you take it", "tp_msgutake"),
    ("Team: waiting", "tp_msgwaiting"),
    ("Team: enemy slipped by", "tp_msgslipped"),
    ("Team: replace me", "tp_msgreplace"),
    ("Team: trick here", "tp_msgtrick"),
];

/// The sections in the order of the menu, their blocks and the commands in each. A row is found by its command, whatever
/// section it was made for; "*" takes those of the section that are named nowhere.
#[rustfmt::skip]
pub(super) const BLOCKS: &[(&str, &str, &[&str])] = &[
    ("cfgs", "From another Quake, or from the start", &["cfg_import", "cfg_reset undo", "cfg_reset", "exec", "*"]),
    ("jogador", "", &["name", "team", "color", "skin", "cl_fakename", "cl_fakename_suffix", "*"]),
    ("controles", "Mouse", &["sensitivity", "invertmouse", "freelook", "m_yaw", "m_pitch", "m_accel", "mouse_test", "m_hz"]),
    ("controles", "Moving", &["cl_run", "+forward", "+back", "+moveleft", "+moveright", "+jump", "+speed", "+moveup", "+movedown"]),
    ("controles", "Weapons", &["+attack", "impulse 1", "impulse 2", "impulse 3", "impulse 4", "impulse 5", "impulse 6", "impulse 7", "impulse 8", "impulse 10", "impulse 12", "+zoom", "cl_weaponpreselect", "cl_weaponhide", "cl_weaponhide_axe", "w_switch"]),
    ("controles", "Talking, and the match", &["messagemode", "messagemode2", "+showscores", "ready", "break", "pause", "kill", "reconnect", "disconnect", "quit", "screenshot", "toggleconsole", "mutesound"]),
    ("controles", "Messages to the team", &["tp_msgreport", "tp_msgtook", "tp_msglost", "tp_msgpoint", "tp_msgsafe", "tp_msghelp", "tp_msgcoming", "tp_msgneed", "tp_msgenemypwr", "tp_msgyesok", "tp_msggetquad", "tp_msggetpent", "tp_msgquaddead", "tp_msgutake", "tp_msgwaiting", "tp_msgslipped", "tp_msgreplace", "tp_msgtrick"]),
    ("controles", "Other keys", &["*", "+left", "+right", "+lookup", "+lookdown", "centerview", "+strafe"]),
    ("controles", "Fine points", &["cl_smartjump", "cl_smartspawn", "cl_socd", "cl_safestrafe", "allow_scripts", "sys_disablewinkeys", "sys_disable_alt_enter"]),
    ("mira", "", &["*"]),
    ("time", "Model colors", &["teamcolor", "enemycolor", "r_teamskincolor", "r_enemyskincolor", "r_skincolormode", "r_fullbrightskins"]),
    ("time", "Skins", &["noskins", "teamforceskins", "enemyforceskins", "*"]),
    ("time", "Messages to the team", &["tp_tooksilent", "tp_pointsilent", "tp_loc_color"]),
    ("video", "Graphics", &["gfx_preset", "video_test", "r_newart"]),
    ("video", "Screen", &["fullscreen", "vid_width", "vid_displayfrequency", "vsync", "vid_displaynumber", "vid_win_borderless"]),
    ("video", "Picture", &["fov", "fov_natural_scale", "gamma", "v_contrast", "gl_modulate", "r_farclip"]),
    ("video", "FPS", &["cl_maxfps", "fps_match", "renderscale", "r_fsr", "r_lowlatency", "vid_vulkan_device", "sys_highpriority", "sys_inactivesleep"]),
    ("video", "Sharpness", &["r_msaa", "vid_framebuffer_fxaa", "r_anisotropy", "gl_texturemode", "gl_max_size", "r_texturecache", "*"]),
    ("video", "Window", &["vid_win_save_pos", "vid_win_save_size", "vid_minimize_on_focus_loss", "vid_flashonactivity", "cl_window_caption"]),
    ("mundo", "Textures", &["art_download", "gl_miptexlevel", "gl_lumatextures", "gl_loadlitfiles", "texturepack", "*"]),
    ("mundo", "To see better", &["r_fullbright", "gl_outline", "gl_outline_use_player_color", "r_drawflat", "r_drawflat_mode", "r_floorcolor", "r_wallcolor"]),
    ("mundo", "Water, sky and fog", &["r_refraction", "r_wateralpha", "v_contentblend", "r_fastturb", "gl_caustics", "r_watercolor", "r_slimecolor", "r_lavacolor", "r_telecolor", "r_underwatercolor", "r_sky3d", "r_skyname", "r_fastsky", "r_skycolor", "gl_weather_rain", "r_fx_fog", "r_fx_fog_density", "r_fx_fog_color_air"]),
    ("mundo", "Items and players", &["gl_simpleitems", "gl_simpleitems_ours", "gl_simpleitems_orientation", "cl_model_bobbing", "r_playermodel", "gl_smoothmodels", "gl_playermip", "map"]),
    ("arsenal", "Look of the weapons", &["*"]),
    ("arsenal", "Weapon in hand", &["r_drawviewmodel", "r_viewmodelsize", "r_viewmodeloffset", "v_gunkick", "r_viewpreselgun", "r_viewmodellastfired"]),
    ("arsenal", "Lightning gun", &["cl_fakeshaft", "r_shaftlook", "r_shaftglow", "r_shaftalpha", "gl_custom_lg_color"]),
    ("arsenal", "Shots in flight", &["cl_r2g", "cl_hiderockets", "cl_hidenails", "gl_custom_rocket_color", "gl_custom_grenade_color", "gl_custom_spike_color"]),
    ("efeitos", "Look", &["r_particles", "fx_*", "fx_explosions", "fx_trails", "fx_impacts", "fx_blood", "fx_teleports", "fx_lightning"]),
    ("efeitos", "How strong", &["fx_alpha", "fx_explosions_alpha", "fx_amount", "fx_size", "fx_time", "fx_marks", "fx_explosion_color", "fx_trail_color", "fx_blood_color"]),
    ("efeitos", "Light and shadow", &["r_bloom_scale", "r_bloom_tonemap", "gl_flashblend", "r_dynamic_scale", "r_colorlights", "r_rocketlight", "r_explosionlight", "cl_muzzleflash_scale", "gl_coronas", "r_drawflame", "r_shadows", "r_shadows_scale"]),
    ("efeitos", "Quad and pentagram", &["gl_powerupshells", "gl_powerupshells_weapon", "r_powerupglow_scale"]),
    ("efeitos", "The view shakes and flashes", &["v_damagecshift", "cl_bonusflash", "gl_cshiftpercent", "v_kicktime", "v_kickpitch", "v_kickroll", "cl_bob", "cl_rollangle", "cl_rollspeed", "v_viewheight"]),
    ("efeitos", "Quake's own effects", &["r_explosiontype", "r_rockettrail", "r_grenadetrail", "r_blood", "*"]),
    ("efeitos", "Things to hide", &["cl_gibfilter", "cl_deadbodyfilter", "cl_backpackfilter"]),
    ("hud", "The HUD", &["hud", "hud_preset", "cl_hudswap", "hud_pictures", "hud_editor", "scr_viewsize"]),
    ("hud", "Also on the screen", &["hud_match", "hud_team", "show_fps", "show_ping", "show_speed", "scr_clock", "scr_damage_floating", "scr_damage_scale", "*"]),
    ("hud", "Names over the players", &["scr_autoid", "scr_autoid_ingame", "cl_autoshownick"]),
    ("hud", "Connection on the screen", &["scr_netwarning", "r_netgraph", "r_netgraph_corner", "r_netgraph_scale"]),
    ("placar", "Frag list", &["r_tracker_frags", "r_tracker_messages", "r_tracker_time", "r_tracker_scale", "r_tracker_align_right", "r_tracker_reverse", "r_tracker_weapon_first", "r_tracker_images", "r_tracker_images_scale", "r_tracker_streaks", "r_tracker_flags", "r_tracker_pickups", "r_tracker_color_myfrag", "r_tracker_color_fragonme", "r_tracker_color_quadfrag", "scr_coloredfrags"]),
    ("placar", "Scoreboard", &["scr_scoreboard_scale", "scr_scoreboard_showfrags", "scr_scoreboard_fillcolored", "scr_scoreboard_forcecolors", "scr_scoreboard_fadescreen", "scr_scoreboard_showclock", "scr_scoreboard_login_names", "scr_scoreboard_login_color", "scr_scoreboard_showtracking", "scr_scoreboard_showqtvusers", "scr_scoreboard_afk"]),
    ("chat", "Whose messages you see", &["msg_filter", "ignore_opponents", "ignore_spec", "ignore_qtv", "ignore_qizmo_spec", "ignore_flood", "ignore_flood_duration"]),
    ("chat", "On the screen", &["con_notifytime", "_con_notifylines", "con_timestamps", "scr_coloredtext", "ignore_no_weapon", "ignore_not_enough_ammo"]),
    ("chat", "What you send", &["cl_chatmode", "cl_chatstatus", "cl_floodprot", "cl_sayfilter_coloredtext", "cl_sayfilter_sendboth", "con_funchars_mode"]),
    ("assistir", "Camera", &["viewer_follow", "cl_chasecam", "cl_track_killer", "mvd_autotrack_lockteam", "gl_spec_xray"]),
    ("assistir", "Split screen", &["cl_multiview", "cl_mvinset", "cl_mvinset_corner", "cl_mvinset_size", "cl_mvdisplayhud", "cl_mvinsethud", "cl_mvinsetcrosshair"]),
    ("assistir", "Broadcast", &["hud_broadcast", "hud_teamholdbar_show", "hud_teamholdinfo_show", "mvd_status", "viewer_map", "viewer_heat", "viewer_panel", "qtv_buffertime"]),
    ("assistir", "Broadcast keys", &["viewer_keys", "capture_broadcast"]),
    ("assistir", "Demos", &["demo_autoplay", "demo_getmaps", "demo_capture_fps"]),
    ("assistir", "Recording your matches", &["match_auto_record", "match_auto_sshot", "match_auto_logconsole", "match_auto_spectating", "demo_mvdz", "demo_dir", "log_dir", "log_readable"]),
    ("som", "Volume", &["volume", "menu_sounds", "s_mm1_volume", "s_mm2_volume", "s_spec_volume", "s_otherchat_volume"]),
    ("som", "What you hear", &["scr_damage_hitbeep", "s_chat_custom", "cl_staticsounds", "s_ambientlevel", "s_silent_racing", "sys_inactivesound", "s_desiredsamples", "s_khz", "*"]),
    ("predicao", "Shown at once, without waiting for the server", &["cl_nopred", "cl_nopred_weapon", "cl_predict_projectiles", "cl_predict_beam", "cl_predict_explosions", "cl_predict_weaponsound", "cl_predict_sound", "cl_predict_knockback", "cl_predict_teleport", "cl_predict_hook"]),
    ("predicao", "Other players", &["cl_nolerp", "cl_predict_players", "cl_predict_half", "cl_predict_scale", "cl_predict_lerp", "_cl_predict_lerp_time"]),
    ("predicao", "Way to the server", &["cl_portpingprobe_enable", "cl_bestroute", "cl_c2sdupe", "cl_steadysend", "rate", "cl_delay_packet_target", "cl_net_clientport"]),
    ("predicao", "Fine points", &["cl_predict_smoothview", "cl_predict_buffer", "cl_predict_legacy", "cl_csqc", "cl_pext_ezcsqc", "*"]),
    ("interface", "Menu", &["language", "menu_theme", "menu_color", "menu_pointer", "menu_league", "league_alert", "menu_logo", "menu_sparks", "menu_player", "menu_player_ours", "menu_player_weapon", "cl_onload", "cl_confirmquit"]),
    ("interface", "Letters", &["menu_textsize", "scr_textsize", "con_textsize", "ui_font", "gl_consolefont"]),
    ("interface", "Console", &["scr_consize", "scr_conalpha", "scr_conspeed", "scr_conback", "con_completion_format", "cl_savehistory"]),
    ("interface", "Speed Jump", &["race_guide", "race_speeds", "race_save"]),
    ("interface", "Settings and new versions", &["cfg_autosave", "cfg_backup", "cfg_folder", "cl_update", "update", "repair", "share", "share_forget"]),
    ("interface", "Files and links", &["sshot_format", "sshot_autoname", "sshot_dir", "register_qwurl_protocol", "*"]),
];

#[rustfmt::skip]
pub(super) fn section(tab: &str) -> &'static str {
    match tab {
        "cfgs" => "My configs",
        "jogador" => "Player",
        "controles" => "Controls",
        "mira" => "Crosshair",
        "time" => "Player models",
        "video" => "Video",
        "mundo" => "Map and models",
        "arsenal" => "Weapons",
        "efeitos" => "Effects",
        "hud" => "HUD",
        "placar" => "Frags and scores",
        "chat" => "Messages",
        "assistir" => "Watch and demos",
        "som" => "Sound",
        "predicao" => "Connection",
        "interface" => "Interface",
        _ => "",
    }
}

/// The rows that do not depend on others, in the order in which a block with "*" shows them.
#[rustfmt::skip]
pub(super) fn rows(k: &Maker) -> Vec<Opt> {
    let (s, kit) = (k.s, k.kit);
    let d = &kit.display;
    let desk = k.on("vid_usedesktopres"); // the fullscreen mode is the desktop's
    let built = number_of(k.var("crosshairvec")) as i32 != 0;
    let colors = Maker::colors;
    let ruleset = |by: i32| {
        let at = RULESETS.iter().position(|r| *r == s.ruleset).unwrap_or(0) as i32;
        RULESETS[(at + by).rem_euclid(RULESETS.len() as i32) as usize]
    };
    vec![
        k.step("jogador", "Name", String::from_utf8_lossy(&plain_name(s.send_name().as_bytes())), "", format!("edit name {}", s.name)),
        k.step("jogador", "Team", if s.team.is_empty() { k.t("None") } else { s.team.clone() }, "", format!("edit team {}", s.team)),
        k.wear("Skin", "skin", &s.skin),
        colors(k, "jogador", "Shirt color", "color", quake_colors(s.top_color, |c| format!("color {c} {}", s.bottom_color))),
        colors(k, "jogador", "Pants color", "color", quake_colors(s.bottom_color, |c| format!("color {} {c}", s.top_color))),
        k.step("jogador", "Rules (ruleset)", s.ruleset.as_str(), format!("ruleset {}", ruleset(-1)), format!("ruleset {}", ruleset(1))),
        k.step("jogador", "Name in team messages", if k.var("cl_fakename").is_empty() { k.t("My own name") } else { k.var("cl_fakename").into() }, "", format!("edit cl_fakename {}", k.var("cl_fakename"))),
        k.pick("jogador", "After that name", "cl_fakename_suffix", &format!("\"{}\"", k.var("cl_fakename_suffix")), &[("name: text", "\": \""), ("name> text", "\"> \""), ("name - text", "\" - \""), ("name text", "\" \"")]),
        {
            let who = s.info.get("gender").map_or("", String::as_str);
            let mut row = k.pick("jogador", "How death messages speak of me", "setinfo gender", who, &[("Not said", "\"\""), ("He", "m"), ("She", "f"), ("It", "n")]);
            row.swatches[0].on |= who.is_empty();
            row.cmd = "gender".into();
            row
        },
        {
            // The same two values as ezQuake's menu, for a weapon found and for one in a backpack.
            let most = |n: &str| s.info.get(n).map_or(8, |v| number_of(v) as i32);
            let (gun, pack) = (most("w_switch"), most("b_switch"));
            let on = gun > 2 || gun == 0 || pack > 2 || pack == 0;
            k.words("controles", "Switch to a better weapon when I take it", "w_switch", vec![Swatch::word("w_switch 8; b_switch 8", on, k.t("On")), Swatch::word("w_switch 1; b_switch 1", !on, k.t("Off"))])
        },
        k.pick("controles", "Movement scripts", "allow_scripts", k.var("allow_scripts"), &[("Off", "0"), ("Simple ones", "1"), ("All", "2")]),
        k.step("controles", "Mouse left and right", sig(s.m_yaw, 3), format!("m_yaw {}", sig((s.m_yaw - 0.001).max(0.001), 3)), format!("m_yaw {}", sig(s.m_yaw + 0.001, 3))),
        k.pick("jogador", "Most the server may send a second", "rate", k.var("rate"), &[("10 KB", "10000"), ("25 KB", "25000"), ("50 KB", "50000"), ("100 KB", "100000")]),
        k.toggle("predicao", "Movement between two packets", "cl_nolerp", s.no_lerp, "As it arrives", "Filled in"),
        k.toggle("jogador", "Look for the best route when connecting", "cl_portpingprobe_enable", k.on("cl_portpingprobe_enable"), "On", "Off"),
        k.pick("jogador", "Network port of this computer", "cl_net_clientport", k.var("cl_net_clientport"), &[("Automatic", "0"), ("27001", "27001"), ("27005", "27005")]),
        k.toggle("jogador", "Go through proxies when that is faster", "cl_bestroute", k.on("cl_bestroute"), "On", "Off"),
        k.pick("predicao", "Predict my movement", "cl_nopred", k.module("cl_nopred"), &[("On", "0"), ("Off", "1")]),
        k.pick("predicao", "Predict my weapons", "cl_nopred_weapon", k.module("cl_nopred_weapon"), &[("On", "0"), ("Off", "1")]),
        k.pick("predicao", "Weapon sounds", "cl_predict_weaponsound", k.module("cl_predict_weaponsound"), &[("Off", "0"), ("With antilag 1", "1"), ("Always", "2")]),
        k.pick("predicao", "Rockets, grenades and nails", "cl_predict_projectiles", k.module("cl_predict_projectiles"), &[("Off", "0"), ("With antilag 1", "1"), ("Always", "2")]),
        k.toggle("predicao", "Lightning beam", "cl_predict_beam", k.module("cl_predict_beam") != "0", "On", "Off"),
        k.toggle("predicao", "Explosions of my rockets", "cl_predict_explosions", k.module("cl_predict_explosions") != "0", "On", "Off"),
        k.toggle("predicao", "Jump and landing sounds", "cl_predict_sound", k.module("cl_predict_sound") != "0", "On", "Off"),
        k.toggle("predicao", "Knockback", "cl_predict_knockback", k.module("cl_predict_knockback") != "0", "On", "Off"),
        k.toggle("predicao", "Teleports", "cl_predict_teleport", k.module("cl_predict_teleport") != "0", "On", "Off"),
        k.toggle("predicao", "Grappling hook", "cl_predict_hook", k.module("cl_predict_hook") != "0", "On", "Off"),
        k.pick("predicao", "Smooth corrections", "cl_predict_smoothview", k.module("cl_predict_smoothview"), &[("Off", "0"), ("Short", "0.5"), ("Normal", "1"), ("Long", "2")]),
        k.pick("predicao", "Commands to wait before a shot shows", "cl_predict_buffer", k.module("cl_predict_buffer"), &[("0", "0"), ("1", "1"), ("2", "2"), ("3", "3")]),
        k.toggle("predicao", "Timing of the old antilag", "cl_predict_legacy", k.module("cl_predict_legacy") != "0", "On", "Off"),
        k.toggle("predicao", "Other players ahead of the packets", "cl_predict_players", k.module("cl_predict_players") != "0", "On", "Off"),
        k.pick("predicao", "How far ahead", "cl_predict_half", k.module("cl_predict_half"), &[("Where the server has them", "0"), ("Half of the way", "1")]),
        k.toggle("predicao", "Less for slow players", "cl_predict_scale", k.module("cl_predict_scale") != "0", "On", "Off"),
        k.pick("predicao", "Smooth the other players", "cl_predict_lerp", k.module("cl_predict_lerp"), &[("Off", "0"), ("Evenly", "1"), ("Fast, then slowly", "2")]),
        k.pick("predicao", "Time to smooth them", "_cl_predict_lerp_time", k.module("_cl_predict_lerp_time"), &[("20 ms", "20"), ("40 ms", "40"), ("80 ms", "80")]),
        k.toggle("predicao", "Server's game module (CSQC)", "cl_csqc", k.module("cl_csqc") != "0", "On", "Off"),
        k.toggle("predicao", "Built-in prediction (EZCSQC)", "cl_pext_ezcsqc", k.module("cl_pext_ezcsqc") != "0", "On", "Off"),
        k.toggle("jogador", "Join servers as", "spectator", s.spectator, "Spectator", "Player"),
        colors(k, "time", "Team model color", "teamcolor", team_colors("teamcolor", s.team_color)),
        colors(k, "time", "Enemy model color", "enemycolor", team_colors("enemycolor", s.enemy_color)),
        k.pick("time", "Fullbright skins", "r_fullbrightskins", &g(k.real("r_fullbrightskins")), &[("Off", "0"), ("50%", "0.5"), ("Full", "1")]),
        k.toggle("time", "Team message with nothing taken", "tp_tooksilent", !k.on("tp_tooksilent"), "Sent", "Kept quiet"),
        k.toggle("time", "Team message with nothing in sight", "tp_pointsilent", !k.on("tp_pointsilent"), "Sent", "Kept quiet"),
        k.toggle("time", "Places in color", "tp_loc_color", k.on("tp_loc_color"), "On", "Off"),
        k.tints("time", "Tint team models", "r_teamskincolor"),
        k.tints("time", "Tint enemy models", "r_enemyskincolor"),
        k.pick("time", "Tint method", "r_skincolormode", k.var("r_skincolormode"), &[("Alone", "0"), ("Over the skin", "5"), ("Added", "4"), ("Inverted", "2")]),
        k.wear("Team skin", "teamskin", &s.team_skin),
        k.wear("Enemy skin", "enemyskin", &s.enemy_skin),
        k.pick("time", "Skin per teammate", "teamforceskins", k.var("teamforceskins"), &[("Off", "0"), ("By name", "1"), ("By userid", "2"), ("t1, t2, t3...", "3")]),
        k.pick("time", "Skin per enemy", "enemyforceskins", k.var("enemyforceskins"), &[("Off", "0"), ("By name", "1"), ("By userid", "2"), ("e1, e2, e3...", "3")]),
        k.power("Team skin with quad", "teamquadskin"),
        k.power("Enemy skin with quad", "enemyquadskin"),
        k.power("Team skin with pentagram", "teampentskin"),
        k.power("Enemy skin with pentagram", "enemypentskin"),
        k.power("Team skin with both", "teambothskin"),
        k.power("Enemy skin with both", "enemybothskin"),
        k.toggle("time", "Player skins", "noskins", s.no_skins, "Off (noskins)", "On"),
        k.step("video", "Choose for this PC", k.t("Test"), "", "video_test"),
        k.preset(),
        k.words("video", "All the art", "r_newart", [(0, "Classic"), (5, "Remaster"), (3, "nQuake"), (4, "camQuake"), (1, "QWNext")].into_iter()
            .filter(|&(n, _)| (n != 4 || kit.camquake) && (n != 5 || kit.faithful))
            .map(|(n, name)| {
                let walls = if n == 5 { 1 } else { n };
                Swatch::word(format!("r_newart {n}"), s.new_world == walls && s.new_weapons == n && s.new_items == n && s.new_players == walls, k.t(name))
            }).collect()),
        k.map_colors("Water", 0),
        k.map_colors("Under water", 5),
        k.bar("cores", "Tint inside liquids", "v_contentblend", s.content_blend as f32 / 100., 1., 1.),
        k.map_colors("Sky", 4),
        k.map_colors("Slime", 1),
        k.map_colors("Lava", 2),
        k.map_colors("Teleporter", 3),
        k.toggle("video", "Fullscreen", "fullscreen", s.fullscreen, "On", "Off"),
        k.words("video", "Monitor", "vid_displaynumber", {
            let now = k.var("vid_displaynumber");
            let mut all = vec![Swatch::word("vid_displaynumber -1", now == "-1", k.t("Automatic"))];
            all.extend(d.screens.iter().enumerate().map(|(i, name)| {
                let name = if name.is_empty() { String::new() } else { format!(": {}", first(name, 14)) };
                Swatch::word(format!("vid_displaynumber {i}"), now == i.to_string(), format!("{}{name}", i + 1))
            }));
            all
        }),
        k.words("video", "Graphics card", "vid_vulkan_device", {
            let now = k.var("vid_vulkan_device");
            let mut all = vec![Swatch::word("vid_vulkan_device -1", number_of(now) < 0., k.t("Automatic"))];
            for (i, card) in d.cards.iter().enumerate() {
                let card = ["AMD ", "NVIDIA ", "Intel(R) ", "Radeon(TM) ", "Radeon ", "GeForce "].iter().fold(card.as_str(), |c, maker| c.strip_prefix(maker).unwrap_or(c));
                if !card.is_empty() {
                    all.push(Swatch::word(format!("vid_vulkan_device {i}"), now == i.to_string(), first(card, 14)));
                }
            }
            all
        }),
        k.toggle("video", "Window frame", "vid_win_borderless", k.on("vid_win_borderless"), "None", "Normal"),
        k.toggle("video", "Window opens where it was", "vid_win_save_pos", k.on("vid_win_save_pos"), "On", "Off"),
        k.toggle("video", "Window opens as large as it was", "vid_win_save_size", k.on("vid_win_save_size"), "On", "Off"),
        k.toggle("video", "Flash on the taskbar", "vid_flashonactivity", k.on("vid_flashonactivity"), "On", "Off"),
        k.words("video", "Resolution", "vid_width", {
            let mut all = vec![Swatch::word("vid_usedesktopres 1", desk, k.t("As the desktop"))];
            for m in &d.modes {
                let size = format!("{}x{}", m.w, m.h);
                if all.len() < 9 && all.iter().all(|o| o.text != size) {
                    let on = !desk && size == format!("{}x{}", k.var("vid_width"), k.var("vid_height"));
                    all.push(Swatch::word(m.command(), on, size));
                }
            }
            all
        }),
        k.words("video", "Refresh rate", "vid_displayfrequency", {
            let (w, h) = if desk { (d.now.w, d.now.h) } else { (number_of(k.var("vid_width")) as i32, number_of(k.var("vid_height")) as i32) };
            let now = if desk { f64::from(d.now.hz) } else { number_of(k.var("vid_displayfrequency")) };
            let mut all: Vec<Swatch> = vec![];
            for m in d.modes.iter().filter(|m| (m.w, m.h) == (w, h)) {
                let rate = format!("{} Hz", m.hz.round());
                if all.len() < 8 && all.iter().all(|o| o.text != rate) {
                    all.push(Swatch::word(m.command(), f64::from(m.hz.round()) == now.round(), rate));
                }
            }
            all
        }),
        k.words("video", "Smoothest FPS for this screen", "fps_match", {
            let hz = f64::from(d.now.hz);
            let mut all = vec![Swatch::word("cl_maxfps 0", s.max_fps == 0, k.t("No limit"))];
            all.extend(smooth_fps(hz).into_iter().map(|f| Swatch::word(format!("vsync 0; cl_maxfps {f}"), !s.vsync && s.max_fps == f, f.to_string())));
            let v = variable_fps(hz);
            if v >= 30 {
                all.push(Swatch::word(format!("vsync 1; cl_maxfps {v}"), s.vsync && s.max_fps == v, format!("G-Sync / FreeSync: {v}")));
            }
            all
        }),
        k.step("video", "FPS cap", if s.max_fps == 0 { k.t("Uncapped") } else { s.max_fps.to_string() }, format!("cl_maxfps {}", fps_step(s.max_fps, -1)), format!("cl_maxfps {}", fps_step(s.max_fps, 1))),
        k.words("video", "V-sync", "vsync", {
            let free = k.on("vid_tearfree");
            let mut all = vec![Swatch::word("vsync 0; vid_tearfree 0", !s.vsync && !(free && d.tear_free), k.t("Off (lower latency)"))];
            if d.tear_free {
                all.push(Swatch::word("vsync 0; vid_tearfree 1", !s.vsync && free, k.t("Fast: no tearing, free FPS")));
            }
            all.push(Swatch::word("vsync 1", s.vsync, k.t("On")));
            all
        }),
        k.pick("video", "Low latency", "r_lowlatency", &s.low_latency.to_string(), &[("Off", "0"), ("On", "1"), ("Maximum", "2")]),
        k.step("video", "Field of view", format!("{}°", s.fov), format!("fov {}", s.fov - 5), format!("fov {}", s.fov + 5)),
        k.switch_bar("video", "Natural wide view", "fov_natural_scale", k.real("fov_natural_scale"), 1., 1., "fov_natural", k.on("fov_natural")),
        k.words("video", "Upscaling and sharpness", "renderscale", [("Performance", 50), ("Balanced", 59), ("Quality", 67), ("Ultra quality", 77), ("Native", 100), ("Sharper", 150), ("Sharpest", 200)].into_iter().map(|(name, v)| {
            let fsr = if v < 100 && s.fsr == 0 { "r_fsr 1; " } else { "" };
            Swatch::word(format!("{fsr}renderscale {v}"), s.render_scale == v && (v >= 100 || s.fsr != 0), format!("{} {v}%", k.t(name)))
        }).collect()),
        k.step("video", "3D resolution", format!("{}%", s.render_scale), format!("renderscale {}", s.render_scale - 5), format!("renderscale {}", s.render_scale + 5)),
        {
            let one = if s.render_scale < 100 { "FSR 1 (lightest)" } else { "FSR 1 (needs 3D below 100%)" };
            let all = [("Off", "0"), (one, "1"), ("FSR 2 (smoothest)", "2"), ("DLSS", "3")];
            if d.dlss { k.pick("video", "FSR and DLSS", "r_fsr", &s.fsr.to_string(), &all) } else { k.pick("video", "FSR", "r_fsr", &s.fsr.min(2).to_string(), &all[..3]) }
        },
        k.step("video", "Gamma (lower is brighter)", format!("{:.2}", s.gamma), format!("gamma {:.2}", (s.gamma - 0.05).max(0.3)), format!("gamma {:.2}", (s.gamma + 0.05).min(1.))),
        k.toggle("hud", "HUD", "hud", s.show_hud, "Visible", "Hidden"),
        k.looks(),
        k.pick("hud", "Teammates (health, armor, weapon, place)", "hud_team", k.var("hud_team"), &[("Off", "0"), ("On the left", "1"), ("On the right", "2"), ("ezQuake's list", "3")]),
        k.pick("hud", "Score and time at the top", "hud_match", k.var("hud_match"), &[("Off", "0"), ("With our HUDs", "1"), ("Always", "2")]),
        k.pick("hud", "Broadcast HUD", "hud_broadcast", k.var("hud_broadcast"), &[("Off", "0"), ("In Broadcast", "1"), ("Demos too", "2")]),
        k.pick("hud", "Split screen in demos and QTV", "cl_multiview", k.var("cl_multiview"), &[("One player", "0"), ("Two players", "2"), ("Four players", "4")]),
        k.toggle("hud", "How much of the map each team holds", "hud_teamholdbar_show", k.on("hud_teamholdbar_show"), "Shown", "Hidden"),
        k.toggle("hud", "Which team holds each item", "hud_teamholdinfo_show", k.on("hud_teamholdinfo_show"), "Shown", "Hidden"),
        k.pick("hud", "Split screen: how", "cl_mvinset", k.var("cl_mvinset"), &[("Side by side", "0"), ("One above the other", "2"), ("Small windows", "1")]),
        k.pick("hud", "Small windows: where", "cl_mvinset_corner", k.var("cl_mvinset_corner"), &[("Bottom right", "bottomright"), ("Top right", "topright"), ("Top left", "topleft"), ("Bottom left", "bottomleft")]),
        k.pick("hud", "Small windows: size", "cl_mvinset_size", k.var("cl_mvinset_size"), &[("Small", "0.2"), ("Normal", "0.25"), ("Large", "0.33")]),
        k.pick("hud", "Player's name and health in each view", "cl_mvdisplayhud", k.var("cl_mvdisplayhud"), &[("Off", "0"), ("At the bottom", "1"), ("At the top", "2")]),
        k.toggle("hud", "The same in the small windows", "cl_mvinsethud", k.on("cl_mvinsethud"), "On", "Off"),
        k.toggle("hud", "Crosshair in each view", "cl_mvinsetcrosshair", k.on("cl_mvinsetcrosshair"), "On", "Off"),
        k.pick("hud", "Watching a server starts", "viewer_follow", k.var("viewer_follow"), &[("Behind a player", "1"), ("Free camera", "0")]),
        k.pick("hud", "Buttons over a demo or a broadcast", "viewer_panel", k.var("viewer_panel"), &[("Never", "0"), ("On mouse move", "1"), ("Always", "2")]),
        k.pick("hud", "Small map in the broadcast HUD", "viewer_map", k.var("viewer_map"), &[("Off", "0"), ("From above", "1"), ("3D model", "2")]),
        k.toggle("hud", "Players through walls, in demos and QTV", "gl_spec_xray", k.on("gl_spec_xray"), "On", "Off"),
        k.pick("hud", "Heat map over it, in demos", "viewer_heat", k.var("viewer_heat"), &[("Off", "0"), ("Player on camera", "1"), ("Their team", "2"), ("Everyone", "3")]),
        k.step("hud", "Move and resize the HUD", k.t("Open"), "", "hud_editor"),
        k.words("hud", "Pictures of the elements", "hud_pictures", kit.hud_pictures.iter().map(|p| {
            let name = match p.as_str() {
                "wad" => k.t("New"),
                "original" => k.t("Classic"),
                "hud_remodelado" => k.t("Symbols, remade"),
                "hud_simples" => k.t("Simple weapons"),
                "hud_remaster" => k.t("Remaster"),
                _ => set_name(p).into(),
            };
            Swatch::word(format!("hud_pictures {p}"), p == k.var("hud_pictures"), name)
        }).collect()),
        k.pick("efeitos", "Particles", "r_particles", &s.particles.to_string(), &[("Off", "0"), ("Classic", "1"), ("QWNext effects", "2")]),
        k.words("efeitos", "Look of all the effects", "fx_*", [("Plasma", "1"), ("Fire and smoke", "2")].into_iter().map(|(name, v)| {
            let all = ["fx_explosions", "fx_trails", "fx_impacts", "fx_blood", "fx_teleports", "fx_lightning"];
            let line: String = all.iter().map(|c| format!("{c} {v}; ")).collect();
            Swatch::word(line + "r_particles 2", s.particles == 2 && all.iter().all(|c| k.var(c) == v), k.t(name))
        }).collect()),
        k.pick("efeitos", "Explosion look", "fx_explosions", k.var("fx_explosions"), &[("Plasma", "1"), ("Fire and smoke", "2"), ("Off", "0")]),
        k.pick("efeitos", "Rocket and grenade trail look", "fx_trails", k.var("fx_trails"), &[("Plasma", "1"), ("Fire and smoke", "2"), ("Off", "0")]),
        k.pick("efeitos", "Shots on walls", "fx_impacts", k.var("fx_impacts"), &[("Plasma", "1"), ("Fire and smoke", "2"), ("Off", "0")]),
        k.pick("efeitos", "Blood look", "fx_blood", k.var("fx_blood"), &[("New", "1"), ("Drops", "2"), ("Off", "0")]),
        k.pick("efeitos", "Teleport look", "fx_teleports", k.var("fx_teleports"), &[("Plasma", "1"), ("Sparks", "2"), ("Off", "0")]),
        k.pick("efeitos", "Lightning on walls", "fx_lightning", k.var("fx_lightning"), &[("Plasma", "1"), ("Sparks", "2"), ("Off", "0")]),
        k.bar("efeitos", "Effects: how visible", "fx_alpha", k.real("fx_alpha"), 1., 1.),
        k.bar("efeitos", "Explosions: how visible", "fx_explosions_alpha", k.real("fx_explosions_alpha"), 1., 1.),
        k.bar("efeitos", "Particles: how many", "fx_amount", k.real("fx_amount"), 3., 1.),
        k.pick("efeitos", "Particles: size", "fx_size", k.var("fx_size"), &[("Tiny", "0.4"), ("Small", "0.7"), ("Normal", "1"), ("Large", "1.5")]),
        k.pick("efeitos", "Particles: how long", "fx_time", k.var("fx_time"), &[("Brief", "0.4"), ("Shorter", "0.7"), ("Normal", "1"), ("Longer", "1.6")]),
        k.tints("efeitos", "Color of explosions", "fx_explosion_color"),
        k.tints("efeitos", "Color of rocket and grenade trails", "fx_trail_color"),
        k.tints("efeitos", "Color of blood", "fx_blood_color"),
        k.toggle("efeitos", "Marks on walls and floors", "fx_marks", k.on("fx_marks"), "On", "Off"),
        k.bar("efeitos", "Weapon in hand", "r_drawviewmodel", s.draw_view_model, 1., 1.),
        k.pick("efeitos", "Eye height", "v_viewheight", k.var("v_viewheight"), &[("Lower", "-4"), ("As in Quake", "0"), ("Higher", "4")]),
        k.step("efeitos", "Weapon length", format!("{:.1}", k.real("r_viewmodelsize")), format!("r_viewmodelsize {:.1}", (k.real("r_viewmodelsize") - 0.1).max(0.)), format!("r_viewmodelsize {:.1}", (k.real("r_viewmodelsize") + 0.1).min(1.))),
        k.toggle("efeitos", "Weapon shown in demos", "r_viewmodellastfired", k.on("r_viewmodellastfired"), "Last one fired", "The one held"),
        k.pick("efeitos", "My lightning bolt follows", "cl_fakeshaft", &g(s.fake_shaft), &[("The server", "0"), ("In between", "0.5"), ("My crosshair", "1")]),
        k.pick("efeitos", "Lightning bolt", "r_shaftlook", k.var("r_shaftlook"), &[("Thick, the first one", "0"), ("Thin, the new one", "1")]),
        k.bar("efeitos", "Glow of the lightning gun", "r_shaftglow", k.real("r_shaftglow"), 1., 1.),
        k.pick("efeitos", "Lightning opacity", "r_shaftalpha", &g((bolt_alpha(k.real("r_shaftalpha")) * 4.).round() / 4.), &[("25%", "0.25"), ("50%", "0.5"), ("75%", "0.75"), ("100%", "1")]), // never off: the bolt must be seen
        k.tints("efeitos", "Color of rockets", "gl_custom_rocket_color"),
        k.tints("efeitos", "Color of grenades", "gl_custom_grenade_color"),
        k.tints("efeitos", "Color of nails", "gl_custom_spike_color"),
        k.tints("efeitos", "Color of the lightning", "gl_custom_lg_color"),
        k.toggle("efeitos", "Nails in flight", "cl_hidenails", k.on("cl_hidenails"), "Hidden", "Shown"),
        k.toggle("efeitos", "Rockets in flight", "cl_hiderockets", k.on("cl_hiderockets"), "Hidden", "Shown"),
        k.bar("efeitos", "Blood", "r_blood", k.real("r_blood"), 3., 1.),
        k.words("efeitos", "Lean when strafing", "cl_rollangle", [0u8, 1, 2, 5].into_iter().map(|v| {
            Swatch::word(format!("cl_rollangle {v}"), k.real("cl_rollangle") == f32::from(v), if v == 0 { k.t("Off") } else { format!("{v}°") })
        }).collect()),
        k.words("efeitos", "Jolt when hurt", "v_kicktime", vec![
            Swatch::word("v_kicktime 0", !k.on("v_kicktime"), k.t("Off")),
            Swatch::word("v_kicktime 0.5; v_kickroll 0.6; v_kickpitch 0.6", k.on("v_kicktime"), k.t("As in Quake")),
        ]),
        k.pick("efeitos", "Lean: how soon", "cl_rollspeed", k.var("cl_rollspeed"), &[("At a slow step", "100"), ("As in Quake", "200"), ("At full speed", "320")]),
        k.jolt("Jolt when hurt: up and down", "v_kickpitch"),
        k.jolt("Jolt when hurt: to the sides", "v_kickroll"),
        k.gun_place("Weapon: left and right", 0),
        k.gun_place("Weapon: down and up", 1),
        k.gun_place("Weapon: back and forward", 2),
        k.pick("efeitos", "Explosions", "r_explosiontype", k.var("r_explosiontype"), &[("Full", "0"), ("Big", "7"), ("Green", "8"), ("Fireball only", "1"), ("Sparks only", "9"), ("Teleport splash", "2"), ("Small", "3"), ("Blood", "4"), ("Gunshots", "5"), ("Blob", "6"), ("None", "10")]),
        k.bar("efeitos", "Flash when you take damage", "v_damagecshift", k.real("v_damagecshift"), 0.5, 0.5),
        k.bar("efeitos", "Flash when you take an item", "cl_bonusflash", k.real("cl_bonusflash"), 1., 1.),
        k.toggle("efeitos", "Outline of quad and pentagram", "gl_powerupshells", k.on("gl_powerupshells"), "On", "Off"),
        k.toggle("efeitos", "The outline on my weapon too", "gl_powerupshells_weapon", k.on("gl_powerupshells_weapon"), "On", "Off"),
        k.switch_bar("efeitos", "Glow of quad and pentagram", "r_powerupglow_scale", k.real("r_powerupglow_scale"), 1., 1., "r_powerupglow", k.on("r_powerupglow")),
        k.toggle("efeitos", "Weapon recoil", "v_gunkick", k.on("v_gunkick"), "On", "Off"),
        k.toggle("efeitos", "Dead bodies", "cl_deadbodyfilter", k.on("cl_deadbodyfilter"), "Hidden", "Shown"),
        k.toggle("efeitos", "Backpacks", "cl_backpackfilter", k.on("cl_backpackfilter"), "Hidden", "Shown"),
        k.toggle("efeitos", "Gibs", "cl_gibfilter", k.on("cl_gibfilter"), "Hidden", "Shown"),
        k.switch_bar("efeitos", "Muzzle flashes", "cl_muzzleflash_scale", k.real("cl_muzzleflash_scale"), 1., 1., "cl_muzzleflash", k.on("cl_muzzleflash")),
        k.bar("efeitos", "Rocket light", "r_rocketlight", k.real("r_rocketlight"), 1., 1.),
        k.bar("efeitos", "Explosion light", "r_explosionlight", k.real("r_explosionlight"), 1., 1.),
        k.pick("efeitos", "Rocket trail", "r_rockettrail", k.var("r_rockettrail"), &[("Off", "0"), ("Its own", "1"), ("Grenade's", "2"), ("Thin", "3"), ("Smoky", "12"), ("Plasma, blue", "8"), ("Lava", "9"), ("Fuel rod, green", "10"), ("Spiral", "11"), ("Light blood", "4"), ("Blood", "5"), ("Tracer, green", "6"), ("Tracer, orange", "7")]),
        k.pick("efeitos", "Grenade trail", "r_grenadetrail", k.var("r_grenadetrail"), &[("Off", "0"), ("Its own", "1"), ("Rocket's", "2"), ("Thin", "3"), ("Smoky", "12"), ("Plasma, blue", "8"), ("Lava", "9"), ("Fuel rod, green", "10"), ("Spiral", "11"), ("Light blood", "4"), ("Blood", "5"), ("Tracer, green", "6"), ("Tracer, orange", "7")]),
        k.toggle("efeitos", "Torch flames", "r_drawflame", k.on("r_drawflame"), "On", "Off"),
        k.switch_bar("efeitos", "Dynamic lights", "r_dynamic_scale", k.real("r_dynamic_scale"), 1., 1., "r_dynamic", s.dynamic_lights),
        k.bar("efeitos", "Rain under the open sky", "gl_weather_rain", k.real("gl_weather_rain"), 2.5, 1.),
        k.pick("efeitos", "Shadows on the floor", "r_shadows", k.var("r_shadows"), &[("Off", "0"), ("Players", "1"), ("Players and items", "2")]),
        k.bar("efeitos", "Shadows: how dark", "r_shadows_scale", k.real("r_shadows_scale"), 1., 1.),
        k.bar("efeitos", "Glow around lamps", "gl_coronas", k.real("gl_coronas"), 2., 1.),
        k.pick("mundo", "Water surface", "r_refraction", k.var("r_refraction"), &[("Simple", "0"), ("Refraction", "1"), ("Refraction and reflections", "2")]),
        k.bar("efeitos", "Light moving under water", "gl_caustics", k.real("gl_caustics"), 2., 1.),
        k.toggle("efeitos", "Colored lights", "r_colorlights", s.color_lights, "On", "Off"),
        k.art("Map textures", "r_newart_world", s.new_world),
        {
            let mut row = k.bar("mundo", "Water opacity", "r_wateralpha", s.water_alpha as f32 / 100., 1., 1.);
            row.swatches.drain(..2); // from 10%
            row
        },
        k.toggle("video", "Smooth edges (FXAA)", "vid_framebuffer_fxaa", k.on("vid_framebuffer_fxaa"), "On", "Off"),
        k.step("video", "Anti-aliasing (MSAA)", if s.msaa > 1 { format!("{}x", s.msaa) } else { k.t("Off") }, format!("r_msaa {}", if s.msaa > 2 { s.msaa / 2 } else { 0 }), format!("r_msaa {}", (s.msaa * 2).clamp(2, 8))),
        k.toggle("video", "Fast textures", "r_texturecache", k.on("r_texturecache"), "On", "Off"),
        k.pick("video", "Texture size", "gl_max_size", k.var("gl_max_size"), &[("256", "256"), ("512", "512"), ("1024", "1024"), ("Full", "2048")]),
        k.pick("video", "Texture pixels", "gl_texturemode", if k.var("gl_texturemode").starts_with("gl_nearest") { "gl_nearest_mipmap_linear" } else { "gl_linear_mipmap_linear" }, &[("Smooth", "gl_linear_mipmap_linear"), ("Square", "gl_nearest_mipmap_linear")]),
        k.toggle("mundo", "Colored light of the map", "gl_loadlitfiles", k.on("gl_loadlitfiles"), "On", "Off"),
        k.toggle("mundo", "Glowing parts", "gl_lumatextures", k.on("gl_lumatextures"), "On", "Off"),
        k.pick("mundo", "Light on models", "gl_smoothmodels", k.var("gl_smoothmodels"), &[("Soft", "1"), ("Facets", "0"), ("Even", "2")]),
        k.pick("mundo", "Skin detail", "gl_playermip", k.var("gl_playermip"), &[("Full", "0"), ("Less", "2"), ("Little", "3"), ("Plain blocks", "5")]),
        k.pick("mundo", "Texture detail", "gl_miptexlevel", k.var("gl_miptexlevel"), &[("Full", "0"), ("Less", "1"), ("Little", "2"), ("Plain blocks", "3")]),
        k.step("video", "Texture sharpness", if s.anisotropy > 1 { format!("{}x", s.anisotropy) } else { k.t("Off") }, format!("r_anisotropy {}", (s.anisotropy / 2).max(1)), format!("r_anisotropy {}", (s.anisotropy * 2).clamp(2, 16))),
        k.step("mundo", "The Museum (old and new models side by side)", k.t("Open"), "", "map museum"),
        k.step("mundo", "QWNext art", match kit.art.as_str() {
            "ready" => k.t("Installed"),
            "busy" => format!("{}%", kit.art_percent),
            "part" => k.t("Get what is missing"),
            _ => k.t("Download"),
        }, "", "art_download"),
        k.toggle("mundo", "Simple liquids", "r_fastturb", s.fast_turb, "On", "Off"),
        k.pick("mundo", "Outlines", "gl_outline", k.var("gl_outline"), &[("Off", "0"), ("Models", "1"), ("Map edges", "2"), ("Both", "3")]),
        k.toggle("mundo", "Outline of players in their shirt color", "gl_outline_use_player_color", k.on("gl_outline_use_player_color"), "On", "Off"),
        k.pick("mundo", "Without textures", "r_drawflat", k.var("r_drawflat"), &[("Off", "0"), ("All", "1"), ("Floors", "2"), ("Walls", "3")]),
        k.pick("mundo", "Without textures: how", "r_drawflat_mode", k.var("r_drawflat_mode"), &[("One color", "0"), ("Tinted texture", "1"), ("Color and light", "2")]),
        k.tints("cores", "Color of the floors", "r_floorcolor"),
        k.tints("cores", "Color of the walls", "r_wallcolor"),
        k.toggle("mundo", "3D sky", "r_sky3d", s.sky3d, "On", "Off"),
        k.words("mundo", "Sky pictures", "r_skyname", {
            let now = k.var("r_skyname");
            let mut all = vec![Swatch::word("r_skyname off", now == "off", k.t("Off")), Swatch::word("r_skyname \"\"", now.is_empty(), k.t("As the map asks"))];
            all.extend(kit.skies.iter().map(|n| Swatch::word(format!("r_skyname {n}"), now == n, n.as_str())));
            all
        }),
        k.art("Weapons", "r_newart_weapons", s.new_weapons),
        k.pick("mundo", "Simple items stand", "gl_simpleitems_orientation", k.var("gl_simpleitems_orientation"), &[("Flat to the screen", "2"), ("Upright", "0"), ("Upright, turned to you", "1"), ("Upright, spinning", "3")]),
        k.words("mundo", "Items on the map", "gl_simpleitems", {
            let mut all = vec![Swatch::word("gl_simpleitems 0", !s.simple_items, k.t("3D models"))];
            all.extend([("nQuake pictures", "3"), ("Our signs", "1"), ("Little models", "2"), ("My own pictures", "0")].map(|(name, v)| {
                Swatch::word(format!("gl_simpleitems 1; gl_simpleitems_ours {v}"), s.simple_items && k.var("gl_simpleitems_ours") == v, k.t(name))
            }));
            all
        }),
        k.art("Items", "r_newart_items", s.new_items),
        k.words("mundo", "Player model of my own", "r_playermodel", {
            let now = k.var("r_playermodel");
            let mut all = vec![Swatch::word("r_playermodel \"\"", now.is_empty(), k.t("None"))];
            all.extend(kit.bodies.iter().map(|b| {
                let locked = frags_for(&kit.frags, "player") < b.frags;
                let level = if locked { format!("  {} {}", k.t("Lv"), player_level(b.frags)) } else { String::new() };
                Swatch { locked, ..Swatch::word(format!("r_playermodel {}", b.id), b.id == now, format!("{}{level}", b.name)) }
            }));
            all
        }),
        k.toggle("mundo", "Simple sky", "r_fastsky", s.fast_sky, "On", "Off"),
        k.toggle("mundo", "Fullbright world", "r_fullbright", s.fullbright, "On", "Off"),
        k.switch_bar("efeitos", "Bloom", "r_bloom_scale", k.real("r_bloom_scale"), 1., 1., "r_bloom", s.bloom),
        k.toggle("mundo", "Items rise and fall", "cl_model_bobbing", k.on("cl_model_bobbing"), "On", "Off"),
        k.switch_bar("efeitos", "Screen tints (hits, powerups, liquids)", "gl_cshiftpercent", k.real("gl_cshiftpercent"), 100., 100., "gl_polyblend", k.on("gl_polyblend")),
        k.toggle("arsenal", "Show the weapon chosen for the next shot", "r_viewpreselgun", k.on("r_viewpreselgun"), "On", "Off"),
        k.pick("efeitos", "View bob", "cl_bob", &bob_text(s.view_bob), &[("Off", "0"), ("A little", "0.01"), ("As in Quake", "0.02"), ("Strong", "0.04")]),
        k.pick("jogador", "Send each move again (against packet loss)", "cl_c2sdupe", k.var("cl_c2sdupe"), &[("Off", "0"), ("Once", "1"), ("Twice", "2"), ("Three times", "3")]),
        k.pick("jogador", "Play with the ping of", "cl_delay_packet_target", k.var("cl_delay_packet_target"), &[("My own", "0"), ("25 ms", "25"), ("50 ms", "50"), ("75 ms", "75"), ("100 ms", "100"), ("150 ms", "150")]),
        k.toggle("jogador", "Steady sending to the server", "cl_steadysend", k.on("cl_steadysend"), "On", "Off"),
        k.toggle("jogador", "When the player you watch dies", "cl_track_killer", k.on("cl_track_killer"), "Go to the killer", "Stay"),
        k.toggle("jogador", "Spectator camera", "cl_chasecam", s.chase_cam, "Behind the player", "First person"),
        k.pick("hud", "Over players", "scr_autoid", &s.auto_id.to_string(), &[("Nothing", "0"), ("Name", "1"), ("+ bars", "2"), ("+ armor", "3"), ("+ RL", "4"), ("+ weapon", "5")]),
        k.pick("hud", "Teammate in the crosshair", "cl_autoshownick", k.var("cl_autoshownick"), &[("Off", "0"), ("Name and health", "1"), ("Short", "2")]),
        k.toggle("hud", "Over teammates in a match", "scr_autoid_ingame", k.var("scr_autoid_ingame") == "1", "Shown", "Hidden"),
        k.pick("hud", "Size of the frag list", "r_tracker_scale", k.var("r_tracker_scale"), &[("Small", "0.8"), ("Normal", "1"), ("Large", "1.4"), ("Huge", "2")]),
        k.pick("hud", "Frags in the list", "r_tracker_frags", k.var("r_tracker_frags"), &[("None", "0"), ("Only mine", "1"), ("Everyone's", "2")]),
        k.pick("hud", "Most lines in the frag list", "r_tracker_messages", k.var("r_tracker_messages"), &[("4", "4"), ("8", "8"), ("12", "12"), ("20", "20")]),
        k.pick("hud", "Each frag stays for", "r_tracker_time", k.var("r_tracker_time"), &[("2 s", "2"), ("4 s", "4"), ("6 s", "6"), ("10 s", "10")]),
        k.pick("hud", "Room for Quake's bar (ezQuake elements)", "scr_viewsize", if k.var("scr_viewsize").is_empty() { "100" } else { k.var("scr_viewsize") }, &[("Whole bar", "100"), ("Without ammo", "110"), ("None", "120")]),
        k.toggle("hud", "Newest frag", "r_tracker_reverse", k.on("r_tracker_reverse"), "On top", "At the bottom"),
        k.toggle("hud", "Weapon in the frag list", "r_tracker_weapon_first", k.on("r_tracker_weapon_first"), "Before the names", "Between the names"),
        k.tints("hud", "Color of our frags", "r_tracker_color_myfrag"),
        k.tints("hud", "Color when we are fragged", "r_tracker_color_fragonme"),
        k.tints("hud", "Name of who frags with quad", "r_tracker_color_quadfrag"),
        k.pick("hud", "Size of the weapons in it", "r_tracker_images_scale", k.var("r_tracker_images_scale"), &[("Small", "0.8"), ("Normal", "1"), ("Large", "1.3")]),
        k.toggle("hud", "Flags in the frag list (CTF)", "r_tracker_flags", k.on("r_tracker_flags"), "Shown", "Hidden"),
        k.toggle("hud", "Items taken in the frag list (demos)", "r_tracker_pickups", k.on("r_tracker_pickups"), "Shown", "Hidden"),
        k.toggle("hud", "Weapons in the frag list", "r_tracker_images", k.on("r_tracker_images"), "Pictures", "Names"),
        k.toggle("hud", "Health and ammo", "cl_hudswap", !k.on("cl_hudswap"), "Health on the left", "Health on the right"),
        k.toggle("hud", "What the player on camera took, in demos", "mvd_status", k.on("mvd_status"), "Shown", "Hidden"),
        k.toggle("hud", "Damage numbers", "scr_damage_floating", k.on("scr_damage_floating"), "Over whom you hit", "Off"),
        k.pick("hud", "Size of the damage numbers", "scr_damage_scale", k.var("scr_damage_scale"), &[("Small", "0.75"), ("Normal", "1"), ("Large", "1.5"), ("Huge", "2")]),
        k.toggle("som", "Sound when you hit somebody", "scr_damage_hitbeep", k.on("scr_damage_hitbeep"), "On", "Off"),
        k.toggle("hud", "Frag streaks in the frag list", "r_tracker_streaks", k.on("r_tracker_streaks"), "Shown", "Hidden"),
        k.toggle("hud", "Kills and deaths on the scoreboard", "scr_scoreboard_showfrags", k.on("scr_scoreboard_showfrags"), "Shown", "Hidden"),
        k.toggle("hud", "Scoreboard rows", "scr_scoreboard_fillcolored", k.on("scr_scoreboard_fillcolored"), "In the shirt's color", "Plain"),
        k.toggle("hud", "Player colors on the scoreboard", "scr_scoreboard_forcecolors", k.on("scr_scoreboard_forcecolors"), "Team and enemy colors", "As each player chose"),
        k.pick("hud", "Scoreboard size", "scr_scoreboard_scale", k.var("scr_scoreboard_scale"), &[("75%", "0.75"), ("100%", "1"), ("125%", "1.25"), ("150%", "1.5")]),
        k.pick("hud", "Darker view behind the scoreboard", "scr_scoreboard_fadescreen", k.var("scr_scoreboard_fadescreen"), &[("Off", "0"), ("A little", "0.4"), ("Much", "0.75")]),
        k.toggle("hud", "Names of logged in players", "scr_scoreboard_login_names", k.on("scr_scoreboard_login_names"), "Of the account", "Of the game"),
        k.tints("hud", "Color of logged in names", "scr_scoreboard_login_color"),
        k.toggle("hud", "Whom each spectator follows", "scr_scoreboard_showtracking", k.on("scr_scoreboard_showtracking"), "Shown", "Hidden"),
        k.toggle("hud", "Who watches over QTV, on the scoreboard", "scr_scoreboard_showqtvusers", k.on("scr_scoreboard_showqtvusers"), "Shown", "Hidden"),
        k.toggle("hud", "Time of day on the scoreboard", "scr_scoreboard_showclock", k.on("scr_scoreboard_showclock"), "Shown", "Hidden"),
        k.toggle("hud", "Speedometer", "show_speed", s.show_speed, "Visible", "Hidden"),
        k.pick("hud", "Time of day", "scr_clock", &if s.show_clock { format!("1; scr_clock_place {}", k.var("scr_clock_place")) } else { "0".into() }, &[("Off", "0"), ("Beside the FPS", "1; scr_clock_place fps"), ("Top left", "1; scr_clock_place topleft"),
            ("Top right", "1; scr_clock_place topright"), ("Bottom left", "1; scr_clock_place bottomleft"), ("Bottom right", "1; scr_clock_place bottomright")]),
        k.toggle("controles", "Always run", "cl_run", s.always_run, "On", "Off"),
        k.pick("controles", "Mouse up and down does", "freelook", k.var("freelook"), &[("Looks", "1"), ("Walks", "0")]),
        k.toggle("controles", "Invert mouse", "invertmouse", s.invert_mouse, "On", "Off"),
        k.toggle("controles", "Windows key while playing", "sys_disablewinkeys", k.on("sys_disablewinkeys"), "Blocked", "Works"),
        k.pick("controles", "Weapon keys", "cl_weaponpreselect", k.var("cl_weaponpreselect"), &[("Switch at once", "0"), ("With the shot", "1"), ("At once if firing", "2"), ("Shot, only 1on1", "3"), ("1on1, or if firing", "4")]),
        k.pick("controles", "After the shot, hide the weapon", "cl_weaponhide", k.var("cl_weaponhide"), &[("Off", "0"), ("On", "1"), ("Only in 1on1", "2")]),
        k.toggle("controles", "Hide it behind the", "cl_weaponhide_axe", k.on("cl_weaponhide_axe"), "Axe", "Shotgun"),
        k.toggle("controles", "Attack when dead", "cl_smartspawn", k.on("cl_smartspawn"), "Only respawns", "As in Quake"),
        k.toggle("controles", "Jump swims up in water", "cl_smartjump", k.on("cl_smartjump"), "On", "Off"),
        k.pick("controles", "Left and right held together", "cl_socd", k.var("cl_socd"), &[("Stop", "0"), ("Last one wins", "1"), ("Left wins", "2"), ("Right wins", "3")]),
        k.pick("controles", "Pause between strafes", "cl_safestrafe", k.var("cl_safestrafe"), &[("Off", "0"), ("1 command", "1"), ("2 commands", "2"), ("3 commands", "3")]),
        k.step("controles", "Mouse sensitivity", format!("{:.1}", s.sensitivity), format!("sensitivity {:.1}", (s.sensitivity - 0.5).max(0.1)), format!("sensitivity {:.1}", s.sensitivity + 0.5)),
        {
            // Against m_yaw, which each player sets; an inverted mouse stays inverted.
            let times = |by: f32| sig(if s.invert_mouse { -by } else { by } * s.m_yaw.abs(), 3);
            let now = sig(if s.invert_mouse { -s.m_pitch } else { s.m_pitch }, 3);
            k.pick("controles", "Mouse up and down", "m_pitch", &now, &[("Half", &times(0.5)), ("Slower", &times(0.75)), ("Same as sideways", &times(1.)), ("Faster", &times(1.35))])
        },
        k.step("controles", "Mouse rate that arrives", if d.mouse_hz != 0 { format!("{} Hz", d.mouse_hz) } else { k.t("Test") }, "", "mouse_test"),
        k.pick("controles", "Mouse rate I set", "m_hz", k.var("m_hz"), &[("Any", "0"), ("1000 Hz", "1000"), ("2000 Hz", "2000"), ("4000 Hz", "4000"), ("8000 Hz", "8000")]),
        k.pick("controles", "Mouse acceleration", "m_accel", &format!("{}; m_accel_type {}", k.var("m_accel"), k.var("m_accel_type")), &[("Off", "0; m_accel_type 0"), ("A little", "0.05; m_accel_type 0"), ("Medium", "0.15; m_accel_type 0"), ("Strong", "0.4; m_accel_type 0")]),
        k.bar("som", "Volume", "volume", s.volume, 1., 1.),
        k.bar("som", "Volume of the menu", "menu_sounds", k.real("menu_sounds"), 1., 1.),
        k.bar("som", "Volume of everybody's messages", "s_mm1_volume", k.real("s_mm1_volume"), 1., 1.),
        k.bar("som", "Volume of team messages", "s_mm2_volume", k.real("s_mm2_volume"), 1., 1.),
        k.bar("som", "Volume of spectators' messages", "s_spec_volume", k.real("s_spec_volume"), 1., 1.),
        k.bar("som", "Volume of other messages", "s_otherchat_volume", k.real("s_otherchat_volume"), 1., 1.),
        k.toggle("som", "Ambient sounds", "cl_staticsounds", k.on("cl_staticsounds"), "On", "Off"),
        k.pick("som", "Wind and water around you", "s_ambientlevel", k.var("s_ambientlevel"), &[("Off", "0"), ("Soft", "0.15"), ("As in Quake", "0.3"), ("Loud", "0.6")]),
        k.toggle("som", "Other runners in a race", "s_silent_racing", !k.on("s_silent_racing"), "Heard", "Silent"),
        k.pick("som", "Sound of messages", "s_chat_custom", k.var("s_chat_custom"), &[("Off", "0"), ("All", "1"), ("Team only", "2")]),
        k.toggle("interface", "Messages of who watches on QTV", "ignore_qtv", k.on("ignore_qtv"), "Hidden", "Shown"),
        k.pick("interface", "Messages of spectators", "ignore_spec", k.var("ignore_spec"), &[("Shown", "0"), ("Hidden when I play", "1"), ("Always hidden", "2")]),
        k.pick("interface", "Messages of opponents", "ignore_opponents", k.var("ignore_opponents"), &[("Shown", "0"), ("Hidden", "1")]),
        k.pick("interface", "The same message again and again", "ignore_flood", k.var("ignore_flood"), &[("Shown", "0"), ("Hidden", "1"), ("Hidden, team too", "2")]),
        k.pick("interface", "The same message counts as again within", "ignore_flood_duration", k.var("ignore_flood_duration"), &[("2 s", "2"), ("4 s", "4"), ("10 s", "10"), ("30 s", "30")]),
        k.toggle("interface", "Colors in messages I read", "scr_coloredtext", k.on("scr_coloredtext"), "On", "Off"),
        k.pick("interface", "Silence", "msg_filter", k.var("msg_filter"), &[("Off", "0"), ("Only my team talks", "1"), ("Nobody talks", "3"), ("Hide my team", "2")]),
        k.toggle("interface", "Messages of who watches through a proxy", "ignore_qizmo_spec", k.on("ignore_qizmo_spec"), "Hidden", "Shown"),
        k.pick("interface", "Console opens", "scr_conspeed", k.var("scr_conspeed"), &[("At once", "9999"), ("Sliding, fast", "1400"), ("Sliding, slow", "500")]),
        k.pick("interface", "Picture of the map behind the console", "scr_conback", if k.var("scr_conback") == "2" { "2" } else { "1" }, &[("Off", "1"), ("On", "2")]),
        k.pick("interface", "Names that Tab finds in the console", "con_completion_format", k.var("con_completion_format"), &[("Names only", "0"), ("With their values", "2"), ("And the default, if changed", "4"), ("And the default, always", "1")]),
        k.letters("Letters of the menu", "menu_textsize", &[80, 90, 100, 110, 120]),
        k.letters("Letters of the messages in the game", "scr_textsize", &[70, 85, 100, 115, 130, 150, 175, 200]),
        k.letters("Letters of the console", "con_textsize", &[70, 85, 100, 115, 130, 150, 175, 200]),
        k.pick("som", "Sound reaches you", "s_desiredsamples", k.var("s_desiredsamples"), &[("As the system asks", "0"), ("Soonest", "128"), ("Soon", "256"), ("Safer", "1024")]),
        k.pick("som", "Sound quality", "s_khz", k.var("s_khz"), &[("44 kHz", "44"), ("48 kHz", "48"), ("96 kHz", "96")]),
        k.toggle("hud", "Automatic camera stays with one team", "mvd_autotrack_lockteam", k.on("mvd_autotrack_lockteam"), "On", "Off"),
        k.toggle("interface", "Saved consoles", "log_readable", k.on("log_readable"), "Plain text", "With color codes"),
        k.toggle("hud", "Side of the frag list", "r_tracker_align_right", k.on("r_tracker_align_right"), "Right", "Left"),
        k.toggle("efeitos", "My rockets look like", "cl_r2g", k.module("cl_r2g") != "0", "Grenades", "Rockets"),
        k.toggle("interface", "Show who is typing or away", "scr_scoreboard_afk", k.on("scr_scoreboard_afk"), "On", "Off"),
        k.toggle("interface", "QWLeague page", "menu_league", k.on("menu_league"), "On", "Off"),
        k.toggle("interface", "QWLeague match found", "league_alert", k.on("league_alert"), "Opens the page", "Only in the menu"),
        k.toggle("interface", "Sparks on Home", "menu_sparks", k.on("menu_sparks"), "On", "Off"),
        k.pick("interface", "Logo", "menu_logo", k.var("menu_logo"), &[("Turning", "1"), ("Still", "2"), ("Flat", "0")]),
        k.pick("interface", "My player on Home", "menu_player", k.var("menu_player"), &[("Off", "0"), ("Follows the mouse", "3"), ("Turning", "1"), ("Still", "2")]),
        k.pick("interface", "Who stands on Home", "menu_player_ours", k.var("menu_player_ours"), &[("Remaster", "4"), ("Rune", "1"), ("Forge", "2"), ("Arena", "3"), ("The one I play with", "0")]),
        k.pick("interface", "Weapon on Home", "menu_player_weapon", k.var("menu_player_weapon"), &[("Axe", "axe"), ("SG", "sg"), ("SSG", "ssg"), ("NG", "ng"), ("SNG", "sng"), ("GL", "gl"), ("RL", "rl"), ("LG", "lg")]),
        k.toggle("interface", "Tell others when I am", "cl_chatstatus", k.on("cl_chatstatus"), "On", "Off"),
        k.pick("interface", "Console text", "cl_chatmode", k.var("cl_chatmode"), &[("Automatic chat", "2"), ("Always chat", "1"), ("Commands only", "0")]),
        k.pick("interface", "Hold back too many messages", "cl_floodprot", k.var("cl_floodprot"), &[("Off", "0"), ("On", "1")]),
        k.toggle("interface", "Colors in messages I send", "cl_sayfilter_coloredtext", !k.on("cl_sayfilter_coloredtext"), "Kept", "Removed"),
        k.toggle("interface", "Map and players on the taskbar", "cl_window_caption", k.on("cl_window_caption"), "On", "Off"),
        k.pick("interface", "Open the client at", "cl_onload", k.var("cl_onload"), &[("Home", "menu"), ("Servers", "browser"), ("Demos", "demos"), ("Console", "console")]),
        k.words("interface", "Server links of web pages (qw://)", "register_qwurl_protocol", vec![Swatch::word("register_qwurl_protocol", false, k.t("Open them here"))]),
        k.toggle("interface", "Keep my speed jump runs", "race_save", k.on("race_save"), "On", "Off"),
        k.toggle("interface", "Line of the best run, while I run", "race_guide", k.on("race_guide"), "On", "Off"),
        k.toggle("interface", "Speed at each jump, while I run", "race_speeds", k.on("race_speeds"), "On", "Off"),
        k.toggle("interface", "Remember what I type in the console", "cl_savehistory", k.on("cl_savehistory"), "On", "Off"),
        k.toggle("interface", "Alt+Enter changes full screen", "sys_disable_alt_enter", !k.on("sys_disable_alt_enter"), "On", "Off"),
        k.pick("interface", "My configs are kept in", "cfg_folder", k.var("cfg_folder"), &[("The game's folder", "game"), ("My user folder", "home")]),
        k.toggle("interface", "Ready, join and leave on the first page", "menu_ingame", k.on("menu_ingame"), "Shown", "Hidden"),
        k.pick("interface", "Mouse arrow", "menu_pointer", k.var("menu_pointer"), &[("Of the system", "0"), ("Ours", "1"), ("Ours, large", "2")]),
        k.pick("interface", "Pointer speed in the menu", "scr_cursor_sensitivity", k.var("scr_cursor_sensitivity"), &[("Slow", "0.5"), ("Of the system", "1"), ("Fast", "1.5"), ("Very fast", "2")]),
        k.pick("interface", "Colored symbols in what I type", "con_funchars_mode", k.var("con_funchars_mode"), &[("Ctrl and the key", "0"), ("Ctrl+Y turns them on", "1")]),
        k.toggle("interface", "Team messages with colors", "cl_sayfilter_sendboth", k.on("cl_sayfilter_sendboth"), "Also without them", "Sent once"),
        k.toggle("interface", "Save my settings", "cfg_autosave", k.on("cfg_autosave"), "At every change", "Only when I ask"),
        k.toggle("interface", "Daily copy of my settings", "cfg_backup", k.on("cfg_backup"), "On", "Off"),
        k.pick("interface", "Quit asks again", "cl_confirmquit", k.var("cl_confirmquit"), &[("Never", "0"), ("During a match", "2"), ("Always", "1")]),
        k.pick("interface", "New versions of QWNext", "cl_update", k.var("cl_update"), &[("Off", "0"), ("Install by itself", "1"), ("Ask me", "2")]),
        k.step("cfgs", "Import from ezQuake or unezQuake", k.t("Choose the file"), "", "cfg_import"),
        Opt { cmd: "cfg_reset undo".into(), ..k.step("cfgs", "Undo the last load", k.t("Undo"), "", "cfg_reset undo") },
        k.step("cfgs", "All settings at their defaults", k.t("Reset"), "", "cfg_reset"),
        k.step("cfgs", "Run a script (.cfg)", k.t("Type the name"), "", "edit exec"),
        k.step("interface", "Look for a new version now", k.t("Update"), "", "update"),
        k.toggle("interface", "Help with my hardware and fps", "share", kit.share == 1, "Sent", "Not sent"),
        k.step("interface", "Delete what I have sent", k.t("Delete"), "", "share_forget"),
        k.step("interface", "Something is missing? Check the files", k.t("Repair"), "", "repair"),
        k.pick("interface", "Time beside messages", "con_timestamps", k.var("con_timestamps"), &[("Off", "0"), ("12:30", "1"), ("12:30:59", "2")]),
        k.pick("video", "How far the map is drawn", "r_farclip", match k.real("r_farclip") {
            far if far >= 65536. => "65536",
            far if far >= 32768. => "32768",
            _ => "16384",
        }, &[("Normal", "16384"), ("Huge maps", "32768"), ("Farthest", "65536")]),
        k.pick("efeitos", "Very bright light", "r_bloom_tonemap", k.var("r_bloom_tonemap"), &[("Burns to white", "0"), ("Keeps its color", "1")]),
        k.pick("efeitos", "Light of shots and explosions", "gl_flashblend", if k.on("gl_flashblend") { "1" } else { "0" }, &[("On walls and floors", "0"), ("A ball of light, cheaper", "1")]),
        k.pick("video", "Light of the map", "gl_modulate", k.var("gl_modulate"), &[("Darker", "0.7"), ("As the map is", "1"), ("Brighter", "1.5"), ("Much brighter", "2"), ("Brightest", "3")]),
        k.pick("mundo", "Fog", "r_fx_fog", k.var("r_fx_fog"), &[("Off", "0"), ("Under water only", "2"), ("Everywhere", "1")]),
        k.pick("mundo", "Fog: how thick", "r_fx_fog_density", k.var("r_fx_fog_density"), &[("Light", "0.05"), ("Medium", "0.125"), ("Thick", "0.25"), ("Very thick", "0.5")]),
        k.pick("mundo", "Fog: color in the air", "r_fx_fog_color_air", &format!("\"{}\"", k.var("r_fx_fog_color_air")), &[("Dust", "\"153 128 103\""), ("Mist", "\"150 160 170\""), ("Night", "\"20 24 40\""), ("Swamp", "\"70 90 50\""), ("Hell", "\"110 30 10\"")]),
        k.toggle("video", "Map in screenshot names", "sshot_autoname", k.on("sshot_autoname"), "On", "Off"),
        k.pick("video", "When you switch window", "vid_minimize_on_focus_loss", k.var("vid_minimize_on_focus_loss"), &[("Automatic", ""), ("Minimize", "1"), ("Stay open", "0")]),
        k.toggle("video", "Download the map a demo needs", "demo_getmaps", k.on("demo_getmaps"), "On", "Off"),
        k.pick("video", "Frames per second of a demo's video", "demo_capture_fps", k.var("demo_capture_fps"), &[("30", "30"), ("60", "60"), ("120", "120"), ("240", "240"), ("480", "480")]),
        k.pick("video", "Screenshots saved as", "sshot_format", k.var("sshot_format"), &[("PNG", "png"), ("JPG", "jpg"), ("TGA", "tga")]),
        k.pick("video", "Contrast", "v_contrast", k.var("v_contrast"), &[("Normal", "1"), ("A little", "1.2"), ("More", "1.5"), ("Strong", "2")]),
        k.pick("video", "Priority in Windows", "sys_highpriority", k.var("sys_highpriority"), &[("Normal", "0"), ("High", "1"), ("Below normal", "-1")]),
        k.toggle("video", "Slow down when unfocused", "sys_inactivesleep", k.on("sys_inactivesleep"), "On", "Off"),
        k.toggle("som", "Sound when unfocused", "sys_inactivesound", s.inactive_sound, "On", "Muted"),
        k.pick("interface", "QTV delay", "qtv_buffertime", k.var("qtv_buffertime"), &[("Half a second", "0.5"), ("1 second", "1"), ("3 seconds", "3"), ("6 seconds", "6")]),
        k.pick("interface", "When a demo ends", "demo_autoplay", k.var("demo_autoplay"), &[("Stay at the score", "0"), ("Next in the folder", "1"), ("Play it again", "2")]),
        k.pick("interface", "Record my matches", "match_auto_record", k.var("match_auto_record"), &[("Off", "0"), ("Kept if I save", "1"), ("Always", "2")]),
        k.toggle("interface", "Picture of the final score", "match_auto_sshot", k.on("match_auto_sshot"), "On", "Off"),
        k.toggle("interface", "Save the console of each match", "match_auto_logconsole", k.on("match_auto_logconsole"), "On", "Off"),
        k.toggle("interface", "Also when spectating", "match_auto_spectating", k.on("match_auto_spectating"), "On", "Off"),
        k.toggle("interface", "Downloaded demos in small files", "demo_mvdz", k.on("demo_mvdz"), "A fifth of the size", "As they come"),
        k.folder("Folder for the demos", "demo_dir", "qwnext/demos"),
        k.folder("Folder for the screenshots", "sshot_dir", "qwnext/screenshots"),
        k.folder("Folder for the saved consoles", "log_dir", "qwnext/logs"),
        k.step("interface", "On-screen messages (seconds)", s.notify_time.to_string(), format!("con_notifytime {}", (s.notify_time - 1).max(1)), format!("con_notifytime {}", (s.notify_time + 1).min(20))),
        k.step("interface", "On-screen messages (lines)", s.notify_lines.to_string(), format!("_con_notifylines {}", (s.notify_lines - 1).max(0)), format!("_con_notifylines {}", (s.notify_lines + 1).min(16))),
        k.step("interface", "Console height", format!("{}%", s.con_size), format!("scr_consize {:.2}", (s.con_size - 5).max(10) as f32 / 100.), format!("scr_consize {:.2}", (s.con_size + 5).min(100) as f32 / 100.)),
        k.bar("interface", "Console opacity", "scr_conalpha", s.con_alpha as f32 / 100., 1., 1.),
        k.pick("interface", "Names in death messages", "scr_coloredfrags", k.var("scr_coloredfrags"), &[("Plain", "0"), ("Shirt color", "1"), ("Friend and enemy", "2")]),
        k.toggle("interface", "Messages: no weapon", "ignore_no_weapon", k.on("ignore_no_weapon"), "Hidden", "Shown"),
        k.toggle("interface", "Messages: not enough ammo", "ignore_not_enough_ammo", k.on("ignore_not_enough_ammo"), "Hidden", "Shown"),
        k.toggle("hud", "Tell when the server stops answering", "scr_netwarning", k.on("scr_netwarning"), "On", "Off"),
        k.pick("hud", "Net graph", "r_netgraph", k.var("r_netgraph"), &[("Off", "0"), ("Graph", "1"), ("Graph and numbers", "2")]),
        k.pick("hud", "Net graph corner", "r_netgraph_corner", k.var("r_netgraph_corner"), &[("Bottom right", "0"), ("Bottom left", "1"), ("Top right", "2"), ("Top left", "3")]),
        k.pick("hud", "Net graph size", "r_netgraph_scale", k.var("r_netgraph_scale"), &[("75%", "0.75"), ("100%", "1"), ("125%", "1.25"), ("150%", "1.5")]),
        k.toggle("hud", "Ping", "show_ping", s.show_ping, "Visible", "Hidden"),
        k.toggle("hud", "FPS counter", "show_fps", s.show_fps, "Visible", "Hidden"),
        k.words("mira", "Crosshair", "crosshair", ["Off", "Cross", "Dot", "Circle"].into_iter().zip(0..).map(|(name, n)| {
            let line = format!("crosshairvec 0; crosshair {n}{}", if n == 0 { "" } else { "; crosshairimage \"\"" });
            Swatch::word(line, !built && s.crosshair == n && (n == 0 || k.var("crosshairimage").is_empty()), k.t(name))
        }).collect()),
        k.words("mira", "Crosshair picture", "crosshairimage", kit.crosshairs.iter().map(|(name, file)| {
            let line = format!("crosshairvec 0; crosshairimage \"{name}\"{}", if s.crosshair != 0 { "" } else { "; crosshair 1" });
            Swatch::word(line, !built && s.crosshair != 0 && k.var("crosshairimage") == name, "").pictured(kit.crosshairs.len(), name, file, "mark")
        }).collect()),
        k.words("mira", "Crosshair size", "crosshairsize", [50u16, 75, 100, 150, 200, 300].into_iter().map(|n| {
            Swatch::word(format!("crosshairsize {:.2}", f32::from(n) / 100.), (s.cross_size * 100.).round() == f32::from(n), format!("{n}%"))
        }).collect()),
        k.bar("mira", "Crosshair opacity", "crosshairalpha", k.real("crosshairalpha"), 1., 1.),
        k.shapes(built),
        colors(k, "mira", "Crosshair color", "crosshaircolor", {
            let mut all: Vec<_> = ["#ffffffd0", "#ff3b3b", "#3bff6a", "#ffe23b", "#3bd8ff", "#ff3bd8"].into_iter().zip(0..).map(|(css, n)| Swatch::color(css, format!("crosshaircolor {n}"), s.cross_color == n)).collect();
            if s.cross_color > 5 {
                all.push(Swatch::color(css(s.cross_color), format!("crosshaircolor {}", Settings::cross_color_text(s.cross_color)), true));
            }
            all
        }),
        k.pick("interface", "Language", "language", &s.language, &[("English", "en"), ("Português (Brasil)", "pt-BR")]),
        k.words("letras", "Text font", "ui_font", kit.fonts.iter().map(|f| Swatch {
            look: "font",
            font: f.clone(),
            ..Swatch::word(format!("ui_font {f}"), s.ui_font == *f, "")
        }).collect()),
        k.words("letras", "Quake letters (charset)", "gl_consolefont", vec![
            Swatch::word("gl_consolefont off", s.charset == "off", k.t("Off")),
            Swatch::word("gl_consolefont original", s.charset == "original", k.t("Classic")),
        ]),
        k.words("letras", "Choose a charset", "gl_consolefont", kit.charsets.iter().filter(|c| *c != "off" && *c != "original").map(|c| Swatch {
            img: format!("game:textures/charsets/{c}.png"),
            look: "letters",
            ..Swatch::word(format!("gl_consolefont {c}"), s.charset == *c, if kit.charsets.len() > MOST_PICTURES { c.as_str() } else { "" })
        }).collect()),
        k.pick("interface", "Menu theme", "menu_theme", &s.menu_theme, &[("Classic", "classico"), ("Cinematic", "cinematica"), ("Esports", "esports"), ("Industrial", "industrial"), ("League", "qwleague")]),
        colors(k, "interface", "Menu color", "menu_color", {
            let swatch = |c| Swatch::color(css(c), format!("menu_color \"{}\"", Settings::rgb_text(c)), c == k.color);
            let mut all: Vec<_> = [MENU_BLUE as i32, 0x00b4d8, 0x14b88a, 0x3fae3f, 0xe0a800, 0xf07a14, 0xd83a3a, 0xe0409a, 0x8a4df0, 0x8a94a3].map(swatch).into();
            if all.iter().all(|w| !w.on) {
                all.push(swatch(k.color));
            }
            all
        }),
        k.mix("Menu color: red", 16),
        k.mix("Menu color: green", 8),
        k.mix("Menu color: blue", 0),
    ]
}
