//! What the server prints: the chat and its filter, the answers to `f_version`, the messages that run aliases, and the list
//! of who killed whom.

use std::collections::HashMap;

use qwcore::client::chatfilter::{Kind, Room, chat_sound, qtv_chat, read_chat, triggered};
use qwcore::client::config::Config;
use qwcore::client::fchecks;
use qwcore::client::live::Print;
use qwcore::client::obituary::{
    self, Flag, Obituary, color_names, news, read_flag, streak, voted_map,
};
use qwcore::client::scene::is_spectator;
use qwcore::client::script::{leading, plain};
use qwcore::client::shell::{Act, Shell};
use qwcore::proto::consts::MAX_CLIENTS;
use qwcore::proto::svc::Parser;

use super::{Hud, PLATE, is_team_game, name_of, shirts, team_of};
use crate::localtime;
use crate::ui::{Face, LINE, SOFT, Style, TEXT, Ui, WHITE, faded, opaque, style};

/// Seconds until the same question is answered again.
const ANSWER_EVERY: f64 = 20.0;
/// Quad damage among the items, and its glow among the effects of a player.
const QUAD: i32 = 1 << 22;
const BLUE_GLOW: i32 = 64;
const GUNS: [&str; 8] = ["axe", "sg", "ssg", "ng", "sng", "gl", "rl", "lg"];

/// Of the list of the killed.
pub struct Row {
    at: f64,
    left: String,
    /// A weapon, or words between the two.
    what: String,
    right: String,
    colors: [u32; 2],
}

/// Counted from the prints, for one player.
#[derive(Clone, Copy, Default)]
pub struct Tally {
    /// Kills, deaths, teammates killed and suicides.
    pub counts: [u32; 4],
    streak: u32,
    flags: [u32; 3],
}

#[derive(Default)]
pub struct Feed {
    rows: Vec<Row>,
    pub tallies: HashMap<String, Tally>,
    /// When each question was answered.
    answered: HashMap<&'static str, f64>,
    /// For the program to do: sounds.
    pub acts: Vec<Act>,
    /// The game needs its player, who may be in another window.
    pub calls: bool,
    /// "You fragged NAME", and when.
    pub own_frag: (String, f64),
    /// The map that somebody asks for, and when.
    pub voted: (String, f64),
    /// Which course of a race the server says that we are on.
    pub course: Option<i32>,
}

/// "090", each digit from 0 to 9, or "R G B".
pub fn tracker_color(text: &str) -> Option<u32> {
    let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(10)).collect();
    if let ([r, g, b], 3) = (&digits[..], text.len()) {
        return Some(opaque([r, g, b].map(|d| (d * 255 / 9) as u8)));
    }
    let parts: Option<Vec<u8>> = text.split_whitespace().map(|n| n.parse().ok()).collect();
    Some(opaque(parts?.try_into().ok()?))
}

fn rgb(color: u32) -> [u8; 3] {
    let [r, g, b, _] = color.to_be_bytes();
    [r, g, b]
}

/// Who we are for the prints: ourselves, or the one watched.
struct Us {
    names: Vec<String>,
    teams: Vec<String>,
    me: Option<usize>,
    team_game: bool,
}

impl Us {
    fn slot(&self, name: &str) -> Option<usize> {
        let mut all = self.names.iter();
        all.position(|n| n == name).filter(|_| !name.is_empty())
    }

    fn is_me(&self, name: &str) -> bool {
        self.me.is_some() && self.slot(name) == self.me
    }

    /// Us, or our team.
    fn ours(&self, name: &str) -> bool {
        let team = |i: usize| self.teams.get(i).map(String::as_str);
        let mine = self.me.and_then(team);
        let same = |i: usize| self.team_game && team(i) == mine;
        self.me.is_some() && self.slot(name).is_some_and(|i| Some(i) == self.me || same(i))
    }
}

