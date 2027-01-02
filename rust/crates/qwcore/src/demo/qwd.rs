//! QWD records exactly as ezQuake lays them out (including usercmd padding).
use crate::proto::{Reader, Writer, protocol::Usercmd};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Command {
        msec: u8,
        command: Usercmd,
        view: [f32; 3],
    },
    Packet(Vec<u8>),
    Set {
        outgoing: i32,
        incoming: i32,
    },
}
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub time: f32,
    pub kind: Kind,
}
fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}
pub struct QwdReader<R: Read> {
    input: R,
    pending: io::Cursor<Vec<u8>>,
    wide: Option<bool>,
}
impl QwdReader<File> {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self::new(File::open(path)?))
    }
}
impl<R: Read> QwdReader<R> {
    pub fn new(input: R) -> Self {
        Self {
            input,
            pending: io::Cursor::default(),
            wide: None,
        }
    }
    pub fn next_record(&mut self) -> io::Result<Option<Record>> {
        let mut input = (&mut self.pending).chain(&mut self.input);
        let mut time = [0; 4];
        if let Err(error) = input.read_exact(&mut time) {
            if error.kind() == io::ErrorKind::UnexpectedEof {
                return Ok(None);
            }
            return Err(error);
        }
        let time = f32::from_le_bytes(time);
        if !time.is_finite() {
            return Err(invalid("non-finite QWD time"));
        }
        let mut kind = [0];
        input.read_exact(&mut kind)?;
        let kind = match kind[0] {
            0 => {
                let mut bytes = [0; 36];
                input.read_exact(&mut bytes)?;
                // Probe only the first command. Keep the next header even for non-seekable readers.
                if self.wide.is_none() {
                    let mut ahead = Vec::new();
                    input.take(9).read_to_end(&mut ahead)?;
                    let header = |data: &[u8]| {
                        let [a, b, c, d, kind, ..] = data else {
                            return false;
                        };
                        let when = f32::from_le_bytes([*a, *b, *c, *d]);
                        *kind <= 2 && when >= time - 1. && when < time + 60.
                    };
                    let wide = !header(&ahead) && ahead.get(4..).is_some_and(header);
                    self.wide = Some(wide);
                    self.pending = io::Cursor::new(ahead);
                }
                if self.wide == Some(true) {
                    bytes.copy_within(28..36, 24);
                    (&mut self.pending)
                        .chain(&mut self.input)
                        .read_exact(&mut bytes[32..])?;
                }
                let mut r = Reader::new(&bytes);
                let msec = r.u8().map_err(|e| invalid(&e.to_string()))?;
                r.take(3).map_err(|e| invalid(&e.to_string()))?;
                let result = (|| -> Result<Kind, crate::proto::ReadError> {
                    let angles = [r.f32()?, r.f32()?, r.f32()?];
                    let command = Usercmd {
                        angles,
                        forward: r.s16()?,
                        side: r.s16()?,
                        up: r.s16()?,
                        buttons: r.u8()?,
                        impulse: r.u8()?,
                        ..Usercmd::default()
                    };
                    Ok(Kind::Command {
                        msec,
                        command,
                        view: [r.f32()?, r.f32()?, r.f32()?],
                    })
                })();
                result.map_err(|e| invalid(&e.to_string()))?
            }
            1 => {
                let mut len = [0; 4];
                input.read_exact(&mut len)?;
                let len = i32::from_le_bytes(len);
                if !(0..=65536).contains(&len) {
                    return Err(invalid("bad dem_read length"));
                }
                let mut data = vec![0; len as usize];
                input.read_exact(&mut data)?;
                Kind::Packet(data)
            }
            2 => {
                let mut bytes = [0; 8];
                input.read_exact(&mut bytes)?;
                let mut r = Reader::new(&bytes);
                let outgoing = r.s32().map_err(|e| invalid(&e.to_string()))?;
                let incoming = r.s32().map_err(|e| invalid(&e.to_string()))?;
                Kind::Set { outgoing, incoming }
            }
            _ => return Err(invalid("unknown QWD record type")),
        };
        Ok(Some(Record { time, kind }))
    }
}
pub struct QwdWriter<W: Write> {
    output: W,
}
impl QwdWriter<File> {
    pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self::new(File::create(path)?))
    }
}
impl<W: Write> QwdWriter<W> {
    pub fn new(output: W) -> Self {
        Self { output }
    }
    fn header(&mut self, time: f32, kind: u8) -> io::Result<()> {
        if !time.is_finite() {
            return Err(invalid("non-finite QWD time"));
        }
        self.output.write_all(&time.to_le_bytes())?;
        self.output.write_all(&[kind])
    }
    pub fn set(&mut self, time: f32, incoming: i32, outgoing: i32) -> io::Result<()> {
        self.header(time, 2)?;
        self.output.write_all(&outgoing.to_le_bytes())?;
        self.output.write_all(&incoming.to_le_bytes())
    }
    pub fn command(&mut self, time: f32, msec: u8, command: Usercmd) -> io::Result<()> {
        self.header(time, 0)?;
        let mut w = Writer::default();
        w.u8(msec);
        w.bytes.extend_from_slice(&[0; 3]);
        for angle in command.angles {
            w.f32(angle);
        }
        w.s16(command.forward);
        w.s16(command.side);
        w.s16(command.up);
        w.u8(command.buttons);
        w.u8(command.impulse);
        for angle in command.angles {
            w.f32(angle);
        }
        self.output.write_all(&w.bytes)
    }
    pub fn packet(&mut self, time: f32, data: &[u8]) -> io::Result<()> {
        if data.len() > 65536 {
            return Err(invalid("QWD packet too large"));
        }
        self.header(time, 1)?;
        self.output.write_all(&(data.len() as i32).to_le_bytes())?;
        self.output.write_all(data)
    }
    pub fn finish(mut self, time: f32) -> io::Result<W> {
        let mut packet = Writer::default();
        packet.s32(-1);
        packet.u8(2);
        packet.string(b"EndOfDemo");
        self.packet(time, &packet.bytes)?;
        self.output.flush()?;
        Ok(self.output)
    }
}
