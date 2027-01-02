use super::*;

pub const PROGRAM: &str = if cfg!(windows) {
    "qwnext.exe"
} else {
    "qwnext.x86_64"
};
pub const LIST: &str = if cfg!(windows) {
    "update.txt"
} else {
    "update-linux.txt"
};

#[derive(Debug, Default, PartialEq)]
pub struct Release {
    pub version: String,
    pub file: String,
    pub sha256: String,
    pub size: u64,
    pub notes: String,
}

pub fn parse_release(text: &str) -> io::Result<Release> {
    if text.len() > 65536 {
        return Err(invalid("release list too large"));
    }
    let mut r = Release::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(' ') else {
            continue;
        };
        match key {
            "version" => r.version = value.into(),
            "file" => r.file = value.into(),
            "sha256" => r.sha256 = value.into(),
            "size" => r.size = value.parse().map_err(|_| invalid("invalid package size"))?,
            "notes" => {
                r.notes = value
                    .char_indices()
                    .take_while(|(i, c)| i + c.len_utf8() <= 200)
                    .map(|(_, c)| c)
                    .filter(|&c| c >= ' ')
                    .collect()
            }
            _ => {}
        }
    }
    r.validate()?;
    Ok(r)
}

impl Release {
    fn validate(&self) -> io::Result<()> {
        if self.version.is_empty()
            || self.version.len() > 64
            || !self
                .version
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'.')
            || !safe_path(&self.file)
            || self.file.len() > 64
            || self.file.starts_with(['.', '-'])
            || !self
                .file
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || self.size > 1 << 30
        {
            return Err(invalid("invalid release"));
        }
        Ok(())
    }

    pub fn fetch(
        &self,
        web: &Web,
        base: &str,
        root: &Path,
        control: impl FnMut(u64) -> Action,
    ) -> io::Result<()> {
        self.validate()?;
        let target = path(root, "qwnext/update/package")?;
        web.fetch(
            &format!("{base}{}", self.file),
            &target,
            self.size,
            &self.sha256,
            false,
            control,
        )
    }

    pub fn install(&self, root: &Path) -> io::Result<()> {
        self.validate()?;
        recover(root)?;
        let package = path(root, "qwnext/update/package")?;
        let mut file = File::open(&package)?;
        let len = file.metadata()?.len();
        if len > 1 << 30 || (self.size != 0 && len != self.size) {
            return Err(invalid("wrong package size"));
        }
        let mut data = Vec::new();
        data.try_reserve_exact(len as usize)
            .map_err(io::Error::other)?;
        data.resize(len as usize, 0);
        file.read_exact(&mut data)?;
        drop(file);
        if sha256(&data) != self.sha256 {
            return Err(invalid("package changed"));
        }
        let mut tx = crate::install::Transaction::new(root)?;
        crate::archive::unpack(data, |name, bytes, exec| tx.stage(name, bytes, exec))?;
        tx.commit()?;
        let _ = fs::remove_file(package);
        Ok(())
    }
}

pub fn newer_version(there: &str, here: &str) -> bool {
    fn parts(version: &str) -> [u64; 4] {
        let mut nums = [0; 4];
        for (part, n) in version.split('.').zip(&mut nums) {
            *n = part
                .bytes()
                .take_while(u8::is_ascii_digit)
                .fold(0u64, |v, b| {
                    v.saturating_mul(10).saturating_add(u64::from(b - b'0'))
                });
            if cfg!(windows) {
                *n = (*n).min(u32::MAX.into());
            }
        }
        nums
    }
    parts(there) > parts(here)
}

impl Web {
    pub fn check(&self, base: &str, here: &str, again: bool) -> io::Result<Option<Release>> {
        let data = self.list(&format!("{base}{LIST}"))?;
        let r = parse_release(
            std::str::from_utf8(&data).map_err(|_| invalid("invalid release text"))?,
        )?;
        Ok((newer_version(&r.version, here) || (again && r.version == here)).then_some(r))
    }
}
