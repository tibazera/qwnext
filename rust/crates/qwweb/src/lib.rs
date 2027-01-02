//! Blocking operations for a worker thread. The caller owns the installation exclusively.
use qwcore::client::download::{Transfer, safe_path};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

mod archive;
mod art;
mod install;
mod release;
#[cfg(test)]
mod tests;
mod web;
pub use art::{ArtStatus, art_status};
pub use install::{begin_rollback, recover, recovery_pending, rollback};
pub use release::{LIST, PROGRAM, Release, newer_version, parse_release};
pub use web::{Action, Web};

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_owned())
}

fn metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    let meta = match path.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid("reparse point"));
        }
    }
    if !meta.is_file() && !meta.is_dir() {
        return Err(invalid("link or special file"));
    }
    Ok(Some(meta))
}

// Check each level before descending, including dangling links.
fn path(root: &Path, name: &str) -> io::Result<PathBuf> {
    if !safe_path(name) || !metadata(root)?.is_some_and(|m| m.is_dir()) {
        return Err(invalid("unsafe path or missing root"));
    }
    let mut p = root.to_owned();
    let mut parts = name.split('/').peekable();
    while let Some(part) = parts.next() {
        p.push(part);
        let m = metadata(&p)?;
        if parts.peek().is_some() {
            match m {
                None => fs::create_dir(&p)?,
                Some(m) if !m.is_dir() => return Err(invalid("expected directory")),
                _ => {}
            }
        } else if m.is_some_and(|m| !m.is_file()) {
            return Err(invalid("expected regular file"));
        }
    }
    Ok(p)
}

fn write_new(file: &Path, data: &[u8]) -> io::Result<()> {
    let mut out = File::create_new(file)?;
    #[cfg(test)]
    if tests::FULL.get() {
        return Err(io::ErrorKind::StorageFull.into());
    }
    out.write_all(data)?;
    out.sync_all()
}

pub fn save_asset(base: &Path, game: &str, transfer: &Transfer) -> io::Result<()> {
    let (name, data) = transfer
        .complete()
        .ok_or_else(|| invalid("incomplete download"))?;
    let game = if safe_path(game) && !game.contains('/') && !game.eq_ignore_ascii_case("qwnext") {
        game
    } else {
        "qw"
    };
    let target = path(base, &format!("{game}/{name}"))?;
    let temp = path(base, &format!("{game}/{name}.part"))?;
    if temp.try_exists()? {
        fs::remove_file(&temp)?;
    }
    write_new(&temp, data)?;
    fs::rename(temp, target)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    bytes
        .iter()
        .flat_map(|&b| {
            [
                DIGITS[(b >> 4) as usize] as char,
                DIGITS[(b & 15) as usize] as char,
            ]
        })
        .collect()
}

pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn digest(file: &Path, mut check: impl FnMut() -> io::Result<()>) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut input = File::open(file)?;
    let mut buf = [0; 32768];
    loop {
        check()?;
        let n = input.read(&mut buf)?;
        if n == 0 {
            return Ok(hex(&hash.finalize()));
        }
        hash.update(&buf[..n]);
    }
}
