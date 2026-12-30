//! Incremental server-message decoder. Unimplemented opcodes fail explicitly.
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
}

pub struct Parser {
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
