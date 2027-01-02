//! Minimal read-only virtual file system: loose files, `.pak` and `.pk3` archives,
//! path containment helpers, and BSP map checksum utilities matching `src/fs/vfs.cpp`.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use crate::proto::checksum::block_checksum;

/// Windows falls back to Latin-1 for paths from old configs. Unix accepts raw bytes.
pub fn utf8_path(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    {
        match std::str::from_utf8(bytes) {
            Ok(s) => PathBuf::from(s),
            Err(_) => PathBuf::from(bytes.iter().copied().map(char::from).collect::<String>()),
        }
    }
}

/// What is ours in the Quake folder: textures, models, configs.
/// Searched after the mod of the server and before `qw`.
pub const OWN_FOLDER: &str = "qwnext";

/// The optional art release folder, mounted using the same ZIP reader as `.pk3` packs.
pub const ART_FOLDER: &str = "arte-v2";

/// Metadata for an optional art release archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArtPack {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// Optional art release packs matching `src/fs/vfs.h`.
pub const ART_PACKS: [ArtPack; 3] = [
    ArtPack {
        name: "qwnext-arte.zip",
        size: 767_822_623,
        sha256: "13e714942697833b7b773a2a7aa889e4e0c9c226e17b492a1be248d0ebd02dfc",
    },
    ArtPack {
        name: "qwnext-texturas.zip",
        size: 1_802_566_933,
        sha256: "957a85a4358e455c7e09b2f69bb17d7b0bb96cfef847bc3ec969b290f608f523",
    },
    ArtPack {
        name: "qwnext-complementos-r1.zip",
        size: 868_330_197,
        sha256: "0fd39f453b9a7c56a793797d296fc4652ffa5bb3b9f8276a65019e8c0c41f110",
    },
];

/// Returns `true` for a relative path made of safe components
/// (no `..`, no `.`, no empty segments, no leading `/`, no drive colon or backslash).
pub fn safe_relative_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains(':') {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn weakly_canonical(path: &Path) -> Option<PathBuf> {
    let mut existing = path.to_path_buf();
    let mut tail = Vec::new();
    while !existing.exists() {
        let name = existing.file_name()?.to_os_string();
        tail.push(name);
        if !existing.pop() {
            return None;
        }
    }
    let mut base = fs::canonicalize(&existing).ok()?;
    for name in tail.into_iter().rev() {
        base.push(name);
    }
    let mut norm = PathBuf::new();
    for comp in base.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                norm.pop();
            }
            other => norm.push(other.as_os_str()),
        }
    }
    Some(norm)
}

/// Returns `true` if the real (symlink-resolved) path of `path` stays strictly inside `root`.
pub fn inside_root(root: &Path, path: &Path) -> bool {
    let Some(r) = weakly_canonical(root) else {
        return false;
    };
    let Some(c) = weakly_canonical(path) else {
        return false;
    };
    match c.strip_prefix(&r) {
        Ok(rel) => !rel.as_os_str().is_empty(),
        Err(_) => false,
    }
}

/// `dir/name`, or the entry of `dir` that differs from it only in ASCII case.
pub fn any_case(dir: &Path, name: &str) -> PathBuf {
    let exact = dir.join(name);
    if exact.exists() {
        return exact;
    }
    let want = name.to_ascii_lowercase();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            if fname.to_string_lossy().to_ascii_lowercase() == want {
                return entry.path();
            }
        }
    }
    exact
}

/// Returns `true` when both optional art packs exist in `own/arte-v2` with expected sizes.
pub fn art_installed(own: &Path) -> bool {
    ART_PACKS.iter().all(|pack| {
        fs::metadata(own.join(ART_FOLDER).join(pack.name))
            .map(|m| m.len() == pack.size)
            .unwrap_or(false)
    })
}