impl Hud {
    /// One line of the server.
    pub fn hear(&mut self, print: &Print, p: &Parser, shell: &mut Shell, now: f64) {
        let all = 0..p.players.len().min(MAX_CLIENTS);
        let us = Us {
            names: all.clone().map(|i| name_of(p, i)).collect(),
            teams: all.map(|i| team_of(p, i)).collect(),
            me: if p.spectator || p.mvd {
                self.watched
            } else {
                Some(p.playernum)
            },
            team_game: is_team_game(p),
        };
        let playing = !p.spectator && !p.mvd;
        let raw = print.raw.trim_end_matches('\n');
        let mut line = raw.to_owned();
        let mut text = print.text.clone();
        if print.level == 3 {
            let own = qtv_chat(raw);
            if own != raw {
                if shell.config.is_on("ignore_qtv") {
                    return;
                }
                text = qwcore::proto::text::readable(&qwcore::client::script::to_bytes(&own));
                line = own;
            }
        }
        // the colours of a line are in codes, which nobody is to read
        let words = plain(text.trim_end());
        if !shell.config.is_on("scr_coloredtext") {
            line = plain(&line);
        }
        if print.level == 3 {
            match self.chat(&words, &us, p, playing, shell) {
                None => return,
                Some(clock) => line = clock + &line,
            }
        }
        self.trigger(print.level, &words, playing, shell);
        if print.level != 3 {
            if let Some(map) = voted_map(&words) {
                self.feed.voted = (map.to_owned(), now);
            }
            if let Some(rest) = words.strip_prefix("route ")
                && rest.contains("[tl:")
            {
                self.feed.course = Some(leading(rest) as i32);
            } else if words.starts_with("Command only available in race mode") {
                self.feed.course = None;
            }
        }
        let c = &shell.config;
        let death = obituary::read(&words, &us.names);
        let hidden = c.is_on("ignore_no_weapon") && words.starts_with("no weapon")
            || c.is_on("ignore_not_enough_ammo") && words.starts_with("not enough ammo");
        if death.is_none() && hidden {
            return;
        }
        let how = c.int("scr_coloredfrags");
        if let Some(o) = death.as_ref().filter(|_| how != 0) {
            let color = |name: &str| {
                let slot = us.slot(name)?;
                let side = if us.ours(name) { "team" } else { "enemy" };
                let own = tracker_color(c.text(&format!("scr_coloredfrags_{side}")));
                Some(match own {
                    Some(own) => rgb(own),
                    None if how == 2 && us.ours(name) => [0x66, 0xdd, 0x88],
                    None if how == 2 => [0xff, 0x77, 0x66],
                    None => rgb(shirts(p, slot, self.palette.as_deref()?)[0]),
                })
            };
            let (killer, victim) = (color(&o.killer), color(&o.victim));
            line = color_names(&line, (&o.killer, killer), (&o.victim, victim));
        }
        // 2: only in the console
        let place = if death.is_some() {
            c.int("con_fragmessages")
        } else {
            1
        };
        if place != 0 {
            shell.console.print(&line);
        }
        if place == 1 {
            self.say(&line, now);
        }
        match death {
            Some(o) => self.died(&o, &us, p, shell, now),
            None if print.level != 3 => self.flag(&words, &us, &shell.config, now),
            None => {}
        }
    }

    /// `None`: nobody is to see it. Else what goes before the line.
    fn chat(
        &mut self,
        words: &str,
        us: &Us,
        p: &Parser,
        playing: bool,
        shell: &mut Shell,
    ) -> Option<String> {
        let room = Room {
            names: &us.names,
            teams: &us.teams,
            me: us.me.filter(|_| playing),
            team_game: us.team_game,
        };
        if shell.chat.hides(words, &room, shell.now, &shell.config) {
            return None;
        }
        let c = &shell.config;
        let said = read_chat(words, &us.names);
        self.feed.calls |= said.as_ref().is_some_and(|s| Some(s.slot) != us.me);
        let watcher = said.as_ref().is_some_and(|s| is_spectator(p, s.slot));
        let kind = said.as_ref().map(|s| s.kind);
        if let Some(name) = chat_sound(kind, watcher, c.int("s_chat_custom")) {
            // a player hears Quake's own sound, whatever the file chosen: as ezQuake does
            let file = match c.text(&format!("{name}_file")) {
                _ if playing => "misc/talk.wav",
                "" => "misc/talk.wav",
                own => own,
            };
            let loud = c.number(&format!("{name}_volume")).clamp(0.0, 1.0);
            if loud > 0.0 {
                self.feed.acts.push(Act::Sound(file.to_owned(), loud));
            }
        }
        if let Some(said) = said.filter(|s| playing && s.kind != Kind::Team)
            && let Some(what) = fchecks::request(&said.text)
            && (what != "f_system" || c.is_on("allow_f_system"))
        {
            let last = self.feed.answered.get(what);
            if last.is_none_or(|at| shell.now - at >= ANSWER_EVERY || shell.now < *at) {
                self.feed.answered.insert(what, shell.now);
                if let Some(text) = fchecks::reply(what, &facts(shell)) {
                    shell.add(&format!("say {text}"));
                }
            }
        }
        // 2: with the seconds, but not during a match of ours
        let [_, _, _, h, m, s] = localtime::now();
        Some(match shell.config.int("con_timestamps") {
            0 => String::new(),
            2 if !playing || self.is_waiting() => format!("{h:02}:{m:02}:{s:02} "),
            _ => format!("{h:02}:{m:02} "),
        })
    }

