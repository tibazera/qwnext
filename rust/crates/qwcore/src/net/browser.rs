//! The list of servers: asks the masters for addresses, then each server for its status, whose round trip is the ping.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use super::qtv;
use super::udp::{OUT_OF_BAND, Socket, resolve};
use crate::proto::info;
use crate::proto::text::readable;
use crate::scan::Scan;

/// Those that answered in 2026-12.
pub const MASTERS: [&str; 3] = [
    "master.quakeworld.nu:27000",
    "qwmaster.fodquake.net:27000",
    "master.quakeservers.net:27000",
];

/// The search ends this long after the last question.
const PATIENCE: Duration = Duration::from_millis(2500);
const MAX_SERVERS: usize = 1024;
/// For each [`Browser::poll`], so that no flood stops a frame. A reply of a master can have 11 thousand addresses.
const QUESTIONS: usize = 16;
/// All at once they would wait for each other on the way, and the times would tell nothing.
const QUESTIONS_A_SECOND: f64 = 250.0;
const PACKETS: usize = 256;
const MASTER_REPLIES: usize = 4;
/// Bits: serverinfo, players, spectators, teams, QTV.
const STATUS: &[u8] = b"status 55\n";
const MAX_PEOPLE: usize = 64;
const MAX_RULES: usize = 128;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub team: String,
    pub frags: i32,
    pub ping: i32,
    /// Shirt and trousers, 0 to 34.
    pub colors: [i32; 2],
    pub spectator: bool,
}

/// What a server says of itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub name: String,
    pub map: String,
    /// "1on1", "4on4", "ffa"...
    pub mode: String,
    /// Of KTX: "Standby", "5 min left".
    pub match_status: String,
    /// Players by frags, then the spectators.
    pub people: Vec<Person>,
    /// The whole serverinfo.
    pub rules: BTreeMap<String, String>,
    pub players: usize,
    pub max_players: usize,
    /// Where its game can be watched without going in.
    pub qtv: Option<qtv::Address>,
}

#[derive(Clone, Debug)]
pub struct Server {
    pub address: SocketAddrV4,
    /// A favourite kept by name: "quake.example:27500".
    pub named: Option<String>,
    asked: Option<Instant>,
    pub ping: Option<Duration>,
    /// Empty until it answers.
    pub status: Status,
}

impl Server {
    fn new(address: SocketAddrV4, named: Option<String>) -> Server {
        Server {
            address,
            named,
            asked: None,
            ping: None,
            status: Status::default(),
        }
    }
}

/// Whether a public master may send us there: not to private, local or reserved addresses.
fn is_public(ip: Ipv4Addr) -> bool {
    !matches!(
        ip.octets(),
        [0 | 10 | 127 | 224.., ..]
            | [100, 64..128, ..]
            | [169, 254, ..]
            | [172, 16..32, ..]
            | [192, 168, ..]
            | [192, 0, 0 | 2, _]
            | [192, 88, 99, _]
            | [198, 18 | 19, ..]
            | [198, 51, 100, _]
            | [203, 0, 113, _]
    )
}

/// The addresses of a master's reply.
pub fn parse_master(data: &[u8]) -> Vec<SocketAddrV4> {
    let list = data
        .strip_prefix(&OUT_OF_BAND)
        .and_then(|rest| rest.strip_prefix(b"d\n"));
    let (entries, rest) = list.unwrap_or_default().as_chunks::<6>();
    if !rest.is_empty() {
        return Vec::new();
    }
    entries
        .iter()
        .map(|&[a, b, c, d, high, low]| {
            SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), u16::from_be_bytes([high, low]))
        })
        .filter(|a| a.port() != 0 && is_public(*a.ip()))
        .collect()
}

/// A whole number within limits; anything else is 0.
fn number(text: &[u8], limits: std::ops::RangeInclusive<usize>) -> usize {
    let value = std::str::from_utf8(text).ok().and_then(|t| t.parse().ok());
    value.filter(|v| limits.contains(v)).unwrap_or(0)
}

/// `ID FRAGS TIME PING "NAME" "SKIN" TOP BOTTOM "TEAM"`; a spectator's name starts with `\s\`.
fn parse_person(line: &[u8]) -> Option<Person> {
    let mut parts = line.split(|&c| c == b'"');
    let numbers = parts.next().filter(|n| !n.is_empty())?;
    let name = parts.next()?;
    parts.next()?; // so that the name has its end
    let skin = parts.next();
    let after_skin = parts.next();
    let team = after_skin.and_then(|_| parts.next());
    let team = team.filter(|_| parts.next().is_some());
    let spectator = name.strip_prefix(b"\\s\\");
    let mut person = Person {
        name: readable(spectator.unwrap_or(name)),
        team: readable(team.unwrap_or_default()),
        spectator: spectator.is_some(),
        ..Default::default()
    };
    // the frags of a spectator may be an "S"
    let mut numbers = Scan(numbers);
    if numbers.int().is_some()
        && let Some(frags) = numbers.int()
    {
        person.frags = frags;
        if numbers.int().is_some() {
            person.ping = numbers.int().unwrap_or(0);
        }
    }
    let mut colors = Scan(skin.and(after_skin).unwrap_or_default());
    if let (Some(top), Some(bottom)) = (colors.int(), colors.int()) {
        person.colors = [top, bottom].map(|c| c.clamp(0, 34));
    }
    Some(person)
}

