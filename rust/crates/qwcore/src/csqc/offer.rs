//! The module that a server wants us to run. A file is it only with the size and the checksum that the serverinfo has.

use std::collections::BTreeMap;

use crate::fs::download::MOST;
use crate::proto::checksum::block_checksum;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    checksum: u32,
    size: usize,
    remote: String,
}

/// A whole number above 0, decimal or as `0x5a183265`.
fn number(value: &[u8]) -> Option<u32> {
    let value = std::str::from_utf8(value).ok()?;
    if !value.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let hex = value.strip_prefix("0x").or(value.strip_prefix("0X"));
    let plain = |t: &str| t.bytes().all(|c| c.is_ascii_hexdigit());
    let number = match hex {
        Some(digits) => u32::from_str_radix(digits, 16),
        None => value.parse(),
    };
    number
        .ok()
        .filter(|&n| n > 0 && plain(hex.unwrap_or(value)))
}

/// Without folders: what comes is not saved under it anyway.
fn is_plain(name: &str) -> bool {
    let fits = |c: u8| c.is_ascii_alphanumeric() || b"_-.".contains(&c);
    (5..64).contains(&name.len())
        && name.ends_with(".dat")
        && !name.starts_with('.')
        && !name.contains("..")
        && name.bytes().all(fits)
}

impl Offer {
    /// `None`: none, or one that nothing can be checked against.
    pub fn read(serverinfo: &BTreeMap<Vec<u8>, Vec<u8>>) -> Option<Offer> {
        let key = |name: &[u8]| serverinfo.get(name).map(Vec::as_slice);
        let size = number(key(b"*csprogssize")?)? as usize;
        let name = key(b"*csprogsname").and_then(|n| std::str::from_utf8(n).ok());
        let name = name.filter(|n| is_plain(n));
        Some(Offer {
            checksum: number(key(b"*csprogs")?)?,
            size: Some(size).filter(|&s| s <= MOST)?,
            remote: name.unwrap_or("csprogs.dat").to_owned(),
        })
    }

    /// The name that the server gives it under.
    pub fn remote(&self) -> &str {
        &self.remote
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// Of our copy, in its folder: the same as ezQuake's.
    pub fn file(&self) -> String {
        format!("{:x}_{}.dat", self.checksum, self.size)
    }

    pub fn path(&self) -> String {
        format!("csprogsvers/{}", self.file())
    }

    pub fn matches(&self, file: &[u8]) -> bool {
        file.len() == self.size && block_checksum(file) == self.checksum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pairs: [&str; 3]) -> Option<Offer> {
        let names = [&b"*csprogs"[..], b"*csprogssize", b"*csprogsname"];
        let pairs = names.iter().zip(pairs).filter(|(_, v)| !v.is_empty());
        Offer::read(
            &pairs
                .map(|(k, v)| (k.to_vec(), v.as_bytes().to_vec()))
                .collect(),
        )
    }

    #[test]
    fn only_what_can_be_checked() {
        let o = read(["0x5a183265", "209738", "ktx-1.dat"]).unwrap();
        assert_eq!(o.path(), "csprogsvers/5a183265_209738.dat");
        assert_eq!(o.remote(), "ktx-1.dat");
        assert_eq!(read(["1511535205", "209738", ""]).unwrap().file(), o.file());
        for bad in [
            ["", "9", ""],
            ["1", "", ""],
            ["0", "9", ""],
            ["-1", "9", ""],
            ["1x", "9", ""],
            ["0x", "9", ""],
            ["0x+1", "9", ""],
            ["0x100000000", "9", ""],
            ["1", "999999999", ""],
        ] {
            assert_eq!(read(bad), None, "{bad:?}");
        }
        for name in [
            "../a.dat", "a/b.dat", "a..dat", ".dat", "a.exe", ".a.dat", "a b.dat",
        ] {
            assert_eq!(read(["1", "9", name]).unwrap().remote(), "csprogs.dat");
        }
    }

    #[test]
    fn the_size_and_the_checksum() {
        let file = b"not a module";
        let sum = block_checksum(file).to_string();
        let o = read([&sum, "12", ""]).unwrap();
        assert!(o.matches(file) && !o.matches(b"not a modula") && !o.matches(b""));
    }
}
