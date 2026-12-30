//! Writes a corpus of server packets for the comparison with the C++ parser: `proto_corpus SEED SESSIONS FILE [QWD...]`.
//!
//! A session is a new parser, a `svc_serverdata` with some of the extensions, and packets of messages with random values in
//! their fields. Most are whole; some are cut short, have bytes changed, or are noise. Recordings go in as they are.
//!
//! The records of the file, all numbers little-endian:
//! `N` mvd:u8 game:u8 announced:3*u32 | `P` incoming:i32 outgoing:i32 asked:i32 watched:i32 stats_of:i32 for_others:u8 size:u32 packet
//! | `L` size:u32 line | `H` size:u32 hidden data of an MVD | `S` size:u32 bytes for the checksums and the text functions
#![allow(clippy::unwrap_used)] // a tool of ours

use qwcore::proto::consts::*;
use qwcore::proto::msg::{Reader, Writer};

/// In `asked`, the frame a delta may build on: the newest complete one.
const NEWEST: i32 = -2;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as u32
    }
    fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
    fn one_in(&mut self, n: u32) -> bool {
        self.below(n) == 0
    }
    fn byte(&mut self) -> u8 {
        self.next().to_le_bytes()[0]
    }
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.next() as usize % from.len()]
    }
}

struct Session {
    rng: Rng,
    w: Writer,
    ext: Extensions,
    mvd: bool,
    rd_last: u32,
}

const TEXTS: [&str; 26] = [
    "bf\n",
    "bf",
    "play items/protect2.wav\n",
    "play  ca/sffight.wav",
    "play buttons/switch04.wav;quit\n",
    "play x.wav",
    "//vwep vwplayer w_axe - progs/x.mdl a.b\x0bw_shot",
    "//vwep ../x",
    "//vwep /x",
    "//vwep ",
    "skins\n",
    "fullserverinfo \"\\*z_ext\\511\\teamplay\\2\\map\\dm4\"",
    "fullserverinfo \\*z_ext\\128\\a",
    "",
    "//tinfo 3 1.5 -200 8e1 100 50 7 \"nick\" 1 2 3 4\n",
    "//tinfo 31 1 2 3 4 5 6 \"a\" 9",
    "//tinfo 40 1 2 3 4 5 6 \"a\"",
    "//wps 2 rl 30 12\n",
    "//wps 2 lightning 3 4",
    "//qul 1 7 \"some one\"\n",
    "//qul 3 7",
    "//qul 2 9 bare\r\n",
    "//spi 5 2\n",
    "//spi 5 -1",
    "//ktx di 1 2 3 7 45 1 0\n",
    "//ktx di 1 2 3 7 -4 1 0",
];

