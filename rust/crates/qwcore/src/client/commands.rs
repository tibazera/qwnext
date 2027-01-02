//! The commands of ezQuake that scripts use less: those that change texts, lists and names, and the rules of some settings.
//! What needs the program goes to it as [`Act::Do`].

use regex_lite::Regex;

use super::chatfilter::Trigger;
use super::config::{default as usual, is_name, is_text, key_name};
use super::defaults::{SETTINGS, VARIABLES};
use super::script::{fun_chars, leading, number_text};
use super::shell::{Act, Shell};
use super::teamplay::{MACROS, item_names};

/// All the names of this file, for the help and the Tab key; sorted.
pub const MORE: &[&str] = &[
    "addserver",
    "alias_in",
    "alias_out",
    "aliasedit",
    "aliaslist",
    "allskins",
    "b_switch",
    "bindedit",
    "calc_fov",
    "cam_angles",
    "cam_pos",
    "cfg_delete",
    "cfg_discard",
    "cfg_menu",
    "cfg_new",
    "cfg_next",
    "cfg_rename",
    "cfg_reset",
    "clipboard",
    "cmdlist",
    "cmdlist_re",
    "connectbr",
    "cvar_in",
    "cvar_out",
    "cvar_reset",
    "cvar_reset_re",
    "cvaredit",
    "cvarlist",
    "cvarlist_re",
    "demo_next",
    "demo_playlist_next",
    "demo_playlist_prev",
    "demo_prev",
    "demo_viewer",
    "describe",
    "dns",
    "eval",
    "find",
    "find_and_follow",
    "hud_editor",
    "hud_fps_min_reset",
    "hud_preset",
    "ignore",
    "ignore_id",
    "ignore_team",
    "ignorelist",
    "loadloc",
    "macrolist",
    "match_forcestart",
    "match_save",
    "menu_jump",
    "move",
    "msg_trigger",
    "observebr",
    "password",
    "place",
    "qwurl",
    "race_pick",
    "race_watch",
    "races",
    "rcon",
    "rotate",
    "s_restart",
    "sb_refresh",
    "set_alias_str",
    "set_bind_str",
    "set_eval",
    "set_ex",
    "set_ex2",
    "set_tp",
    "shownick",
    "showskins",
    "sizedown",
    "sizeup",
    "speedjump",
    "toggle_re",
    "togglehud",
    "togglespec",
    "tp_pickup",
    "tp_point",
    "tp_took",
    "unalias_re",
    "unaliasall",
    "unignore",
    "unignore_id",
    "unignore_team",
    "unignoreall",
    "unignoreall_team",
    "unset",
    "unset_re",
    "user",
    "userinfo",
    "version",
    "vid_displaylist",
    "vid_gfxinfo",
    "vid_modelist",
    "vid_restart",
    "viewalias",
    "w_switch",
];

/// Those that only the program can do.
pub const PROGRAM: &[&str] = &[
    "cam_angles",
    "cam_pos",
    "cfg_delete",
    "cfg_discard",
    "cfg_menu",
    "cfg_new",
    "cfg_next",
    "cfg_rename",
    "cfg_reset",
    "clipboard",
    "connectbr",
    "demo_next",
    "demo_playlist_next",
    "demo_playlist_prev",
    "demo_prev",
    "demo_viewer",
    "dns",
    "find",
    "find_and_follow",
    "hud_editor",
    "hud_fps_min_reset",
    "hud_preset",
    "loadloc",
    "match_forcestart",
    "match_save",
    "observebr",
    "qwurl",
    "race_pick",
    "race_watch",
    "races",
    "rcon",
    "rotate",
    "sb_refresh",
    "shownick",
    "showskins",
    "speedjump",
    "togglespec",
    "user",
    "userinfo",
    "vid_displaylist",
    "vid_gfxinfo",
    "vid_modelist",
];