fn le16(bytes: &[u8], off: usize) -> Option<u16> {
    let slice = bytes.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn le32(bytes: &[u8], off: usize) -> Option<u32> {
    let slice = bytes.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn slurp(file: &Path, pos: u64, len: Option<usize>) -> Option<Vec<u8>> {
    let mut f = File::open(file).ok()?;
    f.seek(SeekFrom::Start(pos)).ok()?;
    match len {
        Some(n) => {
            let mut out = vec![0u8; n];
            f.read_exact(&mut out).ok()?;
            Some(out)
        }
        None => {
            let mut out = Vec::new();
            f.read_to_end(&mut out).ok()?;
            Some(out)
        }
    }
}

fn cstr_prefix(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

#[derive(Clone, Debug)]
struct PakEntry {
    name: String,
    pos: u32,
    len: u32,
}

#[derive(Clone, Debug)]
struct Source {
    dir: PathBuf,
    /// `id1`, `qw` or ours: what is linked there, the player linked. Nothing that a server sends can make a link.
    own: bool,
    pak_file: Option<PathBuf>,
    entries: Vec<PakEntry>,
}

#[derive(Clone, Copy, Debug)]
struct ZipEntry {
    file: usize,
    header: u32,
    packed: u32,
    size: u32,
    deflated: bool,
    art: bool,
}

/// Read-only virtual file system searching `gamedir`, `qwnext`, `qw`, and `id1`.
/// Per game directory: highest `pak{0..99}.pak` first, then loose files.
/// `.pk3` archives (reverse name order) are searched last unless `packs = true`.
#[derive(Clone, Debug)]
pub struct Vfs {
    base: PathBuf,
    sources: Vec<Source>,
    zips: Vec<PathBuf>,
    zip_entries: HashMap<String, ZipEntry>,
}

impl Vfs {
    pub fn new(basedir: impl AsRef<Path>, gamedir: &str) -> Self {
        let base = basedir.as_ref().to_path_buf();
        let mut games = Vec::new();
        if !gamedir.is_empty()
            && gamedir != "id1"
            && gamedir != "qw"
            && gamedir != OWN_FOLDER
            && safe_relative_path(gamedir)
            && !gamedir.contains('/')
        {
            games.push(gamedir.to_string());
        }
        games.push(OWN_FOLDER.to_string());
        games.push("qw".to_string());
        games.push("id1".to_string());

        let mut vfs = Self {
            base,
            sources: Vec::new(),
            zips: Vec::new(),
            zip_entries: HashMap::new(),
        };

        for g in games {
            let own = g == "id1" || g == "qw" || g == OWN_FOLDER;
            let d = if own {
                any_case(&vfs.base, &g)
            } else {
                vfs.base.join(&g)
            };
            if !own && !inside_root(&vfs.base, &d) {
                continue;
            }
            if !d.is_dir() {
                vfs.sources.push(Source {
                    dir: d,
                    own,
                    pak_file: None,
                    entries: Vec::new(),
                });
                continue;
            }

            let mut paks = Vec::new();
            for i in 0..100 {
                let pak = any_case(&d, &format!("pak{i}.pak"));
                let Ok(meta) = fs::metadata(&pak) else {
                    break;
                };
                let file_size = meta.len();
                if !own && !inside_root(&vfs.base, &pak) {
                    continue;
                }
                let Some(hdr) = slurp(&pak, 0, Some(12)) else {
                    continue;
                };
                if &hdr[0..4] != b"PACK" {
                    continue;
                }
                let (Some(dirofs), Some(dirlen)) = (le32(&hdr, 4), le32(&hdr, 8)) else {
                    continue;
                };
                let dirofs_u64 = u64::from(dirofs);
                let dirlen_u64 = u64::from(dirlen);
                if dirofs_u64 > file_size
                    || dirlen_u64 > file_size - dirofs_u64
                    || !dirlen.is_multiple_of(64)
                {
                    continue;
                }
                let Some(dir) = slurp(&pak, dirofs_u64, Some(dirlen as usize)) else {
                    continue;
                };
                let mut entries = Vec::new();
                for chunk in dir.as_chunks::<64>().0 {
                    let raw_name = cstr_prefix(&chunk[..56]);
                    let name = String::from_utf8_lossy(raw_name).to_ascii_lowercase();
                    let (Some(pos), Some(len)) = (le32(chunk, 56), le32(chunk, 60)) else {
                        continue;
                    };
                    if u64::from(pos) > file_size || u64::from(len) > file_size - u64::from(pos) {
                        continue;
                    }
                    entries.push(PakEntry { name, pos, len });
                }
                paks.push(Source {
                    dir: PathBuf::new(),
                    own,
                    pak_file: Some(pak),
                    entries,
                });
            }
            paks.reverse();
            vfs.sources.extend(paks);
            vfs.sources.push(Source {
                dir: d.clone(),
                own,
                pak_file: None,
                entries: Vec::new(),
            });

            let mut zips = Vec::new();
            if let Ok(entries) = fs::read_dir(&d) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let is_pk3 = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("pk3"));
                    if is_pk3 && (own || inside_root(&vfs.base, &path)) {
                        zips.push(path);
                    }
                }
            }
            zips.sort_by(|a, b| b.cmp(a));
            for z in zips {
                vfs.add_zip(&z, false);
            }
        }

        let own = any_case(&vfs.base, OWN_FOLDER);
        for pack in ART_PACKS {
            let file = own.join(ART_FOLDER).join(pack.name);
            if fs::metadata(&file).is_ok_and(|m| m.len() == pack.size) {
                vfs.add_zip(&file, true);
            }
        }

        vfs
    }

    fn add_zip(&mut self, file: &Path, art: bool) {
        let Ok(meta) = fs::metadata(file) else {
            return;
        };
        let file_size = meta.len();
        if !(22..=u64::from(u32::MAX)).contains(&file_size) {
            return;
        }
        let tail_len = file_size.min(22 + 65535) as usize;
        let tail_pos = file_size - tail_len as u64;
        let Some(tail) = slurp(file, tail_pos, Some(tail_len)) else {
            return;
        };
        let mut e = tail.len() - 22;
        while e > 0 && le32(&tail, e) != Some(0x0605_4b50) {
            e -= 1;
        }
        if le32(&tail, e) != Some(0x0605_4b50) {
            return;
        }
        let (Some(dir_len), Some(dir_pos)) = (le32(&tail, e + 12), le32(&tail, e + 16)) else {
            return;
        };
        const MAX_ENTRY: u32 = 256 << 20;
        if u64::from(dir_pos) > file_size || u64::from(dir_len) > file_size - u64::from(dir_pos) {
            return;
        }
        let Some(dir) = slurp(file, u64::from(dir_pos), Some(dir_len as usize)) else {
            return;
        };
        let file_index = self.zips.len();
        self.zips.push(file.to_path_buf());

        let mut p = 0usize;
        while let Some(sig) = le32(&dir, p) {
            if sig != 0x0201_4b50 || p + 46 > dir.len() {
                break;
            }
            let (
                Some(flags),
                Some(method),
                Some(packed),
                Some(size),
                Some(name_len),
                Some(extra_len),
                Some(comment_len),
                Some(header),
            ) = (
                le16(&dir, p + 8),
                le16(&dir, p + 10),
                le32(&dir, p + 20),
                le32(&dir, p + 24),
                le16(&dir, p + 28),
                le16(&dir, p + 30),
                le16(&dir, p + 32),
                le32(&dir, p + 42),
            )
            else {
                break;
            };
            let name_len = usize::from(name_len);
            let next = p
                .saturating_add(46)
                .saturating_add(name_len)
                .saturating_add(usize::from(extra_len))
                .saturating_add(usize::from(comment_len));
            if p + 46 + name_len > dir.len() {
                break;
            }
            let raw_name = &dir[p + 46..p + 46 + name_len];
            let mut name = String::from_utf8_lossy(raw_name).into_owned();
            if art {
                let Some(stripped) = name.strip_prefix("qwnext/") else {
                    p = next;
                    continue;
                };
                if !safe_relative_path(stripped) {
                    p = next;
                    continue;
                }
                name = stripped.to_string();
            }
            let valid_method = if method == 0 {
                packed == size
            } else {
                method == 8
            };
            if (flags & 1) == 0
                && valid_method
                && size <= MAX_ENTRY
                && packed <= MAX_ENTRY
                && u64::from(header) < file_size
                && u64::from(packed) < file_size - u64::from(header)
            {
                let key = name.to_ascii_lowercase();
                self.zip_entries.entry(key).or_insert(ZipEntry {
                    file: file_index,
                    header,
                    packed,
                    size,
                    deflated: method == 8,
                    art,
                });
            }
            if next <= p {
                break;
            }
            p = next;
        }
    }

    fn read_zip(&self, lower_path: &str, art_only: bool) -> Option<Vec<u8>> {
        let z = self.zip_entries.get(lower_path)?;
        if art_only && !z.art {
            return None;
        }
        let zip_path = self.zips.get(z.file)?;
        let local = slurp(zip_path, u64::from(z.header), Some(30))?;
        if le32(&local, 0) != Some(0x0403_4b50) {
            return None;
        }
        let name_len = u64::from(le16(&local, 26)?);
        let extra_len = u64::from(le16(&local, 28)?);
        let data_pos = u64::from(z.header)
            .checked_add(30)?
            .checked_add(name_len)?
            .checked_add(extra_len)?;
        let data = slurp(zip_path, data_pos, Some(z.packed as usize))?;
        if !z.deflated {
            return Some(data);
        }
        let out =
            miniz_oxide::inflate::decompress_to_vec_with_limit(&data, z.size as usize).ok()?;
        if out.len() != z.size as usize {
            return None;
        }
        Some(out)
    }

    /// Reads an entry exclusively from mounted optional art packs.
    pub fn read_art(&self, path: &str) -> Option<Vec<u8>> {
        if !safe_relative_path(path) {
            return None;
        }
        self.read_zip(&path.to_ascii_lowercase(), true)
    }

    fn allows(&self, src: &Source, path: &Path) -> bool {
        src.own || inside_root(&self.base, path) || inside_root(&src.dir, path)
    }

    /// Reads a file from the VFS. When `packs` is true, non-art `.pk3` entries take precedence.
    /// `copy` selects which copy behind the active one to return (loose and `.pak` only).
    pub fn read(&self, path: &str, packs: bool, mut copy: i32) -> Option<Vec<u8>> {
        if !safe_relative_path(path) {
            return None;
        }
        let want = path.to_ascii_lowercase();
        if packs
            && let Some(entry) = self.zip_entries.get(&want)
            && !entry.art
            && let Some(data) = self.read_zip(&want, false)
        {
            return Some(data);
        }
        for src in &self.sources {
            match &src.pak_file {
                None => {
                    let f = src.dir.join(path);
                    if f.is_file() && self.allows(src, &f) {
                        if copy <= 0 {
                            return slurp(&f, 0, None);
                        }
                        copy -= 1;
                    }
                }
                Some(pak_file) => {
                    for e in &src.entries {
                        if e.name == want {
                            if copy <= 0 {
                                return slurp(pak_file, u64::from(e.pos), Some(e.len as usize));
                            }
                            copy -= 1;
                        }
                    }
                }
            }
        }
        if copy > 0 {
            None
        } else {
            self.read_zip(&want, packs)
        }
    }

    /// Lower-case names of subdirectories (or files when `files = true`) inside `dir`, deduplicated.
    pub fn folders(&self, dir: &str, files: bool) -> Vec<String> {
        let mut out = Vec::new();
        if !safe_relative_path(dir) {
            return out;
        }
        for src in &self.sources {
            if src.pak_file.is_some() {
                continue;
            }
            let root = src.dir.join(dir);
            if !self.allows(src, &root) {
                continue;
            }
            if let Ok(entries) = fs::read_dir(&root) {
                for entry in entries.flatten() {
                    // of what a link leads to
                    let Ok(ft) = fs::metadata(entry.path()) else {
                        continue;
                    };
                    let ok = if files { ft.is_file() } else { ft.is_dir() };
                    if ok {
                        out.push(entry.file_name().to_string_lossy().to_ascii_lowercase());
                    }
                }
            }
        }
        let start = format!("{}/", dir.to_ascii_lowercase());
        let mut collect_packed = |name: &str| {
            let lower = name.to_ascii_lowercase();
            let Some(rest) = lower.strip_prefix(&start) else {
                return;
            };
            if rest.is_empty() {
                return;
            }
            match rest.find('/') {
                None if files => out.push(rest.to_string()),
                Some(slash) if !files => out.push(rest[..slash].to_string()),
                _ => {}
            }
        };
        for src in &self.sources {
            for e in &src.entries {
                collect_packed(&e.name);
            }
        }
        for name in self.zip_entries.keys() {
            collect_packed(name);
        }
        out.sort();
        out.dedup();
        out
    }
}

