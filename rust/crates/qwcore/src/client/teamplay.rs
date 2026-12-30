//! What the player knows, in words: where he is (`.loc` files), what he took, what he looks at, what he needs. Feeds the
//! `$macros` and `%letters` of messages and the ready-made ones for the team (`tp_msg...`). Rules after ezQuake's
//! `teamplay.c` and `tp_msgs.c`, as in `src/client/teamplay.cpp`.

use std::time::SystemTime;

use super::camera::axes;
use super::config::Config;
use super::scene::{Scene, is_current, is_spectator};
use super::script::{
    ACTIVE, AMMO, ARMOR, CELLS, HEALTH, ITEMS, NAILS, ROCKETS, SHELLS, Stats, from_bytes, gun_item,
    held_weapon, leading, number_text,
};
use crate::proto::info;
use crate::proto::svc::{PF_DEAD, Parser};
use crate::proto::text::readable;
use crate::world::Vec3;
use crate::world::collision::{Collision, Physent};

const QUAD: u32 = 1;
const PENT: u32 = 1 << 1;
const RING: u32 = 1 << 2;
const SUIT: u32 = 1 << 3;
const RA: u32 = 1 << 4;
const YA: u32 = 1 << 5;
const GA: u32 = 1 << 6;
const MH: u32 = 1 << 7;
const HEALTH_BOX: u32 = 1 << 8;
const LG: u32 = 1 << 9;
const RL: u32 = 1 << 10;
const GL: u32 = 1 << 11;
const SNG: u32 = 1 << 12;
const NG: u32 = 1 << 13;
const SSG: u32 = 1 << 14;
const PACK: u32 = 1 << 15;
const CELL_BOX: u32 = 1 << 16;
const ROCKET_BOX: u32 = 1 << 17;
const NAIL_BOX: u32 = 1 << 18;
const SHELL_BOX: u32 = 1 << 19;
const FLAG: u32 = 1 << 20;
const TEAMMATE: u32 = 1 << 21;
const ENEMY: u32 = 1 << 22;
const EYES: u32 = 1 << 23;
const QUADED: u32 = 1 << 24;
const PENTED: u32 = 1 << 25;
const PLAYERS: u32 = TEAMMATE | ENEMY | EYES;
const POWERUPS: u32 = QUAD | PENT | RING | SUIT;
const ARMORS: u32 = RA | YA | GA;
const WEAPONS: u32 = LG | RL | GL | SNG | SSG;
const AMMOS: u32 = CELL_BOX | ROCKET_BOX | NAIL_BOX | SHELL_BOX;
/// ezQuake's `default`.
const TELL: u32 = POWERUPS | ARMORS | WEAPONS | MH | PACK | ROCKET_BOX | CELL_BOX | FLAG | PLAYERS;

/// By bit.
const NAMES: [&str; 26] = [
    "quad", "pent", "ring", "suit", "ra", "ya", "ga", "mh", "health", "lg", "rl", "gl", "sng",
    "ng", "ssg", "pack", "cells", "rockets", "nails", "shells", "flag", "teammate", "enemy",
    "eyes", "quaded", "pented",
];

/// What, its name, its model, its middle and its radius.
type Thing = (u32, &'static str, &'static [u8], Vec3, f32);
const THINGS: [Thing; 24] = [
    (QUAD, "quad", b"progs/quaddama.mdl", [0.0, 0.0, 24.0], 25.0),
    (PENT, "pent", b"progs/invulner.mdl", [0.0, 0.0, 22.0], 25.0),
    (RING, "ring", b"progs/invisibl.mdl", [0.0, 0.0, 16.0], 12.0),
    (SUIT, "suit", b"progs/suit.mdl", [0.0, 0.0, 24.0], 20.0),
    (LG, "lg", b"progs/g_light.mdl", [0.0, 0.0, 30.0], 20.0),
    (RL, "rl", b"progs/g_rock2.mdl", [0.0, 0.0, 30.0], 20.0),
    (GL, "gl", b"progs/g_rock.mdl", [0.0, 0.0, 30.0], 20.0),
    (SNG, "sng", b"progs/g_nail2.mdl", [0.0, 0.0, 30.0], 20.0),
    (NG, "ng", b"progs/g_nail.mdl", [0.0, 0.0, 30.0], 20.0),
    (SSG, "ssg", b"progs/g_shot.mdl", [0.0, 0.0, 30.0], 20.0),
    (
        CELL_BOX,
        "cells",
        b"maps/b_batt0.bsp",
        [16.0, 16.0, 24.0],
        18.0,
    ),
    (
        CELL_BOX,
        "cells",
        b"maps/b_batt1.bsp",
        [16.0, 16.0, 24.0],
        18.0,
    ),
    (
        ROCKET_BOX,
        "rockets",
        b"maps/b_rock0.bsp",
        [8.0, 8.0, 20.0],
        18.0,
    ),
    (
        ROCKET_BOX,
        "rockets",
        b"maps/b_rock1.bsp",
        [16.0, 8.0, 20.0],
        18.0,
    ),
    (
        NAIL_BOX,
        "nails",
        b"maps/b_nail0.bsp",
        [16.0, 16.0, 10.0],
        18.0,
    ),
    (
        NAIL_BOX,
        "nails",
        b"maps/b_nail1.bsp",
        [16.0, 16.0, 10.0],
        18.0,
    ),
    (
        SHELL_BOX,
        "shells",
        b"maps/b_shell0.bsp",
        [16.0, 16.0, 10.0],
        18.0,
    ),
    (
        SHELL_BOX,
        "shells",
        b"maps/b_shell1.bsp",
        [16.0, 16.0, 10.0],
        18.0,
    ),
    (
        HEALTH_BOX,
        "health",
        b"maps/b_bh10.bsp",
        [16.0, 16.0, 8.0],
        18.0,
    ),
    (
        HEALTH_BOX,
        "health",
        b"maps/b_bh25.bsp",
        [16.0, 16.0, 8.0],
        18.0,
    ),
    (MH, "mh", b"maps/b_bh100.bsp", [16.0, 16.0, 14.0], 20.0),
    (
        PACK,
        "backpack",
        b"progs/backpack.mdl",
        [0.0, 0.0, 18.0],
        18.0,
    ),
    (FLAG, "flag", b"progs/flag.mdl", [0.0, 0.0, 14.0], 25.0),
    (ARMORS, "", b"progs/armor.mdl", [0.0, 0.0, 24.0], 22.0),
];

