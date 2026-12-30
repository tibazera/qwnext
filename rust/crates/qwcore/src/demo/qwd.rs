//! The records of a `.qwd`: a float with the time, a byte with the kind, and what we sent (0), what came (1) or the
//! numbers of the packets (2).

use std::io::{self, Write};

use super::{Error, MAX_MESSAGE, Result};
use crate::proto::consts::{Usercmd, svc};
use crate::proto::msg::{BadRead, Reader, Writer};

/// How long `usercmd_t` is in the file: the builds of ezQuake with `ANTILAG` have 4 bytes more at its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Usual,
    Antilag,
}

/// Nothing in the file says which one it is. The wrong one loses its way after the first command.
pub fn layout_of(data: &[u8]) -> Layout {
    let length = |layout| {
        let mut at = 0;
        while let Ok(Some((_, next))) = read(data, at, layout) {
            at = next;
        }
        at
    };
    if length(Layout::Antilag) > length(Layout::Usual) {
        Layout::Antilag
    } else {
        Layout::Usual
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Record<'a> {
    /// A move of the recorder.
    Command {
        msec: u8,
        command: Usercmd,
        view: [f32; 3],
    },
    /// A packet as it came, with the header of the netchan.
    Packet(&'a [u8]),
    /// From here on, the numbers of the packets.
    Set { outgoing: i32, incoming: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timed<'a> {
    pub time: f32,
    pub what: Record<'a>,
}

/// The record at `at`, and where the next one is; `None` at the end of the file.
pub fn read(data: &[u8], at: usize, layout: Layout) -> Result<Option<(Timed<'_>, usize)>> {
    let mut r = Reader::new(data);
    let cut = |_: BadRead| Error::Record {
        what: "a record cut short",
        at,
    };
    r.seek(at).map_err(cut)?;
    let Ok(time) = r.f32() else {
        return Ok(None);
    };
    let what = match r.u8().map_err(cut)? {
        0 => read_command(&mut r, layout).map_err(cut)?,
        1 => {
            let size = usize::try_from(r.i32().map_err(cut)?);
            let size = size.ok().filter(|&s| s <= MAX_MESSAGE);
            let size = size.ok_or(Error::Record {
                what: "a packet of an impossible size",
                at,
            })?;
            Record::Packet(r.bytes(size).map_err(cut)?)
        }
        2 => Record::Set {
            outgoing: r.i32().map_err(cut)?,
            incoming: r.i32().map_err(cut)?,
        },
        _ => {
            return Err(Error::Record {
                what: "a record of an unknown type",
                at,
            });
        }
    };
    Ok(Some((Timed { time, what }, r.pos())))
}

fn read_command(
    r: &mut Reader<'_>,
    layout: Layout,
) -> std::result::Result<Record<'static>, BadRead> {
    let msec = r.u8()?;
    r.skip(3)?;
    let command = Usercmd {
        angles: [r.f32()?, r.f32()?, r.f32()?],
        forward: r.i16()?,
        side: r.i16()?,
        up: r.i16()?,
        buttons: r.u8()?,
        impulse: r.u8()?,
    };
    if layout == Layout::Antilag {
        r.skip(4)?;
    }
    let view = [r.f32()?, r.f32()?, r.f32()?];
    Ok(Record::Command {
        msec,
        command,
        view,
    })
}

/// Writes the records, as ezQuake does. The first failure is kept and told by [`QwdWriter::finish`], which a drop also does.
pub struct QwdWriter<W: Write> {
    out: Option<W>,
    failed: io::Result<()>,
    time: f32,
}

impl<W: Write> QwdWriter<W> {
    pub fn new(out: W) -> Self {
        QwdWriter {
            out: Some(out),
            failed: Ok(()),
            time: 0.0,
        }
    }

    pub fn write(&mut self, time: f32, what: Record<'_>) {
        let mut w = Writer::new();
        w.f32(time);
        match what {
            Record::Command {
                msec,
                command: c,
                view,
            } => {
                w.raw(&[0, msec, 0, 0, 0]);
                c.angles.into_iter().for_each(|v| w.f32(v));
                [c.forward, c.side, c.up].into_iter().for_each(|v| w.i16(v));
                w.raw(&[c.buttons, c.impulse]);
                view.into_iter().for_each(|v| w.f32(v));
            }
            Record::Packet(packet) => {
                w.u8(1);
                w.i32(packet.len() as i32);
                w.raw(packet);
            }
            Record::Set { outgoing, incoming } => {
                w.u8(2);
                w.i32(outgoing);
                w.i32(incoming);
            }
        }
        self.time = time;
        if let Some(out) = self.out.as_mut().filter(|_| self.failed.is_ok()) {
            self.failed = out.write_all(&w.buf);
        }
    }

    fn end(&mut self) -> io::Result<()> {
        if self.out.is_some() {
            let mut w = Writer::new();
            w.i32(-1);
            w.u8(svc::DISCONNECT);
            w.str(b"EndOfDemo");
            self.write(self.time, Record::Packet(&w.buf));
        }
        let flushed = self.out.take().map_or(Ok(()), |mut out| out.flush());
        std::mem::replace(&mut self.failed, Ok(())).and(flushed)
    }

    /// Writes the end of the demo.
    pub fn finish(mut self) -> io::Result<()> {
        self.end()
    }
}

impl<W: Write> Drop for QwdWriter<W> {
    fn drop(&mut self) {
        _ = self.end();
    }
}
