//! Bounded UDP route measurements. Call off the render thread; cancellation is checked per poll.
use super::{
    browser::parse_master_reply,
    route::{ProxyPings, ProxyRoute, parse_ping_status, shortest_route},
    udp::{Addr, UdpSocket, choose_route},
};
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
#[derive(Debug, Default)]
pub struct Routes {
    pub before: f32,
    pub after: f32,
    pub answered: usize,
}
pub fn best_ports(
    socket: &mut UdpSocket,
    to: Addr,
    ports: usize,
    rounds: usize,
    cancel: &AtomicBool,
) -> io::Result<Routes> {
    if !(1..=64).contains(&ports) || !(1..=16).contains(&rounds) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "route measurement size",
        ));
    }
    let mut more = Vec::new();
    for _ in 1..ports {
        more.push(UdpSocket::new()?);
    }
    let mut sum = vec![0.0; ports];
    let mut got = vec![0; ports];
    let mut bytes = Vec::new();
    for round in 0..=rounds {
        let start = Instant::now();
        let mut sent = vec![None; ports];
        let mut waiting = vec![false; ports];
        let mut next = 0;
        let mut left = ports;
        while left != 0
            && start.elapsed() < Duration::from_millis(500)
            && !cancel.load(Ordering::Relaxed)
        {
            if next < ports && start.elapsed() >= Duration::from_millis(next as u64) {
                let channel = if next == 0 { &*socket } else { &more[next - 1] };
                sent[next] = Some(Instant::now());
                waiting[next] = true;
                channel.send(to, b"\xff\xff\xff\xffk\n")?;
                next += 1;
            }
            for i in 0..ports {
                let channel = if i == 0 { &*socket } else { &more[i - 1] };
                let Some(from) = channel.recv(&mut bytes, 0) else {
                    continue;
                };
                if from != to || !waiting[i] {
                    continue;
                }
                let at = if bytes.len() > 4 && bytes[0] == 255 {
                    4
                } else {
                    0
                };
                if bytes.get(at) != Some(&b'l') {
                    continue;
                }
                waiting[i] = false;
                left -= 1;
                if round != 0
                    && let Some(time) = sent[i]
                {
                    got[i] += 1;
                    sum[i] += time.elapsed().as_secs_f32() * 1000.0;
                }
            }
            if left != 0 {
                thread::sleep(Duration::from_millis(1));
            }
        }
        if cancel.load(Ordering::Relaxed) || (round == 0 && left == ports) {
            return Ok(Routes::default());
        }
    }
    let means: Vec<_> = sum
        .iter()
        .zip(&got)
        .map(|(sum, count)| {
            if *count == rounds {
                (sum / rounds as f32).max(0.01)
            } else {
                0.0
            }
        })
        .collect();
    let chosen = choose_route(&means);
    let result = Routes {
        before: means[0],
        after: means[chosen],
        answered: got.iter().filter(|n| **n == rounds).count(),
    };
    if chosen != 0 {
        std::mem::swap(socket, &mut more[chosen - 1]);
    }
    Ok(result)
}
fn listen(
    socket: &UdpSocket,
    ms: u64,
    cancel: &AtomicBool,
    mut got: impl FnMut(Addr, &[u8]) -> bool,
) {
    let until = Instant::now() + Duration::from_millis(ms);
    let mut bytes = Vec::new();
    while !cancel.load(Ordering::Relaxed) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        if let Some(from) = socket.recv(&mut bytes, left.as_millis().clamp(1, 50) as u64)
            && got(from, &bytes)
        {
            break;
        }
    }
}
pub fn find_proxy_route(
    target: Addr,
    known: &mut Vec<Addr>,
    masters: &[String],
    cancel: &AtomicBool,
) -> io::Result<ProxyRoute> {
    let socket = UdpSocket::new()?;
    const STATUS: &[u8] = b"\xff\xff\xff\xffstatus\n";
    if known.is_empty() && !cancel.load(Ordering::Relaxed) {
        let masters: Vec<_> = masters.iter().filter_map(|m| Addr::resolve(m)).collect();
        for master in &masters {
            socket.send(*master, b"c\n")?;
        }
        let mut servers = Vec::new();
        let mut answered = Vec::new();
        listen(&socket, 700, cancel, |from, bytes| {
            if !masters.contains(&from) {
                return false;
            }
            let more = parse_master_reply(bytes);
            if more.is_empty() {
                return false;
            }
            for addr in more {
                if servers.len() < 1024 && !servers.contains(&addr) {
                    servers.push(addr);
                }
            }
            if !answered.contains(&from) {
                answered.push(from);
            }
            answered.len() == masters.len()
        });
        let mut collect = |from: Addr, bytes: &[u8]| {
            if bytes
                .windows(b"\\*version\\qwfwd".len())
                .any(|s| s == b"\\*version\\qwfwd")
                && known.len() < 128
                && servers.contains(&from)
                && !known.contains(&from)
            {
                known.push(from);
            }
            false
        };
        for addr in &servers {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            socket.send(*addr, STATUS)?;
            listen(&socket, 1, cancel, &mut collect);
        }
        listen(&socket, 400, cancel, collect);
    }
    let mut proxies: Vec<_> = known
        .iter()
        .take(128)
        .map(|addr| ProxyPings {
            proxy: *addr,
            ping: -1.0,
            reach: Vec::new(),
        })
        .collect();
    let mut direct = -1.0;
    for round in 0..3 {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let count = proxies.len();
        let mut measurement = ProxyRound {
            target,
            proxies: &mut proxies,
            direct: &mut direct,
            sent: vec![None; count + 1],
            received: vec![false; count + 1],
            waiting: count + 1,
        };
        for i in 0..=count {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let to = if i == count {
                target
            } else {
                measurement.proxies[i].proxy
            };
            if round < 2 && i < count && measurement.proxies[i].reach.is_empty() {
                socket.send(to, b"\xff\xff\xff\xffpingstatus")?;
            }
            measurement.sent[i] = Some(Instant::now());
            socket.send(to, STATUS)?;
            listen(&socket, 1, cancel, |from, bytes| {
                measurement.answer(from, bytes) && round == 2
            });
        }
        listen(&socket, 400, cancel, |from, bytes| {
            measurement.answer(from, bytes) && round == 2
        });
    }
    Ok(shortest_route(target, direct, &proxies, 3.0))
}

struct ProxyRound<'a> {
    target: Addr,
    proxies: &'a mut [ProxyPings],
    direct: &'a mut f32,
    sent: Vec<Option<Instant>>,
    received: Vec<bool>,
    waiting: usize,
}
impl ProxyRound<'_> {
    fn answer(&mut self, from: Addr, bytes: &[u8]) -> bool {
        let count = self.proxies.len();
        for i in 0..=count {
            let to = if i == count {
                self.target
            } else {
                self.proxies[i].proxy
            };
            let Some(time) = self.sent[i] else {
                continue;
            };
            if from != to || !bytes.starts_with(b"\xff\xff\xff\xffn") {
                continue;
            }
            if bytes.get(5) != Some(&b'\\') {
                if i < count {
                    let reach = parse_ping_status(bytes);
                    if !reach.is_empty() {
                        self.proxies[i].reach = reach;
                    }
                }
                return false;
            }
            if self.received[i] {
                return false;
            }
            self.received[i] = true;
            self.waiting -= 1;
            let ms = time.elapsed().as_secs_f32() * 1000.0;
            let ping = if i == count {
                &mut *self.direct
            } else {
                &mut self.proxies[i].ping
            };
            if *ping < 0.0 || ms < *ping {
                *ping = ms;
            }
            break;
        }
        self.waiting == 0
    }
}
