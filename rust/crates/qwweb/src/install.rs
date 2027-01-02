use super::*;
use std::collections::HashSet;

const PENDING: &str = "qwnext/update/pending";
const PREVIOUS: &str = "qwnext/update/previous";

fn allowed(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    safe_path(name)
        && !["qwnext", "qwnext/update", "qwnext/configs"].contains(&lower.as_str())
        && !lower.starts_with("qwnext/update/")
        && !lower.starts_with("qwnext/configs/")
}

fn journal(root: &Path, key: &str) -> io::Result<Option<(char, String)>> {
    let p = path(root, key)?;
    let Some(m) = metadata(&p)? else {
        return Ok(None);
    };
    if m.len() > 8 << 20 {
        return Err(invalid("oversized update journal"));
    }
    let s = fs::read_to_string(p)?;
    let (hash, body) = s
        .split_once('\n')
        .ok_or_else(|| invalid("missing journal checksum"))?;
    if sha256(body.as_bytes()) != hash {
        return Err(invalid("damaged update journal"));
    }
    let (slot, lines) = body
        .split_once('\n')
        .ok_or_else(|| invalid("empty journal"))?;
    let slot = match slot {
        "a" => 'a',
        "b" => 'b',
        _ => return Err(invalid("bad update slot")),
    };
    for line in lines.lines() {
        if !line.strip_prefix(['+', '-']).is_some_and(allowed) {
            return Err(invalid("invalid update target"));
        }
    }
    Ok(Some((slot, lines.into())))
}

/// Windows replaces no program that runs, but lets it step aside. The next update of that slot clears it away.
fn put(new: &Path, target: &Path, aside: &Path) -> io::Result<()> {
    match fs::rename(new, target) {
        Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) => {
            if aside.try_exists()? {
                fs::remove_file(aside)?;
            }
            fs::rename(target, aside).map_err(|_| e)?;
            fs::rename(new, target).inspect_err(|_| {
                let _ = fs::rename(aside, target);
            })
        }
        result => result,
    }
}

pub fn recovery_pending(root: &Path) -> io::Result<bool> {
    if !metadata(&root.join("qwnext"))?.is_some_and(|m| m.is_dir())
        || metadata(&root.join("qwnext/update"))?.is_none()
    {
        return Ok(false);
    }
    Ok(metadata(&path(root, PENDING)?)?.is_some())
}

/// Undo any interrupted replacement or rollback before opening game files.
pub fn recover(root: &Path) -> io::Result<()> {
    if !recovery_pending(root)? {
        return Ok(());
    }
    let Some((slot, lines)) = journal(root, PENDING)? else {
        return Ok(());
    };
    for (i, line) in lines.lines().enumerate() {
        let target = path(root, &line[1..])?;
        let work = format!("qwnext/update/{slot}/{i}");
        // The staged name disappears exactly when the replacement succeeds.
        // A program that had stepped aside is missing even then.
        let aside = line.starts_with('+') && !target.try_exists()?;
        if path(root, &format!("{work}.new"))?.try_exists()? && !aside {
            continue;
        }
        if line.starts_with('+') {
            let backup = path(root, &format!("{work}.old"))?;
            if backup.try_exists()? {
                put(&backup, &target, &path(root, &format!("{work}.aside"))?)?;
            }
        } else if target.try_exists()? {
            fs::remove_file(target)?;
        }
        step();
    }
    fs::remove_file(path(root, PENDING)?)?;
    step();
    Ok(())
}

pub fn begin_rollback(root: &Path) -> io::Result<()> {
    if recovery_pending(root)? {
        return Err(invalid("recovery pending"));
    }
    let Some((slot, lines)) = journal(root, PREVIOUS)? else {
        return Err(invalid("no previous version"));
    };
    for (i, line) in lines.lines().enumerate() {
        path(root, &line[1..])?;
        if line.starts_with('+')
            && !path(root, &format!("qwnext/update/{slot}/{i}.old"))?.try_exists()?
        {
            return Err(invalid("missing backup"));
        }
    }
    fs::rename(path(root, PREVIOUS)?, path(root, PENDING)?)?;
    step();
    Ok(())
}