/// `calculate` of a whole text: `or`, `and`, comparisons, sums, products, `-`, `!` and brackets, with names of settings.
pub fn evaluate(text: &str, value: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut e = Eval {
        rest: text,
        value,
        depth: 0,
    };
    let known = text.len() <= 1024;
    let v = known.then(|| e.level(0)).flatten()?;
    let good = e.rest.trim_start().is_empty() && v.is_finite() && v.abs() <= 1e15;
    good.then(|| number_text(v))
}

struct Eval<'a> {
    rest: &'a str,
    value: &'a dyn Fn(&str) -> Option<String>,
    depth: u32,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.'
}

impl Eval<'_> {
    fn took(&mut self, op: &str) -> bool {
        self.rest = self.rest.trim_start();
        let Some(after) = self.rest.strip_prefix(op) else {
            return false;
        };
        if op.starts_with(char::is_alphabetic) && after.starts_with(is_word) {
            return false;
        }
        self.rest = after;
        true
    }

    fn one(&mut self) -> Option<f64> {
        if self.took("-") {
            return Some(-self.level(5)?);
        }
        if self.took("!") {
            return Some(f64::from(u8::from(self.level(5)? == 0.0)));
        }
        if self.took("(") {
            let v = self.level(0)?;
            return self.took(")").then_some(v);
        }
        self.rest = self.rest.trim_start();
        let end = self.rest.find(|c| !is_word(c)).unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        // "inf" and "nan" are names here
        let number = |t: &str| {
            let digits = t.trim_start_matches(['-', '+']);
            let digits = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.');
            t.parse::<f64>().ok().filter(|_| digits)
        };
        number(word).or_else(|| number((self.value)(&word.to_ascii_lowercase())?.trim()))
    }

    /// 0 or, 1 and, 2 comparisons, 3 sums, 4 products, 5 one value.
    fn level(&mut self, n: u32) -> Option<f64> {
        self.depth += 1;
        if self.depth > 400 {
            return None;
        }
        let out = if n >= 5 { self.one() } else { self.chain(n) };
        self.depth -= 1;
        out
    }

    fn chain(&mut self, n: u32) -> Option<f64> {
        const OPS: [&[&str]; 5] = [
            &["||", "or"],
            &["&&", "and"],
            &["<=", ">=", "==", "!=", "<", ">"],
            &["+", "-"],
            &["*", "/", "%"],
        ];
        let truth = |t: bool| f64::from(u8::from(t));
        let mut a = self.level(n + 1)?;
        loop {
            let ops = OPS[n as usize];
            let Some(op) = ops.iter().find(|op| self.took(op)) else {
                return Some(a);
            };
            let b = self.level(n + 1)?;
            a = match *op {
                "||" | "or" => truth(a != 0.0 || b != 0.0),
                "&&" | "and" => truth(a != 0.0 && b != 0.0),
                "<=" => truth(a <= b),
                ">=" => truth(a >= b),
                "==" => truth(a == b),
                "!=" => truth(a != b),
                "<" => truth(a < b),
                ">" => truth(a > b),
                "+" => a + b,
                "-" => a - b,
                "*" => a * b,
                _ if b == 0.0 => return None,
                "/" => a / b,
                _ => a % b,
            };
        }
    }
}

/// A list of `tp_took` and the like after some words: with signs they change it, without they replace it.
fn edit_items(now: &str, words: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    if words.first().is_some_and(|w| w.starts_with(['+', '-'])) {
        let bare = |w: &str| w.trim_start_matches(['+', '-']).to_ascii_lowercase();
        let said: Vec<_> = words.iter().map(|w| bare(w)).collect();
        let mut sign = '+';
        for word in now.split_whitespace() {
            if let Some(first) = word.chars().next().filter(|c| matches!(c, '+' | '-')) {
                sign = first;
            }
            // what is said again goes to its new place, so that the text does not grow for ever
            let word = bare(word);
            if !said.contains(&word) {
                let plain = sign == '+' && out.is_empty();
                out.push(if plain { word } else { format!("{sign}{word}") });
            }
        }
    }
    out.extend(words.iter().map(|w| w.to_ascii_lowercase()));
    out.join(" ")
}

