//! Recorded games: plays a `.qwd` (what one client received) or an `.mvd` (what the server recorded, with everybody in
//! it), packed by gzip or not, into the same [`Parser`] that a live session fills. See `docs/modulos/demo.md`.

mod gzip;
pub mod items;
mod live;
pub mod moments;
pub mod qwd;
mod stuff;

use std::collections::HashSet;
use std::fmt;
use std::io::{self, Write};
use std::path::Path;

pub use stuff::StuffFilter;

use crate::client::live::Print;
use crate::client::scene::newest_players;
use crate::client::script::from_bytes;
use crate::net::qtv;
use crate::proto::consts::{Extensions, FTE_CSQC, MVD_EZCSQC, svc};
use crate::proto::info;
use crate::proto::msg::Reader;
use crate::proto::svc::{self as messages, Host, Parser};
use crate::proto::text::{print_line, readable};
use items::ItemClock;
use live::Live;
use qwd::{Layout, Record};

/// The largest message of a record.
const MAX_MESSAGE: usize = 65536;
/// Prints kept for whoever takes them.
const MAX_PRINTS: usize = 256;
/// The largest demo that is opened, unpacked.
const MAX_FILE: u64 = 1 << 30;

#[derive(Debug)]
pub enum Error {
    File(io::Error),
    TooLarge(u64),
    /// Neither `.qwd` nor `.mvd`, with or without `.gz`.
    UnknownFormat(String),
    /// It begins as a gzip file, and does not unpack.
    Gzip,
    /// Nothing in it can be played.
    Empty,
    /// A record that no recorder writes.
    Record {
        what: &'static str,
        at: usize,
    },
    /// A message refused by the parser, and the second it was at.
    Message {
        time: f64,
        why: messages::Error,
    },
    /// Of a QTV: its bytes are no records.
    NotAGame,
    /// Why nothing more comes from the QTV.
    Qtv(qtv::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::File(e) => write!(f, "cannot read the demo: {e}"),
            Error::TooLarge(size) => write!(f, "a demo of {size} bytes is too large"),
            Error::UnknownFormat(name) => write!(f, "{name} is not a .qwd or .mvd demo"),
            Error::Gzip => f.write_str("the demo is a damaged gzip file"),
            Error::Empty => f.write_str("the demo is empty"),
            Error::Record { what, at } => write!(f, "damaged demo: {what} at byte {at}"),
            Error::Message { time, why } => write!(f, "damaged demo at {time:.3} s: {why}"),
            Error::NotAGame => f.write_str("the QTV sent something that is not a game"),
            Error::Qtv(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::File(e) => Some(e),
            Error::Message { why, .. } => Some(why),
            Error::Qtv(why) => Some(why),
            _ => None,
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Qwd,
    Mvd,
}

impl Format {
    /// By the name of the file.
    pub fn of(name: &str) -> Option<Format> {
        let name = name.to_ascii_lowercase();
        let name = name.strip_suffix(".gz").unwrap_or(&name);
        match name.rsplit_once('.')?.1 {
            "qwd" => Some(Format::Qwd),
            "mvd" => Some(Format::Mvd),
            _ => None,
        }
    }
}

/// What the messages say besides the state of the parser.
#[derive(Default)]
struct Listener {
    mvd: bool,
    /// A game that goes on, of a QTV.
    live: bool,
    /// Of the record being read.
    time: f64,
    finished: bool,
    maps: u32,
    marks: u32,
    items: ItemClock,
    prints: Vec<Print>,
    /// Those of the moment `printed_at`.
    printed: HashSet<String>,
    printed_at: f64,
}

impl Host for Listener {
    /// Only what tells about the match: no command of a recording is ever run.
    fn stufftext(&mut self, parser: &mut Parser, text: &[u8]) {
        if let Some(mut info) = text.strip_prefix(b"fullserverinfo ") {
            while let [rest @ .., b'\r' | b'\n'] = info {
                info = rest;
            }
            parser.set_serverinfo(info);
        } else if text.starts_with(b"//demomark") {
            self.marks += 1;
        } else if text.starts_with(b"//qul ") {
            parser.read_qtv_user(text);
        } else if text.starts_with(b"//wps ") {
            parser.read_weapon_stats(text);
        } else if text.starts_with(b"//ktx ") {
            self.items.read(text, parser, parser.now);
        }
    }

    fn print(&mut self, _: &mut Parser, level: u8, text: &[u8]) {
        let mut raw = from_bytes(text);
        let mut text = print_line(level, text);
        if self.live
            && let Some(said) = qtv::chat(&text)
        {
            raw = qtv::chat(&raw).unwrap_or_else(|| said.clone());
            text = said;
        }
        if self.time != self.printed_at {
            self.printed.clear();
        }
        self.printed_at = self.time;
        if text.is_empty() || self.prints.len() >= MAX_PRINTS {
            return;
        }
        // an MVD keeps a copy of a team message for each player who got it
        if self.mvd && !self.printed.insert(text.clone()) {
            return;
        }
        self.prints.push(Print { level, text, raw });
    }

    fn serverdata(&mut self, _: &mut Parser) {
        self.maps += 1;
        self.items.clear();
    }

    fn disconnect(&mut self, _: &mut Parser, _: &[u8]) {
        // a QTV writes it at the end of each map, and goes on
        self.finished |= !self.live;
    }
}

/// Plays a demo from memory. The clock moves only by [`DemoPlayer::advance`] and [`DemoPlayer::seek`].
pub struct DemoPlayer {
    format: Format,
    data: Vec<u8>,
    live: Option<Live>,
    layout: Layout,
    duration: f64,
    parser: Box<Parser>,
    heard: Listener,
    clock: f64,
    speed: f64,
    paused: bool,
    seeks: u32,
    /// The next byte to read.
    at: usize,
    /// MVD: the time and the number of the last record read. A new number comes each time that the time moves.
    mvd_time: f64,
    mvd_sequence: i32,
    /// QWD: when the first record was written.
    start: Option<f32>,
    outgoing: i32,
    /// QWD: where the recorder looked. The server never sends a player their own angles.
    view: [f32; 3],
}

/// Other clients play with a client-side game, and record so. Without it their weapon and what flies are not predicted;
/// everything else is there.
const ONLY_IN_QWD: Extensions = Extensions {
    fte: FTE_CSQC,
    fte2: 0,
    mvd1: MVD_EZCSQC,
};

/// The extensions that MVDSV turns on in its recordings and that change nothing of what is read: `PEXT2_PRYDONCURSOR`,
/// `VOICECHAT`, `MVD_PEXT1_HIGHLAGTELEPORT` and `MVD_PEXT1_HIDDEN_MESSAGES`.
const ONLY_IN_MVD: Extensions = Extensions {
    fte: 0,
    fte2: 1 | 2,
    mvd1: 2 | 32,
};

fn new_parser(format: Format) -> Box<Parser> {
    let mut parser = Box::new(Parser::new());
    parser.mvd = format == Format::Mvd;
    let more = match format {
        Format::Mvd => ONLY_IN_MVD,
        Format::Qwd => ONLY_IN_QWD,
    };
    parser.announced.fte |= more.fte;
    parser.announced.fte2 |= more.fte2;
    parser.announced.mvd1 |= more.mvd1;
    parser
}

/// A record of an MVD.
struct MvdRecord<'a> {
    kind: u8,
    /// The players that it went to.
    to: u32,
    /// `dem_stats`, `dem_single`: the player that it is about.
    who: usize,
    message: &'a [u8],
    next: usize,
}

const DEM_SET: u8 = 2;
const DEM_MULTIPLE: u8 = 3;
const DEM_SINGLE: u8 = 4;
const DEM_STATS: u8 = 5;
/// From `dem_read` to `dem_all`.
const MVD_KINDS: std::ops::RangeInclusive<u8> = 1..=6;

/// The record at `at`, whose first byte is the milliseconds since the one before. `None` = the file is cut there, as one that
/// was still being written.
fn mvd_record(data: &[u8], at: usize) -> Result<Option<MvdRecord<'_>>> {
    let word = |at: usize| {
        let bytes = data.get(at..)?.first_chunk()?;
        Some(u32::from_le_bytes(*bytes))
    };
    let Some(&kind) = data.get(at + 1) else {
        return Ok(None);
    };
    let (kind, who) = (kind & 7, usize::from(kind >> 3));
    let mut next = at + 2;
    let mut to = u32::MAX;
    match kind {
        DEM_SET => {
            next += 8;
            return Ok((next <= data.len()).then_some(MvdRecord {
                kind,
                to,
                who,
                message: &[],
                next,
            }));
        }
        DEM_MULTIPLE => {
            let Some(mask) = word(next) else {
                return Ok(None);
            };
            to = mask;
            next += 4;
        }
        DEM_SINGLE => to = 1 << who,
        _ if MVD_KINDS.contains(&kind) => {}
        _ => {
            return Err(Error::Record {
                what: "a record of an unknown type",
                at,
            });
        }
    }
    let Some(size) = word(next) else {
        return Ok(None);
    };
    next += 4;
    let size = size as usize;
    if size > MAX_MESSAGE {
        return Err(Error::Record {
            what: "a message that is too long",
            at,
        });
    }
    let message = data.get(next..next + size);
    Ok(message.map(|message| MvdRecord {
        kind,
        to,
        who,
        message,
        next: next + size,
    }))
}

