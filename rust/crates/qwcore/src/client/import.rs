//! Brings the settings of ezQuake over: its `config.cfg` as lines for our console. Their file is only read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::config::{Config, is_name, is_text, key_name};
use super::defaults::{SETTINGS, VARIABLES};
use super::look::{LAST_COLOR, safe_skin};
use super::script::{leading, split, statements};

/// The largest file that is read.
pub const LARGEST: u64 = 4 << 20;

/// Settings with the name and the values that they have in ezQuake.
const SAME: [&str; 33] = [
    "sensitivity",
    "m_yaw",
    "m_pitch",
    "cl_maxfps",
    "cl_bob",
    "cl_nolerp",
    "r_dynamic",
    "r_fastsky",
    "r_fastturb",
    "scr_clock",
    "scr_autoid",
    "con_notifytime",
    "_con_notifylines",
    "scr_consize",
    "scr_conalpha",
    "team",
    "skin",
    "r_drawviewmodel",
    "sys_inactivesound",
    "gl_simpleitems",
    "gl_simpleitems_size",
    "gl_consolefont",
    "v_contentblend",
    "show_fps",
    "show_speed",
    "cl_r2g",
    "cl_safeswitch",
    "cl_nopred_weapon",
    "cl_predict_weaponsound",
    "cl_predict_projectiles",
    "cl_predict_beam",
    "cl_predict_buffer",
    "cl_predict_smoothview",
];
/// ezQuake paints with these only where `r_fastturb` or `r_fastsky` is on: without it they are the untouched defaults of a file.
const FLAT: [&str; 5] = [
    "r_watercolor",
    "r_slimecolor",
    "r_lavacolor",
    "r_telecolor",
    "r_skycolor",
];
/// Of the list of the team: they are read together, at the end.
const TEAM: [&str; 4] = [
    "hud_teaminfo_show",
    "scr_newhud",
    "gl_textureless",
    "r_drawflat",
];
const TEAM_PARTS: [&str; 13] = [
    "scale",
    "loc_width",
    "name_width",
    "low_health",
    "armor_style",
    "powerup_style",
    "flag_style",
    "weapon_style",
    "show_ammo",
    "show_countdown",
    "show_enemies",
    "show_self",
    "order",
];
const RULESETS: [&str; 6] = [
    "default",
    "smackdown",
    "smackdrive",
    "thunderdome",
    "qcon",
    "mtfl",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Import {
    /// Lines for our console, in the order of the file, with the colours last.
    pub commands: Vec<String>,
    /// Values that changed on the way.
    pub notes: Vec<String>,
    pub aliases: usize,
    /// Keys with commands that we do not know. They came along: the server may know them.
    pub binds: usize,
    /// Other files, which are not read.
    pub execs: usize,
    /// The names of the variables that we do not have.
    pub ignored: Vec<String>,
}

fn quote(text: &str) -> String {
    format!("\"{text}\"")
}

fn is_known(name: &str) -> bool {
    let setting = SETTINGS.iter().any(|(n, _)| *n == name);
    setting || VARIABLES.binary_search_by_key(&name, |(n, _)| n).is_ok()
}

/// `R G B`.
fn is_rgb(text: &str) -> bool {
    let parts = text.split_whitespace().map(str::parse::<u8>);
    parts.filter(Result::is_ok).count() == 3 && text.split_whitespace().count() == 3
}

fn whole(text: &str) -> i32 {
    leading(text) as i32
}

fn bit(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

/// ezQuake counts samples as they come; ours are powers of two.
fn power(text: &str, most: i32) -> i32 {
    let wanted = whole(text).clamp(1, most);
    1 << wanted.ilog2()
}

/// Halves of the colours of a side: ezQuake keeps -1 for "as it is" in each, and here both go together.
fn pair(own: [Option<i32>; 2]) -> Option<[i32; 2]> {
    let good = own.map(|c| c.filter(|c| *c >= 0));
    let [top, bottom] = [good[0].or(good[1])?, good[1].or(good[0])?];
    Some([top, bottom].map(|c| c.min(LAST_COLOR.into())))
}

/// `commands`: those that our console knows.
pub fn translate(text: &str, commands: &[&str]) -> Import {
    let mut out = Import::default();
    // of the team and of the enemy
    let mut sides = [[None; 2]; 2];
    let mut own = [None; 2];
    let mut fov: Option<String> = None;
    let (mut saw_fov, mut flat_turb, mut flat_sky) = (false, false, false);
    let mut flat = Vec::new();
    let mut team: BTreeMap<String, String> = BTreeMap::new();
    let mut ignored = BTreeSet::new();
    // the names first: a key may come before its alias
    let all = || text.lines().flat_map(statements).map(|s| split(&s));
    let aliases: BTreeSet<String> = all()
        .filter(|w| w.len() > 1 && w[0].eq_ignore_ascii_case("alias"))
        .map(|w| w[1].to_ascii_lowercase())
        .collect();
    let understood = |command: &str| {
        let c = command.to_ascii_lowercase();
        let name = c.trim_start_matches(['+', '-']);
        let ours = commands.contains(&c.as_str()) || is_known(&c) || SAME.contains(&c.as_str());
        ours || aliases.contains(&c) || c != name && Shellish::knows(name)
    };
    for w in all() {
        let Some(first) = w.first() else { continue };
        let mut key = first.to_ascii_lowercase();
        let value = w.get(1).map_or("", String::as_str);
        let (one, some) = (w.len() == 2, w.len() > 1);
        let on = leading(value) != 0.0;
        let mut put = |line: String| out.commands.push(line);
        if key == "con_notifylines" {
            key = "_con_notifylines".to_owned(); // its name in newer versions
        }
        match key.as_str() {
            "r_fastturb" => flat_turb = on,
            "r_fastsky" => flat_sky = on,
            _ => {}
        }
        let of_list = key.starts_with("scr_teaminfo");
        if one && (of_list || TEAM.contains(&key.as_str())) {
            team.insert(key.clone(), value.to_owned());
            if (of_list || key == "gl_textureless") && !is_known(&key) {
                continue;
            }
        }
        if one && FLAT.contains(&key.as_str()) && is_rgb(value) {
            flat.push((key == "r_skycolor", format!("{key} {}", quote(value))));
            continue;
        }
        let own_name = SETTINGS.iter().any(|(n, _)| *n == key);
        match key.as_str() {
            "bind" if w.len() == 3 => {
                let name = key_name(value).filter(|_| is_text(&w[2]));
                let known = statements(&w[2]).iter().all(|part| {
                    let part = split(part);
                    part.first().is_some_and(|c| understood(c))
                });
                if let Some(name) = &name {
                    put(format!("bind {name} {}", quote(&w[2])));
                }
                out.binds += usize::from(name.is_none() || !known);
            }
            "bind" | "unbind" | "unbindall" => out.binds += 1,
            "alias" if w.len() == 3 && is_name(value) && is_text(&w[2]) => {
                let name = value.to_ascii_lowercase();
                put(format!("alias {name} {}", quote(&w[2])));
                out.aliases += 1;
            }
            "alias" => {}
            "set" | "setinfo" if w.len() == 3 && is_name(value) && is_text(&w[2]) => {
                put(format!("{key} {value} {}", quote(&w[2])));
            }
            "tp_took" | "tp_pickup" | "tp_point" if some => {
                let names = w[1..].join(" ").to_ascii_lowercase();
                put(format!("set {key} {}", quote(&names)));
            }
            // its default, written in every file: nobody chose it
            "cl_net_clientport" if whole(value) == 27001 => {}
            "gl_particle_blood_color" | "r_explosion_color" if one => {
                if value != "90 47 207" && is_rgb(value) {
                    let ours = if key.starts_with('g') {
                        "fx_blood_color"
                    } else {
                        "fx_explosion_color"
                    };
                    put(format!("set {ours} {}", quote(value)));
                }
            }
            "r_part_density" if one => put(format!("set fx_amount {}", quote(value))),
            "r_part_rain" if one => put(format!("set gl_weather_rain {}", bit(on))),
            "scr_newhud" if one => {
                if on {
                    put("hud_style ezquake".to_owned());
                }
            }
            "w_switch" | "b_switch" if one => put(format!("setinfo {key} {}", quote(value))),
            "mtu" | "gender" if one => {
                if !value.is_empty() {
                    put(format!("setinfo {key} {}", quote(value)));
                }
            }
            // the others are drawings of its own
            "crosshair" if one => put(format!("crosshair {}", whole(value).clamp(0, 1))),
            "crosshairsize" if one => put(format!("crosshairsize {}", quote(value))),
            "crosshaircolor" => {
                let color = w[1..].join(" ");
                if is_rgb(&color) {
                    put(format!("crosshaircolor {}", quote(&color)));
                }
            }
            "topcolor" | "bottomcolor" if one => {
                own[usize::from(key.starts_with('b'))] = Some(whole(value).max(0));
            }
            "viewsize" if one => put(format!("set scr_viewsize {}", quote(value))),
            "gl_contrast" if one => put(format!("set v_contrast {}", quote(value))),
            "gl_colorlights" if one => put(format!("r_colorlights {}", bit(on))),
            "gl_externaltextures_world" if one => put(format!("r_newart_world {}", bit(on))),
            // 2 is one more kind of its own
            "cl_fakeshaft" if one => {
                let most = if leading(value) > 1.0 { "1" } else { value };
                put(format!("cl_fakeshaft {}", quote(most)));
            }
            "ruleset" if one => {
                let name = value.to_ascii_lowercase();
                if RULESETS.contains(&name.as_str()) {
                    put(format!("ruleset {name}"));
                }
            }
            // the other way round there: 1 is through the eyes
            "cl_chasecam" if one => put(format!("cl_chasecam {}", bit(!on))),
            "exec" => out.execs += 1,
            "name" if some => put(format!("name {}", quote(value))),
            "default_fov" if some => fov = Some(value.to_owned()),
            "fov" if some => {
                saw_fov = true;
                let wanted = (leading(value) + 0.5) as i32;
                let now = wanted.clamp(60, 140);
                if now != wanted {
                    out.notes.push(format!("fov {value} -> {now}"));
                }
                put(format!("fov {now}"));
            }
            "vid_vsync" if some => put(format!("vsync {}", bit(on))),
            "vid_fullscreen" if some => put(format!("fullscreen {}", bit(on))),
            "gl_gamma" if some => {
                put(format!("gamma {:.2}", leading(value).clamp(0.3, 1.0)));
            }
            "volume" | "s_volume" if some => {
                put(format!("volume {:.2}", leading(value).clamp(0.0, 1.0)));
            }
            "gl_turbalpha" if some => {
                let alpha = leading(value).clamp(0.1, 1.0);
                put(format!("r_wateralpha {alpha:.2}"));
            }
            "gl_anisotropy" if some => put(format!("r_anisotropy {}", power(value, 16))),
            "gl_multisamples" | "vid_framebuffer_multisample" if some => {
                let count = power(value, 8);
                put(format!("r_msaa {}", if count == 1 { 0 } else { count }));
            }
            "gl_no24bit" if some => put(format!("r_newart {}", bit(!on))),
            "noskins" if some => {
                if value == "2" {
                    let why = "noskins 2 -> 0 (here \"show\" and \"download\" go together)";
                    out.notes.push(why.to_owned());
                }
                put(format!("noskins {}", bit(value == "1")));
            }
            "teamskin" | "enemyskin" => {
                let name = safe_skin(value.as_bytes());
                if !value.is_empty() && name.is_empty() {
                    out.notes.push(format!("{key} -> off (invalid name)"));
                }
                put(format!("{key} {}", quote(&name)));
            }
            "teamtopcolor" | "teambottomcolor" | "enemytopcolor" | "enemybottomcolor" => {
                let side = &mut sides[usize::from(key.starts_with('e'))];
                side[usize::from(key.contains("bottom"))] = Some(whole(value));
            }
            _ if one && own_name && SAME.contains(&key.as_str()) => {
                put(format!("{key} {}", quote(value)));
            }
            _ if one && (is_known(&key) || key.starts_with("loc_name_")) => {
                put(format!("set {key} {}", quote(value)));
            }
            _ if one && SAME.contains(&key.as_str()) => put(format!("{key} {}", quote(value))),
            _ => {
                if ignored.insert(key.clone()) {
                    out.ignored.push(key);
                }
            }
        }
    }
    out.commands.extend(list_of_team(&team));
    let is = |name: &str| team.get(name).is_some_and(|v| leading(v) != 0.0);
    if is("gl_textureless") && !is("r_drawflat") {
        // one colour of each texture, without the tints of r_drawflat
        let lines = [
            "set r_drawflat \"1\"",
            "set r_floorcolor \"\"",
            "set r_wallcolor \"\"",
        ];
        out.commands.extend(lines.map(str::to_owned));
    }
    let flat = flat
        .into_iter()
        .filter(|(sky, _)| if *sky { flat_sky } else { flat_turb });
    out.commands.extend(flat.map(|(_, line)| line));
    if let Some(fov) = fov.filter(|_| !saw_fov) {
        let fov = ((leading(&fov) + 0.5) as i32).clamp(60, 140);
        out.commands.push(format!("fov {fov}"));
    }
    if let Some([top, bottom]) = pair(own) {
        out.commands.push(format!("color \"{top} {bottom}\""));
    }
    for (side, name) in sides.into_iter().zip(["teamcolor", "enemycolor"]) {
        if side == [None; 2] {
            continue;
        }
        let Some([top, bottom]) = pair(side) else {
            out.commands.push(format!("{name} off"));
            continue;
        };
        if side != [Some(top), Some(bottom)] {
            let was = side.map(|c| c.unwrap_or(-1));
            let note = format!("{name} {} {} -> {top} {bottom}", was[0], was[1]);
            out.notes.push(note);
        }
        out.commands.push(format!("{name} \"{top} {bottom}\""));
    }
    out
}

/// The words after a `+` that every client knows.
struct Shellish;

impl Shellish {
    fn knows(name: &str) -> bool {
        const HELD: [&str; 19] = [
            "attack",
            "back",
            "fire",
            "fire_ar",
            "forward",
            "jump",
            "left",
            "lookdown",
            "lookup",
            "movedown",
            "moveleft",
            "moveright",
            "moveup",
            "right",
            "showscores",
            "showteamscores",
            "speed",
            "strafe",
            "zoom",
        ];
        HELD.contains(&name)
    }
}

/// Which list of the team there was, and where.
fn list_of_team(team: &BTreeMap<String, String>) -> Vec<String> {
    let is = |name: &str| team.get(name).is_some_and(|v| leading(v) != 0.0);
    let mut out = Vec::new();
    let mut put = |name: &str, value: &str| out.push(format!("set {name} {}", quote(value)));
    let right = !team.contains_key("scr_teaminfo_align_right") || is("scr_teaminfo_align_right");
    if is("scr_newhud") && is("hud_teaminfo_show") {
        put("hud_team", "3");
    } else if is("scr_teaminfo") && is("scr_newhud") {
        // the list that is not an element: the element in its place
        put("hud_team", "3");
        let had = |name: &str| team.get(name).map_or(0, |v| whole(v)).clamp(-9999, 9999);
        put("hud_teaminfo_show", "1");
        put("hud_teaminfo_place", "screen");
        put("hud_teaminfo_align_x", if right { "right" } else { "left" });
        put("hud_teaminfo_align_y", "center");
        let x = had("scr_teaminfo_x") + if right { -8 } else { 8 };
        put("hud_teaminfo_pos_x", &x.to_string());
        let y = had("scr_teaminfo_y") + 55;
        put("hud_teaminfo_pos_y", &y.to_string());
        for part in TEAM_PARTS {
            if let Some(value) = team.get(&format!("scr_teaminfo_{part}")) {
                let part = if part == "order" { "layout" } else { part };
                put(&format!("hud_teaminfo_{part}"), value);
            }
        }
    } else if is("scr_teaminfo") {
        put("hud_team", if right { "2" } else { "1" });
    } else if team.contains_key("scr_teaminfo") {
        put("hud_team", "0");
    }
    out
}

/// The settings files of the ezQuakes that are installed in the usual places, and in the folder of the game: their main one, or
/// the newest. Only names and dates are looked at.
pub fn find(base: &Path) -> Vec<PathBuf> {
    let mut roots = vec![base.to_owned()];
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        places.extend(('C'..='H').map(|c| PathBuf::from(format!("{c}:\\"))));
        let drives = places.clone();
        for folder in ["Games", "Jogos", "Program Files", "Program Files (x86)"] {
            places.extend(drives.iter().map(|d| d.join(folder)));
        }
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    if let Some(home) = home.map(PathBuf::from) {
        places.push(home.join("Documents"));
        places.push(home.join("Desktop"));
        places.push(home.join("Games"));
        places.push(home);
    }
    for place in places {
        for name in ["nQuake", "ezQuake", "unezQuake", "Quake", ".ezquake"] {
            roots.push(place.join(name));
        }
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for root in roots {
        let folder = root.join("ezquake").join("configs");
        let main = folder.join("config.cfg");
        let found = if main.is_file() {
            Some(main)
        } else {
            newest(&folder)
        };
        if let Some(found) = found.filter(|f| !out.contains(f)) {
            out.push(found);
        }
    }
    out
}

fn newest(folder: &Path) -> Option<PathBuf> {
    let files = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path());
    let files = files.filter(|f| f.is_file() && f.extension().is_some_and(|e| e == "cfg"));
    files.max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok())
}

/// The text of such a file. `None`: not there, or too large.
pub fn read(file: &Path) -> Option<Vec<u8>> {
    let size = file
        .metadata()
        .ok()
        .filter(std::fs::Metadata::is_file)?
        .len();
    (size <= LARGEST)
        .then(|| std::fs::read(file).ok())
        .flatten()
}

/// How many of the lines change something, over the settings that there are.
pub fn changes(import: &Import, config: &Config) -> usize {
    let differs = |line: &&String| {
        let words = split(line);
        let (name, value) = match &words[..] {
            [set, name, value] if set == "set" => (name, value),
            [name, value] => (name, value),
            _ => return true,
        };
        config.get(name) != Some(value.as_str())
    };
    import.commands.iter().filter(differs).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        translate(text, &["impulse", "say_team"]).commands
    }

    #[test]
    fn a_file_of_ezquake() {
        let text = "// ezQuake\r\nsensitivity 3.5 // slow\r\nfov \"150\"\nbind mouse1 \"+attack\"\n\
            bind f1 \"+rl; nothing\"\nalias +rl \"impulse 7; +attack\"\nexec other.cfg\nno_such_thing 800\nno_such_thing 900\n\
            topcolor 4\nbottomcolor 13\nenemytopcolor 4\nenemybottomcolor -1\nteamtopcolor -1\nteambottomcolor -1\n\
            gl_no24bit 1\ngl_multisamples 6\ncl_chasecam 1\nr_watercolor \"1 2 3\"\nr_skycolor \"4 5 6\"\nr_fastsky 1\n";
        let i = translate(text, &["impulse"]);
        assert_eq!(
            i.commands,
            [
                "sensitivity \"3.5\"",
                "fov 140",
                "bind mouse1 \"+attack\"",
                "bind f1 \"+rl; nothing\"",
                "alias +rl \"impulse 7; +attack\"",
                "r_newart 0",
                "r_msaa 4",
                "cl_chasecam 0",
                "r_fastsky \"1\"",
                "r_skycolor \"4 5 6\"",
                "color \"4 13\"",
                "teamcolor off",
                "enemycolor \"4 4\"",
            ]
        );
        assert_eq!(i.notes, ["fov 150 -> 140", "enemycolor 4 -1 -> 4 4"]);
        assert_eq!((i.aliases, i.binds, i.execs), (1, 1, 1));
        assert_eq!(i.ignored, ["no_such_thing"]);
    }

    #[test]
    fn the_list_of_the_team() {
        assert_eq!(lines("scr_teaminfo 1"), ["set hud_team \"2\""]);
        assert_eq!(
            lines("scr_teaminfo 1\nscr_teaminfo_align_right 0"),
            ["set hud_team \"1\""]
        );
        let all =
            lines("scr_newhud 1\nscr_teaminfo 1\nscr_teaminfo_x 3\nscr_teaminfo_order \"%n\"");
        assert_eq!(all[..2], ["hud_style ezquake", "set hud_team \"3\""]);
        assert!(all.contains(&"set hud_teaminfo_pos_x \"-5\"".to_owned()));
        assert!(all.contains(&"set hud_teaminfo_layout \"%n\"".to_owned()));
    }

    #[test]
    fn nothing_breaks_it() {
        for text in [
            "\"",
            ";;;",
            "bind",
            "bind a",
            "alias",
            "crosshaircolor",
            "fov x",
            "set a",
        ] {
            _ = translate(text, &[]);
        }
        assert!(lines("alias \"a b\" x").is_empty());
        assert_eq!(lines("setinfo ls 5"), ["setinfo ls \"5\""]);
    }
}
