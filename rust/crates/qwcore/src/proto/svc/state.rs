//! What the messages describe.

use crate::proto::consts::UPDATE_BACKUP;

/// How many sound and temp-entity events are kept.
pub const MAX_EVENTS: usize = 256;
pub const MAX_DAMAGE_DONE: usize = 15;
/// ezQuake's `MAX_STATIC_ENTITIES`.
pub const MAX_STATIC_ENTITIES: usize = 4096;
/// ezQuake's `CL_MAX_EDICTS`, with replacement deltas.
pub const RD_MAX_EDICTS: usize = 32768;
/// The size of a block of a chunked download.
pub const CHUNK_SIZE: usize = 1024;
/// The packet of a frame, as an index into the frames.
pub const UPDATE_MASK: i32 = UPDATE_BACKUP as i32 - 1;

pub(super) const TE_EXPLOSION: u8 = 3;

/// [`PlayerState::flags`]. The last two need `Z_EXT_PF_ON_GROUND` and `Z_EXT_PF_SOLID`.
pub const PF_DEAD: i32 = 1 << 9;
pub const PF_ON_GROUND: i32 = 1 << 22;
pub const PF_SOLID: i32 = 1 << 23;
/// How the player moves (`PMC_*`, needs `Z_EXT_PM_TYPE`): 0 normal, 1 normal with jump held, 4 fly, the rest not by
/// himself.
pub const PF_PMC_SHIFT: i32 = 11;
pub const PF_PMC_MASK: i32 = 7;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityState {
    pub number: usize,
    pub flags: i32,
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: i32,
    pub skinnum: i32,
    pub effects: i32,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub trans: u8,
    pub colourmod: [u8; 3],
}

