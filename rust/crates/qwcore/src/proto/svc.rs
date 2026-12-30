//! Incremental server-message decoder. Unimplemented opcodes fail explicitly.
use super::effects::{self, Sound, Temporary};
use super::entities::{Entity, Frame, Player, packet_entities};
use super::protocol::{self, Extensions, MAX_CLIENTS};
use super::{ReadError, Reader};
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

pub struct Parser {
    pub replacement: super::replacement::Frames,
    pub frames: [Frame; 64],
    pub valid_sequence: i32,
    pub incoming_sequence: i32,
    pub outgoing_sequence: i32,
    pub vwep: bool,
    pub players: [Player; MAX_CLIENTS],
    pub baselines: Vec<Entity>,
    pub statics: Vec<Entity>,
    pub models: Vec<Vec<u8>>,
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
            replacement: super::replacement::Frames::default(),
            frames: std::array::from_fn(|_| Frame {
                delta_sequence: -1,
                ..Frame::default()
            }),
            valid_sequence: 0,
            incoming_sequence: 0,
            outgoing_sequence: 0,
            vwep: false,
            players: std::array::from_fn(|_| Player::default()),
            baselines: vec![Entity::default(); protocol::MAX_EDICTS],
            statics: Vec::new(),
            models: vec![Vec::new()],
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
        mut emit: impl FnMut(Event),
    ) -> Result<(), ProtocolError> {
        while !r.eof() {
            let start = r.position();
            match r.u8()? {
                1 => {}
                2 => {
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
                    emit(Event::Stufftext {
                        start,
                        end: r.position(),
                        text,
                    });
                }
                11 => {
                    let data = ServerData::read(r, self.offered, self.mvd)?;
                    self.stats.fill(0);
                    self.stat_numbers.fill(0.0);
                    self.frags.fill(0);
                    self.pings.fill(0);
                    self.losses.fill(0);
                    self.lightstyles.iter_mut().for_each(Vec::clear);
                    self.paused = false;
                    self.baselines.fill(Entity::default());
                    self.statics.clear();
                    self.replacement = super::replacement::Frames::default();
                    self.frames = std::array::from_fn(|_| Frame {
                        delta_sequence: -1,
                        ..Frame::default()
                    });
                    self.valid_sequence = 0;
                    self.players = std::array::from_fn(|_| Player::default());
                    self.models = vec![Vec::new()];
                    self.sounds = vec![Vec::new()];
                    self.player_model = 0;
                    self.server = Some(data.clone());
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
                    self.stat_numbers[index] = value as f32;
                    if let Some(stat) = self.stats.get_mut(index) {
                        *stat = value;
                    }
                }
                24 => self.paused = r.u8()? != 0,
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
                6 => emit(Event::Sound(Sound::classic(r, self.extensions())?)),
                55 => emit(Event::Sound(Sound::extended(r, self.extensions())?)),
                16 => {
                    let word = r.s16()?;
                    emit(Event::Sound(Sound {
                        entity: i32::from(word >> 3),
                        channel: (word & 7) as u8,
                        sound: -1,
                        ..Sound::default()
                    }));
                }
                23 => emit(Event::Temporary(effects::temporary(r, self.extensions())?)),
                91 => {
                    let len = usize::from(r.u16()?);
                    let end = r
                        .position()
                        .checked_add(len)
                        .ok_or(ProtocolError::Invalid("temp length"))?;
                    emit(Event::Temporary(effects::temporary(r, self.extensions())?));
                    r.seek(end)?;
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
                        self.vwep,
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
                41 => emit(Event::Download(self.download(r)?)),
                op @ (45 | 46 | 56 | 60) => {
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
