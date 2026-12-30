//! QTV: a proxy that sends the game of a server to who only watches, as the bytes of an MVD over TCP. Nothing that it
//! says is trusted: the sizes have limits, and what comes goes through the same reader as a recording.

use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::udp::resolve;
use crate::client::script::to_bytes;
use crate::proto::checksum::{md4, sha3_hex};
use crate::scan::atoi;

pub const PORT: u16 = 28000;
const MAX_NAME: usize = 128;
const MAX_HEADER: usize = 16 * 1024;
/// What may wait to be played.
const MAX_WAITING: usize = 64 * 1024 * 1024;
const MAX_SAID: usize = 8192;
/// The longest command.
pub const MAX_COMMAND: usize = 1000;
/// For the answer to a question, and for the next bytes of a game.
const PATIENCE: Duration = Duration::from_secs(8);
const SILENCE: Duration = Duration::from_secs(30);
/// How long a read waits, and so how late a command may leave.
const NAP: Duration = Duration::from_millis(50);

/// `[STREAM@]HOST[:PORT]`: without a stream the proxy sends the only one that it has.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Address {
    stream: String,
    /// Always with a port.
    host: String,
}

impl Address {
    pub fn parse(text: &str) -> Option<Address> {
        // proxies can be chained: the last one is the host's
        let (stream, host) = match text.rsplit_once('@') {
            Some(("", _)) => return None,
            Some((stream, host)) => (stream, host),
            None => ("", text),
        };
        let named = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b':');
        let plain = |c: u8| c.is_ascii_graphic() && !matches!(c, b'"' | b';' | b'\\');
        let fits = !host.is_empty() && host.len() <= MAX_NAME && stream.len() <= MAX_NAME;
        if !fits || !host.bytes().all(named) || !stream.bytes().all(plain) {
            return None;
        }
        let host = if host.contains(':') {
            host.to_owned()
        } else {
            format!("{host}:{PORT}")
        };
        Some(Address {
            stream: stream.to_owned(),
            host,
        })
    }

    /// It names one of the games of the proxy.
    pub fn has_stream(&self) -> bool {
        !self.stream.is_empty()
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.has_stream() {
            write!(f, "{}@", self.stream)?;
        }
        f.write_str(&self.host)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    NoHost(String),
    NoAnswer(String),
    NotQtv,
    OtherVersion,
    NoGame,
    Locked,
    /// Only with a password in the clear, or with a question too short to hide it.
    UnknownLock,
    /// In the words of the proxy.
    Refused(String),
    /// The game was there, and went away.
    Closed,
    Silent,
    /// It sent more than was played.
    TooMuch,
    Cancelled,
}

impl Error {
    /// A password is missing, or it was wrong.
    pub fn is_locked(&self) -> bool {
        match self {
            Error::Locked => true,
            Error::Refused(why) => why.to_ascii_lowercase().contains("password"),
            _ => false,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::NoHost(host) => return write!(f, "cannot find {host}"),
            Error::NoAnswer(host) => return write!(f, "{host} does not answer"),
            Error::Refused(why) => return write!(f, "QTV: {why}"),
            Error::NotQtv => "this is not a QTV",
            Error::OtherVersion => "this QTV speaks another version",
            Error::NoGame => "the QTV has no such game now",
            Error::Locked => "this QTV asks for a password",
            Error::UnknownLock => "this QTV asks for the password in a way we do not speak",
            Error::Closed => "the QTV ended the transmission",
            Error::Silent => "the QTV stopped sending",
            Error::TooMuch => "the QTV sent more than can be played",
            Error::Cancelled => "cancelled",
        })
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

/// The proof that we know the password; `None`: the proxy wants it in a way that would give it away.
fn proof(way: &str, challenge: &str, password: &str) -> Option<String> {
    if challenge.len() < 8 {
        return None;
    }
    let both = to_bytes(&format!("{challenge}{password}"));
    match way {
        "SHA3_512" => Some(sha3_hex(&both)),
        // no zeros in front, as the servers write it
        "MD4" => Some(md4(&both).map(|word| format!("{word:X}")).concat()),
        _ => None,
    }
}

/// The header that the proxy sends before the game.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    /// The game begins at this byte.
    Begins(usize),
    /// How the password is to be proved.
    Asks { way: String, challenge: String },
}

