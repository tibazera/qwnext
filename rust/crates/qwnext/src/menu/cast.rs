//! The Broadcast page: the games that are being played now, and the QTVs that show them.

use qwcore::client::shell::Shell;
use qwcore::net::browser::{Browser, Server};
use qwcore::net::qtv;

use super::{Menu, address, matches, ping, server_row};
use crate::ui::{
    ACCENT, FAINT, Face, HOT, LINE, PANEL, RAISED, Rect, SOFT, TEXT, Ui, WHITE, style,
};

const LINE_HIGH: f32 = 84.0;

/// Somebody plays, and it can be watched.
fn is_on(s: &Server) -> bool {
    s.ping.is_some() && s.status.players > 0 && !s.status.map.is_empty()
}

/// More players first, and those with a QTV before the others.
fn games(all: &[Server], search: &str) -> Vec<Server> {
    let mut all: Vec<Server> = all
        .iter()
        .filter(|s| is_on(s))
        .filter(|s| {
            let people = s.status.people.iter().map(|p| p.name.as_str());
            let people: Vec<_> = people.collect();
            let status = &s.status;
            let text = [&status.name, &status.map, &status.mode, &people.join(" ")];
            matches(&text.map(String::as_str).join(" "), search)
        })
        .cloned()
        .collect();
    all.sort_by_key(|s| {
        let status = &s.status;
        (status.qtv.is_none(), usize::MAX - status.players, ping(s))
    });
    all
}

/// Where it is watched: over QTV when there is one.
fn place_of(s: &Server) -> String {
    let qtv = s.status.qtv.as_ref();
    qtv.map_or_else(|| address(s), ToString::to_string)
}

impl Menu {
    /// `Enter` in the field of the page: an address is watched.
    pub(super) fn watch_written(&mut self, shell: &mut Shell, written: &str) {
        if written.contains(['@', ':']) && qtv::Address::parse(written).is_some() {
            shell.add(&format!("qtvplay \"{written}\""));
        }
    }

    pub(super) fn cast(&mut self, ui: &mut Ui, shell: &mut Shell, area: Rect) {
        let [x, y, w, h] = area;
        let side = 400.0;
        let wide = w - side - 24.0;
        let written = self.written().clone();
        let hint = "Name, map or player; or the address of a QTV, as 1@HOST:28000";
        ui.field([x, y, wide - 280.0, 46.0], "Search", &written, hint);
        if ui.button([x + wide - 270.0, y, 130.0, 46.0], "Open", true) {
            self.watch_written(shell, &written);
        }
        if ui.button([x + wide - 130.0, y, 130.0, 46.0], "Refresh", false) {
            self.browser = None;
            self.asked = 0.0;
        }
        let s = style(Face::Text, 14.0, FAINT);
        let hint =
            "Click a game to watch it: over QTV where the server has one, or else as a spectator";
        let hint = ui.t(hint).to_owned();
        ui.text_fitted(s, [x + 4.0, y + 68.0], &hint, wide - 150.0);

        let search = if written.contains('@') { "" } else { &written };
        let all = self.browser.as_ref().map_or(&[][..], Browser::servers);
        let games = games(all, search);
        let count = format!("{} {}", games.len(), ui.t("games"));
        ui.text_right(s, [x + wide, y + 68.0], &count);
        let at = [x, y + 90.0, wide, h - 90.0];
        let mut pen = ui.list("cast", at, games.len() as f32 * LINE_HIGH);
        let mut pressed = None;
        for s in &games {
            let row = [x, pen, wide - 12.0, LINE_HIGH - 8.0];
            pen += LINE_HIGH;
            if !ui.is_seen(row) {
                continue;
            }
            if server_row(ui, s, row) {
                pressed = Some(s.clone());
            }
            if s.status.qtv.is_some() {
                let tag = style(Face::Label, 12.0, WHITE).gap(1.0);
                ui.round([x + 8.0, row[1] + 8.0, 42.0, 20.0], 5.0, ACCENT);
                ui.text_center(tag, [x + 29.0, row[1] + 18.0], "QTV");
            }
        }
        ui.unclip();
        if games.is_empty() {
            let busy = self.browser.as_ref().is_some_and(Browser::is_busy);
            let text = if busy {
                "Looking for servers..."
            } else {
                "Nobody is playing now"
            };
            let text = ui.t(text).to_owned();
            let s = style(Face::Text, 17.0, FAINT);
            ui.text_center(s, [x + wide / 2.0, y + 200.0], &text);
        }
        if let Some(s) = pressed {
            let name = address(&s);
            // pressed again: watch it
            if self.chosen.as_deref() == Some(&name) {
                shell.add(&format!("broadcast \"{}\"", place_of(&s)));
            }
            self.chosen = Some(name);
        }
        let chosen = games
            .iter()
            .find(|s| Some(address(s).as_str()) == self.chosen.as_deref());
        if let Some(s) = chosen.or(games.first()) {
            game(ui, shell, s, [x + wide + 24.0, y, side, h]);
        }
    }
}

