//! Runs the commands of the player: those of keys, configs, aliases and the console. What only the program can do (join a
//! server, play a sound, open a page) it leaves in [`Shell::take_acts`], in order.

use std::collections::{BTreeMap, VecDeque};

use super::art::{Art, PARTS};
use super::config::{Config, is_name, is_text, key_name};
use super::console::Console;
use super::defaults::{SETTINGS, VARIABLES};
use super::script::{
    Stats, arguments, best_weapon, calculate, expand, from_bytes, fun_chars, held_weapon,
    if_command, leading, plain, read_weapons, split, statements,
};
use super::teamplay::{MACROS, Teamplay};

/// Commands run for one frame, and waiting: an alias that calls itself stops here.
const MOST: usize = 50_000;

/// What the program does for a command.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// A line for the server.
    Forward(String),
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
    Sound(String, f32),
    StopSounds,
    Mute,
    Screenshot,
    /// `demo_...`, `playdemo`, `record`, `stop`, `pause`: the words.
    Demo(Vec<String>),
    /// `track`: the words after it.
    Track(Vec<String>),
    /// A map of this computer.
    Map(String),
    /// Keep the settings under a name; empty: where they came from.
    SaveConfig(String),
    LoadConfig(String),
    Users,
    CenterView,
    /// `weapon_skin`, `texturepack` with its words: what of it is here.
    Art(Vec<String>),
    /// `importcfg FILE [apply]`: the settings of another client.
    Import {
        file: String,
        apply: bool,
    },
    /// Asks whether there is a newer version.
    Update,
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
    pub stats: Stats,
    /// In a game of a server.
    pub connected: bool,
    pub spectator: bool,
    /// The body is under the water to the waist.
    pub in_water: bool,
    pub deathmatch: i32,
}

#[derive(Default)]
pub struct Shell {
    pub config: Config,
    /// The settings changed since they were read or written.
    pub changed: bool,
    /// Goes up with every change of a variable.
    pub changes: u64,
    pub console: Console,
    pub play: Play,
    pub team: Teamplay,
    pub state: State,
    /// Of the game: `mapname`, `serverip`, `ping`...
    pub facts: BTreeMap<&'static str, String>,
    /// Those that the server gave.
    pub server_aliases: BTreeMap<String, String>,
    temporary: BTreeMap<String, String>,
    queue: VecDeque<String>,
    /// Until the next frame.
    waits: bool,
    order: Vec<u8>,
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

pub const COMMANDS: [&str; 80] = [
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
    "importcfg",
    "impulse",
    "inc",
    "join",
    "map",
    "menu_demos",
    "menu_main",
    "menu_options",
    "menu_quit",
    "menu_slist",
    "messagemode",
    "messagemode2",
    "model_art",
    "mutesound",
    "observe",
    "pause",
    "play",
    "playdemo",
    "playvol",
    "quit",
    "r_newart",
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
    "texturepack",
    "toggle",
    "toggleconsole",
    "togglemenu",
    "tp_msgcoming",
    "tp_msgenemypwr",
    "tp_msggetpent",
    "tp_msggetquad",
    "tp_msghelp",
    "tp_msgkillme",
    "tp_msglost",
    "tp_msgneed",
    "tp_msgpoint",
    "tp_msgquaddead",
    "tp_msgreport",
    "tp_msgsafe",
    "tp_msgtook",
    "tp_msgutake",
    "track",
    "unalias",
    "unbind",
    "update",
    "users",
    "wait",
    "weapon",
    "weapon_skin",
];

impl Shell {
    pub fn new(config: Config) -> Shell {
        Shell {
            config,
            order: vec![2, 1],
            ..Default::default()
        }
    }

    pub fn take_acts(&mut self) -> Vec<Act> {
        std::mem::take(&mut self.acts)
    }

    /// Degrees across the view, with `+zoom` counted.
    pub fn fov(&self) -> f32 {
        if self.play.zoom {
            50.0
        } else {
            self.config.number("fov").clamp(10.0, 170.0)
        }
    }

    fn print(&mut self, text: impl AsRef<str>) {
        self.console.print(text.as_ref());
    }