/// `qtv NUMBER "NAME" "STREAM@HOST:PORT" WATCHERS`: asked for with the 32 of the question.
fn parse_qtv(line: &[u8]) -> Option<qtv::Address> {
    let mut parts = line.rsplit(|&c| c == b'"');
    parts.next()?;
    let address = std::str::from_utf8(parts.next()?).ok()?;
    parts.next()?; // so that there was a quote before it
    qtv::Address::parse(address).filter(qtv::Address::has_stream)
}

/// The reply to "status". `None` = it is not one, or not of a real server.
pub fn parse_status(data: &[u8]) -> Option<Status> {
    let text = data.strip_prefix(&OUT_OF_BAND)?.strip_prefix(b"n")?;
    let mut lines = text.split(|&c| c == b'\n');
    let about = lines.next().filter(|l| l.starts_with(b"\\"))?;
    let value = |key: &[u8]| info::get(about, key);
    let max_players = number(value(b"maxclients"), 1..=255);
    if max_players == 0 {
        return None;
    }
    let teamplay = number(value(b"teamplay"), 0..=1 << 20) > 0;
    let rules: BTreeMap<String, String> = info::pairs(about)
        .take(MAX_RULES)
        .map(|(key, value)| (readable(key), readable(value)))
        .collect();
    let mode = match max_players {
        2 => "1on1",
        _ if !teamplay => "ffa",
        4 => "2on2",
        8 => "4on4",
        _ => "team",
    };
    // KTX says it
    let said = rules.get("mode").filter(|m| (1..=12).contains(&m.len()));
    let mode = said.map_or(mode, String::as_str).to_owned();
    let mut qtv = None;
    let mut people = Vec::new();
    for line in lines {
        if line.starts_with(b"qtv ") {
            qtv = parse_qtv(line).or(qtv);
        } else {
            people.extend(parse_person(line));
        }
    }
    let players = people.iter().filter(|p| !p.spectator).count();
    if players > max_players {
        return None;
    }
    people.truncate(MAX_PEOPLE);
    people.sort_by_key(|p| (p.spectator, std::cmp::Reverse(p.frags)));
    Some(Status {
        name: readable(value(b"hostname")),
        map: readable(value(b"map")),
        mode,
        match_status: readable(value(b"status")),
        people,
        rules,
        players,
        max_players,
        qtv,
    })
}

/// What the DNS answered, from another thread: a slow one would stop the game.
struct Asked {
    masters: Vec<SocketAddrV4>,
    favourites: Vec<(SocketAddrV4, Option<String>)>,
}

/// One search. For another, make another: late replies to this one cannot reach it, for its socket is another.
pub struct Browser {
    socket: Socket,
    addresses: Option<Receiver<Asked>>,
    masters: Vec<SocketAddrV4>,
    servers: Vec<Server>,
    index: HashMap<SocketAddrV4, usize>,
    started: Option<Instant>,
    /// When the first server was asked.
    first: Instant,
    busy: bool,
}

impl Browser {
    /// Both as `HOST:PORT`; what has no address is skipped. The favourites are asked whatever the masters say: they may be in
    /// the local network, or in no master.
    pub fn search(masters: Vec<String>, favourites: Vec<String>) -> std::io::Result<Browser> {
        let (send, addresses) = channel();
        std::thread::spawn(move || {
            let named = |f: String| {
                let address = resolve(&f)?;
                Some((address, (address.to_string() != f).then_some(f)))
            };
            // nobody may be waiting any more
            _ = send.send(Asked {
                masters: masters.iter().filter_map(|m| resolve(m)).collect(),
                favourites: favourites.into_iter().filter_map(named).collect(),
            });
        });
        Ok(Browser {
            socket: Socket::open(0)?,
            addresses: Some(addresses),
            masters: Vec::new(),
            servers: Vec::new(),
            index: HashMap::new(),
            started: None,
            first: Instant::now(),
            busy: true,
        })
    }

    pub fn servers(&self) -> &[Server] {
        &self.servers
    }

    /// Answers may still come.
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    fn add(&mut self, address: SocketAddrV4, named: Option<String>) {
        if self.servers.len() < MAX_SERVERS && !self.index.contains_key(&address) {
            self.index.insert(address, self.servers.len());
            self.servers.push(Server::new(address, named));
        }
    }

