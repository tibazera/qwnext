//! The files of the game: loose ones, `.pak` and `.pk3` archives under BASE/GAMEDIR, BASE/qwnext, BASE/qw and BASE/id1.

pub mod download;
pub mod wad;
mod zip;

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use zip::Zips;

/// What is ours in the Quake folder: textures, models, configs. Searched after the mod of the server and before qw.
pub const OWN_FOLDER: &str = "qwnext";
/// Where, in our folder, the optional art is installed.
pub const ART_FOLDER: &str = "arte-v2";
/// The archives of the optional art and their exact sizes: another size is a download that did not end.
pub const ART_PACKS: [(&str, u64); 2] = [
    ("qwnext-arte.zip", 767_822_623),
    ("qwnext-texturas.zip", 1_802_566_933),
];

/// Whether a path is relative and made of safe parts: no "..", no drive, no backslash. Names come from servers and archives.
pub fn is_safe(path: &[u8]) -> bool {
    !path.contains(&b'\\')
        && !path.contains(&b':')
        && !path.contains(&0)
        && path
            .split(|&c| c == b'/')
            .all(|part| !matches!(part, b"" | b"." | b".."))
}

/// A name of the game as one of the system. `None` = no file has it here.
fn native(name: &[u8]) -> Option<&Path> {
    std::str::from_utf8(name).ok().map(Path::new)
}

/// With the links followed, as far as the path exists.
fn real(path: &Path) -> io::Result<PathBuf> {
    match (path.canonicalize(), path.parent(), path.file_name()) {
        (Ok(real), ..) => Ok(real),
        (Err(e), Some(parent), Some(name)) if e.kind() == io::ErrorKind::NotFound => {
            let parent = if parent == Path::new("") {
                Path::new(".")
            } else {
                parent
            };
            Ok(real(parent)?.join(name))
        }
        (Err(e), ..) => Err(e),
    }
}

/// Whether a path, with its links followed, stays inside a folder.
pub fn is_inside(root: &Path, path: &Path) -> bool {
    match (real(root), real(path)) {
        (Ok(root), Ok(path)) => {
            path.starts_with(root) && !path.components().any(|c| c == Component::ParentDir)
        }
        _ => false,
    }
}

fn lower(name: &std::ffi::OsStr) -> String {
    name.to_string_lossy().to_ascii_lowercase()
}

/// DIR/NAME, or what is there under a name that differs only in upper and lower case: Steam and the CD have `Id1/PAK0.PAK`.
pub fn any_case(dir: &Path, name: &str) -> PathBuf {
    let exact = dir.join(name);
    if exact.exists() {
        return exact;
    }
    let want = name.to_ascii_lowercase();
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .find(|entry| lower(&entry.file_name()) == want)
        .map_or(exact, |entry| entry.path())
}

/// Exactly `len` bytes of a file.
fn slice(file: &Path, at: u64, len: usize) -> Option<Vec<u8>> {
    let mut file = File::open(file).ok()?;
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut out = Vec::new();
    file.take(len as u64).read_to_end(&mut out).ok()?;
    (out.len() == len).then_some(out)
}

fn size_of(file: &Path) -> Option<u64> {
    let about = fs::metadata(file).ok()?;
    about.is_file().then_some(about.len())
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..)?
        .first_chunk()
        .map(|b| u32::from_le_bytes(*b))
}

struct PakEntry {
    /// Lower case.
    name: Vec<u8>,
    at: u32,
    len: u32,
}

enum Source {
    Folder(PathBuf),
    Pak(PathBuf, Vec<PakEntry>),
}

/// The directory of a `.pak`; entries that reach past the end of the file are left out.
fn read_pak(file: &Path) -> Option<Source> {
    let size = size_of(file)?;
    let header = slice(file, 0, 12)?;
    let (at, len) = (u32_at(&header, 4)?, u32_at(&header, 8)?);
    let fits = |at: u32, len: u32| u64::from(at) + u64::from(len) <= size;
    if !header.starts_with(b"PACK") || !fits(at, len) || len % 64 != 0 {
        return None;
    }
    let directory = slice(file, at.into(), len as usize)?;
    let entries = directory
        .as_chunks::<64>()
        .0
        .iter()
        .filter_map(|e| {
            let name = e[..56].split(|&c| c == 0).next()?;
            Some(PakEntry {
                name: name.to_ascii_lowercase(),
                at: u32_at(e, 56)?,
                len: u32_at(e, 60)?,
            })
        })
        .filter(|e| fits(e.at, e.len))
        .collect();
    Some(Source::Pak(file.to_owned(), entries))
}

/// Reads the files of a game. What is on the disk is looked at when it is made; only loose files may appear later.
pub struct Vfs {
    /// Every file opened is inside it, or inside id1, qw or qwnext wherever the player linked those from.
    base: PathBuf,
    /// In the order of the search: for each game, the highest pak first, then the loose files.
    sources: Vec<Source>,
    zips: Zips,
}

impl Vfs {
    /// `gamedir` comes from the server: anything but the name of one folder is ignored.
    pub fn new(base: impl Into<PathBuf>, gamedir: &[u8]) -> Vfs {
        let mut vfs = Vfs {
            base: base.into(),
            sources: Vec::new(),
            zips: Zips::default(),
        };
        let own = [OWN_FOLDER, "qw", "id1"];
        if let Ok(game) = std::str::from_utf8(gamedir)
            && is_safe(gamedir)
            && !game.contains('/')
            && !own.contains(&game)
        {
            let folder = vfs.base.join(game);
            if is_inside(&vfs.base, &folder) {
                vfs.add_game(folder, false);
            }
        }
        for name in own {
            vfs.add_game(any_case(&vfs.base, name), true);
        }
        let art = any_case(&vfs.base, OWN_FOLDER).join(ART_FOLDER);
        for (name, size) in ART_PACKS {
            let file = art.join(name);
            if size_of(&file) == Some(size) {
                vfs.zips.add(&file, true);
            }
        }
        vfs
    }

