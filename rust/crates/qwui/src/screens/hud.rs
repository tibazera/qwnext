use super::{Screens, Settings, Value};

#[derive(Default)]
pub struct Hud {
    pub now: f64,
    pub health: i32,
    pub armor: i32,
    pub ammo: i32,
    pub items: i32,
    pub active: i32,
    pub counts: [i32; 4],
    pub pain: bool,
    pub swapped: bool,
    pub cast: bool,
    pub cross_drawn: bool,
    pub speed: String,
    pub player: String,
    pub clock: String,
    pub map: String,
    pub state: String,
    pub scores: bool,
    pub score_title: String,
    pub score_info: String,
    pub rows: Vec<Score>,
}

#[derive(Default)]
pub struct Score {
    pub name: String,
    pub team: String,
    pub frags: String,
    pub ping: String,
    pub pl: String,
    pub minutes: String,
    pub top: String,
    pub bottom: String,
    pub me: bool,
    pub head: bool,
    pub kills: String,
    pub deaths: String,
    pub mates: String,
    pub suicides: String,
    pub fill: String,
    pub mark: String,
    pub mark_color: String,
    pub name_color: String,
    pub lagging: bool,
    pub losing: bool,
}
impl Score {
    fn row(&self) -> Value {
        let color = |s: &str| {
            if s.is_empty() {
                "#eef1f6".to_owned()
            } else {
                s.to_owned()
            }
        };
        row!("name"=>self.name.clone(),"team"=>self.team.clone(),"frags"=>self.frags.clone(),"ping"=>self.ping.clone(),"pl"=>self.pl.clone(),"minutes"=>self.minutes.clone(),
        "top"=>self.top.clone(),"bottom"=>self.bottom.clone(),"me"=>self.me,"head"=>self.head,"kills"=>self.kills.clone(),"deaths"=>self.deaths.clone(),"mates"=>self.mates.clone(),"self"=>self.suicides.clone(),
        "fill"=>if self.fill.is_empty(){"transparent"}else{&self.fill},"mark"=>self.mark.clone(),"mark_color"=>color(&self.mark_color),"name_color"=>color(&self.name_color),"lagging"=>self.lagging,"losing"=>self.losing)
    }
}

