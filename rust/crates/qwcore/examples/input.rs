//! Mouse, sound mixer and frame pacing over made-up input: compared with `tools/compat/input.cpp`.

use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

use qwcore::client::mouse::{Mouse, MouseRate, mouse_accel, side_of};
use qwcore::client::pacing::{next_due, smooth_fps, variable_fps};
use qwcore::client::sound::{Mixer, StaticSound, Wav, load_wav, temp_event_sound};

type Out<'a> = std::io::BufWriter<std::io::StdoutLock<'a>>;

struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        self.0 >> 8
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u32) as i32
    }
    fn zero(&mut self, hi: i32) -> bool {
        self.range(0, hi) == 0
    }
    fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.next() as usize % all.len()]
    }
    fn tenths(&mut self, lo: i32, hi: i32) -> f32 {
        self.range(lo, hi) as f32 / 10.0
    }
    fn place(&mut self) -> [f32; 3] {
        std::array::from_fn(|_| self.range(-900, 900) as f32)
    }
}

const NAMES: [&str; 34] = [
    "m_filter",
    "m_accel",
    "m_accel_senscap",
    "m_accel_type",
    "m_accel_distance_mode",
    "m_accel_smooth_halflife",
    "m_accel_smooth",
    "m_accel_offset",
    "m_accel_power",
    "m_accel_cap_type",
    "m_accel_legacy",
    "m_accel_classic_offset",
    "m_accel_classic_accel",
    "m_accel_classic_exponent",
    "m_accel_classic_cap",
    "m_accel_linear_cap",
    "m_accel_linear_accel",
    "m_accel_linear_offset",
    "m_accel_natural_offset",
    "m_accel_natural_limit",
    "m_accel_natural_accel",
    "m_accel_jump_input",
    "m_accel_jump_output",
    "m_accel_jump_smooth",
    "m_accel_sync_speed",
    "m_accel_sync_motivity",
    "m_accel_sync_smooth",
    "m_accel_sync_gamma",
    "m_accel_sync_min",
    "m_accel_sync_max",
    "m_accel_power_offset",
    "m_accel_power_exponent",
    "m_accel_power_scale",
    "m_accel_power_cap",
];
const VALUES: [&str; 17] = [
    "0", "0", "0", "1", "1", "2", "0.5", "1.5", "0.1", "0.05", "3", "10", "-1", "nan", "", "1e3",
    "0.25x",
];
const KINDS: [&str; 9] = ["0", "1", "2", "3", "4", "5", "6", "7", "8"];
const POINTS: [&str; 8] = [
    "",
    "10,2;0,1",
    "0,1;5,1.5;5,2;20,3",
    "1,1",
    "x,1;2,2;3,3",
    "1,2z;4, 5;9 ,1",
    "1;2,2",
    " 3,1;-1,4;8,0.5",
];

fn mouse(r: &mut Rng, out: &mut Out<'_>) -> std::io::Result<()> {
    for round in 0..1200 {
        let mut v: HashMap<&str, &str> = NAMES.iter().map(|n| (*n, *r.of(&VALUES))).collect();
        v.insert("m_accel_type", KINDS[r.range(0, 8) as usize]);
        v.insert("m_accel_custom_points", r.of(&POINTS));
        let var = |n: &str| v[n];
        for k in 0..6 {
            let speed = f64::from(r.range(0, 4000)) / 50.0;
            writeln!(out, "accel {round} {k} {:.9e}", mouse_accel(speed, &var))?;
        }
        let mut m = Mouse::default();
        for k in 0..12 {
            let moved = std::array::from_fn(|_| {
                if r.zero(2) {
                    0.0
                } else {
                    r.range(-40, 40) as f32
                }
            });
            let seconds = f64::from(r.range(0, 200)) / 10000.0;
            let [x, y] = m.step(moved, seconds, r.tenths(1, 60), &var);
            writeln!(out, "step {round} {k} {x:.9e} {y:.9e}")?;
        }
    }
    for k in 0..8 {
        for socd in -1..5 {
            let side = side_of(k & 4 != 0, k & 2 != 0, k & 1 != 0, socd);
            writeln!(out, "side 0 0 {side}")?;
        }
    }
    for round in 0..40 {
        let mut rate = MouseRate::default();
        let mut at = 1000;
        let gap = 1_000_000_000 / r.range(100, 9000) as u64;
        for _ in 0..9000 {
            at += if r.zero(400) {
                r.range(0, 30_000_000) as u64
            } else {
                let most = if r.zero(9) { 3 } else { 1 };
                gap * r.range(1, most) as u64
            };
            let (dx, dy) = (r.range(-6, 6), r.range(-3, 3));
            rate.add(at, dx as f32, dy as f32);
        }
        let got = rate.result();
        let (hz, reached, full, gap) = (got.hz, got.reached, got.full, got.gap);
        writeln!(out, "rate {round} {hz} {reached} {full} {gap:.9e}")?;
    }
    Ok(())
}

