use super::*;
use std::time::Duration;
use ureq::{
    Agent, Body,
    http::Response,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

#[derive(Default)]
pub struct Web {
    #[cfg(test)]
    pub(crate) loopback: Option<std::net::SocketAddrV4>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Continue,
    Pause,
    Cancel,
}

impl Action {
    pub(crate) fn check(self, part: Option<&Path>) -> io::Result<()> {
        match self {
            Self::Continue => Ok(()),
            Self::Pause => Err(io::Error::other("paused")),
            Self::Cancel => {
                if let Some(p) = part
                    && p.try_exists()?
                {
                    fs::remove_file(p)?;
                }
                Err(io::Error::other("cancelled"))
            }
        }
    }
}

impl Web {
    fn agent(&self, url: &str, seconds: u64, redirects: u32) -> io::Result<Agent> {
        let https = url.starts_with("https://");
        #[cfg(test)]
        let local = self.loopback.is_some_and(|addr| {
            *addr.ip() == std::net::Ipv4Addr::LOCALHOST
                && url.starts_with(&format!("http://{addr}/"))
        });
        #[cfg(not(test))]
        let local = false;
        if !https && !local {
            return Err(invalid("HTTPS required"));
        }
        let mut config = Agent::config_builder()
            .https_only(https)
            .user_agent("QWNext")
            .max_redirects(if local { 0 } else { redirects })
            .http_status_as_error(false)
            .timeout_global((seconds != 0).then(|| Duration::from_secs(seconds)))
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_per_read(Some(Duration::from_secs(60)))
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            );
        if local {
            config = config.proxy(None);
        }
        Ok(config.build().into())
    }

    /// GET, or POST a JSON body. Never forwards the request to a redirect.
    pub fn request(&self, url: &str, json: Option<&str>) -> io::Result<(u16, Vec<u8>)> {
        let agent = self.agent(url, 10, 0)?;
        let response = match json {
            Some(body) => agent
                .post(url)
                .header("Content-Type", "application/json")
                .send(body),
            None => agent.get(url).call(),
        }
        .map_err(io::Error::other)?;
        Ok((response.status().as_u16(), bounded(response, 1 << 20)?))
    }

    pub(crate) fn list(&self, url: &str) -> io::Result<Vec<u8>> {
        let response = self
            .agent(url, 20, 5)?
            .get(url)
            .call()
            .map_err(io::Error::other)?;
        if response.status() != 200 {
            return Err(invalid("release list unavailable"));
        }
        bounded(response, 65536)
    }

    pub(crate) fn fetch(
        &self,
        url: &str,
        target: &Path,
        size: u64,
        hash: &str,
        art: bool,
        mut control: impl FnMut(u64) -> Action,
    ) -> io::Result<()> {
        let agent = self.agent(url, if art { 0 } else { 900 }, 5)?;
        let limit = if size == 0 { 1 << 30 } else { size };
        let part = target.with_added_extension("part");
        let mut offset = metadata(&part)?.map_or(0, |m| m.len());
        if offset > limit {
            fs::remove_file(&part)?;
            offset = 0;
        }
        let mut idle = 0;
        let mut resumed = false;
        loop {
            control(offset).check(Some(&part))?;
            if offset != 0
                && (offset == size
                    || size == 0 && digest(&part, || control(offset).check(Some(&part)))? == hash)
            {
                break;
            }
            let mut req = agent.get(url).header("Accept-Encoding", "identity");
            if offset != 0 {
                req = req.header("Range", format!("bytes={offset}-"));
            }
            let mut res = match req.call() {
                Ok(r) => r,
                Err(e) => {
                    idle += 1;
                    if idle >= 3 {
                        return Err(io::Error::other(e));
                    }
                    continue;
                }
            };
            let headers = res.headers();
            if headers.get_all("Content-Range").iter().count() > 1 {
                return Err(invalid("ambiguous range"));
            }
            let length = headers
                .get("Content-Length")
                .map(|h| {
                    h.to_str()
                        .ok()
                        .and_then(|v| v.parse::<u64>().ok())
                        .ok_or_else(|| invalid("bad length"))
                })
                .transpose()?;
            let before = offset;
            let mut total = size;
            match res.status().as_u16() {
                200 => {
                    offset = 0;
                    if headers.contains_key("Content-Range") {
                        return Err(invalid("unexpected range"));
                    }
                }
                206 if offset != 0 => {
                    let range = headers
                        .get("Content-Range")
                        .and_then(|h| h.to_str().ok())
                        .ok_or_else(|| invalid("missing range"))?;
                    total = range
                        .split_once('/')
                        .and_then(|(_, n)| n.parse().ok())
                        .ok_or_else(|| invalid("bad range"))?;
                    if total <= offset
                        || total > limit
                        || (size != 0 && total != size)
                        || range != format!("bytes {offset}-{}/{total}", total - 1)
                    {
                        return Err(invalid("range does not match partial file"));
                    }
                }
                s => return Err(io::Error::other(format!("download HTTP {s}"))),
            }
            if length.is_some_and(|n| n > limit - offset || (total != 0 && n != total - offset)) {
                return Err(invalid("wrong download length"));
            }
            if offset == 0 && part.try_exists()? {
                fs::remove_file(&part)?;
            }
            let mut file = if offset == 0 {
                File::create_new(&part)?
            } else {
                // A partial left by another process might be a hard link.
                if !resumed {
                    let copy = part.with_added_extension("copy");
                    if metadata(&copy)?.is_some() {
                        fs::remove_file(&copy)?;
                    }
                    let mut fresh = File::create_new(&copy)?;
                    io::copy(&mut File::open(&part)?.take(offset), &mut fresh)?;
                    fresh.sync_all()?;
                    drop(fresh);
                    fs::rename(copy, &part)?;
                }
                fs::OpenOptions::new().append(true).open(&part)?
            };
            resumed = true;
            if file.metadata()?.len() != offset {
                return Err(invalid("partial file changed"));
            }
            let mut reader = res.body_mut().as_reader();
            let mut buf = [0; 32768];
            let finished = loop {
                match reader.read(&mut buf) {
                    Ok(0) if total == 0 || offset == total => {
                        file.sync_all()?;
                        break true;
                    }
                    Ok(0) | Err(_) => break false,
                    Ok(n) => {
                        if n as u64 > limit - offset || (total != 0 && n as u64 > total - offset) {
                            return Err(invalid("download too large"));
                        }
                        file.write_all(&buf[..n])?;
                        offset += n as u64;
                        let action = control(offset);
                        if action != Action::Continue {
                            if action == Action::Pause {
                                file.sync_all()?;
                            }
                            drop(file);
                            return action.check(Some(&part));
                        }
                    }
                }
            };
            if finished {
                break;
            }
            idle = if offset > before { 0 } else { idle + 1 };
            if idle >= 3 {
                return Err(io::Error::other("download stalled"));
            }
        }
        if digest(&part, || control(offset).check(Some(&part)))? != hash {
            fs::remove_file(&part)?;
            return Err(invalid("SHA-256 mismatch"));
        }
        fs::rename(part, target)
    }
}

fn bounded(mut response: Response<Body>, max: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(max + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > max {
        return Err(invalid("response too large"));
    }
    Ok(data)
}
