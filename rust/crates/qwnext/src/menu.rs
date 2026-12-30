//! The pages of the menu. What is pressed in them becomes commands, as if it were typed in the console.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use qwcore::client::config::Config;
use qwcore::client::import;
use qwcore::client::shell::Shell;
use qwcore::fs::Vfs;
use qwcore::net::browser::{Browser, MASTERS, Server};
use qwcore::world::texture::Palette;

use crate::demos::{DemoFile, find_all};
use crate::game::Game;
use crate::hud::{draw_cross, shirt};
use crate::options::{FILES, Kind, ROWS, Row, TABS, keys_for};
use crate::ui::{
    ACCENT, BAD, BAR, EDGE, FAINT, Face, GOOD, GROUND, HOT, LIFTED, LINE, PANEL, RAISED, Rect,
    SOFT, TEXT, Ui, WARN, WHITE, faded, inset, opaque, style,
};

/// How many settings of other clients are offered.
const OTHERS: usize = 3;
/// Colours to choose from, with "none" before them.
const DYES: [[u8; 3]; 12] = [
    [255, 255, 255],
    [255, 60, 60],
    [255, 150, 40],
    [255, 226, 59],
    [255, 255, 1],
    [60, 255, 106],
    [0, 200, 120],
    [59, 216, 255],
    [70, 120, 255],
    [176, 107, 255],
    [255, 59, 216],
    [40, 40, 40],
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Home,
    Servers,
    Demos,
    Settings,
}

impl Page {
    pub fn of(name: &str) -> Option<Page> {
        Some(match name {
            "home" => Page::Home,
            "servers" => Page::Servers,
            "demos" => Page::Demos,
            "settings" => Page::Settings,
            _ => return None,
        })
    }
}

/// What the menu shows of the program.
pub struct Place<'a> {
    pub base: &'a Path,
    pub config: &'a Path,
    /// Why the last game ended.
    pub error: &'a str,
    pub game: Option<&'a Game>,
    pub palette: &'a Palette,
    /// Seconds since the start.
    pub now: f64,
}

