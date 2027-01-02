//! The commands that only the program can do, and what goes on by itself between the frames: the search for a player, answers
//! that take time, notes for the screen.

use std::sync::mpsc::{Receiver, channel};

use qwcore::client::config::is_name;
use qwcore::client::live::Delay;
use qwcore::client::scene::is_spectator;
use qwcore::client::script::number_text;
use qwcore::client::shell::Act;
use qwcore::fs::is_safe;
use qwcore::net::browser::{Browser, MASTERS};
use qwcore::net::udp::resolve;
use qwcore::proto::info;
use qwcore::proto::text::readable;

use super::matches::MatchTools;
use super::{Client, Keys};
use crate::menu::Page;
use crate::{demos, localtime};

/// How long a note is seen.
pub const NOTE_TIME: f64 = 5.0;
/// Lines of the console kept for the next start.
const HISTORY: &str = "console_history.txt";

/// Somebody looked for by `find`.
struct Sought {
    name: String,
    follow: bool,
    servers: Browser,
}

#[derive(Default)]
pub struct Extra {
    /// For the bottom of the menu, or over the game; and since when.
    pub notice: Option<(String, f64)>,
    /// The count of the changes of the settings, and when it was seen: for `cfg_autosave`.
    pub changed_at: Option<(u64, f64)>,
    pub tools: MatchTools,
    /// `cl_confirmquit` asks.
    pub quit_asked: bool,
    /// The window blinks, for the game needs its player.
    pub calls: bool,
    pub focused: bool,
    /// What the window knows of the screens.
    pub screens: Vec<String>,
    pub modes: Vec<String>,
    pub gpu: String,
    /// For the clipboard of the system.
    pub clipboard: Option<String>,
    sought: Option<Sought>,
    /// Whom to watch once we are in.
    follow: Option<String>,
    later: Vec<Receiver<String>>,
    /// The next join looks for proxies.
    pub by_proxies: bool,
    /// What the server was told of us: writing, or away.
    chat: String,
    /// When the teammates were last asked for (`cl_autoshownick`).
    nicks: f64,
    options: Option<(u8, Delay)>,
}

/// A link of a web page: what to run for it. Anything else is `None`.
fn link(url: &str) -> Option<String> {
    let rest = url.get(..5).filter(|s| s.eq_ignore_ascii_case("qw://"));
    let rest = rest.and_then(|_| url.get(5..)).filter(|r| r.len() < 200)?;
    let mut parts = rest.split('/');
    let to = parts.next()?;
    let what = parts.next().unwrap_or_default();
    let what = what.split('?').next().unwrap_or_default();
    let fits = |c: char| c.is_ascii_alphanumeric() || ".:-_@".contains(c);
    if to.is_empty() || to.starts_with('-') || !to.chars().all(fits) {
        return None;
    }
    match what.to_ascii_lowercase().as_str() {
        "qtv" | "qtvplay" => Some(format!("qtvplay {to}")),
        _ if to.contains('@') => what.is_empty().then(|| format!("qtvplay {to}")),
        "" | "join" | "connect" | "challenge" => Some(format!("join {to}")),
        "observe" | "spectate" => Some(format!("observe {to}")),
        _ => None,
    }
}

/// Three numbers of a place or a direction.
fn three(words: &[String]) -> Option<[f32; 3]> {
    let all: Vec<f32> = words.iter().map_while(|w| w.parse().ok()).collect();
    let good = all.len() == words.len() && all.iter().all(|v| v.abs() <= 65536.0);
    all.try_into().ok().filter(|_| good)
}

impl Client {
    /// Seconds since the program opened.
    pub fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// To the console and to the screen, in the language of the player.
    pub(super) fn tell(&mut self, text: &str) {
        self.shell.console.print(text);
        let text = self.ui.t(text).to_owned();
        self.extra.notice = Some((text, self.now()));
    }

    fn print(&mut self, text: impl AsRef<str>) {
        self.shell.console.print(text.as_ref());
    }