/// Seconds, as far as the records can be read.
fn duration_of(format: Format, data: &[u8], layout: Layout) -> f64 {
    let (mut at, mut time) = (0, 0.0);
    match format {
        Format::Mvd => {
            while let Ok(Some(record)) = mvd_record(data, at) {
                time += f64::from(data[at]) * 0.001;
                at = record.next;
            }
        }
        Format::Qwd => {
            let mut start = None;
            while let Ok(Some((record, next))) = qwd::read(data, at, layout) {
                time = f64::from(record.time - *start.get_or_insert(record.time));
                at = next;
            }
        }
    }
    if time.is_finite() { time.max(0.0) } else { 0.0 }
}

impl DemoPlayer {
    /// `name` tells the format. Takes some tens of ms for a large demo: a window calls it from another thread.
    pub fn open(name: &str, file: Vec<u8>) -> Result<DemoPlayer> {
        let format = Format::of(name).ok_or_else(|| Error::UnknownFormat(name.to_owned()))?;
        let data = gzip::unpack(file, MAX_FILE).ok_or(Error::Gzip)?;
        if data.is_empty() {
            return Err(Error::Empty);
        }
        let layout = match format {
            Format::Qwd => qwd::layout_of(&data),
            Format::Mvd => Layout::Usual,
        };
        Ok(DemoPlayer::new(format, data, layout))
    }