/// Who gets the letters that are typed.
#[derive(Clone, Debug, Default, PartialEq)]
enum Focus {
    /// The search of the page.
    #[default]
    Search,
    /// The text of a variable.
    Text(&'static str),
    /// The next key is for this command.
    Bind(&'static str),
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Busy,
    Favourites,
    Mode(&'static str),
}

pub struct Menu {
    base: PathBuf,
    page: Page,
    open: bool,
    focus: Focus,
    /// What is written in the field of each page: home, servers, demos, settings.
    search: [String; 4],
    edited: String,
    tab: usize,
    browser: Option<Browser>,
    asked: f64,
    filter: Filter,
    list: bool,
    /// The server that the side panel shows.
    chosen: Option<String>,
    crosses: Vec<String>,
    files: Vec<String>,
    demos: Vec<DemoFile>,
    /// The search for them, in a thread of its own.
    finds: Option<JoinHandle<Vec<DemoFile>>>,
    /// The settings of ezQuake that are on this computer, and the search for them.
    others: Vec<PathBuf>,
    seeks: Option<JoinHandle<Vec<PathBuf>>>,
    sought: bool,
    /// How the last import went.
    pub note: String,
    /// A version that is newer than this one.
    pub newer: String,
}

fn address(s: &Server) -> String {
    s.named.clone().unwrap_or_else(|| s.address.to_string())
}

fn is_favourite(c: &Config, s: &Server) -> bool {
    let number = s.address.to_string();
    c.favourites.contains(&number) || s.named.as_ref().is_some_and(|n| c.favourites.contains(n))
}

fn ping(s: &Server) -> u128 {
    s.ping.map_or(999, |p| p.as_millis())
}

fn mode(s: &Server) -> String {
    match s.status.mode.as_str() {
        "" if s.status.max_players > 0 => format!("{} max", s.status.max_players),
        mode => mode.to_uppercase(),
    }
}

/// The words of a search are all somewhere in the text.
fn matches(text: &str, search: &str) -> bool {
    let text = text.to_lowercase();
    search
        .to_lowercase()
        .split_whitespace()
        .all(|w| text.contains(w))
}

impl Menu {
    pub fn new(base: &Path) -> Menu {
        let vfs = Vfs::new(base, b"");
        let crosses = vfs.files("crosshairs").into_iter().filter_map(|f| {
            let name = String::from_utf8(f).ok()?;
            let name = name.rsplit('/').next()?;
            let plain = name.strip_suffix(".png").or(name.strip_suffix(".tga"))?;
            Some(plain.to_owned())
        });
        let mut crosses: Vec<_> = crosses.collect();
        crosses.sort();
        crosses.dedup();
        Menu {
            base: base.to_owned(),
            page: Page::Home,
            open: true,
            focus: Focus::Search,
            search: Default::default(),
            edited: String::new(),
            tab: 0,
            browser: None,
            asked: 0.0,
            filter: Filter::All,
            list: false,
            chosen: None,
            crosses,
            files: Vec::new(),
            demos: Vec::new(),
            finds: None,
            others: Vec::new(),
            seeks: None,
            sought: false,
            note: String::new(),
            newer: String::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, page: Page) {
        (self.page, self.open, self.focus) = (page, true, Focus::Search);
        if page == Page::Demos && self.finds.is_none() {
            let base = self.base.clone();
            self.finds = Some(std::thread::spawn(move || find_all(&base)));
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.focus = Focus::Search;
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open(self.page);
        }
    }

    /// The next key is for a bind, whatever it is.
    pub fn takes_key(&self) -> bool {
        self.open && matches!(self.focus, Focus::Bind(_))
    }

    fn written(&mut self) -> &mut String {
        &mut self.search[self.page as usize]
    }

    /// False: the menu has no use for it.
    pub fn key(&mut self, name: &str, text: &str, shell: &mut Shell) -> bool {
        if let Focus::Bind(command) = self.focus {
            match name {
                "" => return true,
                "escape" => {}
                "backspace" => {
                    for key in shell.config.keys_of(command) {
                        let line = format!("unbind {key}");
                        shell_later(&mut self.edited, &line);
                    }
                    shell.add(&std::mem::take(&mut self.edited));
                }
                _ => shell.add(&format!("bind {name} \"{command}\"")),
            }
            self.focus = Focus::Search;
            return true;
        }
        if name == "escape" {
            match self.focus {
                Focus::Search if self.search[self.page as usize].is_empty() => {
                    if self.page == Page::Home {
                        return false;
                    }
                    self.open(Page::Home);
                }
                Focus::Search => self.written().clear(),
                _ => self.focus = Focus::Search,
            }
            return true;
        }
        let field = match self.focus {
            Focus::Text(_) => &mut self.edited,
            _ => &mut self.search[self.page as usize],
        };
        match name {
            "backspace" => _ = field.pop(),
            "enter" | "kp_enter" => self.enter(shell),
            _ if text.is_empty() => return false,
            _ => {
                let clean = text.chars().filter(|c| !matches!(c, '"' | '`'));
                field.extend(clean.take(64_usize.saturating_sub(field.len())));
            }
        }
        true
    }

    fn enter(&mut self, shell: &mut Shell) {
        if let Focus::Text(name) = self.focus {
            shell.add(&format!("{name} \"{}\"", self.edited));
            self.focus = Focus::Search;
            return;
        }
        let written = self.written().trim().to_owned();
        if self.page == Page::Home && !written.is_empty() && !written.contains(' ') {
            self.join(shell, &written, "connect");
        }
    }

    /// `connect`, or `observe` only to watch.
    fn join(&mut self, shell: &mut Shell, server: &str, how: &str) {
        shell.add(&format!("{how} \"{server}\""));
    }

    fn refresh(&mut self, c: &Config, now: f64) {
        let masters = MASTERS.map(str::to_owned).to_vec();
        let favourites = c.favourites.iter().cloned().collect();
        self.browser = Browser::search(masters, favourites).ok();
        self.asked = now;
    }

    pub fn draw(&mut self, ui: &mut Ui, shell: &mut Shell, place: &Place<'_>) {
        if self.browser.is_none() && (place.now - self.asked > 5.0 || self.asked == 0.0) {
            self.refresh(&shell.config, place.now.max(0.001));
        }
        if let Some(browser) = &mut self.browser {
            browser.poll();
        }
        let [w, h] = ui.size;
        let ground = if place.game.is_some() { 0xf0 } else { 0xff };
        ui.fill([0.0, 0.0, w, h], GROUND & !0xff | ground);
        ui.glow([-w * 0.25, -h * 0.5, w * 0.8, h], 0xff3b1f1c);
        ui.glow([w * 0.55, h * 0.45, w * 0.7, h], 0xff3b1f14);
        let area = [40.0, 100.0, w - 80.0, h - 148.0];
        match self.page {
            Page::Home => self.home(ui, shell, place, area),
            Page::Servers => self.servers(ui, shell, area),
            Page::Demos => self.demos(ui, shell, place, area),
            Page::Settings => self.settings(ui, shell, place, area),
        }
        self.bars(ui, shell, place);
    }

    fn bars(&mut self, ui: &mut Ui, shell: &mut Shell, place: &Place<'_>) {
        let [w, h] = ui.size;
        ui.fill([0.0, 0.0, w, 64.0], BAR);
        ui.fill([0.0, 64.0, w, 1.0], LINE);
        ui.image("logo", [28.0, 9.0, 118.0, 46.0], WHITE);
        let tabs = [
            (Page::Home, "Home", [1, 1]),
            (Page::Servers, "Servers", [1, 0]),
            (Page::Demos, "Demos", [2, 0]),
            (Page::Settings, "Settings", [3, 0]),
        ];
        let s = style(Face::Label, 18.0, SOFT).gap(1.5);
        let mut x = 190.0;
        for (page, label, icon) in tabs {
            let label = ui.t(label).to_uppercase();
            let wide = ui.width(s, &label) + 64.0;
            let at = [x, 0.0, wide, 64.0];
            let on = self.page == page;
            let color = if on || ui.hovers(at) { WHITE } else { SOFT };
            ui.icon(
                icon,
                [x + 14.0, 22.0, 20.0, 20.0],
                if on { ACCENT } else { color },
            );
            ui.text(s.color(color), [x + 42.0, 32.0], &label);
            if on {
                ui.fill([x + 12.0, 62.0, wide - 24.0, 2.0], ACCENT);
            }
            if ui.pressed(at) {
                self.open(page);
            }
            x += wide;
        }
        // the one that everybody looks for
        let at = [w / 2.0 - 125.0, 0.0, 250.0, 74.0];
        let hot = ui.hovers(at);
        let (left, right) = if hot {
            (HOT, ACCENT)
        } else {
            (0x8f2413ff, 0xc92a14ff)
        };
        ui.shade(at, [left, right, right, left]);
        let label = if place.game.is_some() {
            "Resume"
        } else {
            "Play"
        };
        let label = ui.t(label).to_uppercase();
        ui.text_center(style(Face::Title, 34.0, WHITE), [w / 2.0, 38.0], &label);
        if ui.pressed(at) {
            if place.game.is_some() {
                self.close();
            } else {
                self.play_now(shell);
            }
        }
        let quit = [w - 130.0, 0.0, 130.0, 64.0];
        let color = if ui.hovers(quit) { HOT } else { SOFT };
        ui.icon([0, 1], [w - 116.0, 22.0, 20.0, 20.0], color);
        let label = ui.t("Quit").to_uppercase();
        ui.text(s.color(color), [w - 88.0, 32.0], &label);
        if ui.pressed(quit) {
            shell.add("quit");
        }
        if place.game.is_some() {
            let at = [w - 320.0, 14.0, 170.0, 36.0];
            if ui.button(at, "Disconnect", false) {
                shell.add("disconnect");
            }
        }

        ui.fill([0.0, h - 34.0, w, 34.0], BAR);
        ui.fill([0.0, h - 34.0, w, 1.0], LINE);
        let s = style(Face::Text, 13.0, FAINT);
        let keys = [("Esc", "Back"), ("'", "Console"), ("F11", "Full screen")];
        let mut x = 40.0;
        for (key, what) in keys {
            x = ui.text(style(Face::MonoBold, 12.0, SOFT), [x, h - 17.0], key) + 8.0;
            let what = ui.t(what).to_owned();
            x = ui.text(s, [x, h - 17.0], &what) + 26.0;
        }
        let version = format!("QWNext {}  ·  Rust", qwcore::VERSION);
        ui.text_right(s, [w - 40.0, h - 17.0], &version);
        if !self.newer.is_empty() && (place.error.is_empty() || place.game.is_some()) {
            let text = format!("{}: {}", ui.t("There is a newer version"), self.newer);
            ui.text_center(style(Face::Text, 15.0, ACCENT), [w / 2.0, h - 17.0], &text);
        }
        if !place.error.is_empty() && place.game.is_none() {
            let s = style(Face::Text, 15.0, WARN);
            ui.text_center(s, [w / 2.0, h - 17.0], place.error);
        }
    }

    /// The servers of the list as they are wanted now, the best first.
    fn wanted(&self, c: &Config, search: &str) -> Vec<Server> {
        let all = self.browser.as_ref().map_or(&[][..], Browser::servers);
        let mut all: Vec<Server> = all
            .iter()
            .filter(|s| match self.filter {
                Filter::All => true,
                Filter::Busy => s.status.players > 0,
                Filter::Favourites => is_favourite(c, s),
                Filter::Mode(m) => s.status.mode.to_lowercase().contains(m),
            })
            .filter(|s| {
                let people = s.status.people.iter().map(|p| p.name.as_str());
                let people: Vec<_> = people.collect();
                let status = &s.status;
                let text = [&status.name, &status.map, &address(s), &people.join(" ")];
                matches(&text.map(String::as_str).join(" "), search)
            })
            .cloned()
            .collect();
        all.sort_by_key(|s| (s.ping.is_none(), s.status.players == 0, ping(s)));
        all
    }

    /// The nearest server where somebody waits for a game.
    fn play_now(&mut self, shell: &mut Shell) {
        let all = self.browser.as_ref().map_or(&[][..], Browser::servers);
        let open = |s: &&Server| {
            let players = s.status.players;
            s.ping.is_some()
                && !s.status.map.is_empty()
                && players > 0
                && players < s.status.max_players
        };
        match all.iter().filter(open).min_by_key(|s| ping(s)).map(address) {
            Some(server) => self.join(shell, &server, "connect"),
            None => self.open(Page::Servers),
        }
    }

    fn home(&mut self, ui: &mut Ui, shell: &mut Shell, place: &Place<'_>, area: Rect) {
        let [x, y, w, h] = area;
        let wide = w * 0.66;
        let written = self.search[0].clone();
        ui.field(
            [x, y, wide - 130.0, 46.0],
            "Server",
            &written,
            "Address, or a name to look for",
        );
        if ui.button([x + wide - 120.0, y, 120.0, 46.0], "Open", true) {
            self.enter(shell);
        }
        ui.section([x, y + 78.0], "Where people are playing");
        let c = &shell.config;
        let mut servers = self.wanted(c, &written);
        // one without a map only passes the packets on
        servers.retain(|s| {
            s.status.players > 0 && !s.status.map.is_empty()
                || is_favourite(c, s)
                || !written.is_empty()
        });
        let at = [x, y + 100.0, wide, h - 100.0];
        let line = 84.0;
        let mut pen = ui.list("home", at, servers.len() as f32 * line);
        let mut pressed = None;
        for s in &servers {
            let row = [x, pen, wide - 12.0, line - 8.0];
            pen += line;
            if !ui.is_seen(row) {
                continue;
            }
            if server_row(ui, s, row) {
                pressed = Some(address(s));
            }
        }
        ui.unclip();
        if servers.is_empty() {
            let busy = self.browser.as_ref().is_some_and(Browser::is_busy);
            let text = if busy {
                "Looking for servers..."
            } else {
                "Nobody is playing now"
            };
            let text = ui.t(text).to_owned();
            ui.text(style(Face::Text, 16.0, FAINT), [x + 4.0, y + 124.0], &text);
        }
        if let Some(server) = pressed {
            self.chosen = Some(server);
            self.open(Page::Servers);
        }
        self.profile(ui, shell, place, [x + wide + 24.0, y, w - wide - 24.0, h]);
    }

    fn profile(&mut self, ui: &mut Ui, shell: &mut Shell, place: &Place<'_>, area: Rect) {
        let [x, y, w, _] = area;
        ui.panel([x, y, w, 430.0], 12.0, PANEL, LINE);
        ui.shade(
            [x + 1.0, y + 14.0, w - 2.0, 96.0],
            [0x8f241380, 0x14141a00, 0x14141a00, 0x8f241380],
        );
        let c = &shell.config;
        let colors = c.colors("color").unwrap_or_default();
        let [top, bottom] = colors.map(|n| shirt(i32::from(n), place.palette));
        ui.round_some(
            [x + 24.0, y + 30.0, 64.0, 32.0],
            8.0,
            [true, true, false, false],
            top,
        );
        ui.round_some(
            [x + 24.0, y + 62.0, 64.0, 32.0],
            8.0,
            [false, false, true, true],
            bottom,
        );
        let name = qwcore::proto::text::readable(&qwcore::client::script::to_bytes(c.text("name")));
        ui.text_fitted(
            style(Face::Title, 34.0, WHITE),
            [x + 108.0, y + 50.0],
            &name,
            w - 130.0,
        );
        let team = qwcore::proto::text::readable(&qwcore::client::script::to_bytes(c.text("team")));
        let label = ui.t("Team").to_owned();
        let line = format!("{label}: {}", if team.is_empty() { "-" } else { &team });
        ui.text_fitted(
            style(Face::Text, 15.0, SOFT),
            [x + 108.0, y + 80.0],
            &line,
            w - 130.0,
        );
        let file = place
            .config
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let rows = [
            ("Config", file.into_owned()),
            ("Keys", c.binds.len().to_string()),
            ("Scripts", c.aliases.len().to_string()),
            ("Sensitivity", c.text("sensitivity").to_owned()),
            ("Field of view", c.text("fov").to_owned()),
            ("Game folder", place.base.display().to_string()),
        ];
        let mut pen = y + 140.0;
        for (label, value) in rows {
            let label = ui.t(label).to_owned();
            let end = ui.text(style(Face::Text, 14.0, FAINT), [x + 24.0, pen], &label);
            let s = style(Face::Text, 14.0, TEXT);
            let value = ui.fitted(s, &value, x + w - 40.0 - end);
            ui.text_right(s, [x + w - 24.0, pen], &value);
            ui.fill([x + 24.0, pen + 17.0, w - 48.0, 1.0], LINE);
            pen += 36.0;
        }
        if ui.button(
            [x + 24.0, y + 372.0, w - 48.0, 40.0],
            "Change my settings",
            false,
        ) {
            self.open(Page::Settings);
        }
    }

    fn servers(&mut self, ui: &mut Ui, shell: &mut Shell, area: Rect) {
        let [x, y, w, h] = area;
        let side = 400.0;
        let wide = w - side - 24.0;
        let written = self.search[1].clone();
        ui.field(
            [x, y, wide - 300.0, 46.0],
            "Search",
            &written,
            "Name, map, player or address",
        );
        if ui.button([x + wide - 290.0, y, 150.0, 46.0], "Play now", true) {
            self.play_now(shell);
        }
        if ui.button([x + wide - 130.0, y, 130.0, 46.0], "Refresh", false) {
            self.browser = None;
            self.asked = 0.0;
        }
        let filters = [
            ("All", Filter::All),
            ("With players", Filter::Busy),
            ("Favourites", Filter::Favourites),
            ("1on1", Filter::Mode("1on1")),
            ("2on2", Filter::Mode("2on2")),
            ("4on4", Filter::Mode("4on4")),
            ("FFA", Filter::Mode("ffa")),
        ];
        let mut pen = x;
        for (label, filter) in filters {
            let (next, pressed) = ui.chip([pen, y + 60.0], label, self.filter == filter);
            pen = next;
            if pressed {
                self.filter = filter;
            }
        }
        for (label, list) in [("Cards", false), ("List", true)] {
            let (next, pressed) = ui.chip([pen + 20.0, y + 60.0], label, self.list == list);
            pen = next - 20.0 + 20.0;
            if pressed {
                self.list = list;
            }
        }
        let servers = self.wanted(&shell.config, &written);
        let found = servers.iter().filter(|s| s.ping.is_some()).count();
        let players: usize = servers.iter().map(|s| s.status.players).sum();
        let words = (ui.t("servers").to_owned(), ui.t("players").to_owned());
        let count = format!("{found} {}  ·  {players} {}", words.0, words.1);
        ui.text_right(style(Face::Text, 14.0, FAINT), [x + wide, y + 76.0], &count);

        let at = [x, y + 106.0, wide, h - 106.0];
        let mut pressed = None;
        if self.list {
            let mut pen = ui.list("servers", at, servers.len() as f32 * 84.0);
            for s in &servers {
                let row = [x, pen, wide - 12.0, 76.0];
                pen += 84.0;
                if ui.is_seen(row) && server_row(ui, s, row) {
                    pressed = Some(address(s));
                }
            }
        } else {
            let columns = ((wide / 330.0) as usize).max(1);
            let step = (wide - 4.0) / columns as f32;
            let rows = servers.len().div_ceil(columns);
            let top = ui.list("cards", at, rows as f32 * 272.0);
            for (i, s) in servers.iter().enumerate() {
                let left = x + (i % columns) as f32 * step;
                let card = [left, top + (i / columns) as f32 * 272.0, step - 14.0, 258.0];
                if !ui.is_seen(card) {
                    continue;
                }
                let on = self.chosen.as_deref() == Some(&address(s));
                if server_card(ui, s, card, on, is_favourite(&shell.config, s)) {
                    pressed = Some(address(s));
                }
            }
        }
        ui.unclip();
        if servers.is_empty() {
            let busy = self.browser.as_ref().is_some_and(Browser::is_busy);
            let text = if busy {
                "Looking for servers..."
            } else {
                "No server like that"
            };
            let text = ui.t(text).to_owned();
            let s = style(Face::Text, 17.0, FAINT);
            ui.text_center(s, [x + wide / 2.0, y + 200.0], &text);
        }
        if let Some(server) = pressed {
            // pressed again: go in
            if self.chosen.as_deref() == Some(&server) {
                self.join(shell, &server, "connect");
            }
            self.chosen = Some(server);
        }
        let all = self.browser.as_ref().map_or(&[][..], Browser::servers);
        let chosen = self.chosen.as_deref();
        let chosen = all.iter().find(|s| Some(address(s).as_str()) == chosen);
        let chosen = chosen.or(servers.first()).cloned();
        if let Some(s) = chosen {
            self.panel(ui, shell, &s, [x + wide + 24.0, y, side, h]);
        }
    }

    /// All that a server says of itself.
    fn panel(&mut self, ui: &mut Ui, shell: &mut Shell, s: &Server, area: Rect) {
        let [x, y, w, h] = area;
        ui.panel(area, 12.0, PANEL, LINE);
        let status = &s.status;
        let shot = [x + 1.0, y + 1.0, w - 2.0, 200.0];
        ui.fill(shot, RAISED);
        ui.cover(
            &format!("textures/levelshots/{}.jpg", status.map),
            shot,
            WHITE,
        );
        ui.shade(
            [x + 1.0, y + 101.0, w - 2.0, 100.0],
            [0x14141a00, 0x14141a00, PANEL, PANEL],
        );
        let map = status.map.to_uppercase();
        ui.text_fitted(
            style(Face::Title, 34.0, WHITE),
            [x + 20.0, y + 178.0],
            &map,
            w - 40.0,
        );
        let s16 = style(Face::Bold, 16.0, TEXT);
        ui.text_fitted(s16, [x + 20.0, y + 222.0], &status.name, w - 40.0);
        let name = address(s);
        ui.text_fitted(
            style(Face::Mono, 13.0, FAINT),
            [x + 20.0, y + 244.0],
            &name,
            w - 40.0,
        );
        let facts = format!("{}  ·  {}  ·  {} ms", mode(s), status.match_status, ping(s));
        ui.text_fitted(
            style(Face::Text, 14.0, HOT),
            [x + 20.0, y + 268.0],
            &facts,
            w - 40.0,
        );
        let half = (w - 52.0) / 2.0;
        if ui.button([x + 20.0, y + 290.0, half, 46.0], "Play", true) {
            self.join(shell, &name, "connect");
        }
        if ui.button([x + 32.0 + half, y + 290.0, half, 46.0], "Watch", false) {
            self.join(shell, &name, "observe");
        }
        let label = if is_favourite(&shell.config, s) {
            "Remove from favourites"
        } else {
            "Add to favourites"
        };
        if ui.button([x + 20.0, y + 346.0, w - 40.0, 38.0], label, false) {
            shell.add(&format!("fav_server \"{name}\""));
        }
        let mut players: Vec<_> = status.people.iter().filter(|p| !p.spectator).collect();
        players.sort_by_key(|p| -p.frags);
        let watching: Vec<_> = status.people.iter().filter(|p| p.spectator).collect();
        let list = [x + 20.0, y + 400.0, w - 26.0, h - 416.0];
        let high = 60.0
            + players.len() as f32 * 28.0
            + if watching.is_empty() { 0.0 } else { 74.0 }
            + 34.0
            + status.rules.len() as f32 * 22.0;
        let left = x + 20.0;
        let mut pen = ui.list("server", list, high) + 12.0;
        ui.section([left, pen], "Players");
        pen += 28.0;
        let small = style(Face::Text, 15.0, TEXT);
        for p in players {
            ui.text_right(
                style(Face::MonoBold, 14.0, WHITE),
                [left + 36.0, pen],
                &p.frags.to_string(),
            );
            ui.text_fitted(small, [left + 52.0, pen], &p.name, 170.0);
            ui.text_fitted(small.color(FAINT), [left + 230.0, pen], &p.team, 60.0);
            let ping = p.ping.to_string();
            ui.text_right(style(Face::Mono, 13.0, FAINT), [x + w - 40.0, pen], &ping);
            pen += 28.0;
        }
        if !watching.is_empty() {
            pen += 14.0;
            ui.section([left, pen], "Watching");
            let names: Vec<_> = watching.iter().map(|p| p.name.as_str()).collect();
            ui.text_fitted(
                small.color(SOFT),
                [left, pen + 28.0],
                &names.join(", "),
                w - 60.0,
            );
            pen += 60.0;
        }
        pen += 14.0;
        ui.section([left, pen], "Rules");
        pen += 26.0;
        for (key, value) in &status.rules {
            let s = style(Face::Mono, 12.0, FAINT);
            ui.text_fitted(s, [left, pen], key, 150.0);
            ui.text_fitted(s.color(SOFT), [left + 160.0, pen], value, w - 220.0);
            pen += 22.0;
        }
        ui.unclip();
    }

    fn demos(&mut self, ui: &mut Ui, shell: &mut Shell, place: &Place<'_>, area: Rect) {
        if let Some(finds) = self.finds.take_if(|f| f.is_finished()) {
            self.demos = finds.join().unwrap_or_default();
        }
        let [x, y, w, h] = area;
        let written = self.search[2].clone();
        ui.field(
            [x, y, w - 200.0, 46.0],
            "Search",
            &written,
            "Name of the recording",
        );
        let live = place.game.is_some_and(|g| !g.is_demo());
        if ui.button([x + w - 190.0, y, 190.0, 46.0], "Record this game", live) && live {
            shell.add("record");
            self.close();
        }
        let s = style(Face::Text, 14.0, FAINT);
        let hint = "Space pauses, the arrows go back, forward, faster and slower, the mouse changes the player";
        let hint = ui.t(hint).to_owned();
        ui.text(s, [x + 4.0, y + 68.0], &hint);
        let all = self.demos.iter().filter(|d| matches(&d.name, &written));
        let all: Vec<_> = all.collect();
        let at = [x, y + 90.0, w, h - 90.0];
        let mut pen = ui.list("demos", at, all.len() as f32 * 54.0);
        for demo in &all {
            let row = [x, pen, w - 14.0, 48.0];
            pen += 54.0;
            if !ui.is_seen(row) {
                continue;
            }
            let hot = ui.hovers(row);
            ui.panel(
                row,
                8.0,
                if hot { RAISED } else { PANEL },
                if hot { EDGE } else { LINE },
            );
            let middle = row[1] + 24.0;
            ui.icon([2, 0], [x + 16.0, middle - 10.0, 20.0, 20.0], ACCENT);
            ui.text_fitted(
                style(Face::Bold, 16.0, TEXT),
                [x + 52.0, middle],
                &demo.name,
                w - 420.0,
            );
            let size = format!("{:.1} MB", demo.size as f64 / 1_048_576.0);
            ui.text_right(
                style(Face::Mono, 13.0, SOFT),
                [x + w - 200.0, middle],
                &size,
            );
            let age = match demo.age() {
                0 => ui.t("Today").to_owned(),
                days => format!("{days} {}", ui.t("days ago")),
            };
            ui.text_right(s, [x + w - 36.0, middle], &age);
            if ui.pressed(row) {
                shell.add(&format!("playdemo \"{}\"", demo.path.display()));
            }
        }
        ui.unclip();
        if all.is_empty() {
            let text = if self.finds.is_some() {
                "Looking for recordings..."
            } else {
                "No recordings here"
            };
            let text = ui.t(text).to_owned();
            ui.text_center(
                style(Face::Text, 17.0, FAINT),
                [x + w / 2.0, y + 180.0],
                &text,
            );
        }
    }

    fn settings(&mut self, ui: &mut Ui, shell: &mut Shell, place: &Place<'_>, area: Rect) {
        let [x, y, w, h] = area;
        let written = self.search[3].clone();
        ui.field(
            [x, y, w, 46.0],
            "Search",
            &written,
            "Any setting, or its name in the console",
        );
        let mut pen = y + 74.0;
        let mut group = "";
        for (i, (of, tab)) in TABS.iter().enumerate() {
            if *of != group {
                pen += if group.is_empty() { 0.0 } else { 14.0 };
                group = of;
                let label = ui.t(of).to_uppercase();
                ui.text(
                    style(Face::Text, 11.0, FAINT).gap(2.0),
                    [x + 14.0, pen],
                    &label,
                );
                pen += 20.0;
            }
            let at = [x, pen, 212.0, 36.0];
            let on = self.tab == i && written.is_empty();
            if on || ui.hovers(at) {
                ui.round(at, 6.0, if on { 0x3a1410ff } else { RAISED });
            }
            if on {
                ui.fill([x, pen + 6.0, 3.0, 24.0], ACCENT);
            }
            let label = ui.t(tab).to_owned();
            let s = style(Face::Label, 17.0, if on { WHITE } else { SOFT });
            ui.text_fitted(s, [x + 14.0, pen + 18.0], &label, 190.0);
            if ui.pressed(at) {
                (self.tab, self.focus) = (i, Focus::Search);
                self.search[3].clear();
                self.files.clear();
                ui.scroll_to("settings", 0.0);
            }
            pen += 40.0;
        }
        let bar = if shell.changed { 58.0 } else { 0.0 };
        let at = [x + 236.0, y + 62.0, w - 236.0, h - 62.0 - bar];
        if self.tab == FILES && written.is_empty() {
            self.config_files(ui, shell, place, at);
        } else {
            self.rows(ui, shell, place, at, &written);
        }
        if shell.changed {
            let top = y + h - 46.0;
            let at = [x + 236.0, top, w - 236.0, 46.0];
            ui.panel(at, 8.0, 0x2a2208ff, WARN);
            let text = ui.t("The changes are not saved").to_owned();
            ui.text(
                style(Face::Bold, 15.0, WARN),
                [at[0] + 18.0, top + 23.0],
                &text,
            );
            let right = at[0] + at[2];
            if ui.button([right - 130.0, top + 6.0, 120.0, 34.0], "Save", true) {
                shell.add("cfg_save");
            }
            if ui.button([right - 290.0, top + 6.0, 150.0, 34.0], "Undo them", false) {
                shell.add("cfg_load \"\"");
            }
        }
    }

    fn config_files(&mut self, ui: &mut Ui, shell: &mut Shell, place: &Place<'_>, area: Rect) {
        let [x, y, w, _] = area;
        if self.files.is_empty() {
            let folder = place
                .config
                .parent()
                .and_then(|f| std::fs::read_dir(f).ok());
            let names = folder.into_iter().flatten().flatten().filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                name.ends_with(".cfg").then_some(name)
            });
            self.files = names.collect();
            self.files.sort();
        }
        if !std::mem::replace(&mut self.sought, true) {
            let base = self.base.clone();
            // a drive may sleep
            self.seeks = Some(std::thread::spawn(move || import::find(&base)));
        }
        if let Some(seeks) = self.seeks.take_if(|s| s.is_finished()) {
            self.others = seeks.join().unwrap_or_default();
        }
        let own = place
            .config
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let lines = [
            (
                "These settings are kept in",
                place.config.display().to_string(),
            ),
            (
                "Another file: in the console",
                "cfg_save NAME, cfg_load NAME, exec FILE".to_owned(),
            ),
        ];
        let mut pen = y + 20.0;
        for (label, value) in lines {
            let label = ui.t(label).to_owned();
            ui.text(style(Face::Text, 15.0, SOFT), [x + 10.0, pen], &label);
            let s = style(Face::Mono, 13.0, TEXT);
            ui.text_fitted(s, [x + 330.0, pen], &value, w - 340.0);
            pen += 32.0;
        }
        pen = self.offer_import(ui, shell, [x, pen, w, 0.0]);
        let list = [x, pen + 6.0, w, area[1] + area[3] - pen - 6.0];
        let mut pen = ui.list("files", list, self.files.len() as f32 * 46.0);
        for file in &self.files {
            let row = [x, pen, w - 14.0, 40.0];
            pen += 46.0;
            if !ui.is_seen(row) {
                continue;
            }
            let on = *file == own;
            ui.panel(row, 8.0, PANEL, if on { ACCENT } else { LINE });
            let s = style(Face::Text, 16.0, TEXT);
            ui.text_fitted(s, [x + 16.0, row[1] + 20.0], file, w - 240.0);
            let at = [x + w - 150.0, row[1] + 5.0, 126.0, 30.0];
            let plain = file.trim_end_matches(".cfg");
            if !on && ui.button(at, "Load", false) {
                shell.add(&format!("cfg_load \"{plain}\""));
            }
        }
        ui.unclip();
    }

    /// The settings of ezQuake that were found. Returns where what is under them goes.
    fn offer_import(&mut self, ui: &mut Ui, shell: &mut Shell, [x, y, w, _]: Rect) -> f32 {
        if self.others.is_empty() {
            return y;
        }
        ui.section([x + 4.0, y + 16.0], "Settings of ezQuake on this computer");
        let mut pen = y + 36.0;
        for file in self.others.iter().take(OTHERS) {
            let row = [x, pen, w - 14.0, 40.0];
            pen += 46.0;
            ui.panel(row, 8.0, PANEL, LINE);
            let path = file.display().to_string();
            let s = style(Face::Text, 16.0, TEXT);
            ui.text_fitted(s, [x + 16.0, row[1] + 20.0], &path, w - 350.0);
            let right = x + w - 24.0;
            let fits = !path.contains(['"', '$']);
            if ui.button([right - 126.0, row[1] + 5.0, 126.0, 30.0], "Import", true) && fits {
                shell.add(&format!("importcfg \"{path}\" apply"));
            }
            if ui.button(
                [right - 292.0, row[1] + 5.0, 156.0, 30.0],
                "What it has",
                false,
            ) && fits
            {
                shell.add(&format!("importcfg \"{path}\"; toggleconsole"));
            }
        }
        let text = if self.note.is_empty() {
            "Their file stays as it is, and a copy of your settings is kept"
        } else {
            &self.note
        };
        let text = ui.t(text).to_owned();
        let s = style(Face::Text, 14.0, SOFT);
        ui.text_fitted(s, [x + 10.0, pen + 10.0], &text, w - 20.0);
        pen + 34.0
    }

    fn rows(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        place: &Place<'_>,
        area: Rect,
        written: &str,
    ) {
        let [x, y, w, _] = area;
        let mut rows: Vec<&Row> = Vec::new();
        for row in ROWS {
            let name = match row.kind {
                Kind::Pick(n, _) | Kind::Slide(n, ..) | Kind::Dye(n) | Kind::Text(n) => n,
                Kind::Key(n) => n,
                Kind::Clothes(_) => "color",
                Kind::Cross => "crosshairimage",
            };
            let text = format!("{} {} {name}", row.label, ui.t(row.label));
            if written.is_empty() && row.tab == self.tab
                || !written.is_empty() && matches(&text, written)
            {
                rows.push(row);
            }
        }
        let titles = |row: &Row, before: &str| !row.block.is_empty() && row.block != before;
        let mut high = 12.0;
        let mut before = "";
        for row in &rows {
            high += if titles(row, before) { 46.0 } else { 0.0 } + 52.0;
            before = row.block;
        }
        let mut pen = ui.list("settings", area, high) + 4.0;
        if rows.is_empty() {
            let text = ui.t("No setting like that").to_owned();
            ui.text(style(Face::Text, 16.0, FAINT), [x + 10.0, y + 30.0], &text);
        }
        let mut before = "";
        for row in rows {
            if titles(row, before) {
                ui.section([x + 4.0, pen + 26.0], row.block);
                pen += 46.0;
            }
            before = row.block;
            let at = [x, pen, w - 14.0, 46.0];
            pen += 52.0;
            if ui.is_seen(at) {
                self.row(ui, shell, place, row, at);
            }
        }
        ui.unclip();
    }

    fn row(&mut self, ui: &mut Ui, shell: &mut Shell, place: &Place<'_>, row: &Row, at: Rect) {
        let [x, y, w, h] = at;
        let color = if ui.hovers(at) { RAISED } else { PANEL };
        ui.panel(at, 8.0, color, LINE);
        let middle = y + h / 2.0;
        let label = ui.t(row.label).to_owned();
        ui.text_fitted(
            style(Face::Text, 16.0, TEXT),
            [x + 16.0, middle],
            &label,
            w * 0.42,
        );
        let right = x + w - 12.0;
        let c = &shell.config;
        match row.kind {
            Kind::Pick(name, choices) => {
                let now = c.text(name).to_owned();
                // a switch is on with any number but 0
                let same = |value: &str| match choices {
                    [_, _] if value == "1" => now != "0" && c.is_on(name),
                    _ => {
                        now == value
                            || now.parse::<f32>() == value.parse::<f32>() && !now.is_empty()
                    }
                };
                let on: Vec<bool> = choices.iter().map(|(_, v)| same(v)).collect();
                let s = style(Face::Label, 15.0, TEXT);
                let words = choices.iter().map(|(l, _)| ui.t(l).to_uppercase());
                let words: Vec<String> = words.collect();
                let wide: f32 = words.iter().map(|l| ui.width(s, l) + 30.0).sum();
                let mut pen = right - wide + 6.0;
                for ((label, value), on) in choices.iter().zip(on) {
                    let (next, pressed) = ui.chip([pen, middle - 16.0], label, on);
                    pen = next;
                    if pressed {
                        shell.add(&format!("{name} \"{value}\""));
                    }
                }
            }
            Kind::Slide(name, from, to, step) => {
                let value = c.number(name);
                let bar = [right - 340.0, middle - 3.0, 270.0, 6.0];
                let part = ((value - from) / (to - from)).clamp(0.0, 1.0);
                ui.round(bar, 3.0, LIFTED);
                ui.round([bar[0], bar[1], bar[2] * part, 6.0], 3.0, ACCENT);
                let knob = [bar[0] + bar[2] * part - 8.0, middle - 8.0, 16.0, 16.0];
                ui.round(knob, 8.0, WHITE);
                if ui.pressed([bar[0] - 10.0, y, bar[2] + 20.0, h]) {
                    ui.dragged = Some(name.to_owned());
                }
                if ui.dragged.as_deref() == Some(name) {
                    let part = ((ui.mouse.at[0] - bar[0]) / bar[2]).clamp(0.0, 1.0);
                    let wanted = from + ((to - from) * part / step).round() * step;
                    let places = if step >= 1.0 { 0 } else { 2 };
                    let wanted = format!("{wanted:.places$}");
                    if wanted.parse::<f32>() != Ok(value) {
                        shell.add(&format!("{name} {wanted}"));
                    }
                }
                let shown = format!("{value:.2}");
                let shown = shown.trim_end_matches('0').trim_end_matches('.');
                ui.text_right(
                    style(Face::MonoBold, 14.0, WHITE),
                    [right - 6.0, middle],
                    shown,
                );
            }
            Kind::Dye(name) => {
                let now = c.rgb(name);
                let count = DYES.len() + 1;
                let mut pen = right - count as f32 * 32.0;
                for dye in std::iter::once(None).chain(DYES.map(Some)) {
                    let at = [pen, middle - 13.0, 26.0, 26.0];
                    pen += 32.0;
                    let on = dye == now;
                    let edge = if on { WHITE } else { EDGE };
                    ui.panel(at, 6.0, dye.map_or(PANEL, opaque), edge);
                    if dye.is_none() {
                        ui.text_center(style(Face::Text, 13.0, SOFT), [at[0] + 13.0, middle], "x");
                    }
                    if on {
                        ui.fill([at[0] + 4.0, middle + 15.0, 18.0, 2.0], ACCENT);
                    }
                    if ui.pressed(at) {
                        let value = dye.map(|d| d.map(|n| n.to_string()).join(" "));
                        shell.add(&format!("{name} \"{}\"", value.unwrap_or_default()));
                    }
                }
                if let Some(own) = now.filter(|n| !DYES.contains(n)) {
                    let at = [right - (count + 1) as f32 * 32.0, middle - 13.0, 26.0, 26.0];
                    ui.panel(at, 6.0, opaque(own), WHITE);
                }
            }
            Kind::Clothes(part) => {
                let colors = c.colors("color").unwrap_or_default();
                let mut pen = right - 14.0 * 32.0;
                for color in 0..14_u8 {
                    let at = [pen, middle - 13.0, 26.0, 26.0];
                    pen += 32.0;
                    let on = colors[part] == color;
                    let edge = if on { WHITE } else { EDGE };
                    ui.panel(at, 6.0, shirt(i32::from(color), place.palette), edge);
                    if ui.pressed(at) {
                        let mut colors = colors;
                        colors[part] = color;
                        shell.add(&format!("color {} {}", colors[0], colors[1]));
                    }
                }
            }
            Kind::Text(name) => {
                let edits = self.focus == Focus::Text(name);
                let field = [right - 360.0, y + 6.0, 360.0, h - 12.0];
                ui.panel(field, 6.0, GROUND, if edits { ACCENT } else { EDGE });
                let bytes = qwcore::client::script::to_bytes(c.text(name));
                let text = if edits {
                    self.edited.clone()
                } else {
                    qwcore::proto::text::readable(&bytes)
                };
                let s = style(Face::Text, 16.0, TEXT);
                let end = ui.text_fitted(s, [field[0] + 12.0, middle], &text, 330.0);
                if edits {
                    ui.fill([end + 1.0, middle - 9.0, 2.0, 18.0], ACCENT);
                }
                if ui.pressed(field) {
                    self.focus = Focus::Text(name);
                    self.edited = c.text(name).to_owned();
                }
            }
            Kind::Key(command) => {
                let waits = self.focus == Focus::Bind(command);
                let field = [right - 360.0, y + 6.0, 360.0, h - 12.0];
                let hot = ui.hovers(field);
                let edge = if waits { ACCENT } else { EDGE };
                ui.panel(field, 6.0, if hot { LIFTED } else { GROUND }, edge);
                let (s, text) = if waits {
                    let text = "Press a key (Esc cancels, Backspace clears)";
                    (style(Face::Text, 14.0, WARN), ui.t(text).to_owned())
                } else {
                    let keys = keys_for(c, command).to_uppercase();
                    let none = keys.is_empty();
                    let color = if none { FAINT } else { TEXT };
                    let keys = if none { "-".to_owned() } else { keys };
                    (style(Face::MonoBold, 14.0, color), keys)
                };
                let text = ui.fitted(s, &text, 340.0);
                ui.text_center(s, [field[0] + 180.0, middle], &text);
                if ui.pressed(field) && !waits {
                    self.focus = Focus::Bind(command);
                    self.edited.clear();
                }
            }
            Kind::Cross => {
                let now = c.text("crosshairimage").to_owned();
                let shown = self.crosses.len().min(18);
                let mut pen = right - (shown as f32 + 1.0) * 38.0;
                for name in std::iter::once("")
                    .chain(self.crosses.iter().map(String::as_str))
                    .take(19)
                {
                    let at = [pen, middle - 17.0, 34.0, 34.0];
                    pen += 38.0;
                    ui.panel(at, 6.0, 0x2c3038ff, if now == name { ACCENT } else { EDGE });
                    let place = inset(at, 4.0);
                    if name.is_empty() {
                        let mut plain = Config::default();
                        plain.set("crosshairsize", "1");
                        draw_cross(ui, &plain, [at[0] + 17.0, middle], 1.3);
                    } else if !ui.image(&format!("crosshairs/{name}.png"), place, WHITE) {
                        ui.image(&format!("crosshairs/{name}.tga"), place, WHITE);
                    }
                    if ui.pressed(at) {
                        shell.add(&format!("crosshairimage \"{name}\""));
                    }
                }
            }
        }
    }
}

fn shell_later(all: &mut String, line: &str) {
    all.push_str(line);
    all.push(';');
}

/// A server in one line. True: pressed.
fn server_row(ui: &mut Ui, s: &Server, at: Rect) -> bool {
    let [x, y, w, h] = at;
    let hot = ui.hovers(at);
    ui.panel(
        at,
        8.0,
        if hot { RAISED } else { PANEL },
        if hot { EDGE } else { LINE },
    );
    let status = &s.status;
    let shot = [x + 1.0, y + 1.0, 112.0, h - 2.0];
    ui.fill(shot, RAISED);
    ui.cover(
        &format!("textures/levelshots/{}.jpg", status.map),
        shot,
        WHITE,
    );
    let map = status.map.to_uppercase();
    ui.text_fitted(
        style(Face::Title, 21.0, WHITE),
        [x + 128.0, y + 26.0],
        &map,
        180.0,
    );
    let name = if status.name.is_empty() {
        address(s)
    } else {
        status.name.clone()
    };
    ui.text_fitted(
        style(Face::Text, 14.0, SOFT),
        [x + 128.0, y + 52.0],
        &name,
        w - 520.0,
    );
    let players: Vec<_> = status.people.iter().filter(|p| !p.spectator).collect();
    let names: Vec<_> = players.iter().map(|p| p.name.as_str()).collect();
    let s14 = style(Face::Text, 14.0, FAINT);
    ui.text_fitted(s14, [x + 320.0, y + 26.0], &names.join(", "), w - 640.0);
    let right = x + w - 18.0;
    let count = format!("{}/{}", status.players, status.max_players);
    let color = if status.players > 0 { GOOD } else { FAINT };
    ui.text_right(style(Face::Title, 24.0, color), [right, y + 28.0], &count);
    ui.text_right(
        style(Face::Mono, 13.0, ping_color(s)),
        [right, y + 54.0],
        &ping_text(s),
    );
    ui.text_right(
        style(Face::Label, 15.0, HOT),
        [right - 110.0, y + 28.0],
        &mode(s),
    );
    let state = &status.match_status;
    let state = ui.fitted(s14, state, 200.0);
    ui.text_right(s14, [right - 110.0, y + 54.0], &state);
    ui.pressed(at)
}

fn ping_text(s: &Server) -> String {
    s.ping
        .map_or("...".to_owned(), |p| format!("{} ms", p.as_millis()))
}

fn ping_color(s: &Server) -> u32 {
    match ping(s) {
        ..=60 => GOOD,
        61..=140 => WARN,
        _ => BAD,
    }
}

fn server_card(ui: &mut Ui, s: &Server, at: Rect, on: bool, favourite: bool) -> bool {
    let [x, y, w, h] = at;
    let hot = ui.hovers(at);
    let edge = match (on, hot) {
        (true, _) => ACCENT,
        (_, true) => EDGE,
        _ => LINE,
    };
    ui.panel(at, 10.0, if hot { RAISED } else { PANEL }, edge);
    let status = &s.status;
    let shot = [x + 1.0, y + 1.0, w - 2.0, 146.0];
    ui.fill(shot, RAISED);
    let light = if hot { WHITE } else { 0xd0d0d0ff };
    ui.cover(
        &format!("textures/levelshots/{}.jpg", status.map),
        shot,
        light,
    );
    ui.shade(
        [x + 1.0, y + 87.0, w - 2.0, 60.0],
        [0x14141a00, 0x14141a00, 0x14141ae0, 0x14141ae0],
    );
    let tag = style(Face::Label, 13.0, WHITE).gap(1.0);
    let label = mode(s);
    let wide = ui.width(tag, &label) + 18.0;
    ui.round([x + 10.0, y + 10.0, wide, 24.0], 5.0, ACCENT);
    ui.text(tag, [x + 19.0, y + 22.0], &label);
    if favourite {
        ui.text(
            style(Face::Label, 13.0, WARN),
            [x + wide + 20.0, y + 22.0],
            "FAV",
        );
    }
    let mono = style(Face::MonoBold, 13.0, ping_color(s));
    let text = ping_text(s);
    let wide = ui.width(mono, &text) + 16.0;
    ui.round([x + w - wide - 10.0, y + 10.0, wide, 24.0], 5.0, 0x0c0c10d8);
    ui.text(mono, [x + w - wide - 2.0, y + 22.0], &text);
    let map = status.map.to_uppercase();
    ui.text_fitted(
        style(Face::Title, 26.0, WHITE),
        [x + 14.0, y + 128.0],
        &map,
        w - 28.0,
    );
    let name = if status.name.is_empty() {
        address(s)
    } else {
        status.name.clone()
    };
    ui.text_fitted(
        style(Face::Bold, 15.0, TEXT),
        [x + 14.0, y + 168.0],
        &name,
        w - 28.0,
    );
    let names: Vec<_> = status.people.iter().filter(|p| !p.spectator).collect();
    let names: Vec<_> = names.iter().map(|p| p.name.as_str()).collect();
    let small = style(Face::Text, 13.0, FAINT);
    ui.text_fitted(small, [x + 14.0, y + 192.0], &names.join(", "), w - 28.0);
    let state = ui.fitted(small, &status.match_status, w - 130.0);
    ui.text(small.color(SOFT), [x + 14.0, y + h - 32.0], &state);
    let count = format!("{}/{}", status.players, status.max_players);
    let color = if status.players > 0 { GOOD } else { FAINT };
    ui.text_right(
        style(Face::Title, 20.0, color),
        [x + w - 14.0, y + h - 32.0],
        &count,
    );
    let bar = [x + 14.0, y + h - 14.0, w - 28.0, 4.0];
    ui.round(bar, 2.0, LIFTED);
    let part = status.players as f32 / status.max_players.max(1) as f32;
    ui.round(
        [bar[0], bar[1], bar[2] * part.min(1.0), 4.0],
        2.0,
        faded(color, 0.9),
    );
    ui.pressed(at)
}