    /// One of [`qwcore::client::commands::PROGRAM`].
    pub(super) fn special(&mut self, words: &[String]) {
        let word = |i: usize| words.get(i).map_or("", String::as_str);
        let rest = words.get(1..).unwrap_or_default().join(" ");
        let name = word(0).to_ascii_lowercase();
        match name.as_str() {
            "edit" => {
                self.shell.play.release_all();
                self.writes = Some(Keys::Console);
            }
            "ignore" | "unignore" => {
                let number = word(1);
                let slot = self.game.as_ref().and_then(|g| {
                    let mut all = g.parser().players.iter();
                    let p = all.find(|p| p.userid.to_string() == number)?;
                    let who = readable(info::get(&p.userinfo, b"name"));
                    (!who.is_empty()).then_some(who)
                });
                match slot {
                    // a name of digits alone would come back here for ever
                    Some(who) if who.bytes().all(|b| b.is_ascii_digit()) => {
                        self.shell.chat.players.insert(who);
                    }
                    Some(who) => self.shell.add(&format!("{name} \"{who}\"")),
                    None => self.print(format!("{name}: there is no player {number}")),
                }
            }
            _ if name.starts_with("cfg_") => self.profile_command(words),
            "cam_pos" | "cam_angles" => self.camera(&name, &words[1..]),
            "clipboard" => self.extra.clipboard = Some(rest),
            "connectbr" | "observebr" => {
                if words.len() != 2 {
                    return self.print(format!("usage: {name} HOST[:PORT]"));
                }
                self.extra.by_proxies = true;
                self.join(word(1), name == "observebr");
            }
            "demo_next" | "demo_prev" | "demo_playlist_next" | "demo_playlist_prev" => {
                let step = if name.ends_with("next") { 1 } else { -1 };
                let file = self.demo_file.as_deref().filter(|_| self.game.is_some());
                let Some(file) = file else {
                    return self.print(format!("{name}: during a demo"));
                };
                match demos::beside(file, step) {
                    Some(next) => {
                        self.print(format!("demo: {}", next.display()));
                        self.play_demo(next);
                    }
                    None => self.print(format!("{name}: no other demo in the folder")),
                }
            }
            "dns" => {
                let asked = word(1).to_owned();
                if asked.is_empty() {
                    return self.print("usage: dns NAME");
                }
                self.answer_later(move || match resolve(&asked) {
                    Some(address) => format!("{asked}: {address}"),
                    None => format!("dns: {asked} was not found"),
                });
            }
            "find" | "find_and_follow" => {
                if rest.is_empty() {
                    return self.print(format!("usage: {name} NAME"));
                }
                let favourites = self.shell.config.favourites.iter().cloned().collect();
                match Browser::search(MASTERS.map(str::to_owned).to_vec(), favourites) {
                    Ok(servers) => {
                        self.print(format!("{name}: asking the servers..."));
                        self.extra.sought = Some(Sought {
                            name: rest.to_lowercase(),
                            follow: name != "find",
                            servers,
                        });
                    }
                    Err(e) => self.print(format!("{name}: {e}")),
                }
            }
            "hud_editor" => self.toggle_editor(),
            "hud_fps_min_reset" => self.hud.reset_least(),
            "hud_preset" => self.hud_preset(word(1)),
            "loadloc" => {
                let map = word(1).strip_suffix(".loc").unwrap_or(word(1));
                let file = format!("locs/{map}.loc");
                let known = !map.is_empty() && is_safe(file.as_bytes());
                let file = known.then(|| self.vfs.read(&file)).flatten();
                match file {
                    Some(file) => {
                        let places = qwcore::client::teamplay::read_places(&file);
                        self.print(format!("loadloc: {} places", places.len()));
                        self.shell.team.places = places;
                    }
                    None => self.print("usage: loadloc MAP (qw/locs/MAP.loc)"),
                }
            }
            "match_save" | "match_forcestart" => self.match_command(&name),
            "qwurl" => match link(word(1)) {
                Some(line) => self.shell.add(&line),
                None => self.print("usage: qwurl qw://HOST[:PORT][/join, /observe or /qtv]"),
            },
            "races" | "race_watch" | "race_pick" | "speedjump" => self.jump_command(words),
            "rcon" => {
                let password = self.shell.config.text("rcon_password").to_owned();
                let hashed = self.shell.config.is_on("cl_crypt_rcon");
                match self.game.as_mut().and_then(|g| g.session()) {
                    Some(_) if password.is_empty() => self.print("rcon: set rcon_password first"),
                    Some(session) if !rest.is_empty() => {
                        let time = hashed.then(localtime::unix);
                        session.rcon(&password, &rest, time);
                    }
                    _ => self.print("usage: rcon COMMAND (connected, with rcon_password set)"),
                }
            }
            "rotate" => match word(1).parse::<f32>() {
                Ok(by) if by.is_finite() => {
                    let scripts = self.shell.config.int("allow_scripts") >= 2;
                    let done = self.game.as_mut().is_some_and(|g| scripts && g.turn(by));
                    if !done {
                        self.print("rotate: not without allow_scripts 2, nor where the server forbids it");
                    }
                }
                _ => self.print("usage: rotate DEGREES"),
            },
            "sb_refresh" => self.menu.search_again(),
            "shownick" => match &mut self.game {
                Some(game) => game.command(&words.join(" ")),
                None => self.print("not connected"),
            },
            "showskins" => self.show_skins(),
            "togglespec" => {
                if let Some(game) = &self.game {
                    let watching = game.parser().spectator;
                    self.shell.add(if watching { "join" } else { "observe" });
                }
            }
            "user" => self.show_user(&rest),
            "userinfo" => self.show_userinfo(),
            "vid_gfxinfo" => {
                let [w, h] = self.ui.size.map(|n| (n * self.ui.scale).round());
                let full = self.shell.config.is_on("fullscreen");
                self.print(format!("card      {}, Vulkan", self.extra.gpu));
                let how = if full { "fullscreen" } else { "window" };
                self.print(format!("picture   {w}x{h}, {how}"));
            }
            "vid_displaylist" => {
                for (i, name) in self.extra.screens.clone().iter().enumerate() {
                    self.print(format!("{i}  {name}"));
                }
            }
            "vid_modelist" => {
                for mode in self.extra.modes.clone() {
                    self.print(mode);
                }
            }
            _ => self.print(format!("{name}: not in this version yet")),
        }
    }