/// The names that a pattern of a player finds.
fn matching(pattern: &str, names: impl Iterator<Item = String>) -> Option<Vec<String>> {
    if pattern.is_empty() || pattern.len() > 128 {
        return None;
    }
    let pattern = Regex::new(pattern).ok()?;
    Some(names.filter(|n| pattern.is_match(n)).collect())
}

/// Some settings have a say in the game of the others: what they must be, and what is told aloud. False: not now, or not so.
pub(super) fn may_set(s: &mut Shell, name: &str, value: &str) -> bool {
    let playing = s.state.connected && !s.state.spectator;
    let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
    let number = value.parse::<u32>().ok().filter(|_| digits);
    let (most, said) = match name {
        "rate" => {
            let good = number.is_some_and(|n| (500..=300_000).contains(&n));
            if !good {
                s.print("rate: 500 to 300000");
            }
            return good;
        }
        "cl_socd" => {
            let state = if value == "0" { "off" } else { "on" };
            (3, format!("side step aid (strafescript): {state}"))
        }
        "cl_delay_packet" => (150, format!("delay packet: adding {value} ms")),
        "cl_delay_packet_target" => (155, format!("delay packet: target ping {value} ms")),
        _ => return true,
    };
    if number.is_none_or(|n| n > most) {
        s.print(format!("{name}: 0 to {most}"));
        return false;
    }
    if playing && !s.state.standby {
        s.print(format!("{name}: not during the match"));
        return false;
    }
    if playing {
        let off = value == "0" && name != "cl_socd";
        let said = if off { "delay packet: off" } else { &said };
        s.acts.push(Act::Forward(format!("say \"{said}\"")));
    }
    true
}

fn variables(s: &Shell) -> impl Iterator<Item = String> {
    s.config.variables().map(|(n, _)| n.to_owned())
}

