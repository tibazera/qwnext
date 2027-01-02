//! Runs the commands of the player: those of keys, configs, aliases and the console. What only the program can do (join a
//! server, play a sound, open a page) it leaves in [`Shell::take_acts`], in order.
//! Matches `runCommand` of `src/app/client.cpp` for the commands that are here; those of the team come with its messages.

use std::collections::{BTreeMap, VecDeque};

use super::console::Console;
use super::live::to_wire;
use super::number::{number_of, real_of};
use super::script::{
    WeaponOrder, alias_arguments, best_weapon, calculate, expand_names, fun_chars, held_weapon,
    if_command, number_text, read_weapons, script_defaults,
};
use super::settings::Settings;

/// Commands run for one frame, and waiting: an alias that calls itself stops here.
const MOST: usize = 50_000;

/// What the program does for a command.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// A line for the server, in its own letters.
    Forward(Vec<u8>),
    /// A pair of the userinfo changed; an empty value takes it away.
    Info(String, String),
    Join {
        server: String,
        /// `None`: as `spectator` says.
        watch: Option<bool>,
    },
    Disconnect,
    Reconnect,
    Quit,
    /// A page of the menu; empty: open or close it.
    Menu(&'static str),
    ToggleConsole,
    /// The line of the console starts with this: `say `.
    Write(&'static str),
    Sound(String, f32),
    StopSounds,
    Mute,
    Screenshot,
    /// `demo_...`, `playdemo`, `record`, `stop`, `pause`: the words.
    Demo(Vec<String>),
    /// `track`, `autotrack`...: the words.
    Track(Vec<String>),
    /// Keep the settings under a name; empty: where they came from.
    SaveConfig(String),
    LoadConfig(String),
    Users,
    CenterView,
}

/// What is held down, by the name after the `+`.
const HELD: [&str; 14] = [
    "forward",
    "back",
    "moveleft",
    "moveright",
    "moveup",
    "movedown",
    "jump",
    "attack",
    "left",
    "right",
    "lookup",
    "lookdown",
    "speed",
    "strafe",
];
const JUMP: usize = 6;
const ATTACK: usize = 7;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Play {
    held: [bool; HELD.len()],
    /// Attack 1 and jump 2, pressed since [`Play::take`].
    tapped: u8,
    pub impulse: u8,
    /// The impulse of the move after that one.
    after: u8,
    /// Up, while a jump is pressed in the water.
    swims: bool,
    pub scores: bool,
    pub zoom: bool,
}

impl Play {
    /// Of [`HELD`].
    pub fn holds(&self, name: &str) -> bool {
        let at = HELD.iter().position(|h| *h == name);
        at.is_some_and(|at| self.held[at])
    }

    /// 1, 0 or -1.
    pub fn axis(&self, more: &str, less: &str) -> i32 {
        i32::from(self.holds(more)) - i32::from(self.holds(less))
    }

    pub fn swims(&self) -> bool {
        self.swims
    }

    /// The buttons of the next move, and its impulse.
    pub fn take(&mut self) -> (u8, u8) {
        let held = u8::from(self.held[ATTACK]) | u8::from(self.held[JUMP]) << 1;
        let buttons = held | std::mem::take(&mut self.tapped);
        let impulse = std::mem::replace(&mut self.impulse, std::mem::take(&mut self.after));
        (buttons, impulse)
    }

    pub fn release_all(&mut self) {
        self.held = Default::default();
        self.swims = false;
        self.scores = false;
        self.zoom = false;
    }
}

/// How the game is, for the commands that ask.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub stats: [i32; 32],
    /// In a game of a server.
    pub connected: bool,
    pub spectator: bool,
    /// The body is under the water to the waist.
    pub in_water: bool,
    pub deathmatch: i32,
}

#[derive(Default)]
pub struct Shell {
    settings: Settings,
    /// Those of [`Settings`] that are not in its `vars`, as text.
    fields: BTreeMap<String, String>,
    /// The settings changed since they were read or written.
    pub changed: bool,
    /// Goes up with every change of a variable.
    pub changes: u64,
    pub console: Console,
    pub play: Play,
    pub state: State,
    /// Of the game: `mapname`, `serverip`, `ping`...
    pub facts: BTreeMap<&'static str, String>,
    /// Those that the server gave.
    pub server_aliases: BTreeMap<String, String>,
    temporary: BTreeMap<String, String>,
    queue: VecDeque<String>,
    /// Until the next frame.
    waits: bool,
    order: WeaponOrder,
    acts: Vec<Act>,
}

