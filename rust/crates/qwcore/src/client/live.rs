//! The session with a server: joins, goes through the signon of each map, sends a move every few ms and reads what comes.
//! Not here yet: skins from the server, and client-side games.

use std::collections::VecDeque;
use std::fmt;
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use self::record::{Moment, Recorder};
use super::nettrace::NetTrace;
use super::predict::{Pending, slot};
use super::script::{from_bytes, to_bytes};
use crate::fs::Vfs;
use crate::fs::download::{self, Download};
use crate::net::mirror::{MIRRORS, MapFetch};
use crate::net::netchan::Netchan;
use crate::net::route;
use crate::net::udp::{OUT_OF_BAND, Socket, resolve};
use crate::proto::checksum::{block_sequence_crc_byte, crc_block, rcon_line};
use crate::proto::consts::svc::PACKETENTITIES;
use crate::proto::consts::*;
use crate::proto::msg::{Reader, Writer};
use crate::proto::svc::{self, Host, Parser};
use crate::proto::text::readable;
use crate::scan::{Scan, is_space};
use crate::world::{BadMap, Vec3, checksums, client_checksum};

mod record;

/// How long the signon of a map may take.
const SIGNON: Duration = Duration::from_secs(20);
/// Prints and lines of the log kept for whoever takes them.
const MAX_KEPT: usize = 512;
/// The packets of about the last second, for the loss and the ping.
const TRIPS: usize = 77;
/// Chunks of a download asked for in one packet: what ezQuake asks for.
const CHUNKS: usize = 30;
/// A chunk that comes outside the channel: `n`, this, the number of the download, `svc_download`, the number of the chunk.
const CHUNK_MARK: &[u8] = b"n\\chunk";

#[derive(Clone, Debug)]
pub struct Options {
    /// `HOST` or `HOST:PORT`.
    pub server: String,
    /// The folder with id1 and qw.
    pub base: PathBuf,
    pub name: String,
    pub team: String,
    /// Shirt and trousers.
    pub colors: [u8; 2],
    pub spectator: bool,
    /// Of the server.
    pub password: String,
    /// More pairs of the userinfo.
    pub info: Vec<(String, String)>,
    pub rate: u32,
    /// Between two moves; 13 is 77 a second.
    pub msec: u8,
    /// Without a packet, it gives up after this.
    pub patience: Duration,
    /// Downloads in chunks, when the server has them; without, one small block for each answer.
    pub chunked: bool,
    /// Where a map is looked for when the server does not give it: see [`MIRRORS`]. Empty = nowhere.
    pub mirrors: Vec<String>,
    /// Our port; 0, or one that is taken: any.
    pub port: u16,
    /// Looks for the port that the server answers sooner.
    pub probe: bool,
    pub proxies: Proxies,
}

/// The relays between us and the server.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Proxies {
    #[default]
    None,
    /// `HOST:PORT`, with `@` between two.
    These(String),
    /// Those that make the way shorter, if any does.
    Best,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            server: String::new(),
            base: PathBuf::from("."),
            name: "player".to_owned(),
            team: String::new(),
            colors: [0; 2],
            spectator: false,
            password: String::new(),
            info: Vec::new(),
            rate: 25000,
            msec: 13,
            patience: Duration::from_secs(15),
            chunked: true,
            mirrors: MIRRORS.map(str::to_owned).to_vec(),
            port: 0,
            probe: false,
            proxies: Proxies::None,
        }
    }
}

/// Why a session ended.
#[derive(Debug)]
pub enum Error {
    /// The name of the server has no address.
    Address(String),
    Socket(std::io::Error),
    NoAnswer(SocketAddrV4),
    Refused(String),
    Cancelled,
    /// The server let us in as a player, and we came to watch.
    NotSpectator,
    Disconnected(String),
    /// Nothing came for this long.
    Silence(Duration),
    /// The signon did not end in time; with the last thing that the server said.
    Signon(String),
    /// It is not here, and could not be downloaded.
    MissingMap(String, download::Error),
    /// It was downloaded, and still cannot be read.
    UnreadableMap(String),
    BadMap(String, BadMap),
    /// A list without the map.
    NoMap,
    CommandTooLong(String),
    Protocol(svc::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Address(name) => write!(f, "cannot resolve the address {name}"),
            Error::Socket(e) => write!(f, "no socket: {e}"),
            Error::NoAnswer(to) => write!(f, "no answer from {to}"),
            Error::Refused(why) => write!(f, "the server refused the connection: {why}"),
            Error::Cancelled => f.write_str("cancelled"),
            Error::NotSpectator => f.write_str("the server put us in as a player, not to watch"),
            Error::Disconnected(why) => write!(f, "the server disconnected us: {why}"),
            Error::Silence(time) => write!(f, "nothing from the server for {} s", time.as_secs()),
            Error::Signon(said) => write!(f, "could not join in {} s: {said}", SIGNON.as_secs()),
            Error::MissingMap(map, why) => write!(f, "{map} is not here: {why}"),
            Error::UnreadableMap(map) => write!(f, "{map} was downloaded and cannot be read"),
            Error::BadMap(map, why) => write!(f, "{map}: {why}"),
            Error::NoMap => f.write_str("the server named no map"),
            Error::CommandTooLong(text) => write!(f, "too long for one packet: {text}"),
            Error::Protocol(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Socket(e) => Some(e),
            Error::BadMap(_, e) => Some(e),
            Error::MissingMap(_, e) => Some(e),
            Error::Protocol(e) => Some(e),
            _ => None,
        }
    }
}

/// A step of the session, for the console.
#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    /// Seconds of the session.
    pub time: f64,
    pub topic: &'static str,
    pub text: String,
}

/// What the server prints: 0 items, 1 deaths, 2 the rest, 3 chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Print {
    pub level: u8,
    pub text: String,
    /// With its colours, a `char` for each byte.
    pub raw: String,
}

/// A map on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// As `maps/dm6.bsp`.
    pub name: String,
    pub percent: u8,
    /// Bytes.
    pub received: u64,
    /// Bytes of it all, when somebody told.
    pub total: Option<u64>,
}

/// Of about the last second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NetTimes {
    pub average: Duration,
    /// Percent of the packets from the server.
    pub loss: u8,
    /// Since its last packet.
    pub quiet: Duration,
}

/// Where the signon of a map is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Waiting for `svc_serverdata`.
    Asked,
    /// The lists of sounds and models, the map and the players.
    Loading,
    /// "begin" was sent: the next frame is the game.
    Begun,
    Active,
}

