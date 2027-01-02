//! Incremental server-message decoder. Unimplemented opcodes fail explicitly.
use super::effects::{self, Sound, Temporary};
use super::entities::{Entity, Frame, Player, packet_entities};
use super::info::{self, PlayerInfo};
use super::protocol::{self, Extensions, MAX_CLIENTS};
use super::{ReadError, Reader};
use std::collections::BTreeMap;
use std::{error::Error, fmt};

#[derive(Debug, Clone, PartialEq)]
pub enum ProtocolError {
    Read(ReadError),
    Version(u32),
    UnannouncedExtensions,
    Player(u8),
    Unsupported(u8),
    Invalid(&'static str),
}
impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl Error for ProtocolError {}
impl From<ReadError> for ProtocolError {
    fn from(error: ReadError) -> Self {
        Self::Read(error)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServerData {
    pub extensions: Extensions,
    pub servercount: i32,
    pub gamedir: Vec<u8>,
    pub player: u8,
    pub spectator: bool,
    pub level: Vec<u8>,
    pub movevars: [f32; 10],
}
impl ServerData {
    pub fn read(r: &mut Reader<'_>, offered: Extensions, mvd: bool) -> Result<Self, ProtocolError> {
        let mut extensions = Extensions::default();
        loop {
            let version = u32::from_le_bytes(r.s32()?.to_le_bytes());
            match version {
                protocol::VERSION => break,
                protocol::FTE => extensions.fte = u32::from_le_bytes(r.s32()?.to_le_bytes()),
                protocol::FTE2 => extensions.fte2 = u32::from_le_bytes(r.s32()?.to_le_bytes()),
                protocol::MVD1 => extensions.mvd1 = u32::from_le_bytes(r.s32()?.to_le_bytes()),
                value => return Err(ProtocolError::Version(value)),
            }
        }
        if !extensions.is_subset_of(offered) {
            return Err(ProtocolError::UnannouncedExtensions);
        }
        let servercount = r.s32()?;
        let gamedir = r.string()?;
        let (player, spectator) = if mvd {
            r.f32()?;
            (31, true)
        } else {
            let slot = r.u8()?;
            (slot & 127, slot & 128 != 0)
        };
        if usize::from(player) >= MAX_CLIENTS {
            return Err(ProtocolError::Player(player));
        }
        let level = r.string()?;
        let mut movevars = [0.0; 10];
        for value in &mut movevars {
            *value = r.f32()?;
        }
        Ok(Self {
            extensions,
            servercount,
            gamedir,
            player,
            spectator,
            level,
            movevars,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Print {
        level: u8,
        text: Vec<u8>,
    },
    Stufftext {
        start: usize,
        end: usize,
        text: Vec<u8>,
    },
    Disconnect(Vec<u8>),
    ServerData(ServerData),
    ListDone {
        models: bool,
        next: usize,
    },
    Download(Download),
    Sound(Sound),
    StaticSound(Sound),
    Temporary(Temporary),
    MuzzleFlash(i32),
    Kick(bool),
    Bonus,
    LocalSound(&'static [u8]),
}

/// A CSQC host or predictor consumes its own bytecode-defined messages.
/// Unsized messages require a handler; without one the rest of the packet is discarded.
pub trait GameStream: std::any::Any {
    /// Exchange the live snapshot with the host before and after a callback.
    fn exchange(&mut self, _parser: &mut Parser) {}
    fn heard(&mut self, _sound: &Sound) -> bool {
        false
    }
    fn unload_on_map_change(&self) -> bool {
        false
    }
    fn set_float_coords(&mut self, _wide: bool) {}
    fn update_entity(&mut self, number: u16, r: &mut Reader<'_>) -> Result<bool, ProtocolError>;
    fn remove_entity(&mut self, number: u16);
    fn event(&mut self, r: &mut Reader<'_>) -> Result<bool, ProtocolError>;
    fn temporary(&mut self, _r: &mut Reader<'_>) -> Result<bool, ProtocolError> {
        Ok(false)
    }
    fn turned(&mut self, _angles: [f32; 3]) -> bool {
        false
    }
    fn own_beam(&mut self, _beam: &Temporary) -> bool {
        false
    }
    fn exploded(&mut self, _position: [f32; 3]) -> bool {
        false
    }
    fn setup(&mut self, _r: &mut Reader<'_>) -> Result<(), ProtocolError> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Download {
    Classic {
        size: i16,
        percent: u8,
        data: Vec<u8>,
    },
    Announcement {
        chunk: i32,
        total: i32,
        name: Vec<u8>,
    },
    Chunk {
        chunk: i32,
        data: Vec<u8>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct TeamInfo {
    pub when: f64,
    pub at: [f32; 3],
    pub health: i32,
    pub armor: i32,
    pub items: i32,
    pub counts: [i32; 4],
    pub nick: Vec<u8>,
}
pub struct Parser {
    pub beams: [effects::Beam; 32],
    pub muzzle_flash: [f64; MAX_CLIENTS],
    pub explosions: [([f32; 3], f64); 16],
    pub temp_events: std::collections::VecDeque<effects::TempEvent>,
    pub temp_event_count: u64,
    pub team_info: [Option<TeamInfo>; MAX_CLIENTS],
    pub stats_of: Option<usize>,
    pub watched: Option<usize>,
    pub player_stats: [[i32; 32]; MAX_CLIENTS],
    pub game: Option<Box<dyn GameStream>>,
    pub userinfo: [PlayerInfo; MAX_CLIENTS],
    pub serverinfo: BTreeMap<Vec<u8>, Vec<u8>>,
    pub stat_texts: BTreeMap<u8, Vec<u8>>,
    pub now: f64,
    pub choked: u64,
    pub set_angles: [f32; 3],
    pub turn_kind: u8,
    pub set_angle_count: u64,
    pub damage: (u8, u8, [f32; 3]),
    pub damage_count: u64,
    pub intermission: Option<([f32; 3], [f32; 3])>,
    pub replacement: super::replacement::Frames,
    pub frames: [Frame; 64],
    pub valid_sequence: i32,
    pub incoming_sequence: i32,
    pub outgoing_sequence: i32,
    pub players: [Player; MAX_CLIENTS],
    pub baselines: Vec<Entity>,
    pub statics: Vec<Entity>,
    pub models: Vec<Vec<u8>>,
    pub all_models: bool,
    pub sounds: Vec<Vec<u8>>,
    pub player_model: usize,
    /// No extensions advertised by default while the decoder is incomplete.
    pub offered: Extensions,
    pub mvd: bool,
    pub for_others: bool,
    pub server: Option<ServerData>,
    pub stats: [i32; 32],
    pub stat_numbers: [f32; 256],
    pub centerprint: Vec<u8>,
    pub centerprint_count: u64,
    pub paused: bool,
    pub lightstyles: [Vec<u8>; 64],
    pub frags: [i16; MAX_CLIENTS],
    pub pings: [i16; MAX_CLIENTS],
    pub losses: [u8; MAX_CLIENTS],
}
impl Default for Parser {
    fn default() -> Self {
        Self {
            beams: [effects::Beam::default(); 32],
            muzzle_flash: [-1.; MAX_CLIENTS],
            explosions: [([0.; 3], -1.); 16],
            temp_events: Default::default(),
            temp_event_count: 0,
            team_info: std::array::from_fn(|_| None),
            stats_of: None,
            watched: None,
            player_stats: [[0; 32]; MAX_CLIENTS],
            game: None,
            userinfo: std::array::from_fn(|_| PlayerInfo::default()),
            serverinfo: BTreeMap::new(),
            stat_texts: BTreeMap::new(),
            now: 0.0,
            choked: 0,
            set_angles: [0.0; 3],
            turn_kind: 0,
            set_angle_count: 0,
            damage: (0, 0, [0.0; 3]),
            damage_count: 0,
            intermission: None,
            replacement: super::replacement::Frames::default(),
            frames: std::array::from_fn(|_| Frame {
                delta_sequence: -1,
                ..Frame::default()
            }),
            valid_sequence: 0,
            incoming_sequence: 0,
            outgoing_sequence: 0,
            players: std::array::from_fn(|_| Player::default()),
            baselines: vec![Entity::default(); protocol::MAX_EDICTS],
            statics: Vec::new(),
            models: vec![Vec::new()],
            all_models: false,
            sounds: vec![Vec::new()],
            player_model: 0,
            offered: Extensions::default(),
            mvd: false,
            for_others: false,
            server: None,
            stats: [0; 32],
            stat_numbers: [0.0; 256],
            centerprint: Vec::new(),
            centerprint_count: 0,
            paused: false,
            lightstyles: std::array::from_fn(|_| Vec::new()),
            frags: [0; MAX_CLIENTS],
            pings: [0; MAX_CLIENTS],
            losses: [0; MAX_CLIENTS],
        }
    }
}
impl Parser {
    pub fn read_team_info(&mut self, line: &[u8]) -> bool {
        let mut pieces = line.splitn(3, |&b| b == b'"');
        let (Some(head), Some(nick), Some(tail)) = (pieces.next(), pieces.next(), pieces.next())
        else {
            return false;
        };
        let Ok(head) = std::str::from_utf8(head) else {
            return false;
        };
        let mut words = head.split_ascii_whitespace();
        if words.next() != Some("//tinfo") {
            return false;
        }
        let mut next = || words.next().unwrap_or_default();
        let (Ok(slot), Ok(x), Ok(y), Ok(z), Ok(health), Ok(armor), Ok(items)) = (
            next().parse::<usize>(),
            next().parse(),
            next().parse(),
            next().parse(),
            next().parse(),
            next().parse(),
            next().parse(),
        ) else {
            return false;
        };
        if slot >= MAX_CLIENTS || words.next().is_some() {
            return false;
        }
        let mut counts = [0; 4];
        for (count, word) in counts.iter_mut().zip(
            tail.split(u8::is_ascii_whitespace)
                .filter(|w| !w.is_empty()),
        ) {
            let Some(value) = std::str::from_utf8(word).ok().and_then(|s| s.parse().ok()) else {
                break;
            };
            *count = value;
        }
        self.team_info[slot] = Some(TeamInfo {
            when: self.now,
            at: [x, y, z],
            health,
            armor,
            items,
            counts,
            nick: super::plain_name(&nick[..nick.len().min(32)]),
        });
        true
    }

    pub fn set_serverinfo(&mut self, mut info: &[u8]) {
        if info.len() >= 2 && info.first() == Some(&b'"') && info.last() == Some(&b'"') {
            info = &info[1..info.len() - 1];
        }
        self.serverinfo.clear();
        while info.first() == Some(&b'\\') {
            let Some(key_end) = info[1..].iter().position(|c| *c == b'\\').map(|i| i + 1) else {
                break;
            };
            let value_end = info[key_end + 1..]
                .iter()
                .position(|c| *c == b'\\')
                .map_or(info.len(), |i| key_end + 1 + i);
            self.serverinfo.insert(
                info[1..key_end].to_vec(),
                info[key_end + 1..value_end].to_vec(),
            );
            info = &info[value_end..];
        }
    }
    pub fn zext(&self) -> u32 {
        let Some(text) = self.serverinfo.get(b"*z_ext".as_slice()) else {
            return 0;
        };
        let mut bytes = text
            .iter()
            .copied()
            .skip_while(u8::is_ascii_whitespace)
            .peekable();
        let negative = bytes.peek() == Some(&b'-');
        if negative || bytes.peek() == Some(&b'+') {
            bytes.next();
        }
        let mut value = 0_u32;
        for digit in bytes.take_while(u8::is_ascii_digit) {
            value = value.wrapping_mul(10).wrapping_add(u32::from(digit - b'0'));
        }
        if negative {
            value = 0_u32.wrapping_sub(value);
        }
        value & protocol::CLIENT_ZEXT
    }
    fn emit_temporary(&mut self, value: Temporary, emit: &mut impl FnMut(Event)) {
        if self
            .with_game(|game| match &value {
                Temporary::Beam { .. } => game.own_beam(&value),
                Temporary::Particle {
                    kind: 3, position, ..
                } => game.exploded(*position),
                _ => false,
            })
            .unwrap_or(false)
        {
            return;
        }
        match value {
            Temporary::Particle {
                kind,
                count,
                position,
            } => self.add_effect(effects::TempEvent {
                kind,
                count,
                pos: position,
                time: self.now,
            }),
            Temporary::Beam {
                entity,
                kind,
                start,
                end,
            } => self.add_beam(effects::Beam {
                entity,
                kind,
                start,
                end,
                end_time: self.now + 0.2,
            }),
            Temporary::Ignored(_) => {}
        }
        emit(Event::Temporary(value));
    }
    pub fn watch(&mut self, slot: Option<usize>) -> Result<(), ProtocolError> {
        if slot.is_some_and(|i| i >= MAX_CLIENTS) {
            return Err(ProtocolError::Invalid("watched player"));
        }
        self.watched = slot;
        if self.mvd
            && let Some(i) = slot
        {
            self.stats = self.player_stats[i];
        }
        Ok(())
    }
    fn set_stat(&mut self, index: usize, number: f32, whole: i32) -> Result<(), ProtocolError> {
        if let Some(slot) = self.stats_of {
            let stats = self
                .player_stats
                .get_mut(slot)
                .ok_or(ProtocolError::Invalid("stats owner"))?;
            if let Some(stat) = stats.get_mut(index) {
                *stat = whole;
            }
            if self.watched != Some(slot) {
                return Ok(());
            }
        }
        self.stat_numbers[index] = number;
        if let Some(stat) = self.stats.get_mut(index) {
            *stat = whole;
        }
        Ok(())
    }
    pub(crate) fn with_game<T>(
        &mut self,
        call: impl FnOnce(&mut dyn GameStream) -> T,
    ) -> Option<T> {
        let mut game = self.game.take()?;
        game.set_float_coords(self.extensions().fte & protocol::FTE_FLOAT_COORDS != 0);
        game.exchange(self);
        let result = call(game.as_mut());
        game.exchange(self);
        self.game = Some(game);
        Some(result)
    }
    fn change_map(&mut self) {
        if self.game.as_ref().is_some_and(|g| g.unload_on_map_change()) {
            self.game = None
        }
    }
    fn csqc_entities(&mut self, r: &mut Reader<'_>, sized: bool) -> Result<(), ProtocolError> {
        if self.extensions().fte & 0x40000000 == 0 {
            return Err(ProtocolError::Invalid("CSQC not negotiated"));
        }
        loop {
            let word = r.u16()?;
            if word == 0 {
                return Ok(());
            }
            let number = word & 0x7fff;
            if word & 0x8000 != 0 {
                if number == 0 {
                    return Err(ProtocolError::Invalid("CSQC remove world"));
                }
                self.with_game(|game| game.remove_entity(number));
            } else if sized {
                let length = usize::from(r.u16()?);
                let mut payload = Reader::new(r.take(length)?);
                self.with_game(|game| game.update_entity(number, &mut payload))
                    .transpose()?;
            } else {
                let read = self
                    .with_game(|game| game.update_entity(number, r))
                    .transpose()?
                    .unwrap_or(false);
                if !read {
                    while !r.eof() {
                        r.u8()?;
                    }
                    return Ok(());
                }
            }
        }
    }
    fn own_role(&mut self, slot: u8) {
        if self.mvd {
            return;
        }
        if let Some(server) = &mut self.server {
            if server.player != slot {
                return;
            }
            let mut info = self.userinfo[usize::from(slot)].info.clone();
            info.push(b'\\');
            if info
                .windows(b"\\name\\".len())
                .any(|part| part == b"\\name\\")
            {
                server.spectator = info
                    .windows(b"\\*spectator\\1\\".len())
                    .any(|part| part == b"\\*spectator\\1\\");
            }
        }
    }
    fn entity_packet(&mut self, r: &mut Reader<'_>, delta: bool) -> Result<(), ProtocolError> {
        let slot = (self.incoming_sequence & 63) as usize;
        let mut old = Vec::new();
        if delta {
            let from = i32::from(r.u8()?);
            let (from, previous, outgoing) = if self.mvd {
                let previous = self
                    .incoming_sequence
                    .checked_sub(1)
                    .ok_or(ProtocolError::Invalid("sequence underflow"))?;
                (previous, previous, self.incoming_sequence)
            } else {
                (
                    from,
                    self.frames[slot].delta_sequence,
                    self.outgoing_sequence,
                )
            };
            let base = &self.frames[(previous & 63) as usize];
            if previous <= 0
                || i64::from(outgoing) - i64::from(self.incoming_sequence) >= 63
                || from & 63 != previous & 63
                || i64::from(outgoing) - i64::from(previous) >= 63
                || !base.valid
                || base.sequence != previous
            {
                self.frames[slot].valid = false;
                self.valid_sequence = 0;
                loop {
                    let word = r.u16()?;
                    if word == 0 {
                        break;
                    }
                    Entity::default().delta(r, word, self.extensions())?;
                }
                return Ok(());
            }
            old.clone_from(&base.entities);
        }
        let entities = packet_entities(r, self.extensions(), &self.baselines, &old, !delta)?;
        self.frames[slot].entities = entities;
        self.frames[slot].sequence = self.incoming_sequence;
        self.frames[slot].valid = true;
        self.valid_sequence = self.incoming_sequence;
        Ok(())
    }
    pub fn extensions(&self) -> Extensions {
        self.server
            .as_ref()
            .map_or(Extensions::default(), |s| s.extensions)
    }
    fn list(
        &mut self,
        r: &mut Reader<'_>,
        models: bool,
        short: bool,
    ) -> Result<Event, ProtocolError> {
        let mut index = if short {
            usize::from(r.u16()?)
        } else {
            usize::from(r.u8()?)
        };
        if index >= 4096 {
            return Err(ProtocolError::Invalid("list cursor"));
        }
        let ext = self.extensions();
        let wide = ext.fte2 & protocol::FTE2_REPLACEMENT_DELTAS != 0
            || ext.fte
                & if models {
                    protocol::FTE_MODEL_DBL
                } else {
                    protocol::FTE_SOUND_DBL
                }
                != 0;
        loop {
            let name = r.string()?;
            if name.is_empty() {
                break;
            }
            index += 1;
            if index >= 4096 || (index >= 256 && !wide) {
                return Err(ProtocolError::Invalid("list length"));
            }
            if models && name == b"progs/player.mdl" {
                self.player_model = index;
            }
            let list = if models {
                &mut self.models
            } else {
                &mut self.sounds
            };
            if list.len() <= index {
                list.resize_with(index + 1, Vec::new);
            }
            list[index] = name;
        }
        let next = usize::from(r.u8()?);
        if models {
            self.all_models = next == 0;
        }
        Ok(Event::ListDone {
            models,
            next: if next == 0 {
                0
            } else {
                (index & 0xff00) + next
            },
        })
    }
    pub fn download(&self, r: &mut Reader<'_>) -> Result<Download, ProtocolError> {
        if self.extensions().fte & 0x20000000 != 0 {
            let chunk = r.s32()?;
            if chunk < 0 {
                Ok(Download::Announcement {
                    chunk,
                    total: r.s32()?,
                    name: r.string()?,
                })
            } else {
                Ok(Download::Chunk {
                    chunk,
                    data: r.take(1024)?.to_vec(),
                })
            }
        } else {
            let size = r.s16()?;
            let percent = r.u8()?;
            if size < -1 || percent > 100 {
                return Err(ProtocolError::Invalid("download size or percent"));
            }
            let data = if size > 0 {
                r.take(size.unsigned_abs().into())?.to_vec()
            } else {
                Vec::new()
            };
            Ok(Download::Classic {
                size,
                percent,
                data,
            })
        }
    }
    /// Events are delivered as decoded, matching the C++ callback ordering.
    /// On error, previously decoded state/events remain; discard the failed packet.
    pub fn parse(
        &mut self,
        r: &mut Reader<'_>,
        emit: impl FnMut(Event),
    ) -> Result<(), ProtocolError> {
        self.parse_inner(r, emit, false)
    }
    /// Decodes one message so demo callbacks can update state before the next one.
    pub fn parse_one(
        &mut self,
        r: &mut Reader<'_>,
        emit: impl FnMut(Event),
    ) -> Result<(), ProtocolError> {
        self.parse_inner(r, emit, true)
    }
    fn parse_inner(
        &mut self,
        r: &mut Reader<'_>,
        mut emit: impl FnMut(Event),
        one: bool,
    ) -> Result<(), ProtocolError> {
        while !r.eof() {
            let start = r.position();
            match r.u8()? {
                1 => {}
                2 => {
                    self.change_map();
                    emit(Event::Disconnect(if r.eof() {
                        Vec::new()
                    } else {
                        r.string()?
                    }));
                    return Ok(());
                }
                7 => {
                    r.f32()?;
                }
                8 => {
                    let level = r.u8()?;
                    let text = r.string()?;
                    if !self.for_others {
                        emit(Event::Print { level, text });
                    }
                }
                9 => {
                    let text = r.string()?;
                    if !self.for_others {
                        if text == b"bf" || text == b"bf\n" {
                            emit(Event::Bonus);
                        }
                        if text.starts_with(b"play ") {
                            let words: Vec<_> = text[5..]
                                .split(|c| c.is_ascii_whitespace())
                                .filter(|s| !s.is_empty())
                                .collect();
                            for cue in [
                                b"items/protect2.wav".as_slice(),
                                b"buttons/switch04.wav",
                                b"ca/sffight.wav",
                            ] {
                                if words.as_slice() == [cue] {
                                    emit(Event::LocalSound(cue));
                                }
                            }
                        }
                    }
                    emit(Event::Stufftext {
                        start,
                        end: r.position(),
                        text,
                    });
                }
                11 => {
                    let data = ServerData::read(r, self.offered, self.mvd)?;
                    self.stats.fill(0);
                    self.player_stats.fill([0; 32]);
                    self.stat_numbers.fill(0.0);
                    self.frags.fill(0);
                    self.pings.fill(0);
                    self.losses.fill(0);
                    self.lightstyles.iter_mut().for_each(Vec::clear);
                    self.paused = false;
                    self.baselines.fill(Entity::default());
                    self.statics.clear();
                    self.beams.fill(effects::Beam::default());
                    self.muzzle_flash.fill(-1.);
                    self.explosions.fill(([0.; 3], -1.));
                    self.temp_events.clear();
                    self.replacement = super::replacement::Frames::default();
                    self.frames = std::array::from_fn(|_| Frame {
                        delta_sequence: -1,
                        ..Frame::default()
                    });
                    self.valid_sequence = 0;
                    self.players = std::array::from_fn(|_| Player::default());
                    self.userinfo = std::array::from_fn(|_| PlayerInfo::default());
                    self.serverinfo.clear();
                    self.stat_texts.clear();
                    self.intermission = None;
                    self.models = vec![Vec::new()];
                    self.all_models = false;
                    self.team_info.fill(None);
                    self.sounds = vec![Vec::new()];
                    self.player_model = 0;
                    self.server = Some(data.clone());
                    self.change_map();
                    emit(Event::ServerData(data));
                }
                12 => {
                    let index = usize::from(r.u8()?);
                    let text = r.string()?;
                    if let Some(style) = self.lightstyles.get_mut(index) {
                        *style = text;
                    }
                }
                op @ (14 | 36 | 53) => {
                    let player = r.u8()?;
                    let index = usize::from(player);
                    if index >= MAX_CLIENTS {
                        return Err(ProtocolError::Player(player));
                    }
                    match op {
                        14 => self.frags[index] = r.s16()?,
                        36 => self.pings[index] = r.s16()?,
                        _ => self.losses[index] = r.u8()?,
                    }
                }
                op @ (3 | 38) => {
                    let index = usize::from(r.u8()?);
                    let value = if op == 3 {
                        i32::from(r.u8()?)
                    } else {
                        r.s32()?
                    };
                    self.set_stat(index, value as f32, value)?;
                }
                24 => self.paused = r.u8()? != 0,
                op @ (34 | 35) => {
                    if !self.for_others {
                        emit(Event::Kick(op == 35));
                    }
                }
                39 => {
                    let n = effects::entity_ref(r, self.extensions())?;
                    if (1..=MAX_CLIENTS as i32).contains(&n) {
                        self.muzzle_flash[n as usize - 1] = self.now;
                    }
                    emit(Event::MuzzleFlash(n));
                }
                op @ (74 | 75) => {
                    effects::position(r, self.extensions())?;
                    r.take(if op == 74 { 4 } else { 6 })?;
                }
                77 => {
                    if self.extensions().mvd1 & 1024 == 0 {
                        r.u16()?;
                        r.string()?;
                    } else if let Some(result) = self.with_game(|game| game.setup(r)) {
                        result?;
                    } else {
                        while !r.eof() {
                            r.u8()?;
                        }
                    }
                }
                80 => {
                    effects::entity_ref(r, self.extensions())?;
                    r.u16()?;
                    effects::position(r, self.extensions())?;
                    effects::position(r, self.extensions())?;
                }
                81 => {
                    r.u16()?;
                    effects::position(r, self.extensions())?;
                    effects::position(r, self.extensions())?;
                    r.u16()?;
                }
                82 => {
                    r.u16()?;
                    effects::position(r, self.extensions())?;
                }
                84 => {
                    r.take(3)?;
                    let length = usize::from(r.u16()?);
                    r.take(length)?;
                }
                76 => self.csqc_entities(r, false)?,
                92 => self.csqc_entities(r, true)?,
                83 => {
                    if self.extensions().fte & 0x40000000 == 0 {
                        return Err(ProtocolError::Invalid("game packet without CSQC"));
                    }
                    let read = self
                        .with_game(|game| game.event(r))
                        .transpose()?
                        .unwrap_or(false);
                    if !read {
                        while !r.eof() {
                            r.u8()?;
                        }
                    }
                }
                90 => {
                    let length = usize::from(r.u16()?);
                    let mut payload = Reader::new(r.take(length)?);
                    self.with_game(|game| game.event(&mut payload))
                        .transpose()?;
                }
                10 => {
                    let kind = if self.mvd || self.extensions().mvd1 & 2 != 0 {
                        r.u8()?
                    } else {
                        0
                    };
                    let mut angles = [0.0; 3];
                    for angle in &mut angles {
                        *angle = r.angle(self.extensions().fte & 0x8000 != 0)?;
                    }
                    if !self.mvd && self.with_game(|game| game.turned(angles)).unwrap_or(false) {
                        if one {
                            return Ok(());
                        }
                        continue;
                    }
                    self.set_angles = angles;
                    self.turn_kind = if self.mvd { 0 } else { kind };
                    self.set_angle_count += 1;
                }
                19 => {
                    let armor = r.u8()?;
                    let blood = r.u8()?;
                    let at = effects::position(r, self.extensions())?;
                    if !self.for_others {
                        self.damage = (armor, blood, at);
                        self.damage_count += 1;
                    }
                }
                30 => {
                    let at = effects::position(r, self.extensions())?;
                    let mut angles = [0.0; 3];
                    for angle in &mut angles {
                        *angle = r.angle(self.extensions().fte & 0x8000 != 0)?;
                    }
                    self.intermission = Some((at, angles));
                }
                31 => {
                    r.string()?;
                }
                32 => {
                    r.u8()?;
                }
                27 | 28 | 33 => {}
                37 => {
                    let slot = r.u8()?;
                    let player = self
                        .userinfo
                        .get_mut(usize::from(slot))
                        .ok_or(ProtocolError::Player(slot))?;
                    player.entered = self.now - f64::from(r.f32()?);
                }
                40 => {
                    let slot = r.u8()?;
                    let player = self
                        .userinfo
                        .get_mut(usize::from(slot))
                        .ok_or(ProtocolError::Player(slot))?;
                    player.id = r.s32()?;
                    player.info = r.string()?;
                    self.own_role(slot);
                }
                51 => {
                    let slot = r.u8()?;
                    let player = self
                        .userinfo
                        .get_mut(usize::from(slot))
                        .ok_or(ProtocolError::Player(slot))?;
                    let key = r.string()?;
                    let value = r.string()?;
                    info::set_key(&mut player.info, &key, &value);
                    self.own_role(slot);
                }
                52 => {
                    let key = r.string()?;
                    self.serverinfo.insert(key, r.string()?);
                }
                43 => {
                    let count = usize::from(r.u8()?);
                    r.take(count * 6)?;
                }
                44 => self.choked += u64::from(r.u8()?),
                op @ (49 | 50) => {
                    let value = r.f32()?;
                    if let Some(server) = &mut self.server {
                        server.movevars[if op == 49 { 2 } else { 9 }] = value;
                    }
                }
                78 => {
                    let index = r.u8()?;
                    self.stat_texts.insert(index, r.string()?);
                }
                79 => {
                    let index = usize::from(r.u8()?);
                    let value = r.f32()?;
                    let whole = if value > -2e9 && value < 2e9 {
                        value as i32
                    } else {
                        0
                    };
                    self.set_stat(index, value, whole)?;
                }
                86 => {
                    if self.extensions().fte2 & 8 == 0 {
                        return Err(ProtocolError::Invalid("RD not negotiated"));
                    }
                    self.replacement.read(r, self.extensions())?;
                    if self.replacement.valid {
                        self.valid_sequence = self.incoming_sequence;
                        self.replacement
                            .update_players(&mut self.players, self.incoming_sequence);
                    }
                }
                op @ (6 | 55) => {
                    let sound = if op == 6 {
                        Sound::classic(r, self.extensions())?
                    } else {
                        Sound::extended(r, self.extensions())?
                    };
                    if !self.with_game(|game| game.heard(&sound)).unwrap_or(false) {
                        emit(Event::Sound(sound))
                    }
                }
                16 => {
                    let word = r.s16()?;
                    emit(Event::Sound(Sound {
                        entity: i32::from(word >> 3),
                        channel: (word & 7) as u8,
                        sound: -1,
                        ..Sound::default()
                    }));
                }
                23 => {
                    let taken = self
                        .with_game(|game| game.temporary(r))
                        .transpose()?
                        .unwrap_or(false);
                    if !taken {
                        let value = effects::temporary(r, self.extensions())?;
                        self.emit_temporary(value, &mut emit);
                    }
                }
                91 => {
                    let len = usize::from(r.u16()?);
                    let mut payload = Reader::new(r.take(len)?);
                    let taken = self
                        .with_game(|game| game.temporary(&mut payload))
                        .transpose()?
                        .unwrap_or(false);
                    if !taken {
                        let value = effects::temporary(&mut payload, self.extensions())?;
                        self.emit_temporary(value, &mut emit);
                    }
                }
                op @ (29 | 94) => {
                    let flags = if op == 94 { r.u8()? } else { 0 };
                    if flags & !1 != 0 {
                        return Err(ProtocolError::Invalid("static sound flags"));
                    }
                    let position = effects::position(r, self.extensions())?;
                    let sound = if flags & 1 != 0 {
                        i32::from(r.u16()?)
                    } else {
                        i32::from(r.u8()?)
                    };
                    if sound >= 4096 {
                        return Err(ProtocolError::Invalid("static sound index"));
                    }
                    emit(Event::StaticSound(Sound {
                        position,
                        sound,
                        volume: f32::from(r.u8()?) / 255.0,
                        attenuation: f32::from(r.u8()?) / 64.0,
                        ..Sound::default()
                    }));
                }
                42 => {
                    let slot = r.u8()?;
                    if usize::from(slot) >= MAX_CLIENTS {
                        return Err(ProtocolError::Player(slot));
                    }
                    self.players[usize::from(slot)] = self.players[usize::from(slot)].read(
                        r,
                        self.extensions(),
                        self.mvd,
                        self.incoming_sequence,
                        self.player_model,
                        self.zext() & 128 != 0,
                    )?;
                }
                47 => self.entity_packet(r, false)?,
                48 => self.entity_packet(r, true)?,
                22 => {
                    let index = r.s16()?;
                    let index = usize::try_from(index)
                        .map_err(|_| ProtocolError::Invalid("baseline number"))?;
                    let ext = self.extensions();
                    let slot = self
                        .baselines
                        .get_mut(index)
                        .ok_or(ProtocolError::Invalid("baseline number"))?;
                    *slot = Entity::baseline(r, ext)?;
                }
                20 => {
                    if self.statics.len() >= 4096 {
                        return Err(ProtocolError::Invalid("static entity limit"));
                    }
                    let entity = Entity::baseline(r, self.extensions())?;
                    self.statics.push(entity);
                }
                op @ (21 | 66) => {
                    let ext = self.extensions();
                    if ext.fte2 & 8 != 0 {
                        let number = if op == 66 {
                            let n = effects::entity_ref(r, ext)?;
                            if !(1..32768).contains(&n) {
                                return Err(ProtocolError::Invalid("RD baseline number"));
                            }
                            usize::try_from(n)
                                .map_err(|_| ProtocolError::Invalid("RD baseline number"))?
                        } else {
                            0
                        };
                        let state = super::replacement::State::read(r, ext, None, None, number)?;
                        if op == 66 {
                            if self.replacement.baselines.is_empty() {
                                self.replacement
                                    .baselines
                                    .resize_with(32768, super::replacement::State::default);
                            }
                            self.replacement.baselines[number] = state;
                        } else {
                            if self.statics.len() >= 4096 {
                                return Err(ProtocolError::Invalid("static entity limit"));
                            }
                            self.statics.push(Entity {
                                model: i32::from(state.model),
                                frame: state.frame,
                                colormap: state.colormap,
                                skin: state.skin,
                                effects: state.effects,
                                origin: state.origin,
                                angles: state.angles,
                                ..Entity::default()
                            });
                        }
                    } else {
                        if ext.fte & 0x400000 == 0 {
                            return Err(ProtocolError::Invalid("SPAWNSTATIC2 not negotiated"));
                        }
                        let word = r.u16()?;
                        let entity = Entity::default().delta(r, word, ext)?;
                        if op == 66 {
                            let number = entity.number;
                            self.baselines[number] = entity;
                        } else {
                            if self.statics.len() >= 4096 {
                                return Err(ProtocolError::Invalid("static entity limit"));
                            }
                            self.statics.push(entity);
                        }
                    }
                }
                41 => emit(Event::Download(self.download(r)?)),
                op @ (45 | 46 | 56 | 60) => {
                    let ext = self.extensions();
                    if op == 56 && ext.fte & protocol::FTE_SOUND_DBL == 0 && ext.fte2 & 8 == 0 {
                        return Err(ProtocolError::Invalid("SOUNDDBL not negotiated"));
                    }
                    if op == 60 && ext.fte & protocol::FTE_MODEL_DBL == 0 && ext.fte2 & 8 == 0 {
                        return Err(ProtocolError::Invalid("MODELDBL not negotiated"));
                    }
                    emit(self.list(r, op == 45 || op == 60, op == 56 || op == 60)?)
                }
                26 => {
                    let text = r.string()?;
                    if !self.for_others {
                        self.centerprint = text;
                        self.centerprint_count += 1;
                    }
                }
                other => return Err(ProtocolError::Unsupported(other)),
            }
            if one {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Writer;
    fn server(mvd: bool, slot: u8) -> Vec<u8> {
        let mut w = Writer::default();
        w.s32(28);
        w.s32(7);
        w.string(b"qw");
        if mvd {
            w.f32(1.0);
        } else {
            w.u8(slot);
        }
        w.string(b"level");
        for _ in 0..10 {
            w.f32(800.0);
        }
        w.bytes
    }
    #[test]
    fn serverdata_live_mvd_and_truncated_prefixes() {
        let bytes = server(false, 129);
        for length in 0..bytes.len() {
            assert!(
                ServerData::read(
                    &mut Reader::new(&bytes[..length]),
                    Extensions::default(),
                    false
                )
                .is_err()
            );
        }
        let data =
            ServerData::read(&mut Reader::new(&bytes), Extensions::default(), false).unwrap();
        assert_eq!(data.player, 1);
        assert!(data.spectator);
        assert_eq!(data.servercount, 7);
        assert_eq!(data.movevars, [800.0; 10]);
        let data = ServerData::read(
            &mut Reader::new(&server(true, 0)),
            Extensions::default(),
            true,
        )
        .unwrap();
        assert_eq!(data.player, 31);
        assert!(data.spectator);
        assert_eq!(
            ServerData::read(
                &mut Reader::new(&server(false, 32)),
                Extensions::default(),
                false
            ),
            Err(ProtocolError::Player(32))
        );
    }
    #[test]
    fn unannounced_extensions_are_rejected() {
        let mut w = Writer::default();
        w.bytes.extend_from_slice(&protocol::FTE.to_le_bytes());
        w.s32(0x8000);
        w.bytes.extend(server(false, 0));
        assert_eq!(
            ServerData::read(&mut Reader::new(&w.bytes), Extensions::default(), false),
            Err(ProtocolError::UnannouncedExtensions)
        );
        let offered = Extensions {
            fte: 0x8000,
            ..Extensions::default()
        };
        assert!(ServerData::read(&mut Reader::new(&w.bytes), offered, false).is_ok());
        assert_eq!(
            ServerData::read(&mut Reader::new(&[29, 0, 0, 0]), offered, false),
            Err(ProtocolError::Version(29))
        );
    }
    #[test]
    fn basic_state_events_and_errors() {
        let mut p = Parser::default();
        let mut events = Vec::new();
        p.parse(
            &mut Reader::new(&[3, 0, 100, 14, 1, 254, 255, 24, 1, 8, 3, 65, 0, 26, 66, 0]),
            |e| events.push(e),
        )
        .unwrap();
        assert_eq!(p.stats[0], 100);
        assert_eq!(p.frags[1], -2);
        assert!(p.paused);
        assert_eq!(p.centerprint, b"B");
        assert_eq!(p.centerprint_count, 1);
        assert_eq!(
            events,
            [Event::Print {
                level: 3,
                text: b"A".to_vec()
            }]
        );
        assert_eq!(
            p.parse(&mut Reader::new(&[14, 32]), |_| {}),
            Err(ProtocolError::Player(32))
        );
        assert_eq!(
            p.parse(&mut Reader::new(&[255]), |_| {}),
            Err(ProtocolError::Unsupported(255))
        );
        assert_eq!(
            p.parse(&mut Reader::new(&[38, 0, 1]), |_| {}),
            Err(ProtocolError::Read(ReadError::PastEnd))
        );
    }
    #[test]
    fn others_and_disconnect_preserve_cpp_semantics() {
        let mut p = Parser {
            for_others: true,
            ..Parser::default()
        };
        let mut events = Vec::new();
        p.parse(
            &mut Reader::new(&[8, 3, 65, 0, 26, 66, 0, 9, 67, 0, 2, 0, 255]),
            |e| events.push(e),
        )
        .unwrap();
        assert!(p.centerprint.is_empty());
        assert_eq!(
            events,
            [
                Event::Stufftext {
                    start: 7,
                    end: 10,
                    text: b"C".to_vec()
                },
                Event::Disconnect(Vec::new())
            ]
        );
    }
}