/// Names that only the settings of ezQuake have: never a command for a server, where a handful at once is a flood.
fn is_foreign(name: &str) -> bool {
    const STARTS: [&str; 18] = [
        "gl_", "vid_", "r_", "scr_", "hud_", "con_", "sys_", "cl_", "fs_", "sb_", "qtv_", "demo_",
        "match_", "in_", "v_", "m_", "s_", "tp_",
    ];
    STARTS.iter().any(|s| name.starts_with(s))
}

const COMMANDS: [&str; 60] = [
    "alias",
    "autotrack",
    "bind",
    "bindlist",
    "centerview",
    "cfg_load",
    "cfg_save",
    "clear",
    "cmd",
    "color",
    "connect",
    "demo_jump",
    "demo_setspeed",
    "disconnect",
    "echo",
    "exec",
    "fav_server",
    "help",
    "if",
    "if_exists",
    "impulse",
    "inc",
    "join",
    "menu_demos",
    "menu_main",
    "menu_options",
    "menu_quit",
    "menu_slist",
    "messagemode",
    "messagemode2",
    "mutesound",
    "observe",
    "pause",
    "play",
    "playdemo",
    "playvol",
    "quit",
    "reconnect",
    "record",
    "say",
    "say_team",
    "screenshot",
    "serverinfo",
    "servers",
    "set",
    "set_calc",
    "setinfo",
    "stop",
    "stopsound",
    "tempalias",
    "toggle",
    "toggleconsole",
    "togglemenu",
    "track",
    "unalias",
    "unbind",
    "unset",
    "users",
    "wait",
    "weapon",
];

/// What [`Settings::lines`] writes that is not one variable with one value.
const LISTS: [&str; 9] = [
    "set",
    "alias",
    "bind",
    "bind_broadcast",
    "setinfo",
    "msg_trigger",
    "fav_server",
    "weapon_skin",
    "model_art",
];

fn fields_of(lines: &str) -> BTreeMap<String, String> {
    let pairs = lines.lines().filter_map(|l| l.split_once(' '));
    let own = pairs.filter(|(name, _)| !LISTS.contains(name));
    own.map(|(n, v)| (n.to_owned(), v.to_owned())).collect()
}

