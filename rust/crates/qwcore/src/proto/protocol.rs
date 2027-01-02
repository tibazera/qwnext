//! Protocol 28 identifiers and extension masks, matching src/proto/protocol.h.
//! These describe the wire; they do not imply the Rust decoder supports every feature.
pub const VERSION: u32 = 28;
pub const FTE: u32 = u32::from_le_bytes(*b"FTEX");
pub const FTE2: u32 = u32::from_le_bytes(*b"FTE2");
pub const MVD1: u32 = u32::from_le_bytes(*b"MVD1");
pub const MAX_CLIENTS: usize = 32;
pub const MAX_EDICTS: usize = 2048;
pub const UPDATE_BACKUP: usize = 64;
pub const FTE_FLOAT_COORDS: u32 = 0x00008000;
pub const FTE_MODEL_DBL: u32 = 0x00001000;
pub const FTE_SOUND_DBL: u32 = 0x00000080;
pub const FTE2_REPLACEMENT_DELTAS: u32 = 0x00000008;
pub const MVD_FLOAT_COORDS: u32 = 1;
pub const MVD_LAG_TELEPORT: u32 = 2;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Extensions {
    pub fte: u32,
    pub fte2: u32,
    pub mvd1: u32,
}
impl Extensions {
    pub fn is_subset_of(self, offered: Self) -> bool {
        self.fte & !offered.fte == 0
            && self.fte2 & !offered.fte2 == 0
            && self.mvd1 & !offered.mvd1 == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Usercmd {
    pub angles: [f32; 3],
    pub forward: i16,
    pub side: i16,
    pub up: i16,
    pub buttons: u8,
    pub impulse: u8,
    /// -1 uses the send interval.
    pub msec: i32,
}
impl Default for Usercmd {
    fn default() -> Self {
        Self {
            angles: [0.; 3],
            forward: 0,
            side: 0,
            up: 0,
            buttons: 0,
            impulse: 0,
            msec: -1,
        }
    }
}

pub const FTE_TRANS: u32 = 0x8;
pub const FTE_ACCURATE_TIMINGS: u32 = 0x40;
pub const FTE_HLBSP: u32 = 0x200;
pub const FTE_ENTITY_DBL: u32 = 0x2000;
pub const FTE_ENTITY_DBL2: u32 = 0x4000;
pub const FTE_COLOUR_MOD: u32 = 0x80000;
pub const FTE_SPAWN_STATIC2: u32 = 0x400000;
pub const FTE_256_PACKET_ENTITIES: u32 = 0x1000000;
pub const FTE_TE_BULLET: u32 = 0x400;
pub const FTE_CSQC: u32 = 0x40000000;
pub const FTE_CHUNKED_DOWNLOADS: u32 = 0x20000000;
pub const MVD_EZCSQC: u32 = 1 << 10;
pub const CLIENT_ZEXT: u32 = 511;
pub const STAT_TIME: usize = 17;
pub const UPDATE_MASK: usize = UPDATE_BACKUP - 1;
/// Wire features decoded by the reference. Applications still opt in explicitly.
pub const SUPPORTED: Extensions = Extensions {
    fte: FTE_TRANS
        | FTE_HLBSP
        | FTE_MODEL_DBL
        | FTE_ENTITY_DBL
        | FTE_ENTITY_DBL2
        | FTE_FLOAT_COORDS
        | FTE_COLOUR_MOD
        | FTE_SPAWN_STATIC2
        | FTE_256_PACKET_ENTITIES
        | FTE_TE_BULLET
        | FTE_CHUNKED_DOWNLOADS
        | FTE_ACCURATE_TIMINGS,
    fte2: FTE2_REPLACEMENT_DELTAS,
    mvd1: MVD_FLOAT_COORDS | MVD_LAG_TELEPORT,
};

/// Server opcodes from the existing QuakeWorld protocol header.
pub mod svc {
    pub const SVC_BAD: u8 = 0;
    pub const SVC_NOP: u8 = 1;
    pub const SVC_DISCONNECT: u8 = 2;
    pub const SVC_UPDATESTAT: u8 = 3;
    pub const NQ_SVC_TIME: u8 = 7;
    pub const SVC_SOUND: u8 = 6;
    pub const SVC_PRINT: u8 = 8;
    pub const SVC_STUFFTEXT: u8 = 9;
    pub const SVC_SETANGLE: u8 = 10;
    pub const SVC_SERVERDATA: u8 = 11;
    pub const SVC_LIGHTSTYLE: u8 = 12;
    pub const SVC_UPDATEFRAGS: u8 = 14;
    pub const SVC_STOPSOUND: u8 = 16;
    pub const SVC_DAMAGE: u8 = 19;
    pub const SVC_SPAWNSTATIC: u8 = 20;
    pub const SVC_FTE_SPAWNSTATIC2: u8 = 21;
    pub const SVC_SPAWNBASELINE: u8 = 22;
    pub const SVC_TEMP_ENTITY: u8 = 23;
    pub const SVC_SETPAUSE: u8 = 24;
    pub const SVC_CENTERPRINT: u8 = 26;
    pub const SVC_KILLEDMONSTER: u8 = 27;
    pub const SVC_FOUNDSECRET: u8 = 28;
    pub const SVC_SPAWNSTATICSOUND: u8 = 29;
    pub const SVC_INTERMISSION: u8 = 30;
    pub const SVC_FINALE: u8 = 31;
    pub const SVC_CDTRACK: u8 = 32;
    pub const SVC_SELLSCREEN: u8 = 33;
    pub const SVC_SMALLKICK: u8 = 34;
    pub const SVC_BIGKICK: u8 = 35;
    pub const SVC_UPDATEPING: u8 = 36;
    pub const SVC_UPDATEENTERTIME: u8 = 37;
    pub const SVC_UPDATESTATLONG: u8 = 38;
    pub const SVC_MUZZLEFLASH: u8 = 39;
    pub const SVC_UPDATEUSERINFO: u8 = 40;
    pub const SVC_DOWNLOAD: u8 = 41;
    pub const SVC_PLAYERINFO: u8 = 42;
    pub const SVC_NAILS: u8 = 43;
    pub const SVC_CHOKECOUNT: u8 = 44;
    pub const SVC_MODELLIST: u8 = 45;
    pub const SVC_SOUNDLIST: u8 = 46;
    pub const SVC_PACKETENTITIES: u8 = 47;
    pub const SVC_DELTAPACKETENTITIES: u8 = 48;
    pub const SVC_MAXSPEED: u8 = 49;
    pub const SVC_ENTGRAVITY: u8 = 50;
    pub const SVC_SETINFO: u8 = 51;
    pub const SVC_SERVERINFO: u8 = 52;
    pub const SVC_UPDATEPL: u8 = 53;
    pub const SVC_NAILS2: u8 = 54;
    pub const SVC_FTE_MODELLISTSHORT: u8 = 60;
    pub const SVC_FTE_SOUNDEXTENDED: u8 = 55;
    pub const SVC_FTE_SOUNDLISTSHORT: u8 = 56;
    pub const SVC_FTE_SPAWNBASELINE2: u8 = 66;
    pub const SVC_FTE_EFFECT: u8 = 74;
    pub const SVC_FTE_EFFECT2: u8 = 75;
    pub const SVC_FTE_CSQCENTITIES: u8 = 76;
    pub const SVC_FTE_PRECACHE: u8 = 77;
    pub const SVC_FTE_UPDATESTATSTRING: u8 = 78;
    pub const SVC_FTE_UPDATESTATFLOAT: u8 = 79;
    pub const SVC_FTE_CGAMEPACKET: u8 = 83;
    pub const SVC_FTE_CGAMEPACKET_SIZED: u8 = 90;
    pub const SVC_FTE_TEMP_ENTITY_SIZED: u8 = 91;
    pub const SVC_FTE_CSQCENTITIES_SIZED: u8 = 92;
    pub const SVC_FTE_TRAILPARTICLES: u8 = 80;
    pub const SVC_FTE_POINTPARTICLES: u8 = 81;
    pub const SVC_FTE_POINTPARTICLES1: u8 = 82;
    pub const SVC_FTE_VOICECHAT: u8 = 84;
    pub const SVC_FTE_UPDATEENTITIES: u8 = 86;
    pub const SVC_FTE_SPAWNSTATICSOUND2: u8 = 94;
}

pub mod clc {
    pub const CLC_NOP: u8 = 1;
    pub const CLC_MOVE: u8 = 3;
    pub const CLC_STRINGCMD: u8 = 4;
    pub const CLC_DELTA: u8 = 5;
    pub const CLC_TMOVE: u8 = 6;
}