    /// Statements to run: after what waits, or before it (an alias in the place of its name).
    fn queue(&mut self, text: &str, first: bool) {
        let all = text
            .lines()
            .flat_map(|l| statements(l.trim_end_matches('\r')));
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
        if self.config.aliases.contains_key(name) {
            self.queue(name, false);
        }
    }

    /// A key goes down or up: its line runs, or the `-` of each `+` in it.
    pub fn key(&mut self, key: &str, down: bool) {
        let Some(line) = self.config.bind(key).map(str::to_owned) else {
            return;
        };
        for statement in statements(&line) {
            let statement = statement.trim_start();
            match statement.strip_prefix('+') {
                _ if down => self.queue(statement, false),
                Some(rest) => self.queue(&format!("-{rest}"), false),
                None => {}
            }
        }
    }

    /// Runs what waits, once a frame. `read`: a file for `exec`.
    pub fn run(&mut self, read: &dyn Fn(&str) -> Option<Vec<u8>>) {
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
            let words = split(&self.filled(&line));
            if let Some(first) = words.first() {
                let name = first.to_ascii_lowercase();
                self.command(&name, &words, read);
            }
        }
    }

    fn filled(&mut self, line: &str) -> String {
        if !line.contains('$') {
            return line.to_owned();
        }
        let Shell {
            config,
            team,
            facts,
            state,
            ..
        } = self;
        expand(line, |name| {
            if name == "weaponnum" {
                return Some(held_weapon(&state.stats).to_string());
            }
            let own = team.macro_text(config, name);
            own.or_else(|| facts.get(name).cloned())
                .or_else(|| Some(config.get(name)?.to_owned()))
        })
    }

    fn set(&mut self, name: &str, value: &str) {
        let name = name.to_ascii_lowercase();
        if self.config.get(&name) == Some(value) {
            return;
        }
        if !self.config.set(&name, value) {
            self.print(format!("{name}: invalid name or value"));
            return;
        }
        self.changed = true;
        self.changes += 1;
        let info = match name.as_str() {
            "name" | "team" | "skin" | "rate" => vec![(name.clone(), value.to_owned())],
            "color" => {
                let [top, bottom] = self.config.colors("color").unwrap_or_default();
                vec![
                    ("topcolor".to_owned(), top.to_string()),
                    ("bottomcolor".to_owned(), bottom.to_string()),
                ]
            }
            _ => return,
        };
        self.acts
            .extend(info.into_iter().map(|(k, v)| Act::Info(k, v)));
    }

    /// The weapon that the last list asks for.
    fn pick(&mut self) -> u8 {
        let wanted = self.order.first().copied().unwrap_or(0);
        let safe = self.config.is_on("cl_safeswitch");
        let best = best_weapon(&self.order, &self.state.stats);
        let best = best.unwrap_or(if safe { 0 } else { wanted });
        if best > 0 && self.config.is_on("cl_weaponforgetorder") {
            let axe = best == 2 || self.config.is_on("cl_weaponhide_axe");
            self.order = if axe { vec![best, 1] } else { vec![best, 2, 1] };
        }
        best
    }

    /// 0 off, 1 on; the modes from `duel` on count only in deathmatch 1.
    fn weapon_mode(&self, name: &str, duel: i32) -> i32 {
        match self.config.int(name) {
            m if m < duel => m,
            m if self.state.deathmatch == 1 => m - duel + 1,
            _ => 0,
        }
    }

