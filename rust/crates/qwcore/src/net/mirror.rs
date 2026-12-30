//! Maps from the web, for when the server does not give them or there is no server, as in a demo.

use std::fmt;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::thread::JoinHandle;
use std::time::Duration;

use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::fs::download::{self, map_file, save_map};

/// Where the maps are, each as ADDRESS + `dm6.bsp`.
pub const MIRRORS: [&str; 1] = ["https://maps.quakeworld.nu/all/"];
/// The largest map from there.
const MOST: u64 = 256 << 20;
const CONNECT: Duration = Duration::from_secs(15);
const WHOLE: Duration = Duration::from_secs(300);

#[derive(Debug)]
pub enum Error {
    /// The name was refused, or what came could not be saved.
    Map(download::Error),
    /// No mirror gave it; what the last one said.
    Mirrors(String),
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Map(e) => write!(f, "{e}"),
            Error::Mirrors(why) => write!(f, "no site has the map: {why}"),
            Error::Cancelled => f.write_str("the download was cancelled"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Map(e) => Some(e),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Shared {
    received: AtomicU64,
    /// 0 = not told.
    total: AtomicU64,
    cancel: AtomicBool,
}

/// A map being fetched into qw/maps by a thread of its own. Dropping it cancels.
pub struct MapFetch {
    name: String,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<Result<(), Error>>>,
}

impl MapFetch {
    /// `name`: as `maps/dm6.bsp`. `mirrors`: usually [`MIRRORS`].
    pub fn start(base: PathBuf, name: &[u8], mirrors: Vec<String>) -> Result<MapFetch, Error> {
        let file = map_file(name).map_err(Error::Map)?.to_owned();
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        let work = move || {
            let mut why = "none is known".to_owned();
            for mirror in mirrors {
                let address = format!("{mirror}{}", file.replace('+', "%2B"));
                match get(&address, &theirs) {
                    Err(e) => why = e.to_string(),
                    Ok(_) if theirs.cancel.load(Relaxed) => return Err(Error::Cancelled),
                    Ok(map) => {
                        let name = format!("maps/{file}");
                        match save_map(&base, b"qw", name.as_bytes(), &map) {
                            // a page that says it is not there
                            Err(e @ download::Error::NotAMap) => why = e.to_string(),
                            done => return done.map_err(Error::Map),
                        }
                    }
                }
                if theirs.cancel.load(Relaxed) {
                    return Err(Error::Cancelled);
                }
            }
            Err(Error::Mirrors(why))
        };
        Ok(MapFetch {
            name: String::from_utf8_lossy(name).into_owned(),
            shared,
            thread: Some(std::thread::spawn(work)),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn received(&self) -> u64 {
        self.shared.received.load(Relaxed)
    }

    pub fn total(&self) -> Option<u64> {
        Some(self.shared.total.load(Relaxed)).filter(|&t| t != 0)
    }

    pub fn cancel(&self) {
        self.shared.cancel.store(true, Relaxed);
    }

    /// How it ended, once. `None` = it goes on, or was told already.
    pub fn poll(&mut self) -> Option<Result<(), Error>> {
        let thread = self.thread.take_if(|t| t.is_finished())?;
        Some(thread.join().unwrap_or(Err(Error::Cancelled)))
    }
}

impl Drop for MapFetch {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(super) fn agent(address: &str) -> Agent {
    // the certificates of the system on Windows, and Mozilla's elsewhere
    let (provider, roots) = if cfg!(windows) {
        (TlsProvider::NativeTls, RootCerts::PlatformVerifier)
    } else {
        (TlsProvider::Rustls, RootCerts::WebPki)
    };
    let tls = TlsConfig::builder().provider(provider).root_certs(roots);
    Agent::config_builder()
        .tls_config(tls.build())
        .https_only(address.starts_with("https:")) // and nobody sends us on to anything else
        .user_agent("qwnext")
        .timeout_connect(Some(CONNECT))
        .timeout_recv_response(Some(CONNECT))
        .timeout_per_read(Some(CONNECT))
        .timeout_global(Some(WHOLE))
        .build()
        .into()
}

/// The file at an address, or as much of it as came before a cancel.
fn get(address: &str, shared: &Shared) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    shared.received.store(0, Relaxed);
    let body = agent(address).get(address).call()?.into_body();
    let total = body.content_length();
    if total.is_some_and(|t| t > MOST) {
        return Err(download::Error::TooLarge.into());
    }
    shared.total.store(total.unwrap_or(0), Relaxed);
    let mut from = body.into_reader();
    let mut out = Vec::new();
    let mut piece = vec![0; 64 << 10];
    while !shared.cancel.load(Relaxed) {
        let size = from.read(&mut piece)?;
        if size == 0 {
            break;
        }
        out.extend(&piece[..size]);
        if out.len() as u64 > MOST {
            return Err(download::Error::TooLarge.into());
        }
        shared.received.store(out.len() as u64, Relaxed);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::Vfs;
    use crate::fs::download::tests::tiny_map;
    use crate::fs::tests::Scratch;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// Answers one request, waiting for `go` before the last byte, and returns the request.
    fn site(
        status: &'static str,
        body: Vec<u8>,
        go: Option<mpsc::Receiver<()>>,
    ) -> (String, JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/all/", listener.local_addr().unwrap());
        let answer = move || {
            let (mut to, _) = listener.accept().unwrap();
            let mut request = [0; 2048];
            let size = to.read(&mut request).unwrap();
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            to.write_all(head.as_bytes()).unwrap();
            let (first, last) = body.split_at(body.len() - 1);
            to.write_all(first).unwrap();
            if let Some(go) = go {
                _ = go.recv();
            }
            _ = to.write_all(last); // the other side may have gone
            String::from_utf8_lossy(&request[..size]).into_owned()
        };
        (address, std::thread::spawn(answer))
    }

    fn end(mut fetch: MapFetch) -> Result<(), Error> {
        loop {
            if let Some(end) = fetch.poll() {
                return end;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn the_second_site_has_it() {
        let base = Scratch::new("mirror");
        let map = tiny_map(200_000);
        let (none, _) = site("404 Not Found", b"no".to_vec(), None);
        let (page, _) = site("200 OK", b"<html>".to_vec(), None);
        let (good, asked) = site("200 OK", map.clone(), None);
        let all = vec![none, page, good];
        end(MapFetch::start(base.0.clone(), b"maps/a+b.bsp", all).unwrap()).unwrap();
        assert_eq!(Vfs::new(&base.0, b"").read("maps/a+b.bsp"), Some(map));
        let asked = asked.join().unwrap();
        assert!(
            asked.starts_with("GET /all/a%2Bb.bsp HTTP/1.1\r\n"),
            "{asked}"
        );
        assert!(
            asked
                .to_ascii_lowercase()
                .contains("user-agent: qwnext\r\n")
        );
    }

    #[test]
    fn nobody_has_it() {
        let base = Scratch::new("nomirror");
        let (none, _) = site("404 Not Found", b"no".to_vec(), None);
        let failed = end(MapFetch::start(base.0.clone(), b"maps/a.bsp", vec![none]).unwrap());
        assert!(matches!(failed, Err(Error::Mirrors(_))));
        assert!(!base.0.join("qw").exists());
        let refused = MapFetch::start(base.0.clone(), b"maps/../a.bsp", Vec::new());
        assert!(matches!(refused, Err(Error::Map(download::Error::Name(_)))));
    }

    #[test]
    fn progress_and_cancel() {
        let base = Scratch::new("cancel");
        let (go, wait) = mpsc::channel();
        let (slow, _) = site("200 OK", tiny_map(100_000), Some(wait));
        let fetch = MapFetch::start(base.0.clone(), b"maps/a.bsp", vec![slow]).unwrap();
        while fetch.received() < 99_999 {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(fetch.total(), Some(100_000));
        fetch.cancel();
        go.send(()).unwrap();
        assert!(matches!(end(fetch), Err(Error::Cancelled)));
        assert!(!base.0.join("qw").exists());
    }
}