const IT_GA: i32 = 8192;
const IT_YA: i32 = 16384;
const IT_RA: i32 = 32768;
const IT_RING: i32 = 1 << 19;
const IT_PENT: i32 = 1 << 20;
const IT_QUAD: i32 = 1 << 22;
const GUN_NAMES: [&str; 9] = ["none", "axe", "sg", "ssg", "ng", "sng", "gl", "rl", "lg"];

/// The names of [`Teamplay::macro_text`].
pub const MACROS: [&str; 41] = [
    "ammo",
    "armor",
    "armortype",
    "bestammo",
    "bestweapon",
    "cells",
    "colored_armor",
    "colored_powerups",
    "colored_short_powerups",
    "date",
    "dateiso",
    "deathloc",
    "droploc",
    "droptime",
    "health",
    "lastloc",
    "lastpowerup",
    "ledpoint",
    "ledstatus",
    "location",
    "nails",
    "need",
    "point",
    "pointatloc",
    "pointloc",
    "powerups",
    "qt",
    "rand",
    "rockets",
    "shells",
    "team1",
    "team2",
    "time",
    "timestamp",
    "took",
    "tookatloc",
    "tookloc",
    "tp_powerups",
    "weapon",
    "weaponnum",
    "weapons",
];

/// Which things a list of `tp_took` and the like names; the place in it of each, from 1.
fn item_list(text: &str, pointing: bool) -> (u32, [usize; 26]) {
    let (mut flags, mut rank, mut off) = (0, [0; 26], false);
    for (place, word) in text.to_ascii_lowercase().split_whitespace().enumerate() {
        let word = match (word.strip_prefix('-'), word.strip_prefix('+')) {
            (Some(rest), _) => {
                off = true; // the sign holds until the next one
                rest
            }
            (_, Some(rest)) => {
                off = false;
                rest
            }
            _ => word,
        };
        let mut flag = match word {
            "armor" => ARMORS,
            "weapons" => WEAPONS,
            "powerups" => POWERUPS,
            "ammo" => AMMOS,
            "players" => PLAYERS,
            "default" => TELL,
            "all" => (1 << 26) - 1,
            _ => NAMES.iter().position(|n| *n == word).map_or(0, |i| 1 << i),
        };
        if !pointing {
            flag &= !PLAYERS;
        }
        flags = if off { flags & !flag } else { flags | flag };
        for (i, rank) in rank.iter_mut().enumerate() {
            if flag >> i & 1 != 0 {
                *rank = if off { 0 } else { place + 1 };
            }
        }
    }
    (flags, rank)
}

/// The names of the things in a list, for the console.
pub fn item_names(text: &str, pointing: bool) -> String {
    let (flags, _) = item_list(text, pointing);
    let names = NAMES.iter().enumerate();
    let names: Vec<_> = names
        .filter(|(i, _)| flags >> i & 1 != 0)
        .map(|(_, n)| *n)
        .collect();
    if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(" ")
    }
}

/// The best place of the bits of `flag`; `None` = not in the list.
fn rank_of(rank: &[usize; 26], flag: u32) -> Option<usize> {
    let own = rank.iter().enumerate().filter(|(i, _)| flag >> i & 1 != 0);
    own.map(|(_, r)| *r).filter(|&r| r > 0).min()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    at: Vec3,
    name: String,
}

/// The lines `X Y Z NAME` of a `.loc` file, in eighths of a unit.
pub fn read_places(file: &[u8]) -> Vec<Place> {
    let text = from_bytes(file);
    let place = |line: &str| {
        let mut rest = line.trim_start();
        let mut at = [0.0; 3];
        for v in &mut at {
            let (word, after) = rest.split_once([' ', '\t'])?;
            *v = word.parse::<f32>().ok().filter(|v| v.is_finite())? / 8.0;
            rest = after.trim_start();
        }
        let name = rest.trim_end();
        (!name.is_empty() && name.len() <= 64).then(|| Place {
            at,
            name: name.to_owned(),
        })
    };
    text.lines().filter_map(place).take(8192).collect()
}

/// The day and time of a second since 1970, as a calendar says it: year, month, day, hour, minute.
pub fn calendar(seconds: i64) -> [i64; 5] {
    let days = seconds.div_euclid(86400);
    let second = seconds.rem_euclid(86400);
    // Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    [
        year,
        month,
        doy - (153 * mp + 2) / 5 + 1,
        second / 3600,
        second / 60 % 60,
    ]
}

/// What may be pointed at.
#[derive(Clone, Debug)]
struct Seen {
    flag: u32,
    name: String,
    at: Vec3,
    center: Vec3,
    radius: f32,
}

#[derive(Clone, Debug, Default)]
struct Pointed {
    flag: u32,
    name: String,
    place: String,
}

/// Something that happened to the player, for the aliases of that name.
pub type Event = &'static str;

pub struct Teamplay {
    pub places: Vec<Place>,
    /// Seconds that the clock on the wall is ahead of UTC.
    pub zone: i64,
    stats: Stats,
    last: Stats,
    at: Vec3,
    angles: Vec3,
    now: f64,
    player: String,
    map: Vec<u8>,
    teams: [String; 2],
    alive: bool,
    started: bool,
    deathmatch: i32,
    took_flag: u32,
    took: String,
    took_place: String,
    took_at: f64,
    death_place: String,
    died_at: f64,
    drop_place: String,
    dropped_at: f64,
    /// The powerups last seen on an enemy.
    powers: u32,
    powers_at: f64,
    reported: String,
    seen: Vec<Seen>,
    /// What the player looks at; `None` until somebody asks.
    pointed: Pointed,
}

const LONG_AGO: f64 = -1e9;

impl Default for Teamplay {
    fn default() -> Self {
        Teamplay {
            places: Vec::new(),
            zone: 0,
            stats: [0; 32],
            last: [0; 32],
            at: [0.0; 3],
            angles: [0.0; 3],
            now: 0.0,
            player: String::new(),
            map: Vec::new(),
            teams: Default::default(),
            alive: false,
            started: false,
            deathmatch: 0,
            took_flag: 0,
            took: String::new(),
            took_place: String::new(),
            took_at: LONG_AGO,
            death_place: String::new(),
            died_at: LONG_AGO,
            drop_place: String::new(),
            dropped_at: LONG_AGO,
            powers: 0,
            powers_at: LONG_AGO,
            reported: String::new(),
            seen: Vec::new(),
            pointed: Pointed::default(),
        }
    }
}