/// `None`: more of it has to come.
fn read_answer(got: &[u8]) -> Result<Option<Answer>> {
    const HELLO: &[u8] = b"QTVSV ";
    let all = &got[..got.len().min(MAX_HEADER)];
    let begins = all.len().min(HELLO.len());
    if all[..begins] != HELLO[..begins] {
        return Err(Error::NotQtv);
    }
    let Some(end) = all.windows(2).position(|two| two == b"\n\n") else {
        return if got.len() >= MAX_HEADER {
            Err(Error::NotQtv)
        } else {
            Ok(None)
        };
    };
    if atoi(all[..end].get(HELLO.len()..).unwrap_or_default()) != 1 {
        return Err(Error::OtherVersion);
    }
    let (mut way, mut challenge) = (None, String::new());
    for line in all[..end].split(|&c| c == b'\n') {
        let mut parts = line.splitn(2, |&c| c == b':');
        let key = parts.next().unwrap_or_default();
        let value = parts.next().unwrap_or_default().iter().take(200);
        let value: String = value
            .filter(|c| (b' '..127).contains(c))
            .map(|&c| char::from(c))
            .collect();
        let value = value.trim_start().to_owned();
        match key {
            // it has a password, and we offered no way to prove one
            b"PERROR" if value.contains("common auth method") => return Err(Error::Locked),
            b"PERROR" | b"TERROR" => return Err(Error::Refused(value)),
            b"AUTH" if value != "NONE" => way = Some(value),
            b"CHALLENGE" => challenge = value,
            b"BEGIN" => return Ok(Some(Answer::Begins(end + 2))),
            _ => {}
        }
    }
    match way {
        Some(way) => Ok(Some(Answer::Asks { way, challenge })),
        None => Err(Error::NoGame),
    }
}

/// What the program and the thread that listens share.
#[derive(Default)]
struct Shared {
    got: Vec<u8>,
    said: Vec<u8>,
    ended: Option<Error>,
}

#[derive(Default)]
struct Line {
    stop: AtomicBool,
    shared: Mutex<Shared>,
}

impl Line {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        // nobody panics with it, and what is inside stays whole if somebody did
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A game that is coming. A thread listens until this is dropped.
pub struct Stream {
    address: Address,
    line: Arc<Line>,
}

fn is_nothing_yet(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
    )
}

impl Stream {
    /// Asks for the game and waits for the answer, some seconds at most: not for the thread of the window.
    pub fn connect(
        address: &Address,
        name: &str,
        password: &str,
        cancel: &AtomicBool,
    ) -> Result<Stream> {
        let host = &address.host;
        let silent = || Error::NoAnswer(host.clone());
        let place = resolve(host).ok_or_else(|| Error::NoHost(host.clone()))?;
        let mut socket =
            TcpStream::connect_timeout(&SocketAddr::V4(place), PATIENCE).map_err(|_| silent())?;
        let timed = socket
            .set_read_timeout(Some(NAP))
            .and_then(|()| socket.set_write_timeout(Some(PATIENCE)));
        timed.map_err(|_| silent())?;

        let name: String = name
            .chars()
            .filter(|c| !matches!(c, '\\' | '"' | '\n' | '\r'))
            .collect();
        let source = match address.stream.as_str() {
            "" => String::new(),
            stream => format!("SOURCE: {stream}\n"),
        };
        // without the extension line of ezQuake the proxy sends the whole MVD at once, with no questions in between
        let hello = format!("QTV\nVERSION: 1\n{source}USERINFO: \\name\\{name}\n");
        let ways = if password.is_empty() {
            "\n"
        } else {
            "AUTH: SHA3_512\nAUTH: MD4\nAUTH: NONE\n\n"
        };
        let send = |socket: &mut TcpStream, text: String| {
            socket.write_all(&to_bytes(&text)).map_err(|_| silent())
        };
        send(&mut socket, format!("{hello}{ways}"))?;
        let mut proved = password.is_empty();
        let mut head = Vec::new();
        let mut asked = Instant::now();
        let rest = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            if asked.elapsed() > PATIENCE {
                return Err(silent());
            }
            let mut piece = [0; 4096];
            match socket.read(&mut piece) {
                Ok(0) => return Err(Error::Refused(format!("{host} closed the connection"))),
                Ok(size) => head.extend(&piece[..size]),
                Err(e) if is_nothing_yet(&e) => continue,
                Err(_) => return Err(silent()),
            }
            match read_answer(&head)? {
                None => {}
                Some(Answer::Begins(at)) => break head.split_off(at),
                Some(Answer::Asks { .. }) if proved => return Err(Error::Locked),
                Some(Answer::Asks { way, challenge }) => {
                    let proof = proof(&way, &challenge, password).ok_or(Error::UnknownLock)?;
                    let answer = format!("{hello}AUTH: {way}\nPASSWORD: \"{proof}\"\n\n");
                    send(&mut socket, answer)?;
                    proved = true;
                    head.clear();
                    asked = Instant::now();
                }
            }
        };
        let line = Arc::new(Line::default());
        line.shared().got = rest;
        let listener = line.clone();
        std::thread::spawn(move || {
            let why = listen(&listener, socket);
            listener.shared().ended = Some(why);
        });
        Ok(Stream {
            address: address.clone(),
            line,
        })
    }

    pub fn address(&self) -> &Address {
        &self.address
    }

    /// Adds what came to `into`; then why nothing more comes, once that is so.
    pub fn take(&self, into: &mut Vec<u8>) -> Option<Error> {
        let mut shared = self.line.shared();
        into.append(&mut shared.got);
        shared.ended.clone()
    }

    /// A command for the proxy, as `say "hi"`. One that is too long, or one too many at once, is lost.
    pub fn tell(&self, command: &[u8]) {
        let mut shared = self.line.shared();
        if (1..=MAX_COMMAND).contains(&command.len()) && shared.said.len() < MAX_SAID {
            // a length that counts itself, 1 for a command, the text and its zero
            let size = command.len() as u16 + 4;
            shared.said.extend(size.to_le_bytes());
            shared.said.push(1);
            shared.said.extend(command);
            shared.said.push(0);
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.line.stop.store(true, Ordering::Relaxed);
    }
}

