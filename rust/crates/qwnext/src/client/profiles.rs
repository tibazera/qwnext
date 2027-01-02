//! The settings under names: `qwnext.cfg` is what the next start reads, and beside it `NAME.cfg` for each profile. `cfg_current`
//! says which of them is in use; saving writes both.

use std::path::{Path, PathBuf};
use std::time::Duration;

use qwcore::client::config::Config;
use qwcore::client::script::from_bytes;

use super::{Client, write_whole};
use crate::menu::Page;

/// Files beside the settings that are no profiles.
const OTHERS: [&str; 3] = ["autoexec", "hud-mine", "qwnext"];
/// The last of `cfg_load`, for whoever forgot to save.
const UNSAVED: &str = "unsaved";
const CURRENT: &str = "cfg_current";
/// Where the window is: no change of the player's.
pub(super) const WINDOW: [&str; 4] = ["vid_xpos", "vid_ypos", "vid_win_width", "vid_win_height"];

/// Fit for the name of a file on any system.
pub fn is_profile(name: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    (1..=40).contains(&name.len()) && name.chars().all(fits)
}

/// Sorted.
pub fn list(config: &Path) -> Vec<String> {
    let folder = config.parent().unwrap_or(Path::new("."));
    let main = config.file_stem().unwrap_or_default().to_string_lossy();
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let names = files.filter_map(|f| {
        let name = f.file_name().to_string_lossy().into_owned();
        let name = name.strip_suffix(".cfg")?.to_owned();
        let fits = is_profile(&name) && !OTHERS.contains(&name.as_str()) && name != main;
        fits.then_some(name)
    });
    let mut names: Vec<String> = names.collect();
    names.sort_unstable();
    names.truncate(500);
    names
}

/// The profile in use; empty: none.
pub fn current(config: &Config) -> &str {
    match config.text(CURRENT) {
        "." => "",
        name => name,
    }
}

fn set_current(config: &mut Config, name: &str) {
    if name.is_empty() {
        config.unset(CURRENT);
    } else {
        config.set(CURRENT, name);
    }
}

/// Some settings alone (a HUD, the keys), and not all of a player.
fn is_part(file: &[u8]) -> bool {
    let text = from_bytes(file);
    !text
        .lines()
        .any(|l| l.starts_with("name ") || l.starts_with("set name "))
}

impl Client {
    fn beside(&self, name: &str) -> PathBuf {
        self.setup.config.with_file_name(format!("{name}.cfg"))
    }

    fn is_free(&mut self, name: &str) -> bool {
        let main = self.setup.config.file_stem().unwrap_or_default();
        if !is_profile(name) || OTHERS.contains(&name) || main.to_string_lossy() == name {
            self.tell("This name is taken by QWNext. Choose another");
            return false;
        }
        if self.beside(name).exists() {
            self.tell("There is already a config with this name");
            return false;
        }
        true
    }

    /// Into the file of the start, and into the profile in use. False: told why not.
    pub(super) fn write_settings(&mut self) -> bool {
        let data = self.shell.config.serialize();
        let name = current(&self.shell.config).to_owned();
        let mut files = vec![self.setup.config.clone()];
        if is_profile(&name) {
            files.push(self.beside(&name));
        }
        for file in files {
            if let Err(e) = write_whole(&file, &data) {
                let line = format!("{}: {e}", file.display());
                self.shell.console.print(&line);
                self.extra.notice = Some((line, self.now()));
                return false;
            }
        }
        self.shell.changed = false;
        self.extra.changed_at = None;
        self.menu.stale();
        true
    }

    /// `cfg_save [NAME]`.
    pub(super) fn save(&mut self, name: &str) {
        let name = name.to_ascii_lowercase();
        if !name.is_empty() {
            if !is_profile(&name) || OTHERS.contains(&name.as_str()) {
                return self.tell("This name is taken by QWNext. Choose another");
            }
            set_current(&mut self.shell.config, &name);
        } else if self.shell.config.text(CURRENT) == "." {
            set_current(&mut self.shell.config, "");
        }
        if self.write_settings() {
            let name = current(&self.shell.config);
            let file = if name.is_empty() {
                self.setup.config.clone()
            } else {
                self.beside(name)
            };
            let line = format!("saved in {}", file.display());
            self.shell.console.print(&line);
        }
    }