/// All but the parser, whose calls it answers.
struct Link {
    options: Options,
    socket: Socket,
    server: SocketAddrV4,
    chan: Netchan,
    announced: Extensions,
    start: Instant,

    stage: Stage,
    signon_start: Instant,
    /// "new" was sent, and its serverdata did not come. A second one would make the server queue two signons and drop us.
    new_pending: bool,
    /// The server asked for a new signon: when to send "new", if it does not start one by itself.
    reconnect: Option<Instant>,
    /// The game was running when "changing" came.
    settled: bool,
    map_changes: u32,

    download: Option<Download>,
    /// As ezQuake's `chunked_download_number`: it tells the late chunks of another download.
    download_number: i32,
    /// The map that the server did not give, and why, from the web.
    fetch: Option<(MapFetch, download::Error)>,
    /// The map downloaded in this signon: never twice.
    fetched: Option<String>,
    recorder: Recorder,

    said: String,
    prints: Vec<Print>,
    aliases: Vec<(Vec<u8>, Vec<u8>)>,
    events: Vec<Vec<u8>>,
    /// `//ktx race ...`: for the runs of the speed jump.
    races: Vec<String>,
    log: Vec<LogLine>,
    error: Option<Error>,
}

/// The text of an out-of-band packet, which may lack its NUL.
fn plain_text(data: &[u8]) -> String {
    let text = data.split(|&c| c == 0).next().unwrap_or_default();
    readable(text.trim_ascii())
}

/// Of the player's own lines.
const LONGEST_LINE: usize = 1000;

/// What a server may say that happened.
const EVENTS: [&[u8]; 18] = [
    b"on_admin",
    b"on_unadmin",
    b"on_connect",
    b"on_connect_ctf",
    b"on_connect_ffa",
    b"on_enter",
    b"on_enter_ctf",
    b"on_enter_ffa",
    b"on_matchstart",
    b"on_matchend",
    b"on_observe",
    b"on_observe_ctf",
    b"on_observe_ffa",
    b"on_spec_enter",
    b"on_spec_enter_ctf",
    b"on_spec_enter_ffa",
    b"on_spec_matchstart",
    b"on_spec_matchend",
];

/// Splits stuffed text into commands: by line, and by ';' outside quotes.
fn commands(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut quoted = false;
    text.split(move |&c| {
        if c == b'"' {
            quoted = !quoted;
        }
        let end = c == b'\n' || (c == b';' && !quoted);
        if end {
            quoted = false;
        }
        end
    })
    .filter(|c| !c.is_empty())
}

/// The first word, and what follows it.
fn first_word(line: &[u8]) -> (&[u8], &[u8]) {
    let line = line.trim_ascii_start();
    let end = line.iter().position(|&c| is_space(c)).unwrap_or(line.len());
    let (word, rest) = line.split_at(end);
    (word, rest.trim_ascii_start())
}

fn unquoted(text: &[u8]) -> &[u8] {
    match text {
        [b'"', inner @ .., b'"'] => inner,
        _ => text,
    }
}

/// A packet that waits: never passes the one before it.
fn hold(line: &mut VecDeque<(Instant, Vec<u8>)>, wait: Duration, packet: Vec<u8>) {
    let due = Instant::now() + wait;
    let due = line.back().map_or(due, |(last, _)| due.max(*last));
    if line.len() < MAX_KEPT {
        line.push_back((due, packet));
    }
}

/// Exactly `ip SLOT NONCE`: how a server learns our real address, behind a proxy.
fn is_address_probe(text: &[u8]) -> bool {
    let digits = |t: &[u8]| !t.is_empty() && t.len() < 20 && t.iter().all(u8::is_ascii_digit);
    let mut words = text.split(|&c| c == b' ');
    let (ip, slot, nonce) = (words.next(), words.next(), words.next());
    let slot = slot.filter(|s| digits(s)).and_then(|s| Scan(s).int());
    let nonce = nonce.map(|n| n.strip_prefix(b"-").unwrap_or(n));
    ip == Some(b"ip")
        && slot.is_some_and(|s| (0..MAX_CLIENTS as i32).contains(&s))
        && nonce.is_some_and(digits)
        && words.next().is_none()
}

impl Link {
    fn log(&mut self, topic: &'static str, text: impl Into<String>) {
        if self.log.len() < MAX_KEPT {
            self.log.push(LogLine {
                time: self.start.elapsed().as_secs_f64(),
                topic,
                text: text.into(),
            });
        }
    }

    /// The first failure is the reason.
    fn fail(&mut self, why: Error) {
        self.error.get_or_insert(why);
    }

    fn send_command(&mut self, text: &[u8]) {
        let mut w = Writer::new();
        w.u8(clc::STRINGCMD);
        w.str(text);
        let shown = readable(text);
        match self.chan.queue(w.buf) {
            Ok(()) => self.log("send", shown),
            Err(_) => self.fail(Error::CommandTooLong(shown)),
        }
    }

    fn request_new(&mut self) {
        if !self.new_pending {
            self.new_pending = true;
            self.send_command(b"new");
        }
    }

    /// The game stops until the next map. This opens one window for its signon; a repeat does not make it longer.
    fn leave_game(&mut self) {
        if self.stage == Stage::Active {
            self.map_changes += 1;
            self.signon_start = Instant::now();
        }
        self.stage = Stage::Asked;
    }

    fn downloading(&self) -> bool {
        self.download.is_some() || self.fetch.is_some()
    }

    fn start_download(&mut self, name: &[u8]) {
        match Download::new(name) {
            Ok(download) => {
                let line = format!("download {}", download.name());
                self.log("download", format!("{} is not here", download.name()));
                self.download = Some(download);
                self.send_command(line.as_bytes());
            }
            Err(e) => self.fail(Error::MissingMap(readable(name), e)),
        }
    }

    /// The server does not give the map: maybe the web does.
    fn download_failed(&mut self, name: &str, why: download::Error) {
        self.log("download", format!("{name}: {why}"));
        let (base, mirrors) = (self.options.base.clone(), self.options.mirrors.clone());
        let web = matches!(why, download::Error::Folder(_) | download::Error::Save(_));
        if !web
            && !mirrors.is_empty()
            && let Ok(fetch) = MapFetch::start(base, name.as_bytes(), mirrors)
        {
            self.log("download", format!("{name}: looking for it on the web"));
            self.fetch = Some((fetch, why));
        } else {
            self.fail(Error::MissingMap(name.to_owned(), why));
        }
    }

