//! The Rust side of the comparison with the C++ parser: prints what `parity/proto.cpp` prints. See `parity/proto.sh`.
#![allow(clippy::unwrap_used)] // a tool for a corpus that we made

use std::fmt::Display;

use qwcore::proto::checksum::*;
use qwcore::proto::consts::{Extensions, MAX_CLIENTS};
use qwcore::proto::info;
use qwcore::proto::msg::Reader;
use qwcore::proto::svc::*;
use qwcore::proto::text;

#[derive(Default)]
struct Out(String);

impl Out {
    fn n(&mut self, v: impl Display) {
        self.0 += &format!("{v} ");
    }
    fn b(&mut self, v: bool) {
        self.n(u8::from(v));
    }
    fn fs(&mut self, v: &[f32]) {
        for x in v {
            self.n(x.to_bits());
        }
    }
    fn d(&mut self, v: f64) {
        self.n(v.to_bits());
    }
    fn s(&mut self, v: &[u8]) {
        self.n(v.len());
        for c in v {
            self.0 += &format!("{c:02x}");
        }
        self.0.push(' ');
    }
    fn name(&mut self, v: &str) {
        self.0 += &format!("\n{v} ");
    }

    fn entity(&mut self, e: &EntityState) {
        self.n(e.number);
        for v in [
            e.flags,
            e.modelindex,
            e.frame,
            e.colormap,
            e.skinnum,
            e.effects,
        ] {
            self.n(v);
        }
        self.fs(&e.origin);
        self.fs(&e.angles);
        self.n(e.trans);
        for c in e.colourmod {
            self.n(c);
        }
    }

    fn rd_entity(&mut self, e: &RdEntity) {
        self.n(e.number);
        self.fs(&e.origin);
        self.fs(&e.angles);
        for v in [e.modelindex, e.modelindex2, e.frame, e.skinnum, e.colormap] {
            self.n(v);
        }
        self.n(e.effects);
        self.n(e.pmovetype);
        for k in 0..3 {
            self.n(e.movement[k]);
            self.n(e.velocity[k]);
        }
        self.fs(&e.view);
        self.n(e.msec);
        self.n(e.weaponframe);
        self.n(e.alpha);
        self.b(e.solid);
    }

    fn list(&mut self, name: &str, list: &[Vec<u8>]) {
        self.name(name);
        for v in list {
            self.s(v);
        }
    }

    fn state(&mut self, p: &Parser) {
        self.name("ext");
        self.n(p.ext.fte);
        self.n(p.ext.fte2);
        self.n(p.ext.mvd1);
        self.n(p.zext());
        self.name("server");
        self.n(p.servercount);
        self.n(p.playernum);
        self.b(p.spectator);
        self.s(&p.gamedir);
        self.s(&p.levelname);
        self.fs(&p.movevars);
        self.list("models", &p.models);
        self.n(p.player_model);
        self.list("sounds", &p.sounds);
        self.list("vwep", &p.vwep);
        self.name("info");
        for (k, v) in &p.serverinfo {
            self.s(k);
            self.s(v);
        }
        self.list("styles", &p.lightstyles);
        for i in 0..MAX_CLIENTS {
            self.player(p, i);
        }
        self.name("stats");
        for v in p.stats {
            self.n(v);
        }
        self.fs(&p.stat_numbers);
        for (k, v) in &p.stat_texts {
            self.n(k);
            self.s(v);
        }
        self.name("qtv");
        for (k, v) in &p.qtv_users {
            self.n(k);
            self.s(v);
        }
        self.name("center");
        self.s(&p.centerprint);
        self.n(p.centerprint_count);
        self.name("damage");
        self.n(p.damage_armor);
        self.n(p.damage_blood);
        self.fs(&p.damage_from);
        self.n(p.damage_count);
        self.n(p.bonus_count);
        self.n(p.kick_count);
        self.b(p.kick_big);
        self.n(p.choked);
        for v in &p.damage_done {
            self.fs(&v.at);
            self.n(v.damage);
            self.b(v.splash);
            self.b(v.team);
            self.d(v.when);
        }
        self.n(p.damage_done_count);
        self.name("view");
        self.fs(&p.set_angles);
        self.n(p.turn_kind);
        self.n(p.set_angle_count);
        self.b(p.paused);
        self.b(p.intermission);
        self.fs(&p.intermission_origin);
        self.fs(&p.intermission_angles);
        self.events(p);
        self.entities(p);
        self.name("counts");
        for v in p.counts {
            self.n(v);
        }
        self.name("stuffs");
        for (at, text) in &p.stuffs {
            self.n(at.start);
            self.n(at.end);
            self.s(text);
        }
        self.name("downloads");
        for at in &p.downloads {
            self.n(at.start);
            self.n(at.end);
        }
    }

