//! Classic particles on the protocol clock.
use crate::proto::{effects::TempEvent, svc::Parser};
use crate::world::collision::{Vec3, dot};
use std::array::from_fn;
use std::collections::BTreeMap;

const RAMP1: [i32; 8] = [0x6f, 0x6d, 0x6b, 0x69, 0x67, 0x65, 0x63, 0x61];
const RAMP2: [i32; 8] = [0x6f, 0x6e, 0x6d, 0x6c, 0x6b, 0x6a, 0x68, 0x66];
const RAMP3: [i32; 6] = [0x6d, 0x6b, 6, 5, 4, 3];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Static,
    Grav,
    SlowGrav,
    Fire,
    Explode,
    Explode2,
    Blob,
    Blob2,
}
use Kind::*;
#[derive(Clone, Copy, Default, Debug)]
pub struct Particle {
    pub org: Vec3,
    pub vel: Vec3,
    pub ramp: f32,
    pub die: f64,
    pub color: i32,
    pub kind: Kind,
}

pub(super) fn random(seed: &mut u32) -> i32 {
    *seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
    ((*seed >> 16) & 32767) as i32
}

pub struct Particles {
    pub teleports: bool,
    pub explosions: i32,
    live: Vec<Particle>,
    now: f64,
    seen: u64,
    trails: BTreeMap<usize, (Vec3, f32)>,
    tracer: i32,
    seed: u32,
}

impl Default for Particles {
    fn default() -> Self {
        Self {
            teleports: true,
            explosions: 0,
            live: Vec::new(),
            now: -1.,
            seen: 0,
            trails: BTreeMap::new(),
            tracer: 0,
            seed: 1,
        }
    }
}

impl Particles {
    pub const MAX: usize = 4096;
    pub fn live(&self) -> &[Particle] {
        &self.live
    }

    pub fn reset(&mut self) {
        self.live.clear();
        self.now = -1.;
        self.seen = 0;
        self.trails.clear();
    }

    pub fn feed(&mut self, p: &Parser, now: f64) {
        for e in p.fresh_events(&mut self.seen) {
            self.effect(e);
        }
        self.run(now);
    }

    pub fn effect(&mut self, event: TempEvent) {
        if event.kind == 11 && !self.teleports {
            return;
        }
        let Some(e) = event.as_explosion(self.explosions) else {
            return;
        };
        let (base, count) = match e.kind {
            0 => (0, 10),
            1 => (0, 20),
            2 => (0, 20 * usize::from(e.count)),
            7 => (20, 30),
            8 => (226, 20),
            12 => (73, 20 * usize::from(e.count)),
            13 => (225, 50),
            3 | 4 | 10 => (0, 1024),
            11 => (0, 896),
            _ => return,
        };
        let mut rnd = || random(&mut self.seed);
        for i in 0..count.min(Self::MAX - self.live.len()) {
            let mut p = Particle {
                die: e.time,
                ..Particle::default()
            };
            match e.kind {
                3 | 4 => {
                    if e.kind == 3 {
                        p.die += 5.;
                        p.color = RAMP1[0];
                        p.ramp = (rnd() & 3) as f32;
                        p.kind = if i & 1 != 0 { Explode } else { Explode2 };
                    } else {
                        p.die = e.time + 1. + f64::from(rnd() & 8) * 0.05;
                        p.kind = if i & 1 != 0 { Blob } else { Blob2 };
                        p.color = if i & 1 != 0 { 66 } else { 150 } + rnd() % 6;
                    }
                    for k in 0..3 {
                        p.org[k] = e.pos[k] + (rnd() % 32 - 16) as f32;
                        p.vel[k] = (rnd() % 512 - 256) as f32;
                    }
                }
                10 | 11 => {
                    p.kind = SlowGrav;
                    let dir = if e.kind == 10 {
                        p.die = e.time + 2. + f64::from(rnd() & 31) * 0.02;
                        p.color = 224 + (rnd() & 7);
                        let x = ((i as i32 % 32 - 16) * 8 + (rnd() & 7)) as f32;
                        let y = ((i as i32 / 32 - 16) * 8 + (rnd() & 7)) as f32;
                        p.org = [e.pos[0] + x, e.pos[1] + y, e.pos[2] + (rnd() & 63) as f32];
                        [x, y, 256.]
                    } else {
                        p.die = e.time + 0.2 + f64::from(rnd() & 7) * 0.02;
                        p.color = 7 + (rnd() & 7);
                        let grid = [i / 112, i / 14 % 8, i % 14].map(|v| v as f32 * 4.);
                        let offsets = [grid[0] - 16., grid[1] - 16., grid[2] - 24.];
                        p.org = from_fn(|k| e.pos[k] + offsets[k] + (rnd() & 3) as f32);
                        [offsets[1] * 8., offsets[0] * 8., offsets[2] * 8.]
                    };
                    let len = dot(&dir, &dir).sqrt();
                    let speed = 50. + (rnd() & 63) as f32;
                    if len > 0. {
                        p.vel = dir.map(|v| v / len * speed);
                    }
                }
                _ => {
                    p.die += 0.1 * f64::from(rnd() % 5);
                    p.color = (base & !7) + (rnd() & 7);
                    p.kind = Grav;
                    p.org = e.pos.map(|v| v + ((rnd() & 15) - 8) as f32);
                }
            }
            self.live.push(p);
        }
    }

