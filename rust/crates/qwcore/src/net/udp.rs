//! IPv4 address representation, non-blocking UDP socket, and route selection matching `src/net/udp.h`.

use std::fmt;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket as StdUdpSocket};
use std::time::Duration;

/// IPv4 endpoint stored in network byte order (`ip` octets and big-endian `port`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Addr {
    pub ip: [u8; 4],
    pub port: [u8; 2],
}

impl Addr {
    pub fn from_v4(addr: SocketAddrV4) -> Self {
        Self {
            ip: addr.ip().octets(),
            port: addr.port().to_be_bytes(),
        }
    }

    pub fn to_v4(self) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::from(self.ip), u16::from_be_bytes(self.port))
    }

    pub fn port_host(self) -> u16 {
        u16::from_be_bytes(self.port)
    }

    pub fn ip_u32_ne(self) -> u32 {
        u32::from_ne_bytes(self.ip)
    }

    pub fn key(self) -> u64 {
        (u64::from(u32::from_be_bytes(self.ip)) << 16) | u64::from(self.port_host())
    }

    /// Resolves a `host:port` string to an IPv4 address.
    pub fn resolve(hostport: &str) -> Option<Self> {
        let target = if hostport.contains(':') {
            hostport.to_owned()
        } else {
            format!("{hostport}:27500")
        };
        let mut addrs = target.to_socket_addrs().ok()?;
        addrs.find_map(|sa| match sa {
            SocketAddr::V4(v4) => Some(Self::from_v4(v4)),
            SocketAddr::V6(_) => None,
        })
    }
}

impl fmt::Display for Addr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{}.{}.{}:{}",
            self.ip[0],
            self.ip[1],
            self.ip[2],
            self.ip[3],
            self.port_host()
        )
    }
}

/// Safe non-blocking / bounded-timeout IPv4 UDP socket.
pub struct UdpSocket {
    inner: StdUdpSocket,
}

impl UdpSocket {
    pub fn new() -> io::Result<Self> {
        let inner = StdUdpSocket::bind("0.0.0.0:0")?;
        inner.set_nonblocking(true)?;
        Ok(Self { inner })
    }

    pub fn bind_port(port: u16) -> io::Result<Self> {
        Self::bind_v4(Ipv4Addr::UNSPECIFIED, port)
    }

    pub fn bind_loopback(port: u16) -> io::Result<Self> {
        Self::bind_v4(Ipv4Addr::LOCALHOST, port)
    }

    fn bind_v4(ip: Ipv4Addr, port: u16) -> io::Result<Self> {
        let inner = StdUdpSocket::bind(SocketAddrV4::new(ip, port))?;
        inner.set_nonblocking(true)?;
        Ok(Self { inner })
    }

    pub fn send(&self, to: Addr, data: &[u8]) -> io::Result<usize> {
        self.inner.send_to(data, SocketAddr::V4(to.to_v4()))
    }
    pub fn local_addr(&self) -> io::Result<Addr> {
        match self.inner.local_addr()? {
            SocketAddr::V4(v4) => Ok(Addr::from_v4(v4)),
            _ => Err(io::Error::other("expected IPv4 socket")),
        }
    }

    pub fn recv(&self, out: &mut Vec<u8>, timeout_ms: u64) -> Option<Addr> {
        if timeout_ms == 0 {
            self.inner.set_nonblocking(true).ok()?;
        } else {
            self.inner.set_nonblocking(false).ok()?;
            self.inner
                .set_read_timeout(Some(Duration::from_millis(timeout_ms)))
                .ok()?;
        }
        let mut buf = [0u8; 65536];
        match self.inner.recv_from(&mut buf) {
            Ok((n, SocketAddr::V4(v4))) => {
                out.clear();
                out.extend_from_slice(&buf[..n]);
                Some(Addr::from_v4(v4))
            }
            _ => None,
        }
    }
}

/// Chooses the best source-port route from mean ping values (`0.0` = packet loss).
/// Keeps index `0` unless another port improves ping by at least a full millisecond.
pub fn choose_route(means: &[f32]) -> usize {
    let Some(&first) = means.first() else {
        return 0;
    };
    let mut best = 0usize;
    let mut best_ms = if first > 0.0 { first } else { f32::INFINITY };
    for (i, &ms) in means.iter().enumerate().skip(1) {
        if ms > 0.0 && ms < best_ms {
            best = i;
            best_ms = ms;
        }
    }
    if best != 0 && first > 0.0 && first - best_ms < 1.0 {
        0
    } else {
        best
    }
}

/// Returns a currently free UDP port on `127.0.0.1`, or `0` on failure.
pub fn free_udp_port() -> u16 {
    StdUdpSocket::bind("127.0.0.1:0")
        .and_then(|s| s.local_addr())
        .map(|a| a.port())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addr_format_and_route_choice() {
        let a = Addr {
            ip: [127, 0, 0, 1],
            port: 27500u16.to_be_bytes(),
        };
        assert_eq!(a.to_string(), "127.0.0.1:27500");
        assert_eq!(choose_route(&[20.0, 19.5, 19.2]), 0);
        assert_eq!(choose_route(&[20.0, 18.9, 17.5]), 2);
        assert_eq!(choose_route(&[0.0, 25.0]), 1);
    }

    #[test]
    fn udp_loopback_round_trip() {
        let port = free_udp_port();
        assert_ne!(port, 0);
        let server = UdpSocket::bind_port(port);
        let client = UdpSocket::new();
        assert!(server.is_ok() && client.is_ok());
        if let (Ok(srv), Ok(cli)) = (server, client) {
            let dst = Addr {
                ip: [127, 0, 0, 1],
                port: port.to_be_bytes(),
            };
            assert_eq!(cli.send(dst, b"ping").ok(), Some(4));
            let mut out = Vec::new();
            assert!(srv.recv(&mut out, 200).is_some());
            assert_eq!(out, b"ping");
        }
    }
}