    /// Reads what came and asks some more. Does not wait: call it once a frame.
    pub fn poll(&mut self) {
        if !self.busy {
            return;
        }
        if let Some(addresses) = &self.addresses {
            match addresses.try_recv() {
                Ok(asked) => {
                    self.masters = asked.masters;
                    for (address, named) in asked.favourites {
                        self.add(address, named);
                    }
                    for &master in &self.masters {
                        self.socket.send(master, b"c\n");
                    }
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {}
            }
            self.addresses = None;
            self.busy = !self.masters.is_empty() || !self.servers.is_empty();
        }
        let now = Instant::now();
        let started = *self.started.get_or_insert(now);
        let drained = self.receive(now);
        if self.servers.iter().all(|s| s.asked.is_none()) {
            self.first = now;
        }
        let asked = self.servers.iter().filter(|s| s.asked.is_some()).count();
        let due = (now - self.first).as_secs_f64() * QUESTIONS_A_SECOND;
        let due = (due as usize + 1).saturating_sub(asked).min(QUESTIONS);
        let waiting = self.servers.iter_mut().filter(|s| s.asked.is_none());
        for server in waiting.take(due) {
            self.socket.send_out_of_band(server.address, STATUS);
            server.asked = Some(now);
        }
        let last = self.servers.iter().map(|s| s.asked.unwrap_or(now)).max();
        let quiet = now - last.unwrap_or(started).max(started);
        // a flood cannot keep it busy for ever
        if (drained && quiet > PATIENCE) || quiet > PATIENCE * 4 {
            self.busy = false;
        }
    }

    /// False: there may be more waiting.
    fn receive(&mut self, now: Instant) -> bool {
        let mut master_replies = 0;
        for _ in 0..PACKETS {
            if master_replies == MASTER_REPLIES {
                return false;
            }
            let Some((from, data)) = self.socket.receive(Duration::ZERO) else {
                return true;
            };
            if self.masters.contains(&from) {
                master_replies += 1;
                for address in parse_master(data) {
                    self.add(address, None);
                }
            } else if let Some(&i) = self.index.get(&from)
                && let server = &mut self.servers[i]
                && let (Some(asked), None) = (server.asked, server.ping)
                && let Some(status) = parse_status(data)
            {
                server.status = status;
                server.ping = Some(now - asked);
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masters_send_us_only_to_public_places() {
        let mut data = b"\xff\xff\xff\xffd\n".to_vec();
        for ip in [
            [8, 8, 8, 8],
            [10, 0, 0, 1],
            [192, 168, 1, 1],
            [172, 31, 0, 1],
            [100, 64, 0, 1],
        ] {
            data.extend(ip);
            data.extend(27500_u16.to_be_bytes());
        }
        data.extend([8, 8, 4, 4, 0, 0]); // no port
        let found: Vec<_> = parse_master(&data)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(found, ["8.8.8.8:27500"]);
        data.pop();
        assert!(parse_master(&data).is_empty());
    }

    #[test]
    fn the_status_of_a_server() {
        let data = b"\xff\xff\xff\xffn\\hostname\\\xd1\xf5ake\\maxclients\\8\\teamplay\\2\\map\\dm3\\status\\Standby\n\
            1 5 10 26 \"ana\" \"base\" 4 13 \"red\"\n\
            2 S 10 40 \"\\s\\eve\" \"\" 0 0 \"\"\n\
            3 12 10 -13 \"bob\" \"\" 99 -2 \"blue\"\n\
            qtv 1 \"x\" \"4@host:28000\" 3\n\0";
        let s = parse_status(data).unwrap();
        assert_eq!(
            (s.name.as_str(), s.map.as_str(), s.mode.as_str()),
            ("Quake", "dm3", "4on4")
        );
        assert_eq!(
            (s.players, s.max_players, s.match_status.as_str()),
            (2, 8, "Standby")
        );
        let qtv = s.qtv.as_ref().map(ToString::to_string);
        assert_eq!(qtv.as_deref(), Some("4@host:28000"));
        let names: Vec<_> = s.people.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["bob", "ana", "eve"]);
        assert_eq!(
            (s.people[0].frags, s.people[0].ping, s.people[0].colors),
            (12, -13, [34, 0])
        );
        assert_eq!(
            (s.people[1].team.as_str(), s.people[2].spectator),
            ("red", true)
        );
        for end in 0..data.len() {
            _ = parse_status(&data[..end]);
        }
        for bad in [
            "",
            "x",
            "\"host\"",
            "\"@host\"",
            "4@host\"",
            "\"\" \"1@h;quit\" 2",
        ] {
            assert_eq!(parse_qtv(format!("qtv 1 {bad}").as_bytes()), None, "{bad}");
        }
        assert_eq!(parse_status(b"\xff\xff\xff\xffnhello"), None);
        assert_eq!(
            parse_status(
                b"\xff\xff\xff\xffn\\maxclients\\1\n1 1 1 1 \"a\" \"\"\n2 1 1 1 \"b\" \"\"\n"
            ),
            None
        );
    }
}