    fn new(format: Format, data: Vec<u8>, layout: Layout) -> DemoPlayer {
        let mut player = DemoPlayer {
            format,
            duration: duration_of(format, &data, layout),
            layout,
            data,
            live: None,
            parser: new_parser(format),
            heard: Listener::default(),
            clock: 0.0,
            speed: 1.0,
            paused: false,
            seeks: 0,
            at: 0,
            mvd_time: 0.0,
            mvd_sequence: 0,
            start: None,
            outgoing: 0,
            view: [0.0; 3],
        };
        player.rewind();
        player
    }

    pub fn open_file(path: &Path) -> Result<DemoPlayer> {
        let size = std::fs::metadata(path).map_err(Error::File)?.len();
        if size > MAX_FILE {
            return Err(Error::TooLarge(size));
        }
        let file = std::fs::read(path).map_err(Error::File)?;
        DemoPlayer::open(&path.to_string_lossy(), file)
    }

    /// Back to the start. The player watched stays.
    fn rewind(&mut self) {
        let watched = self.parser.watched();
        self.parser = new_parser(self.format);
        self.parser.watch(watched);
        self.heard = Listener {
            live: self.live.is_some(),
            mvd: self.format == Format::Mvd,
            printed_at: -1.0,
            ..Default::default()
        };
        self.clock = 0.0;
        self.at = 0;
        self.mvd_time = 0.0;
        self.mvd_sequence = 0;
        self.start = None;
        self.outgoing = 0;
        self.view = [0.0; 3];
    }

    /// Moves the clock by `dt` seconds times the speed, unless it is paused, and reads what is due. After an error there is
    /// nothing more to play; [`DemoPlayer::seek`] still goes back.
    pub fn advance(&mut self, dt: f64) -> Result<()> {
        if self.heard.finished {
            return Ok(());
        }
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if self.live.is_some() {
            let played = self.advance_live(dt);
            self.heard.finished |= played.is_err();
            return played;
        }
        if !self.paused {
            self.clock += dt * self.speed;
        }
        self.read_due()
    }

