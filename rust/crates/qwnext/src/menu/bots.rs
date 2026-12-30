//! The page of the games on this computer: the map, the mode, and how many bots play and how well.

use std::thread::JoinHandle;

use qwcore::client::shell::Shell;

use super::{Focus, Menu, matches};
use crate::local::{BEST, MODES, bots_of, maps, mode_of, skill_of};
use crate::ui::{
    ACCENT, EDGE, FAINT, Face, GOOD, LINE, PANEL, RAISED, Rect, SOFT, TEXT, Ui, WARN, WHITE, style,
};

/// The map that comes chosen, when it is here.
const FIRST: &str = "dm4";
const SKILLS: [(&str, i32); 5] = [
    ("Very easy", 0),
    ("Easy", 5),
    ("Medium", 10),
    ("Hard", 15),
    ("Hardest", BEST),
];

/// The maps of the page.
#[derive(Default)]
pub struct Maps {
    /// The name, and whether bots know the way in it.
    all: Vec<(String, bool)>,
    /// The search for them, in a thread of its own.
    finds: Option<JoinHandle<Vec<(String, bool)>>>,
    chosen: String,
}

impl Menu {
    /// Looks again at each visit: a map may have come meanwhile.
    pub(super) fn find_maps(&mut self) {
        if self.maps.finds.is_none() {
            let base = self.base.clone();
            self.maps.finds = Some(std::thread::spawn(move || maps(&base)));
        }
    }

    /// Enter, or the button.
    pub(super) fn play_bots(&mut self, shell: &mut Shell) {
        if !self.maps.chosen.is_empty() {
            shell.add(&format!("map \"{}\"", self.maps.chosen));
        }
    }

    pub(super) fn bots(&mut self, ui: &mut Ui, shell: &mut Shell, area: Rect) {
        if let Some(finds) = self.maps.finds.take_if(|f| f.is_finished()) {
            self.maps.all = finds.join().unwrap_or_default();
            let all = &self.maps.all;
            let is_there = |name: &str| all.iter().any(|(n, _)| n == name);
            if !is_there(&self.maps.chosen) {
                let first = all.iter().find(|(n, _)| n == FIRST).or(all.first());
                self.maps.chosen = first.map(|(n, _)| n.clone()).unwrap_or_default();
            }
        }
        let [x, y, w, h] = area;
        let side = 440.0;
        let wide = w - side - 24.0;
        let written = self.written().clone();
        ui.field([x, y, wide, 46.0], "Search", &written, "Name of the map");
        let found = self.maps.all.iter();
        let found: Vec<_> = found.filter(|(name, _)| matches(name, &written)).collect();
        let at = [x, y + 62.0, wide, h - 62.0];
        let columns = ((wide / 230.0) as usize).max(1);
        let step = (wide - 4.0) / columns as f32;
        let rows = found.len().div_ceil(columns);
        let top = ui.list("maps", at, rows as f32 * 146.0);
        let mut pressed = None;
        for (i, (name, bots)) in found.iter().enumerate() {
            let left = x + (i % columns) as f32 * step;
            let card = [left, top + (i / columns) as f32 * 146.0, step - 14.0, 132.0];
            if ui.is_seen(card) && map_card(ui, name, *bots, card, *name == self.maps.chosen) {
                pressed = Some(name.clone());
            }
        }
        ui.unclip();
        if found.is_empty() {
            let text = if self.maps.finds.is_some() {
                "Looking for maps..."
            } else {
                "No map like that"
            };
            let text = ui.t(text).to_owned();
            let s = style(Face::Text, 17.0, FAINT);
            ui.text_center(s, [x + wide / 2.0, y + 200.0], &text);
        }
        if let Some(map) = pressed {
            // pressed again: go in
            let again = self.maps.chosen == map;
            (self.maps.chosen, self.focus) = (map, Focus::Search);
            if again {
                self.play_bots(shell);
            }
        }
        self.bots_panel(ui, shell, [x + wide + 24.0, y, side, h.min(640.0)]);
    }