    /// `msg_trigger`.
    fn trigger(&mut self, level: u8, words: &str, playing: bool, shell: &mut Shell) {
        let c = &shell.config;
        let allowed = if playing {
            !matches!(c.text("ruleset"), "smackdown" | "qcon" | "thunderdome")
        } else {
            !c.is_on("cl_restrictions")
        };
        if !c.is_on("tp_msgtriggers") || !allowed || c.triggers.is_empty() {
            return;
        }
        let run = triggered(&c.triggers, level, words);
        let run: Vec<String> = run.into_iter().map(str::to_owned).collect();
        for alias in run {
            if shell.config.aliases.contains_key(&alias) {
                shell.event(&alias);
            } else {
                let line = format!("trigger \"{alias}\" has no matching alias");
                shell.console.print(&line);
            }
        }
    }

    fn flag(&mut self, words: &str, us: &Us, c: &Config, now: f64) {
        if !c.is_on("r_tracker") || !c.is_on("r_tracker_flags") {
            return;
        }
        let Some((who, what)) = read_flag(words, &us.names) else {
            return;
        };
        let word = match what {
            Flag::Taken => "taken",
            Flag::Dropped => "dropped",
            Flag::Captured => "captured",
        };
        let mine = us.is_me(&who);
        let count = &mut self.feed.tallies.entry(who).or_default().flags[what as usize];
        *count += 1;
        if mine {
            let count = format!("flags {word}: {count}");
            self.tell(
                now,
                [&format!("You've {word} the flag"), &count, ""],
                [GREEN, TEXT],
            );
        }
    }

    fn tell(&mut self, at: f64, [left, what, right]: [&str; 3], colors: [u32; 2]) {
        self.feed.rows.push(Row {
            at,
            left: left.to_owned(),
            what: what.to_owned(),
            right: right.to_owned(),
            colors,
        });
        if self.feed.rows.len() > 30 {
            self.feed.rows.remove(0);
        }
    }

    fn died(&mut self, o: &Obituary, us: &Us, p: &Parser, shell: &mut Shell, now: f64) {
        self.count(o);
        let c = &shell.config;
        let tracked = c.is_on("r_tracker");
        let sides = [us.ours(&o.killer), us.ours(&o.victim)];
        let we = [us.is_me(&o.killer), us.is_me(&o.victim)];
        if we[0] && !sides[1] && !o.victim.is_empty() && !o.teamkill && !o.suicide {
            let prefix = c.text("r_tracker_own_frag_prefix");
            self.feed.own_frag = (format!("{prefix}{}", o.victim), now);
        }
        let wanted = match c.int("r_tracker_frags") {
            2 => true,
            1 => we[0] || we[1],
            _ => false,
        };
        if tracked && wanted {
            let row = row(o, us, sides, we, p, c, now);
            // 1: there and not on the list; 2: both; 3: both, but not among the lines over the game
            let place = c.int("r_tracker_inconsole");
            if place != 0 {
                let mut text = c.text("r_tracker_string_inconsole_prefix").to_owned();
                for part in [&row.left, &row.what, &row.right] {
                    if !part.is_empty() && !text.is_empty() && !text.ends_with(' ') {
                        text.push(' ');
                    }
                    text.push_str(part);
                }
                shell.console.print(&text);
                if place != 3 {
                    self.say(&text, now);
                }
            }
            if place != 1 {
                self.tell(now, [&row.left, &row.what, &row.right], row.colors);
            }
        }
        let streaks = tracked && shell.config.is_on("r_tracker_streaks");
        let color = |name: &str| if us.ours(name) { GREEN } else { TEXT };
        if !o.suicide && !o.teamkill && !o.killer.is_empty() {
            let count = &mut self.feed.tallies.entry(o.killer.clone()).or_default();
            count.streak += 1;
            let n = count.streak;
            if let Some(name) = streak(n, true).filter(|_| streaks) {
                let what = format!("is {name} ({n} kills)");
                self.tell(now, [&o.killer, &what, ""], [color(&o.killer), TEXT]);
            }
        }
        let dead = if o.victim.is_empty() && o.suicide {
            &o.killer
        } else {
            &o.victim
        };
        if let Some(count) = self.feed.tallies.get_mut(dead) {
            let n = std::mem::take(&mut count.streak);
            if streak(n, false).is_some() && streaks {
                let (what, by) = match o.suicide {
                    true => (format!("streak of {n} ended"), ""),
                    false if o.killer.is_empty() => {
                        (format!("streak of {n} ended by"), "teammate")
                    }
                    false => (format!("streak of {n} ended by"), o.killer.as_str()),
                };
                self.tell(now, [dead, &what, by], [color(dead), TEXT]);
            }
        }
    }

