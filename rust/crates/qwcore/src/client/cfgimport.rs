//! ezQuake `config.cfg` importer matching `src/client/cfgimport.cpp`.
//! Translates ezQuake settings into QWNext console commands without executing anything.

use std::collections::BTreeMap;

use crate::client::console::Console;
use crate::client::script::{core_script_defaults, lower_name};
use crate::client::settings::{LAST_COLOR, OWN_COLOR, Settings, safe_skin_name};

const SAME: &[&str] = &[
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

const FLAT_COLORS: &[&str] = &[
    "r_watercolor",
    "r_slimecolor",
    "r_lavacolor",
    "r_telecolor",
    "r_skycolor",
];

const RULESETS: &[&str] = &["default", "smackdown", "thunderdome", "qcon"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CfgImport {
    pub commands: Vec<String>,
    pub notes: Vec<String>,
    pub aliases: usize,
    pub binds: usize,
    pub execs: usize,
    pub ignored: Vec<String>,
}

fn quote(s: &str) -> String {
    format!("\"{s}\"")
}

fn prefix_f64(s: &str) -> f64 {
    let t = s.trim_start();
    let mut end = 0usize;
    let b = t.as_bytes();
    if b.first().is_some_and(|c| *c == b'-' || *c == b'+') {
        end += 1;
    }
    let mut dot = false;
    while end < b.len() {
        if b[end].is_ascii_digit() {
            end += 1;
        } else if b[end] == b'.' && !dot {
            dot = true;
            end += 1;
        } else {
            break;
        }
    }
    t[..end].parse::<f64>().unwrap_or(0.0)
}

fn prefix_i32(s: &str) -> i32 {
    prefix_f64(s) as i32
}

/// Imports an ezQuake config string into QWNext console commands.
pub fn import_ez_cfg(text: &str, known: &[String]) -> CfgImport {
    let mut r = CfgImport::default();
    let mut colors = [-1i32; 4];
    let mut saw_colors = [false; 2];
    let mut own = [-1i32; 2];
    let mut start_fov = String::new();
    let mut saw_fov = false;
    let mut flat_turb = false;
    let mut flat_sky = false;
    let mut flat = Vec::new();
    let mut team: BTreeMap<String, String> = BTreeMap::new();
    let defaults = core_script_defaults();

    // Collect alias names first so binds before their alias are recognized.
    let mut aliases = Vec::new();
    for line in text.lines() {
        let prefix = &line[..line.len().min(100)];
        let w = Console::split(prefix);
        if w.len() > 1 && lower_name(&w[0]) == "alias" {
            aliases.push(lower_name(&w[1]));
        }
    }
    let understood = |cmd: &str| {
        let c = lower_name(cmd);
        known.iter().any(|k| k == &c)
            || aliases.iter().any(|a| a == &c)
            || defaults.contains_key(c.as_str())
            || SAME.contains(&c.as_str())
    };

    for raw_line in text.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        for st in Console::statements(line) {
            let w = Console::split(&st);
            if w.is_empty() {
                continue;
            }
            let mut key = lower_name(&w[0]);
            let v = w.get(1).map(String::as_str).unwrap_or("");
            let on = prefix_f64(v) != 0.0;
            if key == "con_notifylines" {
                key = "_con_notifylines".to_string();
            }
            if key == "r_fastturb" {
                flat_turb = on;
            }
            if w.len() == 2
                && (key.starts_with("scr_teaminfo")
                    || key == "hud_teaminfo_show"
                    || key == "scr_newhud"
                    || key == "gl_textureless"
                    || key == "r_drawflat")
            {
                team.insert(key.clone(), v.to_string());
            }
            if w.len() == 2
                && (key.starts_with("scr_teaminfo") || key == "gl_textureless")
                && !defaults.contains_key(key.as_str())
            {
                continue;
            }
            if key == "r_fastsky" {
                flat_sky = on;
            }
            if w.len() == 2
                && FLAT_COLORS.contains(&key.as_str())
                && Settings::parse_rgb(v).is_some_and(|rgb| rgb >= 0)
            {
                flat.push(format!("{key} {v}"));
                continue;
            }

            if key == "bind" && w.len() == 3 {
                let maybe_key = Settings::key_name(&w[1]);
                let ok = maybe_key.is_some() && !w[2].contains(['\r', '\n']);
                let mut all_known = true;
                for part in Console::statements(&w[2]) {
                    let pw = Console::split(&part);
                    all_known = all_known && pw.first().is_some_and(|cmd| understood(cmd));
                }
                if ok && let Some(k) = maybe_key {
                    r.commands.push(format!("bind {k} {}", quote(&w[2])));
                }
                if !ok || !all_known {
                    r.binds += 1;
                }
            } else if matches!(key.as_str(), "bind" | "unbind" | "unbindall") {
                r.binds += 1;
            } else if key == "alias"
                && w.len() == 3
                && Settings::script_name(&w[1])
                && w[2].len() <= 4096
            {
                r.commands
                    .push(format!("alias {} {}", lower_name(&w[1]), quote(&w[2])));
                r.aliases += 1;
            } else if (key == "set" || key == "setinfo")
                && w.len() == 3
                && Settings::script_name(&w[1])
            {
                r.commands.push(format!("{key} {} {}", w[1], quote(&w[2])));
            } else if matches!(key.as_str(), "tp_took" | "tp_pickup" | "tp_point") && w.len() > 1 {
                let names: Vec<String> = w[1..].iter().map(|x| lower_name(x)).collect();
                r.commands
                    .push(format!("set {key} {}", quote(&names.join(" "))));
            } else if key == "cl_net_clientport" && prefix_i32(v) == 27001 {
                // ezQuake default
            } else if w.len() == 2
                && (defaults.contains_key(key.as_str()) || key.starts_with("loc_name_"))
            {
                r.commands.push(format!("set {key} {}", quote(v)));
            } else if (key == "gl_particle_blood_color" || key == "r_explosion_color")
                && w.len() == 2
            {
                if v.contains(' ')
                    && v != "90 47 207"
                    && Settings::parse_rgb(v).is_some_and(|rgb| rgb >= 0)
                {
                    let dst = if key.starts_with('g') {
                        "set fx_blood_color "
                    } else {
                        "set fx_explosion_color "
                    };
                    r.commands.push(format!("{dst}{}", quote(v)));
                }
            } else if key == "r_part_density" && w.len() == 2 {
                r.commands.push(format!("set fx_amount {}", quote(v)));
            } else if key == "r_part_rain" && w.len() == 2 {
                r.commands.push(format!(
                    "set gl_weather_rain {}",
                    if on { "\"1\"" } else { "\"0\"" }
                ));
            } else if key == "scr_newhud" && w.len() == 2 {
                if on {
                    r.commands.push("hud_style ezquake".to_string());
                }
            } else if (key == "w_switch" || key == "b_switch") && w.len() == 2 {
                r.commands.push(format!("setinfo {key} {}", quote(v)));
            } else if key == "crosshair" && w.len() == 2 {
                r.commands
                    .push(format!("crosshair {}", prefix_i32(v).clamp(0, 1)));
            } else if (key == "topcolor" || key == "bottomcolor") && w.len() == 2 {
                own[usize::from(key.starts_with('b'))] = prefix_i32(v).clamp(0, LAST_COLOR);
            } else if (key == "mtu" || key == "gender") && w.len() == 2 && !v.is_empty() {
                r.commands.push(format!("setinfo {key} {}", quote(v)));
            } else if key == "viewsize" && w.len() == 2 {
                r.commands.push(format!("set scr_viewsize {}", quote(v)));
            } else if key == "gl_contrast" && w.len() == 2 {
                r.commands.push(format!("set v_contrast {}", quote(v)));
            } else if key == "gl_colorlights" && w.len() == 2 {
                r.commands
                    .push(format!("r_colorlights {}", if on { "1" } else { "0" }));
            } else if key == "cl_fakeshaft" && w.len() == 2 {
                let val = if prefix_f64(v) > 1.0 { "1" } else { v };
                r.commands.push(format!("cl_fakeshaft {val}"));
            } else if key == "ruleset" && w.len() == 2 && RULESETS.contains(&lower_name(v).as_str())
            {
                r.commands.push(format!("ruleset {}", lower_name(v)));
            } else if key == "cl_chasecam" && w.len() == 2 {
                // Inverted semantics relative to ezQuake (1 there means first-person).
                r.commands
                    .push(format!("cl_chasecam {}", if on { "0" } else { "1" }));
            } else if key == "crosshairsize" && w.len() == 2 {
                r.commands.push(format!("crosshairsize {v}"));
            } else if key == "crosshaircolor" && Settings::cross_color_of(v) >= OWN_COLOR {
                r.commands.push(format!("crosshaircolor {v}"));
            } else if key == "msg_trigger" && (w.len() == 3 || w.len() == 5) {
                let extra = if w.len() == 5 {
                    format!(" {} {}", w[3], w[4])
                } else {
                    String::new()
                };
                r.commands
                    .push(format!("msg_trigger {} {}{extra}", w[1], quote(&w[2])));
            } else if key == "alias" {
                // malformed alias ignored
            } else if key == "exec" {
                r.execs += 1;
            } else if key == "name" && w.len() > 1 {
                r.commands.push(format!("name {}", quote(v)));
            } else if key == "default_fov" && w.len() > 1 {
                start_fov = v.to_string();
            } else if key == "fov" && w.len() > 1 {
                saw_fov = true;
                let f = (prefix_f64(v) + 0.5) as i32;
                let c = f.clamp(60, 140);
                if c != f {
                    r.notes.push(format!("fov {v} -> {c}"));
                }
                r.commands.push(format!("fov {c}"));
            } else if key == "vid_vsync" && w.len() > 1 {
                r.commands
                    .push(format!("vsync {}", if on { "1" } else { "0" }));
            } else if key == "gl_gamma" && w.len() > 1 {
                r.commands
                    .push(format!("gamma {:.2}", prefix_f64(v).clamp(0.3, 1.0)));
            } else if key == "vid_fullscreen" && w.len() > 1 {
                r.commands
                    .push(format!("fullscreen {}", if on { "1" } else { "0" }));
            } else if (key == "volume" || key == "s_volume") && w.len() > 1 {
                r.commands
                    .push(format!("volume {:.2}", prefix_f64(v).clamp(0.0, 1.0)));
            } else if key == "gl_turbalpha" && w.len() > 1 {
                r.commands
                    .push(format!("r_wateralpha {:.2}", prefix_f64(v).clamp(0.1, 1.0)));
            } else if matches!(
                key.as_str(),
                "gl_anisotropy" | "gl_multisamples" | "vid_framebuffer_multisample"
            ) && w.len() > 1
            {
                let ani = key == "gl_anisotropy";
                let limit = if ani { 16 } else { 8 };
                let target = prefix_i32(v).min(limit);
                let mut n = 1;
                while n * 2 <= target {
                    n *= 2;
                }
                let out_n = if !ani && n == 1 { 0 } else { n };
                let dst = if ani { "r_anisotropy" } else { "r_msaa" };
                r.commands.push(format!("{dst} {out_n}"));
            } else if key == "gl_no24bit" && w.len() > 1 {
                r.commands
                    .push(format!("r_newart {}", if on { "0" } else { "1" }));
            } else if key == "vid_framebuffer_scale" && w.len() > 1 {
                r.commands.push(format!("vid_framebuffer_scale {v}"));
            } else if key == "noskins" && w.len() > 1 {
                if v == "2" {
                    r.notes.push(
                        "noskins 2 -> 0 (QWNext does not separate \"show\" from \"download\")"
                            .to_string(),
                    );
                }
                r.commands
                    .push(format!("noskins {}", if v == "1" { "1" } else { "0" }));
            } else if key == "teamskin" || key == "enemyskin" {
                let n = safe_skin_name(v);
                if !v.is_empty() && n.is_empty() {
                    r.notes
                        .push(format!("{key} {} -> off (invalid name)", quote(v)));
                }
                r.commands
                    .push(format!("{key} {}", if n.is_empty() { "off" } else { &n }));
            } else if matches!(
                key.as_str(),
                "teamtopcolor" | "teambottomcolor" | "enemytopcolor" | "enemybottomcolor"
            ) {
                let i = usize::from(key.starts_with('e')) * 2 + usize::from(key.contains("bottom"));
                colors[i] = prefix_i32(v);
                saw_colors[i / 2] = true;
            } else if w.len() == 2
                && !v.is_empty()
                && !v.contains([' ', ';', '"', '\r', '\n'])
                && SAME.contains(&key.as_str())
            {
                r.commands.push(format!("{key} {v}"));
            } else if !r.ignored.iter().any(|x| x == &key) {
                r.ignored.push(key);
            }
        }
    }

    let is_on = |k: &str| team.get(k).is_some_and(|v| prefix_f64(v) != 0.0);
    if is_on("scr_newhud") && is_on("hud_teaminfo_show") {
        r.commands.push("set hud_team \"3\"".to_string());
    } else if is_on("scr_teaminfo") && is_on("scr_newhud") {
        r.commands.push("set hud_team \"3\"".to_string());
        let had = |k: &str| team.get(k).map_or(0, |v| prefix_i32(v));
        let right =
            !team.contains_key("scr_teaminfo_align_right") || is_on("scr_teaminfo_align_right");
        r.commands.push("set hud_teaminfo_show \"1\"".to_string());
        r.commands
            .push("set hud_teaminfo_place \"screen\"".to_string());
        r.commands.push(format!(
            "set hud_teaminfo_align_x {}",
            quote(if right { "right" } else { "left" })
        ));
        r.commands
            .push("set hud_teaminfo_align_y \"center\"".to_string());
        r.commands.push(format!(
            "set hud_teaminfo_pos_x {}",
            quote(&(had("scr_teaminfo_x") + if right { -8 } else { 8 }).to_string())
        ));
        r.commands.push(format!(
            "set hud_teaminfo_pos_y {}",
            quote(&(had("scr_teaminfo_y") + 55).to_string())
        ));
        for k in [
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
        ] {
            if let Some(val) = team.get(&format!("scr_teaminfo_{k}")) {
                let dst = if k == "order" { "layout" } else { k };
                r.commands
                    .push(format!("set hud_teaminfo_{dst} {}", quote(val)));
            }
        }
    } else if is_on("scr_teaminfo") {
        let side = if !team.contains_key("scr_teaminfo_align_right")
            || is_on("scr_teaminfo_align_right")
        {
            "\"2\""
        } else {
            "\"1\""
        };
        r.commands.push(format!("set hud_team {side}"));
    } else if team.contains_key("scr_teaminfo") {
        r.commands.push("set hud_team \"0\"".to_string());
    }

    if is_on("gl_textureless") && !is_on("r_drawflat") {
        r.commands.push("set r_drawflat \"1\"".to_string());
        r.commands.push("set r_floorcolor \"\"".to_string());
        r.commands.push("set r_wallcolor \"\"".to_string());
    }
    for f in flat {
        let keep = if f.starts_with("r_skycolor") {
            flat_sky
        } else {
            flat_turb
        };
        if keep {
            r.commands.push(f);
        }
    }
    if !saw_fov && !start_fov.is_empty() {
        let c = ((prefix_f64(&start_fov) + 0.5) as i32).clamp(60, 140);
        r.commands.push(format!("fov {c}"));
    }
    if own[0] >= 0 || own[1] >= 0 {
        let t = if own[0] < 0 { own[1] } else { own[0] };
        let b = if own[1] < 0 { own[0] } else { own[1] };
        r.commands.push(format!("color {t} {b}"));
    }
    for k in 0..2 {
        if !saw_colors[k] {
            continue;
        }
        let cmd = if k == 1 { "enemycolor" } else { "teamcolor" };
        let rt = colors[2 * k];
        let rb = colors[2 * k + 1];
        if rt < 0 && rb < 0 {
            r.commands.push(format!("{cmd} off"));
            continue;
        }
        let t = (if rt < 0 { rb } else { rt }).clamp(0, LAST_COLOR);
        let b = (if rb < 0 { rt } else { rb }).clamp(0, LAST_COLOR);
        if t != rt || b != rb {
            r.notes.push(format!("{cmd} {rt} {rb} -> {t} {b}"));
        }
        r.commands.push(format!("{cmd} {t} {b}"));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_chasecam_inverted_and_clamps_fov_and_colors() {
        let cfg = "\
fov 150
cl_chasecam 1
noskins 2
teamtopcolor 4
teambottomcolor -1
bind w \"+forward\"
alias myshot \"impulse 7\"
exec other.cfg
unknown_cvar 42
";
        let res = import_ez_cfg(cfg, &["+forward".to_string(), "impulse".to_string()]);
        assert!(res.commands.contains(&"fov 140".to_string()));
        assert!(res.commands.contains(&"cl_chasecam 0".to_string()));
        assert!(res.commands.contains(&"noskins 0".to_string()));
        assert!(res.commands.contains(&"teamcolor 4 4".to_string()));
        assert!(res.commands.contains(&"bind w \"+forward\"".to_string()));
        assert!(
            res.commands
                .contains(&"alias myshot \"impulse 7\"".to_string())
        );
        assert_eq!(res.aliases, 1);
        assert_eq!(res.execs, 1);
        assert_eq!(res.ignored, vec!["unknown_cvar"]);
        assert!(res.notes.iter().any(|n| n == "fov 150 -> 140"));
        assert!(res.notes.iter().any(|n| n == "teamcolor 4 -1 -> 4 4"));
    }
}
