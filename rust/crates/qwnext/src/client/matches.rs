//! The match tools of ezQuake: a match (`status` of KTX) is recorded, photographed and logged by itself.

use std::path::{Path, PathBuf};

use qwcore::client::matchname::{match_name, safe_relative};
use qwcore::client::scene::is_spectator;
use qwcore::proto::text::readable;

use super::Client;
use crate::localtime;

/// The scoreboard at the end is in the recording.
const AFTER: f64 = 4.0;

#[derive(Default)]
pub struct MatchTools {
    standby: bool,
    over: bool,
    running: bool,
    /// Our recording, which nobody asked for.
    own: bool,
    /// Recorded, and not kept yet.
    ready: bool,
    force: bool,
    map: u32,
    start: f64,
    end: Option<f64>,
    name: String,
}

/// The first free `NAME_000.ENDING`; its folder is made.
fn free_file(folder: &Path, name: &str, ending: &str) -> Option<PathBuf> {
    let place = |n: u32| folder.join(format!("{name}_{n:03}.{ending}"));
    std::fs::create_dir_all(place(0).parent()?).ok()?;
    (0..1000).map(place).find(|f| !f.exists())
}

impl Client {
    /// A folder of the settings, never out of the folder of the game.
    pub(super) fn game_folder(&self, setting: &str, usual: &str) -> PathBuf {
        let own = safe_relative(self.shell.config.text(setting));
        self.setup
            .base
            .join(if own.is_empty() { usual } else { own.as_str() })
    }

    fn temporary(&self) -> PathBuf {
        self.game_folder("demo_dir", "qwnext/demos")
            .join("temp/_!_temp_!_.qwd")
    }