/// Pair of QuakeWorld BSP checksums: full (excluding entities) and `checksum2` (also excluding vis/nodes/leafs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapChecksums {
    pub checksum: u32,
    pub checksum2: u32,
}

/// Returns `true` for a BSP the engine can load: version 29 (Quake), 30 (Half-Life), `BSP2` or `2PSB`,
/// with all 15 lumps inside the buffer.
pub fn valid_bsp(bsp: &[u8]) -> bool {
    const LUMPS: usize = 15;
    if bsp.len() < 4 + LUMPS * 8 {
        return false;
    }
    let version = le32(bsp, 0).unwrap_or(0);
    let known = version == 29 || version == 30 || &bsp[..4] == b"BSP2" || &bsp[..4] == b"2PSB";
    if !known {
        return false;
    }
    for i in 0..LUMPS {
        let (Some(ofs), Some(len)) = (le32(bsp, 4 + i * 8), le32(bsp, 8 + i * 8)) else {
            return false;
        };
        let ofs = ofs as usize;
        let len = len as usize;
        if ofs > bsp.len() || len > bsp.len() - ofs {
            return false;
        }
    }
    true
}

/// Map checksums as computed by the server (all lumps except entities; `checksum2` also skips vis, leafs, nodes).
pub fn map_checksums(bsp: &[u8]) -> Option<MapChecksums> {
    const LUMPS: usize = 15;
    const ENTITIES: usize = 0;
    const VISIBILITY: usize = 4;
    const NODES: usize = 5;
    const LEAFS: usize = 10;
    if bsp.len() < 4 + LUMPS * 8 {
        return None;
    }
    let mut c = MapChecksums::default();
    for i in 0..LUMPS {
        if i == ENTITIES {
            continue;
        }
        let ofs = le32(bsp, 4 + i * 8)? as usize;
        let len = le32(bsp, 8 + i * 8)? as usize;
        if ofs > bsp.len() || len > bsp.len() - ofs {
            return None;
        }
        let v = block_checksum(&bsp[ofs..ofs + len]);
        c.checksum ^= v;
        if i == VISIBILITY || i == LEAFS || i == NODES {
            continue;
        }
        c.checksum2 ^= v;
    }
    Some(c)
}