impl Default for EntityState {
    fn default() -> Self {
        EntityState {
            number: 0,
            flags: 0,
            modelindex: 0,
            frame: 0,
            colormap: 0,
            skinnum: 0,
            effects: 0,
            origin: [0.0; 3],
            angles: [0.0; 3],
            trans: 255,
            colourmod: [32; 3],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerState {
    pub flags: i32,
    pub frame: i32,
    pub msec: i32,
    pub modelindex: i32,
    pub skinnum: i32,
    pub effects: i32,
    pub weaponframe: i32,
    pub alpha: u8,
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    /// From the player's last command; 0 when the server did not send one.
    pub viewangles: [f32; 3],
    /// Forward, side and up of that command.
    pub movement: [i16; 3],
    /// Which of [`super::Parser::vwep`] is in the hands; 0 = the body carries its own.
    pub weapon: u8,
    /// The packet that carried this state; 0 = none.
    pub sequence: i32,
}

impl Default for PlayerState {
    fn default() -> Self {
        PlayerState {
            flags: 0,
            frame: 0,
            msec: 0,
            modelindex: 0,
            skinnum: 0,
            effects: 0,
            weaponframe: 0,
            alpha: 255,
            origin: [0.0; 3],
            velocity: [0.0; 3],
            viewangles: [0.0; 3],
            movement: [0; 3],
            weapon: 0,
            sequence: 0,
        }
    }
}

/// An entity of replacement deltas: the fields we use. Numbers 1 to 32 are the players, ourselves included.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RdEntity {
    /// 0 = the slot is empty.
    pub number: usize,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub modelindex: i32,
    pub modelindex2: i32,
    pub frame: i32,
    pub skinnum: i32,
    pub colormap: i32,
    pub effects: u32,
    /// `RD_MOVETYPE_*`, 64 = jump held, 128 = on ground.
    pub pmovetype: u8,
    /// Players: the last command.
    pub movement: [i16; 3],
    /// Players: units per second times 8.
    pub velocity: [i16; 3],
    /// Players: the angles they look at (the wire has the pitch divided by -3).
    pub view: [f32; 3],
    pub msec: i32,
    pub weaponframe: i32,
    pub alpha: u8,
    pub solid: bool,
}

impl Default for RdEntity {
    fn default() -> Self {
        RdEntity {
            number: 0,
            origin: [0.0; 3],
            angles: [0.0; 3],
            modelindex: 0,
            modelindex2: 0,
            frame: 0,
            skinnum: 0,
            colormap: 0,
            effects: 0,
            pmovetype: 0,
            movement: [0; 3],
            velocity: [0; 3],
            view: [0.0; 3],
            msec: 0,
            weaponframe: 0,
            alpha: 255,
            solid: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerInfo {
    pub userid: i32,
    pub frags: i32,
    pub ping: i32,
    pub pl: i32,
    /// [`super::Parser::now`] when the player joined.
    pub entered: f64,
    pub userinfo: Vec<u8>,
}

/// The entities of one packet.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The frame that our move of this packet asked a delta from; -1 = none. Set by who sends the moves.
    pub delta_sequence: i32,
    pub sequence: i32,
    pub valid: bool,
    pub entities: Vec<EntityState>,
}

impl Default for Frame {
    fn default() -> Self {
        Frame {
            delta_sequence: -1,
            sequence: 0,
            valid: false,
            entities: Vec::new(),
        }
    }
}

/// One `svc_download`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Download<'a> {
    /// `size` -1 = not found.
    Classic {
        size: i16,
        percent: u8,
        data: &'a [u8],
    },
    /// The announcement of a file; a `total` below 0 = refused.
    Announced { total: i32, name: Vec<u8> },
    /// Always [`CHUNK_SIZE`] bytes, with zeros at the end of the last one.
    Chunk { number: i32, data: &'a [u8] },
}

/// `TE_LIGHTNING1..3`: drawn as segments of `progs/bolt*.mdl` until `end_time`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    pub entity: i32,
    /// 1 to 3: bolt.mdl, bolt2.mdl, bolt3.mdl.
    pub kind: u8,
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub end_time: f64,
}

impl Default for Beam {
    fn default() -> Self {
        Beam {
            entity: 0,
            kind: 0,
            start: [0.0; 3],
            end: [0.0; 3],
            end_time: -1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Explosion {
    pub at: [f32; 3],
    pub start: f64,
}

impl Default for Explosion {
    fn default() -> Self {
        Explosion {
            at: [0.0; 3],
            start: -1.0,
        }
    }
}

/// A temp entity for the client to draw: impacts, blood, explosions, teleports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempEvent {
    /// `TE_*`; `None` from [`TempEvent::as_explosion`] = draw nothing.
    pub kind: Option<u8>,
    /// Of `TE_GUNSHOT` and `TE_BLOOD`.
    pub count: u8,
    pub at: [f32; 3],
    pub time: f64,
}

impl TempEvent {
    /// ezQuake's `r_explosiontype` on a `TE_EXPLOSION`: 0 all of it, 1 only the fireball, 2 teleport splash, 3 lightning
    /// blood, 4 blood, 5 gunshots, 6 blob, 9 only the particles, 10 nothing; 7 and 8 are looks of our own explosion.
    /// Other events stay as they are.
    pub fn as_explosion(self, look: i32) -> TempEvent {
        if self.kind != Some(TE_EXPLOSION) {
            return self;
        }
        let (kind, count) = match look {
            1 | 10 => (None, self.count),
            2 => (Some(11), self.count),
            3 => (Some(13), self.count),
            4 => (Some(12), 32),
            5 => (Some(2), 14),
            6 => (Some(4), self.count),
            _ => (self.kind, self.count),
        };
        TempEvent {
            kind,
            count,
            ..self
        }
    }
}

/// What a sound event plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// An index into [`super::Parser::sounds`].
    Listed(usize),
    /// One of KTX's countdown cues, sent as a play command outside the list.
    Local(&'static str),
    /// `svc_stopsound` for the entity and channel.
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundEvent {
    /// -1 for a local sound.
    pub entity: i32,
    pub channel: u8,
    pub sound: Sound,
    pub volume: f32,
    pub attenuation: f32,
    pub at: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticSound {
    pub sound: usize,
    pub volume: f32,
    pub attenuation: f32,
    pub at: [f32; 3],
}

/// KTX's `//tinfo`: what a team mate has, some times a second.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamInfo {
    pub when: f64,
    pub at: [f32; 3],
    pub health: i32,
    pub armor: i32,
    pub items: i32,
    /// Shells, nails, rockets, cells.
    pub counts: [i32; 4],
    /// Empty = the player's name.
    pub nick: Vec<u8>,
}

impl Default for TeamInfo {
    fn default() -> Self {
        TeamInfo {
            when: -1e9,
            at: [0.0; 3],
            health: 0,
            armor: 0,
            items: 0,
            counts: [0; 4],
            nick: Vec::new(),
        }
    }
}

/// KTX's `//wps`, for who has `wpsx` in the userinfo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeaponStat {
    pub attacks: i32,
    pub hits: i32,
}

/// Damage the watched player did to another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamageDone {
    pub at: [f32; 3],
    pub damage: i32,
    pub splash: bool,
    pub team: bool,
    pub when: f64,
}
