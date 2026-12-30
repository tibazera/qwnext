//! Decodes the messages of a server and keeps the state of the world they describe.
//!
//! It knows nothing about where the bytes came from (netchan, demo). The decoders follow ezQuake's `cl_parse.c`,
//! `cl_ents.c` and `cl_tent.c` field by field, as `src/proto/svc.cpp` does.

mod entities;
mod lines;
mod messages;
mod replacement;
mod state;

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::ops::Range;

use super::consts::{Extensions, MAX_CLIENTS, MAX_EDICTS, SUPPORTED, UPDATE_BACKUP};
use super::msg::{BadRead, Reader};
pub use state::*;

/// Why a message was refused. What came before it in the packet has been applied, so the session must end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Read(BadRead),
    UnknownMessage {
        id: u8,
        offset: usize,
    },
    UnknownTempEntity(u8),
    /// The server speaks another protocol than 28.
    WrongProtocol(u32),
    /// The server turned on extensions that were never announced: the ones in the way.
    NotAnnounced(Extensions),
    /// The message needs an extension that is off.
    NotNegotiated(&'static str),
    /// A number past the end of its table.
    OutOfRange {
        what: &'static str,
        value: i64,
    },
    TooMany(&'static str),
    Invalid(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Read(e) => e.fmt(f),
            Error::UnknownMessage { id, offset } => {
                write!(f, "unknown server message {id} at offset {offset}")
            }
            Error::UnknownTempEntity(id) => write!(f, "unknown temp entity {id}"),
            Error::WrongProtocol(v) => write!(f, "server returned protocol {v}, not 28"),
            Error::NotAnnounced(e) => write!(
                f,
                "server enabled extensions we did not announce: FTE {:#x}, FTE2 {:#x}, MVD1 {:#x}",
                e.fte, e.fte2, e.mvd1
            ),
            Error::NotNegotiated(what) => write!(f, "{what} without the extension"),
            Error::OutOfRange { what, value } => write!(f, "{what} out of range: {value}"),
            Error::TooMany(what) => write!(f, "too many {what}"),
            Error::Invalid(what) => write!(f, "invalid {what}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Read(e) => Some(e),
            _ => None,
        }
    }
}

impl From<BadRead> for Error {
    fn from(e: BadRead) -> Self {
        Error::Read(e)
    }
}

type Result<T> = std::result::Result<T, Error>;

/// Who reacts to the messages. A call comes in the middle of the packet, when its message has just been applied, and may
/// change the parser: what follows in the packet is then read with that change.
pub trait Host {
    fn stufftext(&mut self, _parser: &mut Parser, _text: &[u8]) {}
    fn print(&mut self, _parser: &mut Parser, _level: u8, _text: &[u8]) {}
    fn serverdata(&mut self, _parser: &mut Parser) {}
    /// `next` is where to ask for the rest of the list from; 0 when it is complete.
    fn soundlist_done(&mut self, _parser: &mut Parser, _next: usize) {}
    fn modellist_done(&mut self, _parser: &mut Parser, _next: usize) {}
    fn disconnect(&mut self, _parser: &mut Parser, _why: &[u8]) {}
    fn download(&mut self, _parser: &mut Parser, _message: &Download<'_>) {}
    /// Who reads what the server says to its client-side game.
    fn game(&mut self) -> Option<&mut dyn GameStream> {
        None
    }
}

/// Reacts to nothing.
impl Host for () {}

/// The running client-side module, or a predictor of our own. As those of [`Host`], a call may change the parser.
pub trait GameStream {
    /// False: the rest of the packet cannot be read.
    fn update_entity(&mut self, p: &mut Parser, number: usize, r: &mut Reader<'_>) -> bool;
    fn remove_entity(&mut self, p: &mut Parser, number: usize);
    /// Same meaning as [`GameStream::update_entity`].
    fn event(&mut self, p: &mut Parser, r: &mut Reader<'_>) -> bool;
    /// True: taken; false: nothing was read.
    fn temp_entity(&mut self, p: &mut Parser, r: &mut Reader<'_>) -> bool;
    /// `svc_setangle`; true: the view is not to be turned.
    fn turned(&mut self, _p: &mut Parser, _angles: [f32; 3]) -> bool {
        false
    }
    /// `svc_ezcsqc_setup`; false: the rest of the packet cannot be read.
    fn setup(&mut self, _p: &mut Parser, _r: &mut Reader<'_>) -> bool {
        false
    }
    /// True: shown already.
    fn own_beam(&mut self, _p: &mut Parser, _beam: &Beam) -> bool {
        false
    }
    /// True: shown already.
    fn exploded(&mut self, _p: &mut Parser, _at: [f32; 3]) -> bool {
        false
    }
}

/// The decoder and the state it updates.
#[derive(Clone, Debug)]
pub struct Parser {
    /// What we offered; the server may not turn on more.
    pub announced: Extensions,
    /// What is on, from `svc_serverdata`.
    pub ext: Extensions,
    /// MVD playback: `playerinfo` is a delta on the player's last state and `deltapacketentities` always builds on the
    /// previous frame (ezQuake's `cls.mvdplayback`).
    pub mvd: bool,
    /// The caller's clock for the message being parsed: demo time, or seconds of the session.
    pub now: f64,
    /// Whose stats the message being parsed carries (`dem_stats`); `None` = simply ours.
    pub stats_of: Option<usize>,
    /// The message being parsed went to somebody who is not watched: no centerprint, prints or tints.
    pub for_others: bool,

    pub servercount: i32,
    pub playernum: usize,
    pub spectator: bool,
    pub gamedir: Vec<u8>,
    pub levelname: Vec<u8>,
    /// `svc_serverdata`: gravity, stopspeed, maxspeed, spectatormaxspeed, accelerate, airaccelerate, wateraccelerate,
    /// friction, waterfriction, entgravity.
    pub movevars: [f32; 10],
    /// Index 0 is no model.
    pub models: Vec<Vec<u8>>,
    /// Index 0 is no sound.
    pub sounds: Vec<Vec<u8>>,
    /// Precache index of `progs/player.mdl`, the default model of a player.
    pub player_model: i32,
    /// The weapons in the hands of the players (`ZQ_VWEP`): the body without any, then one model for each `vw_index` (`-`
    /// shows none). Empty: the bodies carry their own, as in Quake.
    pub vwep: Vec<Vec<u8>>,
    pub serverinfo: BTreeMap<Vec<u8>, Vec<u8>>,
    /// `svc_lightstyle` patterns (`m` = normal).
    pub lightstyles: [Vec<u8>; 64],

    pub players: [PlayerInfo; MAX_CLIENTS],
    pub player_states: [PlayerState; MAX_CLIENTS],
    /// Ours, or in an MVD a copy of the watched player's.
    pub stats: [i32; 32],
    /// MVD: everybody's own.
    pub player_stats: [[i32; 32]; MAX_CLIENTS],
    /// Every stat as a client-side module asks for it.
    pub stat_numbers: [f32; 256],
    pub stat_texts: BTreeMap<u8, Vec<u8>>,
    pub team_info: [TeamInfo; MAX_CLIENTS],
    /// Per player: axe sg ssg ng sng gl rl lg.
    pub weapon_stats: [[WeaponStat; 8]; MAX_CLIENTS],
    /// Who watches this game over QTV.
    pub qtv_users: BTreeMap<i32, Vec<u8>>,
    /// Whom each spectator follows; `None` = nobody, or not told.
    pub following: [Option<usize>; MAX_CLIENTS],

    /// The newest `svc_centerprint`.
    pub centerprint: Vec<u8>,
    /// Goes up with each one, so that readers see repeats of the same text.
    pub centerprint_count: u64,
    /// What our player lost last, to armour and to health.
    pub damage_armor: u8,
    pub damage_blood: u8,
    pub damage_from: [f32; 3],
    pub damage_count: u64,
    /// The "bf" of an item taken.
    pub bonus_count: u64,
    /// `svc_smallkick` and `svc_bigkick`: our own shots.
    pub kick_count: u64,
    pub kick_big: bool,
    /// Damage the watched player did to others, the newest of it.
    pub damage_done: VecDeque<DamageDone>,
    pub damage_done_count: u64,
    /// Answers that the server held back, for our rate.
    pub choked: u64,

    /// The last `svc_setangle` (spawn, teleport): a player's own view snaps to it.
    pub set_angles: [f32; 3],
    /// With `MVD_LAG_TELEPORT`, why the last one came: 1 a teleporter, 2 a respawn.
    pub turn_kind: u8,
    pub set_angle_count: u64,
    /// `svc_setpause`: nothing moves until it ends.
    pub paused: bool,
    /// `svc_intermission`: the match is over, and the view is here until the next map.
    pub intermission: bool,
    pub intermission_origin: [f32; 3],
    pub intermission_angles: [f32; 3],

    pub beams: [Beam; 32],
    /// The sprites of `TE_EXPLOSION`.
    pub explosions: [Explosion; 16],
    /// Per player: when the last `svc_muzzleflash` came.
    pub muzzle_flash: [f64; MAX_CLIENTS],
    /// The newest [`MAX_EVENTS`]; readers keep the count to know what is new.
    pub temp_events: VecDeque<TempEvent>,
    pub temp_event_count: u64,
    /// The newest [`MAX_EVENTS`]; readers keep the count to know what is new.
    pub sound_events: VecDeque<SoundEvent>,
    pub sound_event_count: u64,
    /// The looping sounds of the map.
    pub static_sounds: Vec<StaticSound>,

    pub frames: [Frame; UPDATE_BACKUP],
    /// The packet of the newest complete frame; 0 = none.
    pub valid_sequence: i32,
    pub baselines: Vec<EntityState>,
    /// Torches, flames, false walls: there for the whole map.
    pub statics: Vec<EntityState>,
    /// Replacement deltas: replaced only by complete frames. As long as the highest number seen.
    pub rd_entities: Vec<RdEntity>,
    /// As long as the highest number seen.
    pub rd_baselines: Vec<RdEntity>,
    /// A reset-world marker arrived.
    pub rd_valid: bool,
    pub rd_time: f32,
    /// Reset-world markers seen: a frame with one needs nothing from before.
    pub rd_resets: u64,

    /// Messages seen, by number.
    pub counts: [u64; 256],
    pub entity_flushes: u64,
    /// The packet being, or last, parsed.
    pub last_sequence: i32,
    /// Every `svc_stufftext` of the last packet and where it was, so that a demo writer can rewrite them.
    pub stuffs: Vec<(Range<usize>, Vec<u8>)>,
    /// Where the `svc_download` messages of the last packet were (kept out of demos).
    pub downloads: Vec<Range<usize>>,

    watched: Option<usize>,
}

impl Default for Parser {
    fn default() -> Self {
        Parser {
            announced: SUPPORTED,
            ext: Extensions::default(),
            mvd: false,
            now: 0.0,
            stats_of: None,
            for_others: false,
            servercount: 0,
            playernum: 0,
            spectator: false,
            gamedir: Vec::new(),
            levelname: Vec::new(),
            movevars: [800.0, 100.0, 320.0, 500.0, 10.0, 0.7, 10.0, 4.0, 4.0, 1.0],
            models: vec![Vec::new()],
            sounds: vec![Vec::new()],
            player_model: 0,
            vwep: Vec::new(),
            serverinfo: BTreeMap::new(),
            lightstyles: [const { Vec::new() }; 64],
            players: Default::default(),
            player_states: Default::default(),
            stats: [0; 32],
            player_stats: [[0; 32]; MAX_CLIENTS],
            stat_numbers: [0.0; 256],
            stat_texts: BTreeMap::new(),
            team_info: Default::default(),
            weapon_stats: Default::default(),
            qtv_users: BTreeMap::new(),
            following: [None; MAX_CLIENTS],
            centerprint: Vec::new(),
            centerprint_count: 0,
            damage_armor: 0,
            damage_blood: 0,
            damage_from: [0.0; 3],
            damage_count: 0,
            bonus_count: 0,
            kick_count: 0,
            kick_big: false,
            damage_done: VecDeque::new(),
            damage_done_count: 0,
            choked: 0,
            set_angles: [0.0; 3],
            turn_kind: 0,
            set_angle_count: 0,
            paused: false,
            intermission: false,
            intermission_origin: [0.0; 3],
            intermission_angles: [0.0; 3],
            beams: Default::default(),
            explosions: Default::default(),
            muzzle_flash: [-1.0; MAX_CLIENTS],
            temp_events: VecDeque::new(),
            temp_event_count: 0,
            sound_events: VecDeque::new(),
            sound_event_count: 0,
            static_sounds: Vec::new(),
            frames: std::array::from_fn(|_| Frame::default()),
            valid_sequence: 0,
            baselines: vec![EntityState::default(); MAX_EDICTS],
            statics: Vec::new(),
            rd_entities: Vec::new(),
            rd_baselines: Vec::new(),
            rd_valid: false,
            rd_time: 0.0,
            rd_resets: 0,
            counts: [0; 256],
            entity_flushes: 0,
            last_sequence: 0,
            stuffs: Vec::new(),
            downloads: Vec::new(),
            watched: None,
        }
    }
}

impl Parser {
    pub fn new() -> Self {
        Self::default()
    }

    /// The player whose stats [`Parser::stats`] shows in an MVD.
    pub fn watched(&self) -> Option<usize> {
        self.watched
    }

    pub fn watch(&mut self, slot: Option<usize>) {
        self.watched = slot;
        if let Some(theirs) = slot.and_then(|s| self.player_stats.get(s))
            && self.mvd
        {
            self.stats = *theirs;
        }
    }

    fn add_temp_event(&mut self, event: TempEvent) {
        push_newest(&mut self.temp_events, event, MAX_EVENTS);
        self.temp_event_count += 1;
    }

    fn add_sound_event(&mut self, event: SoundEvent) {
        push_newest(&mut self.sound_events, event, MAX_EVENTS);
        self.sound_event_count += 1;
    }

    pub fn add_damage_done(&mut self, damage: DamageDone) {
        if damage.damage <= 0 {
            return;
        }
        let when = self.now;
        push_newest(
            &mut self.damage_done,
            DamageDone { when, ..damage },
            MAX_DAMAGE_DONE,
        );
        self.damage_done_count += 1;
    }

    /// The entity's own beam moves with every message; a new one takes a slot whose beam is over, if there is one.
    pub fn add_beam(&mut self, beam: Beam) {
        let now = self.now;
        let own = |b: &Beam| b.entity == beam.entity && b.end_time >= 0.0;
        let slot = self
            .beams
            .iter()
            .position(own)
            .or_else(|| self.beams.iter().position(|b| b.end_time < now));
        if let Some(slot) = slot {
            self.beams[slot] = beam;
        }
    }

    /// A temp entity that is only a position, as if it arrived at `when`.
    pub fn add_effect(&mut self, kind: u8, at: [f32; 3], when: f64) {
        self.add_temp_event(TempEvent {
            kind: kind.into(),
            count: 1,
            at,
            time: when,
        });
        if kind != TE_EXPLOSION {
            return;
        }
        // it also shows progs/s_explod.spr: the oldest slot goes
        let mut oldest = 0;
        for (i, e) in self.explosions.iter().enumerate() {
            if e.start < self.explosions[oldest].start {
                oldest = i;
            }
        }
        self.explosions[oldest] = Explosion { at, start: when };
    }
}

fn push_newest<T>(queue: &mut VecDeque<T>, item: T, most: usize) {
    if queue.len() >= most {
        queue.pop_front();
    }
    queue.push_back(item);
}

#[cfg(test)]
mod tests;
