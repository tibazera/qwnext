//! What one who watches sees over the game: every player at a glance, when the items come back, and the bar of the recording
//! or of the QTV.

use qwcore::client::config::Config;
use qwcore::client::director::{Watched, watched};
use qwcore::client::script::{fun_chars, plain, to_bytes};
use qwcore::demo::DemoPlayer;
use qwcore::demo::items::{Entry, ITEM_KINDS, ItemClock};
use qwcore::demo::moments::{Moment, Moments, What};
use qwcore::proto::svc::Parser;
use qwcore::proto::text::readable;

use crate::demos;
use crate::hud::{BLUE, PLATE, View, name_of, shirts};
use crate::ui::{
    ACCENT, BAD, FAINT, Face, GOOD, HOT, LINE, Rect, SOFT, TEXT, Ui, WARN, WHITE, faded, style,
};

const ROW: f32 = 44.0;
const WIDE: f32 = 310.0;
/// More do not fit over the game.
const MOST_PLAYERS: usize = 12;
const MOST_ITEMS: usize = 8;

/// The health of everybody is known, so that there is something to show.
pub fn shows_all(p: &Parser, v: &View<'_>) -> bool {
    let told = |t: &qwcore::proto::svc::TeamInfo| t.when > 0.0 && p.now - t.when < 5.0;
    (p.mvd || p.spectator && p.team_info.iter().any(told)) && v.config.is_on("hud_broadcast")
}

pub fn draw(ui: &mut Ui, p: &Parser, v: &View<'_>, items: Option<&ItemClock>) {
    if v.scores || p.intermission || !v.config.is_on("hud") {
        return;
    }
    if shows_all(p, v) {
        overview(ui, p, v);
    }
    if let Some(items) = items.filter(|_| v.config.is_on("hud_itemsclock_show")) {
        clocks(ui, p, v, &wanted(items, v.config, v.now));
    }
}

/// The name of a place in plain letters: the files of the maps write their separators as `$.`.
fn place(v: &View<'_>, at: [f32; 3]) -> String {
    readable(&to_bytes(&fun_chars(&plain(&(v.place)(at)), false)))
}

/// The players by team, each with the number of its key (`viewer_cam`).
fn overview(ui: &mut Ui, p: &Parser, v: &View<'_>) {
    let all = watched(p, v.watched);
    let x = ui.size[0] - WIDE - 10.0;
    let mut y = ui.size[1] * 0.3;
    let mut team = String::new();
    for (i, w) in all.iter().take(MOST_PLAYERS).enumerate() {
        if w.team != team {
            team.clone_from(&w.team);
            let frags: i32 = all
                .iter()
                .filter(|o| o.team == team)
                .fold(0, |sum, o| sum.saturating_add(o.frags));
            let color = shirts(p, w.slot, v.palette)[1];
            y += if i == 0 { 0.0 } else { 6.0 };
            ui.panel([x, y, WIDE, 26.0], 6.0, PLATE, LINE);
            ui.fill([x, y, 4.0, 26.0], color);
            let s = style(Face::Title, 18.0, WHITE);
            ui.text_fitted(s, [x + 12.0, y + 13.0], &team.to_uppercase(), 200.0);
            ui.text_right(s, [x + WIDE - 10.0, y + 13.0], &frags.to_string());
            y += 30.0;
        }
        player(ui, p, v, w, i + 1, [x, y]);
        y += ROW;
    }
}

