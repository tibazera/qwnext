//! Reads and writes the bytes of a message, little-endian.

use std::fmt;

/// The message ended, or a string in it did not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadRead {
    /// `wanted` bytes were asked for at `at`, in a message of `size`.
    PastEnd {
        at: usize,
        wanted: usize,
        size: usize,
    },
    Unterminated,
}

impl fmt::Display for BadRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadRead::PastEnd { at, wanted, size } => {
                write!(
                    f,
                    "read of {wanted} bytes at {at} past the end of a message of {size}"
                )
            }
            BadRead::Unterminated => f.write_str("string without terminator"),
        }
    }
}

impl std::error::Error for BadRead {}

type Result<T> = std::result::Result<T, BadRead>;

/// Reads a message. A read past the end is an error, never the silent zeros of Quake's `MSG_Read*`.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    /// Coordinates are floats, not shorts, and angles shorts, not bytes (`FTE_PEXT_FLOATCOORDS`).
    pub wide: bool,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader {
            data,
            at: 0,
            wide: false,
        }
    }

    pub fn pos(&self) -> usize {
        self.at
    }

    pub fn size(&self) -> usize {
        self.data.len()
    }

    pub fn eof(&self) -> bool {
        self.at >= self.data.len()
    }

    pub fn bytes(&mut self, wanted: usize) -> Result<&'a [u8]> {
        let rest = self.data.get(self.at..).unwrap_or_default();
        let out = rest.get(..wanted).ok_or(BadRead::PastEnd {
            at: self.at,
            wanted,
            size: self.data.len(),
        })?;
        self.at += wanted;
        Ok(out)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.bytes(N)?);
        Ok(out)
    }

    pub fn skip(&mut self, count: usize) -> Result<()> {
        self.bytes(count).map(|_| ())
    }

    /// Moves to a position from the start of the message; its end is allowed.
    pub fn seek(&mut self, to: usize) -> Result<()> {
        if to > self.data.len() {
            return Err(BadRead::PastEnd {
                at: to,
                wanted: 0,
                size: self.data.len(),
            });
        }
        self.at = to;
        Ok(())
    }

    /// Gives up on the rest of the message.
    pub fn seek_end(&mut self) {
        self.at = self.data.len();
    }

    pub fn u8(&mut self) -> Result<u8> {
        self.array::<1>().map(|b| b[0])
    }

    pub fn i8(&mut self) -> Result<i8> {
        self.array().map(i8::from_le_bytes)
    }

    pub fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub fn i16(&mut self) -> Result<i16> {
        self.array().map(i16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Result<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn i32(&mut self) -> Result<i32> {
        self.array().map(i32::from_le_bytes)
    }

    pub fn f32(&mut self) -> Result<f32> {
        self.array().map(f32::from_le_bytes)
    }

    /// Up to the NUL, which must be there. Drops 0xFF, as ezQuake does.
    pub fn str(&mut self) -> Result<Vec<u8>> {
        let rest = self.data.get(self.at..).unwrap_or_default();
        let Some(end) = rest.iter().position(|&c| c == 0) else {
            self.seek_end();
            return Err(BadRead::Unterminated);
        };
        self.at += end + 1;
        Ok(rest[..end].iter().copied().filter(|&c| c != 0xff).collect())
    }

    pub fn coord(&mut self) -> Result<f32> {
        if self.wide {
            return self.f32();
        }
        Ok(f32::from(self.i16()?) * (1.0 / 8.0))
    }

    pub fn angle(&mut self) -> Result<f32> {
        if self.wide {
            return self.angle16();
        }
        Ok(f32::from(self.i8()?) * (360.0 / 256.0))
    }

    pub fn angle16(&mut self) -> Result<f32> {
        Ok(f32::from(self.i16()?) * (360.0 / 65536.0))
    }
}

/// Builds a message.
#[derive(Clone, Debug, Default)]
pub struct Writer {
    pub buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn u16(&mut self, v: u16) {
        self.raw(&v.to_le_bytes());
    }

    pub fn i16(&mut self, v: i16) {
        self.raw(&v.to_le_bytes());
    }

    pub fn u32(&mut self, v: u32) {
        self.raw(&v.to_le_bytes());
    }

    pub fn i32(&mut self, v: i32) {
        self.raw(&v.to_le_bytes());
    }

    pub fn f32(&mut self, v: f32) {
        self.raw(&v.to_le_bytes());
    }

    /// The text and its NUL. `s` must not have one inside: the reader would stop there.
    pub fn str(&mut self, s: impl AsRef<[u8]>) {
        self.raw(s.as_ref());
        self.u8(0);
    }

    pub fn raw(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_was_written() {
        let mut w = Writer::new();
        w.u8(200);
        w.i16(-1234);
        w.i32(0x1234_5678);
        w.f32(1.5);
        w.str("hello");
        let mut r = Reader::new(&w.buf);
        assert_eq!(r.u8(), Ok(200));
        assert_eq!(r.i16(), Ok(-1234));
        assert_eq!(r.i32(), Ok(0x1234_5678));
        assert_eq!(r.f32(), Ok(1.5));
        assert_eq!(r.str().unwrap(), b"hello");
        assert!(r.eof());
        assert!(matches!(
            r.u8(),
            Err(BadRead::PastEnd {
                at: 17,
                wanted: 1,
                size: 17
            })
        ));
    }

    #[test]
    fn a_failed_read_does_not_move() {
        let mut r = Reader::new(&[1, 2, 3]);
        assert!(r.i32().is_err() && r.skip(usize::MAX).is_err() && r.seek(4).is_err());
        assert_eq!(r.pos(), 0);
        assert!(r.seek(3).is_ok() && r.eof());
    }

    #[test]
    fn strings_need_an_end() {
        assert_eq!(Reader::new(b"a\xffb\0c").str().unwrap(), b"ab");
        assert_eq!(Reader::new(b"abc").str(), Err(BadRead::Unterminated));
    }

    #[test]
    fn coordinates_and_angles_of_both_sizes() {
        let mut r = Reader::new(&[0xf4, 0xff, 0x40, 0x00, 0x40]);
        assert_eq!(r.coord(), Ok(-1.5));
        assert_eq!(r.angle(), Ok(90.0));
        r.wide = true;
        assert_eq!(r.angle(), Ok(90.0));
    }
}
