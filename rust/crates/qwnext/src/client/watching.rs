//! The commands of one who watches: QTV, whose eyes to see through, and the moments of a recording.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use qwcore::client::director::{Director, watched};
use qwcore::demo::moments::{Moments, What, find};
use qwcore::demo::{DemoPlayer, Error};
use qwcore::net::qtv::{self, Address, Stream};
use qwcore::proto::info;
use qwcore::proto::text::readable;

use super::{Client, Joining, Keys};
use crate::game::{Game, Source};
use crate::hud::name_of;
use crate::menu::Page;

/// How often a game that was playing is asked for again.
const TRIES: u32 = 3;
/// After this long the count of them begins anew.
const GOOD_TIME: f64 = 30.0;
/// Between two looks of the director.
const LOOK: Duration = Duration::from_millis(250);
/// A death is seen for this long before the view goes to who did it.
const MOURN: f64 = 1.0;
/// A jump ends this long before the moment.
const BEFORE: f64 = 3.0;

/// The search for the moments of a recording, in a thread of its own.
struct Search {
    stop: Arc<AtomicBool>,
    work: JoinHandle<Option<Moments>>,
}

#[derive(Default)]
pub(super) struct Watching {
    /// The last QTV that was asked, for `qtvreconnect`.
    qtv: Option<Address>,
    /// Typed in this run of the program. They are never written down.
    passwords: BTreeMap<Address, String>,
    /// The last one refused us for the password.
    locked: Arc<AtomicBool>,
    tries: u32,
    pub auto: bool,
    director: Director,
    looked: Option<Instant>,
    /// The last death that the view went on from.
    mourned: f64,
    /// The recording that plays.
    pub file: Option<PathBuf>,
    search: Option<Search>,
    pub moments: Option<Moments>,
}

impl Watching {
    /// The game ended, or another begins.
    pub fn left(&mut self) {
        if let Some(search) = self.search.take() {
            search.stop.store(true, Ordering::Relaxed);
        }
        self.file = None;
        self.moments = None;
        self.mourned = 0.0;
        self.director = Director::default();
    }

    /// The game is here.
    pub fn begins(&mut self) {
        let Some(file) = self.file.clone() else {
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let told = stop.clone();
        let work = std::thread::spawn(move || {
            let mut demo = DemoPlayer::open_file(&file).ok()?;
            find(&mut demo, &told)
        });
        self.search = Some(Search { stop, work });
    }

    fn poll(&mut self) {
        if let Some(search) = self.search.take_if(|s| s.work.is_finished()) {
            self.moments = search.work.join().ok().flatten();
        }
    }
}

/// `HOST:PORT` of a server, without anything that a command could hide in.
fn is_server(text: &str) -> bool {
    !text.contains('@') && Address::parse(text).is_some()
}

impl Client {
    /// `qtvplay`, `qtvreconnect`, `qtvusers`, `broadcast`.
    pub(super) fn qtv(&mut self, words: &[String]) {
        let word = |i: usize| words.get(i).map_or("", String::as_str);
        let address = Address::parse(word(1));
        match (word(0).to_ascii_lowercase().as_str(), address) {
            ("qtvplay", Some(address)) => {
                if words.len() > 2 {
                    let password = words[2..].join(" ");
                    self.watching.passwords.insert(address.clone(), password);
                }
                self.watching.tries = 0;
                self.watch_qtv(address);
            }
            ("broadcast", Some(address)) => {
                self.watching.auto = true;
                self.watching.tries = 0;
                if is_server(word(1)) {
                    self.join(word(1), true);
                } else {
                    self.watch_qtv(address);
                }
            }
            ("qtvplay", None) => self
                .shell
                .console
                .print("usage: qtvplay [STREAM@]HOST[:PORT] [PASSWORD]"),
            ("broadcast", None) => self
                .shell
                .console
                .print("usage: broadcast HOST:PORT or STREAM@HOST:PORT"),
            ("qtvreconnect", _) => match self.watching.qtv.clone() {
                Some(address) => {
                    self.watching.tries = 0;
                    self.watch_qtv(address);
                }
                None => self.shell.console.print("no QTV yet"),
            },
            _ => self.list_viewers(),
        }
    }