fn player(ui: &mut Ui, p: &Parser, v: &View<'_>, w: &Watched, number: usize, [x, y]: [f32; 2]) {
    let dead = w.health.is_some_and(|h| h <= 0);
    let share = if dead { 0.45 } else { 1.0 };
    let on = v.watched == Some(w.slot);
    let edge = if on { ACCENT } else { faded(LINE, share) };
    ui.panel([x, y, WIDE, 40.0], 6.0, faded(0x0c0c10d8, share), edge);
    ui.fill([x, y, 4.0, 40.0], shirts(p, w.slot, v.palette)[0]);
    if number < 10 {
        let s = style(Face::Mono, 11.0, if on { HOT } else { FAINT });
        ui.text(s, [x + 11.0, y + 20.0], &number.to_string());
    }
    let s = style(Face::Label, 17.0, faded(TEXT, share));
    ui.text_fitted(s, [x + 28.0, y + 13.0], &name_of(p, w.slot), 108.0);
    let at = if p.mvd {
        p.player_states[w.slot].origin
    } else {
        p.team_info[w.slot].at
    };
    if w.health.is_some() && !dead {
        let s = style(Face::Text, 11.0, HOT).gap(1.0);
        let place = place(v, at);
        ui.text_fitted(s, [x + 28.0, y + 29.0], &place, 108.0);
    }
    let s = style(Face::Title, 21.0, faded(WHITE, share));
    ui.text_right(s, [x + 174.0, y + 20.0], &w.frags.to_string());
    let gun = [(6, "lg"), (5, "rl"), (4, "gl"), (3, "sng"), (1, "ssg")];
    let gun = gun.iter().find(|(bit, _)| w.items & (1 << bit) != 0);
    if let Some((_, gun)) = gun.filter(|_| !dead) {
        let at = [x + 180.0, y + 10.0, 42.0, 20.0];
        ui.image(&format!("textures/hud/{gun}.png"), at, WHITE);
    }
    let mut left = x - 28.0;
    for (bit, picture) in [(22, "quad"), (20, "pent"), (19, "ring")] {
        if w.items & (1 << bit) != 0 && !dead {
            let at = [left, y + 8.0, 24.0, 24.0];
            ui.image(&format!("textures/hud/{picture}.png"), at, WHITE);
            left -= 28.0;
        }
    }
    let Some(health) = w.health else {
        return;
    };
    let armor = match w.items {
        i if i & (1 << 15) != 0 => 0xc92a14ff,
        i if i & (1 << 14) != 0 => 0xb98a00ff,
        _ => 0x1f9d57ff,
    };
    let red = if health < 40 { BAD } else { 0x1f9d57ff };
    let bars = [(health, 100.0, red), (w.armor, 200.0, armor)];
    for (k, (value, most, color)) in bars.into_iter().enumerate() {
        let at = [x + 230.0, y + 3.0 + k as f32 * 18.0, 74.0, 16.0];
        ui.fill(at, 0xffffff12);
        let part = (value.max(0) as f32 / most).min(1.0);
        ui.fill([at[0], at[1], 74.0 * part, 16.0], faded(color, share));
        let s = style(Face::MonoBold, 12.0, faded(WHITE, share));
        let text = value.max(0).to_string();
        ui.text_right(s, [x + 300.0, at[1] + 8.0], &text);
    }
}

/// Those that the settings ask for: `hud_itemsclock_filter` has the ones left out.
fn wanted(items: &ItemClock, c: &Config, now: f64) -> Vec<Entry> {
    let within = f64::from(c.number("hud_itemsclock_timelimit"));
    let packs = c.is_on("hud_itemsclock_backpacks");
    let filter = c.text("hud_itemsclock_filter").to_ascii_lowercase();
    let out = |e: &Entry| {
        let key = ITEM_KINDS.get(e.kind).map_or("", |k| k.key);
        e.from.is_some() && !packs || filter.split_whitespace().any(|w| w == key)
    };
    let mut all = items.due(now, within);
    all.retain(|e| !out(e));
    all
}

fn picture_of(key: &str) -> &str {
    match key {
        "ga" => "armor_green",
        "ya" => "armor_yellow",
        "ra" => "armor_red",
        "mh" => "mega",
        key => key,
    }
}

