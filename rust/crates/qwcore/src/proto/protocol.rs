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

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Usercmd {
    pub angles: [f32; 3],
    pub forward: i16,
    pub side: i16,
    pub up: i16,
    pub buttons: u8,
    pub impulse: u8,
}