    fn player(&mut self, p: &Parser, i: usize) {
        let q = &p.players[i];
        self.name("player");
        self.n(i);
        for v in [q.userid, q.frags, q.ping, q.pl] {
            self.n(v);
        }
        self.d(q.entered);
        self.s(&q.userinfo);
        self.s(info::get(&q.userinfo, b"team"));
        let t = &p.player_states[i];
        for v in [
            t.flags,
            t.frame,
            t.msec,
            t.modelindex,
            t.skinnum,
            t.effects,
            t.weaponframe,
        ] {
            self.n(v);
        }
        self.n(t.alpha);
        self.fs(&t.origin);
        self.fs(&t.velocity);
        self.fs(&t.viewangles);
        for v in t.movement {
            self.n(v);
        }
        self.n(t.weapon);
        self.n(t.sequence);
        for v in p.player_stats[i] {
            self.n(v);
        }
        let m = &p.team_info[i];
        self.d(m.when);
        self.fs(&m.at);
        for v in [m.health, m.armor, m.items].into_iter().chain(m.counts) {
            self.n(v);
        }
        self.s(&m.nick);
        for w in p.weapon_stats[i] {
            self.n(w.attacks);
            self.n(w.hits);
        }
        self.n(p.following[i].map_or(-1, |v| v as i64));
        self.d(p.muzzle_flash[i]);
    }

    fn events(&mut self, p: &Parser) {
        self.name("beams");
        for b in &p.beams {
            self.n(b.entity);
            self.n(b.kind);
            self.fs(&b.start);
            self.fs(&b.end);
            self.d(b.end_time);
        }
        self.name("explosions");
        for e in &p.explosions {
            self.d(e.start);
            if e.start != -1.0 {
                self.fs(&e.at);
            }
        }
        self.name("temps");
        for e in &p.temp_events {
            self.n(e.kind.unwrap());
            self.n(e.count);
            self.fs(&e.at);
            self.d(e.time);
        }
        self.n(p.temp_event_count);
        self.name("heard");
        for e in &p.sound_events {
            let (sound, local) = match e.sound {
                Sound::Listed(n) => (n as i64, ""),
                Sound::Local(name) => (0, name),
                Sound::Stop => (-1, ""),
            };
            self.n(e.entity);
            self.n(e.channel);
            self.n(sound);
            self.fs(&[e.volume, e.attenuation]);
            self.fs(&e.at);
            self.s(local.as_bytes());
        }
        self.n(p.sound_event_count);
        self.name("loops");
        for e in &p.static_sounds {
            self.n(e.sound);
            self.fs(&[e.volume, e.attenuation]);
            self.fs(&e.at);
        }
    }