fn clocks(ui: &mut Ui, p: &Parser, v: &View<'_>, all: &[Entry]) {
    let within = f64::from(v.config.number("hud_itemsclock_timelimit")).max(1.0);
    let top = ui.size[1] * 0.3;
    for (i, e) in all.iter().take(MOST_ITEMS).enumerate() {
        let Some(kind) = ITEM_KINDS.get(e.kind) else {
            continue;
        };
        let left = e.due - v.now;
        let at = [10.0, top + i as f32 * 40.0, 210.0, 36.0];
        let [x, y, w, h] = at;
        let here = left <= 0.0;
        ui.panel(at, 6.0, PLATE, if here { GOOD } else { LINE });
        let picture = format!("textures/hud/{}.png", picture_of(kind.key));
        ui.image(&picture, [x + 6.0, y + 4.0, 42.0, 26.0], WHITE);
        let name = match e.from {
            Some(slot) => name_of(p, slot),
            None => place(v, e.at),
        };
        let s = style(Face::Text, 13.0, SOFT);
        ui.text_fitted(s, [x + 56.0, y + 17.0], &name, 84.0);
        let (color, text) = match left {
            ..=0.0 => (GOOD, ui.t("Now").to_uppercase()),
            ..=5.0 => (WARN, format!("{:.0}", left.ceil())),
            _ => (TEXT, format!("{:.0}", left.ceil())),
        };
        let s = style(Face::Title, 22.0, color);
        ui.text_right(s, [x + w - 10.0, y + 17.0], &text);
        let part = (left / within).clamp(0.0, 1.0) as f32;
        ui.fill([x + 6.0, y + h - 4.0, (w - 12.0) * part, 2.0], color);
    }
}

/// What the program knows of the one who watches.
pub struct Told<'a> {
    pub auto: bool,
    pub moments: Option<&'a Moments>,
}

/// Where the bars take the mouse.
pub fn bars(ui: &Ui, demo: &DemoPlayer) -> Rect {
    let high = if demo.is_live() { 52.0 } else { 92.0 };
    [ui.size[0] / 2.0 - 460.0, 54.0, 920.0, high]
}

/// The bar of the recording, or of the game that a QTV sends. Gives the command that was pressed.
pub fn bar(ui: &mut Ui, demo: &mut DemoPlayer, told: &Told<'_>) -> Option<String> {
    if demo.is_live() {
        return live(ui, demo, told);
    }
    let to = demos::bar(ui, demo).map(|to| format!("demo_jump {to:.2}"));
    let [x, _, w, _] = bars(ui, demo);
    let mut chips = CAMERAS.to_vec();
    if told.moments.is_some_and(|m| !m.moments.is_empty()) {
        chips.push(("Moment before", "demo_jump_moment back"));
        chips.push(("Next moment", "demo_jump_moment"));
    }
    if told.moments.is_some_and(|m| !m.deaths.is_empty()) {
        chips.push(("Next frag", "demo_jump_kill"));
    }
    let of_mvd = demo.parser().mvd;
    let from = if of_mvd { 0 } else { CAMERAS.len() };
    let s = style(Face::Label, 15.0, TEXT);
    let words = chips[from..].iter().map(|(l, _)| ui.t(l).to_uppercase());
    let words: Vec<String> = words.collect();
    let wide: f32 = words.iter().map(|l| ui.width(s, l) + 30.0).sum();
    let pressed = row(ui, &chips[from..], told, [x + (w - wide) / 2.0, 112.0]);
    if let Some(moments) = told.moments {
        ticks(ui, demo, &moments.moments);
    }
    to.or(pressed)
}

const CAMERAS: [(&str, &str); 4] = [
    ("Automatic", "autotrack"),
    ("Free camera", "track off"),
    ("Previous", "track prev"),
    ("Next", "track next"),
];

fn row(
    ui: &mut Ui,
    chips: &[(&str, &str)],
    told: &Told<'_>,
    [mut x, y]: [f32; 2],
) -> Option<String> {
    let mut line = None;
    for &(label, command) in chips {
        let on = command == "autotrack" && told.auto;
        let (next, pressed) = ui.chip([x, y], label, on);
        x = next;
        if pressed {
            line = Some(command.to_owned());
        }
    }
    line
}

