//! Maps that come from outside: one transfer of the server's own protocol, classic or in chunks, and how a map that arrived
//! is checked and saved. The names come from servers, so everything here is hostile until proven otherwise.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{OWN_FOLDER, any_case, is_inside, is_safe};
use crate::csqc::Offer;
use crate::proto::svc::{CHUNK_SIZE, Download as Message};
use crate::world::is_valid;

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
    /// Not the size or the checksum that the server told.
    OtherModule,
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
            Error::OtherModule => f.write_str("what came is not the module of the server"),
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

/// `maps/dm6.bsp` as `dm6.bsp`, when the name is safe as a file on every system, in a command and in an address.
pub fn map_file(name: &[u8]) -> Result<&str, Error> {
    let bad = || Error::Name(String::from_utf8_lossy(name).into_owned());
    let file = name.strip_prefix(b"maps/").ok_or_else(bad)?;
    let stem = file.strip_suffix(b".bsp").ok_or_else(bad)?;
    let plain = |c: &u8| c.is_ascii_alphanumeric() || b"_.+-".contains(c);
    let edges = matches!(stem, [b'.' | b'-', ..] | [.., b'.'] | []);
    // Windows has devices under these names, whatever comes after a dot
    let device = stem.split(|&c| c == b'.').next().unwrap_or_default();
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
    if edges || device || file.len() > 80 || !file.iter().all(plain) {
        return Err(bad());
    }
    std::str::from_utf8(file).map_err(|_| bad())
}

/// The folder `gamedir`/`name` in `base`, made if it is not there. A `gamedir` that is not the name of a mod means qw.
fn make_folder(base: &Path, gamedir: &[u8], name: &str) -> Result<PathBuf, Error> {
    let game = std::str::from_utf8(gamedir).ok().filter(|g| {
        is_safe(gamedir) && !g.contains('/') && !g.ends_with(['.', ' ']) && *g != OWN_FOLDER
    });
    let game = any_case(base, game.unwrap_or("qw"));
    let inner = game.join(name);
    for folder in [&game, &inner] {
        match fs::create_dir(folder) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(Error::Save(e)),
            _ => {}
        }
        // not followed: a link could lead out of the game
        let about = fs::symlink_metadata(folder).map_err(Error::Save)?;
        if !about.is_dir() || about.is_symlink() {
            return Err(Error::Folder(folder.clone()));
        }
    }
    if !is_inside(base, &inner) {
        return Err(Error::Folder(inner));
    }
    Ok(inner)
}

/// Checks a map and saves it as BASE/GAMEDIR/`name`.
pub fn save_map(base: &Path, gamedir: &[u8], name: &[u8], data: &[u8]) -> Result<(), Error> {
    let file = map_file(name)?;
    if !is_valid(data) {
        return Err(Error::NotAMap);
    }
    write_file(&make_folder(base, gamedir, "maps")?, file, data)
}

/// First under another name, so that a file cut short is never found.
fn write_file(folder: &Path, file: &str, data: &[u8]) -> Result<(), Error> {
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

/// A map on its way from the server.
#[derive(Debug)]
pub struct Download {
    name: String,
    /// It is not a map, but this.
    module: Option<Offer>,
    state: State,
    data: Vec<u8>,
    received: usize,
    percent: u8,
    /// Where to go on looking for chunks to ask for.
    cursor: usize,
}

impl Download {
    pub fn new(name: &[u8]) -> Result<Download, Error> {
        Ok(Download::of(format!("maps/{}", map_file(name)?), None))
    }

    pub fn module(offer: Offer) -> Download {
        Download::of(offer.remote().to_owned(), Some(offer))
    }

    fn of(name: String, module: Option<Offer>) -> Download {
        Download {
            name,
            module,
            state: State::Waiting,
            data: Vec::new(),
            received: 0,
            percent: 0,
            cursor: 0,
        }
    }

    pub fn is_module(&self) -> bool {
        self.module.is_some()
    }

    /// The most that may come.
    fn most(&self) -> usize {
        self.module.as_ref().map_or(MOST, Offer::size)
    }

    pub fn name(&self) -> &str {
        &self.name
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
        if self.data.len() + data.len() > self.most() {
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
        if total > self.most() {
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
        if let Some(offer) = &self.module {
            if !offer.matches(&self.data) {
                return Err(Error::OtherModule);
            }
            let folder = make_folder(base, gamedir, "csprogsvers")?;
            return write_file(&folder, &offer.file(), &self.data);
        }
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
    fn a_module_is_saved_only_when_it_is_the_right_one() {
        let sum = crate::proto::checksum::block_checksum(b"the module").to_string();
        let pairs = [(&b"*csprogs"[..], sum.as_str()), (b"*csprogssize", "10")];
        let info = pairs.map(|(k, v)| (k.to_vec(), v.as_bytes().to_vec()));
        let offer = Offer::read(&info.into()).unwrap();
        let base = Scratch::new("module");
        let get = |data: &[u8]| {
            let mut d = Download::module(offer.clone());
            assert!(d.is_module() && d.name() == "csprogs.dat");
            let message = Message::Classic {
                size: 1,
                percent: 100,
                data,
            };
            d.take(&message)?;
            d.save(&base.0, b"ktx")
        };
        assert!(matches!(get(b"the_module"), Err(Error::OtherModule)));
        assert!(matches!(get(b"the module, longer"), Err(Error::TooLarge)));
        assert!(!base.0.join("ktx/csprogsvers").exists());
        get(b"the module").unwrap();
        let found = Vfs::new(&base.0, b"ktx").read(offer.path());
        assert_eq!(found.as_deref(), Some(&b"the module"[..]));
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
