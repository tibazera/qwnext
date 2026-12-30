//! What lies over the game: health and weapons, the match, prints, frags and the scoreboard, as flat dark plates.

use std::collections::{HashMap, VecDeque};

use qwcore::client::config::Config;
use qwcore::client::live::{NetTimes, Print};
use qwcore::client::obituary::{self, Obituary};
use qwcore::client::scene::is_spectator;
use qwcore::client::script::{color_runs, from_bytes, leading, plain};
use qwcore::proto::info;
use qwcore::proto::svc::Parser;
use qwcore::proto::text::readable;
use qwcore::world::collision::{LAVA, SLIME, WATER};
use qwcore::world::texture::Palette;

use crate::ui::{
    ACCENT, BAD, DEEP, EDGE, FAINT, Face, GOOD, HOT, LINE, PANEL, RAISED, Rect, SOFT, Style, TEXT,
    Ui, WARN, WHITE, faded, opaque, style,
};
use crate::watch;

pub const PLATE: u32 = 0x0c0c10d8;
pub const BLUE: u32 = 0x4aa3ffff;
/// Red letters of the game.
const RED: u32 = 0xe0402aff;
const CENTER_TIME: f64 = 2.5;
const MOST_LINES: usize = 24;
const GUNS: [&str; 8] = ["axe", "sg", "ssg", "ng", "sng", "gl", "rl", "lg"];
const AMMO: [&str; 4] = ["shells", "nails", "rockets", "cells"];
/// Which of the four ammos each weapon takes.
const TAKES: [usize; 8] = [4, 0, 0, 1, 1, 2, 2, 3];
/// Items, by their bits.
const POWERS: [(i32, &str, &str); 4] = [
    (22, "quad", "Quad"),
    (20, "pent", "Pentagram"),
    (19, "ring", "Ring"),
    (21, "suit", "Suit"),
];

/// Pieces of a line, each in its colour.
type Runs = Vec<(u32, String)>;

struct Kill {
    at: f64,
    what: Obituary,
    color: u32,
}

/// Counted from the prints: kills, deaths, teammates killed and suicides.
type Tally = [u32; 4];

#[derive(Default)]
pub struct Hud {
    notify: VecDeque<(f64, Runs)>,
    kills: VecDeque<Kill>,
    tallies: HashMap<String, Tally>,
    center: (u64, f64),
    /// What tints the view after a hit and after a pickup, and the counts they were seen at.
    hurt: f64,
    bonus: f64,
    seen: (u64, u64),
    last: f64,
    frames: (f64, u32),
    fps: u32,
    /// What KTX says of the match, and when it began to say so, or when the match began.
    status: String,
    since: f64,
    map: i32,
}

/// What the program knows and the server does not say.
pub struct View<'a> {
    pub now: f64,
    pub config: &'a Config,
    pub palette: &'a Palette,
    pub scores: bool,
    /// Whose eyes these are, when they are not ours.
    pub watched: Option<usize>,
    /// What the eyes are in: contents of the map.
    pub inside: i32,
    pub speed: f32,
    pub net: Option<NetTimes>,
    /// Names over the players that are seen: in points of the screen.
    pub names: &'a [(usize, [f32; 2])],
    pub place: &'a dyn Fn([f32; 3]) -> String,
}

pub fn name_of(p: &Parser, slot: usize) -> String {
    readable(info::get(&p.players[slot].userinfo, b"name"))
}

fn team_of(p: &Parser, slot: usize) -> String {
    readable(info::get(&p.players[slot].userinfo, b"team"))
}

/// Shirt and trousers.
pub fn shirts(p: &Parser, slot: usize, palette: &Palette) -> [u32; 2] {
    [b"topcolor".as_slice(), b"bottomcolor"].map(|key| {
        let c = leading(&from_bytes(info::get(&p.players[slot].userinfo, key)));
        shirt(c as i32, palette)
    })
}

pub fn shirt(color: i32, palette: &Palette) -> u32 {
    // those of the first half go from dark to light, the others from light to dark
    let row = color.clamp(0, 13) as usize;
    opaque(palette[row * 16 + if row < 8 { 11 } else { 4 }])
}

/// The letters of the game in pieces of one colour, in plain ones.
pub fn runs(raw: &str, usual: u32) -> Runs {
    let mut out = Runs::new();
    for (color, text) in color_runs(raw) {
        let mut piece: (u32, Vec<u8>) = (usual, Vec::new());
        for c in text
            .chars()
            .filter(|c| !matches!(c, '{' | '}' | '\n' | '\r'))
        {
            let byte = u8::try_from(c).unwrap_or(b'?');
            let shade = match color {
                Some(rgb) => opaque(rgb),
                None if byte >= 0xa0 => RED,
                None => usual,
            };
            if shade != piece.0 && byte != b' ' {
                if !piece.1.is_empty() {
                    out.push((piece.0, readable(&piece.1)));
                }
                piece = (shade, Vec::new());
            }
            piece.1.push(byte);
        }
        out.push((piece.0, readable(&piece.1)));
    }
    out
}

fn draw_runs(ui: &mut Ui, s: Style, [mut x, y]: [f32; 2], line: &Runs, share: f32) -> f32 {
    for (color, text) in line {
        x = ui.text_shadow(s.color(faded(*color, share)), [x, y], text);
    }
    x
}