    pub(super) fn count(&mut self, o: &Obituary) {
        let mut add = |name: &str, what: usize| {
            if !name.is_empty() {
                let tally = self.feed.tallies.entry(name.to_owned()).or_default();
                tally.counts[what] += 1;
            }
        };
        if o.teamkill {
            add(&o.killer, 2);
        } else if !o.suicide {
            add(&o.killer, 0);
        } else if o.victim.is_empty() {
            add(&o.killer, 3);
        } else {
            add(&o.victim, 3);
        }
        add(&o.victim, 1);
    }

    /// The list, from its top corner down. Says where it ends.
    pub(super) fn draw_feed(&mut self, ui: &mut Ui, c: &Config, now: f64, top: f32) {
        let time = f64::from(c.number("r_tracker_time")).max(0.1);
        self.feed.rows.retain(|k| now >= k.at && now - k.at < time);
        let most = c.int("r_tracker_messages").clamp(0, 30) as usize;
        let skip = self.feed.rows.len().saturating_sub(most);
        let scale = c.number("r_tracker_scale").clamp(0.5, 3.0);
        let scale = 1.0 + (scale - 1.0) * 0.5; // that of ezQuake starts from smaller letters
        let s = style(Face::Text, 15.0 * scale, TEXT);
        let high = 28.0 * scale;
        let gap = 3.0 + c.number("r_tracker_row_spacing").clamp(-8.0, 32.0);
        let mut rows: Vec<&Row> = self.feed.rows[skip..].iter().collect();
        if c.is_on("r_tracker_reverse") {
            rows.reverse();
        }
        for (i, k) in rows.into_iter().enumerate() {
            let left = ((time - (now - k.at)) / 0.4).min(1.0) as f32;
            let y = top + i as f32 * (high + gap);
            line(ui, s, k, [y, high, left], c);
        }
    }
}

const GREEN: u32 = 0x7cf07cff;
const RED: u32 = 0xff8f7dff;
const YELLOW: u32 = 0xf2d15cff;

