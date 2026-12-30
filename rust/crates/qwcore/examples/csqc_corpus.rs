//! Writes modules with random code for the comparison of the virtual machines: `csqc_corpus SEED COUNT FOLDER`. Most operands
//! are of the kind that the statement wants, so that much of the code runs; some are anything. See `parity/csqc.sh`.
#![allow(clippy::unwrap_used)] // a tool of ours

#[path = "common/random.rs"]
mod random;

use random::Random;

/// Where the globals of each kind are.
const FLOATS: [u32; 2] = [28, 60];
const VECTORS: [u32; 2] = [60, 90];
const ENTITIES: [u32; 2] = [90, 100];
const FIELDS: [u32; 2] = [100, 110];
const CALLS: [u32; 2] = [110, 140];
const TEXTS: [u32; 2] = [140, 170];
const POINTERS: [u32; 2] = [170, 176];
const GLOBALS: u32 = 176;
const FIELD_WORDS: i32 = 12;

const WORDS: [&str; 14] = [
    "",
    "one",
    "two",
    "12.75",
    "-3 rest",
    " 1e3",
    "a b (c) 'd e' \"f\"\"g\" // h",
    "%d %5.2f|%-6s|%v",
    "%g %e %x %i %%",
    "%+d %05d %.3s %c",
    "%h.1f %ld %u %X",
    "one two one",
    "v_forward",
    "% d %#x %.0f",
];
/// The builtins that are the same on every machine: not `random`.
const BUILTINS: [i32; 45] = [
    1, 9, 10, 12, 13, 14, 15, 26, 27, 36, 37, 38, 43, 51, 60, 61, 62, 81, 94, 95, 96, 97, 98, 102,
    114, 115, 116, 118, 119, 221, 441, 442, 471, 472, 473, 474, 475, 627, 999, 0, 14, 26, 115, 116,
    627,
];

struct Maker {
    r: Random,
}

impl Maker {
    fn of(&mut self, range: [u32; 2]) -> u16 {
        if self.r.below(60) == 0 {
            return self.r.below(GLOBALS + 4) as u16;
        }
        (range[0] + self.r.below(range[1] - range[0])) as u16
    }

    fn float(&mut self) -> u32 {
        match self.r.below(6) {
            0 => 0,
            1 => (self.r.below(9) as f32 - 4.0).to_bits(),
            2 => self.r.between(-1000.0, 1000.0).to_bits(),
            3 => self.r.between(0.0, 1.0).to_bits(),
            4 => (0.25 * self.r.below(40) as f32).to_bits(),
            _ => [
                0x8000_0000,
                0x7f80_0000,
                0x7fc0_0000,
                1,
                0x7f7f_ffff,
                0x4f00_0000,
            ][self.r.below(6) as usize],
        }
    }

    fn statement(&mut self) -> [u16; 4] {
        let (f, v) = (FLOATS, VECTORS);
        let (e, d, t, c, p) = (ENTITIES, FIELDS, TEXTS, CALLS, POINTERS);
        let any = [0, GLOBALS];
        let ops: [(u16, [[u32; 2]; 3]); 45] = [
            (1, [f, f, f]),
            (2, [v, v, f]),
            (3, [f, v, v]),
            (4, [v, f, v]),
            (5, [f, f, f]),
            (6, [f, f, f]),
            (7, [v, v, v]),
            (8, [f, f, f]),
            (9, [v, v, v]),
            (10, [f, f, f]),
            (11, [v, v, f]),
            (12, [t, t, f]),
            (13, [e, e, f]),
            (15, [f, f, f]),
            (16, [v, v, f]),
            (17, [t, t, f]),
            (18, [e, e, f]),
            (20, [f, f, f]),
            (21, [f, f, f]),
            (22, [f, f, f]),
            (23, [f, f, f]),
            (24, [e, d, f]),
            (25, [e, d, v]),
            (26, [e, d, t]),
            (27, [e, d, any]),
            (30, [e, d, p]),
            (30, [e, d, p]),
            (31, [f, f, any]),
            (31, [f, [4, 28], any]),
            (32, [v, v, any]),
            (32, [v, [4, 28], any]),
            (33, [t, t, any]),
            (33, [t, [4, 28], any]),
            (33, [[1, 2], t, any]),
            (34, [e, e, any]),
            (37, [f, p, any]),
            (38, [v, p, any]),
            (39, [t, p, any]),
            (44, [f, any, f]),
            (45, [v, any, f]),
            (46, [t, any, f]),
            (47, [e, any, f]),
            (62, [f, f, f]),
            (64, [f, f, f]),
            (65, [f, f, f]),
        ];
        match self.r.below(20) {
            0 => {
                // onwards, and now and then back
                let far = 1 + self.r.below(4) as u16;
                let far = if self.r.below(80) == 0 {
                    far.wrapping_neg()
                } else {
                    far
                };
                match self.r.below(3) {
                    0 => [61, far, 0, 0],
                    k => [48 + k as u16, self.of(f), far, 0],
                }
            }
            1..=4 => [51 + self.r.below(9) as u16, self.of(c), 0, 0],
            5 if self.r.below(8) == 0 => {
                [0; 4].map(|_: u16| self.r.below(70) as u16) // whatever it is
            }
            5 => [60, self.of(f), self.of(c), 0],
            _ => {
                let (op, [x, y, z]) = ops[self.r.below(ops.len() as u32) as usize];
                [op, self.of(x), self.of(y), self.of(z)]
            }
        }
    }

