//! The way to a server: which of our ports it answers sooner, and whether going by qwfwd proxies (relays that pass QuakeWorld
//! on) is shorter. Each proxy tells its own ping to every server ("pingstatus").

use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::browser::{MASTERS, parse_master};
use super::udp::{OUT_OF_BAND, Socket, resolve};

const STATUS: &[u8] = b"status\n";
const PINGS: &[u8] = b"pingstatus";
/// Of the masters asked for proxies, and proxies kept.
const MOST_SERVERS: usize = 1024;
const MOST_PROXIES: usize = 128;
/// A way must be this much shorter to be taken, for each proxy in it: each is another machine that may fail.
const GAIN: f32 = 3.0;
/// Ports tried, and how many times each is measured.
const PORTS: usize = 24;
const ROUNDS: usize = 4;

/// The pings that a proxy tells: 8 bytes each. Those it cannot reach are left out.
pub fn parse_pings(data: &[u8]) -> Vec<(SocketAddrV4, f32)> {
    let Some(all) = data.strip_prefix(b"\xff\xff\xff\xffn") else {
        return Vec::new();
    };
    let one = |d: &[u8; 8]| {
        let ip = Ipv4Addr::new(d[0], d[1], d[2], d[3]);
        let port = u16::from_be_bytes([d[4], d[5]]);
        let ms = u16::from_le_bytes([d[6], d[7]]);
        (ms < 1000 && port != 0).then(|| (SocketAddrV4::new(ip, port), f32::from(ms)))
    };
    all.as_chunks::<8>().0.iter().filter_map(one).collect()
}

#[derive(Clone, Debug)]
pub struct Proxy {
    pub address: SocketAddrV4,
    /// Ours to it, in ms.
    pub ping: Option<f32>,
    pub reach: Vec<(SocketAddrV4, f32)>,
}

impl Proxy {
    /// To this server, or to another of the same machine.
    fn to(&self, server: SocketAddrV4) -> Option<f32> {
        let same = self.reach.iter().find(|t| t.0 == server);
        let near = self.reach.iter().filter(|t| t.0.ip() == server.ip());
        let near = near.min_by(|a, b| a.1.total_cmp(&b.1));
        same.or(near).map(|t| t.1)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    /// In the order that we pass them; empty = directly.
    pub via: Vec<SocketAddrV4>,
    /// ms; `None`: the server does not answer us.
    pub direct: Option<f32>,
    pub best: Option<f32>,
}

/// The shortest way, with two proxies at most.
pub fn shortest(target: SocketAddrV4, direct: Option<f32>, proxies: &[Proxy]) -> Route {
    let mut route = Route {
        via: Vec::new(),
        direct,
        best: direct,
    };
    let mut cost = direct.unwrap_or(f32::MAX);
    let mut consider = |ms: f32, via: Vec<SocketAddrV4>| {
        let c = ms + GAIN * via.len() as f32;
        if c < cost {
            cost = c;
            route.best = Some(ms);
            route.via = via;
        }
    };
    for a in proxies {
        let Some(ping) = a.ping else { continue };
        if let Some(last) = a.to(target) {
            consider(ping + last, vec![a.address]);
        }
        for b in proxies.iter().filter(|b| b.address != a.address) {
            if let (Some(between), Some(last)) = (a.to(b.address), b.to(target)) {
                consider(ping + between + last, vec![a.address, b.address]);
            }
        }
    }
    route
}

/// Reads packets until the time is over, or `got` says that nothing more is to come.
fn listen(
    socket: &mut Socket,
    time: Duration,
    cancel: &AtomicBool,
    mut got: impl FnMut(SocketAddrV4, &[u8]) -> bool,
) {
    let until = Instant::now() + time;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || cancel.load(Ordering::Relaxed) {
            return;
        }
        if let Some((from, data)) = socket.receive(left.min(Duration::from_millis(50)))
            && got(from, data)
        {
            return;
        }
    }
}

