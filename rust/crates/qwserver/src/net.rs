use super::*;
use qwcore::{
    net::{
        netchan::Netchan,
        udp::{Addr, UdpSocket},
    },
    proto::{ReadError, checksum::sequence_crc, entities::Frame, protocol::Usercmd},
};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

#[derive(PartialEq, Eq)]
enum Stage {
    New,
    Sounds(usize),
    Models(usize),
    Pre(usize),
    Spawn,
    Begin,
    Active,
}
struct Peer {
    addr: Addr,
    qport: u16,
    chan: Netchan,
    stage: Stage,
    last: f64,
    credit: f64,
    packets: f64,
    frames: Vec<Option<Frame>>,
    download: Option<(Arc<[u8]>, usize)>,
}
/// In-memory datagram endpoint. Only the embedding application can publish files.
pub struct Host {
    pub server: Server,
    peers: Vec<Option<Peer>>,
    changed: [bool; 32],
    challenges: VecDeque<(Addr, i32, f64)>,
    files: HashMap<String, Arc<[u8]>>,
}
fn oob(bytes: &[u8]) -> Vec<u8> {
    [&[255; 4][..], bytes].concat()
}
fn stuff(b: &mut Writer, s: &str) {
    b.u8(9);
    b.string(s.as_bytes())
}
fn queue(p: &mut Peer, b: &[u8]) -> Result<()> {
    if !b.is_empty() && (p.chan.pending_bytes() + b.len() > 16384 || !p.chan.queue_reliable(b)) {
        return Err(error("reliable overflow"));
    }
    Ok(())
}
fn userinfo(w: &World, i: usize) -> Vec<u8> {
    let mut b = Writer::default();
    b.u8(40);
    b.u8(i as u8);
    b.s32(if w.userinfo[i].is_empty() {
        0
    } else {
        i as i32 + 1
    });
    b.string(&w.userinfo[i]);
    b.bytes
}
fn clean(info: &[u8]) -> Result<Vec<u8>> {
    if info.len() > 196 || info.iter().any(|&c| c < 32 || matches!(c, b'"' | b';')) {
        return Err(error("bad userinfo"));
    }
    let mut out = vec![];
    for (k, val) in info::pairs(info) {
        if k.starts_with(b"_") || k == b"password" || k == b"spectator" {
            continue;
        }
        if !info::set_key(&mut out, &k, &val) {
            return Err(error("invalid userinfo"));
        }
    }
    if !info::pairs(&out).contains_key(b"name".as_slice()) {
        info::set_key(&mut out, b"name", b"unnamed");
    }
    Ok(out)
}
impl Host {
    pub fn new(server: Server) -> Self {
        Self {
            server,
            peers: (0..32).map(|_| None).collect(),
            changed: [false; 32],
            challenges: VecDeque::new(),
            files: HashMap::new(),
        }
    }
    pub fn allow_download(&mut self, path: &str, data: Vec<u8>) -> Result<()> {
        if !qwcore::fs::safe_relative_path(path)
            || data.len() > 16 << 20
            || !["maps/", "sound/", "progs/", "skins/"]
                .iter()
                .any(|p| path.starts_with(p))
            || ![".bsp", ".wav", ".mdl", ".spr", ".pcx"]
                .iter()
                .any(|p| path.ends_with(p))
        {
            return Err(error("download denied"));
        }
        self.files.insert(path.into(), data.into());
        Ok(())
    }
    fn connectionless(&mut self, addr: Addr, data: &[u8]) -> Result<Option<Vec<u8>>> {
        let now = self.server.world.time;
        let text = std::str::from_utf8(
            data.split(|&c| c == 0 || c == 10)
                .next()
                .unwrap_or_default(),
        )
        .map_err(|_| error("bad request"))?;
        let mut args = text.split_whitespace();
        match args.next() {
            Some("ping" | "k") => Ok(Some(oob(b"l"))),
            Some("status") => {
                let w = &self.server.world;
                let mut b = oob(b"n");
                b.extend(&w.serverinfo);
                b.push(10);
                for (i, info) in w.userinfo.iter().enumerate() {
                    if info.is_empty() {
                        continue;
                    }
                    let fields = info::pairs(info);
                    let name = fields
                        .get(b"name".as_slice())
                        .map_or(&[][..], Vec::as_slice);
                    let line = format!(
                        "{} 0 0 0 \"{}\" \"base\" 0 0\n",
                        i + 1,
                        String::from_utf8_lossy(name)
                    );
                    if b.len() + line.len() > 1450 {
                        break;
                    }
                    b.extend(line.as_bytes())
                }
                Ok(Some(b))
            }
            Some("getchallenge") => {
                self.challenges
                    .retain(|&(a, _, t)| a != addr && now - t < 60.);
                if self.challenges.len() >= 1024 {
                    self.challenges.pop_front();
                }
                let n = std::hash::BuildHasher::hash_one(
                    &std::collections::hash_map::RandomState::new(),
                    addr,
                ) as i32
                    & i32::MAX;
                self.challenges.push_back((addr, n, now));
                Ok(Some(oob(format!("c{n}").as_bytes())))
            }
            Some("connect") => {
                if args.next() != Some("28") {
                    return Ok(Some(oob(b"nServer is protocol 28\n")));
                }
                let qport = args
                    .next()
                    .and_then(|x| x.parse::<u16>().ok())
                    .ok_or_else(|| error("bad qport"))?;
                let challenge = args
                    .next()
                    .and_then(|x| x.parse::<i32>().ok())
                    .ok_or_else(|| error("bad challenge"))?;
                let Some(k) = self
                    .challenges
                    .iter()
                    .position(|&(a, n, t)| addr == a && challenge == n && now - t < 60.)
                else {
                    return Ok(Some(oob(b"nBad challenge\n")));
                };
                let raw = text
                    .split('"')
                    .nth(1)
                    .ok_or_else(|| error("missing userinfo"))?;
                let info = clean(raw.as_bytes())?;
                if self
                    .peers
                    .iter()
                    .flatten()
                    .any(|p| p.addr == addr && p.qport == qport)
                {
                    return Ok(Some(oob(b"j")));
                }
                let Some(i) = self.peers.iter().position(Option::is_none) else {
                    return Ok(Some(oob(b"nServer is full\n")));
                };
                self.challenges.remove(k);
                self.server.world.userinfo[i] = info;
                self.peers[i] = Some(Peer {
                    addr,
                    qport,
                    chan: Netchan::new(qport),
                    stage: Stage::New,
                    last: now,
                    credit: 250.,
                    packets: 64.,
                    frames: vec![None; 64],
                    download: None,
                });
                Ok(Some(oob(b"j")))
            }
            _ => Ok(None),
        }
    }
    pub fn frame(&mut self, dt: f64) -> Result<()> {
        self.server.frame(dt)?;
        for i in 0..32 {
            if self.peers[i]
                .as_ref()
                .is_some_and(|p| self.server.world.time - p.last > 65.)
            {
                self.disconnect(i)?
            }
        }
        self.flush()
    }
    fn flush(&mut self) -> Result<()> {
        let w = &mut self.server.world;
        let reliable = std::mem::take(&mut w.reliable);
        let changes: Vec<_> = std::mem::take(&mut self.changed)
            .into_iter()
            .enumerate()
            .filter(|(_, changed)| *changed)
            .map(|(i, _)| userinfo(w, i))
            .collect();
        let mut overflow = Vec::new();
        for (i, p) in self.peers.iter_mut().enumerate() {
            let direct = std::mem::take(&mut w.direct[i]);
            let Some(p) = p else { continue };
            if p.stage != Stage::Active {
                continue;
            }
            if changes
                .iter()
                .chain([&reliable, &direct])
                .any(|msg| queue(p, msg).is_err())
            {
                overflow.push(i)
            }
        }
        for i in overflow {
            self.disconnect(i)?
        }
        Ok(())
    }
    fn disconnect(&mut self, i: usize) -> Result<()> {
        self.peers[i] = None;
        let Server { vm: v, world: w } = &mut self.server;
        let e = i as i32 + 1;
        let result = if w.active[i] {
            physics::call(v, w, e, 0, v.function(b"ClientDisconnect"))
        } else {
            Ok(())
        };
        w.active[i] = false;
        w.userinfo[i].clear();
        self.changed[i] = true;
        w.unreliable[i].clear();
        w.direct[i].clear();
        w.players[i] = Default::default();
        w.strafe[i] = Default::default();
        for f in 0..v.field_words() {
            v.set_ei(e, f, 0)?
        }
        area::link(v, w, e)?;
        result
    }
    pub fn receive(&mut self, addr: Addr, data: &[u8]) -> Result<Option<Vec<u8>>> {
        if data.len() > 1460 {
            return Err(error("oversize packet"));
        }
        if let Some(body) = data.strip_prefix(&[255; 4]) {
            return self.connectionless(addr, body);
        }
        if data.len() < 10 {
            return Err(error("short packet"));
        }
        let port = u16::from_le_bytes([data[8], data[9]]);
        let Some(i) = self.peers.iter().position(|p| {
            p.as_ref()
                .is_some_and(|p| p.addr == addr && p.qport == port)
        }) else {
            return Ok(None);
        };
        let mut p = self.peers[i].take().ok_or_else(|| error("missing peer"))?;
        let elapsed = self.server.world.time - p.last;
        let packets = (p.packets + elapsed * 128.).min(64.);
        if packets < 1. || p.chan.process_client(data).is_none() {
            self.peers[i] = Some(p);
            return Ok(None);
        }
        p.packets = packets - 1.;
        p.credit = (p.credit + elapsed * 1000.).min(250.);
        p.last = self.server.world.time;
        let result = self.payload(i, &mut p, &data[10..]);
        match result {
            Ok(Some(bytes)) => {
                self.peers[i] = Some(p);
                self.flush()?;
                Ok(Some(bytes))
            }
            Ok(None) => {
                self.disconnect(i)?;
                Ok(Some(p.chan.reply(&[2])))
            }
            Err(err) => {
                self.disconnect(i)?;
                Err(err)
            }
        }
    }
    fn payload(&mut self, i: usize, p: &mut Peer, data: &[u8]) -> Result<Option<Vec<u8>>> {
        let mut r = Reader::new(data);
        let mut delta = None;
        let mut moved = false;
        let mut commands = 0;
        while !r.eof() {
            commands += 1;
            if commands > 16 {
                return Err(error("command flood"));
            }
            match r.u8().map_err(bad)? {
                1 => {}
                4 => {
                    let line = r.string().map_err(bad)?;
                    if line.len() > 1024 {
                        return Err(error("command too long"));
                    }
                    let text = std::str::from_utf8(&line).map_err(|_| error("bad command"))?;
                    if text.trim() == "drop" {
                        return Ok(None);
                    }
                    self.command(i, p, text)?
                }
                5 => delta = Some(r.u8().map_err(bad)?),
                3 if !moved => {
                    moved = true;
                    let crc = r.u8().map_err(bad)?;
                    let start = r.position();
                    r.u8().map_err(bad)?;
                    let mut u = Usercmd::default();
                    let mut cmds = [u; 3];
                    for cmd in &mut cmds {
                        read_cmd(&mut r, &mut u).map_err(bad)?;
                        *cmd = u
                    }
                    if crc != sequence_crc(&data[start..r.position()], p.chan.incoming_sequence()) {
                        return Err(error("bad move checksum"));
                    }
                    if p.stage == Stage::Active {
                        let lost = p.chan.dropped().clamp(0, 2) as usize;
                        for &cmd in &cmds[2 - lost..] {
                            if cmd.msec > 0 && p.credit >= f64::from(cmd.msec) {
                                p.credit -= f64::from(cmd.msec);
                                self.server.usercmd(i as i32 + 1, cmd)?
                            }
                        }
                    }
                }
                _ => return Err(error("bad client opcode")),
            }
        }
        let seq = p.chan.outgoing_sequence();
        let mut payload = vec![];
        let mut frame = None;
        if p.stage == Stage::Active {
            let old = delta.and_then(|d| {
                p.frames[usize::from(d) % 64]
                    .as_ref()
                    .filter(|f| f.sequence as u8 == d && seq.wrapping_sub(f.sequence) < 64)
            });
            let (bytes, f) = snapshot::snapshot(&mut self.server, i as i32 + 1, seq, old)?;
            payload = bytes;
            frame = Some(f);
            let events = std::mem::take(&mut self.server.world.unreliable[i]);
            if payload.len() + events.len() <= 1450 {
                payload.extend(events)
            }
        }
        let pkt = p.chan.reply(&payload);
        p.frames[seq as usize % 64] = frame.filter(|_| pkt.ends_with(&payload));
        Ok(Some(pkt))
    }
    pub fn poll(&mut self, socket: &UdpSocket) -> std::io::Result<usize> {
        let mut data = vec![];
        let mut count = 0;
        while count < 64 {
            let Some(addr) = socket.recv(&mut data, 0) else {
                break;
            };
            if let Ok(Some(reply)) = self.receive(addr, &data) {
                socket.send(addr, &reply)?;
            }
            count += 1
        }

        Ok(count)
    }
}
fn bad(_: ReadError) -> VmError {
    error("truncated client message")
}
fn read_cmd(r: &mut Reader, u: &mut Usercmd) -> std::result::Result<(), ReadError> {
    let mask = r.u8()?;
    for (i, bit) in [1, 128, 2].into_iter().enumerate() {
        if mask & bit != 0 {
            u.angles[i] = r.angle(true)?
        }
    }
    if mask & 4 != 0 {
        u.forward = r.s16()?
    }
    if mask & 8 != 0 {
        u.side = r.s16()?
    }
    if mask & 16 != 0 {
        u.up = r.s16()?
    }
    if mask & 32 != 0 {
        u.buttons = r.u8()?
    }
    if mask & 64 != 0 {
        u.impulse = r.u8()?
    }
    u.msec = i32::from(r.u8()?);
    Ok(())
}
fn list(b: &mut Writer, op: u8, items: &[Vec<u8>], start: usize) -> usize {
    b.u8(op);
    b.u8(start as u8);
    let mut end = start;
    for item in items.iter().skip(start + 1) {
        if b.bytes.len() > 725 {
            break;
        }
        b.string(item);
        end += 1;
    }
    b.u8(0);
    let next = if end + 1 < items.len() { end } else { 0 };
    b.u8(next as u8);
    next
}
impl Host {
    fn command(&mut self, i: usize, p: &mut Peer, text: &str) -> Result<()> {
        let mut args = text.split_whitespace();
        let cmd = args.next().unwrap_or_default();
        let Server { vm: v, world: w } = &mut self.server;
        let e = i as i32 + 1;
        let mut b = Writer::default();
        if matches!(
            cmd,
            "soundlist" | "modellist" | "prespawn" | "spawn" | "begin"
        ) && args.next() != Some("1")
        {
            return Err(error("wrong spawncount"));
        }
        let index = |s: Option<&str>| s.and_then(|s| s.parse::<usize>().ok());
        match (&p.stage, cmd) {
            (Stage::New, "new") => {
                b.u8(11);
                b.s32(28);
                b.s32(1);
                b.string(b"qw");
                b.u8(i as u8);
                b.string(w.map.as_bytes());
                for x in w.movevars {
                    b.f32(x)
                }
                stuff(
                    &mut b,
                    &format!(
                        "fullserverinfo \"{}\"\n",
                        String::from_utf8_lossy(&w.serverinfo)
                    ),
                );
                p.stage = Stage::Sounds(0)
            }
            (Stage::Sounds(n), "soundlist") if index(args.next()) == Some(*n) => {
                let next = list(&mut b, 46, &w.sounds, *n);
                p.stage = if next == 0 {
                    Stage::Models(0)
                } else {
                    Stage::Sounds(next)
                }
            }
            (Stage::Models(n), "modellist") if index(args.next()) == Some(*n) => {
                let next = list(&mut b, 45, &w.models, *n);
                p.stage = if next == 0 {
                    Stage::Pre(0)
                } else {
                    Stage::Models(next)
                }
            }
            (Stage::Pre(n), "prespawn") if index(args.next()) == Some(*n) => {
                if *n == 0 {
                    let check = args
                        .next()
                        .and_then(|s| s.parse::<i32>().ok())
                        .ok_or_else(|| error("missing map checksum"))?
                        as u32;
                    if check != w.checksums.checksum && check != w.checksums.checksum2 {
                        return Err(error("map checksum mismatch"));
                    }
                }
                let data = w.signon.get(*n).ok_or_else(|| error("bad signon index"))?;
                let next = *n + 1;
                queue(p, data)?;
                if next < w.signon.len() {
                    stuff(&mut b, &format!("cmd prespawn 1 {next}\n"));
                    p.stage = Stage::Pre(next)
                } else {
                    stuff(&mut b, "cmd spawn 1 0\n");
                    p.stage = Stage::Spawn
                }
            }
            (Stage::Spawn, "spawn") => {
                for (j, info) in w.userinfo.iter().enumerate() {
                    if !info.is_empty() {
                        queue(p, &userinfo(w, j))?
                    }
                }
                for (j, style) in w.styles.iter().enumerate() {
                    if !style.is_empty() {
                        b.u8(12);
                        b.u8(j as u8);
                        b.string(style);
                        queue(p, &b.bytes)?;
                        b.bytes.clear()
                    }
                }
                stuff(&mut b, "skins\n");
                p.stage = Stage::Begin;
            }
            (Stage::Begin, "begin") => {
                w.active[i] = true;
                self.changed[i] = true;
                p.stage = Stage::Active;
                let name = info::pairs(&w.userinfo[i])
                    .remove(b"name".as_slice())
                    .unwrap_or_default();
                let h = v.new_string(name)?;
                v.set_ei(e, v.field(b"netname"), h)?;
                v.set_ef(e, v.field(b"colormap"), e as f32)?;
                physics::call(v, w, e, 0, v.function(b"SetNewParms"))?;
                for (j, parm) in w.parms[i].iter_mut().enumerate() {
                    let g = v.global(format!("parm{}", j + 1).as_bytes());
                    if g >= 0 {
                        *parm = v.f(g)?
                    }
                }
                physics::call(v, w, e, 0, v.function(b"ClientConnect"))?;
                let put = v.function(b"PutClientInServer");
                if put == 0 {
                    return Err(error("missing PutClientInServer"));
                }
                physics::call(v, w, e, 0, put)?;
                area::link(v, w, e)?
            }
            (_, "download" | "nextdl") => {
                if cmd == "download" {
                    p.download = args
                        .next()
                        .and_then(|name| self.files.get(name))
                        .map(|b| (b.clone(), 0))
                }
                b.u8(41);
                if let Some((data, offset)) = &mut p.download {
                    let end = (*offset + 768).min(data.len());
                    b.s16((end - *offset) as i16);
                    b.u8(if end == data.len() {
                        100
                    } else {
                        (end * 100 / data.len()) as u8
                    });
                    b.bytes.extend(&data[*offset..end]);
                    *offset = end;
                    if end == data.len() {
                        p.download = None
                    }
                } else {
                    b.s16(-1);
                    b.u8(0)
                }
            }
            (_, "setinfo") => {
                let k = args.next().unwrap_or_default().trim_matches('"').as_bytes();
                let val = args.next().unwrap_or_default().trim_matches('"').as_bytes();
                let mut info = w.userinfo[i].clone();
                if !k.starts_with(b"*") && info::set_key(&mut info, k, val) {
                    w.userinfo[i] = clean(&info)?;
                    if w.active[i] {
                        self.changed[i] = true;
                    }
                }
            }
            (Stage::Active, "kill") => physics::call(v, w, e, 0, v.function(b"ClientKill"))?,
            (_, "new" | "soundlist" | "modellist" | "prespawn" | "spawn" | "begin") => {
                return Err(error("invalid signon order"));
            }
            _ => {}
        }
        queue(p, &b.bytes)
    }
}