    fn list_viewers(&mut self) {
        let users = self.game.as_ref().map(|g| &g.parser().qtv_users);
        let users: Vec<String> = users
            .into_iter()
            .flat_map(|u| u.values())
            .map(|name| readable(name))
            .collect();
        for name in &users {
            self.shell.console.print(name);
        }
        let line = format!("{} watching over QTV", users.len());
        self.shell.console.print(&line);
    }

    fn watch_qtv(&mut self, address: Address) {
        self.leave();
        self.error.clear();
        self.shell.console.print(&format!("asking {address}"));
        self.watching.qtv = Some(address.clone());
        let config = &self.shell.config;
        let name = config.text("name").to_owned();
        let password = self.watching.passwords.get(&address).cloned();
        let password = password.unwrap_or_default();
        let buffer = f64::from(config.number("qtv_buffertime"));
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let locked = Arc::new(AtomicBool::new(false));
        self.watching.locked = locked.clone();
        let rest = Duration::from_secs(self.watching.tries.into());
        self.joining = Some(Joining {
            local: false,
            server: address.to_string(),
            watch: true,
            cancel,
            work: std::thread::spawn(move || {
                // one that let us go is not asked again at once
                std::thread::sleep(rest);
                let stream = Stream::connect(&address, &name, &password, &stop);
                let stream = stream.map_err(|e| {
                    locked.store(e.is_locked(), Ordering::Relaxed);
                    e.to_string()
                })?;
                let demo = DemoPlayer::live(stream, buffer);
                Ok((Source::Demo(Box::new(demo)), None))
            }),
        });
    }

    /// A game of a QTV that was playing and is lost is asked for again. False: there is nothing more to try.
    pub(super) fn regains(&mut self, why: &crate::Failure) -> bool {
        let lost = matches!(
            why.downcast_ref::<Error>(),
            Some(Error::Qtv(qtv::Error::Closed | qtv::Error::Silent))
        );
        let demo = self.game.as_mut().and_then(Game::demo);
        let Some(address) = demo.as_ref().and_then(|d| d.address()).cloned() else {
            return false;
        };
        if demo.is_some_and(|d| d.time() > GOOD_TIME) {
            self.watching.tries = 0;
        }
        self.shell.console.print(&why.to_string());
        lost && self.tries_again(address)
    }

    fn tries_again(&mut self, address: Address) -> bool {
        if self.watching.tries >= TRIES {
            return false;
        }
        self.watching.tries += 1;
        self.watch_qtv(address);
        true
    }

    /// A game could not be joined. True: it was one of a QTV, and what there is to do was done.
    pub(super) fn refused(&mut self, server: &str, why: &str) -> bool {
        let qtv = self.watching.qtv.clone();
        let Some(address) = qtv.filter(|a| a.to_string() == server) else {
            return false;
        };
        let locked = self.watching.locked.load(Ordering::Relaxed);
        if !locked && self.watching.tries > 0 && self.tries_again(address) {
            return true;
        }
        self.failed(format!("{server}: {why}"));
        self.menu.open(Page::Broadcast);
        if locked {
            let console = &mut self.shell.console;
            console.print("type the password after the address");
            console.write(&format!("qtvplay {server} "));
            self.writes = Some(Keys::Console);
        }
        true
    }

    /// What is said on a QTV goes to the proxy. False: we are on no QTV.
    pub(super) fn tell_qtv(&mut self, line: &str) -> bool {
        let demo = self.game.as_mut().and_then(Game::demo);
        let Some(demo) = demo.filter(|d| d.is_live()) else {
            return false;
        };
        let (name, text) = line.split_once(' ').unwrap_or((line, ""));
        match name {
            "say" | "say_game" => {
                let text = text.strip_prefix('"').unwrap_or(text);
                let text = text.strip_suffix('"').unwrap_or(text);
                if !text.trim().is_empty() {
                    demo.say(name, text);
                }
            }
            _ => {
                let line = format!("{name}: only on a server, this is a QTV");
                self.shell.console.print(&line);
            }
        }
        true
    }