impl Shell {
    pub fn new(settings: Settings) -> Self {
        let mut order = WeaponOrder::default();
        (order[0], order[1]) = (2, 1);
        let mut shell = Self {
            order,
            ..Self::default()
        };
        shell.load(settings);
        shell
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Other settings in the place of these.
    pub fn load(&mut self, mut settings: Settings) {
        let vars = std::mem::take(&mut settings.vars);
        self.fields = fields_of(&settings.lines());
        settings.vars = vars;
        self.settings = settings;
        self.changes += 1;
    }

    /// A variable as text: of the player, of the settings, or its usual value.
    pub fn get(&self, name: &str) -> Option<&str> {
        let own = self.fields.get(name).map(String::as_str);
        let own = own.or_else(|| self.settings.vars.get(name));
        own.or_else(|| script_defaults().get(name).copied())
    }

    /// The same; nothing for one that nobody set.
    pub fn text(&self, name: &str) -> &str {
        self.get(name).unwrap_or_default()
    }

    pub fn number(&self, name: &str) -> f32 {
        real_of(self.text(name))
    }

    pub fn int(&self, name: &str) -> i32 {
        self.number(name) as i32
    }

    pub fn is_on(&self, name: &str) -> bool {
        self.number(name) != 0.0
    }

    /// The line of a key; the usual one counts only while the player gave it none.
    pub fn bind(&self, key: &str) -> Option<&str> {
        let own = self.settings.binds.get(key).map(String::as_str);
        let line = own.or_else(|| Settings::default_binds().get(key).copied());
        line.filter(|l| !l.is_empty())
    }

    pub fn take_acts(&mut self) -> Vec<Act> {
        std::mem::take(&mut self.acts)
    }

    /// Degrees across the view, with `+zoom` counted.
    pub fn fov(&self) -> f32 {
        if self.play.zoom {
            50.0
        } else {
            self.number("fov").clamp(10.0, 170.0)
        }
    }

    fn print(&mut self, text: impl AsRef<str>) {
        self.console.print(text.as_ref());
    }

    /// Statements to run: after what waits, or before it (an alias in the place of its name).
    fn queue(&mut self, text: &str, first: bool) {
        let all = text
            .lines()
            .flat_map(|l| Console::statements(l.trim_end_matches('\r')));
        let all: Vec<String> = all.filter(|s| !s.trim().is_empty()).collect();
        if first {
            for statement in all.into_iter().rev() {
                self.queue.push_front(statement);
            }
        } else {
            self.queue.extend(all);
        }
    }

    pub fn add(&mut self, text: &str) {
        self.queue(text, false);
    }

    /// Runs an alias of the player if there is one: what happens in the game has names for it (`f_death`, `on_enter`).
    pub fn event(&mut self, name: &str) {
        if self.settings.aliases.contains_key(name) {
            self.queue(name, false);
        }
    }

    /// A key goes down or up: its line runs, or the `-` of each `+` in it.
    pub fn key(&mut self, key: &str, down: bool) {
        let Some(line) = self.bind(key).map(str::to_owned) else {
            return;
        };
        for statement in Console::statements(&line) {
            let statement = statement.trim_start();
            match statement.strip_prefix('+') {
                _ if down => self.queue(statement, false),
                Some(rest) => self.queue(&format!("-{rest}"), false),
                None => {}
            }
        }
    }

    /// Runs what waits, once a frame. `read`: a file for `exec`.
    pub fn run(&mut self, read: &dyn Fn(&str) -> Option<String>) {
        self.waits = false;
        for left in (0..MOST).rev() {
            if self.waits {
                return;
            }
            let Some(line) = self.queue.pop_front() else {
                return;
            };
            if left == 0 || self.queue.len() > MOST * 2 {
                self.print("too many commands at once: does an alias call itself?");
                self.queue.clear();
                return;
            }
            let words = Console::split(&self.filled(&line));
            if let Some(first) = words.first() {
                let name = first.to_ascii_lowercase();
                self.command(&name, &words, read);
            }
        }
    }

    fn filled(&self, line: &str) -> String {
        if !line.contains('$') {
            return line.to_owned();
        }
        expand_names(line, &|name| {
            if name == "weaponnum" {
                return Some(held_weapon(&self.state.stats).to_string());
            }
            let fact = self.facts.get(name).cloned();
            fact.or_else(|| self.get(name).map(str::to_owned))
        })
    }

    /// `false`: that is no value for it.
    fn put(&mut self, name: &str, value: &str) -> bool {
        if !Settings::script_name(name) || value.len() > 4096 || value.contains(['\n', '\r', '"']) {
            return false;
        }
        if !self.fields.contains_key(name) {
            self.settings.vars.set(name, value);
            return true;
        }
        // one that the settings check: they read their own lines again with this one after them
        let mut old = std::mem::take(&mut self.settings);
        let vars = std::mem::take(&mut old.vars);
        let own = (
            std::mem::take(&mut old.aliases),
            std::mem::take(&mut old.binds),
            std::mem::take(&mut old.cast_binds),
            std::mem::take(&mut old.info),
            std::mem::take(&mut old.triggers),
            std::mem::take(&mut old.favourites),
        );
        let mut new = Settings::parse(&format!("{}{name} {value}\n", old.lines()));
        let fields = fields_of(&new.lines());
        let same = fields == self.fields;
        let now = self.fields.get(name).map(String::as_str);
        let meant = now == Some(value) || now.is_some_and(|n| number_of(n) == number_of(value));
        self.fields = fields;
        new.vars = vars;
        (
            new.aliases,
            new.binds,
            new.cast_binds,
            new.info,
            new.triggers,
            new.favourites,
        ) = own;
        self.settings = new;
        !same || meant
    }

    fn set(&mut self, name: &str, value: &str) {
        let name = name.to_ascii_lowercase();
        if self.get(&name) == Some(value) {
            return;
        }
        if !self.put(&name, value) {
            self.print(format!("{name}: invalid name or value"));
            return;
        }
        self.changed = true;
        self.changes += 1;
        let s = &self.settings;
        let info = match name.as_str() {
            "name" => vec![("name", s.send_name().to_owned())],
            "team" => vec![("team", s.team.clone())],
            "skin" => vec![("skin", s.skin.clone())],
            "rate" => vec![("rate", value.to_owned())],
            "color" => vec![
                ("topcolor", s.top_color.to_string()),
                ("bottomcolor", s.bottom_color.to_string()),
            ],
            _ => return,
        };
        let info = info.into_iter().map(|(k, v)| Act::Info(k.to_owned(), v));
        self.acts.extend(info);
    }

    /// The weapon that the last list asks for, 0 = none.
    fn pick(&mut self) -> u8 {
        let safe = self.is_on("cl_safeswitch");
        let otherwise = if safe { 0 } else { self.order[0] };
        let best = best_weapon(&self.order, &self.state.stats, otherwise);
        if best > 0 && self.is_on("cl_weaponforgetorder") {
            let axe = best == 2 || self.is_on("cl_weaponhide_axe");
            let rest = if axe { [1, 0] } else { [2, 1] };
            self.order = WeaponOrder::default();
            self.order[..3].copy_from_slice(&[best, rest[0], rest[1]]);
        }
        best as u8
    }

    /// 0 off, 1 on; the modes from `duel` on count only in deathmatch 1.
    fn weapon_mode(&self, name: &str, duel: i32) -> i32 {
        match self.int(name) {
            m if m < duel => m,
            m if self.state.deathmatch == 1 => m - duel + 1,
            _ => 0,
        }
    }

    /// `+` or `-` and the name of something held.
    fn hold(&mut self, at: usize, down: bool) {
        if at == JUMP {
            let swims = self.is_on("cl_smartjump") && self.state.in_water;
            self.play.swims = down && swims && self.state.stats[0] > 0;
            if self.play.swims {
                return;
            }
        }
        if at == ATTACK {
            if down && self.is_on("cl_weaponpreselect") {
                self.play.impulse = self.pick();
            }
            if !down && self.play.held[ATTACK] && self.weapon_mode("cl_weaponhide", 2) != 0 {
                self.hide_weapon();
            }
        }
        self.play.held[at] = down;
        if down {
            self.play.tapped |= match at {
                ATTACK => 1,
                JUMP => 2,
                _ => 0,
            };
        }
    }

    /// After the shot, the weapon goes away: whoever kills the player finds none in the pack.
    fn hide_weapon(&mut self) {
        let axe = self.is_on("cl_weaponhide_axe");
        let gun = best_weapon(&[2; 10], &self.state.stats, 1);
        // a command of the same key may have asked for one already
        self.play.after = if axe { 1 } else { gun as u8 };
    }

    fn forward(&mut self, line: &str) {
        self.acts.push(Act::Forward(to_wire(line)));
    }

    fn say(&mut self, command: &str, text: &str) {
        let mut text = text.to_owned();
        let fake = self.text("cl_fakename");
        if command == "say_team" && !fake.is_empty() {
            text = format!("$\\{fake}{}{text}", self.text("cl_fakename_suffix"));
        }
        let mut line = command.as_bytes().to_vec();
        if !text.trim().is_empty() {
            line.extend(b" \"");
            let letters = fun_chars(&text.replace('"', "'"), true);
            line.extend(wire_letters(&letters));
            line.push(b'"');
        }
        self.acts.push(Act::Forward(line));
    }

    fn listed(&mut self, what: &str, all: Vec<String>) {
        let count = all.len();
        for line in all {
            self.print(line);
        }
        self.print(format!("{count} {what}"));
    }

    fn command(&mut self, name: &str, words: &[String], read: &dyn Fn(&str) -> Option<String>) {
        let word = |at: usize| words.get(at).map_or("", String::as_str);
        let rest = words[1..].join(" ");
        let held = name.strip_prefix(['+', '-']);
        let held = held.and_then(|n| HELD.iter().position(|h| *h == n));
        if let Some(at) = held {
            return self.hold(at, name.starts_with('+'));
        }
        let act = match name {
            "wait" => {
                self.waits = true;
                return;
            }
            "echo" => {
                return self.print(rest);
            }
            "impulse" if words.len() == 2 => {
                match word(1).parse() {
                    Ok(n @ 1..) => self.play.impulse = n,
                    _ => self.print("impulse: use a number from 1 to 255"),
                }
                return;
            }
            "impulse" | "weapon" | "+fire" | "+fire_ar" => {
                let stats = self.state.stats;
                if !read_weapons(words, &stats, &mut self.order) {
                    let how = "WEAPON [WEAPON...] (1 to 8; 10 next, 12 previous)";
                    return self.print(format!("usage: {name} {how}"));
                }
                let best = self.pick();
                let mode = self.weapon_mode("cl_weaponpreselect", 3);
                let firing = self.play.held[ATTACK];
                if name != "weapon" || mode == 0 || (mode == 2 && firing) {
                    self.play.impulse = best;
                    self.play.after = 0;
                }
                if name.starts_with('+') {
                    self.play.held[ATTACK] = true;
                    self.play.tapped |= 1;
                }
                return;
            }
            "-fire" | "-fire_ar" => return self.hold(ATTACK, false),
            "+showscores" | "+showteamscores" => {
                self.play.scores = true;
                return;
            }
            "-showscores" | "-showteamscores" => {
                self.play.scores = false;
                return;
            }
            "+zoom" | "-zoom" if !self.settings.aliases.contains_key(name) => {
                self.play.zoom = name.starts_with('+');
                return;
            }
            "set" | "seta" => {
                if words.len() < 3 {
                    let value = self.get(&word(1).to_ascii_lowercase());
                    let value = value.map(|v| format!("{} \"{v}\"", word(1)));
                    return self.print(value.unwrap_or("usage: set NAME VALUE".to_owned()));
                }
                return self.set(word(1), &words[2..].join(" "));
            }
            "set_calc" | "inc" | "toggle" if words.len() >= 2 => {
                let target = word(1).to_ascii_lowercase();
                let now = self.text(&target).to_owned();
                let sum = match name {
                    "set_calc" => words[2..].to_vec(),
                    "inc" => {
                        let by = if words.len() > 2 { word(2) } else { "1" };
                        vec![
                            number_text(number_of(&now)),
                            "+".to_owned(),
                            number_text(number_of(by)),
                        ]
                    }
                    _ => vec![u8::from(number_of(&now) == 0.0).to_string()],
                };
                let value = |n: &str| self.get(n).map(str::to_owned);
                return match calculate(&sum, Some(&value)) {
                    Some(value) => self.set(&target, &value),
                    None => self.print(format!("{name}: invalid sum")),
                };
            }
            "unset" | "cvar_reset" => {
                let name = word(1).to_ascii_lowercase();
                if self.settings.vars.remove(&name).is_some() {
                    self.changed = true;
                    self.changes += 1;
                }
                return;
            }
            "if" => {
                return match if_command(words) {
                    Some(command) => self.queue(&command, true),
                    None => self.print("usage: if A OPERATOR B [then] COMMAND [else COMMAND]"),
                };
            }
            "if_exists" if words.len() >= 4 => {
                let name = word(2).to_ascii_lowercase();
                let known = match word(1) {
                    "alias" => self.alias(&name).is_some(),
                    "cvar" => self.get(&name).is_some(),
                    _ => false,
                };
                let part = word(if known { 3 } else { 4 }).to_owned();
                return self.queue(&part, true);
            }
            "alias" | "tempalias" => return self.define_alias(name, words),
            "unalias" => {
                let name = word(1).to_ascii_lowercase();
                self.temporary.remove(&name);
                self.changed |= self.settings.aliases.remove(&name).is_some();
                return;
            }
            "bind" => return self.define_bind(words, &rest),
            "unbind" => {
                if let Some(key) = Settings::key_name(word(1)) {
                    // a key of the start does nothing then, instead of coming back
                    self.settings.binds.insert(key, String::new());
                    self.changed = true;
                }
                return;
            }
            "bindlist" => {
                let all = self.settings.binds.iter();
                let all = all.filter(|(_, line)| !line.is_empty());
                let all = all.map(|(k, l)| format!("{k}  {l}")).collect();
                return self.listed("keys", all);
            }
            "exec" => {
                return match read(&rest) {
                    Some(file) => self.queue(&file, true),
                    None => self.print(format!("exec: there is no {rest}")),
                };
            }
            "say" | "say_team" if self.state.connected => return self.say(name, &rest),
            "say" | "say_team" => return self.print("not in a game"),
            "cmd" if !rest.is_empty() => Act::Forward(to_wire(&rest)),
            "setinfo" if words.len() == 1 => {
                let all = self.settings.info.iter();
                let all = all.map(|(k, v)| format!("{k}  {v}")).collect();
                return self.listed("pairs", all);
            }
            "setinfo" => {
                let (key, value) = (word(1).to_owned(), words[2..].join(" "));
                if matches!(key.as_str(), "name" | "team" | "skin") {
                    return self.set(&key, &value);
                }
                if key.starts_with('*')
                    || !Settings::script_name(&key)
                    || !Settings::info_text(&value)
                {
                    return self.print("setinfo: invalid name or value");
                }
                if value.is_empty() {
                    self.settings.info.remove(&key);
                } else {
                    self.settings.info.insert(key.clone(), value.clone());
                }
                Act::Info(key, value)
            }
            "fav_server" if Settings::address(word(1)) => {
                let (server, all) = (word(1).to_owned(), &mut self.settings.favourites);
                match all.iter().position(|s| *s == server) {
                    Some(at) => _ = all.remove(at),
                    None => all.push(server),
                }
                self.changed = true;
                return;
            }
            "connect" | "connectbr" if !rest.is_empty() => Act::Join {
                server: word(1).to_owned(),
                watch: None,
            },
            // alone they change sides in the game of the server
            "join" | "observe" if words.len() == 2 => Act::Join {
                server: word(1).to_owned(),
                watch: Some(name == "observe"),
            },
            "disconnect" => Act::Disconnect,
            "reconnect" => Act::Reconnect,
            "quit" | "menu_quit" => Act::Quit,
            "togglemenu" => Act::Menu(""),
            "menu_main" => Act::Menu("home"),
            "menu_slist" | "servers" => Act::Menu("servers"),
            "menu_demos" => Act::Menu("demos"),
            "menu_options" => Act::Menu("settings"),
            "demo_viewer" => Act::Menu("demos"),
            "toggleconsole" => Act::ToggleConsole,
            "messagemode" => Act::Write("say "),
            "messagemode2" => Act::Write("say_team "),
            "clear" => return self.console.clear(),
            "play" if words.len() > 1 => {
                let all = words[1..].iter().map(|file| Act::Sound(file.clone(), 1.0));
                return self.acts.extend(all);
            }
            "playvol" if words.len() > 2 => {
                Act::Sound(word(1).to_owned(), real_of(word(2)).clamp(0.0, 1.0))
            }
            "stopsound" => Act::StopSounds,
            "mutesound" => Act::Mute,
            "screenshot" => Act::Screenshot,
            "centerview" => Act::CenterView,
            "track" | "autotrack" => Act::Track(words.to_vec()),
            "cfg_save" => Act::SaveConfig(word(1).to_owned()),
            "cfg_load" => Act::LoadConfig(word(1).to_owned()),
            "users" | "serverinfo" => Act::Users,
            "pause" | "playdemo" | "record" | "easyrecord" | "stop" => Act::Demo(words.to_vec()),
            _ if name.starts_with("demo_jump") || name == "demo_setspeed" => {
                Act::Demo(words.to_vec())
            }
            "help" | "cmdlist" => {
                let all = COMMANDS.join("  ");
                return self.print(all);
            }
            _ => return self.other(name, words, &rest),
        };
        self.acts.push(act);
    }

    fn alias(&self, name: &str) -> Option<(&String, bool)> {
        let own = self.temporary.get(name);
        let own = own.or_else(|| self.settings.aliases.get(name));
        let own = own.map(|body| (body, true));
        own.or_else(|| Some((self.server_aliases.get(name)?, false)))
    }

    /// An alias, a variable, or a command of the server.
    fn other(&mut self, name: &str, words: &[String], rest: &str) {
        if let Some((body, own)) = self.alias(name) {
            // KTX writes "cmd 317 %0" only for ezQuake: what was typed after the name goes along
            let bare = !own && words.len() > 1 && body.starts_with("cmd ") && !body.contains('%');
            let body = if bare {
                format!("{body} %0")
            } else {
                body.clone()
            };
            return self.queue(&alias_arguments(&body, words), true);
        }
        if name.starts_with(['+', '-']) {
            return; // a "+" alias without its "-", or the reverse: nothing to let go
        }
        if let Some(value) = self.get(name) {
            if words.len() == 1 {
                let line = format!("{name} \"{value}\"");
                return self.print(line);
            }
            return self.set(name, rest);
        }
        if is_foreign(name) {
            if words.len() < 2 {
                self.print(format!(
                    "{name}: a setting of ezQuake that QWNext does not have"
                ));
            }
            return;
        }
        if self.state.connected {
            let line = if rest.is_empty() {
                words[0].clone()
            } else {
                format!("{} {rest}", words[0])
            };
            return self.forward(&line);
        }
        self.print(format!("unknown command: {name} (help lists the commands)"));
    }

    fn define_alias(&mut self, command: &str, words: &[String]) {
        let list = if command == "alias" {
            &mut self.settings.aliases
        } else {
            &mut self.temporary
        };
        let Some(name) = words.get(1).map(|n| n.to_ascii_lowercase()) else {
            let all = list.iter().map(|(n, b)| format!("{n} : {b}")).collect();
            return self.listed("aliases", all);
        };
        let body = words[2..].join(" ");
        if !Settings::script_name(&name) || body.contains(['\n', '\r']) || list.len() >= 4096 {
            return self.print("alias: invalid name or commands");
        }
        if command == "alias" {
            self.temporary.remove(&name);
            self.changed |= self.settings.aliases.insert(name, body.clone()) != Some(body);
        } else {
            self.temporary.insert(name, body);
        }
    }

    fn define_bind(&mut self, words: &[String], rest: &str) {
        let key = words.get(1).and_then(|k| Settings::key_name(k));
        let Some(key) = key else {
            return self.print("usage: bind KEY COMMANDS");
        };
        let line = rest.get(key.len()..).unwrap_or_default().trim_start();
        if line.is_empty() {
            let now = self.bind(&key).unwrap_or_default();
            let now = format!("{key} = \"{now}\"");
            return self.print(now);
        }
        self.settings.binds.insert(key, line.to_owned());
        self.changed = true;
    }

    /// All that Tab can complete.
    pub fn names(&self) -> Vec<String> {
        let known = script_defaults().keys().copied().chain(COMMANDS);
        let known = known.map(str::to_owned).chain(self.fields.keys().cloned());
        let own = self.settings.aliases.keys();
        known
            .chain(own.chain(self.server_aliases.keys()).cloned())
            .collect()
    }
}

/// Bytes of [`fun_chars`], where a letter of Quake's own may still be the UTF-8 of U+E0xx.
fn wire_letters(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let [first, tail @ ..] = rest {
        // EE 80 80 to EE 83 BF
        if let [0xee, a @ 0x80..=0x83, b @ 0x80..=0xbf, after @ ..] = rest {
            let letter = (a & 3) << 6 | (b & 0x3f);
            out.extend((letter != 0).then_some(letter));
            rest = after;
            continue;
        }
        out.push(*first);
        rest = tail;
    }
    out.retain(|&c| !matches!(c, 0 | b'\n'));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(config: &str) -> Shell {
        let mut s = Shell::new(Settings::parse(config));
        s.state.connected = true;
        s.state.stats[0] = 100;
        s.state.stats[15] = 4096 | 1 | 2 | 32;
        s.state.stats[6] = 20;
        s.state.stats[8] = 5;
        s
    }

    fn run(s: &mut Shell, line: &str) -> Vec<Act> {
        s.add(line);
        s.run(&|_| None);
        s.take_acts()
    }

    fn sent(s: &mut Shell, line: &str) -> Vec<String> {
        let forward = |a| match a {
            Act::Forward(line) => line.iter().map(|&b| char::from(b)).collect(),
            other => format!("{other:?}"),
        };
        run(s, line).into_iter().map(forward).collect()
    }

    #[test]
    fn a_fire_key_with_its_weapon() {
        let mut s = shell(
            "alias +atk \"wfire; +attack\"\nalias -atk \"-attack; weapon 1\"\nalias wfire \"weapon 8 7\"\n\
              alias s2 \"alias wfire weapon 2; weapon 2\"\nbind mouse1 +atk\nbind 2 s2; echo two\n",
        );
        s.key("mouse1", true);
        s.run(&|_| None);
        assert_eq!(s.play.take(), (1, 7));
        s.key("mouse1", false);
        s.run(&|_| None);
        assert_eq!(s.play.take(), (0, 1));
        s.key("2", true);
        s.key("2", false);
        s.run(&|_| None);
        assert_eq!(s.play.take(), (0, 2));
        assert_eq!(s.settings.aliases["wfire"], "weapon 2");
        assert_eq!(s.console.lines().back().map(String::as_str), Some("two"));
        // pressed and let go within a frame, it is still a shot
        s.key("mouse1", true);
        s.key("mouse1", false);
        s.run(&|_| None);
        assert_eq!(s.play.take().0, 1);
    }

    #[test]
    fn what_goes_to_the_server() {
        let mut s = shell("set cl_fakename \"k1l\"\nset cl_fakename_suffix \"{:} \"\nname x\n");
        assert_eq!(sent(&mut s, "say hi \"a b\""), ["say \"hi a b\""]);
        assert_eq!(
            sent(&mut s, "say_team $R\u{e0c1}"),
            ["say_team \"\rk1l{:} \u{87}\u{c1}\""]
        );
        assert_eq!(sent(&mut s, "Ready; kill"), ["Ready", "kill"]);
        assert_eq!(sent(&mut s, "gl_nothing 1"), [""; 0]);
        s.server_aliases.insert("rules".into(), "cmd 12".into());
        assert_eq!(sent(&mut s, "rules a"), ["12 a"]);
        s.state.connected = false;
        assert_eq!(sent(&mut s, "ready"), [""; 0]);
    }

    #[test]
    fn variables_and_scripts() {
        let mut s = shell("");
        run(
            &mut s,
            "fov 110; set own 3; inc own 2; toggle r_fastsky; set_calc x $own * 4",
        );
        assert_eq!(s.int("fov"), 110);
        assert_eq!(s.text("own"), "5");
        assert_eq!(s.text("x"), "20");
        assert!(s.is_on("r_fastsky") && s.changed);
        run(&mut s, "if $own > 4 then set y a else set y b");
        assert_eq!(s.text("y"), "a");
        run(&mut s, "bind F say \"a; b\"; wait; set y c");
        assert_eq!(s.settings.binds["f"], "say a; b");
        assert_eq!(s.text("y"), "a");
        s.run(&|_| None);
        assert_eq!(s.text("y"), "c");
        run(&mut s, "alias loop loop; loop");
        assert!(
            s.console
                .lines()
                .iter()
                .any(|l| l.contains("calls itself") || l.contains("call itself"))
        );
        let info = run(&mut s, "name me; color 4 5");
        assert_eq!(info.len(), 3);
        assert_eq!(info[2], Act::Info("bottomcolor".into(), "5".into()));
        s.add("exec a.cfg");
        s.run(&|name| (name == "a.cfg").then(|| "set z 1\nset w 2".to_owned()));
        assert_eq!((s.text("z"), s.text("w")), ("1", "2"));
    }

    #[test]
    fn swims_up_with_the_jump_key() {
        let mut s = shell("");
        s.state.in_water = true;
        run(&mut s, "+jump");
        assert!(s.play.swims() && s.play.take().0 == 0);
        run(&mut s, "-jump");
        assert!(!s.play.swims());
        s.state.in_water = false;
        run(&mut s, "+jump; +forward; +showscores");
        assert_eq!(s.play.take().0, 2);
        assert_eq!(s.play.axis("forward", "back"), 1);
        assert!(s.play.scores);
    }
}