impl Session {
    fn coord(&mut self) {
        if self.ext.fte & FTE_FLOAT_COORDS != 0 {
            self.float();
        } else {
            let v = self.rng.next() as i16;
            self.w.i16(v);
        }
    }
    fn coords(&mut self, n: usize) {
        (0..n).for_each(|_| self.coord());
    }
    /// As entities and players have it.
    fn origin(&mut self) {
        if self.ext.mvd1 & MVD_FLOAT_COORDS != 0 {
            self.float();
        } else {
            self.coord();
        }
    }
    fn float(&mut self) {
        let v = match self.rng.below(200) {
            0 => f32::from_bits(self.rng.next()),
            1 => f32::NAN,
            _ => (self.rng.next() as i32) as f32 / 262_144.0,
        };
        self.w.f32(v);
    }
    fn angle(&mut self) {
        self.byte();
        if self.ext.fte & FTE_FLOAT_COORDS != 0 {
            self.byte();
        }
    }
    fn byte(&mut self) {
        let v = self.rng.byte();
        self.w.u8(v);
    }
    fn bytes(&mut self, n: usize) {
        (0..n).for_each(|_| self.byte());
    }
    fn slot(&mut self) {
        let v = if self.rng.one_in(300) {
            self.rng.byte()
        } else {
            self.rng.byte() % 32
        };
        self.w.u8(v);
    }
    fn text(&mut self) -> Vec<u8> {
        if self.rng.one_in(3) {
            return self.rng.pick(&TEXTS).into();
        }
        let n = self.rng.below(20);
        (0..n).map(|_| self.rng.byte().max(1)).collect()
    }
    fn info(&mut self) -> Vec<u8> {
        let mut s = Vec::new();
        for _ in 0..self.rng.below(5) {
            let key = self
                .rng
                .pick(&["name", "team", "*spectator", "x", "*z_ext", "teamplay"]);
            let value = self.rng.pick(&["1", "red", "", "128", "511", "a b"]);
            s.extend(format!("\\{key}\\{value}").bytes());
        }
        if self.rng.one_in(8) {
            s.extend(self.rng.pick(&["\\", "\\odd", "loose"]).bytes());
        }
        s
    }
    fn rd(&self) -> bool {
        self.ext.fte2 & FTE2_REPLACEMENT_DELTAS != 0
    }
    fn entity_ref(&mut self) {
        let v = self.rng.next() as u16 % 600;
        if self.rd() && self.rng.one_in(4) {
            self.w.u16(0x8000 | (v % 127));
            self.byte();
        } else {
            self.w.u16(v);
        }
    }

    /// An entity delta. `low`: the lowest number it may have; returns the number.
    fn delta(&mut self, low: u32, remove: bool) -> u32 {
        let long = self.ext.fte & (FTE_ENTITY_DBL | FTE_ENTITY_DBL2) != 0;
        let number = low + self.rng.below(12) + if self.rng.one_in(30) { 480 } else { 0 };
        let mut bits = self.rng.next() & 0xfe00 & !(1 << 14);
        if remove {
            bits = 1 << 14 | self.rng.next() & 1 << 15;
        }
        let mut more = self.rng.next() & 0x048a;
        if !long && number >= 512 {
            return low;
        }
        if number >= 512 {
            bits |= 1 << 15;
            more = more & !0x60 | (number >> 9 & 3) << 5;
        }
        let mut low_bits = self.rng.next() & 0x7f;
        if bits & 1 << 15 != 0 && (number >= 512 || self.rng.one_in(3)) {
            low_bits |= 0x80;
        }
        if more & 0xff00 != 0 {
            more |= 0x80;
        }
        self.w.u16((bits | number & 511) as u16);
        if bits & 1 << 15 != 0 {
            self.w.u8(low_bits as u8);
        } else {
            low_bits = 0;
        }
        let evenmore = low_bits & 0x80 != 0 && (self.ext.fte != 0 || remove);
        if !evenmore {
            more = 0;
        }
        if remove {
            // the removal reads the extra bytes only with long numbers
            if bits & 1 << 15 != 0 && !long {
                self.w.buf.pop();
            } else if evenmore && long {
                self.w.u8(more as u8);
            }
            return number;
        }
        if evenmore {
            self.w.u8(more as u8);
            if more & 0x80 != 0 {
                self.w.u8((more >> 8) as u8);
            }
        }
        if low_bits & 4 != 0 {
            self.byte();
        } else if more & 8 != 0 {
            let v = self.rng.next() as u16 % 1000;
            self.w.u16(v);
        }
        for on in [bits & 1 << 13, low_bits & 8, low_bits & 16, low_bits & 32] {
            if on != 0 {
                self.byte();
            }
        }
        for (origin, angle) in [(9, low_bits & 1), (10, bits & 1 << 12), (11, low_bits & 2)] {
            if bits & 1 << origin != 0 {
                self.origin();
            }
            if angle != 0 {
                self.angle();
            }
        }
        if more & 2 != 0 && self.ext.fte & FTE_TRANS != 0 {
            self.byte();
        }
        if more & 1 << 10 != 0 && self.ext.fte & FTE_COLOUR_MOD != 0 {
            self.bytes(3);
        }
        number
    }