    /// The map is here: on with the signon, unless the game went to another map meanwhile.
    fn downloaded(&mut self, parser: &Parser, name: String) {
        self.log("download", format!("{name} is here"));
        self.fetched = Some(name);
        self.signon_start = Instant::now();
        if self.reconnect.is_none()
            && let Err(e) = self.enter_map(parser)
        {
            self.fail(e);
        }
    }

    fn poll_fetch(&mut self, parser: &Parser) {
        let Some((fetch, _)) = &mut self.fetch else {
            return;
        };
        self.signon_start = Instant::now(); // it has limits of its own
        let Some(end) = fetch.poll() else { return };
        let Some((fetch, why)) = self.fetch.take() else {
            return;
        };
        let name = fetch.name().to_owned();
        match end {
            Ok(()) => self.downloaded(parser, name),
            Err(e) => {
                self.log("download", format!("{name}: {e}"));
                self.fail(Error::MissingMap(name, why));
            }
        }
    }

    fn command_from_server(&mut self, parser: &mut Parser, line: &[u8]) {
        let (word, rest) = first_word(line);
        let next = first_word(rest).0.to_ascii_lowercase();
        let waiting = self.reconnect.is_some();
        let word = word.to_ascii_lowercase();
        match word.as_slice() {
            b"cmd" if next == b"pext" => {
                // it asks again for our extensions, in decimal
                let a = self.announced;
                let pairs = [
                    (PROTO_FTE, a.fte),
                    (PROTO_FTE2, a.fte2),
                    (PROTO_MVD1, a.mvd1),
                ];
                let mut reply = "pext".to_owned();
                for (id, mask) in pairs {
                    reply += &format!(" {} {}", id as i32, mask as i32);
                }
                self.send_command(reply.as_bytes());
            }
            b"cmd" if waiting && next == b"new" => {
                // the restart that we were waiting for
                self.reconnect = None;
                self.new_pending = true;
                self.send_command(rest);
            }
            b"cmd" | b"skins" if waiting => {
                self.log("stuff", format!("(old map) {}", readable(line)))
            }
            b"cmd" => self.send_command(rest),
            b"packet" => {
                // Only that probe, only while joining, and always to the server that we are connected to, whatever address it
                // names: a server must not be able to make us send datagrams to others.
                let text = unquoted(first_word(rest).1);
                if is_address_probe(text) && self.stage != Stage::Active {
                    self.socket.send_out_of_band(self.server, text);
                    self.log("send", format!("packet {}", readable(text)));
                } else {
                    self.log("stuff", format!("(refused) {}", readable(line)));
                }
            }
            b"skins" => {
                self.stage = Stage::Begun;
                self.send_command(format!("begin {}", parser.servercount).as_bytes());
            }
            // No map change in the middle of a download: "new" now would make the server queue the signon on top of the file and
            // drop us. The old count in our "prespawn" starts the new signon.
            b"reconnect" if self.downloading() => {
                self.log("signon", "the map changes after the download");
                self.reconnect = Some(Instant::now());
            }
            b"changing" if self.downloading() => {}
            b"reconnect" => {
                // A command of the signon with the old count makes the server start the new one by itself, and a "new" on top
                // would queue two. In the middle of the game there is none on its way: ask at once.
                self.log("signon", "the map changes");
                let idle = self.stage == Stage::Active || std::mem::take(&mut self.settled);
                self.leave_game();
                let wait = if idle { 0 } else { 1500 };
                self.reconnect = Some(Instant::now() + Duration::from_millis(wait));
            }
            b"changing" => {
                self.settled = self.stage == Stage::Active;
                self.leave_game();
            }
            b"fullserverinfo" => parser.set_serverinfo(rest),
            b"//tinfo" => _ = parser.read_team_info(line),
            b"//wps" => _ = parser.read_weapon_stats(line),
            b"//qul" => _ = parser.read_qtv_user(line),
            b"//spi" => _ = parser.read_spectator_info(line),
            b"//ktx" if next == b"race" => {
                if self.races.len() < MAX_KEPT {
                    self.races.push(readable(line.trim_ascii()));
                }
            }
            b"//ktx" if next == b"di" => _ = parser.read_damage_done(line),
            b"alias" => {
                let (name, body) = first_word(rest);
                if !name.is_empty() && self.aliases.len() < MAX_KEPT * 4 {
                    self.aliases.push((name.to_vec(), unquoted(body).to_vec()));
                }
            }
            _ if EVENTS.contains(&word.as_slice()) => {
                if self.events.len() < MAX_KEPT {
                    self.events.push(word.to_vec());
                }
            }
            _ => self.log("stuff", format!("(ignored) {}", readable(line))),
        }
    }

    /// The map is known: its checksum is the way on.
    fn enter_map(&mut self, parser: &Parser) -> Result<(), Error> {
        let map = parser.models.get(1).ok_or(Error::NoMap)?;
        let name = readable(map);
        let file = Vfs::new(&self.options.base, &parser.gamedir).read(map);
        let Some(file) = file else {
            if self.fetched.as_ref() == Some(&name) {
                return Err(Error::UnreadableMap(name));
            }
            self.start_download(map);
            return Ok(());
        };
        let sums = checksums(&file).map_err(|e| Error::BadMap(name.clone(), e))?;
        let sum = client_checksum(&name, sums.geometry) as i32;
        self.log("signon", format!("map {name}, checksum {sum}"));
        self.send_command(format!("prespawn {} 0 {sum}", parser.servercount).as_bytes());
        Ok(())
    }
}

impl Host for Link {
    fn stufftext(&mut self, parser: &mut Parser, text: &[u8]) {
        for line in commands(text) {
            self.command_from_server(parser, line);
        }
    }

    fn print(&mut self, _: &mut Parser, level: u8, text: &[u8]) {
        let raw = from_bytes(text);
        let text = readable(text);
        if !text.is_empty() {
            self.said.clone_from(&text);
            if self.prints.len() < MAX_KEPT {
                self.prints.push(Print { level, text, raw });
            }
        }
    }

    fn serverdata(&mut self, parser: &mut Parser) {
        let role = if parser.spectator {
            "watching"
        } else {
            "playing"
        };
        let level = readable(&parser.levelname);
        self.log(
            "signon",
            format!("{level}, {role}, gamedir {}", readable(&parser.gamedir)),
        );
        if self.options.spectator && !parser.spectator {
            self.fail(Error::NotSpectator);
        }
        self.leave_game(); // a new map, even when no "changing" came first
        self.stage = Stage::Loading;
        self.recorder.new_map();
        self.download = None; // one belongs to one map
        self.fetch = None;
        self.fetched = None;
        self.new_pending = false;
        self.reconnect = None;
        self.send_command(format!("soundlist {} 0", parser.servercount).as_bytes());
    }

