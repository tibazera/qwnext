//! Cancellable QTV TCP transport; parsing/auth lives in qtv.rs.
use super::{
    qtv::{QtvAddress, QtvAnswer},
    udp::Addr,
};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Line {
    got: Vec<u8>,
    outgoing: Vec<u8>,
    error: String,
    over: bool,
}
struct Shared {
    line: Mutex<Line>,
    stop: AtomicBool,
}
pub struct QtvStream {
    shared: Arc<Shared>,
}
impl QtvStream {
    pub fn connect(to: QtvAddress, name: String, password: String) -> io::Result<Self> {
        let text = if to.stream.is_empty() {
            to.host.clone()
        } else {
            format!("{}@{}", to.stream, to.host)
        };
        let to = QtvAddress::parse(&text)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid QTV address"))?;
        let shared = Arc::new(Shared {
            line: Mutex::new(Line::default()),
            stop: AtomicBool::new(false),
        });
        let worker = Arc::clone(&shared);
        thread::Builder::new()
            .name("qwnext-qtv".into())
            .spawn(move || {
                let result = run(&worker, &to, &name, &password);
                let mut line = worker.line.lock().unwrap_or_else(|p| p.into_inner());
                if let Err(error) = result {
                    line.error = error.to_string();
                }
                line.over = true;
            })?;
        Ok(Self { shared })
    }
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self {
            shared: Arc::new(Shared {
                line: Mutex::new(Line {
                    got: bytes,
                    over: true,
                    ..Line::default()
                }),
                stop: AtomicBool::new(false),
            }),
        }
    }
    pub fn take(&self, into: &mut Vec<u8>) {
        let mut line = self.shared.line.lock().unwrap_or_else(|p| p.into_inner());
        into.append(&mut line.got);
    }
    pub fn tell(&self, command: &[u8]) {
        if command.is_empty() || command.len() > 1000 {
            return;
        }
        let mut line = self.shared.line.lock().unwrap_or_else(|p| p.into_inner());
        if line.outgoing.len() >= 8192 {
            return;
        }
        let size = (command.len() + 4) as u16;
        line.outgoing.extend_from_slice(&size.to_le_bytes());
        line.outgoing.push(1);
        line.outgoing.extend_from_slice(command);
        line.outgoing.push(0);
    }
    pub fn over(&self) -> bool {
        self.shared
            .line
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .over
    }
    pub fn error(&self) -> String {
        self.shared
            .line
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .error
            .clone()
    }
}
impl Drop for QtvStream {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}
fn temporary(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted | io::ErrorKind::TimedOut
    )
}
fn run(shared: &Shared, to: &QtvAddress, name: &str, password: &str) -> io::Result<()> {
    let address = Addr::resolve(&to.host)
        .ok_or_else(|| io::Error::other(format!("cannot find {}", to.host)))?;
    if shared.stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut stream = TcpStream::connect_timeout(&address.to_v4().into(), Duration::from_secs(8))?;
    stream.set_read_timeout(Some(Duration::from_millis(50)))?;
    stream.set_write_timeout(Some(Duration::from_millis(50)))?;
    let name: String = name
        .chars()
        .filter(|c| !matches!(c, '\\' | '"' | '\n' | '\r'))
        .collect();
    let source = if to.stream.is_empty() {
        String::new()
    } else {
        format!("SOURCE: {}\n", to.stream)
    };
    let hello = format!("QTV\nVERSION: 1\n{source}USERINFO: \\name\\{name}\n");
    let mut ask = format!(
        "{hello}{}",
        if password.is_empty() {
            "\n"
        } else {
            "AUTH: SHA3_512\nAUTH: MD4\nAUTH: NONE\n\n"
        }
    )
    .into_bytes();
    let mut sent = 0;
    let mut begun = false;
    let mut proved = false;
    let mut head = Vec::new();
    let mut heard = Instant::now();
    let mut buf = [0; 16384];
    while !shared.stop.load(Ordering::Relaxed) {
        if begun && sent == ask.len() {
            let mut line = shared.line.lock().unwrap_or_else(|p| p.into_inner());
            ask = std::mem::take(&mut line.outgoing);
            sent = 0;
        }
        if heard.elapsed() > Duration::from_secs(if begun { 30 } else { 8 }) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                if begun {
                    "the QTV stopped sending"
                } else {
                    "QTV does not answer"
                },
            ));
        }
        if sent < ask.len() {
            match stream.write(&ask[sent..]) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "QTV closed while sending",
                    ));
                }
                Ok(n) => sent += n,
                Err(e) if temporary(&e) => {}
                Err(e) => return Err(e),
            }
        }
        let length = match stream.read(&mut buf) {
            Ok(0) => {
                return if begun {
                    Ok(())
                } else {
                    Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "QTV closed the connection",
                    ))
                };
            }
            Ok(n) => n,
            Err(e) if temporary(&e) => {
                continue;
            }
            Err(e) => return Err(e),
        };
        heard = Instant::now();
        let payload = if begun {
            &buf[..length]
        } else {
            head.extend_from_slice(&buf[..length]);
            let Some(answer) = QtvAnswer::read(&head) else {
                continue;
            };
            if !answer.auth.is_empty() && !password.is_empty() && !proved {
                let proof = answer.reply(password);
                if proof.is_empty() {
                    return Err(io::Error::other("unsupported QTV password method"));
                }
                ask =
                    format!("{hello}AUTH: {}\nPASSWORD: \"{proof}\"\n\n", answer.auth).into_bytes();
                sent = 0;
                proved = true;
                head.clear();
                continue;
            }
            if !answer.error.is_empty() {
                return Err(io::Error::other(answer.error));
            }
            begun = true;
            head.get(answer.rest..)
                .ok_or_else(|| io::Error::other("invalid QTV payload offset"))?
        };
        let mut line = shared.line.lock().unwrap_or_else(|p| p.into_inner());
        if line.got.len() + payload.len() > 64 * 1024 * 1024 {
            return Err(io::Error::other("the game stopped reading the QTV"));
        }
        line.got.extend_from_slice(payload);
    }
    Ok(())
}
