//! The Rust side of the comparison with the C++ parser: prints what `parity/proto.cpp` prints. See `parity/proto.sh`.
#![allow(clippy::unwrap_used)] // a tool for a corpus that we made

#[path = "common/state.rs"]
mod state;

use qwcore::proto::checksum::*;
use qwcore::proto::consts::Extensions;
use qwcore::proto::msg::Reader;
use qwcore::proto::svc::*;
use qwcore::proto::text;
use state::{Out, sum_of};

fn sums(out: &mut Out, data: &[u8]) {
    out.name("sums");
    out.n(crc_block(data));
    out.n(block_checksum(data));
    out.s(sha1_hex(data).as_bytes());
    out.s(sha3_hex(data).as_bytes());
    for sequence in [0, 1, 1019, 1020, 123_456_789, -5] {
        out.n(block_sequence_crc_byte(data, sequence));
    }
    out.s(&rcon_line(b"pass", data, None));
    out.s(&rcon_line(b"pass", data, Some(0x12_3456_789a)));
    out.s(text::readable(data).as_bytes());
    out.s(text::glyphs(data).as_bytes());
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
    fn update_entity(&mut self, _: &mut Parser, number: usize, r: &mut Reader<'_>) -> bool {
        self.out.name("update");
        self.out.n(number);
        take(r)
    }
    fn remove_entity(&mut self, _: &mut Parser, number: usize) {
        self.out.name("remove");
        self.out.n(number);
    }
    fn event(&mut self, _: &mut Parser, r: &mut Reader<'_>) -> bool {
        self.out.name("event");
        take(r)
    }
    fn temp_entity(&mut self, _: &mut Parser, r: &mut Reader<'_>) -> bool {
        if r.clone().u8() != Ok(200) {
            return false;
        }
        self.out.name("temp");
        r.skip(1).unwrap();
        take(r);
        true
    }
    fn turned(&mut self, _: &mut Parser, angles: [f32; 3]) -> bool {
        self.out.name("turned");
        self.out.fs(&angles);
        angles[0] > 45.0
    }
    fn setup(&mut self, _: &mut Parser, r: &mut Reader<'_>) -> bool {
        self.out.name("setup");
        take(r);
        true
    }
    fn own_beam(&mut self, _: &mut Parser, beam: &Beam) -> bool {
        beam.entity % 2 != 0
    }
    fn exploded(&mut self, _: &mut Parser, at: [f32; 3]) -> bool {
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
                _ => sums(&mut log.out, data),
            }
        }
        if let Some(p) = &p {
            log.out.state(p);
        }
        if show == Some(record) {
            println!("{}", log.out.0);
            return;
        }
        let hash = sum_of(&log.out.0);
        let how = if refused { "refused" } else { "read" };
        println!("{record} {} {how} {hash:016x}", char::from(kind));
        record += 1;
    }
}
