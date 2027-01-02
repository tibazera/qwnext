//! QuakeWorld wire primitives. Strings stay bytes: Quake text is not UTF-8.
use std::{error::Error, fmt};

pub mod checksum;
pub mod effects;
pub mod entities;
pub mod info;
pub mod protocol;
pub mod replacement;
pub mod svc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    PastEnd,
    UnterminatedString,
}
impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PastEnd => "read past end of message",
            Self::UnterminatedString => "string without terminator",
        })
    }
}
impl Error for ReadError {}

pub struct Reader<'a> {
    data: &'a [u8],
    position: usize,
}
impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }
    pub fn position(&self) -> usize {
        self.position
    }
    pub fn eof(&self) -> bool {
        self.position == self.data.len()
    }
    pub fn seek(&mut self, position: usize) -> Result<(), ReadError> {
        if position > self.data.len() {
            return Err(ReadError::PastEnd);
        }
        self.position = position;
        Ok(())
    }
    pub fn take(&mut self, count: usize) -> Result<&'a [u8], ReadError> {
        let end = self.position.checked_add(count).ok_or(ReadError::PastEnd)?;
        let bytes = self
            .data
            .get(self.position..end)
            .ok_or(ReadError::PastEnd)?;
        self.position = end;
        Ok(bytes)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], ReadError> {
        self.take(N)?.try_into().map_err(|_| ReadError::PastEnd)
    }
    pub fn u8(&mut self) -> Result<u8, ReadError> {
        Ok(u8::from_le_bytes(self.array()?))
    }
    pub fn s8(&mut self) -> Result<i8, ReadError> {
        Ok(i8::from_le_bytes(self.array()?))
    }
    pub fn u16(&mut self) -> Result<u16, ReadError> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    pub fn s16(&mut self) -> Result<i16, ReadError> {
        Ok(i16::from_le_bytes(self.array()?))
    }
    pub fn s32(&mut self) -> Result<i32, ReadError> {
        Ok(i32::from_le_bytes(self.array()?))
    }
    pub fn f32(&mut self) -> Result<f32, ReadError> {
        Ok(f32::from_le_bytes(self.array()?))
    }
    /// Consumes through NUL, discarding 0xff, as the C++ reader does.
    pub fn string(&mut self) -> Result<Vec<u8>, ReadError> {
        let mut result = Vec::new();
        while !self.eof() {
            match self.u8()? {
                0 => return Ok(result),
                255 => {}
                byte => result.push(byte),
            }
        }
        Err(ReadError::UnterminatedString)
    }
    pub fn coord(&mut self, float_coords: bool) -> Result<f32, ReadError> {
        if float_coords {
            self.f32()
        } else {
            Ok(f32::from(self.s16()?) * (1.0 / 8.0))
        }
    }
    pub fn angle(&mut self, wide: bool) -> Result<f32, ReadError> {
        if wide {
            Ok(f32::from(self.s16()?) * (360.0 / 65536.0))
        } else {
            Ok(f32::from(self.s8()?) * (360.0 / 256.0))
        }
    }
}

#[derive(Default)]
pub struct Writer {
    pub bytes: Vec<u8>,
}
impl Writer {
    pub fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }
    pub fn s16(&mut self, value: i16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub fn s32(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub fn f32(&mut self, value: f32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub fn string(&mut self, value: &[u8]) {
        self.bytes.extend_from_slice(value);
        self.u8(0);
    }
}

pub(crate) fn readable(raw: &[u8]) -> String {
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

pub fn plain_name(mut s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let empty = s.is_empty();
    while let Some(&c) = s.first() {
        let skip = match s {
            [a, b, r, g, blue, ..]
                if a & 127 == b'&'
                    && b & 127 == b'c'
                    && [r, g, blue].iter().all(|&&v| (v & 127).is_ascii_hexdigit()) =>
            {
                5
            }
            [a, b, ..] if a & 127 == b'&' && b & 127 == b'r' => 2,
            _ => {
                out.push(c);
                1
            }
        };
        s = &s[skip..];
    }
    if !empty && out.is_empty() {
        out.extend_from_slice(b"unnamed");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_bytes_and_signed_values() {
        let mut w = Writer::default();
        w.u8(255);
        w.s16(-2);
        w.s32(i32::MIN);
        w.f32(1.5);
        assert_eq!(w.bytes, [255, 254, 255, 0, 0, 0, 128, 0, 0, 192, 63]);
        let mut r = Reader::new(&w.bytes);
        assert_eq!(r.s8().unwrap(), -1);
        assert_eq!(r.s16().unwrap(), -2);
        assert_eq!(r.s32().unwrap(), i32::MIN);
        assert_eq!(r.f32().unwrap(), 1.5);
        assert!(r.eof());
    }
    #[test]
    fn bounds_do_not_advance_on_failed_fixed_read() {
        let mut r = Reader::new(&[1, 2, 3]);
        assert_eq!(r.s32(), Err(ReadError::PastEnd));
        assert_eq!(r.position(), 0);
        assert_eq!(r.take(usize::MAX), Err(ReadError::PastEnd));
        assert_eq!(r.seek(4), Err(ReadError::PastEnd));
        assert_eq!(r.position(), 0);
        r.seek(3).unwrap();
        assert!(r.eof());
        assert_eq!(r.u8(), Err(ReadError::PastEnd));
    }
    #[test]
    fn quake_strings_preserve_non_utf8_and_drop_ff() {
        let mut r = Reader::new(&[128, 255, 65, 0, 66]);
        assert_eq!(r.string().unwrap(), [128, 65]);
        assert_eq!(r.position(), 4);
        assert_eq!(r.string(), Err(ReadError::UnterminatedString));
        assert!(r.eof());
    }
    #[test]
    fn coordinates_angles_and_float_bits() {
        let mut r = Reader::new(&[248, 255, 128, 0, 128, 0, 0, 192, 63]);
        assert_eq!(r.coord(false).unwrap(), -1.0);
        assert_eq!(r.angle(false).unwrap(), -180.0);
        assert_eq!(r.angle(true).unwrap(), -180.0);
        assert_eq!(r.coord(true).unwrap(), 1.5);
        for bits in [0_u32, 0x80000000, 0x7f800000, 0x7fc00001] {
            let mut w = Writer::default();
            w.f32(f32::from_bits(bits));
            assert_eq!(Reader::new(&w.bytes).f32().unwrap().to_bits(), bits);
        }
    }
}