/// "090", each digit from 0 to 9, or "R G B".
fn tracker_color(text: &str) -> Option<u32> {
    let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(10)).collect();
    if let ([r, g, b], 3) = (&digits[..], text.len()) {
        return Some(opaque([r, g, b].map(|d| (d * 255 / 9) as u8)));
    }
    let parts: Option<Vec<u8>> = text.split(' ').map(|n| n.parse().ok()).collect();
    Some(opaque(parts?.try_into().ok()?))
}

fn clock(seconds: i32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

struct Match {
    limit: i32,
    gone: i32,
}

impl Hud {
    fn players(p: &Parser) -> Vec<usize> {
        let there = |i: &usize| !p.players[*i].userinfo.is_empty() && !is_spectator(p, *i);
        (0..p.players.len()).filter(there).collect()
    }

    pub fn print(&mut self, print: &Print, p: &Parser, c: &Config, now: f64) {
        let names: Vec<_> = Hud::players(p).into_iter().map(|i| name_of(p, i)).collect();
        if let Some(what) = obituary::read(&print.text, &names) {
            self.count(&what);
            let color = kill_color(&what, p, c);
            self.kills.push_back(Kill {
                at: now,
                what,
                color,
            });
            if self.kills.len() > 12 {
                self.kills.pop_front();
            }
            // 2: only in the list
            if c.int("con_fragmessages") != 1 {
                return;
            }
        }
        let text = print.text.as_str();
        let hidden = (c.is_on("ignore_no_weapon") && text.starts_with("no weapon"))
            || (c.is_on("ignore_not_enough_ammo") && text.starts_with("not enough ammo"));
        if !hidden {
            self.say(&print.raw, now);
        }
    }

    /// Who killed this player last, and when.
    pub fn killer_of(&self, name: &str) -> Option<(f64, &str)> {
        let kill = self.kills.iter().rev().find(|k| k.what.victim == name)?;
        let killer = kill.what.killer.as_str();
        (!killer.is_empty() && killer != name).then_some((kill.at, killer))
    }

    pub fn say(&mut self, raw: &str, now: f64) {
        for line in raw.split('\n').filter(|l| !l.trim().is_empty()) {
            self.notify.push_back((now, runs(line, TEXT)));
        }
        while self.notify.len() > MOST_LINES {
            self.notify.pop_front();
        }
    }

    fn count(&mut self, o: &Obituary) {
        let mut add = |name: &str, what: usize| {
            if !name.is_empty() {
                self.tallies.entry(name.to_owned()).or_default()[what] += 1;
            }
        };
        if o.teamkill {
            add(&o.killer, 2);
        } else if !o.suicide {
            add(&o.killer, 0);
        } else {
            add(&o.victim, 3);
        }
        add(&o.victim, 1);
    }

    /// From KTX's "status": each change of it sets the clock right.
    fn read_match(&mut self, p: &Parser, now: f64) -> Match {
        let info = |key: &[u8]| p.serverinfo.get(key).map(|v| readable(v));
        let status = info(b"status").unwrap_or_default().to_ascii_lowercase();
        let limit = leading(&info(b"timelimit").unwrap_or_default()).max(0.0) as i32 * 60;
        if status != self.status || now < self.since || p.servercount != self.map {
            let begins = self.is_waiting() && !status.starts_with(['s', 'c']);
            if begins || p.servercount != self.map {
                self.tallies.clear();
            }
            let left = leading(&status) as i32 * 60;
            self.since = if status.contains("min left") {
                now - f64::from((limit - left).max(0))
            } else if status.is_empty() {
                0.0
            } else {
                now
            };
            (self.status, self.map) = (status, p.servercount);
        }
        Match {
            limit,
            gone: (now - self.since) as i32,
        }
    }

    fn is_waiting(&self) -> bool {
        self.status == "standby" || self.status == "countdown"
    }

    /// `V_CalcBlend`: the liquid that the eyes are in, hits and pickups.
    fn tint(&mut self, ui: &mut Ui, p: &Parser, v: &View<'_>) {
        let past = (v.now - self.last).max(0.0);
        self.last = v.now;
        self.hurt = (self.hurt - 150.0 * past).max(0.0);
        self.bonus = (self.bonus - 100.0 * past).max(0.0);
        if p.damage_count > self.seen.0 {
            let damage = f64::from(p.damage_armor) + f64::from(p.damage_blood);
            self.hurt = (self.hurt + 3.0 * (damage * 0.5).max(10.0)).min(150.0);
        }
        if p.bonus_count > self.seen.1 {
            self.bonus = 50.0;
        }
        self.seen = (p.damage_count, p.bonus_count);
        let c = v.config;
        if !c.is_on("gl_polyblend") {
            return;
        }
        let share = |name| f64::from(c.number(name));
        let items = if p.stats[0] > 0 { p.stats[15] } else { 0 };
        let power = match items {
            i if i & (1 << 22) != 0 => ([0, 0, 255], 30.0 * share("v_quadcshift")),
            i if i & (1 << 20) != 0 => ([255, 255, 0], 30.0 * share("v_pentcshift")),
            i if i & (1 << 19) != 0 => ([100, 100, 100], 100.0 * share("v_ringcshift")),
            i if i & (1 << 21) != 0 => ([0, 255, 0], 20.0 * share("v_suitcshift")),
            _ => ([0; 3], 0.0),
        };
        let liquid = match v.inside {
            WATER => ([130, 80, 50], 128.0),
            SLIME => ([0, 25, 5], 150.0),
            LAVA => ([255, 80, 0], 150.0),
            _ => ([0; 3], 0.0),
        };
        let liquid = (liquid.0, liquid.1 * share("v_contentblend"));
        let blood = if p.damage_armor > 0 {
            [200, 100, 100]
        } else {
            [255, 0, 0]
        };
        let hurt = (blood, self.hurt * share("v_damagecshift"));
        let bonus = ([215, 186, 69], self.bonus * share("cl_bonusflash"));
        let whole = [0.0, 0.0, ui.size[0], ui.size[1]];
        let most = share("gl_cshiftpercent") / 100.0;
        for (color, percent) in [liquid, power, hurt, bonus] {
            let seen = percent * most / 255.0;
            if seen > 0.0 {
                ui.fill(whole, faded(opaque(color), seen as f32));
            }
        }
    }

    /// Those that the scoreboard and the strip need too.
    fn count_frames(&mut self, now: f64) {
        self.frames.1 += 1;
        if now - self.frames.0 >= 0.5 {
            let time = (now - self.frames.0).max(0.001);
            self.fps = (f64::from(self.frames.1) / time).round() as u32;
            self.frames = (now, 0);
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, p: &Parser, v: &View<'_>) {
        let c = v.config;
        let [w, h] = ui.size;
        self.count_frames(v.now);
        self.tint(ui, p, v);
        let game = self.read_match(p, v.now);
        let scores = v.scores || p.intermission;
        let watching = p.spectator && v.watched.is_none();

        self.lines(ui, c, v.now);
        self.corner(ui, c, v);
        if p.centerprint_count != self.center.0 {
            self.center = (p.centerprint_count, v.now);
        }
        if v.now - self.center.1 < CENTER_TIME && self.center.0 > 0 && !scores {
            let s = style(Face::Text, 20.0, TEXT);
            let text = from_bytes(&p.centerprint);
            for (i, line) in text.split('\n').enumerate() {
                let line = runs(line, TEXT);
                let whole: String = line.iter().map(|(_, t)| t.as_str()).collect();
                let x = (w - ui.width(s, &whole)) / 2.0;
                draw_runs(ui, s, [x, h * 0.31 + i as f32 * 24.0], &line, 1.0);
            }
        }
        if !scores && c.is_on("hud") {
            if c.is_on("scr_autoid") {
                names(ui, p, v);
            }
            if c.is_on("hud_match") {
                self.strip(ui, p, v, &game);
            }
            if c.is_on("hud_team") && !watch::shows_all(p, v) {
                mates(ui, p, v);
            }
        }
        if !p.intermission && !watching {
            crosshair(ui, c);
        }
        if let Some(player) = v.watched.filter(|_| !p.intermission) {
            let s = style(Face::Label, 24.0, WHITE).gap(1.0);
            let name = name_of(p, player);
            let wide = ui.width(s, &name) + 40.0;
            let at = [(w - wide) / 2.0, h - 146.0, wide, 36.0];
            ui.panel(at, 8.0, PLATE, LINE);
            ui.text_center(s, [w / 2.0, h - 128.0], &name);
        }
        if watching && !p.intermission {
            let s = style(Face::Text, 15.0, TEXT);
            let hint = ui.t("Attack: follow a player");
            let head = ui.t("Free camera");
            ui.text_center(s, [w / 2.0, h - 48.0], &format!("{head}  ·  {hint}"));
        } else if !p.intermission && c.is_on("hud") {
            plates(ui, p, v);
        }
        if scores {
            self.scoreboard(ui, p, v, &game);
        }
    }

    fn lines(&mut self, ui: &mut Ui, c: &Config, now: f64) {
        let time = f64::from(c.number("con_notifytime")).max(0.5);
        self.notify.retain(|(at, _)| now - at < time);
        let most = c.int("_con_notifylines").clamp(0, 16) as usize;
        let skip = self.notify.len().saturating_sub(most);
        let s = style(Face::Text, 16.0, TEXT);
        for (i, (at, line)) in self.notify.iter().skip(skip).enumerate() {
            let left = ((time - (now - at)) / 0.4).min(1.0) as f32;
            draw_runs(ui, s, [12.0, 74.0 + i as f32 * 21.0], line, left);
        }
    }

    /// Top right: frames, ping, and under them who killed whom.
    fn corner(&mut self, ui: &mut Ui, c: &Config, v: &View<'_>) {
        let right = ui.size[0] - 10.0;
        let s = style(Face::Mono, 12.0, GOOD);
        let mut parts = Vec::new();
        if let Some(net) = v.net.filter(|_| c.is_on("show_ping")) {
            let ping = net.average.as_millis();
            let color = if net.loss > 0 || ping > 150 {
                WARN
            } else {
                SOFT
            };
            let loss = (net.loss > 0).then(|| format!(" {}% loss", net.loss));
            parts.push((color, format!("{ping} ms{}", loss.unwrap_or_default())));
        }
        if c.is_on("show_fps") {
            parts.push((GOOD, format!("{} fps", self.fps)));
        }
        let mut x = right;
        for (color, text) in parts.into_iter().rev() {
            let wide = ui.width(s, &text) + 16.0;
            ui.panel([x - wide, 36.0, wide, 21.0], 6.0, 0x0c0c10c8, LINE);
            ui.text(s.color(color), [x - wide + 8.0, 46.5], &text);
            x -= wide + 6.0;
        }
        if c.is_on("show_speed") {
            let [w, h] = ui.size;
            let s = style(Face::Title, 25.0, TEXT);
            ui.text_center(s, [w / 2.0, h * 0.6], &format!("{:.0}", v.speed));
        }
        if v.net.is_some_and(|n| n.quiet.as_secs_f32() > 1.0) {
            let s = style(Face::Label, 20.0, WARN);
            let text = ui.t("The server is not answering").to_uppercase();
            ui.text_center(s, [ui.size[0] / 2.0, 90.0], &text);
        }

        let time = f64::from(c.number("r_tracker_time")).max(1.0);
        self.kills.retain(|k| v.now - k.at < time);
        let scale = c.number("r_tracker_scale").clamp(0.5, 3.0);
        let scale = 1.0 + (scale - 1.0) * 0.5; // that of ezQuake starts from smaller letters
        let s = style(Face::Text, 15.0 * scale, TEXT);
        let high = 28.0 * scale;
        for (i, k) in self.kills.iter().rev().take(6).enumerate() {
            let left = ((time - (v.now - k.at)) / 0.4).min(1.0) as f32;
            let y = 64.0 + i as f32 * (high + 3.0);
            kill_line(ui, s, k, [right, y, high, left]);
        }
    }

    /// The match at a glance: two sides, their frags and the time that is left.
    fn strip(&self, ui: &mut Ui, p: &Parser, v: &View<'_>, game: &Match) {
        let sides = sides(p, v);
        if sides.is_empty() {
            return;
        }
        let middle = (ui.size[0] / 2.0).round();
        let at = [middle - 280.0, 0.0, 560.0, 40.0];
        let bottom = [false, false, true, true];
        ui.round_some([at[0], 2.0, at[2], at[3]], 10.0, bottom, ACCENT);
        ui.round_some(at, 10.0, bottom, 0x0c0c10ff);
        let name = style(Face::Label, 19.0, TEXT).gap(1.0);
        let frags = style(Face::Title, 31.0, WHITE);
        for (i, (label, count, color)) in sides.iter().take(2).enumerate() {
            let way = if i == 0 { -1.0 } else { 1.0 };
            let x = middle + way * 84.0;
            ui.text_center(frags, [x, 20.0], &count.to_string());
            ui.fill([x + way * 32.0 - 3.0, 0.0, 6.0, 40.0], *color);
            let label = ui.fitted(name, &label.to_uppercase(), 140.0);
            let from = x + way * 47.0;
            if i == 0 {
                ui.text_right(name, [from, 20.0], &label);
            } else {
                ui.text(name, [from, 20.0], &label);
            }
        }
        let note = match self.status.as_str() {
            "standby" => Some("Warmup"),
            "countdown" => Some("Get ready"),
            _ => None,
        };
        if let Some(note) = note {
            let s = style(Face::Label, 16.0, WARN).gap(1.5);
            let note = ui.t(note).to_uppercase();
            ui.text_center(s, [middle, 20.0], &note);
        } else {
            let left = if game.limit > 0 {
                (game.limit - game.gone).max(0)
            } else {
                game.gone
            };
            let late = game.limit > 0 && left <= 60;
            let s = style(Face::MonoBold, 20.0, if late { BAD } else { TEXT });
            ui.text_center(s, [middle, 20.0], &clock(left));
        }
    }

    fn scoreboard(&self, ui: &mut Ui, p: &Parser, v: &View<'_>, game: &Match) {
        let players = Hud::players(p);
        let teams = team_table(p, v, &players);
        let [w, h] = ui.size;
        let wide = 960.0_f32.min(w - 40.0);
        let x = (w - wide) / 2.0;
        let rows = players.len() as f32;
        let whole = 100.0 + teams.len() as f32 * 62.0 + rows * 35.0 + 44.0;
        // many players: everything a little lower
        let part = (h * 0.84 / whole).min(1.0);
        let row = 35.0 * part;
        let mut y = (h * 0.08).max(48.0);
        let top = y;
        let high = 91.0 + teams.len() as f32 * (52.0 * part + 10.0) + rows * row + 6.0;
        ui.round([x, y, wide, high], 12.0, 0x0c0c10f2);
        ui.fill([x, y, wide, 3.0], ACCENT);
        ui.shade([x, y + 3.0, wide, 60.0], [RAISED, PANEL, PANEL, RAISED]);
        ui.fill([x, y + 3.0, 10.0, 60.0], DEEP);
        let info = |key: &[u8]| p.serverinfo.get(key).map(|v| readable(v));
        let title = style(Face::Title, 28.0, WHITE);
        let name = info(b"hostname").unwrap_or_else(|| readable(&p.levelname));
        ui.text_fitted(
            title,
            [x + 34.0, y + 33.0],
            &name.to_uppercase(),
            wide - 400.0,
        );
        let map = p.models.get(1).map(|m| readable(m)).unwrap_or_default();
        let map = map.trim_start_matches("maps/").trim_end_matches(".bsp");
        let mut facts = vec![map.to_owned()];
        facts.extend(info(b"mode"));
        facts.push(if self.is_waiting() {
            ui.t("Warmup").to_owned()
        } else {
            clock((game.limit - game.gone).max(0))
        });
        let small = style(Face::Text, 12.0, HOT).gap(2.0);
        let facts = facts.join(", ").to_uppercase();
        ui.text_right(small, [x + wide - 20.0, y + 33.0], &facts);
        y += 63.0;

        let columns = [
            ("Kills", 484.0),
            ("Deaths", 560.0),
            ("Tks", 636.0),
            ("Self", 712.0),
            ("Minutes", 788.0),
            ("Ping", 864.0),
            ("Loss", 940.0),
        ];
        let columns = columns.map(|(label, at)| (label, x + at / 960.0 * wide));
        ui.fill([x, y, wide, 28.0], PANEL);
        let head = style(Face::Text, 11.0, FAINT).gap(1.5);
        ui.text(head, [x + 24.0, y + 14.0], "FRAGS");
        let label = ui.t("Player").to_uppercase();
        ui.text(head, [x + 94.0, y + 14.0], &label);
        for (label, right) in columns {
            let label = ui.t(label).to_uppercase();
            ui.text_right(head, [right, y + 14.0], &label);
        }
        y += 28.0;
        let me = v.watched.or((!p.spectator).then_some(p.playernum));
        let number = style(Face::Mono, 13.0, SOFT);
        for team in &teams {
            if !team.name.is_empty() || teams.len() > 1 {
                y += 10.0;
                let high = 52.0 * part;
                let dark = team.color & !0xff | 0x20;
                ui.shade([x, y, wide, high], [team.color, dark, dark, team.color]);
                ui.shade([x + 10.0, y, wide - 10.0, high], [0x50, 0xa0, 0xa0, 0x50]);
                let big = style(Face::Title, 40.0 * part, WHITE);
                let middle = y + high / 2.0;
                ui.text_center(big, [x + 55.0, middle], &team.frags.to_string());
                let name = style(Face::Title, 28.0 * part, WHITE);
                ui.text(name, [x + 94.0, middle], &team.name.to_uppercase());
                y += high;
            }
            for &slot in &team.players {
                let player = &p.players[slot];
                let at = [x, y, wide, row];
                if Some(slot) == me {
                    let (left, right) = (faded(ACCENT, 0.44), faded(ACCENT, 0.05));
                    ui.shade(at, [left, right, right, left]);
                }
                let [shirt, trousers] = shirts(p, slot, v.palette);
                let (tall, middle) = (row - 9.0, y + row / 2.0);
                ui.fill([x + 20.0, y + 4.0, 56.0, tall / 2.0], shirt);
                ui.fill([x + 20.0, y + 4.0 + tall / 2.0, 56.0, tall / 2.0], trousers);
                let s = style(Face::Title, 21.0 * part, WHITE);
                let frags = player.frags.to_string();
                ui.text_center(s.color(0x000000d0), [x + 49.5, middle + 1.5], &frags);
                ui.text_center(s, [x + 48.0, middle], &frags);
                let name = name_of(p, slot);
                let face = if Some(slot) == me {
                    Face::Bold
                } else {
                    Face::Text
                };
                let s = style(face, 17.0 * part, TEXT);
                ui.text_fitted(s, [x + 94.0, middle], &name, columns[0].1 - x - 140.0);
                let t = self.tallies.get(&name).copied().unwrap_or_default();
                let minutes = ((v.now - player.entered) / 60.0).max(0.0) as i32;
                let counts = t.map(|n| n.to_string());
                let rest = [minutes, player.ping].map(|n| n.to_string());
                let loss = format!("{}%", player.pl);
                let all = counts.iter().chain(&rest).chain([&loss]);
                for (i, (text, (_, right))) in all.zip(columns).enumerate() {
                    let bad = (i == 5 && player.ping > 150) || (i == 6 && player.pl > 3);
                    let color = if bad { BAD } else { SOFT };
                    ui.text_right(number.color(color), [right, middle], text);
                }
                ui.fill([x, y + row - 1.0, wide, 1.0], LINE);
                y += row;
            }
        }
        let there = |&i: &usize| !p.players[i].userinfo.is_empty() && is_spectator(p, i);
        let watching: Vec<_> = (0..p.players.len()).filter(there).collect();
        if !watching.is_empty() {
            let names: Vec<_> = watching.into_iter().map(|i| name_of(p, i)).collect();
            let label = ui.t("Spectators:");
            let line = format!("{label} {}", names.join(", "));
            let y = top + high;
            ui.round([x, y + 6.0, wide, 34.0], 8.0, 0x14141af0);
            let s = style(Face::Text, 13.0, SOFT);
            ui.text_fitted(s, [x + 20.0, y + 23.0], &line, wide - 40.0);
        }
    }
}

struct Team {
    name: String,
    frags: i32,
    color: u32,
    players: Vec<usize>,
}

pub fn is_team_game(p: &Parser) -> bool {
    let rule = p.serverinfo.get(b"teamplay".as_slice());
    rule.is_some_and(|v| leading(&from_bytes(v)) != 0.0)
}

/// By frags; one without a name when there are no teams.
fn team_table(p: &Parser, v: &View<'_>, players: &[usize]) -> Vec<Team> {
    let mut teams: Vec<Team> = Vec::new();
    let team_game = is_team_game(p);
    for &slot in players {
        let name = if team_game {
            team_of(p, slot)
        } else {
            String::new()
        };
        let at = teams.iter().position(|t| t.name == name);
        let at = at.unwrap_or_else(|| {
            teams.push(Team {
                name,
                frags: 0,
                color: shirts(p, slot, v.palette)[1],
                players: Vec::new(),
            });
            teams.len() - 1
        });
        teams[at].frags += p.players[slot].frags;
        teams[at].players.push(slot);
    }
    for team in &mut teams {
        team.players.sort_by_key(|&i| -p.players[i].frags);
    }
    teams.sort_by_key(|t| -t.frags);
    teams
}

/// Ours first, then the best of the others: teams, or players.
fn sides(p: &Parser, v: &View<'_>) -> Vec<(String, i32, u32)> {
    let players = Hud::players(p);
    let me = v.watched.unwrap_or(p.playernum);
    let mut all: Vec<(bool, String, i32, u32)> = if is_team_game(p) {
        let teams = team_table(p, v, &players).into_iter();
        let side = |t: Team| (t.players.contains(&me), t.name, t.frags, t.color);
        teams.map(side).collect()
    } else {
        let mut all: Vec<_> = players
            .into_iter()
            .map(|i| {
                let color = shirts(p, i, v.palette)[1];
                (i == me, name_of(p, i), p.players[i].frags, color)
            })
            .collect();
        all.sort_by_key(|s| -s.2);
        all
    };
    all.sort_by_key(|s| !s.0);
    all.into_iter().map(|(_, n, f, c)| (n, f, c)).collect()
}

fn kill_color(o: &Obituary, p: &Parser, c: &Config) -> u32 {
    let us = name_of(p, p.playernum);
    let ours = |name: &str| {
        let slot = (0..p.players.len()).find(|&i| name_of(p, i) == name);
        let same = |i| is_team_game(p) && team_of(p, i) == team_of(p, p.playernum);
        !name.is_empty() && (name == us || slot.is_some_and(same))
    };
    let (killer, victim) = (ours(&o.killer), ours(&o.victim));
    let name = if p.spectator {
        return TEXT;
    } else if o.suicide || o.killer.is_empty() && !o.teamkill {
        match victim {
            true if o.victim == us => "suicide",
            true => "bad",
            false => return TEXT,
        }
    } else if o.teamkill {
        if killer || victim { "tkbad" } else { "tkgood" }
    } else if o.killer == us {
        "myfrag"
    } else if o.victim == us {
        "fragonme"
    } else if killer {
        "good"
    } else if victim {
        "bad"
    } else {
        return TEXT;
    };
    tracker_color(c.text(&format!("r_tracker_color_{name}"))).unwrap_or(TEXT)
}

/// `right`, `y`, how high, and how much of it is seen.
fn kill_line(ui: &mut Ui, s: Style, k: &Kill, [right, y, high, share]: [f32; 4]) {
    let o = &k.what;
    let mate = if o.teamkill { "teammate" } else { "" };
    let mate = ui.t(mate).to_owned();
    let killer = if o.killer.is_empty() {
        &mate
    } else {
        &o.killer
    };
    let victim = if o.victim.is_empty() {
        &mate
    } else {
        &o.victim
    };
    let s = s.color(faded(k.color, share));
    let gun = GUNS.contains(&o.weapon);
    let word = match o.weapon {
        "" => "x",
        other => other,
    };
    let [left_wide, right_wide] = [killer, victim].map(|n| ui.width(s, n));
    let middle_wide = if gun { high * 1.7 } else { ui.width(s, word) };
    let wide = left_wide + middle_wide + right_wide + high * 1.4;
    let x = right - wide;
    let at = [x, y, wide, high];
    ui.panel(at, 6.0, faded(0x0c0c10c8, share), faded(LINE, share));
    let middle = y + high / 2.0;
    let mut pen = x + high * 0.35;
    ui.text(s, [pen, middle], killer);
    pen += left_wide + high * 0.35;
    if gun {
        let picture = format!("textures/hud/{}.png", o.weapon);
        let place = [pen, y + high * 0.12, middle_wide, high * 0.76];
        ui.image(&picture, place, faded(WHITE, share));
    } else {
        ui.text(s.color(faded(FAINT, share)), [pen, middle], word);
    }
    ui.text(s, [pen + middle_wide + high * 0.35, middle], victim);
}

/// Names over the players, with what is known of a teammate.
fn names(ui: &mut Ui, p: &Parser, v: &View<'_>) {
    let s = style(Face::Text, 14.0, TEXT);
    for &(slot, [x, y]) in v.names {
        let name = name_of(p, slot);
        let from = x - ui.width(s, &name) / 2.0;
        ui.text_shadow(s, [from, y], &name);
        let t = &p.team_info[slot];
        if p.now - t.when < 5.0 && t.health > 0 {
            let part = (t.health as f32 / 100.0).min(1.0);
            ui.fill([x - 25.0, y + 10.0, 50.0, 4.0], 0x00000090);
            let color = if t.health < 40 { BAD } else { GOOD };
            ui.fill([x - 25.0, y + 10.0, 50.0 * part, 4.0], color);
        }
    }
}

/// The teammates: shirt, name over place, weapon, health and armour.
fn mates(ui: &mut Ui, p: &Parser, v: &View<'_>) {
    let me = v.watched.unwrap_or(p.playernum);
    let known = |i: &usize| *i != me && v.now - p.team_info[*i].when < 5.0;
    let all: Vec<_> = Hud::players(p).into_iter().filter(known).collect();
    let right = v.config.int("hud_team") != 1;
    let x = if right { ui.size[0] - 280.0 } else { 10.0 };
    let top = ui.size[1] * 0.38;
    for (i, slot) in all.into_iter().take(8).enumerate() {
        let t = &p.team_info[slot];
        let y = top + i as f32 * 44.0;
        let share = if t.health > 0 { 1.0 } else { 0.45 };
        let at = [x, y, 270.0, 40.0];
        ui.panel(at, 6.0, faded(0x0c0c10d0, share), faded(LINE, share));
        ui.fill([x, y, 4.0, 40.0], shirts(p, slot, v.palette)[0]);
        let nick = if t.nick.is_empty() {
            name_of(p, slot)
        } else {
            readable(&t.nick)
        };
        let s = style(Face::Label, 17.0, faded(TEXT, share));
        ui.text_fitted(s, [x + 12.0, y + 13.0], &nick, 120.0);
        let place = plain(&(v.place)(t.at));
        let s = style(Face::Text, 11.0, faded(HOT, share)).gap(1.0);
        ui.text_fitted(s, [x + 12.0, y + 29.0], &place, 120.0);
        let gun = [(5, "rl"), (6, "lg"), (4, "gl"), (3, "sng"), (1, "ssg")];
        let gun = gun.iter().find(|(bit, _)| t.items & (1 << bit) != 0);
        if let Some((_, gun)) = gun {
            let at = [x + 140.0, y + 10.0, 42.0, 20.0];
            ui.image(&format!("textures/hud/{gun}.png"), at, faded(WHITE, share));
        }
        let armor = match t.items {
            i if i & (1 << 15) != 0 => 0xc92a14ff,
            i if i & (1 << 14) != 0 => 0xb98a00ff,
            _ => 0x1f9d57ff,
        };
        let health = if t.health < 40 { BAD } else { 0x1f9d57ff };
        let bars = [(t.health, 100.0, health), (t.armor, 200.0, armor)];
        for (k, (value, most, color)) in bars.into_iter().enumerate() {
            let at = [x + 190.0, y + 3.0 + k as f32 * 18.0, 74.0, 16.0];
            ui.fill(at, 0xffffff12);
            let part = (value.max(0) as f32 / most).min(1.0);
            ui.fill([at[0], at[1], 74.0 * part, 16.0], faded(color, share));
            let s = style(Face::MonoBold, 12.0, faded(WHITE, share));
            ui.text_right(s, [x + 260.0, at[1] + 8.0], &value.max(0).to_string());
        }
    }
}

fn plates(ui: &mut Ui, p: &Parser, v: &View<'_>) {
    let [w, h] = ui.size;
    let y = h - 100.0;
    let items = p.stats[15];
    let number = style(Face::Title, 44.0, TEXT);
    let icon = |name: &str| format!("textures/hud/{name}.png");
    let plate = |ui: &mut Ui, at: Rect| ui.panel(at, 12.0, PLATE, LINE);

    plate(ui, [20.0, y, 360.0, 84.0]);
    let health = p.stats[0].max(0);
    let picture = if health > 100 { "mega" } else { "health" };
    ui.image(&icon(picture), [34.0, y + 12.0, 70.0, 60.0], WHITE);
    let color = match health {
        ..=25 => BAD,
        101.. => BLUE,
        _ => TEXT,
    };
    let middle = y + 42.0;
    let long = style(Face::Title, if health > 999 { 34.0 } else { 44.0 }, color);
    ui.text_right(long, [188.0, middle], &health.to_string());
    ui.fill([201.0, y + 18.0, 2.0, 48.0], LINE);
    let (picture, color) = match items {
        i if i & (1 << 15) != 0 => ("armor_red", HOT),
        i if i & (1 << 14) != 0 => ("armor_yellow", WARN),
        _ => ("armor_green", GOOD),
    };
    let armor = p.stats[4].max(0);
    let (seen, color) = if armor > 0 {
        (1.0, color)
    } else {
        (0.25, 0x5c5c66ff)
    };
    ui.image(
        &icon(picture),
        [214.0, y + 12.0, 80.0, 60.0],
        faded(WHITE, seen),
    );
    ui.text_right(number.color(color), [363.0, middle], &armor.to_string());

    let from = (w / 2.0 - 320.0).round();
    plate(ui, [from, y, 640.0, 84.0]);
    let ammo = [p.stats[6], p.stats[7], p.stats[8], p.stats[9]];
    for (i, gun) in GUNS.iter().enumerate() {
        let bit = if i == 0 { 1 << 12 } else { 1 << (i - 1) };
        let owned = items & bit != 0;
        let active = p.stats[10] == bit;
        let at = [from + 14.0 + i as f32 * 77.0, y + 10.0, 73.0, 64.0];
        let (color, edge) = match (active, owned) {
            (true, _) => (0x4a1812ff, ACCENT),
            (_, true) => (RAISED, EDGE),
            _ => (PANEL, LINE),
        };
        ui.panel(at, 8.0, color, edge);
        let [x, y, _, _] = at;
        let share = if owned || active { 1.0 } else { 0.22 };
        ui.image(
            &icon(gun),
            [x + 7.0, y + 16.0, 59.0, 28.0],
            faded(WHITE, share),
        );
        let key = if active { HOT } else { FAINT };
        let s = style(Face::Mono, 10.0, faded(key, share.max(0.7)));
        ui.text(s, [x + 8.0, y + 11.0], &(i + 1).to_string());
        if let Some(count) = ammo.get(TAKES[i]) {
            let s = style(Face::MonoBold, 12.0, if owned { TEXT } else { 0x5c5c66ff });
            ui.text_right(s, [x + 65.0, y + 53.0], &count.max(&0).to_string());
        }
    }

    let kind = (0..4).find(|k| items & (1 << (8 + k)) != 0);
    if let Some(kind) = kind {
        plate(ui, [w - 200.0, y, 180.0, 84.0]);
        ui.image(&icon(AMMO[kind]), [w - 190.0, y + 12.0, 70.0, 60.0], WHITE);
        let count = p.stats[3].max(0);
        let color = if count < 6 { BAD } else { TEXT };
        ui.text_right(number.color(color), [w - 38.0, middle], &count.to_string());
    }

    let mut x = 20.0;
    for (bit, picture, name) in POWERS {
        if items & (1 << bit) == 0 {
            continue;
        }
        let s = style(Face::Label, 19.0, TEXT).gap(1.5);
        let name = ui.t(name).to_uppercase();
        let wide = ui.width(s, &name) + 76.0;
        let at = [x, y - 70.0, wide, 60.0];
        ui.panel(at, 8.0, PLATE, LINE);
        ui.fill([x, at[1] + 6.0, 3.0, 48.0], ACCENT);
        ui.image(&icon(picture), [x + 8.0, at[1] + 7.0, 46.0, 46.0], WHITE);
        ui.text(s, [x + 62.0, at[1] + 30.0], &name);
        x += wide + 8.0;
    }
    if v.watched.is_none() && p.stats[0] <= 0 {
        let s = style(Face::Label, 20.0, SOFT);
        let text = ui.t("Attack to respawn").to_uppercase();
        ui.text_center(s, [w / 2.0, h * 0.7], &text);
    }
}

pub fn cross_color(c: &Config) -> u32 {
    const USUAL: [u32; 6] = [
        0xffffffd0, 0xff3b3bff, 0x3bff6aff, 0xffe23bff, 0x3bd8ffff, 0xff3bd8ff,
    ];
    let color = match c.rgb("crosshaircolor") {
        Some(rgb) => opaque(rgb),
        None => {
            let which = c.int("crosshaircolor").clamp(0, 5) as usize;
            USUAL[which]
        }
    };
    faded(color, c.number("crosshairalpha"))
}

fn crosshair(ui: &mut Ui, c: &Config) {
    if !c.is_on("crosshair") {
        return;
    }
    let [w, h] = ui.size;
    let at = [
        w / 2.0 + c.number("cl_crossx"),
        h / 2.0 + c.number("cl_crossy"),
    ];
    draw_cross(ui, c, at, 1.0);
}

/// Also in the settings, larger.
pub fn draw_cross(ui: &mut Ui, c: &Config, [x, y]: [f32; 2], larger: f32) {
    let size = c.number("crosshairsize").clamp(0.2, 5.0) * larger;
    let color = cross_color(c);
    if c.is_on("crosshairvec") {
        return vector_cross(ui, c, [x, y], 12.0 * size, color);
    }
    let image = c.text("crosshairimage");
    if !image.is_empty() {
        let half = 11.0 * size;
        let at = [x - half, y - half, 2.0 * half, 2.0 * half];
        for ending in ["png", "tga"] {
            if ui.image(&format!("crosshairs/{image}.{ending}"), at, color) {
                return;
            }
        }
    }
    // an odd number of pixels, so that there is one in the middle
    let line = ((size * ui.scale).round().max(1.0) as i32 | 1) as f32 / ui.scale;
    let half = 6.0 * size;
    match c.int("crosshair") {
        2 => ui.round(
            [x - 2.0 * size, y - 2.0 * size, 4.0 * size, 4.0 * size],
            9.0,
            color,
        ),
        3 => {
            ui.frame([x - half, y - half, 2.0 * half, 2.0 * half], half, color);
        }
        _ => {
            ui.fill([x - half, y - line / 2.0, 2.0 * half, line], color);
            let rest = half - line / 2.0;
            ui.fill([x - line / 2.0, y - half, line, rest], color);
            ui.fill([x - line / 2.0, y + line / 2.0, line, rest], color);
        }
    }
}

/// `crosshairvec_*`: lines, a dot and a ring, in shares of the half size. The turned and cut ones come out whole.
fn vector_cross(ui: &mut Ui, c: &Config, [x, y]: [f32; 2], half: f32, color: u32) {
    let part = |name: &str| c.number(&format!("crosshairvec_{name}")).clamp(0.0, 1.0) * half;
    let line = part("thickness").max(1.0 / ui.scale);
    let (gap, mid) = (part("gap"), line / 2.0);
    let edge = part("outline");
    let dark = 0x000000ff;
    let mut bars = vec![
        [x - mid, y - gap - part("up"), line, part("up")],
        [x - mid, y + gap, line, part("down")],
        [x - gap - part("left"), y - mid, part("left"), line],
        [x + gap, y - mid, part("right"), line],
    ];
    bars.retain(|b| b[2] > 0.0 && b[3] > 0.0);
    for grow in [edge, 0.0] {
        for [bx, by, w, h] in &bars {
            let at = [bx - grow, by - grow, w + 2.0 * grow, h + 2.0 * grow];
            ui.fill(at, if grow > 0.0 { dark } else { color });
        }
        if grow == 0.0 {
            break;
        }
    }
    let dot = part("dot") / 2.0;
    if dot > 0.0 {
        ui.round([x - dot, y - dot, 2.0 * dot, 2.0 * dot], dot, color);
    }
    for ring in [part("ring"), part("innerring")] {
        if ring > 0.0 {
            ui.frame([x - ring, y - ring, 2.0 * ring, 2.0 * ring], ring, color);
        }
    }
}