/// What a client sends in `prespawn` (`Com_TranslateMapChecksum`): translates known GPL id map checksums
/// to their original equivalents.
pub fn client_map_checksum(map: &str, checksum2: u32) -> u32 {
    const GPL: [(&str, u32, u32); 9] = [
        ("maps/dm1.bsp", 0xc5c7_dab3, 0x7d37_618e),
        ("maps/dm2.bsp", 0x65f6_3634, 0x7b33_7440),
        ("maps/dm3.bsp", 0x15e2_0df8, 0x9127_81ae),
        ("maps/dm4.bsp", 0x9c6fe4bf, 0xc374_df89),
        ("maps/dm5.bsp", 0xb02d_48fd, 0x77ca_7ce5),
        ("maps/dm6.bsp", 0x5208_da2b, 0x200c_8b5d),
        ("maps/end.bsp", 0xbbd4_b4a5, 0xf89b_12ae),
        ("maps/end.bsp", 0xbbd4_b4a5, 0x924f_4d33),
        ("maps/e2m2.bsp", 0xaf96_1d4d, 0xa231_26c5),
    ];
    for &(name, original, gpl) in &GPL {
        if map == name && checksum2 == gpl {
            return original;
        }
    }
    checksum2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_path_rejects_traversal_and_absolute() {
        assert!(safe_relative_path("maps/dm6.bsp"));
        assert!(safe_relative_path("id1/pak0.pak"));
        assert!(!safe_relative_path(""));
        assert!(!safe_relative_path("/etc/passwd"));
        assert!(!safe_relative_path("a\\b"));
        assert!(!safe_relative_path("C:/maps/dm6.bsp"));
        assert!(!safe_relative_path("../dm6.bsp"));
        assert!(!safe_relative_path("maps/../dm6.bsp"));
        assert!(!safe_relative_path("./dm6.bsp"));
        assert!(!safe_relative_path("maps//dm6.bsp"));
        assert!(!safe_relative_path("maps/"));
    }

    #[test]
    fn valid_bsp_and_checksums_round_trip() {
        let mut bsp = vec![0u8; 4 + 15 * 8 + 16];
        bsp[..4].copy_from_slice(&29u32.to_le_bytes());
        // Lump 1 (planes) points to the trailing 16 bytes
        bsp[4 + 8..4 + 12].copy_from_slice(&((4 + 15 * 8) as u32).to_le_bytes());
        bsp[4 + 12..4 + 16].copy_from_slice(&16u32.to_le_bytes());
        assert!(valid_bsp(&bsp));
        let c = map_checksums(&bsp);
        assert!(c.is_some());
        let Some(c) = c else { return };
        // Lumps 4 (vis), 5 (nodes), and 10 (leafs) are empty here, so their 3 identical
        // empty-slice MD4 checksums XOR down to one copy in `checksum` only.
        assert_eq!(c.checksum ^ c.checksum2, block_checksum(&[]));
        assert_eq!(
            client_map_checksum("maps/dm3.bsp", 0x9127_81ae),
            0x15e2_0df8
        );
        assert_eq!(client_map_checksum("maps/dm3.bsp", 42), 42);
        // Reject unknown version
        bsp[..4].copy_from_slice(&99u32.to_le_bytes());
        assert!(!valid_bsp(&bsp));
        // Reject out-of-bounds lump
        bsp[..4].copy_from_slice(b"BSP2");
        bsp[4 + 12..4 + 16].copy_from_slice(&999u32.to_le_bytes());
        assert!(!valid_bsp(&bsp));
        assert!(map_checksums(&bsp).is_none());
    }

    #[test]
    fn vfs_reads_loose_pak_and_pk3_in_priority_order() {
        let root = std::env::temp_dir().join(format!("qwnext_vfs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let id1 = root.join("id1");
        let qw = root.join("qw");
        let _ = fs::create_dir_all(&id1);
        let _ = fs::create_dir_all(&qw);

        // Write loose file in id1
        let _ = fs::write(id1.join("loose.txt"), b"from-id1-loose");
        let _ = fs::write(id1.join("shared.txt"), b"from-id1-loose");

        // Build minimal pak0.pak in id1 with shared.txt
        let data = b"from-id1-pak0";
        let mut pak = Vec::new();
        pak.extend_from_slice(b"PACK");
        let dirofs = 12u32 + data.len() as u32;
        pak.extend_from_slice(&dirofs.to_le_bytes());
        pak.extend_from_slice(&64u32.to_le_bytes());
        pak.extend_from_slice(data);
        let mut name = [0u8; 56];
        name[..10].copy_from_slice(b"shared.txt");
        pak.extend_from_slice(&name);
        pak.extend_from_slice(&12u32.to_le_bytes());
        pak.extend_from_slice(&(data.len() as u32).to_le_bytes());
        let _ = fs::write(id1.join("pak0.pak"), &pak);

        // Build minimal deflated .pk3 in qw with shared.txt and extra.txt
        let packed = miniz_oxide::deflate::compress_to_vec(b"from-pk3-deflated", 6);
        let mut zip = Vec::new();
        let write_local =
            |buf: &mut Vec<u8>, fname: &[u8], method: u16, payload: &[u8], raw_len: u32| -> u32 {
                let off = buf.len() as u32;
                buf.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
                buf.extend_from_slice(&20u16.to_le_bytes());
                buf.extend_from_slice(&0u16.to_le_bytes());
                buf.extend_from_slice(&method.to_le_bytes());
                buf.extend_from_slice(&0u32.to_le_bytes());
                buf.extend_from_slice(&0u32.to_le_bytes());
                buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                buf.extend_from_slice(&raw_len.to_le_bytes());
                buf.extend_from_slice(&(fname.len() as u16).to_le_bytes());
                buf.extend_from_slice(&0u16.to_le_bytes());
                buf.extend_from_slice(fname);
                buf.extend_from_slice(payload);
                off
            };
        let off1 = write_local(&mut zip, b"shared.txt", 8, &packed, 17);
        let off2 = write_local(&mut zip, b"maps/test.txt", 0, b"stored-map", 10);
        let cd_start = zip.len() as u32;
        let write_cd =
            |buf: &mut Vec<u8>, fname: &[u8], method: u16, plen: u32, rlen: u32, lhoff: u32| {
                buf.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
                buf.extend_from_slice(&20u16.to_le_bytes());
                buf.extend_from_slice(&20u16.to_le_bytes());
                buf.extend_from_slice(&0u16.to_le_bytes());
                buf.extend_from_slice(&method.to_le_bytes());
                buf.extend_from_slice(&0u32.to_le_bytes());
                buf.extend_from_slice(&0u32.to_le_bytes());
                buf.extend_from_slice(&plen.to_le_bytes());
                buf.extend_from_slice(&rlen.to_le_bytes());
                buf.extend_from_slice(&(fname.len() as u16).to_le_bytes());
                buf.extend_from_slice(&0u16.to_le_bytes());
                buf.extend_from_slice(&0u16.to_le_bytes());
                buf.extend_from_slice(&0u16.to_le_bytes());
                buf.extend_from_slice(&0u16.to_le_bytes());
                buf.extend_from_slice(&0u32.to_le_bytes());
                buf.extend_from_slice(&lhoff.to_le_bytes());
                buf.extend_from_slice(fname);
            };
        write_cd(&mut zip, b"shared.txt", 8, packed.len() as u32, 17, off1);
        write_cd(&mut zip, b"maps/test.txt", 0, 10, 10, off2);
        let cd_len = zip.len() as u32 - cd_start;
        zip.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&2u16.to_le_bytes());
        zip.extend_from_slice(&2u16.to_le_bytes());
        zip.extend_from_slice(&cd_len.to_le_bytes());
        zip.extend_from_slice(&cd_start.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        let _ = fs::write(qw.join("z_test.pk3"), &zip);

        let vfs = Vfs::new(&root, "");
        assert_eq!(
            vfs.read("loose.txt", false, 0).as_deref(),
            Some(&b"from-id1-loose"[..])
        );
        // pak0 beats loose in the same gamedir
        assert_eq!(
            vfs.read("shared.txt", false, 0).as_deref(),
            Some(&b"from-id1-pak0"[..])
        );
        // copy=1 reveals the loose file behind pak0
        assert_eq!(
            vfs.read("shared.txt", false, 1).as_deref(),
            Some(&b"from-id1-loose"[..])
        );
        // packs=true makes .pk3 beat pak0
        assert_eq!(
            vfs.read("shared.txt", true, 0).as_deref(),
            Some(&b"from-pk3-deflated"[..])
        );
        assert_eq!(
            vfs.read("maps/test.txt", false, 0).as_deref(),
            Some(&b"stored-map"[..])
        );
        // Traversal rejected
        assert_eq!(vfs.read("../id1/loose.txt", false, 0), None);
        // folders() lists pk3 subdirectories
        assert_eq!(vfs.folders("maps", true), vec!["test.txt"]);

        let _ = fs::remove_dir_all(&root);
    }
}