    fn answer_later(&mut self, work: impl FnOnce() -> String + Send + 'static) {
        let (send, receive) = channel();
        std::thread::spawn(move || send.send(work()));
        self.extra.later.push(receive);
    }

    fn camera(&mut self, name: &str, given: &[String]) {
        let Some(game) = &mut self.game else {
            return self.print("not connected");
        };
        let place = name == "cam_pos";
        if given.is_empty() {
            let now = game.camera(place).map(|n| number_text(n.into()));
            return self.print(format!("\"{}\"", now.join(" ")));
        }
        let text = match three(given) {
            None => format!("usage: {name} or {name} X Y Z"),
            Some(to) if game.fly_to(place, to) => return,
            Some(_) => format!("{name}: only while watching"),
        };
        self.print(text);
    }

    fn show_skins(&mut self) {
        let Some(game) = &self.game else {
            return self.print("showskins: during a game or a demo");
        };
        let p = game.parser();
        let there = |&i: &usize| !p.players[i].userinfo.is_empty() && !is_spectator(p, i);
        for i in (0..p.players.len()).filter(there) {
            let field = |key: &[u8]| readable(info::get(&p.players[i].userinfo, key));
            let skin = Some(field(b"skin")).filter(|s| !s.is_empty());
            let skin = skin.unwrap_or("base".to_owned());
            let line = format!("{}: {skin}", field(b"name"));
            self.shell.console.print(&line);
        }
    }

    fn show_user(&mut self, who: &str) {
        let found = self.game.as_ref().and_then(|g| {
            let mut all = g.parser().players.iter().filter(|p| !p.userinfo.is_empty());
            all.find(|p| {
                let name = readable(info::get(&p.userinfo, b"name"));
                !who.is_empty() && (p.userid.to_string() == who || name == who)
            })
        });
        let Some(player) = found else {
            return self.print("usage: user NUMBER or NAME (see users)");
        };
        let parts = player.userinfo.split(|&c| c == b'\\').skip(1);
        let parts: Vec<String> = parts.map(readable).collect();
        for pair in parts.chunks(2) {
            let line = pair.join("  ");
            self.shell.console.print(&line);
        }
    }

    fn show_userinfo(&mut self) {
        let c = &self.shell.config;
        let mut all = c.info.clone();
        for name in ["name", "team", "skin", "rate"] {
            all.insert(name.to_owned(), c.text(name).to_owned());
        }
        let [top, bottom] = c.colors("color").unwrap_or_default();
        all.insert("topcolor".to_owned(), top.to_string());
        all.insert("bottomcolor".to_owned(), bottom.to_string());
        for (key, value) in all {
            if !key.eq_ignore_ascii_case("password") {
                self.shell.console.print(&format!("{key}  {value}"));
            }
        }
    }