    fn soundlist_done(&mut self, parser: &mut Parser, next: usize) {
        let list = if next > 0 { "soundlist" } else { "modellist" };
        self.send_command(format!("{list} {} {next}", parser.servercount).as_bytes());
    }

    fn modellist_done(&mut self, parser: &mut Parser, next: usize) {
        if next > 0 {
            let more = format!("modellist {} {next}", parser.servercount);
            self.send_command(more.as_bytes());
        } else if let Err(e) = self.enter_map(parser) {
            self.fail(e);
        }
    }

    fn download(&mut self, parser: &mut Parser, message: &svc::Download<'_>) {
        let Some(download) = &mut self.download else {
            return; // never asked for
        };
        let chunked = !matches!(message, svc::Download::Classic { .. });
        if matches!(message, svc::Download::Announced { total: 0.., .. }) && download.is_waiting() {
            self.download_number += 1;
        }
        let result = download.take(message);
        let (ask, done) = (download.is_classic(), download.is_done());
        match result {
            Ok(news) => {
                if news {
                    self.signon_start = Instant::now(); // only what really comes keeps the signon waiting
                }
                if ask {
                    self.send_command(b"nextdl");
                }
                if !done {
                    return;
                }
            }
            Err(why) => {
                if chunked {
                    self.send_command(b"stopdownload"); // it may still be sending
                }
                if let Some(download) = self.download.take() {
                    self.download_failed(download.name(), why);
                }
                return;
            }
        }
        let Some(download) = self.download.take() else {
            return;
        };
        if chunked {
            // For MVDSV "stopdownload" would also empty the queue of the demos that we asked for.
            let version = parser.serverinfo.get(&b"*version"[..]);
            let version = version.map_or(&b""[..], Vec::as_slice);
            let ours =
                version.windows(5).any(|w| w == b"MVDSV") || version.starts_with(b"EZQUAKE ");
            let end = if ours {
                format!("nextdl -1 100 {}", self.download_number)
            } else {
                "stopdownload".to_owned()
            };
            self.send_command(end.as_bytes());
        }
        let name = download.name().to_owned();
        match download.save(&self.options.base, &parser.gamedir) {
            Ok(()) => self.downloaded(parser, name),
            Err(why) => self.download_failed(&name, why),
        }
    }

    fn disconnect(&mut self, _: &mut Parser, why: &[u8]) {
        let said = format!("{} {}", self.said, readable(why));
        self.fail(Error::Disconnected(said.trim().to_owned()));
    }
}

/// `MSG_WriteDeltaUsercmd`
fn write_delta(w: &mut Writer, from: &Usercmd, to: &Usercmd, msec: u8) {
    let changed = [
        to.angles[0] != from.angles[0],
        to.angles[2] != from.angles[2],
        to.forward != from.forward,
        to.side != from.side,
        to.up != from.up,
        to.buttons != from.buttons,
        to.impulse != from.impulse,
        to.angles[1] != from.angles[1],
    ];
    let bits = changed
        .iter()
        .rev()
        .fold(0, |bits, &on| bits << 1 | u8::from(on));
    w.u8(bits);
    for (bit, axis) in [(0, 0), (7, 1), (1, 2)] {
        if changed[bit] {
            w.i16((to.angles[axis] * 65536.0 / 360.0) as i32 as i16);
        }
    }
    for (bit, value) in [(2, to.forward), (3, to.side), (4, to.up)] {
        if changed[bit] {
            w.i16(value);
        }
    }
    for (bit, value) in [(5, to.buttons), (6, to.impulse)] {
        if changed[bit] {
            w.u8(value);
        }
    }
    w.u8(msec);
}

