//! Datagrams over IPv4, which is all that QuakeWorld speaks.

use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

/// What comes before the text of a packet that belongs to no connection.
pub const OUT_OF_BAND: [u8; 4] = [0xff; 4];

/// The address of `HOST` or `HOST:PORT`; without a port it is 27500. Asks the DNS, so it can take long.
pub fn resolve(text: &str) -> Option<SocketAddrV4> {
    let (host, port) = match text.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (text, 27500),
    };
    let mut found = (host, port).to_socket_addrs().ok()?;
    found.find_map(|a| match a {
        SocketAddr::V4(a) => Some(a),
        SocketAddr::V6(_) => None,
    })
}

pub struct Socket {
    socket: UdpSocket,
    buffer: Box<[u8; 65536]>,
}

impl Socket {
    /// `port` 0 = any that is free.
    pub fn open(port: u16) -> io::Result<Socket> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
        socket.set_nonblocking(true)?;
        Ok(Socket {
            socket,
            buffer: Box::new([0; 65536]),
        })
    }

    pub fn send(&self, to: SocketAddrV4, data: &[u8]) {
        // one that does not leave is one lost on the way: the protocol lives with it
        _ = self.socket.send_to(data, to);
    }

    pub fn send_out_of_band(&self, to: SocketAddrV4, text: &[u8]) {
        self.send(to, &[&OUT_OF_BAND, text].concat());
    }

    /// Waits for a datagram, up to `wait`. The system's own timeout is not used: Windows makes a short one half a second.
    pub fn receive(&mut self, wait: Duration) -> Option<(SocketAddrV4, &[u8])> {
        const NAP: Duration = Duration::from_millis(1);
        let start = Instant::now();
        let (from, size) = loop {
            match self.socket.recv_from(&mut self.buffer[..]) {
                Ok((size, SocketAddr::V4(from))) => break (from, size),
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    let left = wait.saturating_sub(start.elapsed());
                    if left.is_zero() {
                        return None;
                    }
                    std::thread::sleep(left.min(NAP));
                }
                // Windows tells here that a packet sent before found nobody
                Err(_) if start.elapsed() < wait => std::thread::sleep(NAP),
                Err(_) => return None,
            }
        };
        Some((from, &self.buffer[..size]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(resolve("127.0.0.1").unwrap().to_string(), "127.0.0.1:27500");
        assert_eq!(resolve("127.0.0.1:28501").unwrap().port(), 28501);
        assert_eq!(resolve("127.0.0.1:x"), None);
    }

    #[test]
    fn a_datagram_there() {
        let (a, mut b) = (Socket::open(0).unwrap(), Socket::open(0).unwrap());
        let port = b.socket.local_addr().unwrap().port();
        assert!(b.receive(Duration::ZERO).is_none());
        a.send_out_of_band(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port), b"hi");
        let (_, data) = b.receive(Duration::from_secs(2)).unwrap();
        assert_eq!(data, b"\xff\xff\xff\xffhi");
    }
}