    /// The numbers choose a player while watching: weapons are of no use there. False: the key has another use.
    pub(super) fn camera_key(&mut self, name: &str) -> bool {
        let watches = self.game.as_ref().is_some_and(Game::is_watching);
        let line = self.shell.config.bind(name).unwrap_or_default();
        let weapon = ["", "impulse", "weapon", "+fire"];
        let free = weapon.contains(&line.split(' ').next().unwrap_or_default());
        let camera = watches && free && matches!(name.as_bytes(), [b'1'..=b'9']);
        if camera {
            self.shell.add(&format!("viewer_cam {name}"));
        }
        camera
    }

    /// `track`, `trackteam`, `trackkiller`, `autotrack`, `viewer_cam`.
    pub(super) fn track(&mut self, words: &[String]) {
        let word = |i: usize| words.get(i).map_or("", String::as_str);
        let name = word(0).to_ascii_lowercase();
        if name == "autotrack" {
            self.watching.auto = match word(1) {
                "" => !self.watching.auto,
                value => value != "0",
            };
            self.watching.looked = None;
            return;
        }
        let Some(game) = self.game.as_mut().filter(|g| g.is_watching()) else {
            let line = format!("{name}: only while watching");
            return self.shell.console.print(&line);
        };
        self.watching.auto = false;
        let p = game.parser();
        let eyes = game.followed();
        let whom = match name.as_str() {
            "viewer_cam" => {
                let number = word(1).parse::<usize>().unwrap_or(0);
                let all = watched(p, eyes);
                let one = number.checked_sub(1).and_then(|n| all.get(n));
                one.map(|w| w.slot)
            }
            "trackteam" => {
                let team = |slot: usize| {
                    let team = info::get(&p.players[slot].userinfo, b"team");
                    readable(team).to_lowercase()
                };
                let wanted = match (word(1), eyes) {
                    ("", Some(eyes)) => team(eyes),
                    (typed, _) => typed.to_lowercase(),
                };
                let all = watched(p, eyes).into_iter().map(|w| w.slot);
                let mut all: Vec<_> = all.filter(|&slot| team(slot) == wanted).collect();
                all.sort_unstable();
                let next = all.iter().find(|&&slot| Some(slot) > eyes);
                next.or(all.first()).copied()
            }
            "trackkiller" => {
                let me = eyes.map(|slot| name_of(p, slot)).unwrap_or_default();
                let killer = self.hud.killer_of(&me).map(|(_, killer)| killer);
                let mut all = 0..p.players.len();
                all.find(|&i| killer.is_some_and(|k| name_of(p, i) == k))
            }
            _ => return game.watch(word(1)),
        };
        match whom {
            Some(slot) => game.follow(slot),
            None => {
                let line = format!("{name}: no such player");
                self.shell.console.print(&line);
            }
        }
    }

    /// Once a frame: the director, the way to who killed the watched player, and the search for the moments.
    pub(super) fn watch(&mut self, attack: bool) {
        self.watching.poll();
        let Some(game) = self.game.as_mut().filter(|g| g.is_watching()) else {
            return;
        };
        if game.demo().is_some_and(|d| d.is_paused()) {
            return;
        }
        if attack {
            self.watching.auto = false; // the next player was asked for
        }
        let p = game.parser();
        let now = game.now();
        let eyes = game.followed();
        if self.watching.auto {
            let looked = self.watching.looked;
            if looked.is_some_and(|at| at.elapsed() < LOOK) {
                return;
            }
            self.watching.looked = Some(Instant::now());
            let all = watched(p, eyes);
            let whom = self.watching.director.pick(now, eyes, &all);
            if let Some(slot) = whom.filter(|_| whom != eyes) {
                game.follow(slot);
            }
        } else if self.shell.config.is_on("cl_track_killer")
            && let Some(eyes) = eyes
        {
            let killer = self.hud.killer_of(&name_of(p, eyes));
            if let Some((at, killer)) = killer
                && at != self.watching.mourned
                && (MOURN..MOURN * 3.0).contains(&(now - at))
            {
                self.watching.mourned = at;
                let killer = killer.to_owned();
                game.watch(&killer);
            }
        }
    }