    fn module(&mut self) -> Vec<u8> {
        let mut text = vec![0];
        let mut named = |name: &str| {
            let at = text.len() as i32;
            text.extend(name.bytes());
            text.push(0);
            at
        };
        let words = WORDS.map(&mut named);
        let names = ["self", "time", "v_forward", "v_right", "v_up"];
        let places = [90, 28, 60, 63, 66];
        let kinds = [4, 2, 3, 3, 3];
        let defs = names.map(&mut named);
        let fields = ["frame", "think", "nextthink"].map(&mut named);
        let main = named("main");

        let mut code = vec![[0; 4]];
        let mut functions = vec![[0; 9]];
        let builtins = BUILTINS.len() as u32;
        for _ in 0..12 {
            let first = code.len() as i32;
            for _ in 0..4 + self.r.below(30) {
                code.push(self.statement());
            }
            code.push([43, self.of([0, GLOBALS - 3]), 0, 0]);
            let start = 28 + self.r.below(20) as i32;
            let count = self.r.below(3) as i32;
            let sizes = [0, 1, 2].map(|k| {
                let words = [1, 3, 1][self.r.below(3) as usize];
                if k < count { words << (8 * k) } else { 0 }
            });
            let sizes = sizes.iter().sum();
            let locals = 7 + self.r.below(20) as i32;
            functions.push([first, start, locals, 0, main, 0, count, sizes, 0]);
        }
        for _ in 0..20 {
            let number = BUILTINS[self.r.below(builtins) as usize];
            functions.push([-number, 0, 0, 0, main, 0, 0, 0, 0]);
        }

        let globals = (0..GLOBALS).map(|at| match at {
            0..28 => 0,
            28..90 => self.float(),
            90..100 => self.r.below(6),
            100..110 => self.r.below(FIELD_WORDS as u32 - 2),
            110..140 => self.r.below(functions.len() as u32),
            140..170 => words[self.r.below(words.len() as u32) as usize] as u32,
            _ => FIELD_WORDS as u32 * (1 + self.r.below(4)) + self.r.below(9),
        });
        let globals: Vec<u32> = globals.collect();

        let mut out = vec![0; 60];
        out[0] = 6;
        out[56..60].copy_from_slice(&FIELD_WORDS.to_le_bytes());
        let mut lump = |n: usize, count: usize, data: Vec<u8>| {
            let at = out.len() as u32;
            out[8 + 8 * n..][..4].copy_from_slice(&at.to_le_bytes());
            out[12 + 8 * n..][..4].copy_from_slice(&(count as u32).to_le_bytes());
            out.extend(data);
        };
        let bytes = code.iter().flatten().flat_map(|w| w.to_le_bytes());
        lump(0, code.len(), bytes.collect());
        let mut data = Vec::new();
        for k in 0..5 {
            data.extend(u16::to_le_bytes(kinds[k]));
            data.extend(u16::to_le_bytes(places[k]));
            data.extend(defs[k].to_le_bytes());
        }
        lump(1, 5, data);
        let mut data = Vec::new();
        for (k, name) in (0..).zip(fields) {
            data.extend(u16::to_le_bytes([2, 6, 2][k]));
            data.extend(u16::to_le_bytes(k as u16 * 3));
            data.extend(name.to_le_bytes());
        }
        lump(2, 3, data);
        let bytes = functions.iter().flatten().flat_map(|w| w.to_le_bytes());
        lump(3, functions.len(), bytes.collect());
        lump(4, text.len(), text);
        let bytes = globals.iter().flat_map(|w| w.to_le_bytes());
        lump(5, globals.len(), bytes.collect());
        // some are damaged
        if self.r.below(5) == 0 {
            for _ in 0..1 + self.r.below(4) {
                let at = self.r.below(out.len() as u32) as usize;
                // the version, and the counts that the programs of this comparison read for themselves
                if !(0..4).contains(&at) && !(32..56).contains(&at) {
                    out[at] = self.r.below(256) as u8;
                }
            }
        }
        out
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [seed, count, folder] = &arguments[..] else {
        eprintln!("usage: csqc_corpus SEED COUNT FOLDER");
        std::process::exit(2);
    };
    let mut maker = Maker {
        r: Random(seed.parse().unwrap()),
    };
    for k in 0..count.parse().unwrap() {
        let path = std::path::Path::new(folder).join(format!("{k:05}.dat"));
        std::fs::write(path, maker.module()).unwrap();
    }
}
