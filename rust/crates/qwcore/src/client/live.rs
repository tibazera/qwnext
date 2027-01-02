//! The session with a server: joins, goes through the signon of each map, sends a move every few ms and reads what comes.
//! Matches the session of `src/client/live.cpp`. Not here yet: recording, proxies, better routes, maps from the web, skins
//! from the server and CSQC.

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::commands::Commands;
use super::download::Transfer;
use super::prediction::{PendingMoves, slot_of};
use crate::fs::{Vfs, client_map_checksum, map_checksums};
use crate::net::netchan::Netchan;
use crate::net::udp::{Addr, UdpSocket};
use crate::proto::checksum::crc_block;
use crate::proto::protocol::{
    CLIENT_ZEXT, Extensions, FTE, FTE_CHUNKED_DOWNLOADS, FTE_FLOAT_COORDS, FTE2,
    FTE2_REPLACEMENT_DELTAS, MAX_CLIENTS, MVD1, SUPPORTED, UPDATE_BACKUP, Usercmd, VERSION, clc,
    svc,
};
use crate::proto::svc::{Download, Event, Parser, ProtocolError};
use crate::proto::{Reader, Writer, readable};

/// How long the signon of a map may take.
const SIGNON: Duration = Duration::from_secs(20);
/// Prints, events and lines of the log kept for whoever takes them.
const MAX_KEPT: usize = 512;
/// The packets of about the last second, for the loss and the ping.
const TRIPS: usize = 77;
/// Before whatever is not of the channel.
const OUT_OF_BAND: [u8; 4] = [0xff; 4];
/// A chunk outside the channel: `n`, this, the number of the download, `svc_download`, the number of the chunk.
const CHUNK_MARK: &[u8] = b"n\\chunk";
/// Of the player's own lines.
const LONGEST_LINE: usize = 1000;

/// Writes what came into the folder of the game: `(base, game, file)`.
pub type Save = fn(&Path, &str, &Transfer) -> io::Result<()>;

#[derive(Clone, Debug)]
pub struct Options {
    /// `HOST` or `HOST:PORT`.
    pub server: String,
    /// The folder with id1 and qw.
    pub base: PathBuf,
    pub name: String,
    pub team: String,
    /// Shirt and trousers.
    pub colors: [i32; 2],
    pub spectator: bool,
    /// Of the server.
    pub password: String,
    /// More pairs of the userinfo.
    pub info: Vec<(String, String)>,
    pub rate: u32,
    /// Between two moves; 13 is 77 a second.
    pub msec: u8,
    /// `cl_safestrafe`; the server may ask for more.
    pub safe_strafe: i32,
    /// Without a packet, it gives up after this.
    pub patience: Duration,
    /// `None`: a map that is not here ends the session.
    pub save: Option<Save>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            server: String::new(),
            base: PathBuf::from("."),
            name: "player".into(),
            team: String::new(),
            colors: [0; 2],
            spectator: false,
            password: String::new(),
            info: Vec::new(),
            rate: 25000,
            msec: 13,
            safe_strafe: 0,
            patience: Duration::from_secs(15),
            save: None,
        }
    }
}

/// Why a session ended.
#[derive(Debug)]
pub enum LiveError {
    /// The name of the server has no address.
    Address(String),
    Socket(io::Error),
    NoAnswer(Addr),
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
    MissingMap(String, String),
    BadMap(String),
    /// A list without the map.
    NoMap,
    CommandTooLong(String),
    Protocol(ProtocolError),
}