    /// Once a frame, before the game.
    pub(super) fn keep_up(&mut self) {
        let now = self.now();
        self.shell.now = now;
        self.autosave();
        let Client { shell, extra, .. } = self;
        extra.later.retain(|from| match from.try_recv() {
            Ok(line) => {
                shell.console.print(&line);
                false
            }
            Err(e) => e == std::sync::mpsc::TryRecvError::Empty,
        });
        for act in std::mem::take(&mut self.hud.feed.acts) {
            self.act(act);
        }
        if std::mem::take(&mut self.hud.feed.calls) {
            self.extra.calls = true;
        }
        self.search_player();
        self.settle_link();
        self.match_frame();
        self.tell_status();
        self.ask_nicks(now);
    }

    fn search_player(&mut self) {
        if let Some(sought) = &mut self.extra.sought {
            sought.servers.poll();
            if sought.servers.is_busy() {
                return;
            }
        }
        let Some(sought) = self.extra.sought.take() else {
            // whom we followed may come a little after us
            let Some(name) = self.extra.follow.clone() else {
                return;
            };
            let Some(game) = self.game.as_mut().filter(|g| g.is_shown()) else {
                return;
            };
            if game.watch_name(&name) {
                self.extra.follow = None;
            }
            return;
        };
        let mut found = None;
        for server in sought.servers.servers() {
            for person in &server.status.people {
                if !person.name.to_lowercase().contains(&sought.name) {
                    continue;
                }
                let what = if person.spectator {
                    "watches"
                } else {
                    "plays"
                };
                let line = format!(
                    "{} {what} on {} ({}, {})",
                    person.name, server.status.name, server.address, server.status.map
                );
                self.shell.console.print(&line);
                found.get_or_insert((server.address.to_string(), person.name.clone()));
            }
        }
        match found {
            Some((server, name)) if sought.follow => {
                self.join(&server, true);
                self.extra.follow = Some(name);
            }
            Some(_) => {}
            None => self.print(format!(
                "find: nobody called {} on the servers",
                sought.name
            )),
        }
    }

    /// `cl_c2sdupe`, `cl_delay_packet` and `cl_timeout` count at once.
    fn settle_link(&mut self) {
        let c = &self.shell.config;
        let number = |name| c.int(name).clamp(0, 1000) as u16;
        let copies = number("cl_c2sdupe").min(3) as u8;
        let delay = Delay {
            add: number("cl_delay_packet"),
            to: number("cl_delay_packet_target"),
        };
        let patience = super::patience(c);
        let mut lines = Vec::new();
        if let Some(session) = self.game.as_mut().and_then(|g| g.session()) {
            if self.extra.options != Some((copies, delay)) {
                session.set_copies(copies);
                session.set_delay(delay);
            }
            session.set_patience(patience);
            lines = session.take_route();
            self.extra.options = Some((copies, delay));
        } else {
            self.extra.options = None;
        }
        for line in lines {
            self.print(line);
        }
    }

    /// `cl_chatstatus`: the others see who is writing, in the menu or away.
    fn tell_status(&mut self) {
        let Some(game) = self.game.as_mut().filter(|g| !g.is_demo()) else {
            self.extra.chat.clear();
            return;
        };
        let away = if !self.extra.focused { 2 } else { 0 };
        let busy = i32::from(self.writes.is_some() || self.menu.is_open());
        let state = if self.shell.config.is_on("cl_chatstatus") {
            away | busy
        } else {
            0
        };
        let state = if state == 0 {
            String::new()
        } else {
            state.to_string()
        };
        if state != self.extra.chat && game.is_shown() {
            game.command(&format!("setinfo chat \"{state}\""));
            self.extra.chat = state;
        }
    }

    /// `cl_autoshownick`: asks KTX who is ahead, while it is a teammate's place to be known.
    fn ask_nicks(&mut self, now: f64) {
        let how = self.shell.config.int("cl_autoshownick");
        if how == 0 || now < self.extra.nicks || !self.shell.state.connected {
            return;
        }
        self.extra.nicks = now + 0.5;
        if !self.shell.server_aliases.contains_key("shownick") {
            self.extra.nicks = now + 5.0;
        } else if !self.shell.state.spectator
            && !self.shell.state.standby
            && let Some(game) = self.game.as_mut().filter(|g| g.sees_mate())
        {
            game.command(if how == 1 { "shownick" } else { "shownick 1" });
        }
    }