    /// `+` or `-` and the name of something held.
    fn hold(&mut self, at: usize, down: bool) {
        if at == JUMP {
            let swims = self.config.is_on("cl_smartjump") && self.state.in_water;
            self.play.swims = down && swims && self.state.stats[0] > 0;
            if self.play.swims {
                return;
            }
        }
        if at == ATTACK {
            if down && self.config.is_on("cl_weaponpreselect") {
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
        let axe = self.config.is_on("cl_weaponhide_axe");
        let gun = best_weapon(&[2], &self.state.stats).filter(|_| !axe);
        let gun = gun.unwrap_or(1);
        // a command of the same key may have asked for one already
        self.play.after = gun;
    }

    fn say(&mut self, command: &str, text: &str) {
        let mut text = text.to_owned();
        let fake = self.config.text("cl_fakename");
        if command == "say_team" && !fake.is_empty() {
            let suffix = self.config.text("cl_fakename_suffix");
            text = format!("$\\{fake}{suffix}{text}");
        }
        let text = fun_chars(&self.team.letters(&self.config, &text), true);
        self.acts.push(Act::Forward(if text.trim().is_empty() {
            command.to_owned()
        } else {
            format!("{command} \"{}\"", text.replace('"', "'"))
        }));
    }

    fn listed(&mut self, what: &str, all: Vec<String>) {
        let count = all.len();
        for line in all {
            self.print(line);
        }
        self.print(format!("{count} {what}"));
    }

    fn command(&mut self, name: &str, words: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>) {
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
                let text = plain(&fun_chars(&rest, false));
                return self.print(text);
            }
            "impulse" if words.len() == 2 => {
                match word(1).parse() {
                    Ok(n @ 1..) => self.play.impulse = n,
                    _ => self.print("impulse: use a number from 1 to 255"),
                }
                return;
            }
            "impulse" | "weapon" | "+fire" | "+fire_ar" => {
                let order = read_weapons(&words[1..], &self.state.stats, &self.order);
                let Some(order) = order else {
                    let how = "WEAPON [WEAPON...] (1 to 8; 10 next, 12 previous)";
                    return self.print(format!("usage: {name} {how}"));
                };
                self.order = order;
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
            "+zoom" | "-zoom" if !self.config.aliases.contains_key(name) => {
                self.play.zoom = name.starts_with('+');
                return;
            }
            "set" | "seta" => {
                if words.len() < 3 {
                    let value = self.config.get(&word(1).to_ascii_lowercase());
                    let value = value.map(|v| format!("{} \"{v}\"", word(1)));
                    return self.print(value.unwrap_or("usage: set NAME VALUE".to_owned()));
                }
                return self.set(word(1), &words[2..].join(" "));
            }
            "set_calc" | "inc" | "toggle" if words.len() >= 2 => {
                let target = word(1).to_ascii_lowercase();
                let now = self.config.text(&target).to_owned();
                let sum = match name {
                    "set_calc" => words[2..].to_vec(),
                    "inc" => {
                        let by = if words.len() > 2 { word(2) } else { "1" };
                        vec![
                            leading(&now).to_string(),
                            "+".to_owned(),
                            leading(by).to_string(),
                        ]
                    }
                    _ => vec![u8::from(leading(&now) == 0.0).to_string()],
                };
                let value = |n: &str| self.config.get(n).map(str::to_owned);
                return match calculate(&sum, value) {
                    Some(value) => self.set(&target, &value),
                    None => self.print(format!("{name}: invalid sum")),
                };
            }
            "unset" | "cvar_reset" => {
                self.config.unset(&word(1).to_ascii_lowercase());
                self.changed = true;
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
                    "cvar" => self.config.get(&name).is_some(),
                    _ => false,
                };
                let part = word(if known { 3 } else { 4 }).to_owned();
                return self.queue(&part, true);
            }
            "alias" | "tempalias" => return self.define_alias(name, words),
            "unalias" => {
                let name = word(1).to_ascii_lowercase();
                self.temporary.remove(&name);
                self.changed |= self.config.aliases.remove(&name).is_some();
                return;
            }
            "bind" => return self.define_bind(words, &rest),
            "unbind" => {
                if let Some(key) = key_name(word(1)) {
                    // a key of the start does nothing then, instead of coming back
                    self.config.binds.insert(key, String::new());
                    self.changed = true;
                }
                return;
            }
            "bindlist" => {
                let all = self.config.binds.iter();
                let all = all.filter(|(_, line)| !line.is_empty());
                let all = all.map(|(k, l)| format!("{k}  {l}")).collect();
                return self.listed("keys", all);
            }
            "exec" => {
                return match read(&rest) {
                    Some(file) => self.queue(&from_bytes(&file), true),
                    None => self.print(format!("exec: there is no {rest}")),
                };
            }
            "say" | "say_team" if self.state.connected => return self.say(name, &rest),
            "say" | "say_team" => return self.print("not in a game"),
            "cmd" if !rest.is_empty() => Act::Forward(rest),
            "setinfo" if words.len() == 1 => {
                let all = self.config.info.iter();
                let all = all.map(|(k, v)| format!("{k}  {v}")).collect();
                return self.listed("pairs", all);
            }
            "setinfo" => {
                let (key, value) = (word(1).to_owned(), words[2..].join(" "));
                let own = SETTINGS.iter().any(|(n, _)| *n == key);
                if matches!(key.as_str(), "name" | "team" | "skin") && own {
                    return self.set(&key, &value);
                }
                if key.starts_with('*') || !is_name(&key) || value.contains(['\\', '"']) {
                    return self.print("setinfo: invalid name or value");
                }
                if value.is_empty() {
                    self.config.info.remove(&key);
                } else {
                    self.config.info.insert(key.clone(), value.clone());
                }
                Act::Info(key, value)
            }
            "fav_server" if is_name(word(1)) => {
                let server = word(1).to_owned();
                if !self.config.favourites.remove(&server) {
                    self.config.favourites.insert(server);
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
            "toggleconsole" => Act::ToggleConsole,
            "messagemode" | "messagemode2" => {
                self.console.write(match name {
                    "messagemode" => "say ",
                    _ => "say_team ",
                });
                Act::ToggleConsole
            }
            "clear" => return self.console.clear(),
            "play" if words.len() > 1 => {
                let all = words[1..].iter().map(|file| Act::Sound(file.clone(), 1.0));
                return self.acts.extend(all);
            }
            "playvol" if words.len() > 2 => {
                Act::Sound(word(1).to_owned(), leading(word(2)).clamp(0.0, 1.0) as f32)
            }
            "stopsound" => Act::StopSounds,
            "mutesound" => Act::Mute,
            "screenshot" => Act::Screenshot,
            "centerview" => Act::CenterView,
            "track" | "autotrack" | "trackkiller" | "trackteam" => Act::Track(words.to_vec()),
            "map" if !rest.is_empty() => Act::Map(word(1).to_owned()),
            "cfg_save" => Act::SaveConfig(word(1).to_owned()),
            "cfg_load" => Act::LoadConfig(word(1).to_owned()),
            "users" | "serverinfo" => Act::Users,
            "pause" | "playdemo" | "record" | "easyrecord" | "stop" => Act::Demo(words.to_vec()),
            _ if name.starts_with("demo_jump") || name == "demo_setspeed" => {
                Act::Demo(words.to_vec())
            }
            "tp_took" | "tp_pickup" | "tp_point" if words.len() > 1 => {
                return self.set(name, &rest);
            }
            _ if name.starts_with("tp_msg") => {
                match self.team.message(&self.config, name) {
                    Some(text) if text.is_empty() => {}
                    Some(text) => {
                        let line = format!("say_team {text}");
                        let line = self.filled(&line);
                        let text = line
                            .strip_prefix("say_team ")
                            .unwrap_or_default()
                            .to_owned();
                        if self.state.connected {
                            self.say("say_team", &text);
                        }
                    }
                    None => self.print(format!("unknown command: {name}")),
                }
                return;
            }
            "r_newart" => {
                if matches!(word(1), "0" | "1" | "2") {
                    PARTS.iter().for_each(|part| self.set(part, word(1)));
                } else if words.len() > 1 {
                    self.print(
                        "r_newart: 0 (Quake's art), 1 (the same look, in high quality) or 2 (new)",
                    );
                }
                for part in PARTS {
                    let line = format!("{part} {}", self.config.text(part));
                    self.print(line);
                }
                return;
            }
            "weapon_skin" | "model_art" => return self.choose_art(name, words, &rest),
            "texturepack" => Act::Art(words.to_vec()),
            "importcfg" if words.len() > 1 => Act::Import {
                file: word(1).to_owned(),
                apply: word(2) == "apply",
            },
            "importcfg" => return self.print("usage: importcfg FILE [apply]"),
            "update" => Act::Update,
            "help" | "cmdlist" => {
                let all = COMMANDS.join("  ");
                return self.print(all);
            }
            _ => return self.other(name, words, &rest),
        };
        self.acts.push(act);
    }

    /// `weapon_skin WEAPON SKIN` and `model_art MODEL LOOK`.
    fn choose_art(&mut self, name: &str, words: &[String], rest: &str) {
        let mut art = Art::default();
        for (name, value) in self.config.art_lines() {
            art.set(name, value);
        }
        let skins = name == "weapon_skin";
        let good = match rest {
            "" => true,
            "off" if !skins => {
                art.models.clear();
                true
            }
            _ if skins => art.set_skin(rest),
            _ => art.set_model(rest),
        };
        if !good {
            self.print(if skins {
                "weapon_skin WEAPON SKIN: axe, sg, ssg, ng, sng, gl, rl or lg; qwnext = ours, quake = the original"
            } else {
                "model_art MODEL quake | remastered | new | off   (v_axe, s_spike, armor...); model_art off forgets them all"
            });
        }
        if good && !rest.is_empty() {
            self.config.keep_art(art.lines());
            self.changed = true;
            self.changes += 1;
        }
        if skins {
            return self.acts.push(Act::Art(words.to_vec()));
        }
        for (model, look) in &art.models {
            let look = ["quake", "remastered", "new"][usize::from(*look).min(2)];
            self.print(format!("  {model} {look}"));
        }
    }

    fn alias(&self, name: &str) -> Option<(&String, bool)> {
        let own = self.temporary.get(name);
        let own = own.or_else(|| self.config.aliases.get(name));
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
            return self.queue(&arguments(&body, words), true);
        }
        if name.starts_with(['+', '-']) {
            return; // a "+" alias without its "-", or the reverse: nothing to let go
        }
        if let Some(value) = self.config.get(name) {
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
            return self.acts.push(Act::Forward(line));
        }
        self.print(format!("unknown command: {name} (help lists the commands)"));
    }

    fn define_alias(&mut self, command: &str, words: &[String]) {
        let list = if command == "alias" {
            &mut self.config.aliases
        } else {
            &mut self.temporary
        };
        let Some(name) = words.get(1).map(|n| n.to_ascii_lowercase()) else {
            let all = list.iter().map(|(n, b)| format!("{n} : {b}")).collect();
            return self.listed("aliases", all);
        };
        let body = words[2..].join(" ");
        if !is_name(&name) || !is_text(&body) || list.len() >= 4096 {
            return self.print("alias: invalid name or commands");
        }
        if command == "alias" {
            self.temporary.remove(&name);
            self.changed |= self.config.aliases.insert(name, body.clone()) != Some(body);
        } else {
            self.temporary.insert(name, body);
        }
    }

    fn define_bind(&mut self, words: &[String], rest: &str) {
        let key = words.get(1).and_then(|k| key_name(k));
        let Some(key) = key else {
            return self.print("usage: bind KEY COMMANDS");
        };
        let line = rest.get(key.len()..).unwrap_or_default().trim_start();
        if line.is_empty() {
            let now = self.config.bind(&key).unwrap_or_default();
            let now = format!("{key} = \"{now}\"");
            return self.print(now);
        }
        self.config.binds.insert(key, line.to_owned());
        self.changed = true;
    }

    /// All that Tab can complete.
    pub fn names(&self) -> Vec<String> {
        let known = SETTINGS.iter().chain(VARIABLES).map(|(n, _)| *n);
        let known = known.chain(COMMANDS).map(str::to_owned);
        let own = self.config.aliases.keys().chain(self.server_aliases.keys());
        let macros = MACROS.iter().map(|m| format!("${m}"));
        known.chain(own.cloned()).chain(macros).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(config: &[u8]) -> Shell {
        let mut s = Shell::new(Config::parse(config));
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
            Act::Forward(line) => line,
            other => format!("{other:?}"),
        };
        run(s, line).into_iter().map(forward).collect()
    }

    #[test]
    fn a_fire_key_with_its_weapon() {
        let mut s = shell(
            b"alias +atk \"wfire; +attack\"\nalias -atk \"-attack; weapon 1\"\nalias wfire \"weapon 8 7\"\n\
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
        assert_eq!(s.config.aliases["wfire"], "weapon 2");
        assert_eq!(s.console.lines().last(), Some("two"));
        // pressed and let go within a frame, it is still a shot
        s.key("mouse1", true);
        s.key("mouse1", false);
        s.run(&|_| None);
        assert_eq!(s.play.take().0, 1);
    }

    #[test]
    fn the_art_is_kept() {
        let mut s = shell(b"model_art v_axe new\nmsg_trigger a b\n");
        assert_eq!(run(&mut s, "r_newart 0; model_art armor quake"), []);
        let act = run(&mut s, "weapon_skin rl moderno");
        assert!(matches!(&act[..], [Act::Art(words)] if words.len() == 3));
        run(&mut s, "weapon_skin rl ../x; model_art v_axe off");
        let file = String::from_utf8(s.config.serialize()).unwrap();
        let back = Config::parse(file.as_bytes());
        let lines: Vec<_> = back.art_lines().collect();
        assert_eq!(
            lines,
            [("weapon_skin", "rl moderno"), ("model_art", "armor quake")]
        );
        assert!(file.contains("msg_trigger a b"));
        assert!(PARTS.iter().all(|p| back.text(p) == "0"));
    }

    #[test]
    fn what_goes_to_the_server() {
        let mut s = shell(b"set tp_loc_color \"0\"\nset cl_fakename \"k1l\"\nset cl_fakename_suffix \"{:} \"\nname x\n");
        assert_eq!(sent(&mut s, "say hi \"a b\""), ["say \"hi a b\""]);
        assert_eq!(sent(&mut s, "say_team %h"), ["say_team \"\rk1l{:} 0\""]);
        assert_eq!(sent(&mut s, "Ready; kill"), ["Ready", "kill"]);
        assert_eq!(sent(&mut s, "gl_nothing 1"), [""; 0]);
        s.server_aliases.insert("rules".into(), "cmd 12".into());
        assert_eq!(sent(&mut s, "rules a"), ["12 a"]);
        let line = sent(&mut s, "tp_msgcoming");
        assert!(
            line[0].starts_with("say_team \"\rk1l{:} coming \u{10}{someplace}\u{11}"),
            "{line:?}"
        );
        s.state.connected = false;
        assert_eq!(sent(&mut s, "ready"), [""; 0]);
    }

    #[test]
    fn variables_and_scripts() {
        let mut s = shell(b"");
        run(
            &mut s,
            "fov 110; set own 3; inc own 2; toggle r_fastsky; set_calc x $own * 4",
        );
        assert_eq!(s.config.int("fov"), 110);
        assert_eq!(s.config.text("own"), "5");
        assert_eq!(s.config.text("x"), "20");
        assert!(s.config.is_on("r_fastsky") && s.changed);
        run(&mut s, "if $own > 4 then set y a else set y b");
        assert_eq!(s.config.text("y"), "a");
        run(&mut s, "bind F say \"a; b\"; wait; set y c");
        assert_eq!(s.config.binds["f"], "say a; b");
        assert_eq!(s.config.text("y"), "a");
        s.run(&|_| None);
        assert_eq!(s.config.text("y"), "c");
        run(&mut s, "alias loop loop; loop");
        assert!(
            s.console
                .lines()
                .any(|l| l.contains("calls itself") || l.contains("call itself"))
        );
        let info = run(&mut s, "name me; color 4 5");
        assert_eq!(info.len(), 3);
        assert_eq!(info[2], Act::Info("bottomcolor".into(), "5".into()));
        s.add("exec a.cfg");
        s.run(&|name| (name == "a.cfg").then(|| b"set z 1\nset w 2".to_vec()));
        assert_eq!((s.config.text("z"), s.config.text("w")), ("1", "2"));
    }

    #[test]
    fn swims_up_with_the_jump_key() {
        let mut s = shell(b"");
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
