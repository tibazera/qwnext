//! Files that come from outside: one transfer of the server's own protocol, classic or in chunks, and how a file that arrived
//! is checked and saved. The names come from servers, so everything here is hostile until proven otherwise.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{OWN_FOLDER, any_case, is_inside, is_safe};
use crate::proto::svc::{CHUNK_SIZE, Download as Message};
use crate::world::{is_valid, mdl};

/// The largest map that a server may send.
pub const MOST: usize = 64 << 20;
/// A chunk that did not come is asked for again after this.
const RETRY: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub enum Error {
    /// Only `maps/NAME.bsp` with a plain name.
    Name(String),
    NotFound,
    Denied,
    Cancelled,
    TooLarge,
    /// The server announced it twice.
    Twice,
    NotAMap,
    /// What came is not a file of its kind.
    NotThat(String),
    /// A link or a file is where the folder should be.
    Folder(PathBuf),
    Save(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Name(name) => write!(f, "a file with this name is not asked for: {name}"),
            Error::NotFound => f.write_str("the server does not have the file"),
            Error::Denied => f.write_str("the server does not give the file"),
            Error::Cancelled => f.write_str("the server stopped the download"),
            Error::TooLarge => f.write_str("the file is too large"),
            Error::Twice => f.write_str("the server announced a second download"),
            Error::NotAMap => f.write_str("what came is not a map"),
            Error::NotThat(name) => write!(f, "what came is not what {name} should be"),
            Error::Folder(path) => write!(f, "{} is not a plain folder", path.display()),
            Error::Save(e) => write!(f, "cannot save the file: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Save(e) => Some(e),
            _ => None,
        }
    }
}

/// The name of one file or folder that is safe on every system, in a command and in an address.
fn is_plain(part: &[u8]) -> bool {
    let plain = |c: &u8| c.is_ascii_alphanumeric() || b"_.+-".contains(c);
    // Windows has devices under these names, whatever comes after a dot
    let device = part.split(|&c| c == b'.').next().unwrap_or_default();
    let device = device.to_ascii_lowercase();
    let device = matches!(
        &device[..],
        b"con"
            | b"prn"
            | b"aux"
            | b"nul"
            | [b'c', b'o', b'm', b'0'..=b'9']
            | [b'l', b'p', b't', b'0'..=b'9']
    );
    !matches!(part, [b'.' | b'-', ..] | [.., b'.'] | []) && !device && part.iter().all(plain)
}

/// The end of a name, after the last dot, and what is before it.
fn split_end(file: &[u8]) -> Option<(&[u8], &[u8])> {
    let dot = file.iter().rposition(|&c| c == b'.')?;
    Some((&file[..dot], &file[dot + 1..]))
}

/// `maps/dm6.bsp` as `dm6.bsp`, when the name is safe as a file on every system, in a command and in an address.
pub fn map_file(name: &[u8]) -> Result<&str, Error> {
    let bad = || Error::Name(String::from_utf8_lossy(name).into_owned());
    let file = name.strip_prefix(b"maps/").ok_or_else(bad)?;
    let stem = file.strip_suffix(b".bsp").ok_or_else(bad)?;
    if !is_plain(stem) || file.len() > 80 {
        return Err(bad());
    }
    std::str::from_utf8(file).map_err(|_| bad())
}

/// A file that a game may lack besides its map: `skins/NAME.pcx`, `progs/NAME.mdl` or `.spr`, `maps/NAME.bsp` of a box and
/// `sound/FOLDER/NAME.wav`.
pub fn game_file(name: &[u8]) -> Result<&str, Error> {
    let bad = || Error::Name(String::from_utf8_lossy(name).into_owned());
    let parts: Vec<&[u8]> = name.split(|&c| c == b'/').collect();
    let [first, folders @ .., file] = &parts[..] else {
        return Err(bad());
    };
    let (stem, end) = split_end(file).ok_or_else(bad)?;
    let fits = match (*first, end) {
        (b"skins", b"pcx") | (b"maps", b"bsp") => folders.is_empty(),
        (b"progs" | b"models", b"mdl" | b"spr") | (b"sound", b"wav") => folders.len() < 4,
        _ => false,
    };
    let plain = is_plain(stem) && folders.iter().all(|f| is_plain(f));
    if !fits || !plain || name.len() > 80 {
        return Err(bad());
    }
    std::str::from_utf8(name).map_err(|_| bad())
}