    /// The keys and the names of what was written before, unless it is a password.
    pub(super) fn read_history(&mut self) {
        let file = self.folder().join(HISTORY);
        if let Ok(text) = std::fs::read_to_string(file) {
            let lines = text.lines().filter(|l| l.len() < 1024).map(str::to_owned);
            self.shell.console.remember(lines);
        }
    }

    /// When the program closes.
    pub fn close(&mut self) {
        if self.shell.config.is_on("cl_savehistory") {
            let secret = |l: &str| {
                let l = l.to_ascii_lowercase();
                l.contains("password") || l.contains("rcon")
            };
            let lines = self.shell.console.history().iter();
            let lines: Vec<&str> = lines.map(String::as_str).filter(|l| !secret(l)).collect();
            if !lines.is_empty() {
                // the next start only has less to remember
                _ = std::fs::write(self.folder().join(HISTORY), lines.join("\n"));
            }
        }
        self.keep_window();
        self.leave();
    }

    /// `cl_confirmquit`: 1 asks always, 2 during a match of ours.
    pub(super) fn ask_quit(&mut self) {
        let match_on = || {
            let game = self.game.as_ref()?;
            let p = game.parser();
            let status = p.serverinfo.get(b"status".as_slice())?;
            Some(!game.is_demo() && !p.spectator && !readable(status).eq_ignore_ascii_case("standby"))
        };
        let ask = match self.shell.config.int("cl_confirmquit") {
            1 => true,
            2 => match_on().unwrap_or(false),
            _ => false,
        };
        if ask && !self.extra.quit_asked {
            self.extra.quit_asked = true;
            self.writes = None;
            if !self.menu.is_open() {
                self.menu.open(Page::Home);
            }
        } else {
            self.quits = true;
        }
    }

    /// `cl_onload`: what the start shows, when no server was asked for.
    pub fn first_page(&mut self) {
        let page = match self.shell.config.text("cl_onload") {
            "browser" => Page::Servers,
            "demos" => Page::Demos,
            "console" => {
                self.writes = Some(Keys::Console);
                Page::Home
            }
            _ => return,
        };
        self.menu.open(page);
    }

    /// For the bar of the window: `cl_window_caption`.
    pub fn caption(&self) -> String {
        let game = self.game.as_ref().filter(|g| g.is_shown());
        let Some(game) = game.filter(|_| self.shell.config.is_on("cl_window_caption")) else {
            return "QWNext (Rust)".to_owned();
        };
        let p = game.parser();
        let there = |&i: &usize| !p.players[i].userinfo.is_empty() && !is_spectator(p, i);
        let players = (0..p.players.len()).filter(there).count();
        let most = p.serverinfo.get(b"maxclients".as_slice());
        let most = most.map_or("?".to_owned(), |m| readable(m));
        format!("{}  {players}/{most} - QWNext", game.map_name())
    }

    /// `addserver`, and the servers page: once more takes it away.
    pub(super) fn add_server(&mut self, name: &str) {
        let at = if name.contains(':') {
            name.to_owned()
        } else {
            format!("{name}:27500")
        };
        if !is_name(&at) || self.shell.config.favourites.len() >= 128 {
            return self.print("usage: addserver HOST[:PORT]");
        }
        if self.shell.config.favourites.insert(at.clone()) {
            self.shell.changed = true;
            self.print(format!("{at} is among the favourites"));
        } else {
            self.print(format!("{at} is a favourite already"));
        }
    }

    pub(super) fn is_quitting(&self) -> bool {
        self.extra.quit_asked
    }

    pub(super) fn answer_quit(&mut self, yes: bool) {
        self.extra.quit_asked = false;
        if yes {
            self.act(Act::Quit);
            self.quits = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_of_the_web() {
        let run = |t: &str| link(t).unwrap_or_default();
        assert_eq!(run("qw://a.b:28501/"), "join a.b:28501");
        assert_eq!(run("QW://a.b:28501/observe"), "observe a.b:28501");
        assert_eq!(run("qw://3@a.b:28000"), "qtvplay 3@a.b:28000");
        for bad in ["qw://", "http://a.b", "qw://a;quit", "qw://-x", "qw://a/quit"] {
            assert_eq!(run(bad), "", "{bad}");
        }
    }

    #[test]
    fn three_numbers() {
        let words = |t: &str| t.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(three(&words("1 -2 3.5")), Some([1.0, -2.0, 3.5]));
        for bad in ["1 2", "1 2 x", "1 2 3 4", "1 2 70000", "nan 1 2"] {
            assert_eq!(three(&words(bad)), None, "{bad}");
        }
    }
}
