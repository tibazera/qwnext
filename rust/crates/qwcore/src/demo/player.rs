//! Headless playback of QWD/MVD and buffered live QTV.
use super::{
    DemoError,
    item_clock::ItemClock,
    mvd,
    qwd::{Kind, QwdReader, Record},
};
use crate::{
    client::script::StatusSearch,
    net::qtv_stream::QtvStream,
    proto::{
        Reader,
        info::pairs,
        protocol::SUPPORTED,
        svc::{Event, Parser},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
#[derive(Clone)]
enum Origin {
    Path(PathBuf),
    Qwd(Arc<[u8]>),
    Mvd(Arc<Vec<u8>>),
    Live,
}
enum Source {
    Qwd(QwdReader<Box<dyn Read + Send>>),
    Mvd(Arc<Vec<u8>>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerPrint {
    pub level: u8,
    pub text: String,
}
#[derive(Debug, Clone, PartialEq)]
pub struct DamageDone {
    pub at: [f32; 3],
    pub damage: i16,
    pub splash: bool,
    pub team: bool,
    pub when: f64,
}
pub struct DemoPlayer {
    origin: Origin,
    source: Source,
    loading: Option<thread::JoinHandle<Result<Vec<u8>, DemoError>>>,
    stream: Option<QtvStream>,
    pub parser: Parser,
    pub items: ItemClock,
    pub qtv_users: BTreeMap<i32, Vec<u8>>,
    pub weapon_stats: [[[i32; 2]; 8]; 32],
    pub damage_done: VecDeque<DamageDone>,
    pub damage_done_count: u64,
    pending: Option<Record>,
    start: Option<f32>,
    outgoing: i32,
    view: [f32; 3],
    clock: f64,
    position: usize,
    record_time: f64,
    sequence: i32,
    paused: bool,
    finished: bool,
    error: Option<DemoError>,
    marks: u64,
    serverdatas: u64,
    prints: Vec<ServerPrint>,
    printed: BTreeSet<String>,
    print_time: f64,
    buffer: f64,
    tail: usize,
    tail_time: f64,
    over: bool,
    filling: bool,
    qtv_match: bool,
    length: Option<f64>,
}
fn readable(raw: &[u8]) -> String {
    const LOW: &[u8] = b".____._______>..[]0123456789.<=>";
    raw.iter()
        .filter_map(|&c| {
            if c == 10 || c == 13 {
                return None;
            }
            let c = c & 127;
            if c < 32 {
                Some(char::from(LOW[usize::from(c)]))
            } else if c < 127 {
                Some(char::from(c))
            } else {
                None
            }
        })
        .collect()
}
fn print_line(level: u8, mut bytes: &[u8]) -> String {
    if level == 3 {
        if bytes.windows(7).any(|s| s == b"#inlay#") {
            return String::new();
        }
        if let Some(cr) = bytes.iter().rposition(|c| *c == b'\r')
            && bytes[cr..].iter().any(|c| !matches!(c, b'\r' | b'\n'))
        {
            bytes = &bytes[cr + 1..];
        }
        return readable(
            &bytes
                .iter()
                .copied()
                .filter(|c| !matches!(c, b'{' | b'}'))
                .collect::<Vec<_>>(),
        );
    }
    readable(bytes)
}
impl DemoPlayer {
    fn base(origin: Origin, source: Source, mvd: bool) -> Self {
        let mut offered = SUPPORTED;
        offered.fte |= crate::proto::protocol::FTE_CSQC;
        offered.mvd1 |= crate::proto::protocol::MVD_EZCSQC;
        if mvd {
            offered.fte2 |= 3;
            offered.mvd1 |= 0x22;
        }
        Self {
            origin,
            source,
            loading: None,
            stream: None,
            parser: Parser {
                offered,
                mvd,
                ..Parser::default()
            },
            items: ItemClock::default(),
            qtv_users: BTreeMap::new(),
            weapon_stats: [[[0; 2]; 8]; 32],
            damage_done: VecDeque::new(),
            damage_done_count: 0,
            pending: None,
            start: None,
            outgoing: 0,
            view: [0.0; 3],
            clock: 0.0,
            position: 0,
            record_time: 0.0,
            sequence: 0,
            paused: false,
            finished: false,
            error: None,
            marks: 0,
            serverdatas: 0,
            prints: Vec::new(),
            printed: BTreeSet::new(),
            print_time: -1.0,
            buffer: 1.0,
            tail: 0,
            tail_time: 0.0,
            over: false,
            filling: true,
            qtv_match: false,
            length: None,
        }
    }
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DemoError> {
        let path = path.as_ref().to_owned();
        let file = File::open(&path)?;
        let is_mvd = path
            .as_os_str()
            .as_encoded_bytes()
            .last_chunk::<4>()
            .is_some_and(|s| s.eq_ignore_ascii_case(b".mvd"));
        if is_mvd {
            let worker = thread::Builder::new()
                .name("qwnext-demo-load".into())
                .spawn(move || {
                    let mut bytes = Vec::new();
                    file.take((1 << 30) + 1).read_to_end(&mut bytes)?;
                    if bytes.len() > 1 << 30 {
                        return Err(DemoError::new("MVD file exceeds 1 GiB limit"));
                    }
                    Ok(mvd::gunzip(bytes))
                })?;
            let mut player =
                Self::base(Origin::Path(path), Source::Mvd(Arc::new(Vec::new())), true);
            player.loading = Some(worker);
            Ok(player)
        } else {
            Ok(Self::base(
                Origin::Path(path),
                Source::Qwd(QwdReader::new(Box::new(file))),
                false,
            ))
        }
    }
    pub fn from_qwd(bytes: Vec<u8>) -> Self {
        let bytes: Arc<[u8]> = bytes.into();
        Self::base(
            Origin::Qwd(Arc::clone(&bytes)),
            Source::Qwd(QwdReader::new(Box::new(Cursor::new(bytes)))),
            false,
        )
    }
    pub fn from_mvd(bytes: Vec<u8>) -> Self {
        let bytes = Arc::new(mvd::gunzip(bytes));
        let origin = Origin::Mvd(Arc::clone(&bytes));
        Self::base(origin, Source::Mvd(bytes), true)
    }
    pub fn live(stream: QtvStream, buffer: f64) -> Result<Self, DemoError> {
        if !buffer.is_finite() || buffer < 0.0 {
            return Err(DemoError::new("invalid QTV buffer duration"));
        }
        let mut player = Self::base(Origin::Live, Source::Mvd(Arc::new(Vec::new())), true);
        player.stream = Some(stream);
        player.buffer = buffer;
        Ok(player)
    }
    pub fn arriving(&self) -> bool {
        self.loading.as_ref().is_some_and(|h| !h.is_finished())
    }
    fn land(&mut self) -> Result<(), DemoError> {
        if let Some(worker) = self.loading.take() {
            let bytes = worker
                .join()
                .map_err(|_| DemoError::new("demo loader stopped"))??;
            self.source = Source::Mvd(Arc::new(bytes));
        }
        Ok(())
    }
    pub fn time(&self) -> f64 {
        self.clock
    }
    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn set_paused(&mut self, value: bool) {
        self.paused = value;
    }
    pub fn finished(&self) -> bool {
        self.finished
    }
    pub fn error(&self) -> Option<&DemoError> {
        self.error.as_ref()
    }
    pub fn marks(&self) -> u64 {
        self.marks
    }
    pub fn serverdata_count(&self) -> u64 {
        self.serverdatas
    }
    pub fn is_live(&self) -> bool {
        self.stream.is_some()
    }
    pub fn ahead(&self) -> f64 {
        self.tail_time - self.clock
    }
    pub fn tell(&self, command: &[u8]) {
        if let Some(stream) = &self.stream {
            stream.tell(command);
        }
    }
    pub fn take_prints(&mut self) -> Vec<ServerPrint> {
        std::mem::take(&mut self.prints)
    }
    pub fn watch(&mut self, slot: Option<usize>) -> Result<(), DemoError> {
        Ok(self.parser.watch(slot)?)
    }
    pub fn next_time(&self) -> f64 {
        match &self.source {
            Source::Mvd(data) => data.get(self.position).map_or(self.clock, |delta| {
                self.record_time + f64::from(*delta) * 0.001
            }),
            Source::Qwd(_) => self.pending.as_ref().map_or(self.clock, |r| {
                f64::from(r.time - self.start.unwrap_or(r.time))
            }),
        }
    }
    pub fn length(&mut self) -> Result<f64, DemoError> {
        if self.is_live() {
            return Ok(self.tail_time);
        }
        if let Some(length) = self.length {
            return Ok(length);
        }
        self.land()?;
        let mut length = 0.0;
        match &self.source {
            Source::Mvd(data) => {
                let mut at = 0;
                while let Some(record) = mvd::probe(data, at)? {
                    length += f64::from(record.delta_ms) * 0.001;
                    at = record.end;
                }
            }
            Source::Qwd(_) => {
                let input: Box<dyn Read + Send> = match &self.origin {
                    Origin::Path(p) => Box::new(File::open(p)?),
                    Origin::Qwd(bytes) => Box::new(Cursor::new(Arc::clone(bytes))),
                    _ => return Err(DemoError::new("missing QWD origin")),
                };
                let mut reader = QwdReader::new(input);
                let mut first = None;
                while let Some(record) = reader.next_record()? {
                    let start = *first.get_or_insert(record.time);
                    length = f64::from(record.time - start);
                }
            }
        }
        self.length = Some(length);
        Ok(length)
    }
    pub fn seek(&mut self, time: f64) -> Result<(), DemoError> {
        if !time.is_finite() || time < 0.0 {
            return Err(DemoError::new("invalid demo seek time"));
        }
        let mut fresh = match &self.origin {
            Origin::Path(p) => Self::open(p)?,
            Origin::Qwd(b) => Self::from_qwd(b.to_vec()),
            Origin::Mvd(b) => {
                Self::base(Origin::Mvd(Arc::clone(b)), Source::Mvd(Arc::clone(b)), true)
            }
            Origin::Live => return Err(DemoError::new("cannot seek a live QTV stream")),
        };
        fresh.watch(self.parser.watched)?;
        fresh.advance(time)?;
        fresh.paused = self.paused;
        *self = fresh;
        Ok(())
    }
    pub fn seek_status(
        &mut self,
        search: &StatusSearch,
        until: f64,
        cancel: &AtomicBool,
    ) -> Result<bool, DemoError> {
        if self.is_live() || !until.is_finite() || until < self.clock {
            return Err(DemoError::new("invalid status search range"));
        }
        let paused = self.paused;
        self.paused = false;
        let result = (|| {
            self.advance(0.0)?;
            while self.clock <= until && !cancel.load(Ordering::Relaxed) {
                if self.parser.incoming_sequence != 0 && search.holds(&self.parser.stats) {
                    return Ok(true);
                }
                if self.finished || self.clock >= until {
                    return Ok(false);
                }
                let dt = (self.next_time() - self.clock)
                    .max(0.0)
                    .min(until - self.clock);
                self.advance(dt)?;
            }
            Ok(false)
        })();
        self.paused = paused;
        result
    }
    pub fn advance(&mut self, dt: f64) -> Result<(), DemoError> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        if self.finished {
            return Ok(());
        }
        let result = self.advance_inner(dt);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        result
    }
    fn advance_inner(&mut self, dt: f64) -> Result<(), DemoError> {
        if self.parser.watched.is_some_and(|slot| slot >= 32) {
            return Err(DemoError::new("invalid watched player"));
        }
        if !dt.is_finite() || dt < 0.0 || !(self.clock + dt).is_finite() {
            return Err(DemoError::new("invalid demo clock step"));
        }
        self.land()?;
        if self.stream.is_some() {
            self.hear(dt)?;
            return self.advance_mvd();
        }
        if !self.paused {
            self.clock += dt;
        }
        if matches!(self.source, Source::Mvd(_)) {
            return self.advance_mvd();
        }
        loop {
            if self.pending.is_none() {
                let Source::Qwd(reader) = &mut self.source else {
                    break;
                };
                let Some(record) = reader.next_record()? else {
                    self.finished = true;
                    break;
                };
                self.start.get_or_insert(record.time);
                self.pending = Some(record);
            }
            let Some(record) = self.pending.as_ref() else {
                break;
            };
            if f64::from(record.time - self.start.unwrap_or(record.time)) > self.clock {
                break;
            }
            if let Some(record) = self.pending.take() {
                self.feed(record)?;
            }
            if self.finished {
                break;
            }
        }
        Ok(())
    }
    fn feed(&mut self, record: Record) -> Result<(), DemoError> {
        match record.kind {
            Kind::Command { view, .. } => {
                self.outgoing = self.outgoing.wrapping_add(1);
                self.view = view;
            }
            Kind::Set { outgoing, .. } => self.outgoing = outgoing,
            Kind::Packet(bytes) => {
                if bytes.len() < 8 {
                    return Ok(());
                }
                let sequence = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                if sequence == -1 {
                    if bytes.get(4) == Some(&2) {
                        self.finished = true;
                    }
                    return Ok(());
                }
                self.parser.now = f64::from(record.time - self.start.unwrap_or(record.time));
                self.parser.incoming_sequence = sequence & 0x7fffffff;
                self.parser.outgoing_sequence = self.outgoing;
                self.payload(&bytes[8..])?;
                if let Some(server) = &self.parser.server
                    && !server.spectator
                {
                    let player = self
                        .parser
                        .players
                        .get_mut(usize::from(server.player))
                        .ok_or_else(|| DemoError::new("invalid demo player slot"))?;
                    player.angles = self.view;
                }
            }
        }
        Ok(())
    }
    fn payload(&mut self, bytes: &[u8]) -> Result<(), DemoError> {
        let mut reader = Reader::new(bytes);
        while !reader.eof() && !self.finished {
            let before = reader.position();
            let mut events = Vec::new();
            self.parser
                .parse_one(&mut reader, |event| events.push(event))?;
            for event in events {
                self.event(event);
            }
            if reader.position() <= before {
                return Err(DemoError::new("demo decoder made no progress"));
            }
        }
        Ok(())
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::ServerData(_) => {
                self.serverdatas += 1;
                self.items.clear();
                self.weapon_stats = [[[0; 2]; 8]; 32];
            }
            Event::Disconnect(_) => self.finished = true,
            Event::Print { level, text } => {
                let text = print_line(level, &text);
                if self.record_time != self.print_time {
                    self.printed.clear();
                }
                self.print_time = self.record_time;
                if text.is_empty() || self.prints.len() >= 256 {
                    return;
                }
                if self.parser.mvd && !self.printed.insert(text.clone()) {
                    return;
                }
                self.prints.push(ServerPrint { level, text });
            }
            Event::Stufftext { text, .. } => self.stufftext(&text),
            _ => {}
        }
    }
    fn stufftext(&mut self, text: &[u8]) {
        if let Some(info) = text.strip_prefix(b"fullserverinfo ") {
            let end = info
                .iter()
                .rposition(|c| !matches!(c, b'\r' | b'\n'))
                .map_or(0, |i| i + 1);
            self.parser.set_serverinfo(&info[..end]);
        } else if text.starts_with(b"//demomark") {
            self.marks += 1;
        } else if text.starts_with(b"//ktx ") {
            self.items.read(text, &self.parser, self.parser.now);
        } else if text.starts_with(b"//wps ") {
            self.weapon_stats_line(text);
        } else if text.starts_with(b"//qul ") {
            self.qtv_user_line(text);
        }
    }
    fn weapon_stats_line(&mut self, text: &[u8]) {
        let Ok(line) = std::str::from_utf8(text) else {
            return;
        };
        let words: Vec<_> = line.split_ascii_whitespace().collect();
        if words.len() < 5 {
            return;
        }
        let (Ok(slot), Ok(attacks), Ok(hits)) = (
            words[1].parse::<usize>(),
            words[3].parse::<i32>(),
            words[4].parse::<i32>(),
        ) else {
            return;
        };
        if slot < 32
            && let Some(weapon) = ["axe", "sg", "ssg", "ng", "sng", "gl", "rl", "lg"]
                .iter()
                .position(|s| *s == words[2])
        {
            self.weapon_stats[slot][weapon] = [attacks, hits];
        }
    }
    fn qtv_user_line(&mut self, text: &[u8]) {
        let mut at = 6;
        let mut integers = Vec::new();
        for _ in 0..2 {
            while text.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            let start = at;
            while text.get(at).is_some_and(|c| !c.is_ascii_whitespace()) {
                at += 1;
            }
            let Some(value) = text
                .get(start..at)
                .and_then(|s| std::str::from_utf8(s).ok())
                .and_then(|s| s.parse::<i32>().ok())
            else {
                return;
            };
            integers.push(value);
        }
        let action = integers[0];
        let id = integers[1];
        if !(1..=4).contains(&action) {
            return;
        }
        if action == 3 {
            self.qtv_users.remove(&id);
            return;
        }
        while text.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        let Some(rest) = text.get(at..) else {
            return;
        };
        let mut name = &rest[..rest.len().min(64)];
        if name.first() == Some(&b'"') {
            name = &name[1..];
            name = &name[..name.iter().position(|c| *c == b'"').unwrap_or(name.len())];
        }
        while name.last().is_some_and(|c| matches!(c, b'\r' | b'\n')) {
            name = &name[..name.len() - 1];
        }
        if !name.is_empty() && (self.qtv_users.len() < 256 || self.qtv_users.contains_key(&id)) {
            self.qtv_users.insert(id, crate::proto::plain_name(name));
        }
    }
    fn hear(&mut self, dt: f64) -> Result<(), DemoError> {
        let Source::Mvd(data) = &mut self.source else {
            return Err(DemoError::new("QTV requires MVD source"));
        };
        let data = Arc::make_mut(data);
        if self.position > 1024 * 1024 {
            data.drain(..self.position);
            self.tail = self
                .tail
                .checked_sub(self.position)
                .ok_or_else(|| DemoError::new("QTV tail offset"))?;
            self.position = 0;
        }
        let Some(stream) = &self.stream else {
            return Ok(());
        };
        self.over = stream.over();
        stream.take(data);
        while let Some(record) = mvd::probe(data, self.tail)? {
            self.tail_time += f64::from(record.delta_ms) * 0.001;
            self.tail = record.end;
        }
        if self.over && !stream.error().is_empty() && self.position >= self.tail {
            return Err(DemoError::new(stream.error()));
        }
        if self.paused || (self.filling && self.ahead() < self.buffer && !self.over) {
            return Ok(());
        }
        self.filling = false;
        let off = self.ahead() - self.buffer;
        self.clock += dt
            * if self.over {
                1.0
            } else if off > 5.0 {
                4.0
            } else {
                1.0 + (off * 0.1).clamp(-0.05, 0.05)
            };
        if self.clock >= self.tail_time {
            self.clock = self.tail_time;
            self.filling = !self.over;
        }
        Ok(())
    }
    fn advance_mvd(&mut self) -> Result<(), DemoError> {
        loop {
            if self.stream.is_some() && self.position >= self.tail {
                self.finished = self.over;
                return Ok(());
            }
            let Source::Mvd(data) = &self.source else {
                return Err(DemoError::new("missing MVD source"));
            };
            let Some(delta) = data.get(self.position) else {
                self.finished = true;
                return Ok(());
            };
            let time = self.record_time + f64::from(*delta) * 0.001;
            if time > self.clock {
                return Ok(());
            }
            let Some(record) = mvd::probe(data, self.position)? else {
                self.finished = true;
                return Ok(());
            };
            if time != self.record_time || self.sequence == 0 {
                self.sequence = self
                    .sequence
                    .checked_add(1)
                    .ok_or_else(|| DemoError::new("demo sequence overflow"))?;
            }
            self.record_time = time;
            self.position = record.end;
            if record.kind == 2 {
                continue;
            }
            let bytes = data[record.payload].to_vec();
            self.parser.now = time;
            if record.kind == 3 && record.recipients == 0 {
                self.hidden(&bytes);
                continue;
            }
            if bytes.is_empty() {
                continue;
            }
            self.parser.for_others = matches!(record.kind, 3 | 4)
                && self
                    .parser
                    .watched
                    .is_some_and(|eye| record.recipients & (1_u32 << eye) == 0);
            self.parser.stats_of = if record.kind == 5 {
                Some(record.who)
            } else {
                None
            };
            self.parser.incoming_sequence = self.sequence;
            self.parser.outgoing_sequence = self.sequence;
            self.payload(&bytes)?;
            if self.stream.is_some() {
                let status = self
                    .parser
                    .serverinfo
                    .get(b"status".as_slice())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if status.ends_with(b"min left")
                    || status.ends_with(b"sec left")
                    || status == b"overtime"
                {
                    self.qtv_match = true;
                }
                if self.parser.intermission.is_some() || (self.qtv_match && status == b"standby") {
                    self.finished = true;
                }
            }
            if self.finished {
                return Ok(());
            }
        }
    }
    fn hidden(&mut self, bytes: &[u8]) {
        let mut r = Reader::new(bytes);
        while let Ok(length) = r.s32() {
            let Ok(kind) = r.u16() else {
                return;
            };
            let Ok(length) = usize::try_from(length) else {
                return;
            };
            let Ok(payload) = r.take(length) else {
                return;
            };
            if kind != 7 || length != 8 {
                continue;
            }
            let mut data = Reader::new(payload);
            let Ok(flags) = data.u16() else {
                return;
            };
            let Ok(by) = data.u16() else {
                return;
            };
            let Ok(to) = data.u16() else {
                return;
            };
            let Ok(damage) = data.s16() else {
                return;
            };
            if damage <= 0
                || self.parser.watched.map(|i| i + 1) != Some(usize::from(by))
                || by == to
                || !(1..=32).contains(&to)
            {
                continue;
            }
            let ours = self
                .parser
                .watched
                .and_then(|i| pairs(&self.parser.userinfo[i].info).remove(b"team".as_slice()))
                .unwrap_or_default();
            let other = pairs(&self.parser.userinfo[usize::from(to) - 1].info)
                .remove(b"team".as_slice())
                .unwrap_or_default();
            let teamplay = self
                .parser
                .serverinfo
                .get(b"teamplay".as_slice())
                .is_some_and(|v| {
                    let mut digits = v
                        .iter()
                        .copied()
                        .skip_while(u8::is_ascii_whitespace)
                        .peekable();
                    if matches!(digits.peek(), Some(b'+' | b'-')) {
                        digits.next();
                    }
                    digits.take_while(u8::is_ascii_digit).any(|c| c != b'0')
                });
            self.damage_done.push_back(DamageDone {
                at: self.parser.players[usize::from(to) - 1].origin,
                damage,
                splash: flags & 0x8000 != 0,
                team: teamplay && !ours.is_empty() && ours == other,
                when: self.parser.now,
            });
            if self.damage_done.len() > 15 {
                self.damage_done.pop_front();
            }
            self.damage_done_count += 1;
        }
    }
}

pub fn demo_moments(
    path: impl AsRef<Path>,
    stop: &AtomicBool,
) -> Result<super::moments::Moments, DemoError> {
    use super::moments::{MomentFinder, read_obituary};
    use crate::client::script::plain_text;
    let mut demo = DemoPlayer::open(path)?;
    let mut finder = MomentFinder::default();
    let mut marks = 0;
    while !stop.load(Ordering::Relaxed) && !demo.finished() {
        demo.advance(0.25)?;
        let names: Vec<_> = demo
            .parser
            .userinfo
            .iter()
            .map(|p| {
                readable(&crate::proto::plain_name(
                    &pairs(&p.info)
                        .remove(b"name".as_slice())
                        .unwrap_or_default(),
                ))
            })
            .collect();
        for line in demo.take_prints() {
            if line.level != 3
                && let Some(death) = read_obituary(&plain_text(&line.text), &names)
            {
                finder.death(demo.time(), death);
            }
        }
        let newest = demo
            .parser
            .players
            .iter()
            .map(|p| p.sequence)
            .max()
            .unwrap_or(0);
        for (i, name) in names.iter().enumerate() {
            if name.is_empty() {
                continue;
            }
            if !demo.parser.mvd
                && demo
                    .parser
                    .server
                    .as_ref()
                    .is_none_or(|s| s.spectator || usize::from(s.player) != i)
            {
                continue;
            }
            let stats = if demo.parser.mvd {
                demo.parser.player_stats[i]
            } else {
                demo.parser.stats
            };
            finder.powerups(demo.time(), name, if stats[0] > 0 { stats[15] } else { 0 });
            finder.items(demo.time(), name, stats[0], stats[4], stats[15]);
            let spectator = demo.parser.userinfo[i]
                .info
                .windows(b"\\*spectator\\1".len())
                .any(|s| s == b"\\*spectator\\1");
            if stats[0] > 0
                && newest != 0
                && demo.parser.players[i].sequence == newest
                && !spectator
            {
                finder.place(name, demo.parser.players[i].origin);
            }
        }
        while marks < demo.marks() {
            finder.mark(demo.time());
            marks += 1;
        }
    }
    Ok(if stop.load(Ordering::Relaxed) {
        super::moments::Moments::default()
    } else {
        finder.finish()
    })
}
