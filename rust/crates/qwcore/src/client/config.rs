//! The settings, keys and scripts of the player, and the file that keeps them: that of the C++ client, line by line.

use std::collections::{BTreeMap, BTreeSet};

use super::defaults::{SETTINGS, VARIABLES};
use super::script::{from_bytes, leading, to_bytes};

/// More than any config has; a file cannot fill the memory.
const MOST: usize = 4096;
const LONGEST: usize = 4096;

/// What a key does until the player gives it something else.
pub const DEFAULT_BINDS: [(&str, &str); 19] = [
    ("w", "+forward"),
    ("s", "+back"),
    ("a", "+moveleft"),
    ("d", "+moveright"),
    ("space", "+jump"),
    ("mouse1", "+attack"),
    ("1", "impulse 1"),
    ("2", "impulse 2"),
    ("3", "impulse 3"),
    ("4", "impulse 4"),
    ("5", "impulse 5"),
    ("6", "impulse 6"),
    ("7", "impulse 7"),
    ("8", "impulse 8"),
    ("mwheelup", "impulse 10"),
    ("mwheeldown", "impulse 12"),
    ("t", "messagemode"),
    ("y", "messagemode2"),
    ("tab", "+showscores"),
];

const KEYS: [&str; 57] = [
    "tab",
    "enter",
    "escape",
    "space",
    "backspace",
    "uparrow",
    "downarrow",
    "leftarrow",
    "rightarrow",
    "alt",
    "ctrl",
    "shift",
    "ins",
    "del",
    "pgdn",
    "pgup",
    "home",
    "end",
    "pause",
    "capslock",
    "kp_home",
    "kp_uparrow",
    "kp_pgup",
    "kp_leftarrow",
    "kp_5",
    "kp_rightarrow",
    "kp_end",
    "kp_downarrow",
    "kp_pgdn",
    "kp_enter",
    "kp_ins",
    "kp_del",
    "kp_slash",
    "kp_minus",
    "kp_plus",
    "kp_star",
    "mouse1",
    "mouse2",
    "mouse3",
    "mouse4",
    "mouse5",
    "mwheelup",
    "mwheeldown",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "semicolon",
    "backquote",
];

/// Quake's name of a key, in small letters; `None` if there is no such key.
pub fn key_name(name: &str) -> Option<String> {
    let name = name.to_ascii_lowercase();
    // the console and the file give these a meaning
    let single = matches!(name.as_bytes(), [c @ b'!'..=b'~'] if !b"\";`".contains(c));
    (single || KEYS.contains(&name.as_str())).then_some(name)
}

/// Fit for the name of a variable or an alias.
pub fn is_name(name: &str) -> bool {
    let bad = |c: char| c <= ' ' || c == '"' || c == ';';
    (1..=63).contains(&name.len()) && !name.contains(bad)
}

/// Fit for the text of one.
pub fn is_text(text: &str) -> bool {
    text.len() <= LONGEST && !text.contains(['"', '\r', '\n'])
}

fn default(name: &str) -> Option<&'static str> {
    let known = VARIABLES.binary_search_by_key(&name, |(n, _)| n);
    let known = known.ok().map(|at| VARIABLES[at].1);
    known.or_else(|| Some(SETTINGS.iter().find(|(n, _)| *n == name)?.1))
}

fn is_setting(name: &str) -> bool {
    SETTINGS.iter().any(|(n, _)| *n == name)
}

/// All names are in small letters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    /// Those that differ from the default, and those that only the player knows.
    vars: BTreeMap<String, String>,
    pub aliases: BTreeMap<String, String>,
    pub binds: BTreeMap<String, String>,
    /// More pairs of the userinfo.
    pub info: BTreeMap<String, String>,
    pub favourites: BTreeSet<String>,
    /// Lines for what this client does not have yet: they go back to the file as they came.
    kept: Vec<String>,
}

impl Config {
    pub fn parse(file: &[u8]) -> Config {
        let mut out = Config::default();
        for line in from_bytes(file).lines() {
            out.read(line.trim_end_matches('\r'));
        }
        out
    }