    fn rd_state(&mut self) {
        let mut bits = self.rng.next() & self.rng.next() & !(1 << 18 | 1 << 30 | 1 << 31);
        if self.rng.one_in(500) {
            bits |= 1 << 18;
        }
        for (extend, above) in [(23, 24), (15, 16), (7, 8)] {
            bits &= !(1 << extend);
            if bits >> above != 0 {
                bits |= 1 << extend;
            }
        }
        let on = |b: u32| bits & 1 << b != 0;
        self.w.u8(bits as u8);
        for (extend, shift) in [(7, 8), (15, 16), (23, 24)] {
            if on(extend) {
                self.w.u8((bits >> shift) as u8);
            }
        }
        let wide = if on(9) { 2 } else { 1 };
        let pred = on(6);
        if on(0) {
            self.bytes(wide);
        }
        for _ in 0..usize::from(on(1)) * 2 + usize::from(on(2)) {
            self.origin();
        }
        for _ in 0..usize::from(on(3)) * 2 + usize::from(on(4)) {
            if pred {
                let v = self
                    .rng
                    .pick(&[0, 0x4000, 0x8000, 0x2aab, 0x5555, 0x1234, 0xeeee]);
                self.w.u16(v);
            } else {
                self.angle();
            }
        }
        self.bytes(match (on(5), on(29)) {
            (true, true) => 4,
            (false, true) => 2,
            (true, false) => 1,
            _ => 0,
        });
        if pred {
            let p = self.rng.byte();
            self.w.u8(p);
            let sizes = [2, 2, 2, 1, 4, 2, 1];
            let size = (0..7).filter(|b| p & 1 << b != 0).map(|b| sizes[b]).sum();
            self.bytes(size);
            if p & 128 != 0 {
                let v = self.rng.byte();
                self.w.u8(v);
                self.bytes(usize::from(v >> 7));
            }
        }
        if on(10) {
            self.byte();
            if on(9) {
                let v = self.rng.byte() % 16;
                self.w.u8(v);
            }
        }
        if on(11) {
            self.bytes(wide);
        }
        self.bytes(usize::from(on(12)) + usize::from(on(13)) * 2 + usize::from(on(14)));
        self.bytes(usize::from(on(16)) + usize::from(on(17)));
        if on(19) {
            let v = self.rng.byte();
            self.w.u8(v);
            self.bytes(usize::from(v & 7 >= 6));
        }
        if on(20) {
            self.entity_ref();
            self.byte();
        }
        self.bytes(usize::from(on(21)) * 10);
        if on(22) {
            let v = self.rng.next() as u16;
            self.w.u16(v);
            self.bytes(usize::from(v >> 15) * 2);
        }
        self.bytes(usize::from(on(24)) * 3 + usize::from(on(25)) * 5 + usize::from(on(26)));
        if on(27) {
            self.byte();
            if on(9) {
                self.w.u8(3);
            }
        }
        self.bytes(usize::from(on(28)) * 2);
    }

    fn rd_entities(&mut self) {
        self.w.f32(1.0);
        if self.rng.one_in(8) {
            self.w.u16(0x8000);
        }
        let mut number = 0;
        for _ in 0..self.rng.below(12) {
            number += 1 + self.rng.below(9);
            if self.rng.one_in(40) {
                number += 17000;
            }
            if self.rng.one_in(400) {
                number = 0;
            }
            if number > 32767 {
                break;
            }
            let remove = self.rng.one_in(5);
            let high = number > 0x3fff || self.rng.one_in(20);
            let word = number & 0x3fff | u32::from(high) << 14 | u32::from(remove) << 15;
            self.w.u16(word as u16);
            if high {
                self.w.u8((number >> 14) as u8);
            }
            if !remove {
                self.rd_state();
            }
        }
        self.w.u16(0);
        self.rd_last = number;
    }