    /// Other settings in the place of these. The server learns of what it must.
    fn wear(&mut self, config: Config) {
        let pairs = |c: &Config| {
            let [top, bottom] = c.colors("color").unwrap_or_default();
            let mut all = c.info.clone();
            for name in ["name", "team", "skin", "rate"] {
                all.insert(name.to_owned(), c.text(name).to_owned());
            }
            all.insert("topcolor".to_owned(), top.to_string());
            all.insert("bottomcolor".to_owned(), bottom.to_string());
            all
        };
        let (old, new) = (pairs(&self.shell.config), pairs(&config));
        if let Some(game) = &mut self.game {
            let gone = old.keys().filter(|k| !new.contains_key(*k));
            let gone = gone.map(|k| (k, ""));
            let changed = new.iter().filter(|(k, v)| old.get(*k) != Some(v));
            for (key, value) in changed.map(|(k, v)| (k, v.as_str())).chain(gone) {
                if key != "password" {
                    game.command(&format!("setinfo \"{key}\" \"{value}\""));
                }
            }
        }
        self.shell.config = config;
        self.shell.changes += 1;
        self.shell.play.release_all();
        self.menu.stale();
    }

    fn before_reset(&self) -> PathBuf {
        let mut file = self.setup.config.clone().into_os_string();
        file.push(".before-reset");
        file.into()
    }

    /// `cfg_load NAME`: all of it, or a part over what is in use.
    pub(super) fn load(&mut self, name: &str) {
        let name = name.to_ascii_lowercase();
        if name.is_empty() {
            let line = list(&self.setup.config).join("  ");
            return self.shell.console.print(&format!("settings: {line}"));
        }
        let file = is_profile(&name).then(|| std::fs::read(self.beside(&name)).ok());
        let Some(file) = file.flatten() else {
            return self.tell("There is no config with this name");
        };
        let whole = name != UNSAVED && !is_part(&file);
        let now = self.shell.config.serialize();
        let mut kept = vec![self.before_reset()];
        let stashed = name != UNSAVED && self.shell.changed;
        if stashed {
            kept.push(self.beside(UNSAVED));
        }
        for file in kept {
            if let Err(e) = write_whole(&file, &now) {
                let line = format!("{}: {e}; nothing changed", file.display());
                return self.shell.console.print(&line);
            }
        }
        let before = current(&self.shell.config).to_owned();
        if whole
            && self.shell.config.text(CURRENT).is_empty()
            && let Ok(mine) = std::fs::read(&self.setup.config)
        {
            // the file of the start is about to change, and is under no name yet
            let names = std::iter::once("mine".to_owned());
            let mut names = names.chain((2..1000).map(|n| format!("mine{n}")));
            let first = names.find(|n| !self.beside(n).exists());
            let Some(first) = first.filter(|n| write_whole(&self.beside(n), &mine).is_ok()) else {
                return self.tell("Could not change the file");
            };
            let line = format!("what you had is saved as {first}");
            self.shell.console.print(&line);
        }
        let mut fresh = if whole {
            Config::parse(&file)
        } else {
            let mut fresh = self.shell.config.clone();
            fresh.add(&file);
            fresh
        };
        fresh.set("fullscreen", self.shell.config.text("fullscreen"));
        set_current(&mut fresh, if whole { &name } else { &before });
        self.wear(fresh);
        self.shell.changed = !whole;
        if whole {
            self.write_settings();
        }
        let mut told = format!("{name}: {}", self.ui.t("this config is in use now"));
        if stashed {
            let more = self
                .ui
                .t("Changes you had not saved are kept in \"unsaved\"");
            told = format!("{told}. {more}");
        }
        self.tell(&told);
    }

    /// The commands `cfg_...` but `cfg_save` and `cfg_load`.
    pub(super) fn profile_command(&mut self, words: &[String]) {
        let word = |i: usize| words.get(i).map_or("", String::as_str).to_ascii_lowercase();
        let (one, two) = (word(1), word(2));
        match word(0).as_str() {
            "cfg_new" => {
                if one.is_empty() {
                    self.shell.console.print("usage: cfg_new NAME");
                } else if self.is_free(&one) {
                    self.save(&one);
                }
            }
            "cfg_rename" => {
                let (from, to) = if two.is_empty() {
                    (current(&self.shell.config).to_owned(), one)
                } else {
                    (one, two)
                };
                if !is_profile(&from) || !self.beside(&from).is_file() {
                    return self.tell("There is no config with this name");
                }
                if to != from && self.is_free(&to) {
                    self.move_profile(&from, &self.beside(&to), &to);
                }
            }
            "cfg_delete" => {
                if !is_profile(&one) || !self.beside(&one).is_file() {
                    return self.tell("There is no config with this name");
                }
                // not gone: whoever regrets it finds it there
                let to = self.beside(&one).with_extension("cfg.deleted");
                self.move_profile(&one, &to, ".");
            }
            "cfg_next" => {
                let names = list(&self.setup.config);
                let now = current(&self.shell.config);
                let next = names.iter().position(|n| n == now).map_or(0, |i| i + 1);
                match names.get(next).or(names.first()).cloned() {
                    Some(name) if name != now => self.load(&name),
                    _ => self.tell("There is no other config"),
                }
            }
            "cfg_menu" => {
                self.writes = None;
                self.menu.open(Page::Settings);
                self.menu.show_files();
            }
            "cfg_discard" => match std::fs::read(&self.setup.config) {
                Ok(file) => {
                    let mut fresh = Config::parse(&file);
                    fresh.set("fullscreen", self.shell.config.text("fullscreen"));
                    self.wear(fresh);
                    self.shell.changed = false;
                    self.tell("Back to what your config says");
                }
                Err(_) => self.tell("There is no config with this name"),
            },
            _ => self.reset(one == "undo"),
        }
    }