    fn read(&mut self, line: &str) {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        let name_and_text = || {
            let (name, text) = value.split_once(' ').unwrap_or((value, ""));
            let inner = text.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
            (name.to_ascii_lowercase(), inner.unwrap_or(text).to_owned())
        };
        let put = |to: &mut BTreeMap<String, String>, (name, text): (String, String)| {
            if is_name(&name) && text.len() <= LONGEST && to.len() < MOST {
                to.insert(name, text);
            }
        };
        match key {
            "" => {}
            _ if key.starts_with("//") => {}
            "set" | "seta" => {
                let (name, text) = name_and_text();
                if is_name(&name) && self.vars.len() < MOST {
                    self.put(&name, &text);
                }
            }
            "alias" => put(&mut self.aliases, name_and_text()),
            "setinfo" => put(&mut self.info, name_and_text()),
            "bind" => {
                let (name, line) = value.split_once(' ').unwrap_or((value, ""));
                if let Some(name) = key_name(name) {
                    self.binds.insert(name, line.trim_start().to_owned());
                }
            }
            "fav_server" if self.favourites.len() < 128 && is_name(value) => {
                self.favourites.insert(value.to_owned());
            }
            "model_art" | "weapon_skin" | "msg_trigger" if self.kept.len() < MOST => {
                self.kept.push(line.to_owned());
            }
            _ if default(key).is_some() => {
                let inner = value.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
                self.put(key, inner.unwrap_or(value));
            }
            _ => {}
        }
    }

    fn put(&mut self, name: &str, value: &str) {
        if value.len() > LONGEST {
            return;
        }
        if default(name) == Some(value) {
            self.vars.remove(name);
        } else {
            self.vars.insert(name.to_owned(), value.to_owned());
        }
    }

    /// False: not a name or a value that a file can hold.
    pub fn set(&mut self, name: &str, value: &str) -> bool {
        let good = is_name(name) && is_text(value);
        if good {
            self.put(&name.to_ascii_lowercase(), value);
        }
        good
    }

    /// Back to its default, or away.
    pub fn unset(&mut self, name: &str) {
        self.vars.remove(name);
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        let own = self.vars.get(name).map(String::as_str);
        own.or_else(|| default(name))
    }

    /// Empty for a name that nobody knows.
    pub fn text(&self, name: &str) -> &str {
        self.get(name).unwrap_or("")
    }

    pub fn number(&self, name: &str) -> f32 {
        leading(self.text(name)) as f32
    }

    pub fn int(&self, name: &str) -> i32 {
        self.number(name) as i32
    }

    pub fn is_on(&self, name: &str) -> bool {
        self.number(name) != 0.0
    }

    /// The shirt and the trousers of a `TOP BOTTOM` or `BOTH`; `None` for `off` and what is no colour.
    pub fn colors(&self, name: &str) -> Option<[u8; 2]> {
        let mut parts = self.text(name).split_whitespace().map(str::parse::<u8>);
        let top = parts.next()?.ok()?;
        let bottom = parts.next().map_or(Some(top), Result::ok)?;
        (top <= 34 && bottom <= 34).then_some([top, bottom])
    }

    /// `R G B`; `None` for `off` and what is no colour.
    pub fn rgb(&self, name: &str) -> Option<[u8; 3]> {
        let parts = self.text(name).split_whitespace().map(str::parse::<u8>);
        let parts: Vec<u8> = parts.collect::<Result<_, _>>().ok()?;
        parts.try_into().ok()
    }

    /// The line of a key: the player's own, else the one of the start, unless the player gave that to another key.
    pub fn bind(&self, key: &str) -> Option<&str> {
        if let Some(own) = self.binds.get(key) {
            return Some(own);
        }
        let usual = DEFAULT_BINDS.iter().find(|(k, _)| *k == key)?.1;
        let moved = self.binds.values().any(|line| line == usual);
        (!moved).then_some(usual)
    }

    /// The keys that run a line.
    pub fn keys_of(&self, line: &str) -> Vec<&str> {
        let own = self.binds.iter().filter(|(_, l)| *l == line);
        let own = own.map(|(k, _)| k.as_str());
        let usual = DEFAULT_BINDS.iter().map(|(k, _)| *k);
        let usual = usual.filter(|k| !self.binds.contains_key(*k) && self.bind(k) == Some(line));
        own.chain(usual).collect()
    }