    pub fn trail(&mut self, number: usize, flags: u32, org: Vec3, now: f64) {
        let Some(bit) = [1, 2, 4, 32, 16, 64, 128]
            .into_iter()
            .find(|b| flags & b != 0)
        else {
            return;
        };
        let (old, left) = self.trails.entry(number).or_insert((org, 0.));
        let from = std::mem::replace(old, org);
        let delta = from_fn(|k| org[k] - from[k]);
        let len = dot(&delta, &delta).sqrt();
        if len <= 0. {
            return;
        }
        if len >= 200. {
            *left = 0.;
            return;
        }
        let dir = delta.map(|v| v / len);
        let mut rnd = || random(&mut self.seed);
        while *left < len && self.live.len() < Self::MAX {
            let start: Vec3 = from_fn(|k| from[k] + dir[k] * *left);
            let mut p = Particle {
                die: now + 2.,
                org: start,
                ..Particle::default()
            };
            match bit {
                1 | 2 | 4 | 32 => {
                    if bit <= 2 {
                        p.ramp = ((rnd() & 3) + if bit == 2 { 2 } else { 0 }) as f32;
                        p.color = RAMP3[p.ramp as usize];
                        p.kind = Fire;
                    } else {
                        p.kind = Grav;
                        p.color = 67 + (rnd() & 3);
                    }
                    p.org = start.map(|v| v + (rnd() % 6 - 3) as f32);
                }
                16 | 64 => {
                    p.die = now + 0.5;
                    p.color = if bit == 16 { 52 } else { 230 } + ((self.tracer & 4) << 1);
                    let side = if self.tracer & 1 != 0 { 30. } else { -30. };
                    p.vel = [side * dir[1], -side * dir[0], 0.];
                    self.tracer = self.tracer.wrapping_add(1);
                }
                _ => {
                    p.die = now + 0.3;
                    p.color = 152 + (rnd() & 3);
                    p.org = start.map(|v| v + ((rnd() & 15) - 8) as f32);
                }
            }
            self.live.push(p);
            *left += if bit == 32 { 6. } else { 3. };
        }
        *left = (*left - len).max(0.);
    }

    pub fn run(&mut self, now: f64) {
        if now < self.now {
            self.live.clear();
            self.trails.clear();
        }
        let dt = if self.now < 0. {
            0.
        } else {
            (now - self.now) as f32
        };
        self.now = now;
        let grav = dt * 800. * 0.05;
        let dvel = 4. * dt;
        self.live.retain_mut(|p| {
            if p.die < now {
                return false;
            }
            for (o, v) in p.org.iter_mut().zip(p.vel) {
                *o += v * dt;
            }
            let (rate, ramp): (f32, &[i32]) = match p.kind {
                Fire => (5., &RAMP3),
                Explode => (10., &RAMP1),
                Explode2 => (15., &RAMP2),
                _ => (0., &[]),
            };
            if !ramp.is_empty() {
                p.ramp += dt * rate;
                let Some(&c) = ramp.get(p.ramp as usize) else {
                    return false;
                };
                p.color = c;
            }
            match p.kind {
                Static => return true,
                Fire => {
                    p.vel[2] += grav;
                    return true;
                }
                Explode | Blob => {
                    for v in &mut p.vel {
                        *v += *v * dvel;
                    }
                }
                Explode2 => {
                    for v in &mut p.vel {
                        *v -= *v * dt;
                    }
                }
                Blob2 => {
                    for v in &mut p.vel[..2] {
                        *v -= *v * dvel;
                    }
                }
                Grav | SlowGrav => {}
            }
            p.vel[2] -= grav;
            true
        });
    }
}