fn millis(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// All the proxies that the masters know.
fn find_proxies(socket: &mut Socket, cancel: &AtomicBool) -> Vec<SocketAddrV4> {
    let mut asked = 0;
    for master in MASTERS {
        if let Some(master) = resolve(master) {
            socket.send(master, b"c\n");
            asked += 1;
        }
    }
    let mut servers: Vec<SocketAddrV4> = Vec::new();
    let mut answered = 0;
    listen(socket, millis(700), cancel, |_, data| {
        let more = parse_master(data);
        if more.is_empty() {
            return false;
        }
        for server in more {
            if servers.len() < MOST_SERVERS && !servers.contains(&server) {
                servers.push(server);
            }
        }
        answered += 1;
        answered == asked
    });
    let mut known: Vec<SocketAddrV4> = Vec::new();
    let mut read = |from: SocketAddrV4, data: &[u8]| {
        let version = b"\\*version\\qwfwd";
        let fits = data.windows(version.len()).any(|w| w == version);
        let new = known.len() < MOST_PROXIES && !known.contains(&from);
        if fits && new && servers.contains(&from) {
            known.push(from);
        }
        false
    };
    for server in &servers {
        socket.send_out_of_band(*server, STATUS);
        listen(socket, millis(1), cancel, &mut read);
    }
    listen(socket, millis(400), cancel, &mut read);
    known
}

/// Asks and measures all of it; takes under three seconds. `known`: the proxies found before, or found now.
pub fn find(
    target: SocketAddrV4,
    known: &mut Vec<SocketAddrV4>,
    cancel: &AtomicBool,
) -> std::io::Result<Route> {
    let mut socket = Socket::open(0)?;
    if known.is_empty() {
        *known = find_proxies(&mut socket, cancel);
    }
    let new = |&address: &SocketAddrV4| Proxy {
        address,
        ping: None,
        reach: Vec::new(),
    };
    let mut proxies: Vec<Proxy> = known.iter().map(new).collect();
    let mut direct: Option<f32> = None;
    // the least of three
    for round in 0..3 {
        let count = proxies.len() + 1;
        let mut sent: Vec<Option<Instant>> = vec![None; count];
        let mut waiting = count;
        for i in 0..=count {
            let mut answer = |from: SocketAddrV4, data: &[u8], sent: &mut Vec<Option<Instant>>| {
                let at = proxies.iter().position(|p| p.address == from);
                let at = at.or((from == target).then_some(count - 1));
                let (Some(at), Some(b'n')) = (at, data.get(4)) else {
                    return false;
                };
                if data.get(5) != Some(&b'\\') {
                    // no serverinfo: the pings
                    let reach = parse_pings(data);
                    if let Some(proxy) = proxies.get_mut(at).filter(|_| !reach.is_empty()) {
                        proxy.reach = reach;
                    }
                    return false;
                }
                let Some(left) = sent[at].take() else {
                    return false;
                };
                waiting -= 1;
                let ms = left.elapsed().as_secs_f32() * 1000.0;
                let ping = match proxies.get_mut(at) {
                    Some(proxy) => &mut proxy.ping,
                    None => &mut direct,
                };
                *ping = Some(ping.map_or(ms, |p| p.min(ms)));
                waiting == 0 && round == 2
            };
            if i == count {
                listen(&mut socket, millis(400), cancel, |from, data| {
                    answer(from, data, &mut sent)
                });
                break;
            }
            let to = known.get(i).copied().unwrap_or(target);
            if round < 2 && i + 1 < count {
                socket.send_out_of_band(to, PINGS);
            }
            sent[i] = Some(Instant::now());
            socket.send_out_of_band(to, STATUS);
            listen(&mut socket, millis(1), cancel, |from, data| {
                answer(from, data, &mut sent)
            });
        }
    }
    Ok(shortest(target, direct, &proxies))
}

/// The best of the ports: 0 unless another gains 1 ms. 0 ms = one that lost a packet.
fn choose(means: &[f32]) -> usize {
    let mut best = 0;
    for (i, &mean) in means.iter().enumerate().skip(1) {
        if mean > 0.0 && (means[best] <= 0.0 || mean < means[best]) {
            best = i;
        }
    }
    let first = means.first().copied().unwrap_or_default();
    if best > 0 && first > 0.0 && first - means[best] < 1.0 {
        0
    } else {
        best
    }
}

/// Routers send the ports of one address by different ways: the port that the server answers sooner, and what to tell of it.
pub fn best_port(socket: Socket, to: SocketAddrV4, cancel: &AtomicBool) -> (Socket, String) {
    let mut all = vec![socket];
    all.extend((1..PORTS).filter_map(|_| Socket::open(0).ok()));
    let count = all.len();
    let mut sum = vec![0.0; count];
    let mut got = vec![0; count];
    // the first round only wakes the way up: whoever goes first pays for that
    for round in 0..=ROUNDS {
        let mut sent: Vec<Option<Instant>> = vec![None; count];
        let (mut next, mut left) = (0, count);
        let start = Instant::now();
        while left > 0 && start.elapsed() < millis(500) && !cancel.load(Ordering::Relaxed) {
            // one port a millisecond: all at once they would wait behind each other
            if next < count && start.elapsed() >= millis(next as u64) {
                sent[next] = Some(Instant::now());
                all[next].send_out_of_band(to, b"k\n");
                next += 1;
            }
            let mut quiet = true;
            for (i, socket) in all.iter_mut().enumerate() {
                let Some((from, data)) = socket.receive(Duration::ZERO) else {
                    continue;
                };
                quiet = false;
                let data = data.strip_prefix(&OUT_OF_BAND).unwrap_or(data);
                if from != to || data.first() != Some(&b'l') {
                    continue;
                }
                if let Some(when) = sent[i].take() {
                    left -= 1;
                    if round > 0 {
                        got[i] += 1;
                        sum[i] += when.elapsed().as_secs_f32() * 1000.0;
                    }
                }
            }
            if quiet {
                std::thread::sleep(Duration::from_micros(200));
            }
        }
        if round == 0 && left == count {
            let said = "Best route: this server does not answer pings".to_owned();
            return (all.swap_remove(0), said);
        }
    }
    let mean = |i: usize| match got[i] {
        ROUNDS => (sum[i] / ROUNDS as f32).max(0.01),
        _ => 0.0,
    };
    let means: Vec<f32> = (0..count).map(mean).collect();
    let answered = means.iter().filter(|m| **m > 0.0).count();
    let win = choose(&means);
    let (before, after) = (means[0], means[win]);
    let said = if answered == 0 {
        "Best route: every port lost packets".to_owned()
    } else if win == 0 {
        format!("Best route: {after:.1} ms, the usual port is as good as any ({answered} tried)")
    } else if before <= 0.0 {
        format!("Best route: {after:.1} ms; the usual port was losing packets")
    } else {
        format!("Best route: {after:.1} ms, down from {before:.1} ({answered} ports tried)")
    };
    (all.swap_remove(win), said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(n: u8) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, n), 27500)
    }

    fn proxy(n: u8, ping: f32, reach: &[(u8, f32)]) -> Proxy {
        Proxy {
            address: at(n),
            ping: Some(ping),
            reach: reach.iter().map(|&(n, ms)| (at(n), ms)).collect(),
        }
    }

    #[test]
    fn pings_of_a_proxy() {
        let mut data = b"\xff\xff\xff\xffn".to_vec();
        data.extend([10, 0, 0, 1, 0x6b, 0x6c, 30, 0]);
        data.extend([10, 0, 0, 2, 0x6b, 0x6c, 0xe7, 3]); // 999
        data.extend([10, 0, 0, 3, 0x6b, 0x6c, 0xff, 0xff]); // not reached
        data.extend([1, 2, 3]); // cut
        assert_eq!(parse_pings(&data), [(at(1), 30.0), (at(2), 999.0)]);
        assert!(parse_pings(b"n").is_empty());
    }

    #[test]
    fn the_shortest_way() {
        let proxies = [
            proxy(1, 20.0, &[(9, 60.0), (2, 10.0)]),
            proxy(2, 90.0, &[(9, 20.0)]),
        ];
        let route = shortest(at(9), Some(120.0), &proxies);
        assert_eq!(route.via, [at(1), at(2)]);
        assert_eq!(route.best, Some(50.0));
        // a gain of a few ms is not worth it
        assert!(shortest(at(9), Some(55.0), &proxies).via.is_empty());
        assert_eq!(shortest(at(9), None, &proxies[..1]).via, [at(1)]);
        assert!(shortest(at(8), None, &proxies).best.is_none());
    }

    #[test]
    fn the_best_port() {
        assert_eq!(choose(&[50.0, 49.5, 0.0]), 0);
        assert_eq!(choose(&[50.0, 45.0, 40.0, 0.0]), 2);
        assert_eq!(choose(&[0.0, 45.0]), 1);
        assert_eq!(choose(&[0.0, 0.0]), 0);
    }
}