    /// To a second of the demo, paused or not. Back means again from the start, some tens of ms per million bytes. What
    /// happened on the way is not shown: no prints, and whoever follows the counts of the parser (sounds, effects)
    /// takes them anew when [`DemoPlayer::seeks`] changes.
    pub fn seek(&mut self, to: f64) -> Result<()> {
        if self.live.is_some() {
            return Ok(()); // what was played is gone
        }
        let to = if to.is_finite() { to } else { 0.0 };
        let to = to.clamp(0.0, self.duration);
        self.seeks += 1;
        if to < self.clock {
            self.rewind();
        }
        self.clock = to;
        let read = if self.heard.finished {
            Ok(())
        } else {
            self.read_due()
        };
        self.heard.prints.clear();
        read
    }

    fn read_due(&mut self) -> Result<()> {
        let read = match self.format {
            Format::Mvd => self.read_mvd(),
            Format::Qwd => self.read_qwd(),
        };
        self.heard.finished |= read.is_err();
        read
    }

    fn read_mvd(&mut self) -> Result<()> {
        while !self.heard.finished {
            if self.live.is_some() && self.at >= self.end() {
                return Ok(());
            }
            let Some(&wait) = self.data.get(self.at) else {
                self.heard.finished = true;
                return Ok(());
            };
            let time = self.mvd_time + f64::from(wait) * 0.001;
            if time > self.clock {
                return Ok(());
            }
            let Some(record) = mvd_record(&self.data, self.at)? else {
                self.heard.finished = true;
                return Ok(());
            };
            if time != self.mvd_time || self.mvd_sequence == 0 {
                self.mvd_sequence += 1;
            }
            self.mvd_time = time;
            self.at = record.next;
            if record.kind == DEM_SET {
                continue;
            }
            let p = &mut self.parser;
            p.now = time;
            if record.to == 0 {
                p.read_hidden(record.message);
                continue;
            }
            if record.message.is_empty() {
                continue;
            }
            self.heard.time = time;
            // a message for some is not shown to who watches another (CL_ReadDemoMessage)
            let directed = matches!(record.kind, DEM_SINGLE | DEM_MULTIPLE);
            let eye = p.watched().filter(|_| directed);
            p.for_others = eye.is_some_and(|eye| record.to >> eye & 1 == 0);
            p.stats_of = (record.kind == DEM_STATS).then_some(record.who);
            let n = self.mvd_sequence;
            p.parse(&mut Reader::new(record.message), n, n, &mut self.heard)
                .map_err(|why| Error::Message { time, why })?;
        }
        Ok(())
    }

    fn read_qwd(&mut self) -> Result<()> {
        while !self.heard.finished {
            let Some((record, next)) = qwd::read(&self.data, self.at, self.layout)? else {
                self.heard.finished = true;
                return Ok(());
            };
            let start = *self.start.get_or_insert(record.time);
            let time = f64::from(record.time - start);
            if time > self.clock {
                return Ok(());
            }
            self.at = next;
            let packet = match record.what {
                Record::Command { view, .. } => {
                    self.outgoing = self.outgoing.wrapping_add(1);
                    self.view = view;
                    continue;
                }
                Record::Set { outgoing, .. } => {
                    self.outgoing = outgoing;
                    continue;
                }
                Record::Packet(packet) => packet,
            };
            let Some((header, message)) = packet.split_first_chunk::<8>() else {
                continue;
            };
            let [a, b, c, d, ..] = *header;
            let sequence = i32::from_le_bytes([a, b, c, d]);
            if sequence == -1 {
                // out of band: how the end of the demo is written
                self.heard.finished |= header[4] == svc::DISCONNECT;
                continue;
            }
            let p = &mut self.parser;
            p.now = time;
            let sequence = sequence & i32::MAX;
            p.parse(
                &mut Reader::new(message),
                sequence,
                self.outgoing,
                &mut self.heard,
            )
            .map_err(|why| Error::Message { time, why })?;
            if !p.spectator {
                p.player_states[p.playernum].viewangles = self.view;
            }
        }
        Ok(())
    }

    pub fn parser(&self) -> &Parser {
        &self.parser
    }

