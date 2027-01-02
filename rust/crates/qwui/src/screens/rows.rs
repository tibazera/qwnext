//! A row of the settings: made here from the settings and from what the game folder and the PC have, as the page shows it.
//! No page and no I/O, so that what is offered can be checked without a window.
use super::choices::{ACTIONS, BLOCKS, hint, rows, section};
use qwcore::{
    client::{
        arsenal::{Frags, WEAPONS, WeaponSkin, frags_for, level_frags, player_level},
        looks::{LAST_COLOR, PLAYER_COLORS},
        number::{number_of, real_of},
        script::{lower_name, script_defaults},
        settings::{COLOR_KEYS, Settings, bottom_of, top_of},
    },
    net::browser::words_match,
    ui::tint::MENU_BLUE,
    world::textures::TexturePack,
};
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
};

/// A folder with more pictures than this is a list of names: each picture takes one of the menu's 1024 textures.
pub(super) const MOST_PICTURES: usize = 64;
/// Steps of a bar.
const STEPS: u8 = 20;

/// A resolution and its refresh rate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mode {
    pub w: i32,
    pub h: i32,
    pub hz: f32,
}
impl Mode {
    pub(super) fn command(&self) -> String {
        format!(
            "vid_usedesktopres 0; vid_width {}; vid_height {}; vid_displayfrequency {}",
            self.w,
            self.h,
            self.hz.round()
        )
    }
}

/// The screen, the cards and the mouse of this PC.
#[derive(Clone, Debug, Default)]
pub struct Display {
    /// The screen the window is on, as it runs.
    pub now: Mode,
    /// What it can do, best first.
    pub modes: Vec<Mode>,
    pub screens: Vec<String>,
    pub cards: Vec<String>,
    /// What the mouse delivers; 0: not known yet.
    pub mouse_hz: i32,
    pub dlss: bool,
    /// The driver can show the newest whole frame with V-sync off.
    pub tear_free: bool,
}

/// What the settings can offer here: the PC, and what the game folder holds.
#[derive(Clone, Debug)]
pub struct Kit {
    pub display: Display,
    /// The map being played, without folder or ending.
    pub map: String,
    /// The line waiting for a key; "broadcast LINE" for a key of the broadcast.
    pub capture: String,
    /// Of `skins/` and `crosshairs/`: the name, and where a page finds the picture.
    pub skins: Vec<(String, String)>,
    pub crosshairs: Vec<(String, String)>,
    pub skies: Vec<String>,
    pub packs: Vec<TexturePack>,
    pub charsets: Vec<String>,
    pub hud_pictures: Vec<String>,
    pub fonts: Vec<String>,
    /// Of `progs/players`, and of the weapons.
    pub bodies: Vec<WeaponSkin>,
    pub arsenal: Vec<WeaponSkin>,
    pub frags: Frags,
    /// What is installed: the map of the museum, the models of camQuake, the walls made for matches, the pictures of the
    /// remaster and those of the HUD of plates.
    pub museum: bool,
    pub camquake: bool,
    pub competitive: bool,
    pub faithful: bool,
    pub plates: bool,
    /// Our art: "ready", "busy" (then `art_percent`), "part" or "".
    pub art: String,
    pub art_percent: i32,
    /// Hardware and fps sent to us: -1 no service, 0 not asked yet, 1 yes, 2 no.
    pub share: i32,
}
impl Default for Kit {
    fn default() -> Self {
        Self {
            display: Display::default(),
            map: String::new(),
            capture: String::new(),
            skins: vec![],
            crosshairs: vec![],
            skies: vec![],
            packs: vec![],
            charsets: vec!["off".into()],
            hud_pictures: vec!["wad".into()],
            fonts: vec!["DejaVu Sans".into(), "Oxanium".into()],
            bodies: vec![],
            arsenal: vec![],
            frags: Frags::new(),
            museum: false,
            camquake: false,
            competitive: false,
            faithful: false,
            plates: false,
            art: String::new(),
            art_percent: 0,
            share: -1,
        }
    }
}