    fn entities(&mut self, p: &Parser) {
        for v in p.frames.iter().filter(|v| v.valid || v.sequence != 0) {
            self.name("frame");
            self.n(v.delta_sequence);
            self.n(v.sequence);
            self.b(v.valid);
            for e in &v.entities {
                self.entity(e);
            }
        }
        self.name("valid");
        self.n(p.valid_sequence);
        self.n(p.entity_flushes);
        self.n(p.last_sequence);
        for (i, e) in p.baselines.iter().enumerate() {
            if *e != EntityState::default() {
                self.name("baseline");
                self.n(i);
                self.entity(e);
            }
        }
        self.name("statics");
        for e in &p.statics {
            self.entity(e);
        }
        for e in p.rd_entities.iter().filter(|e| e.number != 0) {
            self.name("rd");
            self.rd_entity(e);
        }
        for e in p.rd_baselines.iter().filter(|e| e.number != 0) {
            self.name("rdbase");
            self.rd_entity(e);
        }
        self.name("rdstate");
        self.b(p.rd_valid);
        self.fs(&[p.rd_time]);
        self.n(p.rd_resets);
        self.n(p.rd_live());
    }

    fn sums(&mut self, data: &[u8]) {
        self.name("sums");
        self.n(crc_block(data));
        self.n(block_checksum(data));
        self.s(sha1_hex(data).as_bytes());
        self.s(sha3_hex(data).as_bytes());
        for sequence in [0, 1, 1019, 1020, 123_456_789, -5] {
            self.n(block_sequence_crc_byte(data, sequence));
        }
        self.s(&rcon_line(b"pass", data, None));
        self.s(&rcon_line(b"pass", data, Some(0x12_3456_789a)));
        self.s(text::readable(data).as_bytes());
        self.s(text::glyphs(data).as_bytes());
    }
}

/// Writes down every call; plays the client-side module when `on`.
#[derive(Default)]
struct Log {
    out: Out,
    on: bool,
}

fn take(r: &mut Reader<'_>) -> bool {
    r.u8().and_then(|n| r.skip(usize::from(n % 8))).is_ok()
}

impl GameStream for Log {
    fn update_entity(&mut self, number: usize, r: &mut Reader<'_>) -> bool {
        self.out.name("update");
        self.out.n(number);
        take(r)
    }
    fn remove_entity(&mut self, number: usize) {
        self.out.name("remove");
        self.out.n(number);
    }
    fn event(&mut self, r: &mut Reader<'_>) -> bool {
        self.out.name("event");
        take(r)
    }
    fn temp_entity(&mut self, r: &mut Reader<'_>) -> bool {
        if r.clone().u8() != Ok(200) {
            return false;
        }
        self.out.name("temp");
        r.skip(1).unwrap();
        take(r);
        true
    }
    fn turned(&mut self, angles: [f32; 3]) -> bool {
        self.out.name("turned");
        self.out.fs(&angles);
        angles[0] > 45.0
    }
    fn setup(&mut self, r: &mut Reader<'_>) {
        self.out.name("setup");
        take(r);
    }
    fn own_beam(&mut self, beam: &Beam) -> bool {
        beam.entity % 2 != 0
    }
    fn exploded(&mut self, at: [f32; 3]) -> bool {
        at[0] > 0.0
    }
}

