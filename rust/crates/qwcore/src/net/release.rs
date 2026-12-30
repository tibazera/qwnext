//! Whether there is a newer version of the program: only asked, nothing is fetched or replaced.

use std::fmt;
use std::io::Read;
use std::thread::JoinHandle;

use super::mirror::agent;

/// Where the files of the newest version are.
pub const RELEASES: &str = "https://github.com/tibazera/qwnext/releases/latest/download/";
const LIST: &str = if cfg!(windows) {
    "update.txt"
} else {
    "update-linux.txt"
};
/// The largest list that is read.
const MOST: u64 = 64 << 10;

#[derive(Debug)]
pub enum Error {
    /// What the network said.
    NoAnswer(String),
    NoSense,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoAnswer(why) => write!(f, "no answer about new versions: {why}"),
            Error::NoSense => f.write_str("the answer about new versions makes no sense"),
        }
    }
}

impl std::error::Error for Error {}

/// A version that was published.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// What is new in it, in one line.
    pub notes: String,
}

impl Release {
    pub fn is_newer(&self, than: &str) -> bool {
        numbers(&self.version) > numbers(than)
    }
}

fn numbers(version: &str) -> [u32; 4] {
    let mut out = [0; 4];
    for (n, part) in out.iter_mut().zip(version.split('.')) {
        *n = part.parse().unwrap_or(0);
    }
    out
}

/// Lines with a name and a value.
pub fn parse(text: &str) -> Option<Release> {
    let mut r = Release::default();
    for (key, value) in text.lines().filter_map(|l| l.split_once(' ')) {
        match key {
            "version" => value.clone_into(&mut r.version),
            "notes" => r.notes = value.chars().filter(|c| *c >= ' ').take(200).collect(),
            _ => {}
        }
    }
    let plain = r.version.bytes().all(|c| c.is_ascii_digit() || c == b'.');
    (plain && (1..=64).contains(&r.version.len())).then_some(r)
}

/// Asks in a thread of its own.
pub fn ask(place: String) -> JoinHandle<Result<Release, Error>> {
    std::thread::spawn(move || {
        let no = |e: &dyn fmt::Display| Error::NoAnswer(e.to_string());
        let answer = agent(&place).get(format!("{place}{LIST}")).call();
        let body = answer.map_err(|e| no(&e))?.into_body();
        let mut text = Vec::new();
        let read = body.into_reader().take(MOST).read_to_end(&mut text);
        read.map_err(|e| no(&e))?;
        parse(&String::from_utf8_lossy(&text)).ok_or(Error::NoSense)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        let r = parse("version 0.10.2\r\nfile a.zip\nsize 5\nnotes a b\u{1}c\n").unwrap();
        assert_eq!((r.version.as_str(), r.notes.as_str()), ("0.10.2", "a bc"));
        assert!(r.is_newer("0.9.9") && r.is_newer("0.10") && r.is_newer("0.10.1.9"));
        assert!(!r.is_newer("0.10.2") && !r.is_newer("0.10.2.1") && !r.is_newer("1.0"));
        for bad in ["", "version ", "version 1.0-x", "<html>", "version"] {
            assert_eq!(parse(bad), None);
        }
    }
}