/// The game that would be watched, and how.
fn game(ui: &mut Ui, shell: &mut Shell, s: &Server, area: Rect) {
    let [x, y, w, h] = area;
    ui.panel(area, 12.0, PANEL, LINE);
    let status = &s.status;
    let shot = [x + 1.0, y + 1.0, w - 2.0, 200.0];
    ui.fill(shot, RAISED);
    let picture = format!("textures/levelshots/{}.jpg", status.map);
    ui.cover(&picture, shot, WHITE);
    let clear = PANEL & !0xff;
    let shade = [x + 1.0, y + 101.0, w - 2.0, 100.0];
    ui.shade(shade, [clear, clear, PANEL, PANEL]);
    let title = style(Face::Title, 34.0, WHITE);
    let map = status.map.to_uppercase();
    ui.text_fitted(title, [x + 20.0, y + 178.0], &map, w - 40.0);
    let bold = style(Face::Bold, 16.0, TEXT);
    ui.text_fitted(bold, [x + 20.0, y + 222.0], &status.name, w - 40.0);
    let mode = status.mode.to_uppercase();
    let facts = format!("{mode}  ·  {}  ·  {} ms", status.match_status, ping(s));
    let s14 = style(Face::Text, 14.0, HOT);
    ui.text_fitted(s14, [x + 20.0, y + 246.0], &facts, w - 40.0);
    let whole = [x + 20.0, y + 268.0, w - 40.0, 46.0];
    let mut pen = y + 324.0;
    if let Some(qtv) = &status.qtv {
        if ui.button(whole, "Watch over QTV", true) {
            shell.add(&format!("broadcast \"{qtv}\""));
        }
        let second = [x + 20.0, pen, w - 40.0, 38.0];
        if ui.button(second, "Watch on the server", false) {
            shell.add(&format!("broadcast \"{}\"", address(s)));
        }
        pen += 48.0;
        let mono = style(Face::Mono, 13.0, FAINT);
        ui.text_fitted(mono, [x + 20.0, pen + 8.0], &qtv.to_string(), w - 40.0);
        pen += 22.0;
    } else if ui.button(whole, "Watch on the server", true) {
        shell.add(&format!("broadcast \"{}\"", address(s)));
    }
    pen += 26.0;
    ui.section([x + 20.0, pen], "Players");
    pen += 28.0;
    let mut team = "";
    let mut people: Vec<_> = status.people.iter().filter(|p| !p.spectator).collect();
    let teams = status.rules.get("teamplay").is_some_and(|t| t != "0");
    if teams {
        people.sort_by(|a, b| a.team.cmp(&b.team).then(b.frags.cmp(&a.frags)));
    }
    for p in people {
        if pen > y + h - 24.0 {
            break;
        }
        if teams && p.team != team {
            team = &p.team;
            let all = status.people.iter();
            let all = all.filter(|o| !o.spectator && o.team == team);
            let frags = all.fold(0_i32, |sum, o| sum.saturating_add(o.frags));
            let s = style(Face::Title, 18.0, HOT);
            ui.text_right(s, [x + 60.0, pen], &frags.to_string());
            ui.text_fitted(s, [x + 76.0, pen], &team.to_uppercase(), w - 100.0);
            pen += 28.0;
        }
        let s = style(Face::MonoBold, 14.0, WHITE);
        ui.text_right(s, [x + 60.0, pen], &p.frags.to_string());
        let s = style(Face::Text, 15.0, TEXT);
        ui.text_fitted(s, [x + 76.0, pen], &p.name, w - 160.0);
        let s = style(Face::Mono, 13.0, SOFT);
        ui.text_right(s, [x + w - 20.0, pen], &p.ping.to_string());
        pen += 26.0;
    }
}