    fn serverdata(&mut self, announced: Extensions) {
        self.w.u8(svc::SERVERDATA);
        let some = |rng: &mut Rng, bits: u32| match rng.below(4) {
            0 => 0,
            1 => bits,
            _ => bits & rng.next(),
        };
        self.ext = Extensions {
            fte: some(&mut self.rng, announced.fte),
            fte2: some(&mut self.rng, announced.fte2),
            mvd1: some(&mut self.rng, announced.mvd1),
        };
        let mut sent = self.ext;
        if self.rng.one_in(60) {
            sent.fte |= 1;
        }
        for (name, bits) in [
            (PROTO_FTE, sent.fte),
            (PROTO_FTE2, sent.fte2),
            (PROTO_MVD1, sent.mvd1),
        ] {
            if bits != 0 {
                self.w.u32(name);
                self.w.u32(bits);
            }
        }
        self.w.u32(if self.rng.one_in(80) { 29 } else { 28 });
        let count = self.rng.next();
        self.w.u32(count);
        self.w.str("qw");
        if self.mvd {
            self.w.f32(3.0);
        } else {
            let v = self.rng.byte() & 0x87 | 3;
            self.w.u8(v);
        }
        self.w.str("The Dark Zone");
        (0..10).for_each(|_| self.float());
    }