    /// `demo_jump_moment`, `_kill`, `_mark` (`[back|NUMBER]`) and `_end`.
    pub(super) fn jump(&mut self, words: &[String]) -> Result<(), String> {
        let word = |i: usize| words.get(i).map_or("", String::as_str);
        let game = self.game.as_mut().ok_or("no recording is playing")?;
        let me = game.followed().map(|slot| name_of(game.parser(), slot));
        let demo = game.demo().ok_or("no recording is playing")?;
        let (now, whole) = (demo.time(), demo.duration());
        let kind = word(0).to_ascii_lowercase();
        if kind == "demo_jump_end" {
            return demo.seek((whole - 2.0).max(now)).map_err(|e| e.to_string());
        }
        let all = self.watching.moments.as_ref();
        let all = all.ok_or("still reading the recording, try again")?;
        let number = word(1).parse::<usize>().ok();
        let stops: Vec<(f64, &str)> = match kind.as_str() {
            "demo_jump_kill" => {
                let killer = |o: &'_ qwcore::demo::moments::Death| {
                    let own = Some(&o.how.killer) == me.as_ref();
                    number.is_some() || own && !o.how.suicide && !o.how.teamkill
                };
                let all = all.deaths.iter().filter(|d| killer(d));
                all.map(|d| match d.how.killer.as_str() {
                    "" => (d.time, d.how.victim.as_str()),
                    killer => (d.time, killer),
                })
                .collect()
            }
            kind => {
                let all = all.moments.iter();
                let marks = |m: &&_| kind != "demo_jump_mark" || is_mark(m);
                all.filter(marks)
                    .map(|m| (m.time, m.who.as_str()))
                    .collect()
            }
        };
        let back = word(1).eq_ignore_ascii_case("back");
        let to = pick_stop(&stops, now, back, number);
        let (time, who) = to.ok_or(if back {
            "nothing before this"
        } else {
            "nothing more"
        })?;
        let who = who.to_owned();
        demo.seek((time - BEFORE).max(0.0))
            .map_err(|e| e.to_string())?;
        if !who.is_empty() {
            self.watching.auto = false;
            game.watch(&who);
        }
        Ok(())
    }
}

fn is_mark(m: &qwcore::demo::moments::Moment) -> bool {
    m.what == What::Mark
}

/// The next stop after `now`, the last one before it, or the one of that number.
fn pick_stop<'a>(
    stops: &[(f64, &'a str)],
    now: f64,
    back: bool,
    number: Option<usize>,
) -> Option<(f64, &'a str)> {
    if let Some(number) = number {
        return stops.get(number).copied();
    }
    let at = |time: f64| (time - BEFORE).max(0.0);
    if back {
        let mut all = stops.iter().rev();
        all.find(|s| at(s.0) < now - 2.0).copied()
    } else {
        stops.iter().find(|s| at(s.0) > now + 0.5).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops() {
        let all = [(1.0, "a"), (10.0, "b"), (20.0, "c")];
        assert_eq!(pick_stop(&all, 0.0, false, None), Some(all[1]));
        // where the jump to it ended: on to the next
        assert_eq!(pick_stop(&all, 7.0, false, None), Some(all[2]));
        assert_eq!(pick_stop(&all, 17.0, true, None), Some(all[1]));
        assert_eq!(pick_stop(&all, 17.0, false, None), None);
        assert_eq!(pick_stop(&all, 0.0, true, None), None);
        assert_eq!(pick_stop(&all, 0.0, false, Some(2)), Some(all[2]));
        assert_eq!(pick_stop(&all, 0.0, false, Some(9)), None);
    }

    #[test]
    fn servers_and_streams() {
        assert!(is_server("host:27500") && !is_server("1@host:28000"));
        assert!(!is_server("host;quit"));
    }
}
