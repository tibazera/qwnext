//! Keep one transfer across signons so stale out-of-band blocks can be dropped.
use crate::proto::svc::Download;

pub const MAX_SIZE: usize = 64 << 20;

pub fn safe_path(name: &str) -> bool {
    crate::fs::safe_relative_path(name)
        && name.split('/').all(|part| {
            let base = part
                .split('.')
                .next()
                .unwrap_or_default()
                .trim_end()
                .to_ascii_lowercase();
            !part.ends_with(['.', ' '])
                && part.len() <= 255
                && part
                    .bytes()
                    .all(|b| (32..127).contains(&b) && !b"<>\"|?*~".contains(&b))
                && !matches!(
                    base.as_str(),
                    "nul" | "prn" | "con" | "aux" | "conin$" | "conout$"
                )
                && !matches!(
                    base.as_bytes(),
                    [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
                )
        })
}

pub fn valid_name(name: &str) -> bool {
    [("maps/", ".bsp"), ("skins/", ".pcx"), ("progs/", ".mdl")]
        .iter()
        .any(|&(dir, ext)| {
            name.strip_prefix(dir)
                .and_then(|s| s.strip_suffix(ext))
                .is_some_and(|stem| {
                    !stem.is_empty()
                        && !stem.ends_with('.')
                        && stem
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b))
                })
        })
        && safe_path(name)
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    Ignored,
    Progress,
    Next,
    Complete(Option<String>),
}

impl Reply {
    /// Reliable command, sent after saving a completed file.
    pub fn command(&self) -> Option<&str> {
        match self {
            Self::Next => Some("nextdl"),
            Self::Complete(command) => command.as_deref(),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Transfer {
    module: Option<super::csqc::Offer>,
    number: i32,
    name: String,
    bytes: Vec<u8>,
    received: usize,
    percent: u8,
    asked: Vec<i64>,
    cursor: usize,
    active: bool,
    classic: bool,
    done: bool,
}

impl Transfer {
    pub fn start(&mut self, name: &str) -> Result<String, &'static str> {
        if !valid_name(name) {
            return Err("invalid download name");
        }
        *self = Self {
            number: self.number,
            name: name.into(),
            active: true,
            ..Self::default()
        };
        Ok(format!("download {name}"))
    }

    pub(super) fn module(&mut self, offer: super::csqc::Offer) -> String {
        let cmd = format!("download {}", offer.remote());
        *self = Self {
            number: self.number,
            name: offer.path(),
            module: Some(offer),
            active: true,
            ..Default::default()
        };
        cmd
    }
    pub fn percent(&self) -> u8 {
        self.percent
    }
    pub fn complete(&self) -> Option<(&str, &[u8])> {
        self.done.then_some((&self.name, &self.bytes))
    }
    pub fn cancel(&mut self) -> &'static str {
        *self = Self {
            number: self.number,
            ..Self::default()
        };
        "stopdownload"
    }

    pub fn on_message(
        &mut self,
        msg: &Download,
        oob: Option<i32>,
        version: &str,
    ) -> Result<Reply, &'static str> {
        if !self.active
            || oob.is_some_and(|n| {
                n != self.number || self.asked.is_empty() || !matches!(msg, Download::Chunk { .. })
            })
        {
            return Ok(Reply::Ignored);
        }
        let result = self.receive(msg, version);
        if result.is_err() || self.done {
            self.active = false;
        }
        result
    }