fn distance2(a: Vec3, b: Vec3) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

fn named(c: &Config, what: &str) -> String {
    let own = c.get(&format!("tp_name_{what}"));
    own.unwrap_or(what).to_owned()
}

fn list(c: &Config, parts: &[String]) -> String {
    if parts.is_empty() {
        named(c, "none")
    } else {
        parts.join(&named(c, "separator"))
    }
}

/// `f00` for `ra`: the colour of `tp_name_ra`. `None`: the word says no item.
fn place_color(c: &Config, word: &str) -> Option<String> {
    let word = match word.to_ascii_lowercase().as_str() {
        "mega" => "mh".to_owned(),
        other => other.to_owned(),
    };
    let usual = match word.as_str() {
        "ra" | "pent" => "f00",
        "ya" | "ring" => "ff0",
        "ga" => "0b0",
        "quad" => "05f",
        "mh" => "0a0",
        "rl" => "f13",
        "lg" => "2aa",
        "gl" => "f82",
        "sng" | "ng" => "c7f",
        "ssg" | "sg" => "db7",
        "suit" => "0d8",
        "water" => "4af",
        "lava" => "f60",
        "slime" => "8c0",
        "tele" => "b6f",
        _ => return None,
    };
    let own = c.text(&format!("tp_name_{word}"));
    let own = own.split_once("&c").and_then(|(_, rest)| rest.get(..3));
    let own = own.filter(|t| t.bytes().all(|b| b.is_ascii_hexdigit()));
    Some(own.unwrap_or(usual).to_owned())
}

/// `tp_loc_color`: each item of a place in its colour, and a place without any in one of its own.
fn colored(c: &Config, place: &str) -> String {
    if !c.is_on("tp_loc_color") || place.is_empty() || place.contains("&c") {
        return place.to_owned();
    }
    let mut out = String::new();
    let mut any = false;
    let mut rest = place;
    while let Some(first) = rest.chars().next() {
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric());
        let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
        if word.is_empty() {
            out.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        }
        match place_color(c, word) {
            Some(color) => {
                out.push_str(&format!("&c{color}{word}&cfff"));
                any = true;
            }
            None => out.push_str(word),
        }
        rest = after;
    }
    if any {
        out
    } else {
        format!("&cfc8{place}&cfff")
    }
}

impl Teamplay {
    /// The name of the nearest place.
    pub fn place_name(&self, c: &Config, at: Vec3) -> String {
        let near = |a: &&Place, b: &&Place| distance2(a.at, at).total_cmp(&distance2(b.at, at));
        let Some(best) = self.places.iter().min_by(near) else {
            return named(c, "someplace");
        };
        const WORDS: [&str; 15] = [
            "separator",
            "ssg",
            "sng",
            "ng",
            "gl",
            "rl",
            "lg",
            "ga",
            "ya",
            "ra",
            "quad",
            "pent",
            "ring",
            "suit",
            "mh",
        ];
        let mut out = String::new();
        let mut rest = best.name.as_str();
        while let Some(first) = rest.chars().next() {
            let after = rest
                .get(..10)
                .filter(|p| p.eq_ignore_ascii_case("$loc_name_"));
            let after = after.map(|p| &rest[p.len()..]);
            let word = after.and_then(|a| {
                let is = |w: &&&str| a.get(..w.len()).is_some_and(|t| t.eq_ignore_ascii_case(w));
                Some((a, WORDS.iter().find(is)?))
            });
            if let Some((after, word)) = word {
                let usual = match *word {
                    "separator" => "-",
                    "mh" => "mega",
                    other => other,
                };
                out.push_str(c.get(&format!("loc_name_{word}")).unwrap_or(usual));
                rest = &after[word.len()..];
            } else {
                out.push(first);
                rest = &rest[first.len_utf8()..];
            }
        }
        out
    }

    fn taken(&mut self, c: &Config, mut flag: u32, name: String, events: &mut Vec<Event>) {
        let (tells, rank) = item_list(c.text("tp_took"), false);
        let (keeps, _) = item_list(c.text("tp_pickup"), false);
        if self.deathmatch == 4 {
            flag &= !(AMMOS | WEAPONS);
        }
        if (tells | keeps) & flag == 0 {
            return;
        }
        let fresh = self.now - self.took_at <= f64::from(c.number("tp_tooktimeout"));
        let old = rank_of(&rank, self.took_flag);
        let better = rank_of(&rank, flag).is_some_and(|r| old.is_some_and(|o| r <= o));
        if !fresh || !c.is_on("tp_tookpriorities") || old.is_none() || better {
            self.took_flag = flag;
            self.took = name;
            self.took_place = self.place_name(c, self.at);
            self.took_at = self.now;
        }
        if tells & flag != 0 {
            events.push("f_took");
        }
    }

    /// Once a frame, with the scene of this one: `sounds` are those that the player made since the last. Says what happened.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        c: &Config,
        p: &Parser,
        scene: &Scene,
        at: Vec3,
        angles: Vec3,
        map: &Collision,
        sounds: &[Vec<u8>],
        now: f64,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        let name = p.models.get(1).cloned().unwrap_or_default();
        if now < self.now || name != self.map {
            *self = Teamplay {
                places: std::mem::take(&mut self.places),
                zone: self.zone,
                map: name,
                ..Default::default()
            };
        }
        self.last = std::mem::replace(&mut self.stats, p.stats);
        (self.now, self.at, self.angles) = (now, at, angles);
        let mine = &p.players[p.playernum].userinfo;
        self.player = readable(info::get(mine, b"name"));
        let rule = |key: &[u8]| {
            p.serverinfo
                .get(key)
                .map_or(0, |v| leading(&from_bytes(v)) as i32)
        };
        let team_game = rule(b"teamplay") != 0;
        self.deathmatch = rule(b"deathmatch");
        self.teams = Default::default();
        for (slot, player) in p.players.iter().enumerate() {
            let team = from_bytes(info::get(&player.userinfo, b"team"));
            if team.is_empty() || is_spectator(p, slot) || self.teams.contains(&team) {
                continue;
            }
            if let Some(free) = self.teams.iter_mut().find(|t| t.is_empty()) {
                *free = team;
            }
        }
        if !self.teams[1].is_empty() {
            self.teams.sort();
        }
        for sound in sounds {
            self.heard(c, sound, &mut events);
        }