    fn message(&mut self) {
        const KINDS: [u8; 64] = [
            1, 7, 27, 28, 33, 8, 26, 9, 9, 19, 10, 12, 6, 55, 16, 29, 94, 14, 36, 53, 37, 40, 51,
            51, 52, 42, 42, 42, 39, 22, 66, 20, 21, 47, 47, 48, 48, 48, 86, 86, 86, 23, 23, 23, 91,
            76, 92, 83, 90, 77, 3, 38, 79, 78, 34, 35, 30, 44, 49, 50, 24, 45, 46, 0,
        ];
        const RARE: [u8; 12] = [60, 56, 41, 32, 31, 43, 74, 75, 80, 81, 82, 84];
        let mut id = if self.rng.one_in(8) {
            self.rng.pick(&RARE)
        } else {
            self.rng.pick(&KINDS)
        };
        let on = |s: &Self, bit| s.ext.fte & bit != 0;
        // what the extensions of the session refuse comes only now and then
        let refused = match id {
            86 => !self.rd(),
            66 | 21 => !self.rd() && !on(self, FTE_SPAWN_STATIC2),
            55 | 56 => !self.rd() && !on(self, FTE_SOUND_DBL),
            60 => !self.rd() && !on(self, FTE_MODEL_DBL),
            76 | 92 | 83 => !on(self, FTE_CSQC),
            0 => true,
            _ => false,
        };
        if refused && !self.rng.one_in(200) {
            id = svc::NOP;
        }
        self.w.u8(id);
        match id {
            7 | 49 | 50 => self.float(),
            8 => {
                self.byte();
                let t = self.text();
                self.w.str(t);
            }
            26 | 9 | 31 => {
                let t = self.text();
                self.w.str(t);
            }
            19 => {
                self.bytes(2);
                self.coords(3);
            }
            10 => {
                if self.mvd || self.ext.mvd1 & MVD_LAG_TELEPORT != 0 {
                    self.byte();
                }
                (0..3).for_each(|_| self.angle());
            }
            12 => {
                let v = self.rng.byte() % 70;
                self.w.u8(v);
                self.w.str("mamama");
            }
            6 => {
                let word = self.rng.next() as u16;
                self.w.u16(word);
                self.bytes(usize::from(word >> 15) + usize::from(word >> 14 & 1) + 1);
                self.coords(3);
            }
            55 => self.extended_sound(),
            16 => self.bytes(2),
            29 => {
                self.coords(3);
                self.bytes(3);
            }
            94 => {
                let flags = self.rng.byte() & 1;
                self.w.u8(flags);
                self.coords(3);
                self.byte();
                if flags != 0 {
                    let v = self.rng.byte() % 17;
                    self.w.u8(v);
                }
                self.bytes(2);
            }
            14 | 36 => {
                self.slot();
                self.bytes(2);
            }
            53 => {
                self.slot();
                self.byte();
            }
            37 => {
                self.slot();
                self.float();
            }
            40 => {
                self.slot();
                self.bytes(4);
                let t = self.info();
                self.w.str(t);
            }
            51 | 52 => {
                if id == 51 {
                    self.slot();
                }
                let key = self.rng.pick(&[
                    "name",
                    "team",
                    "*spectator",
                    "*z_ext",
                    "teamplay",
                    "",
                    "a\"b",
                    "long key of a player",
                ]);
                self.w.str(key);
                let value = match self.rng.below(5) {
                    0 => vec![b'v'; self.rng.below(70) as usize],
                    1 => self.text(),
                    _ => self.rng.pick(&["1", "red", "511", "-3x", " 128"]).into(),
                };
                self.w.str(value);
            }
            42 => self.playerinfo(),
            39 => self.entity_ref(),
            22 => {
                let v = if self.rng.one_in(200) {
                    3000
                } else {
                    self.rng.below(60) as i16
                };
                self.w.i16(v);
                self.baseline();
            }
            20 => self.baseline(),
            66 if self.rd() => {
                let v = 1 + self.rng.below(90) as u16;
                self.w.u16(v);
                self.rd_state();
            }
            21 if self.rd() => self.rd_state(),
            66 | 21 => {
                self.delta(1, false);
            }
            47 | 48 => {
                if id == 48 {
                    self.w.u8(0); // written over with the frame that the packet builds on
                }
                let mut low = 1;
                let most = if self.rng.one_in(60) { 330 } else { 10 };
                for _ in 0..self.rng.below(most) {
                    let remove = self.rng.one_in(if id == 48 { 4 } else { 200 });
                    low = 1 + self.delta(low, remove);
                }
                self.w.u16(0);
            }
            86 => self.rd_entities(),
            23 => self.temp_entity(),
            91 => {
                let at = self.w.buf.len();
                self.w.u16(0);
                self.temp_entity();
                let size = (self.w.buf.len() - at - 2) as u16;
                self.w.buf[at..at + 2].copy_from_slice(&size.to_le_bytes());
            }
            76 | 92 => {
                for _ in 0..self.rng.below(5) {
                    let v = 1 + self.rng.below(100) as u16;
                    if self.rng.one_in(3) {
                        self.w.u16(0x8000 | v);
                        continue;
                    }
                    self.w.u16(v);
                    let size = self.rng.byte() % 8;
                    if id == 92 {
                        let extra = self.rng.below(2) as u16;
                        self.w.u16(u16::from(size) + 1 + extra);
                        self.w.u8(size);
                        self.bytes(usize::from(size) + usize::from(extra));
                    } else {
                        self.w.u8(size);
                        self.bytes(usize::from(size));
                    }
                }
                self.w.u16(0);
            }
            83 | 77 | 90 => {
                let size = self.rng.byte() % 8;
                if id == 90 {
                    self.w.u16(u16::from(size) + 1);
                }
                if id == 77 && self.ext.mvd1 & MVD_EZCSQC == 0 {
                    self.bytes(2);
                    self.w.str("progs/x.mdl");
                } else {
                    self.w.u8(size);
                    self.bytes(usize::from(size));
                }
            }
            3 => self.bytes(2),
            38 => self.bytes(5),
            79 => {
                self.byte();
                self.float();
            }
            78 => {
                self.byte();
                let t = self.text();
                self.w.str(t);
            }
            30 => {
                self.coords(3);
                (0..3).for_each(|_| self.angle());
            }
            44 | 24 | 32 => self.byte(),
            45 | 46 | 60 | 56 => {
                let most = if self.rng.one_in(20) { 5000 } else { 255 };
                let start = self.rng.below(most);
                if id == 45 || id == 46 {
                    self.w.u8(start as u8);
                } else {
                    self.w.u16(start as u16);
                }
                for _ in 0..self.rng.below(6) {
                    let name =
                        self.rng
                            .pick(&["progs/player.mdl", "maps/dm4.bsp", "*1", "misc/x.wav"]);
                    self.w.str(name);
                }
                self.w.str("");
                self.byte();
            }
            41 => {
                if self.ext.fte & FTE_CHUNKED_DOWNLOADS != 0 {
                    let number = self.rng.below(3) as i32 - 1;
                    self.w.i32(number);
                    if number < 0 {
                        self.bytes(4);
                        self.w.str("maps/x.bsp");
                    } else {
                        self.bytes(1024);
                    }
                } else {
                    let size = self.rng.below(20) as i16 - 2;
                    self.w.i16(size);
                    let percent = self.rng.byte() % 102;
                    self.w.u8(percent);
                    self.bytes(size.max(0) as usize);
                }
            }
            43 => {
                let v = self.rng.byte() % 9;
                self.w.u8(v);
                self.bytes(usize::from(v) * 6);
            }
            74 | 75 => {
                self.coords(3);
                self.bytes(if id == 74 { 4 } else { 6 });
            }
            80 => {
                self.entity_ref();
                self.bytes(2);
                self.coords(6);
            }
            81 => {
                self.bytes(2);
                self.coords(6);
                self.bytes(2);
            }
            82 => {
                self.bytes(2);
                self.coords(3);
            }
            84 => {
                self.bytes(3);
                self.w.u16(5);
                self.bytes(5);
            }
            _ => {}
        }
    }