    /// A map and a frame of the game are here. The players are enough: some recordings begin with changes to entities that they
    /// do not hold.
    pub fn is_active(&self) -> bool {
        let p = &self.parser;
        p.models.len() > 1 && (p.valid_sequence != 0 || p.rd_valid || newest_players(p) != 0)
    }

    /// The clock of [`Parser::now`], for what is drawn at this moment.
    pub fn now(&self) -> f64 {
        self.clock.max(self.parser.now)
    }

    /// Seconds since the start.
    pub fn time(&self) -> f64 {
        self.clock
    }

    /// Seconds of the whole demo.
    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// The end of the file, or of the game in it. [`DemoPlayer::seek`] goes back from there.
    pub fn is_finished(&self) -> bool {
        self.heard.finished
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn pause(&mut self, on: bool) {
        self.paused = on;
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// 1 = as it was; from 0.1 to 16.
    pub fn set_speed(&mut self, speed: f64) {
        if speed.is_finite() && self.live.is_none() {
            self.speed = speed.clamp(0.1, 16.0);
        }
    }

    /// Whose stats [`Parser::stats`] shows, in an MVD, and whose messages are shown; `None` = everybody's. Say it on every
    /// frame, with the player that is looked through.
    pub fn watch(&mut self, slot: Option<usize>) {
        self.parser.watch(slot);
    }

    pub fn take_prints(&mut self) -> Vec<Print> {
        std::mem::take(&mut self.heard.prints)
    }

    /// The maps begun so far.
    pub fn maps(&self) -> u32 {
        self.heard.maps
    }

    /// The moments that somebody marked in the recording (`demomark` of KTX), so far.
    pub fn marks(&self) -> u32 {
        self.heard.marks
    }

    /// When the items come back, by the clock of [`DemoPlayer::now`].
    pub fn items(&self) -> &ItemClock {
        &self.heard.items
    }

    /// Goes up with each [`DemoPlayer::seek`].
    pub fn seeks(&self) -> u32 {
        self.seeks
    }

    /// The map being played, as `dm4`; empty before the lists came.
    pub fn map_name(&self) -> String {
        let file = self.parser.models.get(1).map(|m| readable(m));
        let file = file.unwrap_or_default();
        let name = file.strip_prefix("maps/").unwrap_or(&file);
        name.strip_suffix(".bsp").unwrap_or(name).to_owned()
    }

    /// Who plays, by slot, without the spectators.
    pub fn players(&self) -> Vec<(usize, String)> {
        let all = self.parser.players.iter().enumerate();
        all.filter(|(_, p)| !p.userinfo.is_empty())
            .filter(|(_, p)| info::get(&p.userinfo, b"*spectator").is_empty())
            .map(|(slot, p)| (slot, readable(info::get(&p.userinfo, b"name"))))
            .collect()
    }
}

/// Plays a demo to its end without a window and writes what there is in it, with a line every `every` seconds.
pub fn report(player: &mut DemoPlayer, every: f64, out: &mut dyn Write) -> io::Result<Result<()>> {
    let every = if every > 0.1 { every } else { 0.1 };
    let mut maps = 0;
    let mut result = Ok(());
    player.pause(false);
    player.set_speed(1.0);
    while result.is_ok() && !player.is_finished() {
        result = player.advance(every);
        for print in player.take_prints() {
            writeln!(
                out,
                "{:9.3} print {} {}",
                player.time(),
                print.level,
                print.text
            )?;
        }
        if player.maps() != maps && player.is_active() {
            maps = player.maps();
            let level = readable(&player.parser().levelname);
            writeln!(
                out,
                "{:9.3} map {} ({level})",
                player.time(),
                player.map_name()
            )?;
        }
        let p = player.parser();
        writeln!(
            out,
            "{:9.3} packet {}, {} players, health {}, armor {}",
            player.time(),
            p.last_sequence,
            player.players().len(),
            p.stats[0],
            p.stats[4]
        )?;
    }
    writeln!(
        out,
        "{:?}, {:.3} s, {} maps, ends in {}, {} marks",
        player.format(),
        player.duration(),
        player.maps(),
        player.map_name(),
        player.marks()
    )?;
    for (slot, name) in player.players() {
        let frags = player.parser().players[slot].frags;
        writeln!(out, "  {frags:4} {name}")?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