/// Something to pick: a color, a word, a picture or a step of a bar, and the console line that chooses it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swatch {
    pub css: String,
    pub cmd: String,
    pub on: bool,
    pub text: String,
    /// A look still to be earned.
    pub locked: bool,
    pub img: String,
    /// "letters" (a charset's), "mark" (a crosshair), "skin" (the front of a player's, with its name), "font" (its name
    /// written in it) or "seg" (a step of a bar).
    pub look: &'static str,
    pub font: String,
    /// Of a color: the row says which one is on.
    pub name: &'static str,
}
impl Swatch {
    pub(super) fn word(cmd: impl Into<String>, on: bool, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::color("transparent", cmd, on)
        }
    }
    pub(super) fn color(css: impl Into<String>, cmd: impl Into<String>, on: bool) -> Self {
        Self {
            css: css.into(),
            cmd: cmd.into(),
            on,
            ..Self::default()
        }
    }
    /// The picture of `name`, or the name alone where there are too many.
    pub(super) fn pictured(
        mut self,
        many: usize,
        name: &str,
        file: &str,
        look: &'static str,
    ) -> Self {
        if many > MOST_PICTURES {
            self.text = name.into();
        } else {
            self.img = file.into();
            self.look = look;
        }
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opt {
    pub tab: &'static str,
    pub label: String,
    pub value: String,
    /// The lines that the - and the + run; a row with only `inc` is a button.
    pub dec: String,
    pub inc: String,
    /// Of the button that turns something on and off.
    pub id: String,
    pub on: bool,
    /// What to pick from, in place of the value and its steps.
    pub swatches: Vec<Swatch>,
    pub cmd: String,
    pub hint: String,
    /// The title of the block that this row opens.
    pub head: String,
    /// The row the arrow keys are on.
    pub sel: bool,
    /// Swatches with words: more room for them.
    pub wide: bool,
    /// The swatches are the steps of one bar, as a volume control.
    pub bar: bool,
}
impl Opt {
    /// The names of a folder, too many to show together: one at a time, with an arrow on each side.
    fn turns(&self) -> bool {
        (self.swatches.len() > 16 || self.cmd == "hud_preset")
            && self.swatches.iter().all(|s| {
                !s.text.is_empty() && (s.look == "letters" || s.look.is_empty() && s.img.is_empty())
            })
    }
    /// The line of a control: "inc", "dec" or the number of a swatch.
    pub(super) fn line(&self, n: &str) -> Option<&str> {
        match n {
            "inc" => Some(&self.inc),
            "dec" => Some(&self.dec),
            _ => Some(&self.swatches.get(n.parse::<usize>().ok()?)?.cmd),
        }
    }
    /// The line of the next (1) or the previous (-1) choice.
    pub(super) fn turn(&self, by: isize) -> &str {
        let n = self.swatches.len() as isize;
        if self.bar {
            // Full up to where it is, and it stops at both ends.
            let at = self.swatches.iter().rposition(|s| s.on).unwrap_or(0) as isize;
            return &self.swatches[(at + by).clamp(0, n - 1) as usize].cmd;
        }
        if n > 0 {
            let at = self.swatches.iter().position(|s| s.on);
            return &self.swatches[at.map_or(0, |at| (at as isize + by).rem_euclid(n) as usize)]
                .cmd;
        }
        if by < 0 && !self.dec.is_empty() {
            &self.dec
        } else {
            &self.inc
        }
    }
    /// The row as RML. `wire`: what a control needs in order to be heard, from its event and its `n`.
    pub fn rml(&self, wire: &dyn Fn(&str, &str) -> String) -> String {
        let e = |t: &str| crate::escaped(t).replace("{{", "{ {"); // no data expressions from a name
        let class = |all: &[(&str, bool)]| {
            let on: Vec<_> = all.iter().filter(|c| c.1).map(|c| c.0).collect();
            if on.is_empty() {
                String::new()
            } else {
                format!(" class=\"{}\"", on.join(" "))
            }
        };
        let click = |n: &str| wire("click", n);
        // Two rows of a charset in a frame of their own, so that no piece of the third one shows.
        let strip = |img: &str| format!("<strip><img src=\"{}\"/></strip>", e(img));
        let mut r = String::new();
        if !self.head.is_empty() {
            let _ = write!(r, "<div class=\"cfg-head\">{}</div>", e(&self.head));
        }
        let _ = write!(
            r,
            "<div{}><div class=\"cfg-text\"><div class=\"cfg-label\">{}</div>",
            class(&[("cfg-row", true), ("sel", self.sel), ("wide", self.wide)]),
            e(&self.label)
        );
        if !self.hint.is_empty() {
            let _ = write!(r, "<div class=\"cfg-hint\">{}</div>", e(&self.hint));
        }
        r += "</div>";
        if !self.wide {
            let _ = write!(r, "<span class=\"cfg-cmd\">{}</span>", e(&self.cmd));
        }
        r += "<div class=\"cfg-ctl\">";
        let count = self.swatches.len();
        if self.turns() {
            let at = self.swatches.iter().position(|s| s.on);
            let _ = write!(
                r,
                "<button{} class=\"step\">◀</button><span class=\"cfg-value turn\">{}</span><button{} class=\"step\">▶</button>",
                click(
                    &at.map_or(count - 1, |at| (at + count - 1) % count)
                        .to_string()
                ),
                at.map_or("—".into(), |at| e(&self.swatches[at].text)),
                click(&at.map_or(0, |at| (at + 1) % count).to_string())
            );
            if let Some(s) = at
                .map(|at| &self.swatches[at])
                .filter(|s| !s.img.is_empty())
            {
                let _ = write!(
                    r,
                    "<glyphs class=\"letters shown\">{}</glyphs>",
                    strip(&s.img)
                );
            }
        } else {
            for (i, s) in self.swatches.iter().enumerate() {
                let n = i.to_string();
                let is = |look: &str| s.look == look;
                let _ = write!(
                    r,
                    "<sw{}>",
                    class(&[
                        ("letters", is("letters")),
                        ("mark", is("mark")),
                        ("skin", is("skin")),
                        ("seg", is("seg"))
                    ])
                );
                if is("seg") {
                    let _ = write!(
                        r,
                        "<seg{}{}></seg>",
                        wire("mousedown", &n),
                        class(&[("none", i == 0), ("on", s.on)])
                    );
                }
                if !s.img.is_empty() {
                    let _ = write!(
                        r,
                        "<glyphs{}{}>{}{}</glyphs>",
                        click(&n),
                        class(&[
                            ("letters", is("letters")),
                            ("mark", is("mark")),
                            ("skin", is("skin")),
                            ("on", s.on)
                        ]),
                        if is("letters") {
                            strip(&s.img)
                        } else {
                            format!("<img src=\"{}\"/>", e(&s.img))
                        },
                        if is("skin") {
                            format!("<b>{}</b>", e(&s.text))
                        } else {
                            String::new()
                        }
                    );
                }
                if is("font") {
                    let _ = write!(
                        r,
                        "<chip{}{}>{}</chip>",
                        click(&n),
                        class(&[("font", true), ("on", s.on)]),
                        e(&s.font)
                    );
                }
                if s.look.is_empty() && !s.text.is_empty() {
                    let tint = if s.css.is_empty() || s.css == "transparent" {
                        String::new()
                    } else {
                        format!("<tint style=\"background-color: {};\"></tint>", e(&s.css))
                    };
                    let _ = write!(
                        r,
                        "<chip{}{}>{tint}{}</chip>",
                        click(&n),
                        class(&[("on", s.on), ("locked", s.locked)]),
                        e(&s.text)
                    );
                }
                if s.look.is_empty() && s.text.is_empty() {
                    let _ = write!(
                        r,
                        "<swatch{}{} style=\"background-color: {};\">{}</swatch>",
                        click(&n),
                        class(&[("on", s.on)]),
                        if s.css.is_empty() {
                            "transparent".into()
                        } else {
                            e(&s.css)
                        },
                        if s.css == "transparent" { "×" } else { "" }
                    );
                }
                r += "</sw>";
            }
        }
        let value = e(&self.value);
        let (less, more) = (!self.dec.is_empty(), !self.inc.is_empty());
        if self.bar {
            let _ = write!(r, "<span class=\"cfg-value\">{value}</span>");
        }
        if !self.id.is_empty() {
            let _ = write!(
                r,
                "<button{} id=\"{}\"{}>{value}</button>",
                click("inc"),
                e(&self.id),
                class(&[("toggle", true), ("on", self.on)])
            );
        } else if !less && more {
            let kind = if self.inc.ends_with("_test") {
                "toggle"
            } else {
                "cfg-edit"
            };
            let _ = write!(
                r,
                "<button{} class=\"{kind}\">{value}</button>",
                click("inc")
            );
        }
        if less && more {
            let _ = write!(r, "<button{} class=\"step\">−</button>", click("dec"));
        }
        if less {
            let (n, sign) = if more { ("inc", "+") } else { ("dec", "×") };
            let _ = write!(
                r,
                "<span class=\"cfg-value\">{value}</span><button{} class=\"step\">{sign}</button>",
                click(n)
            );
        }
        r + "</div></div>"
    }
}

/// `%.Ng` of C, for the numbers a setting can have.
pub(super) fn sig(v: f32, digits: usize) -> String {
    let v = f64::from(v);
    if v == 0. {
        return if v.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let science = format!("{v:.*e}", digits - 1);
    let (digit, power) = science.split_once('e').unwrap_or((&science, "0"));
    let power: i32 = power.parse().unwrap_or(0);
    let bare = |s: &str| {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s.to_owned()
        }
    };
    if power < -4 || power >= digits as i32 {
        let sign = if power < 0 { '-' } else { '+' };
        return format!("{}e{sign}{:02}", bare(digit), power.abs());
    }
    bare(&format!(
        "{v:.*}",
        (digits as i32 - 1 - power).max(0) as usize
    ))
}
pub(super) fn g(v: f32) -> String {
    sig(v, 6)
}
pub(super) fn css(c: i32) -> String {
    format!("#{:06x}", c & 0xff_ffff)
}
fn shirt(c: i32) -> String {
    format!("#{:06x}", PLAYER_COLORS[c.clamp(0, LAST_COLOR) as usize].1)
}
/// At most `n` bytes of `text`, in whole letters.
pub(super) fn first(text: &str, n: usize) -> &str {
    &text[..text.floor_char_boundary(n)]
}
/// A set's folder as a name: `hud_wad_qwgfx14_3f36e7` is "qwgfx14".
pub(super) fn set_name(folder: &str) -> &str {
    let s = folder.strip_prefix("hud_").unwrap_or(folder);
    let s = s.strip_prefix("wad_").unwrap_or(s);
    match s.rsplit_once('_') {
        Some((name, sum))
            if !name.is_empty()
                && sum.len() == 6
                && sum
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
        {
            name
        }
        _ => s,
    }
}
/// `cl_maxfps`: 0 (no cap) and the usual caps.
pub(super) fn fps_step(now: i32, by: isize) -> i32 {
    const ALL: [i32; 10] = [0, 60, 77, 120, 144, 165, 240, 360, 500, 1000];
    let at = ALL.iter().rposition(|&n| n <= now).unwrap_or(0);
    ALL[at.saturating_add_signed(by).min(ALL.len() - 1)]
}
pub(super) fn quake_colors(now: i32, line: impl Fn(i32) -> String) -> Vec<Swatch> {
    (0..=LAST_COLOR)
        .map(|c| Swatch {
            name: PLAYER_COLORS[c as usize].0,
            ..Swatch::color(shirt(c), line(c), c == now)
        })
        .collect()
}
pub(super) fn team_colors(cmd: &str, now: i32) -> Vec<Swatch> {
    let one = if now >= 0 && top_of(now) == bottom_of(now) {
        top_of(now)
    } else {
        -1
    };
    let mut all = vec![Swatch::color("transparent", format!("{cmd} off"), now < 0)];
    all.extend(quake_colors(one, |c| format!("{cmd} {c}")));
    all
}
/// The style a ready HUD stands for; "": no such one.
fn preset_style(name: &str) -> &str {
    match name {
        "plates" => "placas",
        "bar" => "simples",
        "corners" | "strip" | "focus" => "ezquake",
        "arena" | "edge" | "core" | "league" | "remaster" | "original" | "ezquake" => name,
        _ => "",
    }
}

/// Makes the rows, from the settings in use and the words of the language.
pub struct Maker<'a> {
    pub(super) s: &'a Settings,
    pub(super) kit: &'a Kit,
    pub(super) color: i32,
    defaults: &'static BTreeMap<&'static str, &'static str>,
    words: &'a dyn Fn(&str) -> String,
}
impl<'a> Maker<'a> {
    pub fn new(s: &'a Settings, kit: &'a Kit, words: &'a dyn Fn(&str) -> String) -> Self {
        let mut k = Self {
            s,
            kit,
            color: 0,
            defaults: script_defaults(),
            words,
        };
        k.color = Settings::parse_rgb(k.var("menu_color"))
            .filter(|&c| c >= 0)
            .unwrap_or(MENU_BLUE as i32);
        k
    }
    pub(super) fn t(&self, text: &str) -> String {
        (self.words)(text)
    }
    pub(super) fn var(&self, name: &str) -> &str {
        let usual = || self.defaults.get(name).copied().unwrap_or("");
        self.s.vars.get(name).unwrap_or_else(usual)
    }
    pub(super) fn on(&self, name: &str) -> bool {
        self.var(name) != "0"
    }
    pub(super) fn real(&self, name: &str) -> f32 {
        real_of(self.var(name))
    }
    pub(super) fn module(&self, name: &str) -> &str {
        self.s.module.get(name).map_or("", String::as_str)
    }
    pub(super) fn step(
        &self,
        tab: &'static str,
        label: &str,
        value: impl Into<String>,
        dec: impl Into<String>,
        inc: impl Into<String>,
    ) -> Opt {
        Opt {
            tab,
            label: self.t(label),
            value: value.into(),
            dec: dec.into(),
            inc: inc.into(),
            ..Opt::default()
        }
    }
    pub(super) fn toggle(
        &self,
        tab: &'static str,
        label: &str,
        cmd: &str,
        on: bool,
        yes: &str,
        no: &str,
    ) -> Opt {
        let line = format!("{cmd} {}", u8::from(!on));
        Opt {
            id: cmd.into(),
            on,
            ..self.step(tab, label, self.t(if on { yes } else { no }), "", line)
        }
    }
    pub(super) fn colors(
        &self,
        tab: &'static str,
        label: &str,
        cmd: &str,
        all: Vec<Swatch>,
    ) -> Opt {
        let mut o = self.step(tab, label, "", "", "");
        for s in all.iter().filter(|s| s.on && !s.name.is_empty()) {
            o.label += &format!(": {}", self.t(s.name));
        }
        o.swatches = all;
        o.cmd = cmd.into();
        o
    }
    pub(super) fn words(&self, tab: &'static str, label: &str, cmd: &str, all: Vec<Swatch>) -> Opt {
        Opt {
            swatches: all,
            cmd: cmd.into(),
            wide: true,
            ..self.step(tab, label, "", "", "")
        }
    }
    /// A few values, all in sight: what each is called and the value its command takes.
    pub(super) fn pick(
        &self,
        tab: &'static str,
        label: &str,
        cmd: &str,
        now: &str,
        choices: &[(&str, &str)],
    ) -> Opt {
        let trail = matches!(cmd, "r_rockettrail" | "r_grenadetrail");
        let tint = |name: &str| match name {
            _ if !trail => "transparent",
            "Its own" => "#b8a888",
            "Grenade's" => "#8a8a8a",
            "Rocket's" => "#ff9a3c",
            "Thin" => "#d8d0c0",
            "Smoky" => "#9a9a9a",
            "Plasma, blue" => "#4aa3ff",
            "Lava" => "#ff5a1a",
            "Fuel rod, green" => "#5fe04a",
            "Spiral" => "#c08cff",
            "Light blood" => "#d86a5a",
            "Blood" => "#b01818",
            "Tracer, green" => "#a8e04a",
            "Tracer, orange" => "#ffa030",
            _ => "transparent",
        };
        let mut all: Vec<_> = choices
            .iter()
            .map(|&(name, v)| Swatch {
                css: tint(name).into(),
                ..Swatch::word(format!("{cmd} {v}"), v == now, self.t(name))
            })
            .collect();
        for (i, (name, _)) in choices.iter().enumerate() {
            if matches!(*name, "Off" | "None") {
                all[..=i].rotate_right(1); // nothing at all comes first in every row
            }
        }
        self.words(tab, label, cmd, all)
    }
    /// An effect's strength, as a volume control: nothing at the left end, `top` at the right one, and `full` reads 100%.
    pub(super) fn bar(
        &self,
        tab: &'static str,
        label: &str,
        cmd: &str,
        now: f32,
        top: f32,
        full: f32,
    ) -> Opt {
        self.switch_bar(tab, label, cmd, now, top, full, "", true)
    }
    /// The same where another command, `switch`, turns the effect off and on.
    #[allow(clippy::too_many_arguments)] // one line of the table each
    pub(super) fn switch_bar(
        &self,
        tab: &'static str,
        label: &str,
        cmd: &str,
        now: f32,
        top: f32,
        full: f32,
        switch: &str,
        on: bool,
    ) -> Opt {
        let now = if on { now } else { 0. };
        let steps = f32::from(STEPS);
        let at = if now <= 0. {
            0
        } else {
            (now / top * steps).round().clamp(1., steps) as u8
        };
        let all = (0..=STEPS).map(|i| {
            let line = format!("{cmd} {}", g(top * f32::from(i) / steps));
            let line = match (switch, i) {
                ("", _) => line,
                (_, 0) => format!("{switch} 0"),
                _ if on => line,
                _ => format!("{switch} 1; {line}"),
            };
            Swatch {
                look: "seg",
                ..Swatch::color("transparent", line, if i == 0 { at == 0 } else { i <= at })
            }
        });
        let name = if switch.is_empty() { cmd } else { switch };
        Opt {
            value: if now <= 0. {
                self.t("Off")
            } else {
                format!("{:.0}%", now / full * 100.)
            },
            bar: true,
            ..self.words(tab, label, name, all.collect())
        }
    }
    pub(super) fn letters(&self, label: &str, cmd: &str, sizes: &[i32]) -> Opt {
        let now = number_of(self.var(cmd)) as i32;
        let mut sizes = sizes.to_vec();
        if now > 0
            && let Err(at) = sizes.binary_search(&now)
        {
            sizes.insert(at, now);
        }
        let all = sizes
            .iter()
            .map(|&v| Swatch::word(format!("{cmd} {v}"), v == now, format!("{v}%")));
        self.words("interface", label, cmd, all.collect())
    }
    /// How much of one light there is in the color of the menu.
    pub(super) fn mix(&self, label: &str, shift: u8) -> Opt {
        let now = self.color >> shift & 255;
        let mut o = self.bar("interface", label, "menu_color", now as f32, 255., 1.);
        for (i, s) in (0i32..).zip(&mut o.swatches) {
            let c = self.color & !(255 << shift) | (i * 255 / i32::from(STEPS)) << shift;
            s.cmd = format!("menu_color \"{}\"", Settings::rgb_text(c));
        }
        o.value = now.to_string();
        o
    }
    /// One row: the button of each, and below the name what the one in use does.
    pub(super) fn preset(&self) -> Opt {
        const ALL: [(&str, &str, &str); 8] = [
            (
                "minimo",
                "Fastest",
                "For weak PCs. Walls in plain colors, no particles, no weapon in hand, everything bright.",
            ),
            (
                "competitivo",
                "Fast (classic)",
                "High FPS with Quake's original art, simple sky and water, and no moving lights.",
            ),
            (
                "classico",
                "Faithful (classic)",
                "As Quake was: its art, dots as particles, its sky and water, no glow.",
            ),
            (
                "limpo",
                "Competitive remastered",
                "Remastered textures with classic lighting: no bloom, colored lights, moving sky, or effects that cover opponents.",
            ),
            (
                "medio",
                "Medium",
                "New art and plasma effects, without glow and colored lights.",
            ),
            (
                "eyecandy",
                "Eyecandy",
                "Medium with glow, colored lights, moving sky and shells on powerups. High FPS.",
            ),
            (
                "higheyecandy",
                "High eyecandy",
                "Eyecandy with smooth edges, shadows, halos, moving light in water and a brighter lightning gun. Lower FPS.",
            ),
            (
                "maximo",
                "Maximum",
                "High eyecandy with the smoothest edges (MSAA 8x). The heaviest.",
            ),
        ];
        let worn = match self.s.gfx_preset.as_str() {
            "qwnext" => "eyecandy", // the older names
            "alto" => "higheyecandy",
            v => v,
        };
        let all = ALL.map(|(id, name, _)| {
            Swatch::word(format!("gfx_preset {id}"), worn == id, self.t(name))
        });
        let what = ALL.iter().find(|p| p.0 == worn).map_or(
            "From the lightest to the prettiest. Each one sets everything below at once.",
            |p| p.2,
        );
        Opt {
            hint: self.t(what),
            ..self.words("video", "Quality", "gfx_preset", all.into())
        }
    }
    /// The ready HUDs. A style set by hand in the console counts too.
    pub(super) fn looks(&self) -> Opt {
        let (ready, style) = (self.var("hud_ready"), self.s.hud_style.as_str());
        let plates = self.kit.plates;
        let style = if !plates && matches!(style, "placas" | "league") {
            "simples"
        } else {
            style
        };
        let now = match style {
            _ if !ready.is_empty() && preset_style(ready) == style => ready,
            "ezquake" => "mine",
            "simples" => "bar",
            "placas" => "plates",
            _ => style,
        };
        let remaster = self.kit.hud_pictures.iter().any(|p| p == "hud_remaster");
        let all: Vec<_> = [
            (
                "My own",
                "mine",
                !ready.is_empty() || self.s.hud_style == "ezquake",
            ),
            ("Arena", "arena", true),
            ("Edge", "edge", true),
            ("Core", "core", true),
            ("Corners", "corners", true),
            ("Strip", "strip", true),
            ("Near the crosshair", "focus", true),
            ("League", "league", plates),
            ("Steel plates", "plates", plates),
            ("Quake's bar, remade", "bar", true),
            ("Quake's bar, Remaster", "remaster", remaster),
            ("Quake's bar, Classic", "original", true),
            ("ezQuake's", "ezquake", true),
        ]
        .into_iter()
        .filter(|l| l.2)
        .map(|l| (l.0, l.1))
        .collect();
        self.pick("hud", "Look of the HUD", "hud_preset", now, &all)
    }
    pub(super) fn wear(&self, label: &str, cmd: &str, now: &str) -> Opt {
        let mine = cmd == "skin";
        let usual = self.t(if mine { "Default" } else { "Their own" });
        let mut all = vec![Swatch::word(format!("{cmd} off"), now.is_empty(), usual)];
        let many = self.kit.skins.len();
        all.extend(self.kit.skins.iter().map(|(name, file)| {
            Swatch::word(format!("{cmd} {name}"), name == now, name.as_str())
                .pictured(many, name, file, "skin")
        }));
        if mine {
            // The others may have files that this folder lacks: any name can be typed.
            let listed = all.iter().any(|w| w.on);
            let text = if listed {
                self.t("Type a name")
            } else {
                now.into()
            };
            all.insert(1, Swatch::word(format!("edit skin {now}"), !listed, text));
        }
        self.words(if mine { "jogador" } else { "time" }, label, cmd, all)
    }
    pub(super) fn power(&self, label: &str, cmd: &str) -> Opt {
        let now = self.var(cmd);
        let value = if now.is_empty() {
            self.t("As without it")
        } else {
            now.into()
        };
        self.step("time", label, value, "", format!("edit {cmd} {now}"))
    }
    pub(super) fn folder(&self, label: &str, cmd: &str, usual: &str) -> Opt {
        let now = self.var(cmd);
        let value = if now.is_empty() { usual } else { now };
        self.step("interface", label, value, "", format!("edit {cmd} {now}"))
    }
    pub(super) fn art(&self, label: &str, cmd: &str, v: i32) -> Opt {
        let (walls, players) = (cmd == "r_newart_world", cmd == "r_newart_players");
        let all: Vec<_> = [
            ("Classic", "0", true),
            (
                "Remaster",
                "5",
                !walls && !players && (v == 5 || self.kit.faithful),
            ),
            ("nQuake", "3", !players || v == 3), // the same man as Quake's
            (
                "camQuake",
                "4",
                v == 4 || self.kit.camquake && !walls && !players,
            ), // it has models only
            ("QWNext", "1", true),
            (
                "Competitive",
                "6",
                walls && (v == 6 || self.kit.competitive),
            ),
        ]
        .into_iter()
        .filter(|a| a.2)
        .map(|a| (a.0, a.1))
        .collect();
        self.pick("mundo", label, cmd, &v.to_string(), &all)
    }
    pub(super) fn tints(&self, tab: &'static str, label: &str, cmd: &str) -> Opt {
        let now = self.var(cmd);
        let line = |v: &str| format!("{cmd} \"{v}\"");
        let mut all = vec![Swatch::color("transparent", line(""), now.is_empty())];
        let first = [
            0xff0000, 0xff8000, 0xffff00, 0x00ff00, 0x00ffff, 0x0050ff, 0xff00ff, 0xffffff,
        ];
        let more = PLAYER_COLORS[17..].iter().map(|c| c.1 as i32); // unezQuake's
        for c in first.into_iter().chain(more) {
            let v = Settings::rgb_text(c);
            if all.iter().all(|w| w.cmd != line(&v)) {
                all.push(Swatch::color(css(c), line(&v), now == v));
            }
        }
        if all.iter().all(|w| !w.on)
            && let Some(c) = Settings::parse_rgb(now).filter(|&c| c >= 0)
        {
            all.push(Swatch::color(css(c), line(now), true));
        }
        self.colors(tab, label, cmd, all)
    }
    /// 100% is Quake's 0.6; any strength also turns the jolt on.
    pub(super) fn jolt(&self, label: &str, cmd: &str) -> Opt {
        let on = self.on("v_kicktime");
        let now = if on { self.real(cmd) } else { 0. };
        let mut o = self.bar("efeitos", label, cmd, now, 1.2, 0.6);
        if !on {
            for s in &mut o.swatches[1..] {
                s.cmd += "; v_kicktime 0.5";
            }
        }
        o
    }
    /// `r_viewmodeloffset "right down forward"`; shown with up as the positive side.
    pub(super) fn gun_place(&self, label: &str, axis: usize) -> Opt {
        let mut at = [0f32; 3];
        for (to, word) in at
            .iter_mut()
            .zip(self.var("r_viewmodeloffset").split_ascii_whitespace())
        {
            let v = real_of(word);
            *to = if v > -50. && v < 50. { v } else { 0. };
        }
        let sign = if axis == 1 { -1. } else { 1. };
        let to = |by: f32| {
            let mut v = at;
            v[axis] = (v[axis] + by * sign).clamp(-20., 20.);
            format!("r_viewmodeloffset \"{}\"", v.map(g).join(" "))
        };
        self.step("efeitos", label, g(at[axis] * sign + 0.), to(-1.), to(1.))
    }
    pub(super) fn map_colors(&self, label: &str, which: usize) -> Opt {
        const ALL: [i32; 12] = [
            0x145aff, 0x00bedc, 0x28b446, 0x8c8c3c, 0x823cdc, 0xe646a0, 0xd21e1e, 0xff7814,
            0xe6b432, 0xffffff, 0x969696, 0x0a0a0a,
        ];
        let (cmd, now) = (COLOR_KEYS[which], self.s.map_colors[which]);
        let mut all = vec![Swatch::color("transparent", format!("{cmd} off"), now < 0)];
        let typed = (now >= 0 && !ALL.contains(&now)).then_some(now); // in the console
        for c in ALL.into_iter().chain(typed) {
            let line = format!("{cmd} {}", Settings::rgb_text(c));
            all.push(Swatch::color(css(c), line, c == now));
        }
        self.colors("cores", label, cmd, all)
    }
    /// The shapes to start from; the rows below change any of them.
    pub(super) fn shapes(&self, built: bool) -> Opt {
        const NAMES: [&str; 9] = [
            "gap",
            "thickness",
            "dot",
            "ring",
            "innerring",
            "rotate",
            "segments",
            "segmentgap",
            "segmentrotate",
        ];
        const SHAPES: [(&str, [&str; 9]); 8] = [
            ("0.4", ["0.2", "0.125", "0", "0", "0", "0", "0", "0.4", "0"]),
            (
                "0.4",
                ["0.3", "0.125", "0.2", "0", "0", "0", "0", "0.4", "0"],
            ),
            ("0", ["0.2", "0.125", "0.4", "0", "0", "0", "0", "0.4", "0"]),
            (
                "0",
                ["0", "0.125", "0.2", "0.75", "0", "0", "0", "0.4", "0"],
            ),
            (
                "0.25",
                ["0.5", "0.125", "0", "0.75", "0", "0", "0", "0.4", "0"],
            ),
            (
                "0.4",
                ["0.3", "0.125", "0.2", "0", "0", "45", "0", "0.4", "0"],
            ),
            (
                "0",
                ["0", "0.15", "0.2", "0.75", "0", "0", "4", "0.4", "45"],
            ),
            (
                "0",
                ["0", "0.15", "0.2", "0.75", "0", "0", "3", "0.5", "30"],
            ),
        ];
        let mut all: Vec<_> = SHAPES
            .iter()
            .map(|(line, rest)| {
                let mut v: BTreeMap<_, _> = NAMES.into_iter().zip(*rest).collect();
                v.extend(["up", "down", "left", "right"].map(|side| (side, *line)));
                let mut cmd = String::from("crosshairvec 1");
                let mut on = built;
                for (n, value) in &v {
                    let _ = write!(cmd, "; crosshairvec_{n} {value}");
                    on &= number_of(self.var(&format!("crosshairvec_{n}"))) == number_of(value);
                }
                let img = cross_name(|n| v.get(n).copied().unwrap_or("0"), 96, false);
                Swatch::color("transparent", cmd, on).pictured(0, "", &format!("wad:{img}"), "mark")
            })
            .collect();
        if built && all.iter().all(|s| !s.on) {
            let img = cross_name(|n| self.var(&format!("crosshairvec_{n}")), 96, false);
            all.push(
                Swatch::word("crosshairvec 1", true, self.t("Mine")).pictured(
                    0,
                    "",
                    &format!("wad:{img}"),
                    "mark",
                ),
            );
        }
        self.words("mira", "Built crosshair", "crosshairvec", all)
    }
    /// The numbers of a built crosshair.
    fn parts(&self, all: &mut Vec<Opt>) {
        for (label, names, by, most) in [
            ("Lines", &["up", "down", "left", "right"][..], 0.05, 1.),
            ("Gap in the middle", &["gap"], 0.05, 0.95),
            ("Thickness", &["thickness"], 0.025, 1.),
            ("Dot", &["dot"], 0.05, 1.),
            ("Ring", &["ring"], 0.05, 1.),
            ("Inner ring", &["innerring"], 0.05, 1.),
            ("Ring cut into", &["segments"], 1., 64.),
            ("Rotation", &["rotate"], 15., 360.),
            ("Rotation of the ring", &["segmentrotate"], 15., 360.),
            ("Outline of the crosshair", &["outline"], 0.0125, 0.5),
        ] {
            let v: f32 = self.real(&format!("crosshairvec_{}", names[0]));
            let to = |next: f32| {
                let next = sig(next.clamp(0., most), 3);
                let lines: Vec<_> = names
                    .iter()
                    .map(|n| format!("crosshairvec_{n} {next}"))
                    .collect();
                lines.join("; ")
            };
            let value = if most > 1. {
                format!("{v:.0}")
            } else {
                format!("{:.0}%", v * 100.)
            };
            all.push(self.step("mira", label, value, to(v - by), to(v + by)));
        }
    }
    /// The player's sets of map textures: one choice for every map and one for the map being played.
    fn packs(&self) -> Vec<Opt> {
        let mut rows = vec![];
        let every = self.var("r_texturepack_all");
        for map in ["all", &lower_name(&self.kit.map)] {
            let any = map == "all";
            let mut names: Vec<&str> = vec![];
            for p in &self.kit.packs {
                if (any || p.map == map || p.map == "all") && !names.contains(&p.name.as_str()) {
                    names.push(&p.name);
                }
            }
            if map.is_empty() || names.is_empty() {
                continue;
            }
            let now = self.var(&format!("r_texturepack_{map}"));
            let none = every.is_empty() || every == "off";
            let mut all = vec![Swatch::word(
                format!("texturepack off {map}"),
                now == "off" || now.is_empty() && (any || none),
                self.t("None"),
            )];
            if !any && !none {
                all.push(Swatch::word(
                    format!("texturepack default {map}"),
                    now.is_empty(),
                    self.t("As every map"),
                ));
            }
            all.extend(names.iter().map(|&name| {
                let shown = if name == "qwnext_complete" {
                    "QWNext"
                } else {
                    name
                };
                Swatch::word(format!("texturepack \"{name}\" {map}"), now == name, shown)
            }));
            let label = if any {
                "Extra textures, on every map"
            } else {
                "Extra textures"
            };
            let mut row = self.words("mundo", label, "texturepack", all);
            if !any {
                row.label += &format!(": {map}");
            }
            rows.push(row);
        }
        let again = self.t("Look again");
        rows.push(self.step(
            "mundo",
            "Folders of map textures",
            again,
            "",
            "texturepack refresh",
        ));
        rows
    }
    /// The look of all the weapons, then a row for each with every skin it has in sight. One not earned yet can be chosen; the
    /// hint says what is missing, and the common look shows until then.
    fn arsenal(&self, all: &mut Vec<Opt>) {
        let kit = self.kit;
        let worn = self.s.new_weapons;
        let looks = [
            ("Classic", 0, true),
            ("Remaster", 5, kit.faithful),
            ("nQuake", 3, true),
            ("camQuake", 4, kit.camquake),
            ("QWNext", 1, true),
        ];
        let looks = looks
            .iter()
            .filter(|l| l.2 || worn == l.1)
            .map(|&(name, v, _)| {
                Swatch::word(format!("r_newart_weapons {v}"), worn == v, self.t(name))
            });
        all.push(Opt {
            hint: self.t("The look of every weapon. Below, one can have another."),
            ..self.words("arsenal", "All weapons", "", looks.collect())
        });
        if kit.museum {
            let hall = "A hall with every look side by side: weapons, nails, rockets, lightning, armour, boxes. Aim at one and press attack to use it. It is saved.";
            let both = vec![
                Swatch::word("map museum", false, self.t("Open the museum")),
                Swatch::word("model_art off", false, self.t("Forget choices")),
            ];
            all.push(Opt {
                hint: self.t(hall),
                ..self.words("arsenal", "Choose by walking", "", both)
            });
        }
        for w in &WEAPONS {
            let usual = [
                ("qwnext", "Same as all", true),
                ("quake", "Classic", true),
                ("faithful", "Remaster", kit.faithful),
                ("nquake", "nQuake", true),
                ("camquake", "camQuake", kit.camquake),
                ("remastered", "QWNext", true),
            ];
            let mut skins: Vec<_> = usual
                .iter()
                .filter(|l| l.2)
                .map(|l| (l.0, l.1, "", 0))
                .collect();
            skins.extend(
                kit.arsenal
                    .iter()
                    .filter(|k| k.weapon == w.id)
                    .map(|k| (k.id.as_str(), k.name.as_str(), k.author.as_str(), k.frags)),
            );
            let worn = self.s.weapon_skins.get(w.id);
            let at = skins
                .iter()
                .rposition(|k| worn.is_some_and(|id| id == k.0))
                .unwrap_or(0);
            let have = kit.frags.get(w.id).copied().unwrap_or(0);
            let chips = skins.iter().enumerate().map(|(i, &(id, name, _, frags))| {
                let left = if have < frags {
                    format!("  {have}/{frags}")
                } else {
                    String::new()
                };
                Swatch {
                    locked: have < frags,
                    ..Swatch::word(
                        format!("weapon_skin {} {id}", w.id),
                        i == at,
                        self.t(name) + &left,
                    )
                }
            });
            let (_, _, author, frags) = skins[at];
            let hint = if have < frags {
                format!("{}: {have} / {frags} frags", self.t("Locked"))
            } else if !author.is_empty() {
                format!("{}: {author}", self.t("Author"))
            } else {
                String::new()
            };
            all.push(Opt {
                hint,
                ..self.words("arsenal", w.name, "", chips.collect())
            });
        }
    }
    /// What a key ends up doing: its line, or a script of the player that leads to `cmd`. For a weapon the first of "weapon 7 3".
    fn leads(&self, line: &str, cmd: &str, deep: u8) -> bool {
        line == cmd
            || line.split(';').any(|part| {
                let mut words = part.split_ascii_whitespace();
                let (verb, first) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
                let both = if first.is_empty() {
                    cmd == verb
                } else {
                    cmd.split_once(' ') == Some((verb, first))
                };
                both && !verb.is_empty()
                    || matches!(verb, "weapon" | "+fire" | "+fire_ar")
                        && cmd.strip_prefix("impulse ") == Some(first)
                    || deep > 0
                        && self
                            .s
                            .aliases
                            .get(&lower_name(verb))
                            .is_some_and(|a| self.leads(a, cmd, deep - 1))
            })
    }
    /// The keys that run a line now: one's own, or else those of the start.
    fn keys(&self, cmd: &str) -> String {
        let own = self.s.binds.iter().filter(|(_, l)| self.leads(l, cmd, 3));
        let mut keys: Vec<&str> = own.map(|(key, _)| key.as_str()).collect();
        if keys.is_empty() {
            keys = Settings::default_binds()
                .into_iter()
                .filter(|(key, line)| *line == cmd && !self.s.binds.contains_key(*key))
                .map(|(key, _)| key)
                .collect();
        }
        keys.join(", ")
    }
    /// The keys: clicking one waits for another.
    fn controls(&self, all: &mut Vec<Opt>, query: &str) {
        let capture = self.kit.capture.as_str();
        let key = |tab, label: String, keys: String, line: String, id: String, on: bool| Opt {
            tab,
            label,
            value: if on {
                self.t("Press a key (Esc cancels, Backspace clears)")
            } else if keys.is_empty() {
                "—".into()
            } else {
                keys
            },
            inc: line,
            id,
            on,
            ..Opt::default()
        };
        for &(label, cmd) in ACTIONS {
            let id = format!("bind-{}", cmd.replace(' ', "-").replace('+', "x"));
            let line = format!("capture {cmd}");
            all.push(key(
                "controles",
                self.t(label),
                self.keys(cmd),
                line,
                id,
                capture == cmd,
            ));
        }
        all.push(self.toggle(
            "assistir",
            "Keys of their own while broadcasting",
            "viewer_keys",
            self.on("viewer_keys"),
            "On",
            "Off",
        ));
        for &(label, cmd, _) in Settings::CAST_ACTIONS {
            let on = capture.strip_prefix("broadcast ") == Some(cmd);
            let line = format!("capture_broadcast {cmd}");
            let keys = self.s.cast_keys(cmd);
            all.push(key(
                "assistir",
                self.t(label),
                keys,
                line,
                String::new(),
                on,
            ));
        }
        if !query.is_empty() {
            all.push(key(
                "controles",
                self.t("Bind a key to this command"),
                self.keys(query),
                format!("capture {query}"),
                "bind-typed".into(),
                capture == query,
            ));
        }
        for (name, line) in &self.s.binds {
            if !line.is_empty() && ACTIONS.iter().all(|a| a.1 != line) {
                all.push(Opt {
                    tab: "controles",
                    label: format!("{} {name}", self.t("Key")),
                    value: line.clone(),
                    dec: format!("unbind {name}"),
                    ..Opt::default()
                });
            }
        }
    }
    /// The rows of the section `tab`, or those of every section that `query` finds.
    pub fn page(&self, tab: &str, query: &str) -> Vec<Opt> {
        let (s, kit) = (self.s, self.kit);
        let mut all = rows(self);
        let after = all.iter().position(|o| o.cmd == "r_newart_world");
        let at = after.map_or(all.len(), |at| at + 1);
        all.splice(at..at, self.packs());
        if number_of(self.var("crosshairvec")) as i32 != 0 {
            self.parts(&mut all); // only while it is the one in use
        }
        if let Some(o) = all.iter_mut().find(|o| o.cmd == "r_playermodel") {
            let have = frags_for(&kit.frags, "player");
            let level = player_level(have);
            o.hint = format!(
                "{}: {level}   ({have} / {} frags)",
                self.t("Your level"),
                level_frags(level + 1)
            );
        }
        all.retain(|o| {
            if kit.museum {
                // No pictures in this folder, and a HUD that has no use for its own.
                let empty = matches!(o.cmd.as_str(), "crosshairimage" | "gl_consolefont")
                    && o.swatches.is_empty();
                !empty && (o.cmd != "hud_pictures" || s.hud_style == "ezquake")
            } else {
                o.inc != "map museum" // a package without art has no such map
            }
        });
        if cfg!(windows) {
            all.retain(|o| o.cmd != "s_desiredsamples"); // it hands out its shortest, 10 ms, whatever is asked
        }
        self.arsenal(&mut all);
        self.controls(&mut all, query);
        if kit.share < 0 {
            all.retain(|o| o.cmd != "share" && !o.inc.starts_with("share"));
        }
        let mut places = HashMap::new();
        for (i, &(tab, _, cmds)) in BLOCKS.iter().enumerate() {
            for (n, &cmd) in cmds.iter().enumerate() {
                places.insert((if cmd == "*" { tab } else { "" }, cmd), (i, n));
            }
        }
        let mut shown = vec![];
        for mut o in all {
            if o.cmd.is_empty() {
                // From the line it runs: "r_bloom 1", "edit team x", "capture +jump".
                let line = if o.inc.is_empty() { &o.dec } else { &o.inc };
                let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
                o.cmd = match verb {
                    "capture" => rest.trim_start().into(),
                    "edit" => rest.split(' ').next().unwrap_or("").into(),
                    "unbind" => o.dec.clone(),
                    _ => verb.into(),
                };
            }
            let named = places.get(&("", o.cmd.as_str()));
            let Some(&place) = named.or_else(|| places.get(&(o.tab, "*"))) else {
                debug_assert!(false, "no block for {}", o.cmd);
                continue;
            };
            if o.cmd == "capture_broadcast" {
                o.cmd = o.inc["capture_broadcast ".len()..].into();
            }
            let (section_id, title, _) = BLOCKS[place.0];
            if query.is_empty() && section_id != tab {
                continue;
            }
            if o.hint.is_empty() && !hint(&o.cmd).is_empty() {
                o.hint = self.t(hint(&o.cmd));
            }
            if o.cmd.starts_with("fx_") && o.cmd != "fx_marks" {
                for w in &mut o.swatches {
                    w.on &= s.particles == 2; // chosen in a preset with Quake's dots: our effects come on with it
                    w.cmd += "; r_particles 2";
                }
            }
            if !query.is_empty() {
                let mut text = format!(
                    "{} {} {} {} {}",
                    o.label,
                    o.cmd,
                    o.hint,
                    self.t(section(section_id)),
                    self.t(title)
                );
                if o.cmd == "gfx_preset" {
                    for w in &o.swatches {
                        let _ = write!(text, " {}", w.text);
                    }
                }
                if !words_match(&text, query) {
                    continue;
                }
            }
            shown.push((place, o));
        }
        shown.sort_by_key(|o| o.0);
        let mut before = usize::MAX;
        for (place, o) in &mut shown {
            if std::mem::replace(&mut before, place.0) != place.0 {
                let (tab, title, _) = BLOCKS[place.0];
                o.head = self.t(title);
                if !query.is_empty() {
                    let colon = if o.head.is_empty() { "" } else { ": " };
                    o.head = format!("{}{colon}{}", self.t(section(tab)), o.head);
                }
            }
        }
        shown.into_iter().map(|o| o.1).collect()
    }
}

/// The name of the picture of a built crosshair, from its numbers.
pub fn cross_name<'a>(value: impl Fn(&str) -> &'a str, size: i32, rim: bool) -> String {
    let mut name = format!("crossvec/{}/{}", size.clamp(8, 512), u8::from(rim));
    for (part, most) in [
        ("up", 1f32),
        ("down", 1.),
        ("left", 1.),
        ("right", 1.),
        ("gap", 0.95),
        ("thickness", 1.),
        ("dot", 1.),
        ("ring", 1.),
        ("innerring", 1.),
        ("rotate", 360.),
        ("segments", 64.),
        ("segmentgap", 0.95),
        ("segmentrotate", 360.),
        ("outline", 0.5),
    ] {
        let v = real_of(value(part));
        let least = if most > 64. { -most } else { 0. };
        let v = if v.is_finite() {
            v.clamp(least, most)
        } else {
            0.
        };
        let _ = write!(name, "/{}", sig(v, 4));
    }
    name
}