impl fmt::Display for LiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(name) => write!(f, "cannot resolve the address {name}"),
            Self::Socket(e) => write!(f, "no socket: {e}"),
            Self::NoAnswer(to) => write!(f, "no answer from {to}"),
            Self::Refused(why) => write!(f, "the server refused the connection: {why}"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::NotSpectator => f.write_str("the server put us in as a player, not to watch"),
            Self::Disconnected(why) => write!(f, "the server disconnected us: {why}"),
            Self::Silence(time) => write!(f, "nothing from the server for {} s", time.as_secs()),
            Self::Signon(said) => write!(f, "could not join in {} s: {said}", SIGNON.as_secs()),
            Self::MissingMap(map, why) => write!(f, "{map} is not here: {why}"),
            Self::BadMap(map) => write!(f, "{map} cannot be read"),
            Self::NoMap => f.write_str("the server named no map"),
            Self::CommandTooLong(text) => write!(f, "too long for one packet: {text}"),
            Self::Protocol(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LiveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Socket(e) => Some(e),
            Self::Protocol(e) => Some(e),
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
    /// As it came, with its colors.
    pub raw: Vec<u8>,
}

impl Print {
    pub fn text(&self) -> String {
        readable(&self.raw)
    }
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

/// What a server may say that happened (`serverEvent`): an alias of the player may have that name.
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
    let end = line.iter().position(|&c| c <= b' ').unwrap_or(line.len());
    let (word, rest) = line.split_at(end);
    (word, rest.trim_ascii_start())
}

fn unquoted(text: &[u8]) -> &[u8] {
    match text {
        [b'"', inner @ .., b'"'] => inner,
        _ => text,
    }
}

/// Exactly `ip SLOT NONCE`: how a server learns our real address, behind a proxy.
fn is_address_probe(text: &[u8]) -> bool {
    let digits = |t: &[u8]| !t.is_empty() && t.len() < 20 && t.iter().all(u8::is_ascii_digit);
    let mut words = text.split(|&c| c == b' ');
    let (ip, slot, nonce) = (words.next(), words.next(), words.next());
    let slot = slot.filter(|s| digits(s));
    let slot = slot.and_then(|s| std::str::from_utf8(s).ok()?.parse::<usize>().ok());
    let nonce = nonce.map(|n| n.strip_prefix(b"-").unwrap_or(n));
    ip == Some(b"ip")
        && slot.is_some_and(|s| s < MAX_CLIENTS)
        && nonce.is_some_and(digits)
        && words.next().is_none()
}

/// Text of the settings as the server reads it: U+E0xx is a letter of Quake's own, and what it has no letter for goes.
pub fn to_wire(text: &str) -> Vec<u8> {
    text.chars()
        .filter_map(|c| match u32::from(c) {
            c @ 1..0x80 => Some(c as u8),
            c @ 0xe000..=0xe0ff => Some((c - 0xe000) as u8).filter(|&b| b != 0),
            _ => None,
        })
        .collect()
}

/// A value for the userinfo: what would end the pair, the string or the line is left out.
fn clean(value: &str) -> Vec<u8> {
    let bad = |c: &u8| matches!(c, b'\\' | b'"' | b';' | b'$') || *c < 32 || *c == 255;
    to_wire(value)
        .into_iter()
        .filter(|c| !bad(c))
        .take(63)
        .collect()
}

fn connect_packet(o: &Options, qport: u16, challenge: &[u8], ours: Extensions) -> Vec<u8> {
    let password = clean(&o.password);
    let spectator = match (o.spectator, password.as_slice()) {
        (false, _) => b"0".to_vec(),
        (true, b"" | b"0") => b"1".to_vec(),
        (true, _) => password.clone(),
    };
    let mut info = Vec::new();
    let mut add = |key: &[u8], value: &[u8]| {
        if !value.is_empty() {
            info.push(b'\\');
            info.extend(key);
            info.push(b'\\');
            info.extend(value);
        }
    };
    add(b"name", &clean(&o.name));
    add(b"spectator", &spectator);
    add(b"rate", o.rate.to_string().as_bytes());
    add(b"msg", b"1");
    add(b"*z_ext", CLIENT_ZEXT.to_string().as_bytes());
    add(b"team", &clean(&o.team));
    if !o.spectator {
        add(b"password", &password);
    }
    for (key, value) in &o.info {
        add(&clean(key), &clean(value));
    }
    add(b"topcolor", o.colors[0].to_string().as_bytes());
    add(b"bottomcolor", o.colors[1].to_string().as_bytes());
    // the CRC of the models that we draw: the server warns everyone when they are missing
    let files = Vfs::new(&o.base, "qw");
    for (key, file) in [
        (b"pmodel", "progs/player.mdl"),
        (b"emodel", "progs/eyes.mdl"),
    ] {
        if let Some(model) = files.read(file, false, 0) {
            add(key, crc_block(&model).to_string().as_bytes());
        }
    }
    let mut out = format!("connect {VERSION} {qport} ").into_bytes();
    out.extend(challenge);
    out.extend(b" \"");
    out.extend(info);
    out.extend(b"\"\n");
    for (id, mask) in [(FTE, ours.fte), (FTE2, ours.fte2), (MVD1, ours.mvd1)] {
        if mask != 0 {
            out.extend(format!("{id:#x} {mask:#x}\n").bytes());
        }
    }
    out
}

fn send_out_of_band(socket: &UdpSocket, to: Addr, text: &[u8]) {
    let mut packet = OUT_OF_BAND.to_vec();
    packet.extend(text);
    _ = socket.send(to, &packet); // lost is lost: what matters is asked for again
}

/// The next out-of-band packet of the server.
fn hear(socket: &UdpSocket, to: Addr, until: Instant, cancel: &AtomicBool) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    while Instant::now() < until && !cancel.load(Ordering::Relaxed) {
        if socket.recv(&mut data, 100) == Some(to)
            && let Some(text) = data.strip_prefix(&OUT_OF_BAND)
            && !text.is_empty()
        {
            return Some(text.to_vec());
        }
    }
    None
}

