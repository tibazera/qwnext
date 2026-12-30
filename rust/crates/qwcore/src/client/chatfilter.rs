//! What to do with a line of the server before it is shown: leave out the chat of ignored players, name the sound that it
//! rings with, and find the aliases that `msg_trigger` ties to it.

use std::collections::{BTreeSet, VecDeque};

use super::config::Config;

/// `cl_floodprot`: at most some messages in a time, so that the server does not silence the player.
#[derive(Debug, Default)]
pub struct FloodGuard {
    sent: VecDeque<f64>,
}

impl FloodGuard {
    /// Seconds until the next one may go.
    pub fn wait(&self, now: f64, most: usize, span: f64) -> f64 {
        if most == 0 || span <= 0.0 {
            return 0.0;
        }
        let first = self.sent.len().checked_sub(most);
        first.map_or(0.0, |at| (self.sent[at] + span * 1.02 - now).max(0.0))
    }

    pub fn sent(&mut self, now: f64) {
        self.sent.push_back(now);
        if self.sent.len() > 32 {
            self.sent.pop_front();
        }
    }
}

/// `cl_sayfilter_coloredtext`: a message without its colours.
pub fn without_colors(text: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(&c) = letters.get(i) {
        let hex = |r: std::ops::Range<usize>| {
            letters
                .get(r)
                .is_some_and(|h| h.iter().all(char::is_ascii_hexdigit))
        };
        i += match (c, letters.get(i + 1)) {
            ('{' | '}', _) => 1,
            ('&', Some('c')) if hex(i + 2..i + 5) => 5,
            ('&', Some('r')) => 2,
            _ => {
                out.push(c);
                1
            }
        };
    }
    out
}

/// `#0:qtv_say:#12:bob: hi`, how a QTV passes on the chat of who watches: `[QTV] bob: hi`. Anything else comes back as it was.
pub fn qtv_chat(text: &str) -> String {
    let (mut rest, mut who, mut game) = (text, None, false);
    while let Some(tail) = rest.strip_prefix('#') {
        let digits = tail.len() - tail.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let Some(tail) = tail[digits..].strip_prefix(':').filter(|_| digits > 0) else {
            break;
        };
        let Some((name, after)) = tail.split_once(':') else {
            break;
        };
        if name.starts_with("qtv_say") {
            game = name.ends_with("_game");
        } else {
            who = Some(tail);
            // the name; more of them when proxies are chained
            if !after.starts_with(" #") {
                break;
            }
        }
        rest = after.strip_prefix(' ').unwrap_or(after);
    }
    match who {
        None => text.to_owned(),
        Some(who) if game => format!("[QTV to the game] {who}"),
        Some(who) => format!("[QTV] {who}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    All,
    Team,
    Spectators,
}

/// Who said what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub kind: Kind,
    /// Among the names.
    pub slot: usize,
    pub text: String,
}

/// `name: text`, `(name): text` and `[SPEC] name: text`. Of two names that fit, the longer one.
pub fn read_chat(plain: &str, names: &[String]) -> Option<Said> {
    let fits = names.iter().enumerate().filter(|(_, n)| !n.is_empty());
    let fits = fits.filter_map(|(slot, name)| {
        let heads = [
            (Kind::All, format!("{name}: ")),
            (Kind::Team, format!("({name}): ")),
            (Kind::Spectators, format!("[SPEC] {name}: ")),
        ];
        let (kind, text) = heads
            .iter()
            .find_map(|(kind, head)| Some((*kind, plain.strip_prefix(head.as_str())?)))?;
        let said = Said {
            kind,
            slot,
            text: text.to_owned(),
        };
        Some((name.len(), said))
    });
    fits.max_by_key(|(length, said)| (*length, std::cmp::Reverse(said.slot)))
        .map(|(_, said)| said)
}

/// The `s_*` setting that rings for a line of the chat. `custom` is `s_chat_custom`: 0 never, 1 always, 2 only for the team.
pub fn chat_sound(kind: Option<Kind>, from_spectator: bool, custom: i32) -> Option<&'static str> {
    if custom == 0 || custom == 2 && kind != Some(Kind::Team) {
        return None;
    }
    Some(match kind {
        None => "s_otherchat",
        Some(Kind::Spectators) => "s_spec",
        _ if from_spectator => "s_spec",
        Some(Kind::Team) => "s_mm2",
        Some(Kind::All) => "s_mm1",
    })
}

