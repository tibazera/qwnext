//! Protocol 28 constants and the extension bits QWNext speaks. Values match `qwprot/src/protocol.h` (MVDSV, ezQuake).

pub const PROTOCOL_VERSION: u32 = 28;
pub const PROTO_FTE: u32 = u32::from_le_bytes(*b"FTEX");
pub const PROTO_FTE2: u32 = u32::from_le_bytes(*b"FTE2");
pub const PROTO_MVD1: u32 = u32::from_le_bytes(*b"MVD1");

pub const MAX_CLIENTS: usize = 32;
pub const MAX_EDICTS: usize = 2048;
/// How many frames are kept for deltas; a power of two.
pub const UPDATE_BACKUP: usize = 64;

// FTE_PEXT_*
pub const FTE_TRANS: u32 = 0x0000_0008;
/// STAT_TIME (the server's clock) with every packet.
pub const FTE_ACCURATE_TIMINGS: u32 = 0x0000_0040;
pub const FTE_HLBSP: u32 = 0x0000_0200;
pub const FTE_MODEL_DBL: u32 = 0x0000_1000;
pub const FTE_ENTITY_DBL: u32 = 0x0000_2000;
pub const FTE_ENTITY_DBL2: u32 = 0x0000_4000;
pub const FTE_FLOAT_COORDS: u32 = 0x0000_8000;
pub const FTE_COLOUR_MOD: u32 = 0x0008_0000;
pub const FTE_SPAWN_STATIC2: u32 = 0x0040_0000;
pub const FTE_256_PACKET_ENTITIES: u32 = 0x0100_0000;
pub const FTE_SOUND_DBL: u32 = 0x0000_0080;
/// Temp entities 14, 15, 17-21, which are decoded without it too.
pub const FTE_TE_BULLET: u32 = 0x0000_0400;
pub const FTE_CSQC: u32 = 0x4000_0000;
pub const FTE_CHUNKED_DOWNLOADS: u32 = 0x2000_0000;
// FTE_PEXT2_*
pub const FTE2_REPLACEMENT_DELTAS: u32 = 0x0000_0008;
// MVD_PEXT1_*
pub const MVD_FLOAT_COORDS: u32 = 1 << 0;
/// `svc_setangle` says why; the server turns the commands on their way.
pub const MVD_LAG_TELEPORT: u32 = 1 << 1;
/// The weapons and what flies, for a client that predicts them itself.
pub const MVD_EZCSQC: u32 = 1 << 10;

// Z_EXT_*
pub const Z_EXT_PM_TYPE: i32 = 1 << 0;
pub const Z_EXT_PM_TYPE_NEW: i32 = 1 << 1;
pub const Z_EXT_VIEW_HEIGHT: i32 = 1 << 2;
pub const Z_EXT_SERVER_TIME: i32 = 1 << 3;
pub const Z_EXT_PITCH_LIMITS: i32 = 1 << 4;
pub const Z_EXT_JOIN_OBSERVE: i32 = 1 << 5;
pub const Z_EXT_PF_ON_GROUND: i32 = 1 << 6;
pub const Z_EXT_VWEP: i32 = 1 << 7;
pub const Z_EXT_PF_SOLID: i32 = 1 << 8;
/// Every one of them: what the client says it knows.
pub const CLIENT_Z_EXT: i32 = (1 << 9) - 1;

/// The extension bits of each family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extensions {
    pub fte: u32,
    pub fte2: u32,
    pub mvd1: u32,
}

/// What this client can decode. Only these bits are ever announced.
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

/// The stat with the server's clock, in milliseconds.
pub const STAT_TIME: usize = 17;

/// One movement command (`usercmd_t` without its msec, which whoever sends it knows).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usercmd {
    /// Pitch, yaw and roll in degrees.
    pub angles: [f32; 3],
    pub forward: i16,
    pub side: i16,
    pub up: i16,
    /// 1 attack, 2 jump.
    pub buttons: u8,
    pub impulse: u8,
}