/// False: not one of these.
pub(super) fn run(s: &mut Shell, name: &str, words: &[String]) -> bool {
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    let low = |at: usize| word(at).to_ascii_lowercase();
    let rest = words[1..].join(" ");
    let usage = |s: &mut Shell, how: &str| s.print(format!("usage: {name} {how}"));
    if PROGRAM.binary_search(&name).is_ok() {
        s.acts.push(Act::Do(words.to_vec()));
        return true;
    }
    match name {
        "menu_jump" => s.acts.push(Act::Menu("jump")),
        "version" => s.print(format!("QWNext {} (Rust)", crate::VERSION)),
        "vid_restart" | "s_restart" => {
            s.print(format!(
                "{name}: not needed, every setting takes effect at once"
            ));
        }
        "set_tp" if words.len() > 2 => s.set(word(1), &words[2..].join(" ")),
        "set" | "seta" if low(1) == "cl_idrive" && words.len() == 3 => s.set("cl_socd", word(2)),
        "set_ex" | "set_ex2" => {
            if words.len() != 3 {
                usage(s, "NAME VALUE");
                return true;
            }
            let text = s.team.letters(&s.config, word(2));
            let text = if name == "set_ex" {
                fun_chars(&text, false)
            } else {
                text
            };
            s.set(word(1), &text);
        }
        "set_alias_str" | "set_bind_str" => {
            let alias = name == "set_alias_str";
            let text = match (alias, key_name(word(2))) {
                (true, _) => s.alias(&low(2)).map(|a| a.0.clone()),
                (_, Some(key)) => Some(s.config.bind(&key).unwrap_or_default().to_owned()),
                _ => None,
            };
            match text {
                _ if words.len() != 3 => usage(s, if alias { "NAME ALIAS" } else { "NAME KEY" }),
                Some(text) => s.set(word(1), &text),
                None => s.print(format!("{name}: there is no {}", word(2))),
            }
        }
        "aliasedit" | "bindedit" | "cvaredit" => {
            let (command, now) = match name {
                "aliasedit" => ("alias", s.config.aliases.get(&low(1)).cloned()),
                "bindedit" => ("bind", s.config.bind(&low(1)).map(str::to_owned)),
                _ => ("set", s.config.get(&low(1)).map(str::to_owned)),
            };
            if words.len() != 2 || name == "bindedit" && key_name(word(1)).is_none() {
                usage(s, "NAME");
                return true;
            }
            let now = now.unwrap_or_default();
            s.console.write(&format!("{command} {} \"{now}\"", low(1)));
            s.acts.push(Act::Do(vec!["edit".to_owned()]));
        }
        "eval" => {
            let value = |n: &str| s.config.get(n).map(str::to_owned);
            let v = evaluate(&rest, &value);
            s.print(v.unwrap_or(format!("eval: not understood: {rest}")));
        }
        "set_eval" if words.len() > 2 => {
            let sum = words[2..].join(" ");
            let value = |n: &str| s.config.get(n).map(str::to_owned);
            match evaluate(&sum, &value) {
                Some(v) => s.set(word(1), &v),
                None => s.print(format!("set_eval: not understood: {sum}")),
            }
        }
        "cmdlist" => {
            let mut all: Vec<_> = s.commands().map(str::to_owned).collect();
            all.sort_unstable();
            s.listed("commands", all);
        }
        "cmdlist_re" | "cvarlist_re" | "unalias_re" | "unset_re" | "cvar_reset_re"
        | "toggle_re" => {
            let found = match name {
                "cmdlist_re" => matching(word(1), s.commands().map(str::to_owned)),
                "unalias_re" => matching(word(1), s.config.aliases.keys().cloned()),
                _ => matching(word(1), variables(s)),
            };
            let Some(found) = found.filter(|_| words.len() == 2) else {
                usage(s, "PATTERN");
                return true;
            };
            for n in found {
                match name {
                    "cmdlist_re" => s.print(n),
                    "cvarlist_re" => s.print(format!("{n} \"{}\"", s.config.text(&n))),
                    "toggle_re" => {
                        let on = s.config.is_on(&n);
                        s.set(&n, if on { "0" } else { "1" });
                    }
                    "unalias_re" => {
                        s.config.aliases.remove(&n);
                        s.changed = true;
                    }
                    _ => reset(s, &n),
                }
            }
        }
        "cvarlist" => {
            let part = rest.to_ascii_lowercase();
            let all = s.config.variables().filter(|(n, _)| n.contains(&part));
            let mut all: Vec<_> = all.map(|(n, v)| format!("{n} \"{v}\"")).collect();
            all.sort_unstable();
            s.listed("settings", all);
        }
        "cvar_reset" => {
            if s.config.get(&low(1)).is_none() || words.len() != 2 {
                usage(s, "NAME");
            } else {
                reset(s, &low(1));
            }
        }
        "cvar_in" | "cvar_out" | "alias_in" | "alias_out" => splice(s, name, words),
        "describe" => {
            let n = low(1);
            let text = if let Some(value) = s.config.get(&n) {
                let usual = usual(&n).map(|d| format!(", default \"{d}\""));
                format!("{n} \"{value}\"{}", usual.unwrap_or_default())
            } else if let Some((body, _)) = s.alias(&n) {
                format!("{n}: an alias, \"{body}\"")
            } else if s.commands().any(|c| c == n) {
                format!("{n}: a command")
            } else {
                format!("describe: there is no {n}")
            };
            s.print(text);
        }
        "viewalias" => {
            let text = match s.alias(&low(1)) {
                Some((body, _)) => format!("{} : \"{body}\"", low(1)),
                None => format!("viewalias: there is no {}", word(1)),
            };
            s.print(text);
        }
        "aliaslist" => {
            let all = s.config.aliases.iter();
            let all = all.map(|(n, b)| format!("{n} : {b}")).collect();
            s.listed("aliases", all);
        }
        "unaliasall" => {
            s.temporary.clear();
            s.config.aliases.clear();
            s.changed = true;
        }
        "macrolist" => {
            let part = low(1);
            let mut names: Vec<&str> = MACROS.to_vec();
            names.extend(s.facts.keys());
            names.sort_unstable();
            names.dedup();
            for n in names.into_iter().filter(|n| n.contains(&part)) {
                let text = s.filled(&format!("${n}"));
                s.print(format!("${n}  {text}"));
            }
        }
        "calc_fov" => {
            let old = leading(word(1));
            if old > 0.0 && old < 180.0 {
                let new = ((old / 2.0).to_radians().tan() / 1.2).atan().to_degrees() * 2.0;
                s.print(format!("use fov {new:.0}"));
            } else {
                usage(s, "OLD_FOV");
            }
        }
        "sizeup" | "sizedown" => {
            let by = if name == "sizeup" { 10.0 } else { -10.0 };
            let size = (f64::from(s.config.number("scr_viewsize")) + by).clamp(30.0, 120.0);
            s.set("scr_viewsize", &number_text(size));
        }
        "togglehud" | "move" | "place" => hud(s, name, words),
        "tp_took" | "tp_pickup" | "tp_point" => {
            let now = s.config.text(name).to_owned();
            if words.len() > 1 {
                s.set(name, &edit_items(&now, &words[1..]));
            } else {
                s.print(format!("{name}: {}", item_names(&now, name == "tp_point")));
            }
        }
        "w_switch" | "b_switch" => {
            if words.len() == 2 {
                s.add(&format!("setinfo {name} \"{}\"", word(1)));
            } else {
                let now = s.config.info.get(name).map_or("8", String::as_str);
                s.print(format!("{name} {now}"));
            }
        }
        "allskins" if words.len() == 2 => {
            s.set("teamskin", word(1));
            s.set("enemyskin", word(1));
        }
        "password" => {
            let text = if rest == "none" { "" } else { &rest };
            s.password = text.to_owned();
            s.print(if text.is_empty() {
                "password: none"
            } else {
                "password: kept until the program closes, for the next connection"
            });
        }
        "addserver" => {
            let at = if word(1).contains(':') {
                word(1).to_owned()
            } else {
                format!("{}:27500", word(1))
            };
            if words.len() != 2 || !is_name(&at) || s.config.favourites.len() >= 128 {
                usage(s, "HOST[:PORT]");
            } else {
                s.print(format!("{at} is among the favourites"));
                s.config.favourites.insert(at);
                s.changed = true;
            }
        }
        "ignorelist" => {
            let players = s.chat.players.iter().map(|n| format!("player  {n}"));
            let teams = s.chat.teams.iter().map(|n| format!("team  {n}"));
            let all = players.chain(teams).collect();
            s.listed("ignored", all);
        }
        "unignoreall" => s.chat.players.clear(),
        "unignoreall_team" => s.chat.teams.clear(),
        "ignore" | "unignore" | "ignore_id" | "unignore_id" | "ignore_team" | "unignore_team" => {
            ignore(s, name, &rest);
        }
        "msg_trigger" => {
            if words.len() > 2 {
                match Trigger::read(&words[1..]) {
                    Some(new) => {
                        s.config.triggers.retain(|t| t.alias != new.alias);
                        if s.config.triggers.len() < 1024 {
                            s.config.triggers.push(new);
                        }
                        s.changed = true;
                    }
                    None => usage(s, "ALIAS \"TEXT\" [-l LEVEL 0-3]"),
                }
                return true;
            }
            let wanted = low(1);
            let all = s.config.triggers.iter();
            let all = all.filter(|t| wanted.is_empty() || t.alias == wanted);
            let all = all.map(Trigger::line).collect();
            s.listed("triggers", all);
        }
        _ => return false,
    }
    true
}