    fn baseline(&mut self) {
        self.bytes(4);
        for _ in 0..3 {
            self.coord();
            self.angle();
        }
    }

    fn extended_sound(&mut self) {
        let mut flags = u32::from(self.rng.byte() & (1 | 2 | 8 | 16));
        if self.rd() {
            flags |= self.rng.next() & (64 | 128);
            if self.rng.one_in(2) {
                flags |= 4 | self.rng.next() & (256 | 512 | 1024 | 8192);
            }
        }
        self.w.u8(flags as u8);
        if flags & 4 != 0 {
            let more = flags >> 8;
            if more > 127 || self.rng.one_in(2) {
                self.w.u8(0x80);
            }
            self.w.u8(more as u8);
        }
        let on = |b| usize::from(flags & b != 0);
        self.bytes(on(1) + on(2) + on(128) + on(64) * 2 + on(256) * 6);
        if flags & 8 != 0 {
            self.entity_ref();
            self.byte();
        } else {
            self.bytes(2);
        }
        self.byte();
        if flags & 16 != 0 {
            let v = self.rng.byte() % 17;
            self.w.u8(v);
        }
        self.coords(3);
    }

    fn playerinfo(&mut self) {
        self.slot();
        let flags = self.rng.next() as u16;
        self.w.u16(flags);
        let on = |b: u32| flags & 1 << b != 0;
        if self.mvd {
            self.byte();
            (0..3).filter(|&i| on(i)).for_each(|_| self.origin());
            (3..6).filter(|&i| on(i)).for_each(|_| self.bytes(2));
            self.bytes([11, 7, 6, 10].into_iter().filter(|&b| on(b)).count());
            return;
        }
        let mut high = 0;
        if self.ext.fte & FTE_TRANS != 0 && on(15) {
            high = self.rng.byte();
            self.w.u8(high);
        }
        (0..3).for_each(|_| self.origin());
        self.byte();
        self.bytes(usize::from(on(0)));
        if on(1) {
            let bits = self.rng.byte();
            self.w.u8(bits);
            let sizes = [2, 2, 2, 2, 2, 1, 1, 2];
            let size: usize = (0..8)
                .filter(|b| bits & 1 << b != 0)
                .map(|b| sizes[b])
                .sum();
            self.bytes(size + 1);
        }
        self.bytes((2..5).filter(|&b| on(b)).count() * 2 + (5..9).filter(|&b| on(b)).count());
        self.bytes(usize::from(high & 2 != 0));
    }

