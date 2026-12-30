//! The container of a BSP file: its version and its 15 lumps.

use std::fmt;

use crate::proto::checksum::block_checksum;

/// Why a map was refused. It can come from any server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadMap {
    TooShort,
    /// The first four bytes: not Quake's 29, nor BSP2 or 2PSB.
    Version([u8; 4]),
    /// A lump reaches past the end of the file.
    Lump(usize),
    /// There is none of what every map has.
    Missing(&'static str),
    /// Something names an entry that is not there.
    OutOfRange(&'static str),
    Invalid(&'static str),
    /// A walk down the tree would never end, or nearly.
    Endless,
}

impl fmt::Display for BadMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadMap::TooShort => f.write_str("the map has no whole header"),
            BadMap::Version(v) => write!(f, "map version {} is not one we read", v.escape_ascii()),
            BadMap::Lump(n) => write!(f, "lump {n} of the map reaches past its end"),
            BadMap::Missing(what) => write!(f, "the map has no {what}"),
            BadMap::OutOfRange(what) => write!(f, "the map names a {what} that it does not have"),
            BadMap::Invalid(what) => write!(f, "the map has an invalid {what}"),
            BadMap::Endless => f.write_str("the map has a tree without end"),
        }
    }
}

impl std::error::Error for BadMap {}

pub(super) const LUMPS: usize = 15;
const HEADER: usize = 4 + LUMPS * 8;

pub(super) const ENTITIES: usize = 0;
pub(super) const PLANES: usize = 1;
pub(super) const TEXTURES: usize = 2;
pub(super) const VERTEXES: usize = 3;
pub(super) const VISIBILITY: usize = 4;
pub(super) const NODES: usize = 5;
pub(super) const TEXINFO: usize = 6;
pub(super) const FACES: usize = 7;
pub(super) const LIGHTING: usize = 8;
pub(super) const CLIPNODES: usize = 9;
pub(super) const LEAFS: usize = 10;
pub(super) const EDGES: usize = 12;
pub(super) const SURFEDGES: usize = 13;
pub(super) const MODELS: usize = 14;

/// How wide the numbers of the file are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    /// 29: 16 bits.
    Quake,
    /// 2PSB: 32 bits, but the boxes of nodes and leafs.
    Psb,
    /// BSP2: 32 bits.
    Bsp2,
}

pub(super) struct Lumps<'a> {
    file: &'a [u8],
    pub format: Format,
}

impl<'a> Lumps<'a> {
    /// Half-Life's version 30 is not read: its textures are different.
    pub fn open(file: &'a [u8]) -> Result<Self, BadMap> {
        let version = match file.first_chunk::<4>() {
            Some(version) if file.len() >= HEADER => *version,
            _ => return Err(BadMap::TooShort),
        };
        let format = match &version {
            [29, 0, 0, 0] => Format::Quake,
            b"2PSB" => Format::Psb,
            b"BSP2" => Format::Bsp2,
            _ => return Err(BadMap::Version(version)),
        };
        Ok(Lumps { file, format })
    }

    pub fn wide(&self) -> bool {
        self.format != Format::Quake
    }

    pub fn get(&self, lump: usize) -> Result<&'a [u8], BadMap> {
        lump_of(self.file, lump).ok_or(BadMap::Lump(lump))
    }

    /// The whole records of a lump.
    pub fn records(&self, lump: usize, size: usize) -> Result<Records<'a>, BadMap> {
        let data = self.get(lump)?;
        Ok(Records { data, size })
    }

    /// Where the lumps end, on a multiple of 4: more may follow (BSPX).
    pub fn after(&self) -> &'a [u8] {
        let end = (0..LUMPS)
            .filter(|&i| self.get(i).is_ok())
            .map(|i| {
                let [at, size] = range_of(self.file, i);
                at + size
            })
            .max()
            .unwrap_or(0);
        self.file.get(end.next_multiple_of(4)..).unwrap_or_default()
    }

    pub fn file(&self) -> &'a [u8] {
        self.file
    }
}

/// Place and size of a lump, as the header has them. The header must be there.
fn range_of(file: &[u8], lump: usize) -> [usize; 2] {
    [4 + lump * 8, 8 + lump * 8].map(|at| u32_at(file, at) as usize)
}

fn lump_of(file: &[u8], lump: usize) -> Option<&[u8]> {
    let [at, size] = range_of(file, lump);
    file.get(at..)?.get(..size)
}

#[derive(Clone, Copy)]
pub(super) struct Records<'a> {
    data: &'a [u8],
    size: usize,
}

impl<'a> Records<'a> {
    pub fn len(&self) -> usize {
        self.data.len() / self.size
    }

    pub fn get(&self, index: usize) -> Option<&'a [u8]> {
        self.data
            .get(index.checked_mul(self.size)?..)?
            .get(..self.size)
    }

    pub fn iter(&self) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        self.data.chunks_exact(self.size)
    }
}

/// The four bytes at a place that the caller knows to be there; zeros past the end.
fn four(data: &[u8], at: usize) -> [u8; 4] {
    data.get(at..)
        .and_then(|rest| rest.first_chunk())
        .copied()
        .unwrap_or_default()
}