/// Messages from the server.
pub mod svc {
    pub const BAD: u8 = 0;
    pub const NOP: u8 = 1;
    pub const DISCONNECT: u8 = 2;
    pub const UPDATESTAT: u8 = 3;
    pub const SOUND: u8 = 6;
    pub const NQ_TIME: u8 = 7;
    pub const PRINT: u8 = 8;
    pub const STUFFTEXT: u8 = 9;
    pub const SETANGLE: u8 = 10;
    pub const SERVERDATA: u8 = 11;
    pub const LIGHTSTYLE: u8 = 12;
    pub const UPDATEFRAGS: u8 = 14;
    pub const STOPSOUND: u8 = 16;
    pub const DAMAGE: u8 = 19;
    pub const SPAWNSTATIC: u8 = 20;
    pub const FTE_SPAWNSTATIC2: u8 = 21;
    pub const SPAWNBASELINE: u8 = 22;
    pub const TEMP_ENTITY: u8 = 23;
    pub const SETPAUSE: u8 = 24;
    pub const CENTERPRINT: u8 = 26;
    pub const KILLEDMONSTER: u8 = 27;
    pub const FOUNDSECRET: u8 = 28;
    pub const SPAWNSTATICSOUND: u8 = 29;
    pub const INTERMISSION: u8 = 30;
    pub const FINALE: u8 = 31;
    pub const CDTRACK: u8 = 32;
    pub const SELLSCREEN: u8 = 33;
    pub const SMALLKICK: u8 = 34;
    pub const BIGKICK: u8 = 35;
    pub const UPDATEPING: u8 = 36;
    pub const UPDATEENTERTIME: u8 = 37;
    pub const UPDATESTATLONG: u8 = 38;
    pub const MUZZLEFLASH: u8 = 39;
    pub const UPDATEUSERINFO: u8 = 40;
    pub const DOWNLOAD: u8 = 41;
    pub const PLAYERINFO: u8 = 42;
    pub const NAILS: u8 = 43;
    pub const CHOKECOUNT: u8 = 44;
    pub const MODELLIST: u8 = 45;
    pub const SOUNDLIST: u8 = 46;
    pub const PACKETENTITIES: u8 = 47;
    pub const DELTAPACKETENTITIES: u8 = 48;
    pub const MAXSPEED: u8 = 49;
    pub const ENTGRAVITY: u8 = 50;
    pub const SETINFO: u8 = 51;
    pub const SERVERINFO: u8 = 52;
    pub const UPDATEPL: u8 = 53;
    pub const NAILS2: u8 = 54;
    pub const FTE_SOUNDEXTENDED: u8 = 55;
    pub const FTE_SOUNDLISTSHORT: u8 = 56;
    pub const FTE_MODELLISTSHORT: u8 = 60;
    pub const FTE_SPAWNBASELINE2: u8 = 66;
    pub const FTE_EFFECT: u8 = 74;
    pub const FTE_EFFECT2: u8 = 75;
    pub const FTE_CSQCENTITIES: u8 = 76;
    pub const FTE_PRECACHE: u8 = 77;
    pub const FTE_UPDATESTATSTRING: u8 = 78;
    pub const FTE_UPDATESTATFLOAT: u8 = 79;
    pub const FTE_TRAILPARTICLES: u8 = 80;
    pub const FTE_POINTPARTICLES: u8 = 81;
    pub const FTE_POINTPARTICLES1: u8 = 82;
    pub const FTE_CGAMEPACKET: u8 = 83;
    pub const FTE_VOICECHAT: u8 = 84;
    pub const FTE_UPDATEENTITIES: u8 = 86;
    pub const FTE_CGAMEPACKET_SIZED: u8 = 90;
    pub const FTE_TEMP_ENTITY_SIZED: u8 = 91;
    pub const FTE_CSQCENTITIES_SIZED: u8 = 92;
    pub const FTE_SPAWNSTATICSOUND2: u8 = 94;
}

/// Messages to the server.
pub mod clc {
    pub const NOP: u8 = 1;
    pub const MOVE: u8 = 3;
    pub const STRINGCMD: u8 = 4;
    pub const DELTA: u8 = 5;
    pub const TMOVE: u8 = 6;
}