    pub(super) fn picture_ending(&self) -> &'static str {
        let format = self.shell.config.text("sshot_format").to_ascii_lowercase();
        match format.as_str() {
            "jpg" | "jpeg" => "jpg",
            "tga" => "tga",
            _ => "png",
        }
    }

    /// Where the next screenshot goes; `None`: not a fit name.
    pub(super) fn picture_file(&self, name: &str) -> Option<PathBuf> {
        let c = &self.shell.config;
        let folder = self.game_folder("sshot_dir", "qwnext/screenshots");
        let ending = self.picture_ending();
        if !name.is_empty() {
            let bad = |c: char| "/\\:.*?\"<>|".contains(c) || c.is_control();
            let file = folder.join(format!("{name}.{ending}"));
            return (!name.contains(bad)).then_some(file);
        }
        let map = self.game.as_ref().map(|g| g.map_name());
        let map = map.filter(|m| c.is_on("sshot_autoname") && !m.is_empty());
        let map = map.map_or(String::new(), |m| safe_relative(&m).replace('/', "_") + "_");
        let [y, mo, d, h, mi, s] = localtime::now();
        let name = format!("{map}{y:04}{mo:02}{d:02}_{h:02}{mi:02}{s:02}");
        free_file(&folder, &name, ending)
    }

    pub(super) fn match_command(&mut self, name: &str) {
        let tools = &mut self.extra.tools;
        let text = if name == "match_forcestart" {
            tools.force = self.shell.state.connected;
            if tools.force {
                return;
            }
            "match_forcestart: only while connected to a server"
        } else if tools.ready {
            return self.keep_match();
        } else if tools.own {
            "match_save: the match is still being recorded"
        } else {
            "match_save: nothing to save"
        };
        self.shell.console.print(text);
    }

    fn keep_match(&mut self) {
        self.extra.tools.ready = false;
        let folder = self.game_folder("demo_dir", "qwnext/demos");
        let name = self.extra.tools.name.clone();
        let to = free_file(&folder, &name, "qwd");
        let moved = to.filter(|to| std::fs::rename(self.temporary(), to).is_ok());
        let line = match moved {
            Some(to) => format!("match demo saved: {}", to.display()),
            None => format!("match demo: could not save {name}"),
        };
        self.shell.console.print(&line);
        self.menu.stale();
    }

    fn end_match(&mut self, cancelled: bool) {
        let now = self.now();
        let c = &self.shell.config;
        let least = f64::from(c.number("match_auto_minlength"));
        let mode = c.int("match_auto_record");
        let keep = !cancelled || now - self.extra.tools.start > least;
        self.extra.tools.running = false;
        self.extra.tools.end = None;
        if std::mem::take(&mut self.extra.tools.own) {
            if let Some(session) = self.game.as_mut().and_then(|g| g.session())
                && session.is_recording()
                && let Err(e) = session.stop_record()
            {
                self.shell.console.print(&format!("match demo: {e}"));
            }
            self.extra.tools.ready = true;
        }
        if self.extra.tools.ready {
            if mode == 2 && keep {
                self.keep_match();
            } else if mode == 1 {
                let line = "match demo recorded: match_save keeps it";
                self.shell.console.print(line);
            }
        }
        if let Some(log) = self.shell.console.log.take() {
            let folder = self.game_folder("log_dir", "qwnext/logs");
            let file = free_file(&folder, &self.extra.tools.name, "log").filter(|_| keep);
            if let Some(file) = file
                && let Err(e) = std::fs::write(&file, log)
            {
                let line = format!("{}: {e}", file.display());
                self.shell.console.print(&line);
            }
        }
    }

    /// Once a frame.
    pub(super) fn match_frame(&mut self) {
        let now = self.now();
        let map = self.game.as_mut().and_then(|g| g.session());
        let map = map.filter(|s| s.is_active()).map(|s| s.map_changes());
        let tools = &self.extra.tools;
        if (tools.running || tools.end.is_some()) && map != Some(tools.map) {
            self.end_match(tools.end.is_none());
        }
        if self.extra.tools.end.is_some_and(|end| now > end) {
            self.end_match(false);
        }
        let (Some(map), Some(game)) = (map, &self.game) else {
            self.extra.tools.standby = false;
            self.extra.tools.over = false;
            return;
        };
        self.extra.tools.map = map;
        let p = game.parser();
        let status = p.serverinfo.get(b"status".as_slice());
        let status = status.map_or(String::new(), |s| readable(s).to_ascii_lowercase());
        let standby = status == "standby" || status == "countdown";
        let over = p.intermission;
        let c = &self.shell.config;
        let ours = !p.spectator || c.is_on("match_auto_spectating");
        let begins = self.extra.tools.standby && !standby && !over && ours;
        let ends = over && !self.extra.tools.over;
        if begins || ends || self.extra.tools.force {
            let name = match_name(p, &game.map_name(), localtime::now(), c).1;
            let others = (0..p.players.len()).any(|i| {
                i != p.playernum && !p.players[i].userinfo.is_empty() && !is_spectator(p, i)
            });
            let picture = ends && ours && others && c.is_on("match_auto_sshot");
            if begins || std::mem::take(&mut self.extra.tools.force) {
                self.begin_match(name, now);
            } else {
                if self.extra.tools.running {
                    self.extra.tools.running = false;
                    self.extra.tools.end = Some(now + AFTER);
                } else {
                    self.extra.tools.name = name;
                }
                if picture {
                    let folder = self.game_folder("sshot_dir", "qwnext/screenshots");
                    let ending = self.picture_ending();
                    self.screenshot = free_file(&folder, &self.extra.tools.name, ending);
                }
            }
        } else if self.extra.tools.running && !self.extra.tools.standby && standby {
            self.end_match(true);
        }
        self.shell.state.standby = standby;
        self.extra.tools.standby = standby;
        self.extra.tools.over = over;
    }

    fn begin_match(&mut self, name: String, now: f64) {
        if self.extra.tools.running || self.extra.tools.end.is_some() {
            self.end_match(self.extra.tools.end.is_none());
        }
        self.extra.tools.name = name;
        self.extra.tools.running = true;
        self.extra.tools.ready = false;
        self.extra.tools.start = now;
        self.extra.calls = true;
        if self.shell.config.is_on("match_auto_record") {
            let file = self.temporary();
            let session = self.game.as_mut().and_then(|g| g.session());
            let line = match session {
                Some(session) if !session.is_recording() => {
                    _ = file.parent().map(std::fs::create_dir_all);
                    _ = std::fs::remove_file(&file); // of the match before
                    match session.record(&file) {
                        Ok(()) => {
                            self.extra.tools.own = true;
                            "recording this match".to_owned()
                        }
                        Err(e) => format!("match demo: {}: {e}", file.display()),
                    }
                }
                _ => "match demo: skipped, already recording".to_owned(),
            };
            self.shell.console.print(&line);
        }
        if self.shell.config.is_on("match_auto_logconsole") {
            self.shell.console.log = Some(String::new());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_free_name() {
        let folder = std::env::temp_dir().join(format!("qwnext-match-{}", std::process::id()));
        let first = free_file(&folder, "duel/a_vs_b", "qwd").unwrap();
        assert!(first.ends_with("duel/a_vs_b_000.qwd"));
        std::fs::write(first, b"x").unwrap();
        let next = free_file(&folder, "duel/a_vs_b", "qwd").unwrap();
        assert!(next.ends_with("a_vs_b_001.qwd"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