fn listen(line: &Line, mut socket: TcpStream) -> Error {
    let mut heard = Instant::now();
    let mut piece = vec![0; 16 * 1024];
    while !line.stop.load(Ordering::Relaxed) {
        let said = std::mem::take(&mut line.shared().said);
        if !said.is_empty() && socket.write_all(&said).is_err() {
            return Error::Closed;
        }
        match socket.read(&mut piece) {
            Ok(0) => return Error::Closed,
            Ok(size) => {
                heard = Instant::now();
                let mut shared = line.shared();
                if shared.got.len() + size > MAX_WAITING {
                    return Error::TooMuch;
                }
                shared.got.extend(&piece[..size]);
            }
            Err(e) if is_nothing_yet(&e) => {
                if heard.elapsed() > SILENCE {
                    return Error::Silent;
                }
            }
            Err(_) => return Error::Closed,
        }
    }
    Error::Cancelled
}

/// A line of those who watch, `#0:qtv_say:#7:viewer: text`, as it is shown. `None`: it is not one.
pub fn chat(text: &str) -> Option<String> {
    let (mut rest, mut game, mut said) = (text, false, None);
    while let Some(after) = rest.strip_prefix('#') {
        let number = after.bytes().take_while(u8::is_ascii_digit).count();
        let Some((name, next)) = after[number..]
            .strip_prefix(':')
            .filter(|_| number > 0)
            .and_then(|s| s.split_once(':'))
        else {
            break;
        };
        let from = &after[number + 1..];
        if name.starts_with("qtv_say") {
            game = name.ends_with("_game");
        } else {
            said = Some(from);
        }
        // after the name comes the text; more of them when proxies are chained
        if said.is_some() && !next.starts_with(" #") {
            break;
        }
        rest = next.strip_prefix(' ').unwrap_or(next);
    }
    let head = if game { "[QTV to the game]" } else { "[QTV]" };
    said.map(|said| format!("{head} {said}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    #[test]
    fn addresses() {
        let read = |text| Address::parse(text).map(|a| a.to_string());
        assert_eq!(read("host").as_deref(), Some("host:28000"));
        assert_eq!(read("4@host:27999").as_deref(), Some("4@host:27999"));
        assert_eq!(read("1@far@near").as_deref(), Some("1@far@near:28000"));
        for bad in ["", "@host", "4@", "a b", "h\"", "1;quit@host", "1\n@host"] {
            assert_eq!(read(bad), None, "{bad}");
        }
        assert_eq!(read(&"a".repeat(129)), None);
    }

    #[test]
    fn answers() {
        let read = |text: &str| read_answer(text.as_bytes());
        assert_eq!(read("QT"), Ok(None));
        assert_eq!(read("QTVSV 1\nBEGIN: x\n"), Ok(None));
        let begins = "QTVSV 1\nBEGIN: x\n\n";
        assert_eq!(read(begins), Ok(Some(Answer::Begins(begins.len()))));
        assert_eq!(read("HTTP/1.1 200 OK\n\n"), Err(Error::NotQtv));
        assert_eq!(read("QTVSV 2\nBEGIN: x\n\n"), Err(Error::OtherVersion));
        assert_eq!(read("QTVSV \n\n"), Err(Error::OtherVersion));
        assert_eq!(read("QTVSV 1\n\n"), Err(Error::NoGame));
        let why = Error::Refused("full".to_owned());
        assert_eq!(read("QTVSV 1\nPERROR: full\n\n"), Err(why));
        let locked = read("QTVSV 1\nPERROR: No common auth method\n\n");
        assert_eq!(locked, Err(Error::Locked));
        assert!(Error::Refused("Bad password".to_owned()).is_locked());
        let asks = Answer::Asks {
            way: "MD4".to_owned(),
            challenge: "abcdefgh".to_owned(),
        };
        let asked = read("QTVSV 1\nAUTH: MD4\nCHALLENGE: abcdefgh\n\n");
        assert_eq!(asked, Ok(Some(asks)));
        let long = format!("QTVSV 1\n{}", "x".repeat(MAX_HEADER));
        assert_eq!(read(&long), Err(Error::NotQtv));
    }

    #[test]
    fn a_password_is_never_sent_as_it_is() {
        assert_eq!(proof("PLAIN", "abcdefgh", "secret"), None);
        assert_eq!(proof("MD4", "short", "secret"), None);
        let sum = proof("SHA3_512", "abcdefgh", "secret").unwrap();
        assert_eq!(sum, sha3_hex(b"abcdefghsecret"));
    }

    #[test]
    fn chat_of_who_watches() {
        let said = "#0:qtv_say:#7:ana: hi there";
        assert_eq!(chat(said).as_deref(), Some("[QTV] ana: hi there"));
        let said = "#0:qtv_say_game:#7:ana: hi";
        assert_eq!(chat(said).as_deref(), Some("[QTV to the game] ana: hi"));
        let said = "#0:qtv_say:#3:proxy: #7:ana: hi";
        assert_eq!(chat(said).as_deref(), Some("[QTV] ana: hi"));
        for other in ["bob: hi", "#", "#1", "#:a:b", "#0:qtv_say:", "#é:a:b"] {
            assert_eq!(chat(other), None, "{other}");
        }
    }

    /// A proxy for one visit: `play` gets what was asked and the socket.
    fn proxy(play: impl FnOnce(String, TcpStream) + Send + 'static) -> (Address, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("2@{}", listener.local_addr().unwrap());
        let work = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let asked = question(&mut socket);
            play(asked, socket);
        });
        (Address::parse(&address).unwrap(), work)
    }

    fn question(socket: &mut TcpStream) -> String {
        let mut asked = Vec::new();
        while !asked.ends_with(b"\n\n") {
            let mut c = [0];
            socket.read_exact(&mut c).unwrap();
            asked.push(c[0]);
        }
        String::from_utf8(asked).unwrap()
    }

    fn connect(to: &Address, password: &str) -> Result<Stream> {
        Stream::connect(to, "a\\b\n", password, &AtomicBool::new(false))
    }

    #[test]
    fn a_whole_visit() {
        let (to, work) = proxy(|asked, mut socket| {
            let hello = "QTV\nVERSION: 1\nSOURCE: 2\nUSERINFO: \\name\\ab\n\n";
            assert_eq!(asked, hello);
            // cut in the middle of the header, and the game in the same piece as its end
            socket.write_all(b"QTVSV 1\nBEG").unwrap();
            std::thread::sleep(Duration::from_millis(80));
            socket.write_all(b"IN: x\n\nabc").unwrap();
            let mut said = [0; 12];
            socket.read_exact(&mut said).unwrap();
            assert_eq!(&said, b"\x0c\x00\x01say \"hi\"\0");
            socket.write_all(b"def").unwrap();
        });
        let stream = connect(&to, "").unwrap();
        stream.tell(b"");
        stream.tell(&[b'x'; MAX_COMMAND + 1]);
        stream.tell(b"say \"hi\"");
        let mut got = Vec::new();
        let why = loop {
            if let Some(why) = stream.take(&mut got) {
                break why;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!((&got[..], why), (&b"abcdef"[..], Error::Closed));
        work.join().unwrap();
    }

    #[test]
    fn a_locked_visit() {
        let serve = |good: bool| {
            proxy(move |asked, mut socket| {
                assert!(asked.contains("AUTH: SHA3_512\n"));
                let ask = b"QTVSV 1\nAUTH: SHA3_512\nCHALLENGE: 12345678\n\n";
                socket.write_all(ask).unwrap();
                let asked = question(&mut socket);
                let sum = sha3_hex(b"12345678pass");
                assert_eq!(asked.contains(&format!("PASSWORD: \"{sum}\"\n")), good);
                let answer = if good {
                    "BEGIN: x"
                } else {
                    "PERROR: Bad password"
                };
                let answer = format!("QTVSV 1\n{answer}\n\n");
                socket.write_all(answer.as_bytes()).unwrap();
            })
        };
        let (to, work) = serve(true);
        assert!(connect(&to, "pass").is_ok());
        work.join().unwrap();
        let (to, work) = serve(false);
        assert!(connect(&to, "wrong").err().unwrap().is_locked());
        work.join().unwrap();
    }

    #[test]
    fn nobody_there() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = port.local_addr().unwrap().to_string();
        drop(port);
        let to = Address::parse(&address).unwrap();
        assert_eq!(connect(&to, "").err(), Some(Error::NoAnswer(address)));
        let (to, work) = proxy(|_, _| {});
        assert!(matches!(connect(&to, ""), Err(Error::Refused(_))));
        work.join().unwrap();
    }
}