fn reset(s: &mut Shell, name: &str) {
    s.config.unset(name);
    s.changed = true;
    s.changes += 1;
}

/// `cvar_in NAME PIECE [OPTIONS]` and its three sisters: a text put in another, or taken out of it.
fn splice(s: &mut Shell, name: &str, words: &[String]) {
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    let low = |at: usize| word(at).to_ascii_lowercase();
    let (alias, goes_in) = (name.starts_with('a'), name.ends_with("_in"));
    let options = leading(word(3)) as u32;
    let text = if alias {
        s.config.aliases.get(&low(1)).cloned()
    } else {
        s.config.get(&low(1)).map(str::to_owned)
    };
    let text = text.or_else(|| (goes_in && options & 8 != 0).then(String::new));
    let piece = s.config.get(&low(2)).map(str::to_owned);
    let (Some(text), Some(piece)) = (text, piece) else {
        return s.print(format!("usage: {name} NAME VARIABLE [OPTIONS]"));
    };
    let at = text.find(&piece);
    let new = match (goes_in, at) {
        (true, Some(_)) if options & 2 != 0 => None,
        (true, _) if options & 1 != 0 => Some(text + &piece),
        (true, _) => Some(piece + &text),
        (false, None) => None,
        (false, Some(_)) if options & 1 != 0 => Some(text),
        (false, Some(_)) => Some(text.replacen(&piece, "", 1)),
    };
    match new {
        Some(new) if !alias => s.set(word(1), &new),
        Some(new) if is_text(&new) && is_name(word(1)) => {
            s.config.aliases.insert(low(1), new);
            s.changed = true;
        }
        Some(_) => s.print(format!("{name}: invalid name or commands")),
        None if goes_in && options & 4 != 0 => s.print(format!("{name}: already there")),
        None if !goes_in && options & 2 == 0 => s.print(format!("{name}: not found")),
        None => {}
    }
}