    fn temp_entity(&mut self) {
        let kind = match self.rng.below(100) {
            0 => self.rng.byte(),
            1..5 => 200,
            5..60 => self.rng.byte() % 22,
            _ => 50 + self.rng.byte() % 30,
        };
        self.w.u8(kind);
        let (coords, after) = match kind {
            5 | 6 | 9 | 18 => {
                self.entity_ref();
                (6, 0)
            }
            2 | 12 => {
                self.byte();
                (3, 0)
            }
            17 => (6, 0),
            19 => (3, 2),
            50 | 51 => (3, 4),
            52 => (7, 2),
            53 => (3, 3),
            54 => {
                self.coords(9);
                self.bytes(4);
                (1, 0)
            }
            55 | 56 => (9, 3),
            73 => (3, 5),
            74 | 77 | 79 => (6, 1),
            76 => (9, 0),
            200 => (0, 8),
            _ => (3, 0),
        };
        self.coords(coords);
        self.bytes(after);
    }
}

struct Packet<'a> {
    incoming: i32,
    outgoing: i32,
    asked: i32,
    who: [i32; 2],
    for_others: bool,
    data: &'a [u8],
}

fn packet(out: &mut Writer, p: &Packet<'_>) {
    out.u8(b'P');
    for v in [p.incoming, p.outgoing, p.asked, p.who[0], p.who[1]] {
        out.i32(v);
    }
    out.u8(p.for_others.into());
    out.u32(p.data.len() as u32);
    out.raw(p.data);
}

fn blob(out: &mut Writer, kind: u8, data: &[u8]) {
    out.u8(kind);
    out.u32(data.len() as u32);
    out.raw(data);
}

fn start(out: &mut Writer, mvd: bool, game: bool, announced: Extensions) {
    out.u8(b'N');
    out.u8(mvd.into());
    out.u8(game.into());
    out.u32(announced.fte);
    out.u32(announced.fte2);
    out.u32(announced.mvd1);
}

fn session(seed: u64, out: &mut Writer) {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    (0..8).for_each(|_| _ = rng.next());
    let mvd = rng.one_in(3);
    let mut announced = SUPPORTED;
    if rng.one_in(2) {
        announced.fte |= FTE_CSQC | FTE_SOUND_DBL;
        announced.mvd1 |= MVD_EZCSQC;
    }
    start(out, mvd, rng.one_in(2), announced);
    let mut s = Session {
        rng,
        w: Writer::new(),
        ext: Extensions::default(),
        mvd,
        rd_last: 0,
    };
    let mut incoming = 1 + s.rng.below(4) as i32;
    for turn in 0..60 {
        s.w.buf.clear();
        if turn == 0 || s.rng.one_in(50) {
            s.serverdata(announced);
        }
        for _ in 0..s.rng.below(8) {
            let at = s.w.buf.len();
            s.message();
            // a delta usually names the frame before it, which the corpus makes the one asked for
            if s.w.buf.get(at) == Some(&svc::DELTAPACKETENTITIES) && !s.rng.one_in(10) {
                s.w.buf[at + 1] = (incoming - 1) as u8;
            }
        }
        let mut data = std::mem::take(&mut s.w.buf);
        if turn > 0 && !data.is_empty() {
            match s.rng.below(25) {
                0 => data.truncate(s.rng.next() as usize % data.len()),
                1 => {
                    let at = s.rng.next() as usize % data.len();
                    data[at] = s.rng.byte();
                }
                2 if s.rng.one_in(4) => data.iter_mut().for_each(|b| *b = s.rng.byte()),
                _ => {}
            }
        }
        let who = [
            s.rng.below(6) as i32 - 1,
            if mvd { s.rng.below(6) as i32 - 1 } else { -1 },
        ];
        let ahead = if s.rng.one_in(40) {
            70
        } else {
            s.rng.below(4) as i32
        };
        let others = s.rng.one_in(6);
        packet(
            out,
            &Packet {
                incoming,
                outgoing: incoming + ahead,
                asked: NEWEST,
                who,
                for_others: others,
                data: &data,
            },
        );
        incoming += if s.rng.one_in(30) {
            1 + s.rng.below(70) as i32
        } else {
            1
        };

        if s.rng.one_in(4) {
            let mut line: Vec<u8> = s.rng.pick(&TEXTS).into();
            if s.rng.one_in(4) {
                line.truncate(s.rng.below(1 + line.len() as u32) as usize);
            }
            blob(out, b'L', &line);
        }
        if s.rng.one_in(8) {
            let mut w = Writer::new();
            for _ in 0..s.rng.below(4) {
                w.u32(8);
                w.u16(if s.rng.one_in(4) { 3 } else { 7 });
                let words = [
                    s.rng.next() as u16,
                    1 + s.rng.below(6) as u16,
                    s.rng.below(34) as u16,
                    s.rng.next() as u16,
                ];
                words.into_iter().for_each(|v| w.u16(v));
            }
            if s.rng.one_in(3) {
                w.u32(u32::MAX);
                w.u16(0);
            }
            blob(out, b'H', &w.buf);
        }
        if s.rng.one_in(20) {
            let size = s.rng.below(300);
            let bytes: Vec<u8> = (0..size).map(|_| s.rng.byte()).collect();
            blob(out, b'S', &bytes);
        }
    }
}