pub fn rollback(root: &Path) -> io::Result<()> {
    begin_rollback(root)?;
    recover(root)
}

pub(super) struct Transaction<'a> {
    root: &'a Path,
    slot: char,
    files: Vec<(PathBuf, PathBuf)>,
    names: HashSet<String>,
    lines: String,
}

impl<'a> Transaction<'a> {
    pub fn new(root: &'a Path) -> io::Result<Self> {
        let slot = if matches!(journal(root, PREVIOUS)?, Some(('a', _))) {
            'b'
        } else {
            'a'
        };
        let work = root.join(format!("qwnext/update/{slot}"));
        if metadata(&work)?.is_some() {
            fs::remove_dir_all(&work)?;
        }
        fs::create_dir(work)?;
        Ok(Self {
            root,
            slot,
            files: Vec::new(),
            names: HashSet::new(),
            lines: format!("{slot}\n"),
        })
    }

    pub fn stage(&mut self, name: &str, data: &[u8], _exec: bool) -> io::Result<()> {
        let key = name.to_ascii_lowercase();
        if key.starts_with("qwnext/configs/") {
            return Ok(());
        }
        if !allowed(name) || !self.names.insert(key) || self.lines.len() + name.len() + 67 > 8 << 20
        {
            return Err(invalid("unsafe or duplicate package entry"));
        }
        let target = path(self.root, name)?;
        let work = format!("qwnext/update/{}/{}", self.slot, self.files.len());
        let new = path(self.root, &format!("{work}.new"))?;
        write_new(&new, data)?;
        #[cfg(unix)]
        if _exec || name == PROGRAM {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&new, fs::Permissions::from_mode(0o755))?;
        }
        step();
        let had = target.try_exists()?;
        if had {
            let backup = path(self.root, &format!("{work}.old"))?;
            let copied = fs::copy(&target, &backup)
                .map_err(|e| io::Error::other(format!("cannot back up {name}: {e}")))?;
            if copied != fs::metadata(&target)?.len() {
                return Err(invalid("incomplete backup"));
            }
            File::options().write(true).open(backup)?.sync_all()?;
            step();
        }
        self.lines.push(if had { '+' } else { '-' });
        self.lines.push_str(name);
        self.lines.push('\n');
        self.files.push((new, target));
        Ok(())
    }

    pub fn commit(mut self) -> io::Result<()> {
        let program = self.root.join(PROGRAM);
        if !self.files.iter().any(|(_, p)| *p == program)
            || !self.files.iter().any(|(_, p)| {
                p.parent()
                    .is_some_and(|dir| dir.starts_with(self.root.join("qwnext/ui")))
            })
        {
            return Err(invalid("missing program or UI"));
        }
        let tmp = path(self.root, &format!("qwnext/update/{}/journal", self.slot))?;
        // Keep the old executable available until all other files are in place.
        self.files.sort_by_key(|(_, target)| *target == program);
        let pending = path(self.root, PENDING)?;
        let previous = path(self.root, PREVIOUS)?;
        write_new(
            &tmp,
            format!("{}\n{}", sha256(self.lines.as_bytes()), self.lines).as_bytes(),
        )?;
        step();
        fs::rename(tmp, &pending)?;
        step();
        let result = (|| {
            for (new, target) in self.files {
                put(&new, &target, &new.with_extension("aside")).map_err(|e| {
                    io::Error::other(format!("cannot replace {}: {e}", target.display()))
                })?;
                step();
            }
            fs::rename(pending, previous)
        })();
        if let Err(e) = result {
            if let Err(back) = recover(self.root) {
                return Err(io::Error::other(format!("{e}, recovery failed: {back}")));
            }
            return Err(e);
        }
        step();
        Ok(())
    }
}

fn step() {
    #[cfg(test)]
    crate::tests::step();
}