/// The game as the filter needs it: names and teams by slot.
#[derive(Clone, Copy, Debug)]
pub struct Room<'a> {
    pub names: &'a [String],
    pub teams: &'a [String],
    /// Our slot, when we play.
    pub me: Option<usize>,
    pub team_game: bool,
}

#[derive(Debug, Default)]
pub struct ChatFilter {
    /// Ignored, by name.
    pub players: BTreeSet<String>,
    pub teams: BTreeSet<String>,
    /// For `ignore_flood`.
    recent: VecDeque<(f64, String)>,
}

impl ChatFilter {
    pub fn hides(&mut self, plain: &str, room: &Room<'_>, now: f64, c: &Config) -> bool {
        let Some(said) = read_chat(plain, room.names) else {
            return false;
        };
        if Some(said.slot) == room.me {
            return false;
        }
        let team_at = |slot: usize| room.teams.get(slot).map_or("", String::as_str);
        let team = team_at(said.slot);
        // the team is heard unless ignore_mode says otherwise
        if said.kind != Kind::Team || c.is_on("ignore_mode") {
            let spectators = c.int("ignore_spec");
            if said.kind == Kind::Spectators
                && (spectators == 2 || spectators == 1 && room.me.is_some())
            {
                return true;
            }
            if self.players.contains(&room.names[said.slot])
                || !team.is_empty() && self.teams.contains(team)
            {
                return true;
            }
            let opponent = room
                .me
                .is_some_and(|me| !room.team_game || team != team_at(me));
            if c.is_on("ignore_opponents") && said.kind == Kind::All && opponent {
                return true;
            }
        }
        let flood = c.int("ignore_flood");
        if flood == 2 || flood == 1 && said.kind != Kind::Team {
            let keep = f64::from(c.number("ignore_flood_duration"));
            self.recent.retain(|(at, _)| now >= *at && now - at < keep);
            if self.recent.iter().any(|(_, line)| line == plain) {
                return true;
            }
            self.recent.push_back((now, plain.to_owned()));
            if self.recent.len() > 32 {
                self.recent.pop_front();
            }
        }
        false
    }
}

/// `msg_trigger ALIAS "TEXT" [-l LEVEL]`: the alias runs when the server prints the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub alias: String,
    pub text: String,
    pub level: u8,
}

impl Trigger {
    /// The words after the command.
    pub fn read(words: &[String]) -> Option<Trigger> {
        let (alias, text) = (words.first()?, words.get(1)?);
        let level = match words.get(2).map(String::as_str) {
            None => 2,
            Some("-l") => words.get(3)?.parse().ok().filter(|l| *l <= 3)?,
            Some(_) => return None,
        };
        let good =
            super::config::is_name(alias) && super::config::is_text(text) && !text.is_empty();
        good.then(|| Trigger {
            alias: alias.to_ascii_lowercase(),
            text: text.clone(),
            level,
        })
    }

    pub fn line(&self) -> String {
        format!(
            "msg_trigger {} \"{}\" -l {}",
            self.alias, self.text, self.level
        )
    }
}

/// Questions that another player's program answers: a trigger on them could fake the answer.
const QUESTIONS: [&str; 9] = [
    "f_version",
    "f_skins",
    "f_fakeshaft",
    "f_server",
    "f_scripts",
    "f_cmdline",
    "f_system",
    "f_speed",
    "f_modified",
];