/// An element of the HUD by its name.
fn hud(s: &mut Shell, name: &str, words: &[String]) {
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    let low = word(1).to_ascii_lowercase();
    let of = format!("hud_{low}_");
    let element = s.config.get(&format!("{of}show")).is_some();
    let number = |text: &str| number_text(leading(text));
    match (name, words.len()) {
        ("togglehud", 2) if element || s.config.get(&low).is_some() => {
            let target = if element { format!("{of}show") } else { low };
            let on = s.config.is_on(&target);
            s.set(&target, if on { "0" } else { "1" });
        }
        ("move", 2) if element => {
            let at = ["x", "y"].map(|k| s.config.text(&format!("{of}pos_{k}")).to_owned());
            s.print(format!("{low} {} {}", at[0], at[1]));
        }
        ("move", 4) if element => {
            s.set(&format!("{of}pos_x"), &number(word(2)));
            s.set(&format!("{of}pos_y"), &number(word(3)));
        }
        ("place", 3) if element => {
            s.set(&format!("{of}place"), &word(2).to_ascii_lowercase());
        }
        _ => {
            let how = match name {
                "move" => "ELEMENT [X Y]",
                "place" => "ELEMENT AREA",
                _ => "ELEMENT",
            };
            s.print(format!("usage: {name} {how}"));
        }
    }
}

fn ignore(s: &mut Shell, name: &str, whom: &str) {
    let (team, off) = (name.ends_with("_team"), name.starts_with('u'));
    // a number is a player of the server, whose name the program knows: it comes back with that
    if !team
        && !whom.is_empty()
        && whom.bytes().all(|b| b.is_ascii_digit())
        && !s.chat.players.contains(whom)
    {
        let name = if off { "unignore" } else { "ignore" };
        let act = Act::Do(vec![name.to_owned(), whom.to_owned()]);
        return s.acts.push(act);
    }
    let list = if team {
        &mut s.chat.teams
    } else {
        &mut s.chat.players
    };
    let text = if whom.is_empty() {
        format!("usage: {name} {}", if team { "TEAM" } else { "PLAYER" })
    } else if off && whom == "all" {
        list.clear();
        "nobody is ignored".to_owned()
    } else if off && list.remove(whom) {
        format!("{whom} is heard again")
    } else if off {
        format!("{whom} was not ignored")
    } else if list.len() < 64 {
        list.insert(whom.to_owned());
        format!("{whom} is ignored")
    } else {
        "too many are ignored".to_owned()
    };
    s.print(text);
}

/// The settings of both tables.
pub fn known() -> impl Iterator<Item = &'static str> {
    SETTINGS.iter().chain(VARIABLES).map(|(n, _)| *n)
}