/// Whether the file is what its name says.
fn is_what_it_says(name: &str, data: &[u8]) -> bool {
    match name.rsplit('.').next() {
        Some("bsp") => is_valid(data),
        Some("pcx") => mdl::load_pcx(data, 1, 1).is_some(),
        Some("mdl") => mdl::Model::load(data).is_ok(),
        Some("spr") => mdl::load_sprite(data).is_ok(),
        Some("wav") => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE"),
        _ => false,
    }
}

/// The folder `gamedir/IN` in `base`, made if it is not there. A `gamedir` that is not the name of a mod means qw.
fn folder_of(base: &Path, gamedir: &[u8], inner: &str) -> Result<PathBuf, Error> {
    let game = std::str::from_utf8(gamedir).ok().filter(|g| {
        is_safe(gamedir) && !g.contains('/') && !g.ends_with(['.', ' ']) && *g != OWN_FOLDER
    });
    let mut at = any_case(base, game.unwrap_or("qw"));
    let mut inner = inner.split('/');
    loop {
        match fs::create_dir(&at) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(Error::Save(e)),
            _ => {}
        }
        // not followed: a link could lead out of the game
        let about = fs::symlink_metadata(&at).map_err(Error::Save)?;
        if !about.is_dir() || about.is_symlink() {
            return Err(Error::Folder(at));
        }
        let Some(next) = inner.next() else { break };
        at = at.join(next);
    }
    if !is_inside(base, &at) {
        return Err(Error::Folder(at));
    }
    Ok(at)
}

/// Checks a map and saves it as BASE/GAMEDIR/`name`.
pub fn save_map(base: &Path, gamedir: &[u8], name: &[u8], data: &[u8]) -> Result<(), Error> {
    map_file(name)?;
    save_file(base, gamedir, name, data)
}