pub(super) fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(four(data, at))
}

pub(super) fn i32_at(data: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(four(data, at))
}

pub(super) fn f32_at(data: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(four(data, at))
}

pub(super) fn vec3_at(data: &[u8], at: usize) -> [f32; 3] {
    [0, 4, 8].map(|k| f32_at(data, at + k))
}

pub(super) fn u16_at(data: &[u8], at: usize) -> u16 {
    let bytes = data.get(at..).and_then(|rest| rest.first_chunk());
    u16::from_le_bytes(bytes.copied().unwrap_or_default())
}

/// A BSP some engine can load: version 29, 30 (Half-Life), BSP2 or 2PSB, with all lumps inside the file.
pub fn is_valid(file: &[u8]) -> bool {
    file.len() >= HEADER
        && matches!(
            file,
            [29 | 30, 0, 0, 0, ..] | [b'B', b'S', b'P', b'2', ..] | [b'2', b'P', b'S', b'B', ..]
        )
        && (0..LUMPS).all(|i| lump_of(file, i).is_some())
}

/// The checksums of a map, as the server works them out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checksums {
    /// Every lump but the entities.
    pub all: u32,
    /// Without what a new vis changes either: visibility, leafs and nodes.
    pub geometry: u32,
}

pub fn checksums(file: &[u8]) -> Result<Checksums, BadMap> {
    if file.len() < HEADER {
        return Err(BadMap::TooShort);
    }
    let mut sums = Checksums::default();
    for i in (0..LUMPS).filter(|&i| i != ENTITIES) {
        let sum = block_checksum(lump_of(file, i).ok_or(BadMap::Lump(i))?);
        sums.all ^= sum;
        if !matches!(i, VISIBILITY | LEAFS | NODES) {
            sums.geometry ^= sum;
        }
    }
    Ok(sums)
}

/// What a client sends in "prespawn" for [`Checksums::geometry`], as ezQuake does (`Com_TranslateMapChecksum`): the free
/// versions of the id maps count as the originals.
pub fn client_checksum(map: &str, geometry: u32) -> u32 {
    const FREE: [(&str, u32, u32); 9] = [
        ("maps/dm1.bsp", 0xc5c7_dab3, 0x7d37_618e),
        ("maps/dm2.bsp", 0x65f6_3634, 0x7b33_7440),
        ("maps/dm3.bsp", 0x15e2_0df8, 0x9127_81ae),
        ("maps/dm4.bsp", 0x9c6f_e4bf, 0xc374_df89),
        ("maps/dm5.bsp", 0xb02d_48fd, 0x77ca_7ce5),
        ("maps/dm6.bsp", 0x5208_da2b, 0x200c_8b5d),
        ("maps/end.bsp", 0xbbd4_b4a5, 0xf89b_12ae),
        ("maps/end.bsp", 0xbbd4_b4a5, 0x924f_4d33),
        ("maps/e2m2.bsp", 0xaf96_1d4d, 0xa231_26c5),
    ];
    FREE.iter()
        .find(|(name, _, free)| *name == map && *free == geometry)
        .map_or(geometry, |(_, original, _)| *original)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fifteen lumps of four bytes.
    fn map() -> Vec<u8> {
        let mut file = vec![29, 0, 0, 0];
        for i in 0..LUMPS {
            file.extend(((HEADER + i * 4) as u32).to_le_bytes());
            file.extend(4_u32.to_le_bytes());
        }
        file.resize(HEADER + LUMPS * 4, 0);
        file
    }

    #[test]
    fn checksums_leave_out_what_may_change() {
        let changed = |lump: usize| {
            let mut file = map();
            file[HEADER + lump * 4] ^= 1;
            checksums(&file).unwrap()
        };
        let same = checksums(&map()).unwrap();
        assert_ne!(changed(VISIBILITY).all, same.all);
        assert_eq!(changed(VISIBILITY).geometry, same.geometry);
        assert_ne!(changed(TEXTURES).geometry, same.geometry);
        assert_eq!(changed(ENTITIES), same);
    }

    #[test]
    fn free_maps_count_as_the_originals() {
        assert_eq!(client_checksum("maps/dm3.bsp", 0x9127_81ae), 0x15e2_0df8);
        assert_eq!(client_checksum("maps/dm2.bsp", 0x9127_81ae), 0x9127_81ae);
    }

    #[test]
    fn lumps_stay_in_the_file() {
        let mut file = map();
        assert!(is_valid(&file) && Lumps::open(&file).unwrap().after().is_empty());
        file.pop();
        assert!(!is_valid(&file));
        assert_eq!(checksums(&file), Err(BadMap::Lump(14)));
        assert!(Lumps::open(&file).unwrap().get(14).is_err());
        assert!(matches!(Lumps::open(&file[..50]), Err(BadMap::TooShort)));
        file[0] = 30;
        assert!(matches!(Lumps::open(&file), Err(BadMap::Version(_))));
    }
}