    fn receive(&mut self, msg: &Download, version: &str) -> Result<Reply, &'static str> {
        match msg {
            Download::Classic {
                size,
                percent,
                data,
            } => {
                if *size == -1 {
                    return Err("file not found");
                }
                if !self.asked.is_empty()
                    || *size as usize != data.len()
                    || *percent > 100
                    || data.len() > MAX_SIZE - self.received
                {
                    return Err("invalid classic download");
                }
                self.classic = true;
                self.bytes
                    .try_reserve(data.len())
                    .map_err(|_| "download allocation failed")?;
                self.bytes.extend_from_slice(data);
                self.received += data.len();
                self.percent = *percent;
                if *percent != 100 {
                    return Ok(Reply::Next);
                }
            }
            Download::Announcement { total, chunk, .. } => {
                if *chunk >= 0 || !self.asked.is_empty() || self.classic {
                    return Err("unexpected announcement");
                }
                match *total {
                    -2 => return Err("server denied download"),
                    -3 => return Err("server cancelled download"),
                    ..0 => return Err("file not found"),
                    _ => self.number = self.number.wrapping_add(1),
                }
                let size = *total as usize;
                if size == 0 || size > MAX_SIZE {
                    return Err("invalid download size");
                }
                self.bytes
                    .try_reserve_exact(size)
                    .map_err(|_| "download allocation failed")?;
                self.bytes.resize(size, 0);
                self.asked.resize(size.div_ceil(1024), 0);
                return Ok(Reply::Progress);
            }
            Download::Chunk { chunk, data } => {
                let i = *chunk as usize;
                let Some(time) = self.asked.get_mut(i) else {
                    return Ok(Reply::Ignored);
                };
                if *time < 0 {
                    return Ok(Reply::Ignored);
                }
                if data.len() != 1024 {
                    return Err("short chunk");
                }
                *time = -1;
                let start = i * 1024;
                let len = (self.bytes.len() - start).min(1024);
                self.bytes[start..start + len].copy_from_slice(&data[..len]);
                self.received += len;
                self.percent = (self.received as u64 * 100 / self.bytes.len() as u64) as u8;
                if self.received != self.bytes.len() {
                    return Ok(Reply::Progress);
                }
            }
        }
        let valid = if let Some(offer) = &self.module {
            offer.matches(&self.bytes)
        } else if self.name.starts_with("maps/") {
            crate::fs::valid_bsp(&self.bytes)
        } else if self.name.starts_with("skins/") {
            crate::world::mdl::load_pcx_skin(&self.bytes, 296, 194).is_some()
        } else {
            crate::world::mdl::load_mdl(&self.bytes).is_some()
        };
        if !valid {
            return Err("invalid downloaded asset");
        }
        self.done = true;
        Ok(Reply::Complete((!self.asked.is_empty()).then(|| {
            if version.contains("MVDSV") || version.starts_with("EZQUAKE ") {
                format!("nextdl -1 100 {}", self.number)
            } else {
                "stopdownload".into()
            }
        })))
    }

    /// Unreliable commands for the next outgoing packet.
    pub fn due(&mut self, now_ms: i64) -> Vec<String> {
        let mut out = Vec::new();
        if !self.active {
            return out;
        }
        let start = self.cursor;
        for n in 0..self.asked.len() {
            let i = (start + n) % self.asked.len();
            let time = &mut self.asked[i];
            if *time < 0 || (*time != 0 && now_ms.saturating_sub(*time) < 1000) {
                continue;
            }
            *time = now_ms.max(1);
            out.push(format!("nextdl {i} {} {}", self.percent, self.number));
            self.cursor = i + 1;
            if out.len() == 30 {
                break;
            }
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_order_and_retry() {
        let mut t = Transfer::default();
        let start = Download::Announcement {
            chunk: -1,
            total: 1025,
            name: b"../ignored".to_vec(),
        };
        let mut first = vec![0; 1024];
        first[0] = 29;
        let first = Download::Chunk {
            chunk: 0,
            data: first,
        };
        let last = Download::Chunk {
            chunk: 1,
            data: vec![1; 1024],
        };
        assert_eq!(t.start("maps/a.bsp").as_deref(), Ok("download maps/a.bsp"));
        assert_eq!(t.on_message(&first, None, ""), Ok(Reply::Ignored));
        assert_eq!(t.on_message(&start, None, ""), Ok(Reply::Progress));
        assert_eq!(t.due(0), ["nextdl 0 0 1", "nextdl 1 0 1"]);
        assert_eq!(t.on_message(&last, Some(0), ""), Ok(Reply::Ignored));
        assert_eq!(t.on_message(&last, Some(1), ""), Ok(Reply::Progress));
        assert_eq!(t.on_message(&last, None, ""), Ok(Reply::Ignored));
        assert!(t.due(1000).is_empty());
        assert_eq!(t.due(1001), ["nextdl 0 0 1"]);
        assert_eq!(
            t.on_message(&first, None, "MVDSV"),
            Ok(Reply::Complete(Some("nextdl -1 100 1".into())))
        );
        assert_eq!(
            t.complete()
                .map(|(name, data)| (name, data.len(), data.last().copied())),
            Some(("maps/a.bsp", 1025, Some(1)))
        );
        assert!(t.due(5000).is_empty());
        t.cancel();
        assert!(t.start("progs/rocket.mdl").is_ok());
        assert!(
            t.on_message(
                &Download::Announcement {
                    chunk: -1,
                    total: 31744,
                    name: vec![]
                },
                None,
                ""
            )
            .is_ok()
        );
        assert_eq!(t.due(0).len(), 30);
        assert_eq!(t.due(0), ["nextdl 30 0 2"]);
        assert!(t.on_message(&start, None, "").is_err());
        assert!(t.due(3000).is_empty());
    }

    #[test]
    fn classic_and_limits() {
        let mut t = Transfer::default();
        for name in ["maps/a;b.bsp", "skins/x.pcx\n", "progs/aux.mdl", "../a.bsp"] {
            assert!(t.start(name).is_err());
        }
        for total in [-3, -2, -1, 0, 67108865, i32::MAX] {
            assert!(t.start("maps/a.bsp").is_ok());
            assert!(
                t.on_message(
                    &Download::Announcement {
                        chunk: -1,
                        total,
                        name: vec![]
                    },
                    None,
                    ""
                )
                .is_err()
            );
        }
        assert!(t.start("maps/a.bsp").is_ok());
        assert_eq!(
            t.on_message(
                &Download::Classic {
                    size: 1,
                    percent: 1,
                    data: vec![29]
                },
                None,
                ""
            ),
            Ok(Reply::Next)
        );
        assert_eq!(
            t.on_message(
                &Download::Classic {
                    size: 123,
                    percent: 100,
                    data: vec![0; 123]
                },
                None,
                ""
            ),
            Ok(Reply::Complete(None))
        );
        assert_eq!(t.percent(), 100);
        assert!(t.start("skins/a.pcx").is_ok());
        assert!(
            t.on_message(
                &Download::Classic {
                    size: 1,
                    percent: 100,
                    data: vec![0]
                },
                None,
                ""
            )
            .is_err()
        );
        assert!(t.complete().is_none());
    }
}