/// The aliases to run for a line, in the order they were made.
pub fn triggered<'a>(triggers: &'a [Trigger], level: u8, text: &str) -> Vec<&'a str> {
    if level == 3 && QUESTIONS.iter().any(|q| text.contains(q)) {
        return Vec::new();
    }
    let fits = triggers
        .iter()
        .filter(|t| t.level == level && text.contains(&t.text));
    fits.map(|t| t.alias.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ["bob", "bob: x", "al", "eye"].map(str::to_owned).to_vec()
    }

    #[test]
    fn who_said_it() {
        let read = |line| read_chat(line, &names()).map(|s| (s.kind, s.slot, s.text));
        assert_eq!(read("bob: hi"), Some((Kind::All, 0, "hi".into())));
        assert_eq!(read("bob: x: hi"), Some((Kind::All, 1, "hi".into())));
        assert_eq!(read("(al): rl"), Some((Kind::Team, 2, "rl".into())));
        assert_eq!(
            read("[SPEC] eye: x"),
            Some((Kind::Spectators, 3, "x".into()))
        );
        assert_eq!(read("nobody: x"), None);
        assert_eq!(chat_sound(Some(Kind::Team), false, 2), Some("s_mm2"));
        assert_eq!(chat_sound(Some(Kind::All), false, 2), None);
        assert_eq!(chat_sound(Some(Kind::All), true, 1), Some("s_spec"));
        assert_eq!(chat_sound(None, false, 1), Some("s_otherchat"));
    }

    #[test]
    fn a_qtv_passes_the_chat_on() {
        assert_eq!(qtv_chat("#0:qtv_say:#12:bob: hi"), "[QTV] bob: hi");
        assert_eq!(
            qtv_chat("#0:qtv_say_game:#1:p: #7:bob: hi"),
            "[QTV to the game] bob: hi"
        );
        for same in ["bob: hi", "#", "#1", "#1:", "#a:b:c", "#1:qtv_say:x"] {
            assert_eq!(qtv_chat(same), same);
        }
    }

    #[test]
    fn what_is_left_out() {
        let names = names();
        let teams = ["red", "", "red", ""].map(str::to_owned);
        let room = Room {
            names: &names,
            teams: &teams,
            me: Some(2),
            team_game: true,
        };
        let mut f = ChatFilter::default();
        let mut c = Config::default();
        assert!(!f.hides("bob: hi", &room, 0.0, &c));
        c.set("ignore_opponents", "1");
        assert!(!f.hides("bob: hi", &room, 0.0, &c));
        assert!(f.hides("bob: x: hi", &room, 0.0, &c));
        c.set("ignore_spec", "1");
        assert!(f.hides("[SPEC] eye: hi", &room, 0.0, &c));
        c.set("ignore_flood", "1");
        assert!(!f.hides("bob: again", &room, 1.0, &c));
        assert!(f.hides("bob: again", &room, 2.0, &c));
        assert!(!f.hides("bob: again", &room, 9.0, &c));
        f.players.insert("bob".into());
        assert!(f.hides("bob: other", &room, 9.0, &c));
        assert!(!f.hides("(bob): other", &room, 9.0, &c));
        assert!(!f.hides("al: ours", &room, 9.0, &c));
    }

    #[test]
    fn colours_floods_and_triggers() {
        assert_eq!(without_colors("{&cf00a&r}&cxyzb&"), "a&cxyzb&");
        let mut guard = FloodGuard::default();
        for at in 0..4 {
            assert_eq!(guard.wait(f64::from(at) * 0.1, 4, 4.0), 0.0);
            guard.sent(f64::from(at) * 0.1);
        }
        assert!(guard.wait(1.0, 4, 4.0) > 3.0);
        assert_eq!(guard.wait(5.0, 4, 4.0), 0.0);
        let words = |t: &str| super::super::script::split(t);
        let one = Trigger::read(&words("Go \"match begins\" -l 2")).unwrap();
        assert_eq!(one.line(), "msg_trigger go \"match begins\" -l 2");
        assert!(Trigger::read(&words("go text -l 9")).is_none());
        assert!(Trigger::read(&words("go")).is_none());
        let chat = Trigger::read(&words("a f_version -l 3")).unwrap();
        let all = [one, chat];
        assert_eq!(triggered(&all, 2, "The match begins now"), ["go"]);
        assert!(triggered(&all, 3, "x: f_version").is_empty());
    }
}