/// Asks for a challenge and answers it with who we are. Blocks: a window calls it from another thread.
fn join(
    socket: &mut Socket,
    to: SocketAddrV4,
    qport: u16,
    options: &Options,
    prx: &str,
    cancel: &AtomicBool,
) -> Result<Extensions, Error> {
    /// The next out-of-band packet of the server.
    fn hear(
        socket: &mut Socket,
        to: SocketAddrV4,
        until: Instant,
        cancel: &AtomicBool,
    ) -> Option<Vec<u8>> {
        while Instant::now() < until && !cancel.load(Ordering::Relaxed) {
            if let Some((from, data)) = socket.receive(Duration::from_millis(100))
                && from == to
                && let Some(text) = data.strip_prefix(&OUT_OF_BAND)
                && !text.is_empty()
            {
                return Some(text.to_vec());
            }
        }
        None
    }
    for _ in 0..5 {
        socket.send_out_of_band(to, b"getchallenge\n");
        let until = Instant::now() + Duration::from_secs(2);
        while let Some(answer) = hear(socket, to, until, cancel) {
            let Some(challenge) = answer.strip_prefix(b"c") else {
                continue;
            };
            let mut r = Reader::new(challenge);
            let Ok(number) = r.str() else { continue };
            let mut announced = Extensions::default();
            while let (Ok(id), Ok(offered)) = (r.u32(), r.u32()) {
                match id {
                    PROTO_FTE => {
                        announced.fte = offered & SUPPORTED.fte;
                        if !options.chunked {
                            announced.fte &= !FTE_CHUNKED_DOWNLOADS;
                        }
                    }
                    PROTO_FTE2 => announced.fte2 = offered & SUPPORTED.fte2,
                    PROTO_MVD1 => announced.mvd1 = offered & SUPPORTED.mvd1,
                    _ => {}
                }
            }
            let packet = connect_packet(options, qport, &number, announced, prx);
            socket.send_out_of_band(to, &packet);
            let until = Instant::now() + Duration::from_secs(3);
            while let Some(answer) = hear(socket, to, until, cancel) {
                match &answer[..] {
                    [b'j', ..] => return Ok(announced),
                    [b'n', text @ ..] => {
                        let why = plain_text(text);
                        // full, but it lets us in to watch
                        if !why.contains("connecting as spectator") {
                            return Err(Error::Refused(why));
                        }
                    }
                    _ => {}
                }
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
    }
    Err(Error::NoAnswer(to))
}

/// A value for the userinfo: what would end the pair, the string or the line is left out.
fn clean(value: &str) -> String {
    let bad = |c: char| matches!(c, '\\' | '"' | ';' | '$') || c.is_control();
    value.chars().filter(|&c| !bad(c)).take(63).collect()
}

/// Proxies found before, for the next connections of this run.
static KNOWN: Mutex<Vec<SocketAddrV4>> = Mutex::new(Vec::new());

/// Where to send, what the first proxy must know (`prx`), and what to tell the player.
fn way(
    options: &Options,
    target: SocketAddrV4,
    cancel: &AtomicBool,
) -> Result<(SocketAddrV4, String, Option<String>), Error> {
    let (via, said) = match &options.proxies {
        Proxies::None => return Ok((target, String::new(), None)),
        Proxies::These(all) => {
            let all = all.split('@').filter(|p| !p.is_empty()).take(4);
            let find = |p: &str| resolve(p).ok_or_else(|| Error::Address(p.to_owned()));
            let via = all.map(find).collect::<Result<Vec<_>, _>>()?;
            (via, "Through the proxy of cl_proxyaddr".to_owned())
        }
        Proxies::Best => {
            let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
            let r = route::find(target, &mut known, cancel).map_err(Error::Socket)?;
            let best = r.best.unwrap_or_default();
            let all: Vec<_> = r.via.iter().map(ToString::to_string).collect();
            let all = all.join(" and ");
            let said = match r.direct {
                _ if known.is_empty() => "Proxies: none answered, going directly".to_owned(),
                _ if all.is_empty() => format!(
                    "Proxies: the direct way is the best, {best:.0} ms ({} asked)",
                    known.len()
                ),
                None => {
                    format!(
                        "Proxies: {best:.0} ms through {all}; the server does not answer directly"
                    )
                }
                Some(d) => format!("Proxies: {best:.0} ms through {all}, down from {d:.0}"),
            };
            (r.via, said)
        }
    };
    let Some((first, rest)) = via.split_first() else {
        return Ok((target, String::new(), Some(said)));
    };
    let rest = rest.iter().chain([&target]).map(ToString::to_string);
    let rest: Vec<_> = rest.collect();
    Ok((*first, rest.join("@"), Some(said)))
}

fn connect_packet(
    o: &Options,
    qport: u16,
    challenge: &[u8],
    announced: Extensions,
    prx: &str,
) -> Vec<u8> {
    let password = clean(&o.password);
    let spectator = match (o.spectator, password.as_str()) {
        (false, _) => "0".to_owned(),
        (true, "" | "0") => "1".to_owned(),
        (true, _) => password.clone(),
    };
    let mut info = format!(
        "\\name\\{}\\spectator\\{spectator}\\rate\\{}\\msg\\1\\*z_ext\\{CLIENT_Z_EXT}",
        clean(&o.name),
        o.rate
    );
    let mut add = |key: &str, value: &str| {
        if !value.is_empty() {
            info += &format!("\\{}\\{}", clean(key), clean(value));
        }
    };
    add("team", &o.team);
    if !o.spectator {
        add("password", &password);
    }
    for (key, value) in &o.info {
        add(key, value);
    }
    add("topcolor", &o.colors[0].to_string());
    add("bottomcolor", &o.colors[1].to_string());
    // the CRC of the models that we draw: the server warns everyone when they are missing
    let files = Vfs::new(&o.base, b"qw");
    for (key, file) in [("pmodel", "progs/player.mdl"), ("emodel", "progs/eyes.mdl")] {
        if let Some(model) = files.read(file) {
            add(key, &crc_block(&model).to_string());
        }
    }
    if !prx.is_empty() {
        info += &format!("\\prx\\{prx}"); // only addresses, made here
    }
    let mut out = format!("connect {PROTOCOL_VERSION} {qport} ").into_bytes();
    out.extend(challenge);
    out.extend(to_bytes(&format!(" \"{info}\"\n")));
    let pairs = [
        (PROTO_FTE, announced.fte),
        (PROTO_FTE2, announced.fte2),
        (PROTO_MVD1, announced.mvd1),
    ];
    for (id, mask) in pairs.into_iter().filter(|(_, mask)| *mask != 0) {
        out.extend(format!("{id:#x} {mask:#x}\n").bytes());
    }
    out
}

pub struct Session {
    parser: Parser,
    link: Link,
    next_send: Instant,
    /// The server tells the pings only when asked.
    next_pings: Instant,
    last_received: Instant,

    held: Usercmd,
    /// Buttons pressed since the last move, even if let go since; and those down now.
    tapped: u8,
    down: u8,
    /// The impulse after the one in `held`.
    next_impulse: u8,
    /// By packet: what each of our last moves was, and when it left.
    sent: [Usercmd; UPDATE_BACKUP],
    sent_at: [Instant; UPDATE_BACKUP],
    /// How long each packet took to be answered; `None` = lost on its way here.
    trips: VecDeque<Option<Duration>>,
    /// Where a spectator is.
    place: Option<Vec3>,
    trace: NetTrace,
    /// Of each packet that goes out, besides the first: the server drops a sequence that it has seen.
    copies: u8,
    delay: Delay,
    /// What waits before it goes out or is read, in order.
    leaving: VecDeque<(Instant, Vec<u8>)>,
    waiting: VecDeque<(Instant, Vec<u8>)>,
    /// Of the way here.
    said: Vec<String>,
}

/// `cl_delay_packet` and `cl_delay_packet_target`: a worse ping, asked for, to be as far as the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Delay {
    /// ms more.
    pub add: u16,
    /// Up to this ping; 0: `add` counts.
    pub to: u16,
}

impl Session {
    /// Joins a server; its signon goes on in [`Session::step`]. Takes as long as the server and the DNS do, or until `cancel`.
    pub fn connect(options: Options, cancel: &AtomicBool) -> Result<Session, Error> {
        let start = Instant::now();
        let server = resolve(&options.server);
        let server = server.ok_or_else(|| Error::Address(options.server.clone()))?;
        let (server, prx, said) = way(&options, server, cancel)?;
        let mut said: Vec<String> = said.into_iter().collect();
        let mut socket = match options.port {
            0 => None,
            port => {
                let socket = Socket::open(port).ok();
                said.push(match &socket {
                    Some(_) => format!("Client port {port}"),
                    None => format!("Client port {port} is taken by another program: using another"),
                });
                socket
            }
        }
        .map_or_else(|| Socket::open(0), Ok)
        .map_err(Error::Socket)?;
        if options.probe {
            let (best, line) = route::best_port(socket, server, cancel);
            socket = best;
            said.push(line);
        }
        // nothing here must be secret: it tells us from others behind the same address
        let clock = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default();
        let qport = (clock.as_nanos() / 1000) as u16;
        let announced = join(&mut socket, server, qport, &options, &prx, cancel)?;
        let mut parser = Parser::new();
        parser.announced = announced; // the server may turn on only that
        let now = Instant::now();
        let mut link = Link {
            options,
            socket,
            server,
            chan: Netchan::new(qport),
            announced,
            start,
            stage: Stage::Asked,
            signon_start: now,
            new_pending: false,
            reconnect: None,
            settled: false,
            map_changes: 0,
            download: None,
            download_number: 0,
            fetch: None,
            fetched: None,
            recorder: Recorder::default(),
            said: String::new(),
            prints: Vec::new(),
            aliases: Vec::new(),
            events: Vec::new(),
            races: Vec::new(),
            log: Vec::new(),
            error: None,
        };
        link.log("signon", format!("connected to {server}"));
        link.request_new();
        Ok(Session {
            parser,
            link,
            next_send: now,
            next_pings: now,
            last_received: now,
            held: Usercmd::default(),
            tapped: 0,
            down: 0,
            next_impulse: 0,
            sent: [Usercmd::default(); UPDATE_BACKUP],
            sent_at: [now; UPDATE_BACKUP],
            trips: VecDeque::new(),
            place: None,
            trace: NetTrace::default(),
            copies: 0,
            delay: Delay::default(),
            leaving: VecDeque::new(),
            waiting: VecDeque::new(),
            said,
        })
    }

    pub fn parser(&self) -> &Parser {
        &self.parser
    }

    /// The signon is over and the frames of the game come.
    pub fn is_active(&self) -> bool {
        self.link.stage == Stage::Active
    }

    /// What was found of the way to the server, once.
    pub fn take_route(&mut self) -> Vec<String> {
        std::mem::take(&mut self.said)
    }

    /// The packets of the last seconds, on the clock of [`Session::now`].
    pub fn trace(&self) -> &NetTrace {
        &self.trace
    }

    pub fn set_copies(&mut self, copies: u8) {
        self.copies = copies.min(3);
    }

    pub fn set_delay(&mut self, delay: Delay) {
        self.delay = Delay {
            add: delay.add.min(150),
            to: delay.to.min(155),
        };
    }

    /// Without a packet, it gives up after this.
    pub fn set_patience(&mut self, patience: Duration) {
        self.link.options.patience = patience;
    }

    /// A command for the server itself. `time`: seconds of the calendar, when the password goes hashed with it.
    pub fn rcon(&mut self, password: &str, command: &str, time: Option<u64>) {
        let mut line = rcon_line(&to_bytes(password), &to_bytes(command), time);
        line.push(0); // the server reads up to it
        self.link.socket.send_out_of_band(self.link.server, &line);
    }

    pub fn map_changes(&self) -> u32 {
        self.link.map_changes
    }

    /// The newest of our packets that the server answered.
    pub fn acknowledged(&self) -> i32 {
        self.link.chan.acknowledged()
    }

    pub fn take_prints(&mut self) -> Vec<Print> {
        std::mem::take(&mut self.link.prints)
    }

    pub fn take_log(&mut self) -> Vec<LogLine> {
        std::mem::take(&mut self.link.log)
    }

    /// The aliases that the server gave: name and commands.
    pub fn take_aliases(&mut self) -> Vec<(Vec<u8>, Vec<u8>)> {
        std::mem::take(&mut self.link.aliases)
    }

    /// What the server says that happened, for the aliases of that name: `on_enter`, `on_matchstart`...
    pub fn take_events(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.link.events)
    }

    /// What the server said of the runs of a race, whole.
    pub fn take_race_lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.link.races)
    }

    /// The map being downloaded, for the screen.
    pub fn download(&self) -> Option<Progress> {
        if let Some(d) = &self.link.download {
            return Some(Progress {
                name: d.name().to_owned(),
                percent: d.percent(),
                received: d.received() as u64,
                total: d.total().map(|t| t as u64),
            });
        }
        let (fetch, _) = self.link.fetch.as_ref()?;
        let (received, total) = (fetch.received(), fetch.total());
        let percent = total.map_or(0, |t| (received.min(t) * 100 / t) as u8);
        Some(Progress {
            name: fetch.name().to_owned(),
            percent,
            received,
            total,
        })
    }

    /// Records the game into a new `.qwd` from now on, maps after this one too, until [`Session::stop_record`] or the end of
    /// the session. In the middle of a map it begins with the next whole frame.
    pub fn record(&mut self, path: &Path) -> std::io::Result<()> {
        let loading = matches!(self.link.stage, Stage::Loading | Stage::Begun);
        let time = self.now() as f32;
        self.link.recorder.begin(path, time, loading)?;
        self.link
            .log("demo", format!("recording {}", path.display()));
        Ok(())
    }

    /// Ends the recording, and tells whether all of it was written.
    pub fn stop_record(&mut self) -> std::io::Result<()> {
        self.link.recorder.end()
    }

    pub fn is_recording(&self) -> bool {
        self.link.recorder.is_on()
    }

    /// A line for the server (say, say_team, commands of KTX). Before the game runs it is dropped, and so is one too long.
    pub fn command(&mut self, line: &str) {
        let line = to_bytes(line);
        if self.is_active() && line.len() <= LONGEST_LINE {
            self.link.send_command(&line);
        }
    }

    /// The clock of [`Parser::now`] at this moment.
    pub fn now(&self) -> f64 {
        self.link.start.elapsed().as_secs_f64()
    }

    /// How long ago the last move left.
    pub fn since_move(&self) -> Duration {
        self.sent_at[slot(self.link.chan.outgoing() - 1)].elapsed()
    }

    /// Where a spectator is: from there the server chooses what they see and hear. `None` = where the server has them.
    pub fn stand(&mut self, place: Option<Vec3>) {
        self.place = place;
    }

    /// What every move carries from now on. An impulse goes out once, and so does a button pressed and let go between two
    /// moves; one only held until now is not sent again, or a short release between two jumps would never reach the server.
    pub fn hold(&mut self, c: Usercmd) {
        let waiting = self.held.impulse;
        if waiting != 0 && c.impulse != 0 {
            self.next_impulse = c.impulse;
        }
        self.tapped |= c.buttons & !self.down;
        self.down = c.buttons;
        self.held = Usercmd {
            impulse: if waiting != 0 { waiting } else { c.impulse },
            buttons: c.buttons | self.tapped,
            ..c
        };
    }

    /// The commands on their way, for the prediction.
    pub fn pending(&self) -> Pending {
        let last = self.link.chan.outgoing() - 1;
        let oldest = last - (UPDATE_BACKUP as i32 - 2);
        let first = self.acknowledged().max(oldest);
        Pending {
            commands: (first..=last).map(|q| self.sent[slot(q)]).collect(),
            held: self.held,
            msec: self.link.options.msec,
            sequence: last,
        }
    }

    pub fn net(&self) -> NetTimes {
        let came: Vec<Duration> = self.trips.iter().flatten().copied().collect();
        let lost = self.trips.len() - came.len();
        NetTimes {
            average: came.iter().sum::<Duration>() / came.len().max(1) as u32,
            loss: (100 * lost / self.trips.len().max(1)) as u8,
            quiet: self.last_received.elapsed(),
        }
    }

    fn add_trip(&mut self, trip: Option<Duration>) {
        if self.trips.len() == TRIPS {
            self.trips.pop_front();
        }
        self.trips.push_back(trip);
    }

    fn send_move(&mut self) {
        let active = self.is_active();
        let sequence = self.link.chan.outgoing();
        let msec = self.link.options.msec;
        self.sent[slot(sequence)] = if active {
            self.held
        } else {
            Usercmd::default()
        };
        self.sent_at[slot(sequence)] = Instant::now();
        self.held.impulse = std::mem::take(&mut self.next_impulse);
        self.tapped = 0;

        let mut w = Writer::new();
        w.u8(clc::MOVE);
        w.u8(0); // the checksum of what follows
        w.u8(self.net().loss); // the server shows it to everyone
        // the last three, each as a change of the one before: a packet lost costs nothing
        let mut from = Usercmd::default();
        for q in sequence - 2..=sequence {
            let to = self.sent[slot(q)];
            write_delta(&mut w, &from, &to, msec);
            from = to;
        }
        w.buf[1] = block_sequence_crc_byte(&w.buf[2..], sequence);

        if active
            && self.parser.spectator
            && let Some(place) = self.place
        {
            w.u8(clc::TMOVE); // Cam_Track
            for v in place {
                if self.parser.ext.fte & FTE_FLOAT_COORDS != 0 {
                    w.f32(v);
                } else {
                    w.i16((v * 8.0) as i16);
                }
            }
        }

        // A base older than the ring of frames is gone on both sides. Replacement deltas have none: the server repeats what we
        // did not acknowledge.
        let parser = &mut self.parser;
        let old = sequence - parser.valid_sequence >= UPDATE_BACKUP as i32 - 1;
        if old && parser.ext.fte2 & FTE2_REPLACEMENT_DELTAS == 0 {
            parser.valid_sequence = 0;
        }
        let base = parser.valid_sequence;
        // while recording every frame comes whole, as ezQuake does it
        let delta = active && base != 0 && !self.link.recorder.is_on();
        parser.frames[slot(sequence)].delta_sequence = if delta { base } else { -1 };
        if delta {
            w.u8(clc::DELTA);
            w.u8(base as u8);
        }
        let time = self.link.start.elapsed().as_secs_f32();
        let command = &self.sent[slot(sequence)];
        self.link.recorder.command(time, msec, command);
        let number = self.link.download_number;
        if let Some(download) = &mut self.link.download {
            let percent = download.percent();
            for chunk in download.due(CHUNKS, Instant::now()) {
                w.u8(clc::STRINGCMD);
                w.str(format!("nextdl {chunk} {percent} {number}"));
            }
        }
        let packet = self.link.chan.transmit(&w.buf);
        self.trace.went(packet.len(), self.now());
        let half = Duration::from_micros(u64::from(self.delay.add) * 500);
        let late = active && self.delay.to == 0 && self.delay.add > 0;
        for _ in 0..=self.copies {
            if late || !self.leaving.is_empty() {
                let wait = if late { half } else { Duration::ZERO };
                hold(&mut self.leaving, wait, packet.clone());
            } else {
                self.link.socket.send(self.link.server, &packet);
            }
        }
    }

    /// The next packet of the server: one that waited, or a new one. It may be made to wait itself.
    fn receive(&mut self, wait: Duration) -> Option<Vec<u8>> {
        let now = Instant::now();
        while let Some((_, packet)) = self.leaving.pop_front_if(|(due, _)| *due <= now) {
            self.link.socket.send(self.link.server, &packet);
        }
        if let Some((_, packet)) = self.waiting.pop_front_if(|(due, _)| *due <= now) {
            return Some(packet);
        }
        let due = [&self.leaving, &self.waiting].map(|q| q.front().map(|(due, _)| *due));
        let due = due.into_iter().flatten().min();
        let wait = due.map_or(wait, |due| wait.min(due.saturating_duration_since(now)));
        let (from, data) = self.link.socket.receive(wait)?;
        if from != self.link.server || data.len() < 4 {
            return Some(Vec::new());
        }
        let data = data.to_vec();
        let delayed = self.is_active() && self.delay != Delay::default() && data.len() >= 8;
        if !delayed && self.waiting.is_empty() {
            return Some(data);
        }
        let wait = if !delayed {
            Duration::ZERO
        } else if self.delay.to > 0 {
            let mut r = Reader::new(&data[4..]);
            let trip = r.i32().map(|q| self.sent_at[slot(q)].elapsed());
            let to = Duration::from_millis(self.delay.to.into());
            to.saturating_sub(trip.unwrap_or_default())
        } else {
            Duration::from_micros(u64::from(self.delay.add) * 500)
        };
        hold(&mut self.waiting, wait, data);
        Some(Vec::new())
    }

    /// Sends what is due and reads one packet, waiting for it up to `wait`. False: none came. An error is
    /// the end of the session.
    pub fn step(&mut self, wait: Duration) -> Result<bool, Error> {
        self.link.poll_fetch(&self.parser);
        let now = Instant::now();
        let active = self.is_active();
        if now >= self.next_send {
            self.send_move();
            self.next_send += Duration::from_millis(self.link.options.msec.into());
            // after a long stop, not all that was missed at once
            self.next_send = self.next_send.max(now - Duration::from_millis(200));
        }
        if active && now >= self.next_pings {
            // not through send_command: twice a second in the log would hide the rest
            _ = self.link.chan.queue(b"\x04pings\0".to_vec());
            self.next_pings = now + Duration::from_secs(2);
        }
        if !active && now - self.link.signon_start > SIGNON {
            return Err(Error::Signon(self.link.said.clone()));
        }
        if !self.link.downloading() && self.link.reconnect.is_some_and(|due| now >= due) {
            self.link.reconnect = None;
            self.link.request_new();
        }
        let wait = wait.min(self.next_send.saturating_duration_since(now));
        if let Some(why) = self.link.error.take() {
            return Err(why); // of the download from the web
        }
        let Some(data) = self.receive(wait) else {
            let patience = self.link.options.patience;
            if self.last_received.elapsed() > patience {
                return Err(Error::Silence(patience));
            }
            return Ok(false);
        };
        if data.is_empty() {
            return Ok(true);
        }
        self.last_received = Instant::now();
        match data.strip_prefix(&OUT_OF_BAND) {
            Some(rest) if rest.starts_with(CHUNK_MARK) => {
                self.read_chunk(&rest[CHUNK_MARK.len()..])
            }
            Some([b'n', text @ ..]) => {
                self.link.said = plain_text(text);
                for line in text.split(|&c| c == b'\n') {
                    self.link.print(&mut self.parser, 2, line);
                }
            }
            Some(_) => {}
            None => self.read_packet(&data)?,
        }
        self.link.error.take().map_or(Ok(true), Err)
    }

    /// `number`, `svc_download`, one chunk. What is late or cut is dropped: it is asked for again.
    fn read_chunk(&mut self, data: &[u8]) {
        let current = self.link.download.as_ref();
        if current.is_none_or(Download::is_waiting)
            || self.parser.ext.fte & FTE_CHUNKED_DOWNLOADS == 0
            || data.len() != 4 + 1 + 4 + svc::CHUNK_SIZE
        {
            return;
        }
        let mut r = Reader::new(data);
        let ours = r.i32() == Ok(self.link.download_number)
            && r.u8() == Ok(crate::proto::consts::svc::DOWNLOAD);
        // never an announcement: those come in the channel
        if ours && r.clone().i32().is_ok_and(|chunk| chunk >= 0) {
            _ = self.parser.read_download(&mut r, &mut self.link);
        }
    }

    fn read_packet(&mut self, data: &[u8]) -> Result<(), Error> {
        let Some(message) = self.link.chan.process(data) else {
            return Ok(());
        };
        let (incoming, outgoing) = (self.link.chan.incoming(), self.link.chan.outgoing());
        let acknowledged = self.acknowledged();
        if outgoing - acknowledged < UPDATE_BACKUP as i32 && acknowledged > 0 {
            self.add_trip(Some(self.sent_at[slot(acknowledged)].elapsed()));
        }
        let parser = &mut self.parser;
        let (valid, choked, turns) = (parser.valid_sequence, parser.choked, parser.set_angle_count);
        let whole = |p: &Parser| p.rd_resets + p.counts[usize::from(PACKETENTITIES)];
        let frames = whole(parser);
        parser.now = self.link.start.elapsed().as_secs_f64();
        parser.turn_kind = 0;
        parser
            .parse(
                &mut Reader::new(message),
                incoming,
                outgoing,
                &mut self.link,
            )
            .map_err(Error::Protocol)?;
        let turned = parser.turn_kind != 0 && parser.set_angle_count != turns;
        let choked = (parser.choked - choked) as i32;
        let new_frame = parser.valid_sequence != 0 && parser.valid_sequence != valid;
        let moment = Moment {
            time: self.link.start.elapsed().as_secs_f32(),
            outgoing,
            acknowledged,
        };
        let (loading, active) = match self.link.stage {
            Stage::Loading | Stage::Begun => (true, false),
            Stage::Asked => (false, false),
            Stage::Active => (false, true),
        };
        let whole = active && whole(&self.parser) != frames;
        let now = self.link.start.elapsed().as_secs_f64();
        let (header, link) = (data.len() - message.len(), &mut self.link);
        let kept = link
            .recorder
            .packet(data, header, &self.parser, &moment, loading, whole);
        if let Err(e) = kept {
            link.log("demo", format!("the recording ended: {e}"));
        }
        if turned {
            self.turn_sent();
        }
        // A gap is packets lost, or that the server held back, which it tells in this one. Nor is lost the answer to a move that
        // left together with the next: the server answers the two at once.
        let gone = self.link.chan.dropped().min(UPDATE_BACKUP as i32 / 2);
        let together = |q: &i32| {
            let left = |q| self.sent_at[slot(q)];
            left(q + 1).saturating_duration_since(left(*q)) < Duration::from_millis(6)
        };
        let paired = (incoming - gone..incoming).filter(together).count() as i32;
        for _ in 0..gone - paired.max(choked) {
            self.add_trip(None);
        }
        let ping = self.trips.iter().rev().flatten().next();
        let ping = ping.map_or(0.0, |p| p.as_secs_f32() * 1000.0);
        let skipped = (gone - paired.max(choked)).max(0);
        self.trace.came(ping, data.len(), skipped, choked, now);
        if self.link.stage == Stage::Begun && new_frame && self.link.reconnect.is_none() {
            self.link.stage = Stage::Active;
            self.link.log("signon", "in the game");
        }
        if self.is_active() {
            // after "join" or "observe" the next map comes in the new role
            self.link.options.spectator = self.parser.spectator;
        }
        Ok(())
    }

    /// `MVD_LAG_TELEPORT`: the server runs what we sent before we knew of the turn as if we had known. So must the prediction.
    fn turn_sent(&mut self) {
        let (first, last) = (self.acknowledged(), self.link.chan.outgoing() - 1);
        if last - first >= UPDATE_BACKUP as i32 {
            return;
        }
        let by = self.parser.set_angles[1] - self.sent[slot(first)].angles[1];
        let (s, c) = (by * std::f32::consts::PI / 180.0).sin_cos();
        for q in first + 1..=last {
            let u = &mut self.sent[slot(q)];
            if self.parser.turn_kind == 2 {
                u.angles[1] = self.parser.set_angles[1];
            } else {
                let (side, forward) = (f32::from(u.side), f32::from(u.forward));
                u.side = (side * c - forward * s) as i16;
                u.forward = (side * s + forward * c) as i16;
            }
        }
        if self.parser.turn_kind == 1 {
            // how far they turned since goes along
            self.parser.set_angles[1] = self.sent[slot(last)].angles[1] + by;
        }
    }

    /// Leaves the server.
    pub fn leave(mut self) {
        for _ in 0..3 {
            // it is not repeated: nobody will be here to do it
            let packet = self.link.chan.transmit(b"\x04drop\0");
            self.link.socket.send(self.link.server, &packet);
        }
    }
}

#[cfg(test)]
mod tests;