fn piece(pic: &str, x: usize, y: usize, w: usize, h: usize, prefix: &str) -> Value {
    let dp = |n: usize| format!("{}{}dp", n * 5 / 2, if n % 2 == 1 { ".5" } else { "" });
    row!("src"=>format!("{prefix}{pic}"),"left"=>dp(x),"top"=>dp(y),"width"=>dp(w),"height"=>dp(h))
}
fn classic(h: &Hud, style: &str, since: [f64; 7]) -> Vec<Value> {
    let prefix = match style {
        "original" => "wad0:",
        "remaster" => "wad:remaster/",
        _ => "wad:",
    };
    let put = |pic: &str, x, y, w, height| piece(pic, x, y, w, height, prefix);
    let mut out = vec![put("ibar", 0, 0, 320, 24), put("sbar", 0, 24, 320, 24)];
    let it = h.items;
    for (i, gun) in [
        "shotgun", "sshotgun", "nailgun", "snailgun", "rlaunch", "srlaunch", "lightng",
    ]
    .iter()
    .enumerate()
    {
        if it & (1 << i) == 0 {
            continue;
        }
        let flash = ((h.now - since[i]).clamp(0., 1.) * 10.) as i32;
        let state = if flash < 10 {
            format!("inva{}", flash % 5 + 1)
        } else if h.active == 1 << i {
            "inv2".into()
        } else {
            "inv".into()
        };
        out.push(put(
            &format!("{state}_{gun}"),
            i * 24,
            8,
            if i == 6 { 48 } else { 24 },
            16,
        ));
    }
    let number = |out: &mut Vec<Value>, value: i32, x: usize, y: usize, size: usize, red: bool| {
        let text = value.clamp(-99, 999).to_string();
        let prefix = if size == 8 {
            "digit_"
        } else if red {
            "anum_"
        } else {
            "num_"
        };
        for (i, c) in text.chars().enumerate() {
            let digit = if c == '-' {
                "minus".into()
            } else {
                c.to_string()
            };
            out.push(put(
                &format!("{prefix}{digit}"),
                x + (3 - text.len() + i) * size,
                y,
                size,
                size,
            ));
        }
    };
    for (i, count) in h.counts.into_iter().enumerate() {
        number(&mut out, count, i * 48 + 6, 0, 8, false)
    }
    for (i, item) in [
        "sb_key1",
        "sb_key2",
        "sb_invis",
        "sb_invuln",
        "sb_suit",
        "sb_quad",
    ]
    .iter()
    .enumerate()
    {
        if it & (1 << (17 + i)) != 0 {
            out.push(put(item, 192 + i * 16, 8, 16, 16))
        }
    }
    for i in 0..4 {
        if it & (1 << (28 + i)) != 0 {
            out.push(put(&format!("sb_sigil{}", i + 1), 288 + i * 8, 8, 8, 16))
        }
    }
    let (pent, ring) = (it & 1048576 != 0, it & 524288 != 0);
    if pent {
        out.push(put("disc", 0, 24, 24, 24))
    } else if it & 57344 != 0 {
        out.push(put(
            if it & 32768 != 0 {
                "sb_armor3"
            } else if it & 16384 != 0 {
                "sb_armor2"
            } else {
                "sb_armor1"
            },
            0,
            24,
            24,
            24,
        ))
    }
    number(
        &mut out,
        if pent { 666 } else { h.armor },
        24,
        24,
        24,
        pent || h.armor <= 25,
    );
    let face = if pent && ring {
        "face_inv2".into()
    } else if it & 4194304 != 0 {
        "face_quad".into()
    } else if ring {
        "face_invis".into()
    } else if pent {
        "face_invul2".into()
    } else {
        format!(
            "{}{}",
            if h.pain { "face_p" } else { "face" },
            5 - (h.health / 20).clamp(0, 4)
        )
    };
    out.push(put(&face, 112, 24, 24, 24));
    number(&mut out, h.health, 136, 24, 24, h.health <= 25);
    for (i, kind) in ["sb_shells", "sb_nails", "sb_rocket", "sb_cells"]
        .iter()
        .enumerate()
    {
        if it & (256 << i) != 0 {
            out.push(put(kind, 224, 24, 24, 24));
            break;
        }
    }
    number(&mut out, h.ammo, 248, 24, 24, h.ammo <= 10);
    out
}
impl Screens {
    pub fn settings(&mut self, s: &Settings) {
        for (key, value) in [
            ("fullscreen", s.fullscreen),
            ("show_hud", s.show_hud),
            ("vsync", s.vsync),
        ] {
            self.ui.set("menu", key, value);
        }
        for (key, var) in [
            ("lg_tab", "menu_league"),
            ("sparks", "menu_sparks"),
            ("my_player", "menu_player"),
            ("game_row", "menu_ingame"),
        ] {
            self.ui.set("menu", key, s.vars.get(var) != Some("0"));
        }
        self.ui.set("menu", "name", s.name.clone());
        self.ui.set("menu", "my_team", s.team.clone());
        self.ui.set("menu", "fov", s.fov);
        self.ui.set("menu", "scale", s.render_scale);
        self.ui
            .set("menu", "teamcolor", Settings::colors_text(s.team_color));
        self.ui
            .set("menu", "enemycolor", Settings::colors_text(s.enemy_color));
    }
    pub fn hud(&mut self, h: &Hud, s: &Settings, menu: bool, has_art: bool) {
        self.show("hud", true);
        let style = s.hud_style.as_str();
        let it = h.items;
        let neo = Settings::bare_hud(style);
        let art = has_art && matches!(style, "placas" | "league");
        for (k, v) in [
            ("health", h.health),
            ("armor", h.armor),
            ("ammo", h.ammo),
            ("items", it),
            ("active", h.active),
            ("shells", h.counts[0]),
            ("nails", h.counts[1]),
            ("rockets", h.counts[2]),
            ("cells", h.counts[3]),
        ] {
            self.ui.set("hud", k, v);
        }
        for (k, v) in [
            ("bar", !h.cast && s.show_hud && style != "ezquake"),
            ("scores", h.scores),
            ("dense", h.rows.len() > 18),
            ("swapped", h.swapped),
            ("flat", style == "league"),
            ("art", art),
            ("bc_on", h.cast && !menu),
        ] {
            self.ui.set("hud", k, v);
        }
        for (k, v) in [
            ("map", &h.map),
            ("state", &h.state),
            ("clock", &h.clock),
            ("player", &h.player),
            ("score_title", &h.score_title),
            ("score_info", &h.score_info),
        ] {
            self.ui.set("hud", k, v.clone());
        }
        self.ui
            .set("hud", "speed", if menu { "" } else { &h.speed });
        self.ui.set(
            "hud",
            "rows",
            h.rows.iter().map(Score::row).collect::<Vec<_>>(),
        );
        self.ui.set(
            "hud",
            "cross",
            if menu || h.cross_drawn {
                ""
            } else {
                ["", "+", "•", "○"][s.crosshair.clamp(0, 3) as usize]
            },
        );
        self.ui.set(
            "hud",
            "crosssize",
            format!("{}dp", (22. * s.cross_size.clamp(0.2, 10.)).round() as i32),
        );
        let rgb = [0xffffff, 0xff3b3b, 0x3bff6a, 0xffe23b, 0x3bd8ff, 0xff3bd8]
            .get(s.cross_color as usize)
            .copied()
            .unwrap_or(s.cross_color & 0xffffff);
        let alpha = s
            .vars
            .get("crosshairalpha")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(1.)
            .clamp(0., 1.);
        let a = ((if s.cross_color == 0 { 208. } else { 255. }) * alpha + 0.5) as u8;
        self.ui
            .set("hud", "crosscolor", format!("#{rgb:06x}{a:02x}"));
        let icon = |id: &str| format!("game:textures/hud/{id}.png");
        let mut weapons = vec![];
        let mut kind = "";
        let mut gun = "AXE";
        for (i, (bit, name)) in [
            (4096, "AXE"),
            (1, "SG"),
            (2, "SSG"),
            (4, "NG"),
            (8, "SNG"),
            (16, "GL"),
            (32, "RL"),
            (64, "LG"),
        ]
        .into_iter()
        .enumerate()
        {
            let index = i.saturating_sub(1) / 2;
            if h.active == bit {
                gun = name;
                if i > 0 {
                    kind = ["shells", "nails", "rockets", "cells"][index]
                }
            }
            let id = name.to_ascii_lowercase();
            let image = s
                .weapon_skins
                .get(&id)
                .map(|skin| format!("arsenal/{id}/{skin}/icon.png"))
                .filter(|path| self.ui.host().file(path).is_some())
                .map_or_else(|| icon(&id), |path| format!("game:{path}"));
            weapons.push(row!("key"=>(i+1).to_string(),"name"=>name,"ammo"=>if i==0{String::new()}else{h.counts[index].to_string()},"icon"=>image,"owned"=>i==0||it&bit!=0,"active"=>h.active==bit));
        }
        self.ui.set("hud", "weapons", weapons);
        self.ui.set("hud", "bc_gun", gun);
        self.ui.set(
            "hud",
            "ammo_icon",
            if kind.is_empty() {
                String::new()
            } else {
                icon(kind)
            },
        );
        self.ui.set(
            "hud",
            "health_icon",
            icon(if h.health > 100 { "mega" } else { "health" }),
        );
        let (color, max) = if it & 32768 != 0 {
            ("red", 200)
        } else if it & 16384 != 0 {
            ("yellow", 150)
        } else if it & 8192 != 0 {
            ("green", 100)
        } else {
            ("", 100)
        };
        self.ui.set("hud", "armor_class", color);
        self.ui.set(
            "hud",
            "armor_icon",
            icon(match color {
                "red" => "armor_red",
                "yellow" => "armor_yellow",
                _ => "armor_green",
            }),
        );
        self.ui.set(
            "hud",
            "neo",
            if neo {
                format!("{style}{}", if h.swapped { " neoswap" } else { "" })
            } else {
                String::new()
            },
        );
        if neo {
            self.ui.set("hud", "ammo_kind", kind);
            for (k, v, most) in [
                ("health_fill", h.health, 100),
                ("armor_fill", h.armor, max),
                ("ammo_fill", h.ammo, if kind == "nails" { 200 } else { 100 }),
            ] {
                self.ui.set(
                    "hud",
                    k,
                    format!("{}%", (v.wrapping_mul(100) / most).clamp(0, 100)),
                );
            }
        }
        let mut powers = vec![];
        for (bit, id) in [
            (4194304, "quad"),
            (1048576, "pent"),
            (524288, "ring"),
            (2097152, "suit"),
        ] {
            if it & bit != 0 {
                powers.push(row!("icon"=>icon(id),"name"=>id.to_ascii_uppercase()))
            }
        }
        self.ui.set("hud", "powers", powers);
        for (k, t) in self.since.iter_mut().enumerate() {
            if self.held < 0 {
                *t = h.now - 9.
            } else if it & !self.held & (1 << k) != 0 {
                *t = h.now
            }
        }
        self.held = it;
        self.ui.set(
            "hud",
            "pieces",
            if art || neo {
                vec![]
            } else {
                classic(h, style, self.since)
            },
        );
    }
}
