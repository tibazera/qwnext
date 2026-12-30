//! Asynchronous DNS and budgeted UDP server-browser refresh.
use super::{
    browser::{ServerInfo, parse_master_reply, parse_status_reply},
    udp::{Addr, UdpSocket},
};
use std::{
    collections::HashMap,
    io,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};
struct Asked {
    masters: Vec<Addr>,
    favourites: Vec<ServerInfo>,
}
#[derive(Default)]
pub struct ServerBrowser {
    socket: Option<UdpSocket>,
    masters: Vec<Addr>,
    servers: Vec<ServerInfo>,
    index: HashMap<Addr, usize>,
    sent_at: Vec<Option<f64>>,
    started_at: Option<f64>,
    asked: Option<Receiver<Asked>>,
    busy: bool,
}
impl ServerBrowser {
    pub fn servers(&self) -> &[ServerInfo] {
        &self.servers
    }
    pub fn busy(&self) -> bool {
        self.busy
    }
    pub fn refresh(&mut self, masters: Vec<String>, favourites: Vec<String>) -> io::Result<()> {
        self.servers.clear();
        self.index.clear();
        self.sent_at.clear();
        self.masters.clear();
        self.started_at = None;
        self.asked = None;
        self.busy = false;
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("qwnext-browser-dns".into())
            .spawn(move || {
                let masters = masters.iter().filter_map(|s| Addr::resolve(s)).collect();
                let favourites = favourites
                    .into_iter()
                    .filter_map(|named| {
                        Addr::resolve(&named).map(|addr| ServerInfo {
                            addr,
                            named,
                            ping_ms: -1,
                            ..ServerInfo::default()
                        })
                    })
                    .collect();
                let _ = tx.send(Asked {
                    masters,
                    favourites,
                });
            })?;
        self.asked = Some(rx);
        self.busy = true;
        Ok(())
    }
    pub fn poll(&mut self, now_ms: f64) -> io::Result<()> {
        if !self.busy || !now_ms.is_finite() {
            return Ok(());
        }
        if let Some(receiver) = &self.asked {
            let found = match receiver.try_recv() {
                Ok(found) => found,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => {
                    self.busy = false;
                    self.asked = None;
                    return Err(io::Error::other("browser DNS worker stopped"));
                }
            };
            self.asked = None;
            self.masters = found.masters;
            for server in found.favourites {
                if self.servers.len() >= 1024 {
                    break;
                }
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    self.index.entry(server.addr)
                {
                    entry.insert(self.servers.len());
                    self.servers.push(server);
                    self.sent_at.push(None);
                }
            }
            self.busy = !self.masters.is_empty() || !self.servers.is_empty();
            if !self.busy {
                return Ok(());
            }
            let fresh = UdpSocket::new()?;
            for master in &self.masters {
                fresh.send(*master, b"c\n")?;
            }
            self.socket = Some(fresh);
        }
        let started = *self.started_at.get_or_insert(now_ms);
        let Some(socket) = &self.socket else {
            return Ok(());
        };
        let mut bytes = Vec::new();
        let mut received = 0;
        let mut master_replies = 0;
        while received < 256 && master_replies < 4 {
            let Some(from) = socket.recv(&mut bytes, 0) else {
                break;
            };
            received += 1;
            if self.masters.contains(&from) {
                master_replies += 1;
                for address in parse_master_reply(&bytes) {
                    if self.servers.len() >= 1024 {
                        break;
                    }
                    if let std::collections::hash_map::Entry::Vacant(entry) =
                        self.index.entry(address)
                    {
                        entry.insert(self.servers.len());
                        self.servers.push(ServerInfo {
                            addr: address,
                            ping_ms: -1,
                            ..ServerInfo::default()
                        });
                        self.sent_at.push(None);
                    }
                }
            } else if let Some(&i) = self.index.get(&from)
                && let Some(sent) = self.sent_at[i]
                && self.servers[i].ping_ms < 0
                && parse_status_reply(&bytes, &mut self.servers[i])
            {
                self.servers[i].ping_ms = ((now_ms - sent) as i32).max(1);
            }
        }
        let mut last = started;
        let mut sent = 0;
        for (server, at) in self.servers.iter().zip(&mut self.sent_at) {
            if at.is_none() && sent < 16 {
                socket.send(server.addr, b"\xff\xff\xff\xffstatus 55\n")?;
                *at = Some(now_ms);
                sent += 1;
            }
            last = last.max(at.unwrap_or(now_ms));
        }
        let capped = received >= 256 || master_replies >= 4;
        if (!capped && now_ms - last > 2500.0) || now_ms - last > 10000.0 {
            self.busy = false;
        }
        Ok(())
    }
}