    fn bots_panel(&mut self, ui: &mut Ui, shell: &mut Shell, area: Rect) {
        let [x, y, w, _] = area;
        ui.panel(area, 12.0, PANEL, LINE);
        let map = self.maps.chosen.clone();
        let routes = self.maps.all.iter().any(|(n, bots)| *bots && *n == map);
        let shot = [x + 1.0, y + 1.0, w - 2.0, 190.0];
        ui.fill(shot, RAISED);
        ui.cover(&format!("textures/levelshots/{map}.jpg"), shot, WHITE);
        ui.shade(
            [x + 1.0, y + 91.0, w - 2.0, 100.0],
            [0x14141a00, 0x14141a00, PANEL, PANEL],
        );
        let left = x + 20.0;
        let title = style(Face::Title, 34.0, WHITE);
        ui.text_fitted(title, [left, y + 170.0], &map.to_uppercase(), w - 40.0);
        let (color, text) = if routes || map.is_empty() {
            (FAINT, "A game on this computer. Nobody else can join it.")
        } else {
            (
                WARN,
                "This map has no routes for bots: they cannot play there",
            )
        };
        let text = ui.t(text).to_owned();
        ui.text_fitted(
            style(Face::Text, 14.0, color),
            [left, y + 206.0],
            &text,
            w - 40.0,
        );

        let mode = mode_of(&shell.config);
        ui.section([left, y + 244.0], "Mode");
        let mut pen = left;
        for m in &MODES {
            let (next, pressed) = ui.chip([pen, y + 262.0], m.label, m == mode);
            pen = next;
            if pressed {
                shell.add(&format!("bot_mode {}", m.name));
                if m.most < 15 {
                    // both teams full
                    shell.add(&format!("bot_count {}", m.most));
                }
            }
        }

        let (bots, skill) = (bots_of(&shell.config), skill_of(&shell.config));
        ui.section([left, y + 326.0], "Bots");
        if let Some(n) = steps(ui, [left, y + 344.0], bots as i32, mode.most as i32) {
            shell.add(&format!("bot_count {n}"));
        }
        ui.section([left + 210.0, y + 326.0], "Skill");
        if let Some(n) = steps(ui, [left + 210.0, y + 344.0], skill, BEST) {
            shell.add(&format!("bot_skill {n}"));
        }
        let mut pen = left;
        for (label, value) in SKILLS {
            let (next, pressed) = ui.chip([pen, y + 396.0], label, value == skill);
            pen = next;
            if pressed {
                shell.add(&format!("bot_skill {value}"));
            }
        }

        ui.section([left, y + 460.0], "Start the match");
        let alone = shell.config.is_on("bot_ready");
        let mut pen = left;
        for (label, on) in [("When the bots are in", true), ("When I say ready", false)] {
            let (next, pressed) = ui.chip([pen, y + 478.0], label, on == alone);
            pen = next;
            if pressed {
                shell.add(&format!("bot_ready {}", i32::from(on)));
            }
        }
        let label = if routes && bots > 0 {
            "Play against bots"
        } else {
            "Play without bots"
        };
        let play = [left, y + 540.0, w - 40.0, 52.0];
        if ui.button(play, label, true) {
            self.play_bots(shell);
        }
    }
}

/// A number with a button at each side of it. The new one, when it was changed.
fn steps(ui: &mut Ui, [x, y]: [f32; 2], now: i32, most: i32) -> Option<i32> {
    let less = ui.button([x, y, 38.0, 38.0], "-", false);
    let s = style(Face::MonoBold, 20.0, TEXT);
    ui.text_center(s, [x + 68.0, y + 19.0], &now.to_string());
    let more = ui.button([x + 98.0, y, 38.0, 38.0], "+", false);
    let new = (now + i32::from(more) - i32::from(less)).clamp(0, most);
    (new != now).then_some(new)
}

/// True: pressed.
fn map_card(ui: &mut Ui, name: &str, bots: bool, at: Rect, on: bool) -> bool {
    let [x, y, w, h] = at;
    let hot = ui.hovers(at);
    let edge = match (on, hot) {
        (true, _) => ACCENT,
        (_, true) => EDGE,
        _ => LINE,
    };
    ui.panel(at, 8.0, if hot { RAISED } else { PANEL }, edge);
    let shot = [x + 1.0, y + 1.0, w - 2.0, h - 42.0];
    ui.fill(shot, RAISED);
    let light = if hot || on { WHITE } else { 0xc0c0c0ff };
    ui.cover(&format!("textures/levelshots/{name}.jpg"), shot, light);
    let s = style(Face::Title, 18.0, WHITE);
    let middle = y + h - 20.0;
    ui.text_fitted(s, [x + 12.0, middle], &name.to_uppercase(), w - 90.0);
    let (label, color) = if bots {
        ("Bots", GOOD)
    } else {
        ("No bots", SOFT)
    };
    let label = ui.t(label).to_uppercase();
    let s = style(Face::Label, 12.0, color).gap(1.0);
    ui.text_right(s, [x + w - 12.0, middle], &label);
    ui.pressed(at)
}
