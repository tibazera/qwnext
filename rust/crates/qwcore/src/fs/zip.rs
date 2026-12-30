//! `.pk3` archives. No zip64 and no encryption, which none uses, and no `pak.lst`: every one of a folder counts.

use std::collections::HashMap;
use std::collections::hash_map::Entry as Slot;
use std::path::{Path, PathBuf};

use super::{is_safe, size_of, slice, u32_at};

/// The largest file we take out of one, packed or not.
const MAX_FILE: u32 = 256 << 20;
/// The end record, without the comment after it.
const END: usize = 22;

struct Entry {
    /// Of [`Zips::files`].
    file: usize,
    header: u32,
    packed: u32,
    size: u32,
    deflated: bool,
    art: bool,
}

#[derive(Default)]
pub struct Zips {
    files: Vec<PathBuf>,
    /// By name in lower case; the first archive added keeps it.
    entries: HashMap<Vec<u8>, Entry>,
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..)?.first_chunk()?;
    Some(u16::from_le_bytes(*bytes).into())
}

/// The central directory, which the end record tells; a comment of up to 64 KiB may follow that.
fn directory(file: &Path, size: u32) -> Option<Vec<u8>> {
    let tail_len = size.min(END as u32 + 65535);
    let tail = slice(file, (size - tail_len).into(), tail_len as usize)?;
    let mut ends = (0..=tail.len().checked_sub(END)?).rev();
    let end = ends.find(|&e| tail[e..].starts_with(b"PK\x05\x06"))?;
    let (len, at) = (u32_at(&tail, end + 12)?, u32_at(&tail, end + 16)?);
    if u64::from(at) + u64::from(len) > size.into() {
        return None;
    }
    slice(file, at.into(), len as usize)
}

impl Zips {
    /// `art`: its files are under `qwnext/`, and only [`Zips::read_art`] and [`Zips::read`] give them.
    pub fn add(&mut self, file: &Path, art: bool) {
        let size = size_of(file).and_then(|size| u32::try_from(size).ok());
        if let Some(size) = size
            && let Some(directory) = directory(file, size)
        {
            self.files.push(file.to_owned());
            // a record cut short ends the list; what came before it stays
            let mut rest = &directory[..];
            while let Some(next) = self.add_entry(rest, size, art) {
                rest = next;
            }
        }
    }

    /// Takes the first record of a directory; returns what follows it.
    fn add_entry<'a>(&mut self, record: &'a [u8], file_size: u32, art: bool) -> Option<&'a [u8]> {
        if !record.starts_with(b"PK\x01\x02") {
            return None;
        }
        let (flags, method) = (u16_at(record, 8)?, u16_at(record, 10)?);
        let (packed, size) = (u32_at(record, 20)?, u32_at(record, 24)?);
        let (name_len, extra) = (
            u16_at(record, 28)?,
            u16_at(record, 30)? + u16_at(record, 32)?,
        );
        let header = u32_at(record, 42)?;
        let name = record.get(46..)?.get(..name_len)?;
        let next = record.get(46 + name_len + extra..).unwrap_or_default();
        let name = if art {
            match name.strip_prefix(b"qwnext/") {
                Some(name) if is_safe(name) => name,
                _ => return Some(next),
            }
        } else {
            name
        };
        let known = method == 8 || (method == 0 && packed == size);
        let fits = u64::from(header) + u64::from(packed) < file_size.into();
        if flags & 1 == 0
            && known
            && size.max(packed) <= MAX_FILE
            && fits
            && let Slot::Vacant(slot) = self.entries.entry(name.to_ascii_lowercase())
        {
            slot.insert(Entry {
                file: self.files.len() - 1,
                header,
                packed,
                size,
                deflated: method == 8,
                art,
            });
        }
        Some(next)
    }

    pub fn names(&self) -> impl Iterator<Item = &[u8]> {
        self.entries.keys().map(Vec::as_slice)
    }

    /// `name`, here and below: in lower case.
    pub fn read(&self, name: &[u8]) -> Option<Vec<u8>> {
        self.unpack(self.entries.get(name)?)
    }

    pub fn read_plain(&self, name: &[u8]) -> Option<Vec<u8>> {
        self.unpack(self.entries.get(name).filter(|e| !e.art)?)
    }

    pub fn read_art(&self, name: &[u8]) -> Option<Vec<u8>> {
        self.unpack(self.entries.get(name).filter(|e| e.art)?)
    }

    fn unpack(&self, entry: &Entry) -> Option<Vec<u8>> {
        let file = self.files.get(entry.file)?;
        // the name and the extra field here may differ in length from those of the directory
        let local = slice(file, entry.header.into(), 30)?;
        if !local.starts_with(b"PK\x03\x04") {
            return None;
        }
        let skip = 30 + u16_at(&local, 26)? + u16_at(&local, 28)?;
        let at = u64::from(entry.header) + skip as u64;
        let data = slice(file, at, entry.packed as usize)?;
        if !entry.deflated {
            return Some(data);
        }
        let size = entry.size as usize;
        let out = miniz_oxide::inflate::decompress_to_vec_with_limit(&data, size).ok()?;
        (out.len() == size).then_some(out)
    }
}