    /// All the variables, with their values.
    pub fn variables(&self) -> impl Iterator<Item = (&str, &str)> {
        let known = SETTINGS.iter().chain(VARIABLES).map(|(n, _)| *n);
        let own = self.vars.keys().map(String::as_str);
        let own = own.filter(|n| default(n).is_none());
        known.chain(own).map(|n| (n, self.text(n)))
    }

    /// `weapon_skin` and `model_art`: the name of the command and what follows it.
    pub fn art_lines(&self) -> impl Iterator<Item = (&str, &str)> {
        let all = self.kept.iter().filter_map(|l| l.split_once(' '));
        all.filter(|(name, _)| matches!(*name, "weapon_skin" | "model_art"))
    }

    /// In place of those that there are.
    pub fn keep_art(&mut self, lines: Vec<String>) {
        let other = |l: &String| !l.starts_with("weapon_skin ") && !l.starts_with("model_art ");
        self.kept.retain(other);
        self.kept.extend(lines);
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut out = "// QWNext settings. The client writes this file; change it only while the \
                       client is closed.\n"
            .to_owned();
        let mut line = |text: String| {
            out.push_str(&text);
            out.push('\n');
        };
        for (name, _) in SETTINGS {
            line(format!("{name} {}", self.text(name)));
        }
        for (name, value) in self.vars.iter().filter(|(n, _)| !is_setting(n)) {
            line(format!("set {name} \"{value}\""));
        }
        for kept in &self.kept {
            line(kept.clone());
        }
        let maps = [("alias", &self.aliases), ("setinfo", &self.info)];
        for (what, map) in maps {
            for (name, text) in map {
                line(format!("{what} {name} \"{text}\""));
            }
        }
        for (key, commands) in &self.binds {
            line(format!("bind {key} {commands}"));
        }
        for server in &self.favourites {
            line(format!("fav_server {server}"));
        }
        to_bytes(&out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted() {
        assert!(VARIABLES.is_sorted_by(|a, b| a.0 < b.0));
        assert!(VARIABLES.iter().all(|(n, _)| !is_setting(n)));
    }

    #[test]
    fn reads_and_writes_the_same() {
        let file = b"// x\nname k\xe1\r\nm_yaw 0.001\nfov 120\ncolor 4 4\nset tp_name_rl \"{&cf00rl&cfff}\"\n\
            set own \"a \"b\" c\"\nset cl_crossy \"2\"\nalias +atk \"wfire; +attack\"\nbind MOUSE1 +atk\nbind ctrl \n\
            bind 1 s1; echo a\nsetinfo ls \"666\"\nmodel_art armor new\nfav_server a.b:27500\nnonsense 3\n";
        let c = Config::parse(file);
        assert_eq!(to_bytes(c.text("name")), b"k\xe1");
        assert_eq!(c.number("m_yaw"), 0.001);
        assert_eq!(c.colors("color"), Some([4, 4]));
        assert_eq!(c.colors("teamcolor"), None);
        assert_eq!(c.aliases["+atk"], "wfire; +attack");
        assert_eq!(c.bind("mouse1"), Some("+atk"));
        assert_eq!(c.bind("ctrl"), Some(""));
        assert_eq!(c.bind("w"), Some("+forward"));
        assert_eq!(c.keys_of("+atk"), ["mouse1"]);
        assert_eq!(c.keys_of("+jump"), ["space"]);
        assert_eq!(c.info["ls"], "666");
        assert_eq!(c.text("own"), "a \"b\" c");
        assert_eq!(c.get("nonsense"), None);
        assert_eq!(c.text("tp_need_rl"), "1");
        assert_eq!(Config::parse(&c.serialize()), c);
    }

    #[test]
    fn a_moved_command_leaves_its_key() {
        let mut c = Config::default();
        c.binds.insert("mouse2".into(), "+jump".into());
        assert_eq!(c.bind("space"), None);
        assert!(c.set("Fov", "100"));
        assert_eq!(c.int("fov"), 100);
        assert!(!c.set("fov", "1\n2"));
        assert!(!c.set("a b", "1"));
        c.unset("fov");
        assert_eq!(c.int("fov"), 90);
        assert_eq!(key_name("MWheelUp").as_deref(), Some("mwheelup"));
        assert_eq!(key_name("xx"), None);
        assert_eq!(key_name(";"), None);
    }
}