impl Host for Log {
    fn stufftext(&mut self, p: &mut Parser, t: &[u8]) {
        self.out.name("stuff");
        self.out.s(t);
        if let Some(info) = t.strip_prefix(b"fullserverinfo ") {
            p.set_serverinfo(info);
        }
    }
    fn print(&mut self, _: &mut Parser, level: u8, t: &[u8]) {
        self.out.name("print");
        self.out.n(level);
        self.out.s(t);
    }
    fn serverdata(&mut self, p: &mut Parser) {
        self.out.name("serverdata");
        self.out.n(p.servercount);
    }
    fn soundlist_done(&mut self, _: &mut Parser, next: usize) {
        self.out.name("soundlist");
        self.out.n(next);
    }
    fn modellist_done(&mut self, _: &mut Parser, next: usize) {
        self.out.name("modellist");
        self.out.n(next);
    }
    fn disconnect(&mut self, _: &mut Parser, why: &[u8]) {
        self.out.name("disconnect");
        self.out.s(why);
    }
    fn download(&mut self, _: &mut Parser, m: &Download<'_>) {
        let none: &[u8] = &[];
        let (chunked, numbers, name, data) = match m {
            Download::Classic {
                size,
                percent,
                data,
            } => (
                0,
                [i32::from(*size), i32::from(*percent), 0, 0],
                none,
                *data,
            ),
            // the C++ message does not keep the total and the number apart: the announcement's number is only below 0
            Download::Announced { total, name } => (1, [0, 0, -1, *total], name.as_slice(), none),
            Download::Chunk { number, data } => (1, [0, 0, *number, 0], none, *data),
        };
        self.out.name("download");
        self.out.n(chunked);
        for v in numbers {
            self.out.n(v);
        }
        self.out.s(name);
        self.out.s(data);
    }
    fn game(&mut self) -> Option<&mut dyn GameStream> {
        if self.on { Some(self) } else { None }
    }
}

fn index(v: i32) -> Option<usize> {
    usize::try_from(v).ok()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let file = std::fs::read(&args[1]).unwrap();
    let show = args.get(2).map(|v| v.parse::<usize>().unwrap());
    let mut c = Reader::new(&file);
    let mut p: Option<Box<Parser>> = None;
    let mut log = Log::default();
    let mut record = 0;
    while !c.eof() {
        log.out.0.clear();
        let mut refused = false;
        let kind = c.u8().unwrap();
        if kind == b'N' {
            let mut new = Box::new(Parser::new());
            new.mvd = c.u8().unwrap() != 0;
            log.on = c.u8().unwrap() != 0;
            new.announced = Extensions {
                fte: c.u32().unwrap(),
                fte2: c.u32().unwrap(),
                mvd1: c.u32().unwrap(),
            };
            p = Some(new);
        } else if kind == b'P' {
            let p = p.as_mut().unwrap();
            let (incoming, outgoing) = (c.i32().unwrap(), c.i32().unwrap());
            let asked = c.i32().unwrap();
            p.watch(index(c.i32().unwrap()));
            p.stats_of = index(c.i32().unwrap());
            p.for_others = c.u8().unwrap() != 0;
            let size = c.u32().unwrap() as usize;
            let mut r = Reader::new(c.bytes(size).unwrap());
            p.now = f64::from(incoming) * 0.013;
            p.frames[(incoming & UPDATE_MASK) as usize].delta_sequence =
                match (asked, p.valid_sequence) {
                    (-2, 0) => -1,
                    (-2, newest) => newest,
                    _ => asked,
                };
            let result = p.parse(&mut r, incoming, outgoing, &mut log);
            log.out.name("result");
            refused = result.is_err();
            log.out.b(refused);
            if result.is_ok() {
                log.out.n(r.pos());
            }
        } else {
            let size = c.u32().unwrap() as usize;
            let data = c.bytes(size).unwrap();
            match (kind, p.as_mut()) {
                (b'L', Some(p)) => {
                    log.out.name("line");
                    log.out.b(p.read_team_info(data));
                    log.out.b(p.read_weapon_stats(data));
                    log.out.b(p.read_qtv_user(data));
                    log.out.b(p.read_spectator_info(data));
                    log.out.b(p.read_damage_done(data));
                    if data.starts_with(b"\\") {
                        p.set_serverinfo(data);
                    }
                }
                (b'H', Some(p)) => p.read_hidden(data),
                _ => log.out.sums(data),
            }
        }
        if let Some(p) = &p {
            log.out.state(p);
        }
        if show == Some(record) {
            println!("{}", log.out.0);
            return;
        }
        let hash = log.out.0.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        });
        let how = if refused { "refused" } else { "read" };
        println!("{record} {} {how} {hash:016x}", char::from(kind));
        record += 1;
    }
}