    /// `own`: id1, qw or ours, which the player may have linked, or their packs, from elsewhere (id1 of Steam). Nothing that a
    /// server sends can make a link.
    fn add_game(&mut self, folder: PathBuf, own: bool) {
        let allowed = |file: &Path| own || is_inside(&self.base, file);
        let mut paks = Vec::new();
        for i in 0..100 {
            let pak = any_case(&folder, &format!("pak{i}.pak"));
            if size_of(&pak).is_none() {
                break;
            }
            if allowed(&pak) {
                paks.extend(read_pak(&pak));
            }
        }
        let mut zips: Vec<PathBuf> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|file| file.extension().is_some_and(|e| lower(e) == "pk3") && allowed(file))
            .collect();
        zips.sort();
        self.sources.extend(paks.into_iter().rev());
        self.sources.push(Source::Folder(folder));
        for file in zips.iter().rev() {
            self.zips.add(file, false); // the last name wins, as in Quake 3 and ezQuake
        }
    }

    /// The file that the game uses. The `.pk3` archives, texture and model packs, only add what is nowhere else.
    pub fn read(&self, path: impl AsRef<[u8]>) -> Option<Vec<u8>> {
        self.read_copy(path, 0)
    }

    /// As [`Vfs::read`], but what a `.pk3` has comes first.
    pub fn read_pack_first(&self, path: impl AsRef<[u8]>) -> Option<Vec<u8>> {
        let path = path.as_ref();
        self.zips
            .read_plain(&path.to_ascii_lowercase())
            .or_else(|| self.read(path))
    }

    /// Only from the optional art.
    pub fn read_art(&self, path: impl AsRef<[u8]>) -> Option<Vec<u8>> {
        self.zips.read_art(&path.as_ref().to_ascii_lowercase())
    }

    /// `skip` 0 is the file that the game uses, 1 the next one of that name behind it (loose or in a `.pak`), and so on.
    pub fn read_copy(&self, path: impl AsRef<[u8]>, mut skip: usize) -> Option<Vec<u8>> {
        let path = path.as_ref();
        if !is_safe(path) {
            return None;
        }
        let want = path.to_ascii_lowercase();
        // whether this one of the files found is the one asked for
        let mut chosen = || {
            let yes = skip == 0;
            skip = skip.saturating_sub(1);
            yes
        };
        for source in &self.sources {
            match source {
                Source::Folder(folder) => {
                    let Some(name) = native(path) else { continue };
                    let file = folder.join(name);
                    if file.is_file() && self.allowed(folder, &file) && chosen() {
                        return fs::read(file).ok();
                    }
                }
                Source::Pak(file, entries) => {
                    for e in entries.iter().filter(|e| e.name == want) {
                        if chosen() {
                            return slice(file, e.at.into(), e.len as usize);
                        }
                    }
                }
            }
        }
        (skip == 0).then(|| self.zips.read(&want)).flatten()
    }

    /// Whether it is loose or in a `.pak`: the only places where a server looks.
    pub fn is_plain(&self, path: &str) -> bool {
        let want = path.to_ascii_lowercase();
        self.sources.iter().any(|source| match source {
            Source::Folder(folder) => folder.join(path).is_file(),
            Source::Pak(_, entries) => entries.iter().any(|e| e.name == want.as_bytes()),
        })
    }

    fn allowed(&self, folder: &Path, file: &Path) -> bool {
        is_inside(&self.base, file) || is_inside(folder, file)
    }

    /// The names of the files in a folder, loose and in archives: lower case, each once.
    pub fn files(&self, folder: &str) -> Vec<Vec<u8>> {
        self.list(folder, true)
    }

    /// The names of the folders in a folder: see [`Vfs::files`].
    pub fn folders(&self, folder: &str) -> Vec<Vec<u8>> {
        self.list(folder, false)
    }

    fn list(&self, folder: &str, files: bool) -> Vec<Vec<u8>> {
        let mut out = BTreeSet::new();
        if !is_safe(folder.as_bytes()) {
            return Vec::new();
        }
        let start = [folder.to_ascii_lowercase().as_bytes(), b"/"].concat();
        let mut packed = |name: &[u8]| {
            let Some(rest) = name.strip_prefix(&start[..]).filter(|r| !r.is_empty()) else {
                return;
            };
            let slash = rest.iter().position(|&c| c == b'/');
            if slash.is_none() == files {
                out.insert(rest[..slash.unwrap_or(rest.len())].to_vec());
            }
        };
        self.zips.names().for_each(&mut packed);
        for source in &self.sources {
            if let Source::Pak(_, entries) = source {
                entries.iter().for_each(|e| packed(&e.name));
            }
        }
        for source in &self.sources {
            let Source::Folder(root) = source else {
                continue;
            };
            let inside = root.join(folder);
            if !self.allowed(root, &inside) {
                continue;
            }
            for entry in fs::read_dir(inside).into_iter().flatten().flatten() {
                let path = entry.path(); // its links followed, as the reading does
                if if files { path.is_file() } else { path.is_dir() } {
                    out.insert(lower(&entry.file_name()).into_bytes());
                }
            }
        }
        out.into_iter().collect()
    }
}

#[cfg(test)]
pub(crate) mod tests;
