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
pub struct Host<G = Code> {
    pub server: Server<G>,
    peers: Vec<Option<Peer>>,
    /// The time outside the game, which goes on while that is paused.
    now: f64,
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
fn frags(w: &World, i: usize) -> Vec<u8> {
    let mut b = Writer::default();
    b.u8(14);
    b.u8(i as u8);
    b.s16(w.frags[i] as i16);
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
impl<G: Game> Host<G> {
    pub fn new(server: Server<G>) -> Self {
        Self {
            server,
            peers: (0..32).map(|_| None).collect(),
            now: 1.,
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
        let now = self.now;
        // A name may have any byte in it.
        let data = data.split(|&c| c == 0 || c == 10).next();
        let data = data.unwrap_or_default();
        let text = String::from_utf8_lossy(data);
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
                Ok(Some(oob(format!("c{n}\0").as_bytes()))) // clients read up to the zero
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
                let raw = data
                    .split(|&c| c == b'"')
                    .nth(1)
                    .ok_or_else(|| error("missing userinfo"))?;
                let info = clean(raw)?;
                if self
                    .peers
                    .iter()
                    .flatten()
                    .any(|p| p.addr == addr && p.qport == qport)
                {
                    return Ok(Some(oob(b"j")));
                }
                let free = |i: &usize| {
                    self.peers[*i].is_none() && self.server.world.userinfo[*i].is_empty()
                };
                let Some(i) = (0..32).find(free) else {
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
        self.now += dt;
        for i in 0..32 {
            let sent_away = std::mem::take(&mut self.server.world.dropped[i]);
            let silent = |p: &Peer| self.now - p.last > 65.;
            if self.peers[i]
                .as_ref()
                .is_some_and(|p| sent_away || silent(p))
            {
                self.disconnect(i)?
            }
        }
        self.flush()
    }
    fn flush(&mut self) -> Result<()> {
        let Server { vm: v, world: w } = &mut self.server;
        let reliable = std::mem::take(&mut w.reliable);
        let changed = std::mem::take(&mut w.changed);
        let mut news = vec![];
        for (i, changed) in changed.into_iter().enumerate() {
            if changed {
                news.push(userinfo(w, i))
            }
            let e = i as i32 + 1;
            let now = if w.active[i] {
                v.ef(e, w.f.frags)? as i32
            } else {
                0
            };
            if std::mem::replace(&mut w.frags[i], now) != now || changed {
                news.push(frags(w, i))
            }
            if !w.active[i] {
                continue;
            }
            // What a client needs to know to move itself as the server will.
            for (k, (f, op)) in [(w.f.gravity, 50), (w.f.maxspeed, 49)]
                .into_iter()
                .enumerate()
            {
                if f < 0 {
                    continue;
                }
                let x = v.ef(e, f)?;
                if std::mem::replace(&mut w.limits[i][k], x) != x {
                    let mut b = Writer::default();
                    b.u8(op);
                    b.f32(x);
                    w.direct[i].add(&b.bytes)
                }
            }
        }
        let mut overflow = Vec::new();
        for (i, p) in self.peers.iter_mut().enumerate() {
            let direct = self.server.take_reliable(i as i32 + 1);
            let Some(p) = p else { continue };
            if p.stage != Stage::Active {
                continue;
            }
            if news
                .iter()
                .chain(reliable.packets())
                .chain(direct.packets())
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
            physics::about(v, w, e, Call::Disconnect)
        } else {
            Ok(())
        };
        w.active[i] = false;
        w.userinfo[i].clear();
        w.changed[i] = true;
        w.unreliable[i].clear();
        w.direct[i].clear();
        w.players[i] = Default::default();
        w.strafe[i] = Default::default();
        v.revive(w, e)?;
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
        let elapsed = self.now - p.last;
        let packets = (p.packets + elapsed * 128.).min(64.);
        if packets < 1. || p.chan.process_client(data).is_none() {
            self.peers[i] = Some(p);
            return Ok(None);
        }
        p.packets = packets - 1.;
        p.credit = (p.credit + elapsed * 1000.).min(250.);
        p.last = self.now;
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
                    let args = console::Args::new(&line);
                    if args.get(0) == b"drop" {
                        return Ok(None);
                    }
                    self.command(i, p, args)?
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
                    if p.stage == Stage::Active && !self.server.world.paused {
                        // What was lost comes again in this packet; beyond that, more of the last known.
                        let dropped = p.chan.dropped().max(0) as usize;
                        let lost = dropped.min(2);
                        let again = if dropped < 20 { dropped - lost } else { 0 };
                        let mut run = vec![self.server.last_cmd(i); again];
                        run.extend(&cmds[2 - lost..]);
                        run.retain(|cmd| {
                            let paid = p.credit >= f64::from(cmd.msec);
                            if paid {
                                p.credit -= f64::from(cmd.msec)
                            }
                            paid
                        });
                        self.server.packet(i as i32 + 1, &run)?;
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
            let (bytes, f) = self.server.view(i as i32 + 1, seq, old)?;
            payload = bytes;
            frame = Some(f);
            let sure = self.server.take_reliable(i as i32 + 1);
            for msg in sure.packets() {
                queue(p, msg)?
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
impl<G: Game> Host<G> {
    fn command(&mut self, i: usize, p: &mut Peer, words: console::Args) -> Result<()> {
        let text: Vec<_> = words
            .words
            .iter()
            .map(|w| String::from_utf8_lossy(w).into_owned())
            .collect();
        let mut args = text.iter().map(String::as_str);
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
                        queue(p, &userinfo(w, j))?;
                        queue(p, &frags(w, j))?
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
                w.changed[i] = true;
                w.limits[i] = [1., w.movevars[2].trunc()];
                p.stage = Stage::Active;
                let name = info::pairs(&w.userinfo[i])
                    .remove(b"name".as_slice())
                    .unwrap_or_default();
                if w.paused {
                    b.bytes.extend([24, 1])
                }
                self.server.enter(e, &name)?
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
                let (k, val) = (words.get(1).to_vec(), words.get(2).to_vec());
                let mut info = w.userinfo[i].clone();
                w.args = words;
                if k.starts_with(b"*")
                    || !info::set_key(&mut info, &k, &val)
                    || (w.active[i] && physics::ask(v, w, e, Call::Info(false))?)
                {
                    return Ok(());
                }
                w.userinfo[i] = clean(&info)?;
                if w.active[i] {
                    w.changed[i] = true;
                    physics::about(v, w, e, Call::Info(true))?
                }
            }
            (_, "new" | "soundlist" | "modellist" | "prespawn" | "spawn" | "begin") => {
                return Err(error("invalid signon order"));
            }
            (Stage::Active, _) => self.server.obey(e, words)?,
            _ => {}
        }
        queue(p, &b.bytes)
    }
}
impl<G: Game> Server<G> {
    /// A line typed by a player: the rules see it first, and the server does what they leave.
    pub fn typed(&mut self, e: i32, line: &[u8]) -> Result<()> {
        self.obey(e, console::Args::new(line))
    }
    fn obey(&mut self, e: i32, words: console::Args) -> Result<()> {
        let (i, cmd) = (slot(e)?, words.get(0).to_vec());
        let Self { vm: v, world: w } = self;
        let team = cmd == b"say_team";
        let chat = team || cmd == b"say";
        let said = words.rest.clone();
        let words = std::mem::replace(&mut w.args, words);
        let known = physics::ask(v, w, e, Call::Command)?
            || (chat && (said.is_empty() || physics::ask(v, w, e, Call::Say(team))?));
        w.args = words;
        if known {
        } else if chat {
            say(w, i, &said, team)
        } else if cmd == b"kill" {
            if v.ef(e, w.f.health)? > 0. {
                physics::about(v, w, e, Call::Kill)?
            } else {
                w.tell(i, 2, b"Can't suicide -- already dead!\n")
            }
        }
        Ok(())
    }
}
/// Chat that the rules leave to the server.
fn say(w: &mut World, i: usize, said: &[u8], team: bool) {
    let key = |j: usize, key: &[u8]| info::pairs(&w.userinfo[j]).remove(key).unwrap_or_default();
    let said = said.strip_prefix(b"\"").unwrap_or(said);
    let said = said.strip_suffix(b"\"").unwrap_or(said);
    let (name, mine) = (key(i, b"name"), key(i, b"team"));
    let open = if team {
        [&b"("[..], &name, b")"].concat()
    } else {
        name
    };
    let text = [&open[..], b": ", said, b"\n"].concat();
    let teams = w.cvars.get(b"teamplay") != 0.;
    #[allow(clippy::needless_range_loop)] // it is the number of the player too
    for j in 0..32 {
        if !team || j == i || (teams && key(j, b"team") == mine) {
            w.direct[j].add(&console::line(3, &text))
        }
    }
}