/// The packets of a QWD, with every extension announced: other clients record more than we know. A command takes 36 bytes, and 40 in the recordings of
/// some clients.
fn recording(path: &str, out: &mut Writer) {
    let file = std::fs::read(path).unwrap();
    let packets = [36, 40].into_iter().find_map(|size| packets(&file, size));
    let all = Extensions {
        fte: u32::MAX,
        fte2: u32::MAX,
        mvd1: u32::MAX,
    };
    start(out, false, false, all);
    for p in packets.unwrap() {
        packet(out, &p);
    }
}

fn packets(file: &[u8], command: usize) -> Option<Vec<Packet<'_>>> {
    let mut r = Reader::new(file);
    let mut out = Vec::new();
    let mut outgoing = 0;
    let mut newest = -1;
    let mut asked = std::collections::HashMap::new(); // by each of our moves: the frame we had then
    while !r.eof() {
        r.skip(4).ok()?;
        match r.u8().ok()? {
            0 => {
                r.skip(command).ok()?;
                outgoing += 1;
                asked.insert(outgoing, newest);
            }
            1 => {
                let size = r.u32().ok()? as usize;
                let mut m = Reader::new(r.bytes(size).ok()?);
                let (Ok(sequence), Ok(answered)) = (m.i32(), m.i32()) else {
                    continue;
                };
                if sequence != -1 {
                    newest = sequence & i32::MAX;
                    out.push(Packet {
                        incoming: newest,
                        outgoing,
                        asked: asked.get(&(answered & i32::MAX)).copied().unwrap_or(-1),
                        who: [-1, -1],
                        for_others: false,
                        data: m.bytes(m.size() - m.pos()).ok()?,
                    });
                }
            }
            2 => {
                outgoing = r.i32().ok()?;
                r.skip(4).ok()?;
            }
            _ => return None,
        }
    }
    Some(out)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (seed, sessions): (u64, u64) = (args[1].parse().unwrap(), args[2].parse().unwrap());
    let mut out = Writer::new();
    for i in 0..sessions {
        session(seed * 1_000_000 + i, &mut out);
    }
    for path in &args[4..] {
        recording(path, &mut out);
    }
    std::fs::write(&args[3], out.buf).unwrap();
}