        let alive = self.stats[HEALTH] > 0;
        if alive && !self.alive {
            let again = std::mem::replace(&mut self.started, true);
            events.push(if again { "f_respawn" } else { "f_spawn" });
        }
        if !alive && self.alive {
            self.died_at = now;
            self.death_place = self.place_name(c, at);
            if held_weapon(&self.last) >= 7 {
                self.dropped_at = now;
                self.drop_place = self.death_place.clone();
            }
            events.push("f_death");
        }
        if alive && self.alive && self.stats[ACTIVE] != self.last[ACTIVE] {
            events.push("f_weaponchange");
        }
        self.alive = alive;
        self.watch(c, p, scene, team_game);
        self.pointed = self.look(c, map);
        events
    }

    /// An item is known by the sound of taking it, and by what lay near before.
    fn heard(&mut self, c: &Config, sound: &[u8], events: &mut Vec<Event>) {
        let nearest = |flags: u32| {
            let near = self.seen.iter().filter(|s| s.flag & flags != 0);
            let near = near.map(|s| (distance2(s.center, self.at), s));
            let near = near.filter(|(d, _)| *d <= 1e4);
            let near = near.min_by(|a, b| a.0.total_cmp(&b.0));
            near.map(|(_, s)| (s.flag, s.name.clone()))
        };
        let own = |flag, name| Some((flag, named(c, name)));
        let item = match sound {
            b"items/damage.wav" => own(QUAD, "quad"),
            b"items/protect.wav" => own(PENT, "pent"),
            b"items/inv1.wav" => own(RING, "ring"),
            b"items/suit.wav" => own(SUIT, "suit"),
            b"items/r_item2.wav" => own(MH, "mh"),
            b"weapons/pkup.wav" => nearest(WEAPONS | NG),
            b"weapons/lock4.wav" => nearest(AMMOS | PACK),
            b"items/armor1.wav" => nearest(ARMORS).or_else(|| match self.stats[ARMOR] {
                100 => own(GA, "ga"),
                150 => own(YA, "ya"),
                200 => own(RA, "ra"),
                _ => None,
            }),
            _ => None,
        };
        if let Some((flag, name)) = item {
            self.taken(c, flag, name, events);
        }
    }

    /// What is in sight now.
    fn watch(&mut self, c: &Config, p: &Parser, scene: &Scene, team_game: bool) {
        self.seen.clear();
        for e in &scene.entities {
            let thing = THINGS.iter().find(|t| t.2 == e.model);
            let Some(&(mut flag, mut name, _, offset, radius)) = thing else {
                continue;
            };
            if flag == ARMORS {
                (flag, name) = match e.skin {
                    0 => (GA, "ga"),
                    1 => (YA, "ya"),
                    _ => (RA, "ra"),
                };
            }
            self.seen.push(Seen {
                flag,
                name: named(c, name),
                at: e.origin,
                center: std::array::from_fn(|k| e.origin[k] + offset[k]),
                radius,
            });
        }
        let team = info::get(&p.players[p.playernum].userinfo, b"team");
        for (slot, state) in p.player_states.iter().enumerate() {
            if slot == p.playernum || !is_current(p, slot) {
                continue;
            }
            let model = usize::try_from(state.modelindex).ok();
            let model = model.and_then(|m| p.models.get(m));
            let is = |name: &[u8]| model.is_some_and(|m| m == name);
            if state.flags & PF_DEAD != 0 || is(b"progs/h_player.mdl") {
                continue;
            }
            let theirs = &p.players[slot].userinfo;
            let mate = team_game && !team.is_empty() && info::get(theirs, b"team") == team;
            let (eyes, quad, pent) = (
                is(b"progs/eyes.mdl"),
                state.effects & 64 != 0,
                state.effects & 128 != 0,
            );
            let bit = |on: bool, flag: u32| if on { flag } else { 0 };
            let mut name = if eyes {
                named(c, "eyes")
            } else if !mate {
                named(c, "enemy")
            } else {
                Some(named(c, "teammate"))
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| from_bytes(info::get(theirs, b"name")))
            };
            for (on, word) in [(pent, "pented"), (quad, "quaded")] {
                if on {
                    name = format!("{} {name}", named(c, word));
                }
            }
            let kind = if eyes {
                EYES
            } else if mate {
                TEAMMATE
            } else {
                ENEMY
            };
            let [x, y, z] = state.origin;
            self.seen.push(Seen {
                flag: kind | bit(quad, QUADED) | bit(pent, PENTED),
                name,
                at: state.origin,
                center: [x, y, z + 30.0],
                radius: if quad || pent { 200.0 } else { 27.0 },
            });
            if !mate && (quad || pent || eyes) {
                self.powers = bit(quad, QUAD) | bit(pent, PENT) | bit(eyes, RING);
                self.powers_at = self.now;
            }
        }
    }

    /// The thing nearest to where the player looks, among those not behind a wall.
    fn look(&self, c: &Config, map: &Collision) -> Pointed {
        let [forward, right, up] = axes(self.angles);
        let eye = [self.at[0], self.at[1], self.at[2] + 22.0];
        let (mut wanted, rank) = item_list(c.text("tp_point"), true);
        let by_rank = c.is_on("tp_pointpriorities");
        if self.deathmatch == 4 {
            wanted &= !AMMOS;
        }
        if (2..=4).contains(&self.deathmatch) {
            wanted &= !WEAPONS;
        }
        let mut best: Option<(f32, &Seen)> = None;
        for s in self.seen.iter().filter(|s| s.flag & wanted != 0) {
            let to: Vec3 = std::array::from_fn(|k| s.center[k] - eye[k]);
            let far: f32 = (0..3).map(|k| to[k] * forward[k]).sum();
            if far < 10.0 {
                continue;
            }
            let miss = distance2(std::array::from_fn(|k| forward[k] * far), to).sqrt();
            if miss > 300.0 || miss > far * if by_rank { 0.55 } else { 1.7 } {
                continue;
            }
            let near = if far < 375.0 {
                miss * (far * 0.0016 + 0.3)
            } else {
                miss
            };
            let place = if by_rank {
                rank_of(&rank, s.flag).unwrap_or(0)
            } else {
                0
            };
            let score = near + 1000.0 * place as f32; // near is below 300
            if best.is_some_and(|(b, _)| score >= b) {
                continue;
            }
            let sides = [[0.0; 3], right, right.map(|v| -v), up, up.map(|v| -v / 2.0)];
            let visible = far <= s.radius
                || sides.iter().any(|side| {
                    let edge: Vec3 = std::array::from_fn(|k| s.center[k] + side[k] * s.radius);
                    let long = distance2(eye, edge).sqrt().max(1.0);
                    let short = |k: usize| edge[k] + (eye[k] - edge[k]) / long * s.radius;
                    let end = std::array::from_fn(short);
                    map.trace_line(&[Physent::WORLD], eye, end).fraction == 1.0
                });
            if visible {
                best = Some((score, s));
            }
        }
        match best {
            Some((_, s)) => Pointed {
                flag: s.flag,
                name: s.name.clone(),
                place: self.place_name(c, s.at),
            },
            None => Pointed {
                name: named(c, "nothing"),
                ..Default::default()
            },
        }
    }

    fn powerups(&self, c: &Config) -> Vec<String> {
        let all = [(IT_QUAD, "quad"), (IT_PENT, "pent"), (IT_RING, "ring")];
        let own = all.iter().filter(|(bit, _)| self.stats[ITEMS] & bit != 0);
        own.map(|(_, name)| named(c, name)).collect()
    }

    /// What the player lacks, in words and in bits.
    fn need(&self, c: &Config, rl: bool) -> (String, u32) {
        let (stats, items) = (&self.stats, self.stats[ITEMS]);
        let mut parts = Vec::new();
        let mut flags = 0;
        let mut lacks = |name: &str, flag: u32| {
            parts.push(named(c, name));
            flags |= flag;
        };
        let limits = ["tp_need_ga", "tp_need_ya", "tp_need_ra"].map(|n| c.int(n));
        let least = match items {
            i if i & IT_GA != 0 => limits[0],
            i if i & IT_YA != 0 => limits[1],
            i if i & IT_RA != 0 => limits[2],
            _ if limits.iter().any(|&l| l > 0) => i32::MAX,
            _ => 0,
        };
        if stats[ARMOR] < least {
            lacks("armor", ARMORS);
        }
        if stats[HEALTH] < c.int("tp_need_health") {
            lacks("health", HEALTH_BOX);
        }
        let good = c.text("tp_need_weapon").chars();
        let good = good.filter_map(|c| c.to_digit(10).filter(|d| (2..=8).contains(d)));
        let gun = good.map(|d| d as usize).find(|&g| items & gun_item(g) != 0);
        let Some(gun) = gun else {
            lacks("weapon", WEAPONS);
            return (list(c, &parts), flags);
        };
        if rl && c.is_on("tp_need_rl") && items & gun_item(7) == 0 {
            lacks("rl", RL);
        }
        let (stat, name, flag) = match gun {
            ..=3 => (SHELLS, "shells", SHELL_BOX),
            4 | 5 => (NAILS, "nails", NAIL_BOX),
            6 | 7 => (ROCKETS, "rockets", ROCKET_BOX),
            _ => (CELLS, "cells", CELL_BOX),
        };
        if stats[stat] < c.int(&format!("tp_need_{name}")) {
            lacks(name, flag);
        }
        let text = if parts.is_empty() {
            named(c, "nothing")
        } else {
            list(c, &parts)
        };
        (text, flags)
    }

    fn clock(&self) -> [i64; 5] {
        let now = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default();
        calendar(now.as_secs() as i64 + self.zone)
    }

    /// The value of a `$name`, in small letters and without the `$`.
    pub fn macro_text(&mut self, c: &Config, name: &str) -> Option<String> {
        let (stats, items) = (self.stats, self.stats[ITEMS]);
        let has = |gun: usize| items & gun_item(gun) != 0;
        let best = || {
            let order = c.text("tp_weapon_order").chars().chain("78654321".chars());
            let order = order.filter_map(|c| c.to_digit(10)).map(|d| d as usize);
            order.into_iter().find(|&g| has(g)).unwrap_or(0)
        };
        let took = self.now - self.took_at <= f64::from(c.number("tp_tooktimeout"));
        let or_someplace = |place: &str| {
            if place.is_empty() {
                named(c, "someplace")
            } else {
                colored(c, place)
            }
        };
        let gun = |g: usize| named(c, GUN_NAMES.get(g).copied().unwrap_or("none"));
        let armor = match items {
            i if i & IT_GA != 0 => Some(("armortype_ga", "0b0")),
            i if i & IT_YA != 0 => Some(("armortype_ya", "ff0")),
            i if i & IT_RA != 0 => Some(("armortype_ra", "e00")),
            _ => None,
        };
        Some(match name {
            "qt" => "\"".to_owned(),
            "health" => stats[HEALTH].to_string(),
            "armor" => stats[ARMOR].to_string(),
            "shells" => stats[SHELLS].to_string(),
            "nails" => stats[NAILS].to_string(),
            "rockets" => stats[ROCKETS].to_string(),
            "cells" => stats[CELLS].to_string(),
            "ammo" => stats[AMMO].to_string(),
            "armortype" => named(c, armor.map_or("none", |a| a.0)),
            "colored_armor" => armor.map_or("0".to_owned(), |(_, color)| {
                format!("{{&c{color}{}&cfff}}", stats[ARMOR])
            }),
            "tp_powerups" if !c.is_on("tp_poweruptextstyle") => self.powerups(c).concat(),
            "colored_powerups" => self.powerups(c).concat(),
            "colored_short_powerups" | "tp_powerups" => {
                let all = [
                    (IT_QUAD, "{&c03fq&cfff}"),
                    (IT_RING, "{&cff0r&cfff}"),
                    (IT_PENT, "{&ce00p&cfff}"),
                ];
                let own = all.iter().filter(|(bit, _)| items & bit != 0);
                own.map(|(_, text)| *text).collect()
            }
            "powerups" => list(c, &self.powerups(c)),
            "weapon" => gun(held_weapon(&stats).into()),
            "weaponnum" => held_weapon(&stats).to_string(),
            "bestweapon" => gun(best()),
            "bestammo" => match best() {
                0 | 1 => "0".to_owned(),
                2 | 3 => stats[SHELLS].to_string(),
                4 | 5 => stats[NAILS].to_string(),
                6 | 7 => stats[ROCKETS].to_string(),
                _ => stats[CELLS].to_string(),
            },
            "weapons" => {
                let own: Vec<String> = (1..=8).rev().filter(|&g| has(g)).map(gun).collect();
                list(c, &own)
            }
            "location" | "lastloc" => {
                let dead = name == "lastloc" && self.now - self.died_at <= 5.0;
                self.reported = if dead {
                    self.death_place.clone()
                } else {
                    self.place_name(c, self.at)
                };
                colored(c, &self.reported)
            }
            "deathloc" => or_someplace(&self.death_place),
            "droploc" => or_someplace(&self.drop_place),
            "droptime" if self.drop_place.is_empty() => "-1".to_owned(),
            "droptime" => format!("{:.0}", (self.now - self.dropped_at).floor()),
            "took" if took => self.took.clone(),
            "tookatloc" if took => {
                format!(
                    "{} {} {}",
                    self.took,
                    named(c, "at"),
                    colored(c, &self.took_place)
                )
            }
            "took" | "tookatloc" => named(c, "nothing"),
            "tookloc" if took => colored(c, &self.took_place),
            "tookloc" => named(c, "someplace"),
            "point" => self.pointed.name.clone(),
            "pointloc" | "pointatloc" => {
                let place = if self.pointed.place.is_empty() {
                    self.reported = self.place_name(c, self.at);
                    colored(c, &self.reported)
                } else {
                    colored(c, &self.pointed.place)
                };
                if name == "pointloc" {
                    place
                } else {
                    format!("{} {} {place}", self.pointed.name, named(c, "at"))
                }
            }
            "ledpoint" => named(
                c,
                match self.pointed.flag {
                    f if f & TEAMMATE != 0 => "status_green",
                    f if f & (ENEMY | EYES) != 0 => "status_red",
                    f if f & (POWERUPS | FLAG) != 0 => "status_blue",
                    _ => "status_yellow",
                },
            ),
            "need" => self.need(c, true).0,
            "ledstatus" => {
                let (_, flags) = self.need(c, false);
                let all = [ARMORS, HEALTH_BOX, WEAPONS, AMMOS];
                named(
                    c,
                    match all.iter().filter(|f| flags & *f != 0).count() {
                        0 => "status_green",
                        1 => "status_yellow",
                        _ => "status_red",
                    },
                )
            }
            "lastpowerup" if self.now - self.powers_at > 5.0 => named(c, "quad"),
            "lastpowerup" => {
                let all = [(QUAD, "quad"), (PENT, "pent"), (RING, "ring")];
                let had = all.iter().filter(|(bit, _)| self.powers & bit != 0);
                list(c, &had.map(|(_, n)| named(c, n)).collect::<Vec<_>>())
            }
            "time" | "date" | "dateiso" | "timestamp" => {
                let [y, mo, d, h, mi] = self.clock();
                match name {
                    "time" => format!("{h:02}:{mi:02}"),
                    "date" => format!("{d:02}.{mo:02}.{:02}", y % 100),
                    "dateiso" => format!("{y}-{mo:02}-{d:02}_{h:02}-{mi:02}"),
                    _ => format!("{y}{mo:02}{d:02}-{h:02}{mi:02}"),
                }
            }
            "team1" | "team2" => {
                let team = &self.teams[usize::from(name == "team2")];
                if team.is_empty() {
                    name.to_owned()
                } else {
                    team.clone()
                }
            }
            "rand" => {
                let now = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default();
                let mixed = (now.subsec_nanos() / 100).wrapping_mul(2_654_435_761);
                number_text(f64::from(mixed) / f64::from(u32::MAX))
            }
            _ => return None,
        })
    }

    /// The `%h`, `%l`, `%a`... of a line of chat.
    pub fn letters(&mut self, c: &Config, text: &str) -> String {
        let all: Vec<char> = text.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while let Some(&first) = all.get(i) {
            i += 1;
            let next = all.get(i).copied().filter(|_| first == '%');
            let Some(next) = next else {
                out.push(first);
                continue;
            };
            let mut get = |name: &str| self.macro_text(c, name).unwrap_or_default();
            let name = match next {
                'a' => "armor",
                'A' => "armortype",
                'c' => "cells",
                'd' => "deathloc",
                'h' => "health",
                'i' | 'k' | 'm' => "tookatloc",
                'l' => "location",
                'L' => "lastloc",
                'P' | 'p' => "powerups",
                'q' => "lastpowerup",
                't' | 'j' => "pointatloc",
                'u' => "need",
                'x' => "point",
                'X' => "took",
                'y' => "pointloc",
                'Y' => "tookloc",
                'b' | 'w' | 'r' | '%' | 'e' | 'E' | 'o' | 'O' | 's' | 'n' | 'N' => "",
                '[' => {
                    // %[h]: in brackets when low
                    if let (Some(&what @ ('a' | 'h' | 'p' | 'P')), Some(']')) =
                        (all.get(i + 1), all.get(i + 2))
                    {
                        let (text, low) = match what {
                            'h' => (get("health"), self.stats[HEALTH] < 50),
                            'a' => {
                                let kind = get("armortype");
                                let kind = if kind == named(c, "none") {
                                    "a".to_owned()
                                } else {
                                    kind
                                };
                                (format!("{kind}:{}", get("armor")), self.stats[ARMOR] < 30)
                            }
                            _ => {
                                let own = self.powerups(c);
                                (list(c, &own), !own.is_empty())
                            }
                        };
                        if low {
                            out.push_str(&format!("\u{10}{text}\u{11}"));
                        } else if matches!(what, 'a' | 'h') {
                            out.push_str(&text);
                        }
                        i += 3;
                    } else {
                        out.push('%');
                    }
                    continue;
                }
                _ => {
                    out.push('%');
                    continue;
                }
            };
            i += 1;
            let reported = self.reported.clone();
            let mut get = |name: &str| self.macro_text(c, name).unwrap_or_default();
            let text = match next {
                'b' => format!("{}:{}", get("bestweapon"), get("bestammo")),
                'w' => format!("{}:{}", get("weapon"), get("ammo")),
                'r' if reported.is_empty() => named(c, "someplace"),
                'r' => colored(c, &reported),
                '%' => "%".to_owned(),
                _ if name.is_empty() => String::new(), // counts of players, which most servers forbid
                _ => get(name),
            };
            out.push_str(&text);
        }
        out
    }

    /// `tp_msgreport`, `tp_msgcoming`...: what to say to the team, still with `$names`; empty: there is nothing to say. `None`:
    /// there is no such command.
    pub fn message(&mut self, c: &Config, command: &str) -> Option<String> {
        let (stats, items) = (self.stats, self.stats[ITEMS]);
        let held = held_weapon(&stats);
        let has = |gun: usize| items & gun_item(gun) != 0;
        let (dead, rl, lg) = (stats[HEALTH] < 1, has(7), has(8));
        let power = items & (IT_QUAD | IT_PENT | IT_RING) != 0;
        let mut nick = String::new();
        if c.text("cl_fakename").is_empty() {
            let own = c.text("nick");
            let short: String = self.player.chars().take(3).collect();
            let own = if own.is_empty() { &short } else { own };
            let after = c.get("cl_fakename_suffix").unwrap_or(": ");
            nick = format!("$\\{own}{after}");
        }
        let say = |text: String| Some(format!("{nick}{text}"));
        let nothing = Some(String::new());
        let powers = if power { "$tp_powerups " } else { "" };
        let here = " $[{%l}$]";
        let plain = match command {
            "tp_msgyesok" => Some("{yes/ok}"),
            "tp_msgnocancel" => Some("{&cf00no/cancel&cfff}"),
            "tp_msgitemsoon" => Some("item soon"),
            "tp_msgwaiting" => Some("waiting"),
            "tp_msgslipped" => Some("enemy slipped"),
            "tp_msgreplace" => Some("replace"),
            "tp_msgtrick" => Some("trick"),
            "tp_msgcoming" => Some("coming"),
            _ => None,
        };
        if let Some(text) = plain {
            return say(format!("{powers}{text}{here}"));
        }
        let name = |what: &str| named(c, what);
        let (_, lack) = self.need(c, true);
        let wants = lack & (HEALTH_BOX | ARMORS | RL | WEAPONS | ROCKET_BOX | CELL_BOX) != 0;
        let flag = self.pointed.flag;
        let (quad_near, pent_near) = (flag & QUADED != 0, flag & PENTED != 0);
        let rockets = |lead: &str| format!("{lead}{{&cf13r&cfff}}:$rockets");
        let cells = |lead: &str| format!("{lead}{{&c2aac&cfff}}:$cells");
        let reports = dead
            && (command == "tp_msgreport" || (command == "tp_msgquaddead" && items & IT_QUAD != 0));
        if command == "tp_msglost" || reports {
            let lost = if items & IT_QUAD != 0 && dead {
                format!("{} over ", name("quad"))
            } else {
                String::new()
            };
            let gun = if dead && held >= 7 {
                "{&cf00DROPPED} $weapon "
            } else if lost.is_empty() {
                "{&cf00lost&cfff} "
            } else {
                ""
            };
            return say(format!("{lost}{gun}{{&cf00[&cfff}}{{%d}}{{&cf00]&cfff}}"));
        }
        match command {
            "tp_msghelp" => say(format!(
                "{powers}{{&cff0help&cfff}} {{&cff0[&cfff}}{{%l}}{{&cff0]&cfff}}"
            )),
            "tp_msgreport" => {
                let mut guns = String::new();
                if rl {
                    guns += &format!("{}:$rockets ", name("rl"));
                }
                if lg {
                    guns += &format!("{}:$cells ", name("lg"));
                }
                if guns.is_empty() {
                    guns = match () {
                        () if has(6) => format!("{}:$rockets ", name("gl")),
                        () if has(5) => format!("{}:$nails ", name("sng")),
                        () if has(3) => format!("{}:$shells ", name("ssg")),
                        () => String::new(),
                    };
                }
                let mut extra = String::new();
                if !rl && stats[ROCKETS] > 0 {
                    extra += &rockets(" ");
                }
                if !lg && stats[CELLS] > 0 {
                    extra += &cells(" ");
                }
                say(format!("{powers}$colored_armor/%h {guns}$[{{%l}}$]{extra}"))
            }
            "tp_msgneed" => {
                if dead || lack & (HEALTH_BOX | ARMORS | RL | WEAPONS | AMMOS) == 0 {
                    return nothing;
                }
                let team = if power {
                    "{&c0b0team&cfff} $tp_powerups "
                } else {
                    ""
                };
                say(format!("{team}need %u{here}"))
            }
            "tp_msgenemypwr" => {
                let mut both = String::new();
                if quad_near {
                    both += &name("quad");
                }
                if pent_near {
                    both += &name("pent");
                }
                if flag & EYES != 0 {
                    let (quad, pent) = match (quad_near, pent_near) {
                        (true, true) => (name("quaded"), name("pented")),
                        _ => (both, String::new()),
                    };
                    return say(format!("{quad}{pent}{} at $[{{%y}}$]", name("eyes")));
                }
                if flag & ENEMY != 0 && !both.is_empty() {
                    return say(format!("{} {both} at $[{{%y}}$]", name("enemy")));
                }
                if flag & ENEMY == 0 && power {
                    return match (dead, wants) {
                        (true, _) => self.message(c, "tp_msglost"),
                        (_, true) => self.message(c, "tp_msgneed"),
                        _ => say("{&c0b0team&cfff} $tp_powerups at $[{%y}$]".to_owned()),
                    };
                }
                if flag & TEAMMATE != 0 && !both.is_empty() {
                    return say(format!("{{&c0b0team&cfff}} {both} at $[{{%y}}$]"));
                }
                say(format!("{} %q", name("enemy")))
            }
            "tp_msggetquad" | "tp_msggetpent" => {
                let quad = command == "tp_msggetquad";
                let seen = if quad { quad_near } else { pent_near };
                if flag & EYES != 0 && seen {
                    return nothing; // friend or enemy? it does not show
                }
                let own = items & if quad { IT_QUAD } else { IT_PENT } != 0;
                if own || seen {
                    self.message(c, "tp_msgenemypwr")
                } else {
                    say(format!("get {}", name(if quad { "quad" } else { "pent" })))
                }
            }
            "tp_msgquaddead" if quad_near => self.message(c, "tp_msgenemypwr"),
            "tp_msgquaddead" => say(format!("{} dead/over", name("quad"))),
            "tp_msgtook" => {
                if self.now - self.took_at > f64::from(c.number("tp_tooktimeout")) {
                    return nothing;
                }
                if self.took_flag & (QUAD | PENT | RING) == 0 {
                    return say(format!("{powers}took {} $[{{%Y}}$]", self.took));
                }
                if dead {
                    return say(format!("{} dead/over", name("quad")));
                }
                let need = if wants { " need %u" } else { "" };
                say(if power {
                    format!("{{&c0b0team&cfff}} $tp_powerups{need} $[{{%Y}}$]")
                } else {
                    "need %u $[{%Y}$]".to_owned()
                })
            }
            "tp_msgpoint" => {
                if flag == 0 {
                    return nothing;
                }
                if quad_near || pent_near || flag & EYES != 0 {
                    return self.message(c, "tp_msgenemypwr");
                }
                let point = &self.pointed.name;
                say(if flag & TEAMMATE != 0 {
                    format!("{{&c0b0{point}&cfff}} at $[{{%y}}$]")
                } else {
                    format!("{point} at $[{{%y}}$]")
                })
            }
            "tp_msgsafe" => {
                if dead {
                    return nothing;
                }
                if flag & ENEMY != 0 {
                    return if quad_near || pent_near {
                        self.message(c, "tp_msgenemypwr")
                    } else {
                        nothing
                    };
                }
                let armor = items & (IT_GA | IT_YA | IT_RA) != 0;
                let guns = match (rl, lg) {
                    (true, true) => name("rlg"),
                    (false, false) => String::new(),
                    _ => "$bestweapon".to_owned(),
                };
                let between = if armor && (rl || lg) {
                    name("separator")
                } else {
                    String::new()
                };
                let armor = if armor { "$colored_armor" } else { "" };
                say(format!(
                    "{{&c0b0safe&cfff}} {{&c0b0[&cfff}}{{%l}}{{&c0b0]&cfff}} {armor}{between}{guns}"
                ))
            }
            "tp_msgkillme" | "tp_msgutake" => {
                let mate = if flag & TEAMMATE != 0 {
                    format!("{{&c0b0{}&cfff}} ", self.pointed.name)
                } else {
                    String::new()
                };
                if command == "tp_msgutake" {
                    let you = if mate.is_empty() { "you " } else { "" };
                    return say(format!("{mate}{you}take{here}"));
                }
                if dead {
                    return nothing;
                }
                let mut text = format!("{mate}{{&cb1akill me [&cfff}}{{%l}}{{&cf2a]&cfff}} ");
                match held {
                    7 => text += &format!("{}:$rockets ", name("rl")),
                    8 => text += &format!("{}:$cells ", name("lg")),
                    _ => {}
                }
                if held != 7 && stats[ROCKETS] > 0 {
                    text += &format!("{} ", rockets(""));
                }
                if held != 8 && stats[CELLS] > 0 {
                    text += &cells("");
                }
                say(text)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team() -> Teamplay {
        let mut t = Teamplay {
            places: read_places(b"// x\r\n0 0 0 $loc_name_ra-room\r\n8000 0 0 big bridge\r\nbad\n"),
            now: 100.0,
            player: "killer".into(),
            ..Default::default()
        };
        t.stats[HEALTH] = 40;
        t.stats[ITEMS] = 4096 | 1 | 32 | IT_YA;
        t.stats[ARMOR] = 77;
        t.stats[ROCKETS] = 9;
        t.stats[ACTIVE] = 32;
        t.pointed.name = "nothing".into();
        t
    }

    #[test]
    fn macros_and_letters() {
        let mut c = Config::default();
        let mut t = team();
        assert_eq!(t.places.len(), 2);
        let mut get = |n: &str| t.macro_text(&c, n).unwrap();
        assert_eq!(get("location"), "&cf00ra&cfff-room");
        assert_eq!(get("weapon"), "{&cf13rl&cfff}");
        assert_eq!(get("weaponnum"), "7");
        assert_eq!(get("bestammo"), "9");
        assert_eq!(get("colored_armor"), "{&cff077&cfff}");
        assert_eq!(get("took"), "nothing");
        assert_eq!(get("need"), "armor/health");
        assert_eq!(get("ledstatus"), "$R");
        c.set("tp_loc_color", "0");
        t.at = [900.0, 0.0, 0.0];
        assert_eq!(
            t.letters(&c, "%h at %l 100%% %[h] %z"),
            "40 at big bridge 100% \u{10}40\u{11} %z"
        );
        assert!(MACROS.iter().all(|m| t.macro_text(&c, m).is_some()));
        assert_eq!(t.macro_text(&c, "nothing"), None);
    }

    #[test]
    fn ready_messages() {
        let mut c = Config::default();
        let mut t = team();
        let line = t.message(&c, "tp_msgreport").unwrap();
        assert_eq!(
            line,
            "$\\kil: $colored_armor/%h {&cf13rl&cfff}:$rockets $[{%l}$]"
        );
        assert_eq!(t.message(&c, "tp_msgtook").as_deref(), Some(""));
        assert_eq!(t.message(&c, "tp_nothing"), None);
        c.set("cl_fakename", "k1l");
        assert_eq!(
            t.message(&c, "tp_msgcoming").as_deref(),
            Some("coming $[{%l}$]")
        );
        let mut events = Vec::new();
        t.heard(&c, b"items/damage.wav", &mut events);
        assert_eq!(events, ["f_took"]);
        assert_eq!(
            t.macro_text(&c, "tookatloc").unwrap(),
            "{&c05fquad&cfff} at &cf00ra&cfff-room"
        );
        assert_eq!(
            t.message(&c, "tp_msgtook").as_deref(),
            Some("need %u $[{%Y}$]")
        );
    }

    #[test]
    fn lists_of_items() {
        let (flags, rank) = item_list("ra weapons -rl lg +quad", false);
        assert_eq!(flags, RA | GL | SNG | SSG | QUAD);
        assert_eq!(rank_of(&rank, RA | QUAD), Some(1));
        assert_eq!(rank_of(&rank, RL), None);
        assert_eq!(calendar(1_767_135_845), [2025, 12, 30, 23, 4]);
        assert_eq!(calendar(951_782_400), [2000, 2, 29, 0, 0]);
    }
}