fn live(ui: &mut Ui, demo: &mut DemoPlayer, told: &Told<'_>) -> Option<String> {
    let at = bars(ui, demo);
    ui.panel(at, 10.0, 0x0c0c10f0, LINE);
    let [x, y, w, h] = at;
    let middle = y + h / 2.0;
    let label = if demo.is_paused() { "Play" } else { "Pause" };
    let pause = ui.button([x + 10.0, y + 9.0, 100.0, 34.0], label, true);
    let tag = style(Face::Label, 14.0, WHITE).gap(1.5);
    let label = ui.t("Live").to_uppercase();
    let wide = ui.width(tag, &label) + 18.0;
    ui.round([x + 122.0, middle - 12.0, wide, 24.0], 5.0, ACCENT);
    ui.text(tag, [x + 131.0, middle], &label);
    let pen = x + 134.0 + wide;
    let from = demo.address().map(ToString::to_string).unwrap_or_default();
    let s = style(Face::Mono, 12.0, SOFT);
    ui.text_fitted(s, [pen, middle - 8.0], &from, 250.0);
    let (color, text) = if demo.is_filling() {
        (WARN, ui.t("Waiting for the network").to_owned())
    } else {
        let behind = ui.t("in hand").to_owned();
        (FAINT, format!("{:.1} s {behind}", demo.ahead().max(0.0)))
    };
    let s = style(Face::Text, 12.0, color);
    ui.text_fitted(s, [pen, middle + 10.0], &text, 250.0);
    let s = style(Face::Label, 15.0, TEXT);
    let words = CAMERAS.map(|(l, _)| ui.t(l).to_uppercase());
    let wide: f32 = words.iter().map(|l| ui.width(s, l) + 30.0).sum();
    let line = row(ui, &CAMERAS, told, [x + w - wide - 6.0, middle - 16.0]);
    line.or(pause.then(|| "pause".to_owned()))
}

fn color_of(what: What) -> u32 {
    match what {
        What::Quad => BLUE,
        What::Pent => BAD,
        What::Ring => WARN,
        What::Run => WHITE,
        What::Mark => GOOD,
    }
}

/// The moments on the line of the recording; the one under the mouse is told.
fn ticks(ui: &mut Ui, demo: &DemoPlayer, all: &[Moment]) {
    let [x, y, w, _] = demos::track(ui);
    let whole = demo.duration().max(0.1);
    let mut near: Option<(f32, &Moment)> = None;
    let over = ui.hovers([x - 6.0, y - 20.0, w + 12.0, 46.0]);
    for m in all.iter().take(500) {
        let at = x + w * (m.time / whole).clamp(0.0, 1.0) as f32;
        ui.fill([at - 1.0, y - 8.0, 2.0, 6.0], color_of(m.what));
        let far = (ui.mouse.at[0] - at).abs();
        if over && far < 8.0 && near.is_none_or(|(best, _)| far < best) {
            near = Some((far, m));
        }
    }
    let Some((_, m)) = near else {
        return;
    };
    let what = match m.what {
        What::Quad => "Quad",
        What::Pent => "Pentagram",
        What::Ring => "Ring",
        What::Run => "Frags in a row",
        What::Mark => "Marked",
    };
    let mut text = format!("{}  {}", demos::clock(m.time), ui.t(what));
    if !m.who.is_empty() {
        text += &format!("  ·  {}", m.who);
    }
    if m.frags > 0 {
        text += &format!("  ·  {} frags", m.frags);
    }
    let s = style(Face::Text, 14.0, TEXT);
    let wide = ui.width(s, &text) + 24.0;
    let at = [ui.mouse.at[0] - wide / 2.0, 150.0, wide, 30.0];
    ui.panel(at, 6.0, 0x0c0c10f8, color_of(m.what));
    ui.text(s, [at[0] + 12.0, 165.0], &text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_items_that_are_asked_for() {
        let mut p = Parser::new();
        p.models = vec![Vec::new(), b"progs/armor.mdl".to_vec()];
        for (entity, skin) in [(5, 1), (6, 2)] {
            (p.baselines[entity].modelindex, p.baselines[entity].skinnum) = (1, skin);
        }
        let mut items = ItemClock::default();
        for line in ["took 5 20 1", "took 6 20 1", "drop 9 32 1"] {
            items.read(format!("//ktx {line}").as_bytes(), &p, 0.0);
        }
        let seen = |c: &Config| -> Vec<&str> {
            let all = wanted(&items, c, 0.0);
            all.iter().map(|e| ITEM_KINDS[e.kind].key).collect()
        };
        let mut c = Config::default();
        assert_eq!(seen(&c), [""; 0], "five seconds are too few");
        c.set("hud_itemsclock_timelimit", "30");
        assert_eq!(seen(&c), ["ya", "ra"]);
        c.set("hud_itemsclock_filter", "RA mh");
        c.set("hud_itemsclock_backpacks", "1");
        assert_eq!(seen(&c), ["ya", "rl"]);
    }
}
