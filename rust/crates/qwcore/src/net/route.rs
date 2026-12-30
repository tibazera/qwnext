//! `qwfwd` proxy ping parsing and shortest-path selection (at most 2 hops) matching `src/net/route.cpp`.

use crate::net::udp::Addr;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProxyTo {
    pub to: Addr,
    pub ms: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProxyPings {
    pub proxy: Addr,
    pub ping: f32,
    pub reach: Vec<ProxyTo>,
}
impl Default for ProxyPings {
    fn default() -> Self {
        Self {
            proxy: Addr::default(),
            ping: -1.0,
            reach: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProxyRoute {
    pub via: Vec<Addr>,
    pub direct: f32,
    pub best: f32,
}
impl Default for ProxyRoute {
    fn default() -> Self {
        Self {
            via: Vec::new(),
            direct: -1.0,
            best: -1.0,
        }
    }
}

/// Parses a `pingstatus` reply (`\xff\xff\xff\xffn` + 8-byte `(ip, port, ping_le16)` entries).
pub fn parse_ping_status(data: &[u8]) -> Vec<ProxyTo> {
    let mut out = Vec::new();
    if data.len() < 5 || &data[..5] != b"\xff\xff\xff\xffn" {
        return out;
    }
    for chunk in data[5..].as_chunks::<8>().0 {
        let to = Addr {
            ip: [chunk[0], chunk[1], chunk[2], chunk[3]],
            port: [chunk[4], chunk[5]],
        };
        let ms = u16::from_le_bytes([chunk[6], chunk[7]]);
        if ms < 1000 && to.port_host() != 0 {
            out.push(ProxyTo {
                to,
                ms: f32::from(ms),
            });
        }
    }
    out
}

fn ping_to(p: &ProxyPings, to: Addr) -> f32 {
    let mut same = -1.0f32;
    for t in &p.reach {
        if t.to == to {
            return t.ms;
        }
        if t.to.ip == to.ip && (same < 0.0 || t.ms < same) {
            same = t.ms;
        }
    }
    same
}

/// Picks the shortest route to `target` using at most 2 proxies.
/// Direct wins unless a relayed path beats it by more than `gain` ms per hop.
pub fn shortest_route(target: Addr, direct: f32, proxies: &[ProxyPings], gain: f32) -> ProxyRoute {
    let mut r = ProxyRoute {
        via: Vec::new(),
        direct,
        best: direct,
    };
    let mut cost = if direct < 0.0 { f32::MAX } else { direct };
    let mut consider = |ms: f32, via: Vec<Addr>| {
        let c = ms + gain * (via.len() as f32);
        if c < cost {
            cost = c;
            r.best = ms;
            r.via = via;
        }
    };
    for (i, a) in proxies.iter().enumerate() {
        if a.ping < 0.0 {
            continue;
        }
        let last = ping_to(a, target);
        if last >= 0.0 {
            consider(a.ping + last, vec![a.proxy]);
        }
        for (j, b) in proxies.iter().enumerate() {
            if i == j {
                continue;
            }
            let between = ping_to(a, b.proxy);
            let last_b = ping_to(b, target);
            if between >= 0.0 && last_b >= 0.0 {
                consider(a.ping + between + last_b, vec![a.proxy, b.proxy]);
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ping_status_and_picks_shortest_hop() {
        let target = Addr {
            ip: [1, 2, 3, 4],
            port: 27500u16.to_be_bytes(),
        };
        let proxy_a = Addr {
            ip: [5, 6, 7, 8],
            port: 30000u16.to_be_bytes(),
        };
        let mut pkt = Vec::from(&b"\xff\xff\xff\xffn"[..]);
        pkt.extend_from_slice(&target.ip);
        pkt.extend_from_slice(&target.port);
        pkt.extend_from_slice(&20u16.to_le_bytes());
        let reach = parse_ping_status(&pkt);
        assert_eq!(reach.len(), 1);
        assert_eq!(reach[0].ms, 20.0);

        let route = shortest_route(
            target,
            80.0,
            &[ProxyPings {
                proxy: proxy_a,
                ping: 15.0,
                reach,
            }],
            3.0,
        );
        assert_eq!(route.via, vec![proxy_a]);
        assert_eq!(route.best, 35.0);
    }
}