#[cfg(test)]
mod tests {
    use super::super::config::Config;
    use super::*;

    fn run(s: &mut Shell, line: &str) -> Vec<Act> {
        s.add(line);
        s.run(&|_| None);
        s.take_acts()
    }

    fn last(s: &Shell) -> String {
        s.console.lines().last().unwrap_or_default().to_owned()
    }

    #[test]
    fn the_lists_are_sorted() {
        assert!(MORE.is_sorted() && PROGRAM.is_sorted());
        assert!(PROGRAM.iter().all(|n| MORE.contains(n)));
    }

    #[test]
    fn sums() {
        let value = |n: &str| (n == "a").then(|| "4".to_owned());
        let of = |t: &str| evaluate(t, &value);
        assert_eq!(of("1 + 2 * (a - 1)").as_deref(), Some("7"));
        assert_eq!(of("a >= 4 and !(a == 5) or 0").as_deref(), Some("1"));
        assert_eq!(of("-a % 3").as_deref(), Some("-1"));
        for bad in ["", "1 +", "b", "1 / 0", "inf", "(1", "1 2"] {
            assert_eq!(of(bad), None, "{bad}");
        }
        assert_eq!(of(&"(".repeat(1000)), None);
    }

    #[test]
    fn texts_and_lists() {
        let mut s = Shell::new(Config::parse(
            b"alias a \"x; y\"\nset one \"b\"\nset two \"abc\"\n",
        ));
        run(
            &mut s,
            "set_alias_str t a; set_bind_str k w; set_eval n 2 * 3",
        );
        assert_eq!(s.config.text("t"), "x; y");
        assert_eq!((s.config.text("k"), s.config.text("n")), ("+forward", "6"));
        run(&mut s, "cvar_out two one; cvar_in one two 1");
        assert_eq!((s.config.text("two"), s.config.text("one")), ("ac", "bac"));
        run(&mut s, "tp_took ra ya; tp_took -ya +quad");
        assert_eq!(s.config.text("tp_took"), "ra -ya +quad");
        run(
            &mut s,
            "toggle_re ^r_fast; cvar_reset r_fastsky; describe r_fastturb",
        );
        assert_eq!(last(&s), "r_fastturb \"1\", default \"0\"");
        assert!(!s.config.is_on("r_fastsky"));
        run(
            &mut s,
            "msg_trigger go \"begins\" -l 1; msg_trigger go \"start\"; calc_fov 90",
        );
        assert_eq!(s.config.triggers.len(), 1);
        assert_eq!(last(&s), "use fov 80");
        let act = run(&mut s, "aliasedit a");
        assert_eq!(act, [Act::Do(vec!["edit".into()])]);
        assert_eq!(s.console.input, "alias a \"x; y\"");
    }

    #[test]
    fn who_is_ignored() {
        let mut s = Shell::new(Config::default());
        let act = run(&mut s, "ignore bob b; ignore 12; ignore_team red");
        assert_eq!(act, [Act::Do(vec!["ignore".into(), "12".into()])]);
        assert!(s.chat.players.contains("bob b") && s.chat.teams.contains("red"));
        run(&mut s, "unignore all; unignoreall_team");
        assert!(s.chat.players.is_empty() && s.chat.teams.is_empty());
    }

    #[test]
    fn what_the_others_are_told() {
        let mut s = Shell::new(Config::default());
        run(&mut s, "set rate 5; cl_socd 9");
        assert_eq!((s.config.int("rate"), s.config.int("cl_socd")), (25000, 0));
        assert_eq!(run(&mut s, "cl_socd 1"), []);
        s.state.connected = true;
        assert_eq!(run(&mut s, "cl_socd 2"), []);
        assert_eq!(s.config.int("cl_socd"), 1);
        s.state.standby = true;
        let said = run(&mut s, "set cl_idrive 0");
        assert_eq!(
            said,
            [Act::Forward(
                "say \"side step aid (strafescript): off\"".into()
            )]
        );
    }
}
