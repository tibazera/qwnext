//! Client settings (`qwnext.cfg`), validators, sections, and atomic save/load
//! matching `src/client/settings.cpp`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::client::console::Console;
use crate::client::script::script_defaults;

pub use super::looks::{LAST_COLOR, bottom_of, color_pair, top_of};
pub const OWN_COLOR: i32 = 1 << 24;
pub const PART_MARK: &str = "// QWNext, one part: ";
pub const RULESETS: [&str; 6] = [
    "default",
    "smackdown",
    "smackdrive",
    "thunderdome",
    "qcon",
    "mtfl",
];
pub const COLOR_KEYS: [&str; 6] = [
    "r_watercolor",
    "r_slimecolor",
    "r_lavacolor",
    "r_telecolor",
    "r_skycolor",
    "r_underwatercolor",
];

pub fn bob_size(v: &str) -> f32 {
    let f = v.parse::<f32>().unwrap_or(0.0);
    if !f.is_finite() || f <= 0.0 {
        0.0
    } else if f >= 0.5 {
        0.02
    } else if f > 0.1 {
        0.1
    } else {
        f
    }
}

pub fn bob_text(f: f32) -> String {
    let s = format!("{f:.6}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn safe_skin_name(s: &str) -> String {
    if s == "base"
        || s.contains("..")
        || s.len() > 32
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        String::new()
    } else {
        s.to_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgTrigger {
    pub alias: String,
    pub text: String,
    pub level: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vars {
    map: BTreeMap<String, String>,
    version: u64,
}

impl Vars {
    fn bump(&mut self) {
        static LAST: AtomicU64 = AtomicU64::new(0);
        self.version = LAST.fetch_add(1, Ordering::Relaxed) + 1;
    }

    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.bump();
        self.map.insert(key.into(), value.into());
    }

    pub fn remove(&mut self, key: &str) -> Option<String> {
        self.bump();
        self.map.remove(key)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(String::as_str)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &String)> {
        self.map.iter()
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub name: String,
    pub fullscreen: bool,
    pub show_hud: bool,
    pub vsync: bool,
    pub low_latency: i32,
    pub fov: i32,
    pub render_scale: i32,
    pub no_skins: bool,
    pub team_skin: String,
    pub enemy_skin: String,
    pub team_color: i32,
    pub enemy_color: i32,
    pub volume: f32,
    pub spectator: bool,
    pub gamma: f32,
    pub sensitivity: f32,
    pub language: String,
    pub menu_theme: String,
    pub ui_font: String,
    pub team: String,
    pub skin: String,
    pub top_color: i32,
    pub bottom_color: i32,
    pub show_fps: bool,
    pub show_clock: bool,
    pub view_bob: f32,
    pub no_lerp: bool,
    pub fake_shaft: f32,
    pub auto_id: i32,
    pub notify_time: i32,
    pub notify_lines: i32,
    pub m_yaw: f32,
    pub m_pitch: f32,
    pub invert_mouse: bool,
    pub chase_cam: bool,
    pub fast_sky: bool,
    pub fast_turb: bool,
    pub show_ping: bool,
    pub show_speed: bool,
    pub gfx_preset: String,
    pub inactive_sound: bool,
    pub always_run: bool,
    pub dynamic_lights: bool,
    pub fullbright: bool,
    pub color_lights: bool,
    pub sky3d: bool,
    pub new_world: i32,
    pub new_weapons: i32,
    pub new_items: i32,
    pub new_players: i32,
    pub weapon_skins: BTreeMap<String, String>,
    pub model_art: BTreeMap<String, i32>,
    pub simple_items: bool,
    pub simple_size: f32,
    pub hud_style: String,
    pub charset: String,
    pub ruleset: String,
    pub water_alpha: i32,
    pub map_colors: [i32; 6],
    pub content_blend: i32,
    pub favourites: Vec<String>,
    pub fsr: i32,
    pub msaa: i32,
    pub anisotropy: i32,
    pub bloom: bool,
    pub particles: i32,
    pub con_size: i32,
    pub con_alpha: i32,
    pub draw_view_model: f32,
    pub max_fps: i32,
    pub cross_size: f32,
    pub cross_color: i32,
    pub crosshair: i32,
    pub triggers: Vec<MsgTrigger>,
    pub aliases: BTreeMap<String, String>,
    pub info: BTreeMap<String, String>,
    pub vars: Vars,
    pub cast_binds: BTreeMap<String, String>,
    pub binds: BTreeMap<String, String>,
    pub module: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        let module = [
            ("cl_csqc", "1"),
            ("cl_nopred_weapon", "0"),
            ("cl_predict_weaponsound", "1"),
            ("cl_predict_projectiles", "1"),
            ("cl_predict_beam", "1"),
            ("cl_predict_hook", "1"),
            ("cl_predict_knockback", "1"),
            ("cl_predict_teleport", "1"),
            ("cl_predict_smoothview", "1"),
            ("cl_predict_sound", "1"),
            ("cl_predict_buffer", "1"),
            ("cl_predict_debug", "0"),
            ("cl_pext_ezcsqc", "1"),
            ("cl_predict_players", "1"),
            ("cl_predict_half", "0"),
            ("cl_predict_scale", "1"),
            ("cl_predict_lerp", "2"),
            ("_cl_predict_lerp_time", "40"),
            ("cl_nopred", "0"),
            ("cl_predict_explosions", "1"),
            ("cl_predict_legacy", "0"),
            ("cl_r2g", "0"),
            ("cl_gunx", "0"),
            ("cl_guny", "0"),
            ("cl_gunz", "0"),
            ("cl_gunanglex", "0"),
            ("cl_gunangley", "0"),
            ("cl_gunanglez", "0"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        Self {
            name: "qwnext".to_string(),
            fullscreen: false,
            show_hud: true,
            vsync: false,
            low_latency: 1,
            fov: 90,
            render_scale: 100,
            no_skins: false,
            team_skin: String::new(),
            enemy_skin: String::new(),
            team_color: -1,
            enemy_color: -1,
            volume: 0.7,
            spectator: false,
            gamma: 0.7,
            sensitivity: 3.0,
            language: "en".to_string(),
            menu_theme: "qwleague".to_string(),
            ui_font: "DejaVu Sans".to_string(),
            team: String::new(),
            skin: String::new(),
            top_color: 0,
            bottom_color: 0,
            show_fps: true,
            show_clock: false,
            view_bob: 0.02,
            no_lerp: false,
            fake_shaft: 1.0,
            auto_id: 5,
            notify_time: 4,
            notify_lines: 4,
            m_yaw: 0.022,
            m_pitch: 0.022,
            invert_mouse: false,
            chase_cam: false,
            fast_sky: false,
            fast_turb: false,
            show_ping: false,
            show_speed: false,
            gfx_preset: "qwnext".to_string(),
            inactive_sound: true,
            always_run: true,
            dynamic_lights: true,
            fullbright: false,
            color_lights: true,
            sky3d: true,
            new_world: 1,
            new_weapons: 1,
            new_items: 1,
            new_players: 1,
            weapon_skins: BTreeMap::new(),
            model_art: BTreeMap::new(),
            simple_items: false,
            simple_size: 16.0,
            hud_style: "arena".to_string(),
            charset: "off".to_string(),
            ruleset: "default".to_string(),
            water_alpha: 60,
            map_colors: [-1; 6],
            content_blend: 50,
            favourites: Vec::new(),
            fsr: 1,
            msaa: 0,
            anisotropy: 16,
            bloom: true,
            particles: 2,
            con_size: 45,
            con_alpha: 95,
            draw_view_model: 1.0,
            max_fps: 0,
            cross_size: 1.0,
            cross_color: 0,
            crosshair: 1,
            triggers: Vec::new(),
            aliases: BTreeMap::new(),
            info: BTreeMap::new(),
            vars: Vars::default(),
            binds: BTreeMap::new(),
            cast_binds: BTreeMap::new(),
            module,
        }
    }
}

fn parse_range(text: &str, lo: i32, hi: i32) -> Option<i32> {
    let v: i32 = text.parse().ok()?;
    (lo..=hi).contains(&v).then_some(v)
}

fn own_look(preset: &str) -> bool {
    matches!(preset, "qwnext" | "alto" | "maximo")
}

fn pct(p: i32) -> String {
    format!("{:.2}", f64::from(p) / 100.0)
}

impl Settings {
    pub const FOV_MIN: i32 = 60;
    pub const FOV_MAX: i32 = 140;
    pub const SCALE_MIN: i32 = 25;
    pub const SCALE_MAX: i32 = 200;

    pub fn parse_fov(text: &str) -> Option<i32> {
        parse_range(text, Self::FOV_MIN, Self::FOV_MAX)
    }

    pub fn parse_scale(text: &str) -> Option<i32> {
        parse_range(text, Self::SCALE_MIN, Self::SCALE_MAX)
    }

    pub fn parse_colors(text: &str) -> Option<i32> {
        if text == "off" {
            return Some(-1);
        }
        let mut parts = text.split(' ');
        let t: i32 = parts.next()?.parse().ok()?;
        let b: i32 = match parts.next() {
            Some(s) => s.parse().ok()?,
            None => t,
        };
        if parts.next().is_some()
            || !(0..=LAST_COLOR).contains(&t)
            || !(0..=LAST_COLOR).contains(&b)
        {
            return None;
        }
        Some(color_pair(t, b))
    }

    pub fn colors_text(c: i32) -> String {
        if c < 0 {
            "off".to_string()
        } else {
            format!("{} {}", top_of(c), bottom_of(c))
        }
    }

    pub fn clean_name(s: &str) -> String {
        s.bytes()
            .filter(|&b| (32..127).contains(&b) && !matches!(b, b'"' | b'\\' | b'$' | b';' | b'#'))
            .take(15)
            .map(|b| b as char)
            .collect()
    }

    pub fn send_name(&self) -> &str {
        if self.name.bytes().all(|b| b == b' ') {
            "qwnext"
        } else {
            &self.name
        }
    }

    pub fn parse_volume(text: &str) -> Option<f32> {
        let v: f32 = text.parse().ok()?;
        (v.is_finite() && (0.0..=1.0).contains(&v)).then_some(v)
    }

    pub fn parse_gamma(text: &str) -> Option<f32> {
        let v: f32 = text.parse().ok()?;
        (v.is_finite() && (0.3..=1.0).contains(&v)).then_some(v)
    }

    pub fn parse_sensitivity(text: &str) -> Option<f32> {
        let v: f32 = text.parse().ok()?;
        (v.is_finite() && (0.1..=50.0).contains(&v)).then_some(v)
    }

    pub fn parse_max_fps(text: &str) -> Option<i32> {
        let v: i32 = text.parse().ok()?;
        (v == 0 || (30..=10_000).contains(&v)).then_some(v)
    }

    pub fn parse_water_alpha(text: &str) -> Option<i32> {
        let v: f32 = text.parse().ok()?;
        (v.is_finite() && (0.1..=1.0).contains(&v)).then_some((v * 100.0 + 0.5) as i32)
    }

    pub fn parse_power(text: &str, most: i32) -> Option<i32> {
        let mut v = 0;
        while v <= most {
            if text == v.to_string() {
                return Some(v);
            }
            v = if v == 0 { 1 } else { v * 2 };
        }
        None
    }

    pub fn parse_rgb(text: &str) -> Option<i32> {
        let mut words = text.split_whitespace();
        let first = words.next()?;
        if first == "off" {
            return words.next().is_none().then_some(-1);
        }
        let mut c = 0i32;
        for (i, w) in std::iter::once(first).chain(words.by_ref()).enumerate() {
            if i >= 3 || w.len() > 3 || !w.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let n: i32 = w.parse().ok()?;
            if n > 255 {
                return None;
            }
            c = (c << 8) | n;
            if i == 2 {
                return words.next().is_none().then_some(c);
            }
        }
        None
    }

    pub fn rgb_text(c: i32) -> String {
        if c < 0 {
            "off".to_string()
        } else {
            format!("{} {} {}", (c >> 16) & 255, (c >> 8) & 255, c & 255)
        }
    }

    pub fn cross_color_of(v: &str) -> i32 {
        if v.len() == 1 && (b'0'..=b'5').contains(&v.as_bytes()[0]) {
            return i32::from(v.as_bytes()[0] - b'0');
        }
        match Self::parse_rgb(v) {
            Some(c) if c >= 0 => OWN_COLOR | c,
            _ => -1,
        }
    }

    pub fn cross_color_text(c: i32) -> String {
        if c >= OWN_COLOR {
            Self::rgb_text(c & 0xff_ffff)
        } else {
            c.to_string()
        }
    }

    pub fn parse_theme(text: &str) -> Option<String> {
        let t = text.trim();
        if t.is_empty() || t.len() > 24 || !t.bytes().all(|b| b.is_ascii_lowercase()) {
            return None;
        }
        Some(t.to_string())
    }

    pub fn key_name(name: &str) -> Option<String> {
        const NAMED: &[&str] = &[
            "tab",
            "enter",
            "escape",
            "space",
            "backspace",
            "uparrow",
            "downarrow",
            "leftarrow",
            "rightarrow",
            "alt",
            "ctrl",
            "shift",
            "ins",
            "del",
            "pgdn",
            "pgup",
            "home",
            "end",
            "pause",
            "capslock",
            "kp_home",
            "kp_uparrow",
            "kp_pgup",
            "kp_leftarrow",
            "kp_5",
            "kp_rightarrow",
            "kp_end",
            "kp_downarrow",
            "kp_pgdn",
            "kp_enter",
            "kp_ins",
            "kp_del",
            "kp_slash",
            "kp_minus",
            "kp_plus",
            "kp_star",
            "mouse1",
            "mouse2",
            "mouse3",
            "mouse4",
            "mouse5",
            "mwheelup",
            "mwheeldown",
            "f1",
            "f2",
            "f3",
            "f4",
            "f5",
            "f6",
            "f7",
            "f8",
            "f9",
            "f10",
            "f11",
            "f12",
        ];
        let n = name.to_ascii_lowercase();
        let single = n.len() == 1
            && n.as_bytes()[0] > b' '
            && n.as_bytes()[0] < 127
            && !matches!(n.as_bytes()[0], b'"' | b';' | b'`');
        if single || NAMED.contains(&n.as_str()) {
            Some(n)
        } else {
            None
        }
    }

    pub fn script_name(s: &str) -> bool {
        !s.is_empty()
            && s.len() < 64
            && s.bytes()
                .all(|b| b > b' ' && !matches!(b, b'"' | b';' | b'$' | b'\\'))
    }

    pub fn info_text(s: &str) -> bool {
        s.len() < 64 && !s.contains(['\\', '"', '\r', '\n'])
    }

    pub fn address(s: &str) -> bool {
        let Some(c) = s.find(':') else {
            return false;
        };
        s.len() < 128
            && c > 0
            && c + 1 < s.len()
            && s[c + 1..].bytes().all(|b| b.is_ascii_digit())
            && s[..c]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    }

    pub fn cfg_name(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 64
            && name != "qwnext"
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }

    pub const CAST_ACTIONS: &[(&str, &str, &str)] = &[
        ("Player 1", "viewer_cam 1", "1"),
        ("Player 2", "viewer_cam 2", "2"),
        ("Player 3", "viewer_cam 3", "3"),
        ("Player 4", "viewer_cam 4", "4"),
        ("Player 5", "viewer_cam 5", "5"),
        ("Player 6", "viewer_cam 6", "6"),
        ("Player 7", "viewer_cam 7", "7"),
        ("Player 8", "viewer_cam 8", "8"),
        ("Next player", "track next", "e"),
        ("Previous player", "track prev", "q"),
        ("Who killed this player", "trackkiller", "k"),
        ("Automatic camera", "autotrack", "a"),
        ("Automatic, with split", "viewer_auto", "s"),
        ("Free camera", "track off", "f"),
        ("One view", "viewer_split off", "z"),
        ("Two views", "viewer_split 2", "x"),
        ("Four, both teams", "viewer_split mix", "c"),
        ("Team 1", "viewer_split a", "v"),
        ("Team 2", "viewer_split b", "b"),
        ("Broadcast HUD", "viewer_broadcast", "h"),
        ("Small map", "viewer_hud map", "m"),
        ("Through walls", "toggle gl_spec_xray", "w"),
        ("Scoreboard (hold)", "+showscores", "tab"),
        ("Pause", "viewer_pause", "p"),
        ("Previous kill", "demo_jump_kill back", "j"),
        ("Next kill", "demo_jump_kill", "l"),
        ("Screenshot", "screenshot", "f12"),
    ];
    pub fn cast_line(&self, key: &str) -> &str {
        if let Some(line) = self.cast_binds.get(key) {
            return line;
        }
        for &(_, cmd, k) in Self::CAST_ACTIONS {
            if key == k {
                return if self.cast_keys(cmd) == key { cmd } else { "" };
            }
        }
        self.binds
            .get(key)
            .map(String::as_str)
            .filter(|line| {
                matches!(
                    *line,
                    "screenshot" | "toggleconsole" | "togglemenu" | "+showscores"
                )
            })
            .unwrap_or_default()
    }
    pub fn cast_keys(&self, cmd: &str) -> String {
        let keys: Vec<_> = self
            .cast_binds
            .iter()
            .filter(|(_, line)| *line == cmd)
            .map(|(k, _)| k.as_str())
            .collect();
        if keys.is_empty() {
            for &(_, line, key) in Self::CAST_ACTIONS {
                if cmd == line && !self.cast_binds.contains_key(key) {
                    return key.into();
                }
            }
        }
        keys.join(", ")
    }
    pub fn bind_cast(&mut self, cmd: &str, key: &str) {
        self.cast_binds.retain(|_, line| line != cmd);
        if !key.is_empty() {
            self.cast_binds.insert(key.into(), cmd.into());
            return;
        }
        for &(_, line, k) in Self::CAST_ACTIONS {
            if line == cmd {
                self.cast_binds.entry(k.into()).or_default();
            }
        }
    }
    pub fn set_new_art(&mut self, key: &str, value: &str) -> bool {
        let art = match key {
            "r_newart_world" => &mut self.new_world,
            "r_newart_weapons" => &mut self.new_weapons,
            "r_newart_items" => &mut self.new_items,
            "r_newart_players" => &mut self.new_players,
            _ => return false,
        };
        *art = match value {
            "2" => 1,
            "5" if matches!(key, "r_newart_world" | "r_newart_players") => 1,
            "6" if key == "r_newart_world" => 6,
            "0" | "1" | "3" | "4" | "5" => i32::from(value.as_bytes()[0] - b'0'),
            _ => return false,
        };
        true
    }
    fn skin_id(id: &str) -> bool {
        (1..=24).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    }
    pub fn set_weapon_skin(&mut self, text: &str) -> bool {
        let Some((weapon, id)) = text.split_once(' ') else {
            return false;
        };
        if !Self::skin_id(id)
            || !matches!(
                weapon,
                "axe" | "sg" | "ssg" | "ng" | "sng" | "gl" | "rl" | "lg"
            )
        {
            return false;
        }
        let id = match id {
            "qwnext" => {
                self.weapon_skins.remove(weapon);
                return true;
            }
            "moderno-ouro" => "moderno",
            "new" => "remastered",
            _ => id,
        };
        self.weapon_skins.insert(weapon.into(), id.into());
        true
    }
    pub fn set_model_art(&mut self, text: &str) -> bool {
        let Some((model, id)) = text.split_once(' ') else {
            return false;
        };
        if !Self::skin_id(model) {
            return false;
        }
        let art = match id {
            "off" => {
                self.model_art.remove(model);
                return true;
            }
            "quake" => 0,
            "new" | "remastered" => 1,
            "nquake" => 3,
            "camquake" => 4,
            "faithful" => 5,
            _ => return false,
        };
        self.model_art.insert(model.into(), art);
        true
    }
    pub fn bare_hud(value: &str) -> bool {
        matches!(value, "arena" | "edge" | "core")
    }
    pub fn default_binds() -> BTreeMap<&'static str, &'static str> {
        BTreeMap::from([
            ("w", "+forward"),
            ("s", "+back"),
            ("a", "+moveleft"),
            ("d", "+moveright"),
            ("space", "+jump"),
            ("mouse1", "+attack"),
            ("1", "impulse 1"),
            ("2", "impulse 2"),
            ("3", "impulse 3"),
            ("4", "impulse 4"),
            ("5", "impulse 5"),
            ("6", "impulse 6"),
            ("7", "impulse 7"),
            ("8", "impulse 8"),
            ("mwheelup", "impulse 10"),
            ("mwheeldown", "impulse 12"),
            ("t", "messagemode"),
            ("y", "messagemode2"),
            ("tab", "+showscores"),
        ])
    }

    pub fn set_module(&mut self, key: &str, value: &str) -> bool {
        let Ok(x) = value.parse::<f32>() else {
            return false;
        };
        if !x.is_finite() || x.abs() > 1000.0 || !self.module.contains_key(key) {
            return false;
        }
        self.module.insert(key.to_string(), value.to_string());
        true
    }

    pub fn set_trigger(&mut self, words: &[String]) -> bool {
        if (words.len() != 3 && words.len() != 5)
            || !Self::script_name(&words[1])
            || words[1].len() > 31
            || words[2].is_empty()
            || words[2].len() > 63
            || words[2].contains(['"', '\r', '\n'])
        {
            return false;
        }
        let mut level = None;
        if words.len() == 5 {
            if words[3] != "-l"
                || words[4].len() != 1
                || !(b'0'..=b'3').contains(&words[4].as_bytes()[0])
            {
                return false;
            }
            level = Some(i32::from(words[4].as_bytes()[0] - b'0'));
        }
        if let Some(existing) = self.triggers.iter_mut().find(|t| t.alias == words[1]) {
            existing.text = words[2].clone();
            if let Some(l) = level {
                existing.level = l;
            }
        } else {
            if self.triggers.len() >= 256 {
                return false;
            }
            self.triggers.push(MsgTrigger {
                alias: words[1].clone(),
                text: words[2].clone(),
                level: level.unwrap_or(2),
            });
        }
        true
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        if !text.is_empty() {
            let own = !text.contains("gfx_preset ")
                || text.contains("gfx_preset qwnext")
                || text.contains("gfx_preset maximo");
            let v = i32::from(own);
            s.new_world = v;
            s.new_weapons = v;
            s.new_items = v;
            s.new_players = v;
        }
        let mut saw_bloom = false;
        let mut saw_particles = false;
        let mut saw_color = false;
        let mut saw_water = false;
        let mut saw_sky = false;
        let mut saw_aniso = false;

        for raw_line in text.lines() {
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            let Some((key, value)) = line.split_once(' ') else {
                continue;
            };
            match key {
                "name" => {
                    let n = Self::clean_name(value);
                    if !n.is_empty() {
                        s.name = n;
                    }
                }
                "fullscreen" if value == "0" || value == "1" => s.fullscreen = value == "1",
                "hud" if value == "0" || value == "1" => s.show_hud = value == "1",
                "vsync" if value == "0" || value == "1" => s.vsync = value == "1",
                "fov" => {
                    if let Some(v) = Self::parse_fov(value) {
                        s.fov = v;
                    }
                }
                "renderscale" => {
                    if let Some(v) = Self::parse_scale(value) {
                        s.render_scale = v;
                    }
                }
                "teamcolor" => {
                    if let Some(v) = Self::parse_colors(value) {
                        s.team_color = v;
                    }
                }
                "enemycolor" => {
                    if let Some(v) = Self::parse_colors(value) {
                        s.enemy_color = v;
                    }
                }
                "noskins" if value == "0" || value == "1" => s.no_skins = value == "1",
                "team" => s.team = Self::clean_name(value).chars().take(4).collect(),
                "skin" => s.skin = safe_skin_name(value),
                "teamskin" => s.team_skin = safe_skin_name(value),
                "enemyskin" => s.enemy_skin = safe_skin_name(value),
                "color" => {
                    if let Some(c) = Self::parse_colors(value)
                        && c >= 0
                    {
                        s.top_color = top_of(c);
                        s.bottom_color = bottom_of(c);
                    }
                }
                "show_fps" if value == "0" || value == "1" => s.show_fps = value == "1",
                "scr_clock" if value == "0" || value == "1" => s.show_clock = value == "1",
                "r_dynamic" if value == "0" || value == "1" => s.dynamic_lights = value == "1",
                "r_fullbright" if value == "0" || value == "1" => s.fullbright = value == "1",
                "r_particles" if value.len() == 1 && matches!(value, "0" | "1" | "2") => {
                    s.particles = value.parse().unwrap_or(2);
                    saw_particles = true;
                }
                "r_colorlights" if value == "0" || value == "1" => {
                    s.color_lights = value == "1";
                    saw_color = true;
                }
                "r_sky3d" if value == "0" || value == "1" => {
                    s.sky3d = value == "1";
                    saw_sky = true;
                }
                "r_bloom" if value == "0" || value == "1" => {
                    s.bloom = value == "1";
                    saw_bloom = true;
                }
                "r_lowlatency" if matches!(value, "0" | "1" | "2") => {
                    s.low_latency = i32::from(value.as_bytes()[0] - b'0')
                }
                "r_fsr" if matches!(value, "0" | "1" | "2" | "3") => {
                    s.fsr = value.parse().unwrap_or(1);
                }
                "r_msaa" => {
                    if let Some(v) = Self::parse_power(value, 8) {
                        s.msaa = v;
                    }
                }
                "r_anisotropy" => {
                    if let Some(v) = Self::parse_power(value, 16) {
                        s.anisotropy = v;
                        saw_aniso = true;
                    }
                }
                "r_wateralpha" => {
                    if let Some(v) = Self::parse_water_alpha(value) {
                        s.water_alpha = v;
                        saw_water = true;
                    }
                }
                "v_contentblend" => {
                    if let Ok(v) = value.parse::<f32>()
                        && (0.0..=1.0).contains(&v)
                    {
                        s.content_blend = (v * 100.0 + 0.5) as i32;
                    }
                }
                "cl_chasecam" if value == "0" || value == "1" => s.chase_cam = value == "1",
                "r_fastsky" if value == "0" || value == "1" => s.fast_sky = value == "1",
                "r_fastturb" if value == "0" || value == "1" => s.fast_turb = value == "1",
                "show_ping" if value == "0" || value == "1" => s.show_ping = value == "1",
                "show_speed" if value == "0" || value == "1" => s.show_speed = value == "1",
                "sys_inactivesound" if value == "0" || value == "1" => {
                    s.inactive_sound = value == "1"
                }
                "cl_run" if value == "0" || value == "1" => s.always_run = value == "1",
                "cl_bob" => s.view_bob = bob_size(value),
                "cl_nolerp" => s.no_lerp = value.parse::<f64>().unwrap_or(0.0) != 0.0,
                "cl_fakeshaft" => {
                    let f = super::number::real_of(value);
                    if (0.0..=1.0).contains(&f) {
                        s.fake_shaft = f;
                    }
                }
                "r_drawviewmodel" => {
                    let f = super::number::real_of(value);
                    if (0.0..=1.0).contains(&f) {
                        s.draw_view_model = f;
                    }
                }
                "invertmouse" if value == "0" || value == "1" => s.invert_mouse = value == "1",
                "cl_maxfps" => {
                    if let Some(v) = Self::parse_max_fps(value) {
                        s.max_fps = v;
                    }
                }
                "m_yaw" => {
                    if let Ok(v) = value.parse::<f32>()
                        && (0.001..=1.0).contains(&v.abs())
                    {
                        s.m_yaw = v;
                    }
                }
                "m_pitch" => {
                    if let Ok(v) = value.parse::<f32>()
                        && (0.0001..=1.0).contains(&v.abs())
                    {
                        s.m_pitch = v.abs();
                    }
                }
                "scr_consize" => {
                    if let Ok(v) = value.parse::<f64>()
                        && (0.1..=1.0).contains(&v)
                    {
                        s.con_size = (v * 100.0 + 0.5) as i32;
                    }
                }
                "scr_conalpha" => {
                    if let Ok(v) = value.parse::<f64>()
                        && (0.0..=1.0).contains(&v)
                    {
                        s.con_alpha = (v * 100.0 + 0.5) as i32;
                    }
                }
                "crosshair" if matches!(value, "0" | "1" | "2" | "3") => {
                    s.crosshair = value.parse().unwrap_or(1);
                }
                "crosshaircolor" => {
                    let c = Self::cross_color_of(value);
                    if c >= 0 {
                        s.cross_color = c;
                    }
                }
                "crosshairsize" => {
                    let f = super::number::real_of(value);
                    if !value.contains('.') {
                        if (1.0..=4.0).contains(&f) {
                            s.cross_size = f / 2.0;
                        }
                    } else if (0.1..=20.0).contains(&f) {
                        s.cross_size = f;
                    }
                }
                "volume" => {
                    if let Some(v) = Self::parse_volume(value) {
                        s.volume = v;
                    }
                }
                "spectator" if value == "0" || value == "1" => s.spectator = value == "1",
                "sensitivity" => {
                    if let Some(v) = Self::parse_sensitivity(value) {
                        s.sensitivity = v;
                    }
                }
                "gamma" => {
                    if let Some(v) = Self::parse_gamma(value) {
                        s.gamma = v;
                    }
                }
                "menu_theme" => {
                    if let Some(t) = Self::parse_theme(value) {
                        s.menu_theme = t;
                    }
                }
                "ui_font"
                    if !value.is_empty()
                        && value.len() <= 40
                        && !value.contains(['\\', '/', '"']) =>
                {
                    s.ui_font = value.to_string();
                }
                "language" if value == "en" || value == "pt-BR" => s.language = value.to_string(),
                "hud_style"
                    if Self::bare_hud(value)
                        || matches!(
                            value,
                            "remaster" | "placas" | "league" | "simples" | "original" | "ezquake"
                        ) =>
                {
                    s.hud_style = value.to_string();
                }
                "gl_consolefont"
                    if !value.is_empty()
                        && value.len() <= 40
                        && !value.contains(['\\', '/', '"', ' ']) =>
                {
                    s.charset = value.to_string();
                }
                "gfx_preset"
                    if matches!(
                        value,
                        "competitivo"
                            | "classico"
                            | "qwnext"
                            | "maximo"
                            | "minimo"
                            | "medio"
                            | "alto"
                            | "limpo"
                            | "eyecandy"
                            | "higheyecandy"
                    ) =>
                {
                    s.gfx_preset = value.to_string();
                }
                "ruleset" if RULESETS.contains(&value) => s.ruleset = value.to_string(),
                // Files from when it was a setting of its own.
                "r_drawflat" => {
                    if value == "1" {
                        s.vars.set(key, value);
                    }
                }
                "weapon_skin" => {
                    s.set_weapon_skin(value);
                }
                "model_art" => {
                    s.set_model_art(value);
                }
                "r_newart_world" | "r_newart_weapons" | "r_newart_items" | "r_newart_players" => {
                    s.set_new_art(key, value);
                }
                "gl_simpleitems" => s.simple_items = value.parse::<f64>().unwrap_or(0.0) != 0.0,
                "gl_simpleitems_size" => {
                    s.simple_size = super::number::real_of(value).clamp(1., 16.)
                }
                "scr_autoid"
                    if value.len() == 1 && (b'0'..=b'6').contains(&value.as_bytes()[0]) =>
                {
                    s.auto_id = i32::from(value.as_bytes()[0] - b'0');
                }
                "con_notifytime" => {
                    if let Some(v) = parse_range(value, 1, 20) {
                        s.notify_time = v;
                    }
                }
                "_con_notifylines" => {
                    if let Some(v) = parse_range(value, 0, 16) {
                        s.notify_lines = v;
                    }
                }
                "fav_server"
                    if Self::address(value)
                        && s.favourites.len() < 128
                        && !s.favourites.iter().any(|f| f == value) =>
                {
                    s.favourites.push(value.to_string());
                }
                "set" | "alias" | "setinfo" => {
                    let (n, rest) = match value.split_once(' ') {
                        Some((a, b)) => (a, b),
                        None => (value, ""),
                    };
                    let t = rest
                        .strip_prefix('"')
                        .and_then(|x| x.strip_suffix('"'))
                        .unwrap_or(rest);
                    if Self::script_name(n) && t.len() <= 4096 {
                        match key {
                            "set" if s.vars.map.len() < 4096 => s.vars.set(n, t),
                            "alias" if s.aliases.len() < 4096 => {
                                s.aliases.insert(n.to_string(), t.to_string());
                            }
                            "setinfo" if s.info.len() < 4096 && Self::info_text(t) => {
                                s.info.insert(n.to_string(), t.to_string());
                            }
                            _ => {}
                        }
                    }
                }
                "msg_trigger" => {
                    let words = Console::split(&format!("msg_trigger {value}"));
                    s.set_trigger(&words);
                }
                "bind" | "bind_broadcast" => {
                    let (k_raw, line) = match value.split_once(' ') {
                        Some((a, b)) => (a, b),
                        None => (value, ""),
                    };
                    if let Some(k) = Self::key_name(k_raw) {
                        let stored = if line.trim_start_matches(' ').is_empty() {
                            ""
                        } else {
                            line
                        };
                        let binds = if key == "bind" {
                            &mut s.binds
                        } else {
                            &mut s.cast_binds
                        };
                        binds.insert(k, stored.into());
                    }
                }
                _ => {
                    if let Some(idx) = COLOR_KEYS.iter().position(|&k| k == key) {
                        if let Some(rgb) = Self::parse_rgb(value) {
                            s.map_colors[idx] = rgb;
                        }
                    } else if s.module.contains_key(key) {
                        s.set_module(key, value);
                    } else if script_defaults().contains_key(key) && value.len() <= 4096 {
                        let t = value
                            .strip_prefix('"')
                            .and_then(|x| x.strip_suffix('"'))
                            .unwrap_or(value);
                        s.vars.set(key, t);
                    }
                }
            }
        }

        if !text.is_empty() && !saw_color {
            s.color_lights = own_look(&s.gfx_preset);
        }
        if !text.is_empty() && !saw_aniso {
            s.anisotropy = if own_look(&s.gfx_preset) { 16 } else { 1 };
        }
        if !text.is_empty() && !saw_sky {
            s.sky3d = own_look(&s.gfx_preset);
        }
        if !text.is_empty() && !saw_water {
            s.water_alpha = if own_look(&s.gfx_preset) { 60 } else { 100 };
        }
        if !text.is_empty() && !saw_bloom {
            s.bloom = own_look(&s.gfx_preset);
            if !saw_particles {
                s.particles = 1;
            }
            if s.bloom && s.particles == 1 {
                s.particles = 2;
            }
        }
        s
    }

    pub fn lines(&self) -> String {
        let mut out = String::new();
        let b = |v: bool| if v { "1" } else { "0" };
        out.push_str(&format!(
            "name {}\nfullscreen {}\nhud {}\nvsync {}\nfov {}\nrenderscale {}\nteamcolor {}\nenemycolor {}\nnoskins {}\nteamskin {}\nenemyskin {}\nvolume {:.2}\nspectator {}\nmenu_theme {}\nui_font {}\nteam {}\nskin {}\ncolor {} {}\nshow_fps {}\nscr_clock {}\ncl_bob {}\ncl_nolerp {}\ncl_fakeshaft {}\nscr_autoid {}\ncon_notifytime {}\n_con_notifylines {}\nm_yaw {}\nm_pitch {}\ncl_chasecam {}\nr_fastsky {}\nr_fastturb {}\nshow_speed {}\nshow_ping {}\ngfx_preset {}\nsys_inactivesound {}\ncl_run {}\nr_dynamic {}\nr_fullbright {}\nr_particles {}\nr_bloom {}\nr_fsr {}\nr_lowlatency {}\nr_msaa {}\nr_anisotropy {}\nr_wateralpha {}\n",
            self.name,
            b(self.fullscreen),
            b(self.show_hud),
            b(self.vsync),
            self.fov,
            self.render_scale,
            Self::colors_text(self.team_color),
            Self::colors_text(self.enemy_color),
            b(self.no_skins),
            self.team_skin,
            self.enemy_skin,
            self.volume,
            b(self.spectator),
            self.menu_theme,
            self.ui_font,
            self.team,
            self.skin,
            self.top_color,
            self.bottom_color,
            b(self.show_fps),
            b(self.show_clock),
            bob_text(self.view_bob),
            b(self.no_lerp),
            bob_text(self.fake_shaft),
            self.auto_id,
            self.notify_time,
            self.notify_lines,
            bob_text(self.m_yaw),
            bob_text(self.m_pitch),
            b(self.chase_cam),
            b(self.fast_sky),
            b(self.fast_turb),
            b(self.show_speed),
            b(self.show_ping),
            self.gfx_preset,
            b(self.inactive_sound),
            b(self.always_run),
            b(self.dynamic_lights),
            b(self.fullbright),
            self.particles,
            b(self.bloom),
            self.fsr,
            self.low_latency,
            self.msaa,
            self.anisotropy,
            pct(self.water_alpha),
        ));
        for (k, &rgb) in COLOR_KEYS.iter().zip(&self.map_colors) {
            out.push_str(&format!("{k} {}\n", Self::rgb_text(rgb)));
        }
        out.push_str(&format!(
            "v_contentblend {}\nr_colorlights {}\nr_sky3d {}\nr_newart_world {}\nr_newart_weapons {}\nr_newart_items {}\nr_newart_players {}\nscr_consize {}\nscr_conalpha {}\nr_drawviewmodel {}\ninvertmouse {}\ncl_maxfps {}\ncrosshair {}\ncrosshaircolor {}\ncrosshairsize {:.6}\nlanguage {}\ngamma {}\nsensitivity {}\nruleset {}\ngl_simpleitems {}\ngl_simpleitems_size {:.6}\nhud_style {}\ngl_consolefont {}\n",
            pct(self.content_blend),
            b(self.color_lights),
            b(self.sky3d),
            self.new_world,
            self.new_weapons,
            self.new_items,
            self.new_players,
            pct(self.con_size),
            pct(self.con_alpha),
            bob_text(self.draw_view_model),
            b(self.invert_mouse),
            self.max_fps,
            self.crosshair,
            Self::cross_color_text(self.cross_color),
            self.cross_size,
            self.language,
            bob_text(self.gamma),
            bob_text(self.sensitivity),
            self.ruleset,
            b(self.simple_items),
            self.simple_size,
            self.hud_style,
            self.charset,
        ));
        for (weapon, id) in &self.weapon_skins {
            out.push_str(&format!("weapon_skin {weapon} {id}\n"));
        }
        for (model, art) in &self.model_art {
            let name = match art {
                0 => "quake",
                1 => "remastered",
                3 => "nquake",
                5 => "faithful",
                _ => "camquake",
            };
            out.push_str(&format!("model_art {model} {name}\n"));
        }
        for (k, v) in &self.module {
            out.push_str(&format!("{k} {v}\n"));
        }
        for (k, v) in self.vars.iter() {
            out.push_str(&format!("set {k} \"{v}\"\n"));
        }
        for (k, v) in &self.aliases {
            out.push_str(&format!("alias {k} \"{v}\"\n"));
        }
        for t in &self.triggers {
            out.push_str(&format!(
                "msg_trigger {} \"{}\" -l {}\n",
                t.alias, t.text, t.level
            ));
        }
        for (k, v) in &self.info {
            out.push_str(&format!("setinfo {k} \"{v}\"\n"));
        }
        for (k, line) in &self.binds {
            out.push_str(&format!("bind {k} {line}\n"));
        }
        for (k, line) in &self.cast_binds {
            out.push_str(&format!("bind_broadcast {k} {line}\n"));
        }
        for a in &self.favourites {
            out.push_str(&format!("fav_server {a}\n"));
        }
        out
    }

    pub fn cfg_parts() -> &'static [(&'static str, &'static str)] {
        &[
            ("player", "Player and connection"),
            ("prediction", "Prediction"),
            ("team", "Team and enemy"),
            ("mouse", "Mouse and movement"),
            ("video", "Video"),
            ("world", "Map, weapons and models"),
            ("colors", "Map colors"),
            ("effects", "Effects"),
            ("hud", "HUD"),
            ("crosshair", "Crosshair"),
            ("sound", "Sound"),
            ("interface", "Menu, console and letters"),
            ("chat", "Chat and team messages"),
            ("match", "Demos and matches"),
            ("servers", "Favourite servers"),
            ("other", "Your own variables"),
            ("scripts", "Aliases and triggers"),
            ("keys", "Keys"),
        ]
    }

    pub fn cfg_part(line: &str) -> usize {
        const WHERE: &[(&str, &[&str])] = &[
            ("keys", &["bind", "bind_broadcast", "viewer_keys"]),
            ("scripts", &["alias", "msg_trigger"]),
            ("servers", &["fav_server"]),
            (
                "prediction",
                &[
                    "cl_predict_*",
                    "_cl_predict_*",
                    "cl_nopred*",
                    "cl_csqc",
                    "cl_pext_*",
                ],
            ),
            (
                "team",
                &[
                    "team",
                    "teamcolor",
                    "enemycolor",
                    "teamskin",
                    "enemyskin",
                    "noskins",
                ],
            ),
            (
                "player",
                &[
                    "name",
                    "skin",
                    "color",
                    "setinfo",
                    "spectator",
                    "ruleset",
                    "rate",
                    "cl_chasecam",
                ],
            ),
            (
                "mouse",
                &[
                    "sensitivity",
                    "invertmouse",
                    "m_*",
                    "cl_run",
                    "cl_forwardspeed",
                    "cl_backspeed",
                    "cl_sidespeed",
                    "cl_upspeed",
                ],
            ),
            (
                "video",
                &[
                    "fov",
                    "default_fov",
                    "fullscreen",
                    "vsync",
                    "renderscale",
                    "gamma",
                    "gfx_preset",
                    "cl_maxfps*",
                    "r_fsr",
                    "r_msaa",
                    "r_anisotropy",
                    "r_lowlatency",
                    "r_texturecache",
                ],
            ),
            ("crosshair", &["crosshair*"]),
            (
                "hud",
                &["hud*", "r_tracker*", "scr_autoid*", "scr_clock*", "show_*"],
            ),
            (
                "colors",
                &[
                    "r_wateralpha",
                    "r_watercolor",
                    "r_slimecolor",
                    "r_lavacolor",
                    "r_telecolor",
                    "r_skycolor",
                    "r_underwatercolor",
                    "v_contentblend",
                ],
            ),
            (
                "world",
                &[
                    "weapon_skin",
                    "model_art",
                    "r_newart*",
                    "gl_simpleitems*",
                    "r_drawviewmodel*",
                    "r_sky3d",
                    "r_fastsky",
                    "r_fastturb",
                    "r_fullbright",
                    "cl_nolerp",
                ],
            ),
            ("match", &["demo_mvdz", "mvd_*"]),
            (
                "effects",
                &[
                    "gl_powerupshells*",
                    "r_*",
                    "v_*",
                    "cl_bob*",
                    "cl_fakeshaft*",
                ],
            ),
            ("sound", &["volume", "s_*", "sys_inactivesound"]),
            (
                "interface",
                &[
                    "language",
                    "menu_*",
                    "ui_*",
                    "gl_consolefont",
                    "scr_con*",
                    "con_*",
                    "_con_*",
                ],
            ),
            ("chat", &["tp_*", "loc_name_*", "ignore_*", "cl_say*"]),
        ];
        let mut iter = line.split_whitespace();
        let mut key = iter.next().unwrap_or("");
        if key == "set" {
            key = iter.next().unwrap_or("");
        }
        let parts = Self::cfg_parts();
        for &(part, names) in WHERE {
            for &pat in names {
                let matched = match pat.strip_suffix('*') {
                    Some(prefix) => key.starts_with(prefix),
                    None => key == pat,
                };
                if matched && let Some(idx) = parts.iter().position(|(p, _)| *p == part) {
                    return idx;
                }
            }
        }
        parts.iter().position(|(p, _)| *p == "other").unwrap_or(0)
    }

    pub fn serialize(&self) -> String {
        let parts_meta = Self::cfg_parts();
        let mut buckets = vec![String::new(); parts_meta.len()];
        for l in self.lines().lines() {
            if !l.is_empty() {
                let idx = Self::cfg_part(l);
                buckets[idx].push_str(l);
                buckets[idx].push('\n');
            }
        }
        let mut out = String::from(
            "// QWNext settings. The client writes this file; change it only while the client is closed.\n",
        );
        for (i, (_, title)) in parts_meta.iter().enumerate() {
            if !buckets[i].is_empty() {
                out.push_str(&format!("\n// ======== {title} ========\n{}", buckets[i]));
            }
        }
        out
    }

    pub fn part_of(&self, word: &str) -> String {
        let parts_meta = Self::cfg_parts();
        let Some(target) = parts_meta.iter().position(|(w, _)| *w == word) else {
            return String::new();
        };
        let mut out = format!("{PART_MARK}{}\n", parts_meta[target].1);
        for l in self.lines().lines() {
            if !l.is_empty() && Self::cfg_part(l) == target {
                out.push_str(l);
                out.push('\n');
            }
        }
        out
    }

    pub fn is_part(path: &Path) -> bool {
        read_cfg(path).is_ok_and(|text| text.starts_with(PART_MARK))
    }

    pub fn load(path: &Path) -> Self {
        match read_cfg(path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    pub fn load_over(path: &Path, under: &Self) -> Self {
        let text = read_cfg(path).unwrap_or_default();
        if text.starts_with(PART_MARK) {
            Self::parse(&format!("{}{text}", under.serialize()))
        } else {
            Self::parse(&text)
        }
    }

    /// Saves atomically using a unique sibling temp file and rename.
    pub fn save(&self, path: &Path) -> bool {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!("cfg.{}.{}.tmp", std::process::id(), id));
        let ok = fs::File::create(&tmp)
            .and_then(|mut f| {
                f.write_all(&cfg_bytes(&self.serialize()))?;
                f.sync_all()
            })
            .is_ok();
        if !ok {
            let _ = fs::remove_file(&tmp);
            return false;
        }
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(&tmp);
            return false;
        }
        true
    }
}

/// Quake's own letters, the golden ones among them, are single bytes that are no UTF-8. In here they are U+E000 and the byte,
/// as ezQuake names them, and they go back to the file as they were.
fn cfg_text(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        text += chunk.valid();
        text.extend(
            chunk
                .invalid()
                .iter()
                .filter_map(|&b| char::from_u32(0xe000 + u32::from(b))),
        );
    }
    text
}
fn cfg_bytes(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len());
    for c in text.chars() {
        match u32::from(c) {
            c @ 0xe080..=0xe0ff => bytes.push((c - 0xe000) as u8),
            _ => bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    bytes
}
fn read_cfg(path: &Path) -> std::io::Result<String> {
    fs::read(path).map(|bytes| cfg_text(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_quake_survive_a_config() {
        let path = std::env::temp_dir().join(format!("qwnext-letters-{}.cfg", std::process::id()));
        fs::write(
            &path,
            b"fov 117\nset cl_fakename \"\xd4\xf2\xe1 \xc3\xa9\"\n",
        )
        .unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.fov, 117);
        assert_eq!(
            s.vars.get("cl_fakename"),
            Some("\u{e0d4}\u{e0f2}\u{e0e1} \u{e9}")
        );
        assert!(s.save(&path));
        let saved = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(saved.windows(6).any(|w| w == b"\xd4\xf2\xe1 \xc3\xa9"));
    }

    #[test]
    fn round_trip_serialize_and_parse() {
        let mut s = Settings {
            name: "tibazera".to_string(),
            fov: 115,
            chase_cam: true,
            team_color: color_pair(4, 13),
            ..Default::default()
        };
        s.binds.insert("f".to_string(), "+forward".to_string());
        let saved = s.serialize();
        let loaded = Settings::parse(&saved);
        assert_eq!(loaded.name, "tibazera");
        assert_eq!(loaded.fov, 115);
        assert!(loaded.chase_cam);
        assert_eq!(loaded.team_color, color_pair(4, 13));
        assert_eq!(loaded.binds.get("f").map(String::as_str), Some("+forward"));
    }

    #[test]
    fn save_load_and_part_overlay() {
        let dir = std::env::temp_dir().join(format!("qwnext_settings_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let cfg = dir.join("qwnext.cfg");
        let part_file = dir.join("video.cfg");

        let base = Settings {
            name: "player1".to_string(),
            fov: 100,
            ..Default::default()
        };
        assert!(base.save(&cfg));

        let video = Settings {
            fov: 125,
            ..Default::default()
        };
        let _ = fs::write(&part_file, video.part_of("video"));
        assert!(Settings::is_part(&part_file));

        let merged = Settings::load_over(&part_file, &Settings::load(&cfg));
        assert_eq!(merged.name, "player1");
        assert_eq!(merged.fov, 125);
        let _ = fs::remove_dir_all(&dir);
    }
}