/// Asks for a challenge and answers it with who we are; gives the extensions that both know.
fn join(
    socket: &UdpSocket,
    to: Addr,
    qport: u16,
    options: &Options,
    cancel: &AtomicBool,
) -> Result<Extensions, LiveError> {
    for _ in 0..5 {
        send_out_of_band(socket, to, b"getchallenge\n");
        let until = Instant::now() + Duration::from_secs(2);
        while let Some(answer) = hear(socket, to, until, cancel) {
            let Some(rest) = answer.strip_prefix(b"c") else {
                continue;
            };
            let end = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
            let mut ours = Extensions::default();
            let pairs = rest.get(end + 1..).unwrap_or_default().as_chunks::<8>().0;
            for &[a, b, c, d, e, f, g, h] in pairs {
                let offered = u32::from_le_bytes([e, f, g, h]);
                match u32::from_le_bytes([a, b, c, d]) {
                    FTE => ours.fte = offered & SUPPORTED.fte,
                    FTE2 => ours.fte2 = offered & SUPPORTED.fte2,
                    MVD1 => ours.mvd1 = offered & SUPPORTED.mvd1,
                    _ => {}
                }
            }
            let challenge = rest[..end].trim_ascii();
            let packet = connect_packet(options, qport, challenge, ours);
            send_out_of_band(socket, to, &packet);
            let until = Instant::now() + Duration::from_secs(3);
            while let Some(answer) = hear(socket, to, until, cancel) {
                match &answer[..] {
                    [b'j', ..] => return Ok(ours),
                    [b'n', text @ ..] => {
                        let why = until_nul(text);
                        // full, but it lets us in to watch
                        if !why.contains("connecting as spectator") {
                            return Err(LiveError::Refused(why));
                        }
                    }
                    _ => {}
                }
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(LiveError::Cancelled);
        }
    }
    Err(LiveError::NoAnswer(to))
}

/// The text of an out-of-band packet, which may lack its NUL.
fn until_nul(data: &[u8]) -> String {
    readable(
        data.split(|&c| c == 0)
            .next()
            .unwrap_or_default()
            .trim_ascii(),
    )
}

fn keep<T>(list: &mut Vec<T>, one: T) {
    if list.len() < MAX_KEPT {
        list.push(one);
    }
}

pub struct Session {
    options: Options,
    parser: Parser,
    socket: UdpSocket,
    server: Addr,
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

    transfer: Transfer,
    /// The map on its way.
    wanted: Option<String>,
    /// The map downloaded in this signon: never twice.
    fetched: Option<String>,

    next_send: Instant,
    /// The server tells the pings only when asked.
    next_pings: Instant,
    last_received: Instant,
    commands: Commands,
    sent_at: [Instant; UPDATE_BACKUP],
    /// How long each packet took to be answered; `None` = lost on its way here.
    trips: VecDeque<Option<Duration>>,
    /// Where a spectator is.
    place: Option<[f32; 3]>,
    /// The server turned us: where to look from now on.
    turned: Option<[f32; 3]>,

    said: String,
    prints: Vec<Print>,
    aliases: Vec<(Vec<u8>, Vec<u8>)>,
    events: Vec<Vec<u8>>,
    happened: Vec<Event>,
    log: Vec<LogLine>,
    error: Option<LiveError>,
}

impl Session {
    /// Joins a server; its signon goes on in [`Session::step`]. Takes as long as the server and the DNS do, or until `cancel`:
    /// a window calls it from another thread.
    pub fn connect(options: Options, cancel: &AtomicBool) -> Result<Self, LiveError> {
        let server = Addr::resolve(&options.server)
            .ok_or_else(|| LiveError::Address(options.server.clone()))?;
        let socket = UdpSocket::new().map_err(LiveError::Socket)?;
        // nothing here must be secret: it tells us from others behind the same address
        let clock = std::time::SystemTime::UNIX_EPOCH.elapsed();
        let qport = (clock.unwrap_or_default().as_micros() & 0xffff) as u16;
        let announced = join(&socket, server, qport, &options, cancel)?;
        let now = Instant::now();
        let mut session = Self {
            commands: Commands::new(options.msec),
            options,
            parser: Parser {
                offered: announced, // the server may turn on only that
                ..Parser::default()
            },
            socket,
            server,
            chan: Netchan::new(qport),
            announced,
            start: now,
            stage: Stage::Asked,
            signon_start: now,
            new_pending: false,
            reconnect: None,
            settled: false,
            map_changes: 0,
            transfer: Transfer::default(),
            wanted: None,
            fetched: None,
            next_send: now,
            next_pings: now,
            last_received: now,
            sent_at: [now; UPDATE_BACKUP],
            trips: VecDeque::new(),
            place: None,
            turned: None,
            said: String::new(),
            prints: Vec::new(),
            aliases: Vec::new(),
            events: Vec::new(),
            happened: Vec::new(),
            log: Vec::new(),
            error: None,
        };
        session.note("signon", format!("connected to {server}"));
        session.request_new();
        Ok(session)
    }

    pub fn parser(&self) -> &Parser {
        &self.parser
    }

    /// The signon is over and the frames of the game come.
    pub fn is_active(&self) -> bool {
        self.stage == Stage::Active
    }

    pub fn map_changes(&self) -> u32 {
        self.map_changes
    }

    /// The newest of our packets that the server answered.
    pub fn acknowledged(&self) -> i32 {
        self.chan.incoming_acknowledged()
    }

    pub fn take_prints(&mut self) -> Vec<Print> {
        std::mem::take(&mut self.prints)
    }

    pub fn take_log(&mut self) -> Vec<LogLine> {
        std::mem::take(&mut self.log)
    }

    /// The aliases that the server gave: name and commands.
    pub fn take_aliases(&mut self) -> Vec<(Vec<u8>, Vec<u8>)> {
        std::mem::take(&mut self.aliases)
    }

    /// What the server says that happened, for the aliases of that name: `on_enter`, `on_matchstart`...
    pub fn take_events(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.events)
    }

    /// Sounds, kicks and the rest that the parser does not keep.
    pub fn take_happened(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.happened)
    }

    /// The server turned the player.
    pub fn take_turn(&mut self) -> Option<[f32; 3]> {
        self.turned.take()
    }

    /// The map being downloaded, and how much of it came in percent.
    pub fn download(&self) -> Option<(&str, u8)> {
        Some((self.wanted.as_deref()?, self.transfer.percent()))
    }

    /// A line for the server (say, say_team, commands of KTX), in its own letters: see [`to_wire`]. Before the game runs it
    /// is dropped, and so is one too long.
    pub fn forward(&mut self, line: &[u8]) {
        if self.is_active() && line.len() <= LONGEST_LINE {
            self.send_command(line);
        }
    }

    /// The clock of [`Parser::now`] at this moment.
    pub fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// Where a spectator is: from there the server chooses what they see and hear. `None` = where the server has them.
    pub fn stand(&mut self, place: Option<[f32; 3]>) {
        self.place = place;
    }

    /// What every move carries from now on.
    pub fn hold(&mut self, c: Usercmd) {
        self.commands.set(c);
    }

    fn safe_strafe(&self) -> i32 {
        let text = self.parser.serverinfo.get(&b"sv_safestrafe"[..]);
        let asked = text.and_then(|v| std::str::from_utf8(v).ok()?.parse().ok());
        self.options.safe_strafe.max(asked.unwrap_or(0))
    }

    /// The commands on their way, for the prediction.
    pub fn pending(&self) -> PendingMoves {
        let last = self.chan.outgoing_sequence().wrapping_sub(1);
        let due = self.next_send.checked_sub(self.slice());
        let ms = due.map_or(0.0, |due| due.elapsed().as_secs_f32() * 1000.0);
        self.commands
            .pending(self.acknowledged(), last, ms, self.safe_strafe())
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

    fn slice(&self) -> Duration {
        Duration::from_millis(self.options.msec.into())
    }

    fn note(&mut self, topic: &'static str, text: impl Into<String>) {
        let time = self.now();
        let text = text.into();
        keep(&mut self.log, LogLine { time, topic, text });
    }

    /// The first failure is the reason.
    fn fail(&mut self, why: LiveError) {
        self.error.get_or_insert(why);
    }

    fn send_command(&mut self, text: &[u8]) {
        let mut w = Writer::default();
        w.u8(clc::CLC_STRINGCMD);
        w.string(text);
        let shown = readable(text);
        if self.chan.queue_reliable(&w.bytes) {
            self.note("send", shown);
        } else {
            self.fail(LiveError::CommandTooLong(shown));
        }
    }

    fn servercount(&self) -> i32 {
        self.parser.server.as_ref().map_or(0, |s| s.servercount)
    }

    fn gamedir(&self) -> String {
        let dir = self.parser.server.as_ref().map(|s| readable(&s.gamedir));
        dir.filter(|d| !d.is_empty()).unwrap_or_else(|| "qw".into())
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

    fn start_download(&mut self, name: String) {
        if self.options.save.is_none() {
            return self.fail(LiveError::MissingMap(name, "downloads are off".into()));
        }
        match self.transfer.start(&name) {
            Ok(line) => {
                self.note("download", format!("{name} is not here"));
                self.wanted = Some(name);
                self.send_command(line.as_bytes());
            }
            Err(why) => self.fail(LiveError::MissingMap(name, why.into())),
        }
    }

    fn downloaded(&mut self) {
        let Some(name) = self.wanted.take() else {
            return;
        };
        let saved = self.options.save.map(|save| {
            let (base, game) = (&self.options.base, self.gamedir());
            save(base, &game, &self.transfer)
        });
        if let Some(Err(why)) = saved {
            return self.fail(LiveError::MissingMap(name, why.to_string()));
        }
        self.note("download", format!("{name} is here"));
        self.fetched = Some(name);
        self.signon_start = Instant::now();
        // on with the signon, unless the game went to another map meanwhile
        if self.reconnect.is_none() {
            self.enter_map();
        }
    }

    fn take_download(&mut self, message: &Download, outside: Option<i32>) {
        if self.wanted.is_none() {
            return; // never asked for
        }
        let chunked = !matches!(message, Download::Classic { .. });
        let version = self.parser.serverinfo.get(&b"*version"[..]);
        let version = version.map(|v| readable(v)).unwrap_or_default();
        match self.transfer.on_message(message, outside, &version) {
            Ok(super::download::Reply::Ignored) => {}
            Ok(reply) => {
                self.signon_start = Instant::now(); // only what really comes keeps the signon waiting
                if let Some(command) = reply.command() {
                    self.send_command(command.as_bytes());
                }
                if self.transfer.complete().is_some() {
                    self.downloaded();
                }
            }
            Err(why) => {
                let stop = self.transfer.cancel();
                if chunked {
                    self.send_command(stop.as_bytes()); // it may still be sending
                }
                let name = self.wanted.take().unwrap_or_default();
                self.fail(LiveError::MissingMap(name, why.into()));
            }
        }
    }

    /// The map is known: its checksum is the way on.
    fn enter_map(&mut self) {
        let Some(map) = self.parser.models.get(1).filter(|m| !m.is_empty()) else {
            return self.fail(LiveError::NoMap);
        };
        let name = readable(map);
        let file = Vfs::new(&self.options.base, &self.gamedir()).read(&name, false, 0);
        let Some(file) = file else {
            if self.fetched.as_ref() == Some(&name) {
                return self.fail(LiveError::BadMap(name));
            }
            return self.start_download(name);
        };
        let Some(sums) = map_checksums(&file) else {
            return self.fail(LiveError::BadMap(name));
        };
        let sum = client_map_checksum(&name, sums.checksum2).cast_signed();
        self.note("signon", format!("map {name}, checksum {sum}"));
        let line = format!("prespawn {} 0 {sum}", self.servercount());
        self.send_command(line.as_bytes());
    }

    fn command_from_server(&mut self, line: &[u8]) {
        let (word, rest) = first_word(line);
        let next = first_word(rest).0.to_ascii_lowercase();
        let waiting = self.reconnect.is_some();
        let word = word.to_ascii_lowercase();
        match word.as_slice() {
            b"cmd" if next == b"pext" => {
                // it asks again for our extensions, in decimal
                let a = self.announced;
                let mut reply = "pext".to_owned();
                for (id, mask) in [(FTE, a.fte), (FTE2, a.fte2), (MVD1, a.mvd1)] {
                    reply += &format!(" {} {}", id.cast_signed(), mask.cast_signed());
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
                self.note("stuff", format!("(old map) {}", readable(line)));
            }
            b"cmd" => self.send_command(rest),
            b"packet" => {
                // Only that probe, only while joining, and always to the server that we are connected to, whatever address it
                // names: a server must not be able to make us send datagrams to others.
                let text = unquoted(first_word(rest).1);
                let ours = is_address_probe(text) && self.stage != Stage::Active;
                if ours {
                    send_out_of_band(&self.socket, self.server, text);
                }
                let what = if ours { "packet" } else { "(refused)" };
                self.note("stuff", format!("{what} {}", readable(line)));
            }
            b"skins" => {
                self.stage = Stage::Begun;
                let line = format!("begin {}", self.servercount());
                self.send_command(line.as_bytes());
            }
            // No map change in the middle of a download: "new" now would make the server queue the signon on top of the file and
            // drop us. The old count in our "prespawn" starts the new signon.
            b"reconnect" if self.wanted.is_some() => {
                self.note("signon", "the map changes after the download");
                self.reconnect = Some(Instant::now());
            }
            b"changing" if self.wanted.is_some() => {}
            b"reconnect" => {
                // A command of the signon with the old count makes the server start the new one by itself, and a "new" on top
                // would queue two. In the middle of the game there is none on its way: ask at once.
                self.note("signon", "the map changes");
                let idle = self.stage == Stage::Active || std::mem::take(&mut self.settled);
                self.leave_game();
                let wait = if idle { 0 } else { 1500 };
                self.reconnect = Some(Instant::now() + Duration::from_millis(wait));
            }
            b"changing" => {
                self.settled = self.stage == Stage::Active;
                self.leave_game();
            }
            b"fullserverinfo" => self.parser.set_serverinfo(rest),
            b"//tinfo" => _ = self.parser.read_team_info(line),
            b"alias" => {
                let (name, body) = first_word(rest);
                if !name.is_empty() {
                    keep(&mut self.aliases, (name.to_vec(), unquoted(body).to_vec()));
                }
            }
            _ if EVENTS.contains(&word.as_slice()) => keep(&mut self.events, word),
            _ => self.note("stuff", format!("(ignored) {}", readable(line))),
        }
    }

    fn heard(&mut self, level: u8, raw: Vec<u8>) {
        let text = readable(&raw);
        if !text.is_empty() {
            self.said = text;
            keep(&mut self.prints, Print { level, raw });
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Stufftext { text, .. } => {
                for line in commands(&text) {
                    self.command_from_server(line);
                }
            }
            Event::Print { level, text } => self.heard(level, text),
            Event::Disconnect(why) => {
                let said = format!("{} {}", self.said, readable(&why));
                self.fail(LiveError::Disconnected(said.trim().to_owned()));
            }
            Event::ServerData(data) => {
                let role = if data.spectator {
                    "watching"
                } else {
                    "playing"
                };
                let (level, dir) = (readable(&data.level), readable(&data.gamedir));
                self.note("signon", format!("{level}, {role}, gamedir {dir}"));
                if self.options.spectator && !data.spectator {
                    self.fail(LiveError::NotSpectator);
                }
                self.leave_game(); // a new map, even when no "changing" came first
                self.stage = Stage::Loading;
                self.transfer.cancel(); // one belongs to one map
                self.wanted = None;
                self.fetched = None;
                self.new_pending = false;
                self.reconnect = None;
                self.happened.clear();
                let line = format!("soundlist {} 0", data.servercount);
                self.send_command(line.as_bytes());
            }
            Event::ListDone { models, next } => {
                let list = match (models, next) {
                    (false, 1..) => "soundlist",
                    (true, 0) => return self.enter_map(),
                    _ => "modellist",
                };
                let line = format!("{list} {} {next}", self.servercount());
                self.send_command(line.as_bytes());
            }
            Event::Download(message) => self.take_download(&message, None),
            other => keep(&mut self.happened, other),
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
        let sequence = self.chan.outgoing_sequence();
        let (loss, least, now) = (self.net().loss, self.safe_strafe(), self.now());
        let mut w = Writer::default();
        self.commands
            .write_move(&mut w, sequence, active, least, loss, now);
        self.sent_at[slot_of(sequence)] = Instant::now();

        let extensions = self.parser.extensions();
        let watches = self.parser.server.as_ref().is_some_and(|s| s.spectator);
        if let Some(place) = self.place.filter(|_| active && watches) {
            w.u8(clc::CLC_TMOVE); // Cam_Track
            for v in place {
                if extensions.fte & FTE_FLOAT_COORDS != 0 {
                    w.f32(v);
                } else {
                    w.s16((v * 8.0) as i16);
                }
            }
        }

        // A base older than the ring of frames is gone on both sides. Replacement deltas have none: the server repeats what we
        // did not acknowledge.
        let parser = &mut self.parser;
        let old = sequence.wrapping_sub(parser.valid_sequence) >= UPDATE_BACKUP as i32 - 1;
        if old && extensions.fte2 & FTE2_REPLACEMENT_DELTAS == 0 {
            parser.valid_sequence = 0;
        }
        let base = parser.valid_sequence;
        let delta = active && base != 0;
        parser.frames[slot_of(sequence)].delta_sequence = if delta { base } else { -1 };
        if delta {
            w.u8(clc::CLC_DELTA);
            w.u8(base as u8);
        }
        if self.wanted.is_some() {
            let ms = self.start.elapsed().as_millis() as i64;
            for line in self.transfer.due(ms) {
                w.u8(clc::CLC_STRINGCMD);
                w.string(line.as_bytes());
            }
        }
        let packet = self.chan.transmit(&w.bytes);
        _ = self.socket.send(self.server, &packet); // the next one comes in a few ms
    }

    /// Sends what is due and reads one packet, waiting for it up to `wait`. False: none came. An error is the end of the session.
    pub fn step(&mut self, wait: Duration) -> Result<bool, LiveError> {
        let now = Instant::now();
        let active = self.is_active();
        if now >= self.next_send {
            self.send_move();
            // after a long stop, not all that was missed at once
            let late = now.checked_sub(Duration::from_millis(200)).unwrap_or(now);
            self.next_send = (self.next_send + self.slice()).max(late);
        }
        if active && now >= self.next_pings {
            // not through send_command: in the log it would hide the rest
            _ = self.chan.queue_reliable(b"\x04pings\0");
            self.next_pings = now + Duration::from_secs(2);
        }
        if !active && now.duration_since(self.signon_start) > SIGNON {
            return Err(LiveError::Signon(self.said.clone()));
        }
        if self.wanted.is_none() && self.reconnect.is_some_and(|due| now >= due) {
            self.reconnect = None;
            self.request_new();
        }
        if let Some(why) = self.error.take() {
            return Err(why);
        }
        let wait = wait.min(self.next_send.saturating_duration_since(now));
        let mut data = Vec::new();
        let Some(from) = self.socket.recv(&mut data, wait.as_millis() as u64) else {
            let patience = self.options.patience;
            if self.last_received.elapsed() > patience {
                return Err(LiveError::Silence(patience));
            }
            return Ok(false);
        };
        if from != self.server || data.len() < 4 {
            return Ok(true);
        }
        self.last_received = Instant::now();
        match data.strip_prefix(&OUT_OF_BAND) {
            Some(rest) if rest.starts_with(CHUNK_MARK) => self.chunk(&rest[CHUNK_MARK.len()..]),
            Some([b'n', text @ ..]) => {
                for line in text.split(|&c| c == b'\n' || c == 0) {
                    self.heard(2, line.to_vec());
                }
            }
            Some(_) => {}
            None => self.packet(&data)?,
        }
        self.error.take().map_or(Ok(true), Err)
    }

    /// `number`, `svc_download`, one chunk. What is late or cut is dropped: it is asked for again.
    fn chunk(&mut self, data: &[u8]) {
        if self.parser.extensions().fte & FTE_CHUNKED_DOWNLOADS == 0 {
            return;
        }
        let mut r = Reader::new(data);
        if let (Ok(number), Ok(svc::SVC_DOWNLOAD)) = (r.s32(), r.u8())
            && let Ok(message @ Download::Chunk { .. }) = self.parser.download(&mut r)
        {
            self.take_download(&message, Some(number));
        }
    }

    fn packet(&mut self, data: &[u8]) -> Result<(), LiveError> {
        let Some(header) = self.chan.process(data) else {
            return Ok(());
        };
        let (incoming, outgoing) = (self.chan.incoming_sequence(), self.chan.outgoing_sequence());
        let acknowledged = self.acknowledged();
        if outgoing - acknowledged < UPDATE_BACKUP as i32 && acknowledged > 0 {
            self.add_trip(Some(self.sent_at[slot_of(acknowledged)].elapsed()));
        }
        let now = self.now();
        let parser = &mut self.parser;
        let (valid, choked, turns) = (parser.valid_sequence, parser.choked, parser.set_angle_count);
        parser.now = now;
        parser.turn_kind = 0;
        parser.incoming_sequence = incoming;
        parser.outgoing_sequence = outgoing;
        let mut r = Reader::new(&data[header..]);
        while !r.eof() {
            // one at a time: what the server says in one message changes how the next is read
            let mut events = Vec::new();
            let read = self.parser.parse_one(&mut r, |e| events.push(e));
            let over = events.iter().any(|e| matches!(e, Event::Disconnect(_)));
            for event in events {
                self.event(event);
            }
            read.map_err(LiveError::Protocol)?;
            if over {
                break;
            }
        }
        if self.parser.set_angle_count != turns {
            let (kind, mut angles) = (self.parser.turn_kind, self.parser.set_angles);
            if kind != 0 {
                let last = outgoing.wrapping_sub(1);
                angles[1] = self.commands.turned(angles[1], kind, acknowledged, last);
                self.parser.set_angles = angles;
            }
            self.turned = Some(angles);
        }
        // A gap is packets lost, or that the server held back, which it tells in this one. Nor is lost the answer to a move that
        // left together with the next: the server answers the two at once.
        let choked = (self.parser.choked - choked) as i32;
        let gone = self.chan.dropped().min(UPDATE_BACKUP as i32 / 2);
        let together = |q: &i32| {
            let left = |q| self.sent_at[slot_of(q)];
            left(q + 1).saturating_duration_since(left(*q)) < Duration::from_millis(6)
        };
        let paired = (incoming - gone..incoming).filter(together).count() as i32;
        for _ in 0..gone - paired.max(choked) {
            self.add_trip(None);
        }
        let fresh = self.parser.valid_sequence != 0 && self.parser.valid_sequence != valid;
        if self.stage == Stage::Begun && fresh && self.reconnect.is_none() {
            self.stage = Stage::Active;
            self.note("signon", "in the game");
        }
        if self.is_active() {
            // after "join" or "observe" the next map comes in the new role
            let server = self.parser.server.as_ref();
            self.options.spectator = server.is_some_and(|s| s.spectator);
        }
        Ok(())
    }

    /// Leaves the server.
    pub fn leave(mut self) {
        for _ in 0..3 {
            // it is not repeated: nobody will be here to do it
            let packet = self.chan.transmit(b"\x04drop\0");
            _ = self.socket.send(self.server, &packet);
        }
    }
}

#[cfg(test)]
mod tests;