fn pacing(r: &mut Rng, out: &mut Out<'_>) -> std::io::Result<()> {
    for k in 0..6000 {
        let hz = f64::from(k) / 2.0;
        write!(out, "fps {k} {}", variable_fps(hz))?;
        for fps in smooth_fps(hz) {
            write!(out, " {fps}")?;
        }
        writeln!(out)?;
    }
    let (mut due, mut now) = (0, 0);
    for k in 0..2000 {
        let most = if r.zero(9) { 9000 } else { 600 };
        now += r.range(0, most) as u64;
        due = next_due(if r.zero(99) { due + 5000 } else { due }, now, 250);
        writeln!(out, "due {k} 0 {due}")?;
    }
    Ok(())
}

fn file(r: &mut Rng) -> Vec<u8> {
    let mut f: Vec<u8> = Vec::new();
    let channels = r.range(1, 2) as u16;
    let bits: u16 = if r.zero(1) { 16 } else { 8 };
    let rate = if r.zero(9) {
        r.range(0, 200_000)
    } else {
        r.range(8000, 48000)
    };
    let size = r.range(0, 300);
    let chunk = |f: &mut Vec<u8>, name: &[u8; 4], len: i32| {
        f.extend_from_slice(name);
        f.extend_from_slice(&len.to_le_bytes());
    };
    f.extend_from_slice(b"RIFF\0\0\0\0WAVE");
    chunk(&mut f, b"fmt ", 16);
    for half in [1, channels, rate as u16, (rate >> 16) as u16, 0, 0, 0, bits] {
        f.extend_from_slice(&half.to_le_bytes());
    }
    if r.zero(2) {
        chunk(&mut f, b"LIST", 3);
        f.extend_from_slice(&[0; 4]);
    }
    chunk(&mut f, b"data", size);
    for _ in 0..size + (size & 1) {
        f.push(r.next() as u8);
    }
    if !r.zero(1) {
        chunk(&mut f, b"cue ", 28);
        f.extend_from_slice(&r.range(0, 1).to_le_bytes());
        f.extend_from_slice(&[0; 20]);
        f.extend_from_slice(&r.range(0, 200).to_le_bytes());
    }
    if r.zero(2) {
        // C++ works out the value before the place
        let value = r.next() as u8;
        let at = r.next() as usize % f.len();
        f[at] = value;
    }
    if r.zero(4) {
        f.truncate(r.next() as usize % f.len());
    }
    f
}

fn sound(r: &mut Rng, out: &mut Out<'_>) -> std::io::Result<()> {
    for kind in 0..16 {
        for dice in 0..20 {
            let s = temp_event_sound(kind, dice).unwrap_or("-");
            writeln!(out, "temp {kind} {dice} {s}")?;
        }
    }
    let mut good: Vec<Arc<Wav>> = Vec::new();
    for n in 0..600 {
        let Some(w) = load_wav(&file(r)) else {
            writeln!(out, "wav {n} 0 -1")?;
            continue;
        };
        let sum = w.samples.iter().fold(0.0f32, |sum, s| sum * 0.5 + s);
        let start = w.loop_start.map_or(-1, |k| k as i64);
        writeln!(
            out,
            "wav {n} {} {} {start} {sum:.9e}",
            w.samples.len(),
            w.rate
        )?;
        if !w.samples.is_empty() && good.len() < 40 {
            good.push(Arc::new(w));
        }
    }
    let mut m = Mixer::default();
    for k in 0..4000 {
        let p = r.place();
        match r.range(0, 9) {
            0 => {
                // the listener keeps the vector only for this turn, as in C++
                let right = if r.zero(1) {
                    [0.0, 1.0, 0.0]
                } else {
                    [1.0, 0.0, 0.0]
                };
                m.set_listener(p, right, r.range(0, 3));
            }
            1 => {
                let (e, c) = (r.range(0, 5), r.range(0, 3));
                m.stop(e, c);
            }
            2 => m.set_volume(r.tenths(-1, 12)),
            3 => {
                let which = r.range(0, 1) as usize;
                let w = if r.zero(5) { None } else { Some(r.of(&good)) };
                m.set_ambient(which, w, r.tenths(0, 10), 0.05);
            }
            4 => {
                if r.zero(20) {
                    m.clear();
                } else if r.zero(20) {
                    let many = r.range(0, 3);
                    let all: Vec<_> = (0..many)
                        .map(|_| {
                            let pos = r.place();
                            StaticSound {
                                wav: r.of(&good).clone(),
                                volume: r.tenths(0, 10),
                                attenuation: r.range(0, 6) as f32 / 2.0,
                                pos,
                            }
                        })
                        .collect();
                    m.set_statics(all);
                }
            }
            _ => {
                let (e, c) = (r.range(0, 5), r.range(0, 3));
                let w = r.of(&good);
                let v = r.tenths(0, 10);
                m.start(e, c, w, v, r.range(0, 4) as f32 / 2.0, p);
            }
        }
        let mut heard = [0.0f32; 32];
        m.mix(&mut heard, *r.of(&[44100, 48000, 96000]));
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for f in heard.as_chunks::<2>().0 {
            left = left * 0.5 + f[0];
            right = right * 0.5 + f[1];
        }
        writeln!(out, "mix {k} {} {left:.9e} {right:.9e}", m.voices())?;
    }
    Ok(())
}

fn main() -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut r = Rng(7);
    mouse(&mut r, &mut out)?;
    pacing(&mut r, &mut out)?;
    sound(&mut r, &mut out)?;
    out.flush()
}
