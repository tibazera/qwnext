//! Records what the session receives into a `.qwd`, as `record` and `stop` of ezQuake, from any moment of the game.

use std::fs::File;
use std::io::{self, BufWriter};
use std::path::Path;

use crate::demo::StuffFilter;
use crate::demo::qwd::{QwdWriter, Record};
use crate::proto::consts::{Usercmd, svc};
use crate::proto::msg::Writer;
use crate::proto::svc::Parser;

/// The size of a message that a packet of the server has room for.
const ROOM: usize = 1200;

struct Output {
    out: QwdWriter<BufWriter<File>>,
    /// The start of the map is in it; what comes goes after that.
    started: bool,
}

/// The recording, and the start of this map: a server does not send it again, so it is kept for a recording that begins later.
#[derive(Default)]
pub(super) struct Recorder {
    file: Option<Output>,
    signon: Vec<Vec<u8>>,
    filter: StuffFilter,
}

fn sequence_of(packet: &[u8]) -> i32 {
    let first = packet.first_chunk().map_or(0, |b| i32::from_le_bytes(*b));
    first & i32::MAX
}

/// The packet without its downloads and `packet` commands: neither may happen again when it is played.
fn cleaned(filter: &mut StuffFilter, packet: &[u8], header: usize, p: &Parser) -> Vec<u8> {
    let mut edits: Vec<_> = p
        .downloads
        .iter()
        .map(|r| (r.clone(), Vec::new()))
        .collect();
    for (range, text) in &p.stuffs {
        let kept = filter.feed(text);
        if kept == *text {
            continue;
        }
        let mut with = Vec::new();
        if !kept.is_empty() {
            with.push(svc::STUFFTEXT);
            with.extend(kept);
            with.push(0);
        }
        edits.push((range.clone(), with));
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = Vec::with_capacity(packet.len());
    let mut at = 0;
    for (range, with) in edits {
        out.extend(packet.get(at..header + range.start).unwrap_or_default());
        out.extend(with);
        at = header + range.end;
    }
    out.extend(packet.get(at..).unwrap_or_default());
    out
}

/// What changed since the start of the map, as messages of a server.
fn changes(p: &Parser) -> Vec<Vec<u8>> {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for (key, value) in &p.serverinfo {
        let mut w = Writer::new();
        w.u8(svc::SERVERINFO);
        w.str(key);
        w.str(value);
        parts.push(w.buf);
    }
    for (slot, player) in (0..).zip(&p.players) {
        let mut w = Writer::new();
        w.raw(&[svc::UPDATEUSERINFO, slot]);
        w.i32(player.userid);
        w.str(&player.userinfo);
        if !player.userinfo.is_empty() {
            w.raw(&[svc::UPDATEFRAGS, slot]);
            w.i16(player.frags as i16);
            w.raw(&[svc::UPDATEPING, slot]);
            w.i16(player.ping as i16);
            w.raw(&[svc::UPDATEPL, slot, player.pl as u8]);
            w.raw(&[svc::UPDATEENTERTIME, slot]);
            w.f32((p.now - player.entered) as f32);
        }
        parts.push(w.buf);
    }
    for (index, value) in (0..).zip(p.stats) {
        let mut w = Writer::new();
        w.raw(&[svc::UPDATESTATLONG, index]);
        w.i32(value);
        parts.push(w.buf);
    }
    for (index, pattern) in (0..).zip(&p.lightstyles) {
        let mut w = Writer::new();
        w.raw(&[svc::LIGHTSTYLE, index]);
        w.str(pattern);
        parts.push(w.buf);
    }
    let mut w = Writer::new();
    w.u8(svc::MAXSPEED);
    w.f32(p.movevars[2]);
    w.u8(svc::ENTGRAVITY);
    w.f32(p.movevars[9]);
    w.raw(&[svc::SETPAUSE, p.paused.into()]);
    parts.push(w.buf);

    let mut packets: Vec<Vec<u8>> = Vec::new();
    for part in parts {
        match packets.last_mut() {
            Some(last) if last.len() + part.len() <= ROOM => last.extend(part),
            _ => packets.push(part),
        }
    }
    packets
}

impl Recorder {
    pub fn is_on(&self) -> bool {
        self.file.is_some()
    }

    /// `loading`: the start of the map is coming, and what of it is here goes in at once.
    pub fn begin(&mut self, path: &Path, time: f32, loading: bool) -> io::Result<()> {
        if self.is_on() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "already recording",
            ));
        }
        let mut out = QwdWriter::new(BufWriter::new(File::create(path)?));
        if loading {
            self.write_signon(&mut out, time);
        }
        self.file = Some(Output {
            out,
            started: loading,
        });
        Ok(())
    }

    /// Ends the file. Nothing was being recorded: `Ok` too.
    pub fn end(&mut self) -> io::Result<()> {
        self.file.take().map_or(Ok(()), |file| file.out.finish())
    }

    fn write_signon(&self, out: &mut QwdWriter<BufWriter<File>>, time: f32) {
        for packet in &self.signon {
            out.write(time, Record::Packet(packet));
        }
    }

    /// `svc_serverdata`: a demo starts at the packet that carries it.
    pub fn new_map(&mut self) {
        self.signon.clear();
        self.filter = StuffFilter::default();
        if let Some(file) = &mut self.file {
            file.started = true;
        }
    }

    /// A move of ours that leaves.
    pub fn command(&mut self, time: f32, msec: u8, command: &Usercmd) {
        if let Some(file) = self.file.as_mut().filter(|f| f.started) {
            let what = Record::Command {
                msec,
                command: *command,
                view: command.angles,
            };
            file.out.write(time, what);
        }
    }

    /// A packet that the parser took, whose message starts at `header`. `loading`: it is of the start of the map; `whole`: its
    /// entities need no packet from before. An error ends the recording, not the game.
    pub fn packet(
        &mut self,
        packet: &[u8],
        header: usize,
        p: &Parser,
        now: &Moment,
        loading: bool,
        whole: bool,
    ) -> io::Result<()> {
        if self.file.as_ref().is_some_and(|f| !f.started) && !loading && whole {
            self.catch_up(sequence_of(packet), p, now);
        }
        let started = self.file.as_ref().is_some_and(|f| f.started);
        if !started && !loading {
            return Ok(());
        }
        let kept = cleaned(&mut self.filter, packet, header, p);
        if self.is_on() && self.filter.overflow() {
            _ = self.end();
            return Err(io::Error::other("the server sent a command without an end"));
        }
        if let Some(file) = self.file.as_mut().filter(|f| f.started) {
            file.out.write(now.time, Record::Packet(&kept));
        }
        if loading {
            self.signon.push(kept);
        }
        Ok(())
    }

    /// Starts in the middle of a map: its start as it came, then what changed, in packets that take the numbers just before
    /// `sequence`. Too soon after the start there is no room for them, and the next packet tries again.
    fn catch_up(&mut self, sequence: i32, p: &Parser, now: &Moment) {
        let changes = changes(p);
        let first = sequence.saturating_sub(changes.len() as i32);
        let last = self.signon.iter().map(|s| sequence_of(s)).max();
        if last.is_none_or(|last| first <= last) {
            return;
        }
        let Some(mut file) = self.file.take() else {
            return;
        };
        self.write_signon(&mut file.out, now.time);
        let set = Record::Set {
            outgoing: now.outgoing,
            incoming: first - 1,
        };
        file.out.write(now.time, set);
        for (sequence, message) in (first..).zip(changes) {
            let mut w = Writer::new();
            w.i32(sequence);
            w.i32(now.acknowledged);
            w.raw(&message);
            file.out.write(now.time, Record::Packet(&w.buf));
        }
        file.started = true;
        self.file = Some(file);
        self.filter = StuffFilter::default();
    }
}

/// Where the session is when a packet comes.
pub(super) struct Moment {
    pub time: f32,
    pub outgoing: i32,
    pub acknowledged: i32,
}