/// Checks a file by [`game_file`] and saves it as BASE/GAMEDIR/`name`: first under another name, so that one cut short is
/// never found.
pub fn save_file(base: &Path, gamedir: &[u8], name: &[u8], data: &[u8]) -> Result<(), Error> {
    let name = game_file(name)?;
    if !is_what_it_says(name, data) {
        return Err(match name.starts_with("maps/") {
            true => Error::NotAMap,
            false => Error::NotThat(name.to_owned()),
        });
    }
    let (inner, file) = name.rsplit_once('/').unwrap_or(("", name));
    let folder = folder_of(base, gamedir, inner)?;
    let clock = std::time::SystemTime::UNIX_EPOCH.elapsed();
    let stamp = clock.unwrap_or_default().as_nanos();
    let temporary = folder.join(format!("{file}.{}-{stamp}.tmp", std::process::id()));
    let write = || {
        let mut out = fs::File::create_new(&temporary)?;
        out.write_all(data)?;
        out.sync_all()?;
        drop(out); // Windows does not rename an open file
        fs::rename(&temporary, folder.join(file))
    };
    write().map_err(|e| {
        _ = fs::remove_file(&temporary);
        Error::Save(e)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    Missing,
    Asked(Instant),
    Here,
}

#[derive(Debug, PartialEq, Eq)]
enum State {
    Waiting,
    /// One block after the other, each asked for with `nextdl`.
    Classic,
    Chunked(Vec<Block>),
    Done,
}

/// A file on its way from the server.
#[derive(Debug)]
pub struct Download {
    name: String,
    state: State,
    data: Vec<u8>,
    received: usize,
    percent: u8,
    /// Where to go on looking for chunks to ask for.
    cursor: usize,
}

impl Download {
    pub fn new(name: &[u8]) -> Result<Download, Error> {
        map_file(name)?;
        Download::of_game(name)
    }

    /// Of any file by [`game_file`].
    pub fn of_game(name: &[u8]) -> Result<Download, Error> {
        Ok(Download {
            name: game_file(name)?.to_owned(),
            state: State::Waiting,
            data: Vec::new(),
            received: 0,
            percent: 0,
            cursor: 0,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn percent(&self) -> u8 {
        self.percent
    }

    pub fn received(&self) -> usize {
        self.received
    }

    /// Bytes of the whole file; the classic protocol does not tell.
    pub fn total(&self) -> Option<usize> {
        matches!(self.state, State::Chunked(_)).then_some(self.data.len())
    }

    /// Nothing came yet.
    pub fn is_waiting(&self) -> bool {
        self.state == State::Waiting
    }

    pub fn is_done(&self) -> bool {
        self.state == State::Done
    }

    /// The next block must be asked for with `nextdl` after each message.
    pub fn is_classic(&self) -> bool {
        self.state == State::Classic
    }

    /// False: it brought nothing new.
    pub fn take(&mut self, message: &Message<'_>) -> Result<bool, Error> {
        match message {
            Message::Classic {
                size,
                percent,
                data,
            } => self.block(*size, *percent, data),
            Message::Announced { total, .. } => self.announced(*total),
            Message::Chunk { number, data } => Ok(self.chunk(*number, data)),
        }
    }

    fn block(&mut self, size: i16, percent: u8, data: &[u8]) -> Result<bool, Error> {
        if !matches!(self.state, State::Waiting | State::Classic) {
            return Ok(false);
        }
        if size < 0 {
            return Err(Error::NotFound);
        }
        if self.data.len() + data.len() > MOST {
            return Err(Error::TooLarge);
        }
        let news = self.is_waiting() || !data.is_empty() || percent == 100;
        self.data.extend(data);
        self.received = self.data.len();
        self.percent = percent.min(100);
        self.state = if percent == 100 {
            State::Done
        } else {
            State::Classic
        };
        Ok(news)
    }

    fn announced(&mut self, total: i32) -> Result<bool, Error> {
        if !self.is_waiting() {
            return Err(Error::Twice);
        }
        let total = usize::try_from(total).map_err(|_| match total {
            -2 => Error::Denied,
            -3 => Error::Cancelled,
            _ => Error::NotFound,
        })?;
        if total > MOST {
            return Err(Error::TooLarge);
        }
        self.data = vec![0; total];
        self.state = if total == 0 {
            State::Done
        } else {
            State::Chunked(vec![Block::Missing; total.div_ceil(CHUNK_SIZE)])
        };
        Ok(true)
    }

    fn chunk(&mut self, number: i32, data: &[u8]) -> bool {
        let State::Chunked(blocks) = &mut self.state else {
            return false;
        };
        let Ok(number) = usize::try_from(number) else {
            return false;
        };
        let Some(block) = blocks.get_mut(number).filter(|b| **b != Block::Here) else {
            return false;
        };
        let Some(place) = self.data.chunks_mut(CHUNK_SIZE).nth(number) else {
            return false;
        };
        let Some(data) = data.get(..place.len()) else {
            return false;
        };
        place.copy_from_slice(data);
        *block = Block::Here;
        self.received += data.len();
        self.percent = (self.received * 100 / self.data.len()) as u8;
        if self.received == self.data.len() {
            self.state = State::Done;
        }
        true
    }

    /// Up to `most` chunks to ask for now.
    pub fn due(&mut self, most: usize, now: Instant) -> Vec<usize> {
        let State::Chunked(blocks) = &mut self.state else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for n in 0..blocks.len() {
            if out.len() == most {
                break;
            }
            let i = (self.cursor + n) % blocks.len();
            let due = match blocks[i] {
                Block::Missing => true,
                Block::Asked(at) => now.saturating_duration_since(at) >= RETRY,
                Block::Here => false,
            };
            if due {
                blocks[i] = Block::Asked(now);
                out.push(i);
            }
        }
        self.cursor = out.last().map_or(self.cursor, |last| last + 1);
        out
    }

    pub fn save(&self, base: &Path, gamedir: &[u8]) -> Result<(), Error> {
        save_map(base, gamedir, self.name.as_bytes(), &self.data)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fs::Vfs;
    use crate::fs::tests::Scratch;

    /// The smallest thing that is a map: a version and fifteen empty lumps.
    pub(crate) fn tiny_map(size: usize) -> Vec<u8> {
        let mut map = vec![0; size.max(4 + 15 * 8)];
        map[0] = 29;
        map
    }

    #[test]
    fn only_plain_names() {
        for good in ["dm6", "e1m1", "a.b-c_d+1", "console", "ztndm3"] {
            let name = format!("maps/{good}.bsp");
            assert_eq!(map_file(name.as_bytes()).unwrap(), &name[5..]);
        }
        for bad in [
            "maps/../x.bsp",
            "maps/a/b.bsp",
            "maps/a\\b.bsp",
            "/maps/a.bsp",
            "maps/.bsp",
            "maps/..bsp",
            "maps/a..bsp",
            "maps/-o.bsp",
            "maps/.x.bsp",
            "maps/nul.bsp",
            "maps/COM1.x.bsp",
            "maps/a b.bsp",
            "maps/a;b.bsp",
            "maps/a.exe",
            "maps/a.bsp.exe",
            "progs/a.bsp",
            "skins/a.pcx",
            "maps/a%2e.bsp",
        ] {
            assert!(
                matches!(map_file(bad.as_bytes()), Err(Error::Name(_))),
                "{bad}"
            );
        }
        assert!(map_file(b"maps/\xff.bsp").is_err());
        assert!(map_file(format!("maps/{}.bsp", "a".repeat(90)).as_bytes()).is_err());
    }

    #[test]
    fn the_files_of_a_game() {
        for good in [
            "skins/Red_1.pcx",
            "progs/flag.mdl",
            "progs/ctf/flag.spr",
            "maps/b_x.bsp",
            "sound/ra/a.b/hit.wav",
        ] {
            assert_eq!(game_file(good.as_bytes()).unwrap(), good);
        }
        for bad in [
            "skins/a/b.pcx",
            "skins/a.png",
            "progs/a.wav",
            "progs/../a.mdl",
            "progs/con/a.mdl",
            "sound/nul.wav",
            "sound/a b.wav",
            "sound//a.wav",
            "sound/a/b/c/d/e.wav",
            "*1",
            "a.mdl",
            "",
            "configs/a.cfg",
            "qwprogs.dat",
            "maps/a.lit",
        ] {
            assert!(game_file(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_what_it_says() {
        let base = Scratch::new("extras");
        let wav = b"RIFF\0\0\0\0WAVEfmt ";
        save_file(&base.0, b"mod", b"sound/a/b.wav", wav).unwrap();
        assert!(base.0.join("mod/sound/a/b.wav").exists());
        for name in ["skins/a.pcx", "progs/a.mdl", "progs/a.spr"] {
            let saved = save_file(&base.0, b"mod", name.as_bytes(), wav);
            assert!(matches!(saved, Err(Error::NotThat(_))), "{name}");
        }
        assert!(save_map(&base.0, b"mod", b"sound/a/b.wav", wav).is_err());
    }

    fn announce(total: i32) -> Message<'static> {
        Message::Announced {
            total,
            name: b"maps/other.bsp".to_vec(),
        }
    }

    #[test]
    fn chunks_in_any_order() {
        let map = tiny_map(2 * CHUNK_SIZE + 100);
        let mut last = map[2 * CHUNK_SIZE..].to_vec();
        last.resize(CHUNK_SIZE, 7); // the last one comes filled up
        let mut d = Download::new(b"maps/a.bsp").unwrap();
        let start = Instant::now();
        let chunk = |number, data| Message::Chunk { number, data };
        assert!(!d.take(&chunk(0, &map[..CHUNK_SIZE])).unwrap()); // before the announcement
        assert!(d.due(9, start).is_empty());
        assert!(d.take(&announce(map.len() as i32)).unwrap());
        assert_eq!(d.total(), Some(map.len()));
        assert_eq!(d.due(2, start), [0, 1]);
        assert_eq!(d.due(9, start), [2]);
        assert!(d.due(9, start).is_empty());
        assert!(d.take(&chunk(2, &last)).unwrap());
        assert!(!d.take(&chunk(2, &last)).unwrap());
        assert!(!d.take(&chunk(3, &last)).unwrap());
        assert!(d.take(&chunk(0, &map[..CHUNK_SIZE])).unwrap());
        assert_eq!(d.due(9, start + RETRY), [1]); // only what is missing goes again
        assert_eq!(d.percent(), 52);
        assert!(d.take(&chunk(1, &map[CHUNK_SIZE..2 * CHUNK_SIZE])).unwrap());
        assert!(d.is_done() && d.percent() == 100);

        let base = Scratch::new("download");
        d.save(&base.0, b"").unwrap();
        assert_eq!(Vfs::new(&base.0, b"").read("maps/a.bsp"), Some(map));
        let there = fs::read_dir(base.0.join("qw/maps")).unwrap().count();
        assert_eq!(there, 1); // nothing temporary stays
    }

    #[test]
    fn blocks_one_after_the_other() {
        let map = tiny_map(300);
        let mut d = Download::new(b"maps/a.bsp").unwrap();
        let block = |data, percent| Message::Classic {
            size: 1,
            percent,
            data,
        };
        assert!(d.take(&block(&map[..200], 66)).unwrap() && d.is_classic());
        assert!(!d.take(&block(&[], 66)).unwrap());
        assert!(d.take(&block(&map[200..], 100)).unwrap() && d.is_done());
        assert_eq!((d.received(), d.total()), (300, None));
        assert_eq!(d.data, map);
    }

    #[test]
    fn what_a_server_may_refuse_or_get_wrong() {
        let new = || Download::new(b"maps/a.bsp").unwrap();
        let none = Message::Classic {
            size: -1,
            percent: 0,
            data: &[],
        };
        assert!(matches!(new().take(&none), Err(Error::NotFound)));
        assert!(matches!(new().take(&announce(-1)), Err(Error::NotFound)));
        assert!(matches!(new().take(&announce(-2)), Err(Error::Denied)));
        assert!(matches!(new().take(&announce(-3)), Err(Error::Cancelled)));
        assert!(matches!(
            new().take(&announce(i32::MAX)),
            Err(Error::TooLarge)
        ));
        let mut d = new();
        d.take(&announce(5)).unwrap();
        assert!(matches!(d.take(&announce(5)), Err(Error::Twice)));
    }

    #[test]
    fn only_maps_are_saved_and_only_inside() {
        let base = Scratch::new("save");
        let map = tiny_map(0);
        let name = b"maps/a.bsp";
        let junk = save_map(&base.0, b"", name, b"<html>");
        assert!(matches!(junk, Err(Error::NotAMap)));
        assert!(!base.0.join("qw").exists());
        for (game, folder) in [
            (&b"mod"[..], "mod"),
            (b"../out", "qw"),
            (b"a/b", "qw"),
            (b"qwnext", "qw"),
            (b"mod. ", "qw"),
        ] {
            save_map(&base.0, game, name, &map).unwrap();
            assert!(base.0.join(folder).join("maps/a.bsp").exists(), "{folder}");
        }
        assert!(!base.0.join("qwnext").exists());
        fs::write(base.0.join("file"), "").unwrap();
        let taken = save_map(&base.0, b"file", name, &map);
        assert!(matches!(taken, Err(Error::Folder(_))));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let (base, out) = (Scratch::new("link"), Scratch::new("out"));
        std::os::unix::fs::symlink(&out.0, base.0.join("mod")).unwrap();
        let saved = save_map(&base.0, b"mod", b"maps/a.bsp", &tiny_map(0));
        assert!(matches!(saved, Err(Error::Folder(_))));
        assert_eq!(fs::read_dir(&out.0).unwrap().count(), 0);
    }
}