    /// `now`: what `cfg_current` says after it, if this one was in use.
    fn move_profile(&mut self, from: &str, to: &Path, now: &str) {
        if std::fs::rename(self.beside(from), to).is_err() {
            return self.tell("Could not change the file");
        }
        if current(&self.shell.config) == from {
            set_current(&mut self.shell.config, now);
            // the file of the start must not speak of a profile that is not there
            if let Ok(file) = std::fs::read(&self.setup.config) {
                let mut main = Config::parse(&file);
                set_current(&mut main, now);
                _ = write_whole(&self.setup.config, &main.serialize());
            }
        }
        self.menu.stale();
    }

    fn reset(&mut self, undo: bool) {
        let kept = self.before_reset();
        let fresh = if undo {
            std::fs::read(&kept).ok().map(|f| Config::parse(&f))
        } else {
            let mut fresh = Config::default();
            fresh.set("name", self.shell.config.text("name"));
            Some(fresh)
        };
        let Some(mut fresh) = fresh else {
            return self.tell("There is nothing to undo");
        };
        fresh.set("fullscreen", self.shell.config.text("fullscreen"));
        if !undo && let Err(e) = write_whole(&kept, &self.shell.config.serialize()) {
            let line = format!("{}: {e}; nothing changed", kept.display());
            return self.shell.console.print(&line);
        }
        self.wear(fresh);
        self.shell.changed = true;
        self.tell(if undo {
            "Your settings are back"
        } else {
            "Everything is as it comes. cfg_reset undo brings yours back"
        });
    }

    /// `cfg_autosave`: a moment after the last change.
    pub(super) fn autosave(&mut self) {
        const QUIET: f64 = 1.0;
        if !self.shell.changed || !self.shell.config.is_on("cfg_autosave") {
            self.extra.changed_at = None;
            return;
        }
        let now = self.now();
        match self.extra.changed_at {
            Some((changes, at)) if changes == self.shell.changes => {
                if now - at > QUIET {
                    self.write_settings();
                }
            }
            _ => self.extra.changed_at = Some((self.shell.changes, now)),
        }
    }

    /// Where the window was goes to the file by itself, without the changes that nobody saved.
    pub fn keep_window(&mut self) {
        if self.shell.changed && self.shell.config.is_on("cfg_autosave") {
            self.write_settings();
            return;
        }
        let Ok(file) = std::fs::read(&self.setup.config) else {
            return;
        };
        let mut main = Config::parse(&file);
        let now = &self.shell.config;
        let differ = |c: &Config| WINDOW.iter().any(|n| c.text(n) != now.text(n));
        if differ(&main) {
            for name in WINDOW {
                main.set(name, now.text(name));
            }
            // without it the next start only finds the window elsewhere
            _ = write_whole(&self.setup.config, &main.serialize());
        }
    }
}

/// The settings as they were when the program opened, once a day at most: a bad evening does not replace the good copy.
pub(super) fn back_up(config: &Path) {
    const DAY: Duration = Duration::from_secs(24 * 3600);
    let mut copy = config.to_owned().into_os_string();
    copy.push(".bak");
    let old = std::fs::metadata(&copy).and_then(|m| m.modified());
    let old = old.ok().and_then(|at| at.elapsed().ok());
    let size = std::fs::metadata(config).map_or(0, |m| m.len());
    if size > 0
        && old.is_none_or(|age| age > DAY)
        && let Ok(data) = std::fs::read(config)
    {
        _ = std::fs::write(copy, data); // a copy more, not needed to play
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_profiles() {
        assert!(is_profile("duel-4k_2"));
        for bad in ["", "a b", "../x", "a.b", "c:x", &"x".repeat(41)] {
            assert!(!is_profile(bad), "{bad}");
        }
        assert!(is_part(b"set hud_clock_show \"1\"\n"));
        assert!(!is_part(b"// x\nname felix\n"));
    }

    #[test]
    fn the_list_beside_the_settings() {
        let folder = std::env::temp_dir().join(format!("qwnext-cfgs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in [
            "qwnext.cfg",
            "b.cfg",
            "a.cfg",
            "autoexec.cfg",
            "c.cfg.deleted",
            "x.txt",
        ] {
            std::fs::write(folder.join(name), b"name x\n").unwrap();
        }
        assert_eq!(list(&folder.join("qwnext.cfg")), ["a", "b"]);
        back_up(&folder.join("qwnext.cfg"));
        assert!(folder.join("qwnext.cfg.bak").is_file());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