/// How one death is told.
fn row(
    o: &Obituary,
    us: &Us,
    ours: [bool; 2],
    we: [bool; 2],
    p: &Parser,
    c: &Config,
    at: f64,
) -> Row {
    let told = |name: &str| tracker_color(c.text(&format!("r_tracker_color_{name}")));
    let both = ours[0] && ours[1] && !o.killer.is_empty() && !o.victim.is_empty();
    let mut colors = if o.teamkill || both {
        [YELLOW; 2]
    } else if ours[1] {
        [RED; 2]
    } else if ours[0] {
        [GREEN, TEXT]
    } else {
        [TEXT; 2]
    };
    let strangers = !o.suicide && !o.teamkill && !ours[0] && !ours[1];
    let among = c.text("r_tracker_positive_enemy_vs_enemy");
    if strangers && !among.is_empty() {
        let own = told(if among == "0" { "bad" } else { "good" });
        colors = own.map_or(colors, |own| [own; 2]);
    }
    let lost = !c.is_on("r_tracker_positive_enemy_suicide");
    if let Some(own) = told(news(o, ours, we, lost)) {
        colors = [own; 2];
    }
    let quad = us.slot(&o.killer).is_some_and(|slot| {
        if slot == p.playernum && !p.spectator && !p.mvd {
            p.stats[15] & QUAD != 0
        } else if p.mvd {
            p.player_stats[slot][15] & QUAD != 0
        } else {
            p.player_states[slot].effects & BLUE_GLOW != 0
        }
    });
    if let Some(own) = told("quadfrag").filter(|_| quad) {
        colors[0] = own;
        if c.is_on("r_tracker_color_quadfrag_colorfix") {
            colors[1] = own;
        }
    }
    let most = c.int("r_tracker_name_width").unsigned_abs() as usize;
    let short = |name: &str| match most {
        0 => name.to_owned(),
        most => name.chars().take(most).collect(),
    };
    let mate = c.text("r_tracker_string_teammate");
    let mut left = short(&o.killer);
    let mut right = short(&o.victim);
    if o.teamkill {
        for name in [&mut left, &mut right] {
            if name.is_empty() {
                mate.clone_into(name);
            }
        }
    }
    let how = c.text(if o.suicide {
        "r_tracker_string_suicides"
    } else {
        "r_tracker_string_died"
    });
    if left.is_empty() && !how.is_empty() && !o.teamkill {
        (left, right) = (right, how.to_owned());
    }
    Row {
        at,
        left,
        what: o.weapon.to_owned(),
        right,
        colors,
    }
}

/// `y`, how high, and how much of it is seen.
fn line(ui: &mut Ui, s: Style, k: &Row, [y, high, share]: [f32; 3], c: &Config) {
    let gun = GUNS.contains(&k.what.as_str());
    let icon = high * 0.76 * c.number("r_tracker_images_scale").clamp(0.3, 3.0);
    let word = if k.what.is_empty() && !k.right.is_empty() {
        "x"
    } else {
        &k.what
    };
    let what = if gun { icon * 2.2 } else { ui.width(s, word) };
    let [left, right] = [&k.left, &k.right].map(|n| ui.width(s, n));
    let gap = high * 0.35;
    // the weapon before the names, or between them
    let first = c.is_on("r_tracker_weapon_first");
    let wide = left + what + right + gap * 4.0;
    let x = if c.is_on("r_tracker_align_right") {
        ui.size[0] - 10.0 - wide
    } else {
        10.0
    };
    ui.panel(
        [x, y, wide, high],
        6.0,
        faded(PLATE, 0.92 * share),
        faded(LINE, share),
    );
    let middle = y + high / 2.0;
    let mut pen = x + gap;
    let parts = if first { [1, 0, 2] } else { [0, 1, 2] };
    for part in parts {
        match part {
            0 => {
                ui.text(s.color(faded(k.colors[0], share)), [pen, middle], &k.left);
                pen += left;
            }
            1 if gun => {
                let picture = format!("textures/hud/{}.png", k.what);
                let at = [pen, middle - icon / 2.0, what, icon];
                ui.image(&picture, at, faded(WHITE, share));
                pen += what;
            }
            1 => {
                ui.text(s.color(faded(SOFT, share)), [pen, middle], word);
                pen += what;
            }
            _ => _ = ui.text(s.color(faded(k.colors[1], share)), [pen, middle], &k.right),
        }
        pen += gap;
    }
}

/// What the `f_` answers tell of this program.
fn facts(shell: &Shell) -> fchecks::Facts {
    let c = &shell.config;
    let fact = |name| shell.facts.get(name).cloned().unwrap_or_default();
    let changed = [
        ("weapons", c.is_on("r_newart_weapons")),
        ("items", c.is_on("r_newart_items") || c.is_on("gl_simpleitems")),
        ("players", c.is_on("r_newart_players")),
        ("world", c.is_on("r_newart_world")),
    ];
    let changed = changed.into_iter().filter(|m| m.1).map(|m| m.0);
    fchecks::Facts {
        cpu: fchecks::cpu_name(),
        gpu: fact("gpu"),
        ram_mb: fchecks::ram_mb(),
        modified: changed.collect(),
        ruleset: c.text("ruleset").to_owned(),
        server: fact("serverip"),
    }
}
