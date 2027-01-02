//! Initial values for the particles animated by fx.vert.
use super::{
    particles::random,
    scene::{Scene, flame_kind},
};
use crate::{
    proto::{effects::TempEvent, svc::Parser},
    world::{
        bsp::{Lamp, SkyTriangle},
        collision::{
            CONTENTS_EMPTY, CONTENTS_SOLID, CONTENTS_WATER, Collision, Physent, Vec3, dot,
        },
    },
};
use std::{
    array::from_fn,
    collections::BTreeMap,
    f32::consts::{PI, TAU},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Glow,
    Smoke,
    Spark,
    Ring,
    Fire,
    Drop,
    Flame,
    Plasma,
    Shell,
    Wave,
    Scar,
    Ribbon,
    Stain,
    Thread,
    Mote,
    Halo,
}
use Shape::*;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FxParticle {
    pub org: Vec3,
    pub born: f32,
    pub vel: Vec3,
    pub life: f32,
    pub drag: f32,
    pub gravity: f32,
    pub size0: f32,
    pub size1: f32,
    pub color0: [u8; 4],
    pub color1: [u8; 4],
    pub shape: f32,
    pub seed: f32,
}

impl Default for FxParticle {
    fn default() -> Self {
        Self {
            org: Default::default(),
            born: Default::default(),
            vel: Default::default(),
            life: 1.,
            drag: Default::default(),
            gravity: Default::default(),
            size0: 1.,
            size1: 1.,
            color0: [255; 4],
            color1: [255; 4],
            shape: Default::default(),
            seed: Default::default(),
        }
    }
}

const _: () = assert!(size_of::<FxParticle>() == 64);
impl FxParticle {
    pub fn to_ne_bytes(&self) -> [u8; 64] {
        let [x, y, z] = self.org;
        let [u, v, w] = self.vel;
        let words = [
            x,
            y,
            z,
            self.born,
            u,
            v,
            w,
            self.life,
            self.drag,
            self.gravity,
            self.size0,
            self.size1,
            f32::from_ne_bytes(self.color0),
            f32::from_ne_bytes(self.color1),
            self.shape,
            self.seed,
        ]
        .map(f32::to_ne_bytes);
        let mut bytes = [0; 64];
        bytes.copy_from_slice(words.as_flattened());
        bytes
    }

    fn fade(&mut self, alpha: f32) {
        for c in [&mut self.color0, &mut self.color1] {
            c[3] = (c[3] as f32 * alpha) as u8;
        }
    }
}
pub const TRAIL_THIN: u32 = 1 << 24;
pub const TRAIL_SMOKY: u32 = 1 << 25;
pub const TRAIL_BLUE: u32 = 1 << 26;
pub const TRAIL_LAVA: u32 = 1 << 27;
pub const TRAIL_GREEN: u32 = 1 << 28;
pub const TRAIL_WAVE: u32 = 1 << 29;
pub fn trail_of(f: u32, kind: i32) -> u32 {
    if f & 3 == 0 {
        return f;
    }
    let own = if f & 1 != 0 { 1 } else { 2 };
    (f & !3)
        | match kind {
            0 => 0,
            2 => own ^ 3,
            3 => 1 | TRAIL_THIN,
            4 => 32,
            5 => 4,
            6 => 16,
            7 => 64,
            8 => 1 | TRAIL_BLUE,
            9 => 1 | TRAIL_LAVA,
            10 => 1 | TRAIL_GREEN,
            11 => 1 | TRAIL_WAVE,
            12 => 1 | TRAIL_SMOKY,
            _ => return f,
        }
}

const AMBER: u32 = 0xff9428ff;
const VIOLET: u32 = 0x8420c8ff;
const ICE: u32 = 0x70e8ffff;
const INDIGO: u32 = 0x4038ffff;
const ACID: u32 = 0x90ff50ff;
const TEAL: u32 = 0x00907cff;
const UP: Vec3 = [0., 0., 1.];
const ZERO: Vec3 = [0.; 3];
const MAX: usize = 16384;
fn length(v: Vec3) -> f32 {
    dot(&v, &v).sqrt()
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    from_fn(|k| a[k] - b[k])
}

fn offset(p: Vec3, d: Vec3, len: f32) -> Vec3 {
    from_fn(|k| p[k] + d[k] * len)
}

fn directions(mut visit: impl FnMut(Vec3, f32)) {
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let axes = [x, y, z].iter().filter(|&&v| v != 0).count();
                if axes == 1 || axes == 3 {
                    visit(
                        [x as f32, y as f32, z as f32],
                        if axes == 1 { 1. } else { 0.57735 },
                    );
                }
            }
        }
    }
}

fn surface(solid: Option<&Collision>, p: Vec3) -> Option<Vec3> {
    let solid = solid?;
    let mut sum = ZERO;
    directions(|d, len| {
        let d = d.map(|x| x * len);
        if solid.point_contents(&offset(p, d, 6.)) == CONTENTS_SOLID {
            sum = sub(sum, d);
        }
    });
    let len = length(sum);
    (len > 0.5).then(|| sum.map(|x| x / len))
}

fn nearest(solid: Option<&Collision>, p: Vec3, reach: f32) -> Option<(Vec3, Vec3)> {
    let solid = solid?;
    let mut best = 1.;
    let mut hit = None;
    directions(|d, len| {
        let t = solid.trace_line(&[Physent::default()], &p, &offset(p, d, reach * len));
        if !t.startsolid && t.fraction < best {
            best = t.fraction;
            hit = Some((offset(t.endpos, t.normal, 1.), t.normal));
        }
    });
    hit
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    None,
    New,
    Fire,
}

#[derive(Clone, Copy)]
struct Look(Shape, f32, f32, u32, u32, f32, f32, f32);
#[derive(Clone, Copy, Default, Debug)]
struct Trail {
    org: Vec3,
    left: f32,
    count: u32,
    last: Vec3,
    drawn: f32,
}

#[derive(Clone, Debug)]
pub struct Effects {
    pub teleports: bool,
    pub explosions: i32,
    pub blasts: Style,
    pub trails: Style,
    pub impacts: Style,
    pub gore: Style,
    pub gates: Style,
    pub bolts: Style,
    pub bolt_glow: f32,
    pub marks: bool,
    pub amount: f32,
    pub size: f32,
    pub time: f32,
    pub alpha: f32,
    pub blast_alpha: f32,
    pub blast_color: i32,
    pub trail_color: i32,
    pub blood_color: i32,
    pub blood: f32,
    out: Vec<FxParticle>,
    rain: Vec<FxParticle>,
    rain_at: f64,
    halo_at: f64,
    cleared: bool,
    epoch: f64,
    now: f64,
    seen: u64,
    paths: BTreeMap<usize, Trail>,
    beam_next: [f64; 32],
    flame_next: BTreeMap<usize, f64>,
    seed: u32,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            teleports: true,
            explosions: Default::default(),
            blasts: Style::New,
            trails: Style::New,
            impacts: Style::New,
            gore: Style::New,
            gates: Style::New,
            bolts: Style::New,
            bolt_glow: 1.,
            marks: true,
            amount: 1.,
            size: 1.,
            time: 1.,
            alpha: 1.,
            blast_alpha: 1.,
            blast_color: -1,
            trail_color: -1,
            blood_color: -1,
            blood: 1.,
            out: Default::default(),
            rain: Default::default(),
            rain_at: Default::default(),
            halo_at: Default::default(),
            cleared: true,
            epoch: -1.,
            now: -1.,
            seen: Default::default(),
            paths: Default::default(),
            beam_next: Default::default(),
            flame_next: Default::default(),
            seed: 1,
        }
    }
}

impl Effects {
    fn rnd(&mut self) -> f32 {
        random(&mut self.seed) as f32 / 32768.
    }

    fn crnd(&mut self) -> f32 {
        self.rnd() * 2. - 1.
    }

    fn begin(&mut self, t: f64) {
        if self.epoch < 0. {
            self.epoch = t;
        }
    }

    pub fn clock(&self, now: f64) -> f32 {
        (now - self.epoch) as f32
    }

    pub fn reset(&mut self) {
        self.out.clear();
        self.rain.clear();
        self.rain_at = 0.;
        self.halo_at = 0.;
        self.paths.clear();
        self.beam_next.fill(0.);
        self.flame_next.clear();
        self.cleared = true;
        self.epoch = -1.;
        self.now = -1.;
        self.seen = 0;
    }

    /// Reuse the caller's buffer. A true result discards the previous session's particles.
    pub fn take(&mut self, dst: &mut Vec<FxParticle>, solid: Option<&Collision>) -> bool {
        dst.clear();
        let adjust = self.amount != 1. || self.size != 1. || self.time != 1.;
        for mut p in self.out.drain(..) {
            let shape = p.shape as i32;
            if shape != Flame as i32 {
                if self.alpha < 1. {
                    p.fade(self.alpha);
                }
                if adjust {
                    p.size0 *= self.size;
                    p.size1 *= self.size;
                    p.life *= self.time;
                }
            }
            let small = [Smoke, Spark, Fire, Drop, Thread, Mote]
                .iter()
                .any(|&s| shape == s as i32);
            let amount = if small && adjust { self.amount } else { 1. };
            let mut count = amount.floor();
            if count != amount && (random(&mut self.seed) as f32 / 32768.) < amount - count {
                count += 1.;
            }
            for i in 0..(count as usize).min(MAX - dst.len()) {
                if i != 0 {
                    for v in &mut p.vel {
                        let factor = 0.7 + 0.6 * (random(&mut self.seed) as f32 / 32768.);
                        *v = *v * factor + (random(&mut self.seed) as f32 / 32768. * 2. - 1.) * 12.;
                    }
                }
                dst.push(p);
            }
        }
        dst.append(&mut self.rain);
        if let Some(s) = solid {
            for p in dst {
                if p.seed >= 0. && s.point_contents(&p.org) == CONTENTS_WATER {
                    p.seed = -1. - p.seed;
                }
            }
        }
        std::mem::take(&mut self.cleared)
    }

    fn emit(
        &mut self,
        Look(shape, a, b, c, d, life, drag, gravity): Look,
        org: Vec3,
        vel: Vec3,
        when: f64,
        scale: f32,
    ) {
        if self.out.len() >= MAX {
            return;
        }
        let size = 0.8 + 0.4 * self.rnd();
        let seed = self.rnd();
        self.out.push(FxParticle {
            org,
            born: self.clock(when),
            vel,
            life: life * scale,
            drag,
            gravity,
            size0: a * size,
            size1: b * size,
            color0: c.to_be_bytes(),
            color1: d.to_be_bytes(),
            shape: shape as i32 as f32,
            seed,
        });
    }
    #[allow(clippy::too_many_arguments)]
    fn burst(
        &mut self,
        look: Look,
        count: i32,
        org: Vec3,
        dir: Vec3,
        [spread, min, max]: Vec3,
        when: f64,
        jitter: f32,
    ) {
        for _ in 0..count {
            let r = loop {
                let r = from_fn(|_| self.crnd());
                let len = length(r);
                if (0.05..=1.).contains(&len) {
                    break r.map(|v| v / len);
                }
            };
            let away = dot(&r, &dir);
            let mut v = ZERO;
            let mut o = ZERO;
            let mut vl = 0.;
            for k in 0..3 {
                let half = if spread < 1.5 && away < 0. {
                    r[k] - 2. * away * dir[k]
                } else {
                    r[k]
                };
                v[k] = if spread < 1.5 {
                    dir[k] * (1. - spread) + half * spread
                } else {
                    half
                };
                o[k] = org[k] + half * jitter * self.rnd();
                vl += v[k] * v[k];
            }
            let speed = (min + (max - min) * self.rnd()) / vl.sqrt().max(0.05);
            let scale = 0.6 + 0.6 * self.rnd();
            self.emit(look, o, v.map(|x| x * speed), when, scale);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn ribbon(
        &mut self,
        a: Vec3,
        b: Vec3,
        from: f32,
        to: f32,
        w0: f32,
        w1: f32,
        c0: u32,
        c1: u32,
        life: f32,
        t: f64,
    ) {
        let n = self.out.len();
        self.emit(
            Look(Ribbon, w0, w1, c0, c1, life, from, to),
            a,
            sub(b, a),
            t,
            1.,
        );
        if let Some(p) = self.out.get_mut(n) {
            p.size0 = w0;
            p.size1 = w1;
            p.seed = 0.;
        }
    }

    fn dye(&mut self, since: usize, rgb: i32) {
        if rgb < 0 {
            return;
        }
        for p in &mut self.out[since..] {
            for c in [&mut p.color0, &mut p.color1] {
                let most = i32::from(c[0].max(c[1]).max(c[2]));
                let least = i32::from(c[0].min(c[1]).min(c[2]));
                for (v, channel) in c.iter_mut().zip(&rgb.to_be_bytes()[1..]) {
                    *v = (least + (most - least) * i32::from(*channel) / 255) as u8;
                }
            }
        }
    }

    fn recolour(&mut self, since: usize, green: bool) {
        for p in &mut self.out[since..] {
            if p.shape != Smoke as i32 as f32 {
                for c in [&mut p.color0, &mut p.color1] {
                    c.swap(0, if green { 1 } else { 2 });
                }
            }
        }
    }

    pub fn effect(&mut self, event: TempEvent, solid: Option<&Collision>) {
        if event.kind == 11 && !self.teleports {
            return;
        }
        let kind = if self.explosions == 1 || self.blasts == Style::New && self.explosions < 7 {
            0
        } else {
            self.explosions
        };
        self.begin(event.time);
        let Some(e) = event.as_explosion(kind) else {
            return;
        };
        let style = match e.kind {
            3 | 4 | 10 => self.blasts,
            11 => self.gates,
            12.. => self.gore,
            _ => self.impacts,
        };
        if style == Style::None {
            return;
        }
        let mut n = surface(solid, e.pos).unwrap_or(UP);
        let mut at = offset(e.pos, n, 1.5);
        let mut wall = false;
        if style == Style::New && e.kind != 11 {
            let reach = match e.kind {
                3 => 40.,
                12.. => 72.,
                _ => 12.,
            };
            if let Some((spot, out)) = nearest(solid, e.pos, reach) {
                at = spot;
                n = out;
                wall = true;
            }
        }
        let since = self.out.len();
        let t = e.time;
        let count = i32::from(e.count.clamp(1, 24));
        let hit = if e.kind == 12 {
            f32::from(e.count.clamp(1, 60))
        } else {
            14.
        };
        let blood = self.blood.clamp(0., 3.);
        let much = |v: f32| (v * blood).round() as i32;
        let center = offset(e.pos, UP, 4.);
        match (style, e.kind) {
            (Style::New, 0..=2) => {
                let m = if e.kind == 1 { 1.5 } else { 1. };
                self.emit(
                    Look(
                        Wave,
                        1.,
                        7. * m,
                        AMBER,
                        VIOLET,
                        0.22,
                        0.,
                        if wall { 1. } else { 0. },
                    ),
                    at,
                    n,
                    t,
                    1.,
                );
                if wall && self.marks && e.kind != 0 {
                    self.emit(
                        Look(Scar, 2.5 * m, 3. * m, 0xff9428c0, VIOLET, 0.9, 0., 1.),
                        at,
                        n,
                        t,
                        1.,
                    );
                }
                self.burst(
                    Look(Spark, 0.35, 0.12, AMBER, VIOLET, 0.32, 2.5, 350.),
                    if e.kind == 2 {
                        2 * count
                    } else {
                        (5. * m) as i32
                    },
                    at,
                    n,
                    [0.7, 90., 330.],
                    t,
                    if e.kind == 2 { 5.0 } else { 0. },
                );
                self.burst(
                    Look(Mote, 0.5, 0.2, AMBER, VIOLET, 0.8, 3., -10.),
                    if e.kind == 2 { 1 + count / 3 } else { 2 },
                    at,
                    n,
                    [0.8, 30., 130.],
                    t,
                    0.,
                );
            }
            (Style::New, 3) => {
                let scale = if self.explosions == 7 { 1.5 } else { 1. };
                let c = offset(e.pos, n, 10.);
                self.emit(
                    Look(Plasma, 14. * scale, 50. * scale, AMBER, VIOLET, 0.5, 0., 0.),
                    c,
                    ZERO,
                    t,
                    1.,
                );
                self.emit(
                    Look(
                        Shell,
                        10. * scale,
                        78. * scale,
                        0xff9428b0,
                        VIOLET,
                        0.26,
                        0.,
                        0.,
                    ),
                    c,
                    ZERO,
                    t,
                    1.,
                );
                self.emit(
                    Look(
                        Glow,
                        90. * scale,
                        60. * scale,
                        0xffa05048,
                        0x8420c800,
                        0.12,
                        0.,
                        0.,
                    ),
                    c,
                    ZERO,
                    t,
                    1.,
                );
                if wall {
                    self.emit(
                        Look(Wave, 14., 92. * scale, AMBER, VIOLET, 0.42, 0., 1.),
                        at,
                        n,
                        t,
                        1.,
                    );
                    if self.marks {
                        self.emit(
                            Look(Scar, 26. * scale, 30. * scale, AMBER, VIOLET, 2.6, 0., 1.),
                            at,
                            n,
                            t,
                            1.,
                        );
                    }
                }
                self.burst(
                    Look(Spark, 0.7, 0.15, AMBER, VIOLET, 0.55, 3.2, 120.),
                    26,
                    c,
                    n,
                    [0.95, 380., 900.],
                    t,
                    6.,
                );
                self.burst(
                    Look(Plasma, 3., 7., AMBER, VIOLET, 0.5, 2.2, 260.),
                    6,
                    c,
                    n,
                    [0.9, 140., 330.],
                    t,
                    8.,
                );
                self.burst(
                    Look(Mote, 0.9, 0.4, AMBER, VIOLET, 1.7, 2.6, -14.),
                    26,
                    c,
                    n,
                    [0.95, 60., 300.],
                    t,
                    14.,
                );
                if self.explosions == 8 {
                    self.recolour(since, true);
                }
            }
            (Style::New, 12 | 13) => {
                self.burst(
                    Look(Thread, 1.1, 0.5, 0xc8100cff, 0x500404ff, 0.75, 0.6, 620.),
                    much(8. + 1.6 * hit),
                    e.pos,
                    UP,
                    [2., 90., 330.],
                    t,
                    4.,
                );
                self.burst(
                    Look(Smoke, 3., 13., 0x8c0a08c0, 0x4a040400, 0.35, 3., 60.),
                    much(1. + hit / 10.0),
                    e.pos,
                    UP,
                    [2., 15., 60.],
                    t,
                    3.,
                );
                if e.kind == 13 {
                    self.burst(
                        Look(Spark, 0.5, 0.15, ICE, INDIGO, 0.25, 3., 200.),
                        8,
                        e.pos,
                        UP,
                        [2., 140., 420.],
                        t,
                        3.,
                    );
                }
                if wall && self.marks && blood > 0. {
                    self.emit(
                        Look(
                            Stain,
                            6. + 0.35 * hit,
                            9. + 0.45 * hit,
                            0x960c08e8,
                            0x3c0404ff,
                            6.,
                            0.,
                            1.,
                        ),
                        at,
                        n,
                        t + 0.12,
                        1.,
                    );
                }
            }
            (Style::New, 4) => {
                self.emit(
                    Look(Plasma, 14., 54., ICE, INDIGO, 0.55, 0., 0.),
                    e.pos,
                    ZERO,
                    t,
                    1.,
                );
                self.emit(
                    Look(Shell, 10., 84., ICE, INDIGO, 0.3, 0., 0.),
                    e.pos,
                    ZERO,
                    t,
                    1.,
                );
                self.burst(
                    Look(Spark, 0.7, 0.15, ICE, INDIGO, 0.6, 3., 120.),
                    26,
                    e.pos,
                    UP,
                    [2., 340., 800.],
                    t,
                    6.,
                );
                self.burst(
                    Look(Mote, 0.9, 0.4, ICE, INDIGO, 1.7, 2.6, -14.),
                    24,
                    e.pos,
                    UP,
                    [2., 60., 300.],
                    t,
                    14.,
                );
            }
            (Style::New, 7 | 8) => {
                self.emit(
                    Look(
                        Wave,
                        1.,
                        14.,
                        if e.kind == 7 { ACID } else { AMBER },
                        if e.kind == 7 { TEAL } else { VIOLET },
                        0.3,
                        0.,
                        if wall { 1. } else { 0. },
                    ),
                    at,
                    n,
                    t,
                    1.,
                );
                self.burst(
                    Look(
                        Spark,
                        0.5,
                        0.15,
                        if e.kind == 7 { ACID } else { AMBER },
                        if e.kind == 7 { TEAL } else { VIOLET },
                        0.4,
                        2.5,
                        300.,
                    ),
                    10,
                    at,
                    n,
                    [0.8, 80., 300.],
                    t,
                    0.,
                );
            }
            (Style::New, 11) => {
                let c = center;
                self.emit(
                    Look(Shell, 14., 46., ICE, INDIGO, 0.45, 0., 0.),
                    c,
                    ZERO,
                    t,
                    1.,
                );
                self.emit(
                    Look(Glow, 56., 30., 0x70e8ff90, 0x4038ff00, 0.25, 0., 0.),
                    c,
                    ZERO,
                    t,
                    1.,
                );
                for i in 0..4 {
                    let ring = [e.pos[0], e.pos[1], e.pos[2] - 22. + 18. * i as f32];
                    self.emit(
                        Look(Wave, 10., 40.0 - 5. * i as f32, ICE, INDIGO, 0.38, 0., 0.),
                        ring,
                        UP,
                        t + 0.05 * f64::from(i),
                        1.,
                    );
                }
                self.burst(
                    Look(Mote, 0.8, 0.3, ICE, INDIGO, 1.3, 2.2, -45.),
                    22,
                    c,
                    UP,
                    [2., 20., 110.],
                    t,
                    24.,
                );
                for i in 0..6 {
                    let i = i as f32;
                    #[allow(clippy::approx_constant)] // Rounded in the original teleport spiral.
                    let a = i * 1.0472 + self.rnd();
                    let x = e.pos[0] + a.cos() * 15.;
                    let y = e.pos[1] + a.sin() * 15.;
                    let low = [x, y, e.pos[2] - 24.];
                    let top = [x, y, e.pos[2] + 44.];
                    let scale = 0.5 + 0.25 * self.rnd();
                    self.ribbon(
                        low,
                        top,
                        40.0 * i,
                        40.0 * i + 68.,
                        2.,
                        7.,
                        ICE,
                        INDIGO,
                        scale,
                        t,
                    );
                }
            }
            (_, 0 | 1) => {
                let m = if e.kind == 1 { 2 } else { 1 };
                self.emit(
                    Look(
                        Glow,
                        7.0 + 3. * m as f32,
                        3.,
                        0xffb050a0,
                        0xff602000,
                        0.09,
                        0.,
                        0.,
                    ),
                    at,
                    ZERO,
                    t,
                    1.,
                );
                self.burst(
                    Look(Spark, 0.45, 0.2, 0xffd080ff, 0xff5010c0, 0.4, 1.5, 700.),
                    5 * m,
                    at,
                    n,
                    [0.75, 80., 280.],
                    t,
                    0.,
                );
                self.burst(
                    Look(Smoke, 2., 9., 0x9a948c70, 0x7a767000, 0.7, 3., -20.),
                    1,
                    at,
                    n,
                    [0.4, 15., 40.],
                    t,
                    0.,
                );
            }
            (_, 2) => {
                self.emit(
                    Look(Glow, 9., 4., 0xffc070a0, 0xff602000, 0.08, 0., 0.),
                    at,
                    ZERO,
                    t,
                    1.,
                );
                self.burst(
                    Look(Spark, 0.4, 0.2, 0xffdc98ff, 0xff5010c0, 0.35, 1.5, 700.),
                    3 * count,
                    at,
                    n,
                    [0.8, 80., 300.],
                    t,
                    5.,
                );
                self.burst(
                    Look(Smoke, 2., 11., 0xa09a9080, 0x7a767000, 0.9, 3., -20.),
                    1 + count / 4,
                    at,
                    n,
                    [0.4, 20., 60.],
                    t,
                    4.,
                );
            }
            (_, 7) => {
                self.burst(
                    Look(Drop, 0.9, 0.3, 0x70ff40ff, 0x208010ff, 0.6, 1., 600.),
                    10,
                    at,
                    n,
                    [0.8, 60., 200.],
                    t,
                    0.,
                );
                self.emit(
                    Look(Glow, 16., 8., 0x60ff30a0, 0x20801000, 0.25, 0., 0.),
                    at,
                    ZERO,
                    t,
                    1.,
                );
            }
            (_, 8) => {
                self.burst(
                    Look(Spark, 0.6, 0.2, 0xffa030ff, 0xff3000c0, 0.5, 1.5, 400.),
                    12,
                    at,
                    n,
                    [0.8, 60., 220.],
                    t,
                    0.,
                );
                self.emit(
                    Look(Fire, 5., 14., 0xff9030ff, 0xa0200080, 0.35, 0., 0.),
                    at,
                    ZERO,
                    t,
                    1.,
                );
            }
            (_, 12) => {
                self.burst(
                    Look(Smoke, 4., 17., 0x960a08e0, 0x4a040400, 0.55, 3., 60.),
                    much(2. + hit / 4.0),
                    e.pos,
                    UP,
                    [2., 15., 75.],
                    t,
                    4.,
                );
                self.burst(
                    Look(Drop, 1.5, 0.7, 0xb00c0aff, 0x500404ff, 0.85, 0.5, 700.),
                    much(10. + 2.5 * hit),
                    e.pos,
                    UP,
                    [2., 50., 230.],
                    t,
                    5.,
                );
                self.burst(
                    Look(Drop, 0.7, 0.3, 0xc81410ff, 0x600404ff, 0.7, 0.5, 700.),
                    much(8. + 1.5 * hit),
                    e.pos,
                    UP,
                    [2., 120., 340.],
                    t,
                    3.,
                );
            }
            (_, 13) => {
                self.burst(
                    Look(Drop, 1.3, 0.6, 0xb00c0aff, 0x500404ff, 0.8, 0.5, 700.),
                    much(22.),
                    e.pos,
                    UP,
                    [2., 50., 240.],
                    t,
                    4.,
                );
                self.burst(
                    Look(Spark, 0.4, 0.15, 0xa0d0ffff, 0x3060ffc0, 0.25, 3., 200.),
                    8,
                    e.pos,
                    UP,
                    [2., 100., 320.],
                    t,
                    3.,
                );
                self.emit(
                    Look(Glow, 20., 8., 0x70a0ff90, 0x2040c000, 0.12, 0., 0.),
                    e.pos,
                    ZERO,
                    t,
                    1.,
                );
            }
            (_, 3) => {
                let at = offset(e.pos, n, 8.);
                self.emit(
                    Look(Glow, 80., 55., 0xffc070a0, 0xff601000, 0.12, 0., 0.),
                    at,
                    ZERO,
                    t,
                    1.,
                );
                self.emit(
                    Look(Glow, 75., 120., 0xff702048, 0xa0200000, 0.55, 0., 0.),
                    at,
                    ZERO,
                    t,
                    1.,
                );
                self.emit(
                    Look(Ring, 12., 95., 0xffc08060, 0xff602000, 0.3, 0., 0.),
                    at,
                    ZERO,
                    t,
                    1.,
                );
                self.burst(
                    Look(Fire, 8., 27., 0xffa038ff, 0x902004ff, 0.5, 4.5, -60.),
                    18,
                    at,
                    n,
                    [0.95, 60., 210.],
                    t,
                    10.,
                );
                self.burst(
                    Look(Smoke, 14., 46., 0x3c3632c0, 0x55524e00, 1.7, 2.4, -45.),
                    9,
                    at,
                    n,
                    [0.9, 30., 110.],
                    t + 0.08,
                    16.,
                );
                self.burst(
                    Look(Spark, 0.55, 0.2, 0xffd890ff, 0xff4008e0, 0.9, 1.1, 620.),
                    38,
                    at,
                    n,
                    [0.95, 160., 560.],
                    t,
                    6.,
                );
                self.burst(
                    Look(Glow, 1.6, 0.7, 0xff9030ff, 0xff3000ff, 1.6, 1.8, 90.),
                    14,
                    at,
                    n,
                    [0.95, 60., 220.],
                    t,
                    14.,
                );
                if self.explosions == 7 {
                    for p in &mut self.out[since..] {
                        p.size0 *= 1.5;
                        p.size1 *= 1.5;
                        for v in &mut p.vel {
                            *v *= 1.5;
                        }
                    }
                }
                if self.explosions == 8 {
                    self.recolour(since, true);
                }
            }
            (_, 4) => {
                self.emit(
                    Look(Glow, 90., 50., 0xb070ffe0, 0x40108000, 0.3, 0., 0.),
                    e.pos,
                    ZERO,
                    t,
                    1.,
                );
                self.emit(
                    Look(Ring, 10., 100., 0xa060ffb0, 0x40108000, 0.4, 0., 0.),
                    e.pos,
                    ZERO,
                    t,
                    1.,
                );
                self.burst(
                    Look(Fire, 9., 32., 0xa060ffff, 0x301080ff, 0.7, 4., -40.),
                    14,
                    e.pos,
                    UP,
                    [2., 60., 220.],
                    t,
                    10.,
                );
                self.burst(
                    Look(Spark, 0.55, 0.2, 0xd0a0ffff, 0x6020ffe0, 1.0, 1.1, 500.),
                    40,
                    e.pos,
                    UP,
                    [2., 150., 480.],
                    t,
                    6.,
                );
            }
            (_, 10) => {
                for i in 0..140 {
                    let o = [
                        e.pos[0] + self.crnd() * 130.,
                        e.pos[1] + self.crnd() * 130.,
                        e.pos[2] + self.rnd() * 40.,
                    ];
                    let v = [
                        (o[0] - e.pos[0]) * 0.6,
                        (o[1] - e.pos[1]) * 0.6,
                        160. + self.rnd() * 260.,
                    ];
                    if i % 5 == 0 {
                        self.emit(
                            Look(Fire, 12., 36., 0xff8020ff, 0xa02000ff, 1.1, 1., 160.),
                            o,
                            v,
                            t,
                            1.,
                        );
                    } else {
                        self.emit(
                            Look(Glow, 3., 1., 0xffa030ff, 0xff3000ff, 1.8, 0.3, 320.),
                            o,
                            v,
                            t,
                            1.,
                        );
                    }
                }
            }
            (_, 11) => {
                let c = center;
                self.emit(
                    Look(Glow, 60., 34., 0xa0c8ffe0, 0x4030ff00, 0.35, 0., 0.),
                    c,
                    ZERO,
                    t,
                    1.,
                );
                self.emit(
                    Look(Ring, 8., 62., 0x90d0ffc0, 0x5040ff00, 0.4, 0., 0.),
                    c,
                    ZERO,
                    t,
                    1.,
                );
                for i in 0..64 {
                    let a = i as f32 * 0.61803 * TAU;
                    let r = 10. + 14. * self.rnd();
                    let (s, q) = a.sin_cos();
                    let o = [
                        e.pos[0] + q * r,
                        e.pos[1] + s * r,
                        e.pos[2] - 24. + 56. * self.rnd(),
                    ];
                    let v = [
                        -s * 130. + q * 40.,
                        q * 130. + s * 40.,
                        30. + 90. * self.rnd(),
                    ];
                    let scale = 0.6 + 0.6 * self.rnd();
                    self.emit(
                        Look(Spark, 0.6, 0.2, 0xc0e8ffff, 0x6040ffd0, 0.6, 2.2, -60.),
                        o,
                        v,
                        t,
                        scale,
                    );
                }
                self.burst(
                    Look(Glow, 2., 0.6, 0xb0d8ffff, 0x7040ffff, 0.9, 2., -40.),
                    20,
                    c,
                    UP,
                    [2., 20., 90.],
                    t,
                    26.,
                );
            }
            _ => {}
        }
        if self.blast_alpha < 1. && matches!(event.kind, 3 | 4) {
            for p in &mut self.out[since..] {
                p.fade(self.blast_alpha);
            }
        }
        self.dye(
            since,
            match event.kind {
                3 | 4 | 10 => self.blast_color,
                12.. => self.blood_color,
                _ => -1,
            },
        );
    }

    pub fn bolt(&mut self, end: Vec3, solid: Option<&Collision>, now: f64) {
        self.begin(now);
        let Some(n) = surface(solid, end) else { return };
        let at = offset(end, n, 3.);
        let glow = self.bolt_glow.clamp(0., 1.);
        let dim = |c: u32| (c & !255) | (((c & 255) as f32 * glow) as u32);
        match self.bolts {
            Style::None => {}
            Style::New => {
                self.emit(
                    Look(Shell, 5., 15., dim(ICE), dim(INDIGO), 0.14, 0., 0.),
                    at,
                    ZERO,
                    now,
                    1.,
                );
                self.emit(
                    Look(Wave, 3., 24., dim(ICE), dim(INDIGO), 0.2, 0., 1.),
                    at,
                    n,
                    now,
                    1.,
                );
                if self.marks {
                    self.emit(Look(Scar, 6., 7., ICE, INDIGO, 1.1, 0., 1.), at, n, now, 1.);
                }
                self.burst(
                    Look(Spark, 0.6, 0.15, dim(ICE), dim(INDIGO), 0.3, 3., 200.),
                    5,
                    at,
                    n,
                    [0.8, 160., 480.],
                    now,
                    0.,
                );
            }
            Style::Fire => {
                self.emit(
                    Look(Glow, 34., 20., dim(0x90c0ffd0), 0x3050ff00, 0.1, 0., 0.),
                    at,
                    ZERO,
                    now,
                    1.,
                );
                self.emit(
                    Look(Glow, 7., 3., 0xffc890ff, 0xff401000, 0.7, 0., 0.),
                    at,
                    ZERO,
                    now,
                    1.,
                );
                self.burst(
                    Look(Spark, 0.6, 0.2, 0xe0f0ffff, 0x4060ffd0, 0.4, 2., 600.),
                    7,
                    at,
                    n,
                    [0.8, 120., 380.],
                    now,
                    0.,
                );
                if self.rnd() < 0.5 {
                    self.burst(
                        Look(Smoke, 3., 14., 0x70707890, 0x50505800, 0.9, 2., -40.),
                        1,
                        at,
                        n,
                        [0.5, 15., 50.],
                        now,
                        0.,
                    );
                }
            }
        }
    }

    pub fn feed(&mut self, p: &Parser, solid: Option<&Collision>, seen: Option<&Scene>) {
        let now = seen.map_or(p.now, |s| s.now);
        if now < self.now {
            self.reset();
        }
        self.begin(now);
        self.now = now;
        for e in p.fresh_events(&mut self.seen) {
            if now - e.time < 2. {
                self.effect(e, solid);
            }
        }
        for (i, b) in p.beams.iter().enumerate() {
            if b.kind == 0 || b.end_time < now || self.beam_next[i] > now {
                continue;
            }
            self.beam_next[i] = now + 0.04;
            let end = seen
                .and_then(|s| s.beam_ends.get(i))
                .copied()
                .unwrap_or(b.end);
            self.bolt(end, solid, now);
        }
    }

    pub fn flames(&mut self, s: &Scene, eye: Vec3, now: f64) {
        for e in &s.entities {
            let kind = flame_kind(e);
            if kind == 0 {
                continue;
            }
            self.begin(now);
            let d = sub(e.origin, eye);
            if dot(&d, &d) > 1600. * 1600. {
                self.flame_next.insert(e.number, 0.);
                continue;
            }
            let big = if kind == 3 { 1.9 } else { 1. };
            let foot = if kind == 1 { 1. } else { -12. };
            let mut next = self
                .flame_next
                .get(&e.number)
                .copied()
                .unwrap_or(0.)
                .max(now - 1.);
            let at = [e.origin[0], e.origin[1], e.origin[2] + foot + 15. * big];
            while next <= now {
                if self.out.len() < MAX {
                    self.out.push(FxParticle {
                        org: at,
                        born: self.clock(next),
                        life: 0.125,
                        size0: 6.5 * big,
                        size1: 15.5 * big,
                        shape: Flame as i32 as f32,
                        seed: (e.number % 61) as f32 / 61.,
                        ..FxParticle::default()
                    });
                }
                let low = offset(at, UP, -7. * big);
                let top = offset(at, UP, 9. * big);
                self.emit(
                    Look(
                        Glow,
                        21. * big,
                        19. * big,
                        0xff782c1c,
                        0xff601800,
                        0.5,
                        0.,
                        0.,
                    ),
                    low,
                    ZERO,
                    next,
                    1.,
                );
                let rise = [self.crnd() * 5., self.crnd() * 5., 26. + 14. * self.rnd()];
                if self.rnd() < 0.4 {
                    let scale = 0.7 + 0.6 * self.rnd();
                    self.emit(
                        Look(
                            Smoke,
                            2.4 * big,
                            9. * big,
                            0x34302c50,
                            0x2c2a2800,
                            1.6,
                            0.7,
                            -12.,
                        ),
                        top,
                        rise,
                        next,
                        scale,
                    );
                }
                if self.rnd() < 0.3 * big {
                    let fly = [self.crnd() * 17., self.crnd() * 17., 36. + 44. * self.rnd()];
                    let scale = 0.6 + 0.7 * self.rnd();
                    self.emit(
                        Look(Glow, 0.6, 0.3, 0xffa040ff, 0xff3000ff, 1.4, 0.5, -8.),
                        low,
                        fly,
                        next,
                        scale,
                    );
                }
                if next + 0.125 == next {
                    break;
                }
                next += 0.125;
            }
            self.flame_next.insert(e.number, next);
        }
    }

    pub fn rain(&mut self, solid: &Collision, sky: &[SkyTriangle], eye: Vec3, now: f64, much: f32) {
        if much <= 0. || much.is_nan() || sky.is_empty() {
            return;
        }
        self.begin(now);
        let step = 1. / (1200. * f64::from(much.min(4.)));
        self.rain_at = self.rain_at.max(now - 0.25);
        while self.rain_at <= now {
            let when = self.rain_at;
            self.rain_at += step;
            if self.rain_at == when {
                break;
            }
            let way = self.rnd() * TAU;
            let far = 700. * self.rnd().sqrt();
            let mut p = [
                eye[0] + way.cos() * far,
                eye[1] + way.sin() * far,
                eye[2] + 40.,
            ];
            if solid.point_contents(&p) != CONTENTS_EMPTY {
                continue;
            }
            let from = p[2];
            let mut roof = 1e9f32;
            for t in sky {
                let ux = t[3] - t[0];
                let uy = t[4] - t[1];
                let vx = t[6] - t[0];
                let vy = t[7] - t[1];
                let x = p[0] - t[0];
                let y = p[1] - t[1];
                let area = ux * vy - uy * vx;
                if area.abs() < 0.01 {
                    continue;
                }
                let a = (x * vy - y * vx) / area;
                let b = (ux * y - uy * x) / area;
                let z = t[2] + a * (t[5] - t[2]) + b * (t[8] - t[2]);
                if a >= 0. && b >= 0. && a + b <= 1. && z > from {
                    roof = roof.min(z);
                }
            }
            if roof > from + 4096. {
                continue;
            }
            while p[2] < roof - 2. && solid.point_contents(&p) == CONTENTS_EMPTY {
                if p[2] + 16. == p[2] {
                    break;
                }
                p[2] += 16.;
            }
            if p[2] < roof - 2. {
                continue;
            }
            let top = (roof - 2.).min(from + 320.);
            p[2] = from;
            let mut inside = CONTENTS_EMPTY;
            while inside == CONTENTS_EMPTY && p[2] > from - 1200. {
                if p[2] - 16. == p[2] {
                    break;
                }
                p[2] -= 16.;
                inside = solid.point_contents(&p);
            }
            for _ in 0..8 {
                if inside == CONTENTS_EMPTY {
                    break;
                }
                p[2] += 2.;
                inside = solid.point_contents(&p);
            }
            let life = (top - p[2]) / 900.;
            if life <= 0.02 {
                continue;
            }
            let since = self.out.len();
            let start = [p[0], p[1], top];
            let down = [0., 0., -900.];
            self.emit(
                Look(Spark, 0.32, 0.32, 0xa0b4cc80, 0xa0b4cc80, life, 0., 0.),
                start,
                down,
                when,
                1.,
            );
            if far < 450. {
                self.emit(
                    Look(Wave, 0.5, 5., 0x8fa4c050, 0x50607000, 0.3, 0., 1.),
                    p,
                    UP,
                    when + f64::from(life),
                    1.,
                );
            }
            self.rain.extend(self.out.drain(since..));
        }
    }

    pub fn coronas(&mut self, lamps: &[Lamp], eye: Vec3, now: f64, strength: f32) {
        if strength <= 0. || strength.is_nan() || lamps.is_empty() || now < self.halo_at {
            return;
        }
        self.begin(now);
        let from = if now - self.halo_at < 0.25 {
            self.halo_at
        } else {
            now
        };
        self.halo_at = from + 0.25;
        for l in lamps {
            let d = sub(l.pos, eye);
            if dot(&d, &d) > 1600. * 1600. {
                continue;
            }
            let [_, r, g, b] = l.rgb.to_be_bytes();
            let color = [r, g, b, (strength.min(2.) * 127.) as u8];
            self.rain.push(FxParticle {
                org: l.pos,
                vel: l.normal,
                born: self.clock(from),
                life: 0.25,
                size0: l.size,
                size1: l.size,
                shape: Halo as i32 as f32,
                color0: color,
                color1: color,
                ..FxParticle::default()
            });
        }
    }

    pub fn trail(&mut self, number: usize, flags: u32, org: Vec3, now: f64) {
        let Some(bit) = [1, 2, 4, 32, 16, 64, 128]
            .into_iter()
            .find(|b| flags & b != 0)
        else {
            return;
        };
        if self.trails == Style::None {
            return;
        }
        self.begin(now);
        let mut tr = *self.paths.entry(number).or_insert(Trail {
            org,
            last: org,
            ..Trail::default()
        });
        let from = tr.org;
        let delta = sub(org, from);
        let len = length(delta);
        if len <= 0. {
            return;
        }
        tr.org = org;
        if len >= 200. {
            tr.left = 0.;
            tr.last = org;
            self.paths.insert(number, tr);
            return;
        }
        let since = self.out.len();
        let special = flags & (TRAIL_THIN | TRAIL_SMOKY | TRAIL_LAVA | TRAIL_WAVE) != 0;
        let recolour = flags & (TRAIL_BLUE | TRAIL_GREEN) != 0;
        if self.trails == Style::New && bit <= 2 && !special {
            let piece = length(sub(org, tr.last));
            if piece >= 12. {
                if bit == 1 {
                    self.ribbon(
                        tr.last,
                        org,
                        tr.drawn,
                        tr.drawn + piece,
                        5.,
                        13.,
                        AMBER,
                        VIOLET,
                        0.75,
                        now,
                    );
                } else {
                    self.ribbon(
                        tr.last,
                        org,
                        tr.drawn,
                        tr.drawn + piece,
                        2.5,
                        6.,
                        ACID,
                        TEAL,
                        0.6,
                        now,
                    );
                }
                if recolour {
                    self.recolour(since, flags & TRAIL_GREEN != 0);
                }
                if self.rnd() < piece / 60. {
                    self.burst(
                        Look(
                            Mote,
                            0.6,
                            0.25,
                            if bit == 1 { AMBER } else { ACID },
                            if bit == 1 { VIOLET } else { TEAL },
                            0.9,
                            1.5,
                            -8.,
                        ),
                        1,
                        org,
                        UP,
                        [2., 8., 40.],
                        now,
                        0.,
                    );
                }
                tr.last = org;
                tr.drawn = (tr.drawn + piece) % 5711.986;
            }
        } else {
            let d = delta.map(|v| v / len);
            let step = match bit {
                1 => 5.,
                2 => 7.,
                32 => 14.,
                _ => 8.,
            };
            while tr.left < len {
                let o = offset(from, d, tr.left);
                let drift = from_fn(|_| self.crnd() * 8.);
                match bit {
                    1 if special => {
                        if flags & TRAIL_WAVE != 0 {
                            let flat = d[0].hypot(d[1]);
                            let side = if flat < 0.01 {
                                [1., 0., 0.]
                            } else {
                                [-d[1] / flat, d[0] / flat, 0.]
                            };
                            let up: Vec3 = from_fn(|k| {
                                d[(k + 1) % 3] * side[(k + 2) % 3]
                                    - d[(k + 2) % 3] * side[(k + 1) % 3]
                            });
                            for turn in [0., PI] {
                                let a = tr.count as f32 * 0.35 + turn;
                                let at = offset(offset(o, side, a.cos() * 5.), up, a.sin() * 5.);
                                self.emit(
                                    Look(Glow, 2.6, 0.8, 0xff8030ff, 0xff200000, 0.45, 0., 0.),
                                    at,
                                    ZERO,
                                    now,
                                    1.,
                                );
                            }
                        } else if flags & TRAIL_LAVA != 0 {
                            self.emit(
                                Look(Fire, 4., 9., 0xff7020ff, 0xa01804ff, 0.4, 1.5, -20.),
                                o,
                                drift,
                                now,
                                1.,
                            );
                            if tr.count.is_multiple_of(2) {
                                self.emit(
                                    Look(Drop, 1.2, 0.4, 0xffa030ff, 0xc02000ff, 0.8, 0.5, 500.),
                                    o,
                                    drift,
                                    now,
                                    1.,
                                );
                            }
                        } else {
                            self.emit(
                                Look(Fire, 2.4, 3.5, 0xffa040ff, 0xd03008ff, 0.1, 2., 0.),
                                o,
                                drift,
                                now,
                                1.,
                            );
                            if flags & TRAIL_SMOKY != 0 {
                                let scale = 0.7 + 0.6 * self.rnd();
                                self.emit(
                                    Look(Smoke, 4., 17., 0x8c867c90, 0x70706c00, 1.6, 1.5, -14.),
                                    o,
                                    drift,
                                    now,
                                    scale,
                                );
                            } else if tr.count.is_multiple_of(3) {
                                self.emit(
                                    Look(Smoke, 2., 7., 0x807a7460, 0x66646200, 0.6, 1.5, -14.),
                                    o,
                                    drift,
                                    now,
                                    1.,
                                );
                            }
                        }
                    }
                    1 => {
                        let start = self.out.len();
                        let back = offset(drift, d, -60.);
                        self.emit(
                            Look(Fire, 3.2, 5.5, 0xffa040ff, 0xd03008ff, 0.16, 2., 0.),
                            o,
                            back,
                            now,
                            1.,
                        );
                        if tr.count.is_multiple_of(2) {
                            let scale = 0.7 + 0.6 * self.rnd();
                            self.emit(
                                Look(Smoke, 3., 13., 0x807a7490, 0x66646200, 1.1, 1.5, -14.),
                                o,
                                drift,
                                now,
                                scale,
                            );
                        }
                        if tr.count.is_multiple_of(3) {
                            self.burst(
                                Look(Spark, 0.4, 0.15, 0xffd080ff, 0xff4008c0, 0.35, 1., 300.),
                                1,
                                o,
                                back,
                                [2., 30., 110.],
                                now,
                                0.,
                            );
                        }
                        if recolour {
                            self.recolour(start, flags & TRAIL_GREEN != 0);
                        }
                    }
                    2 => {
                        let scale = 0.7 + 0.6 * self.rnd();
                        self.emit(
                            Look(Smoke, 2., 9., 0x76727080, 0x60606000, 0.8, 1.5, -14.),
                            o,
                            drift,
                            now,
                            scale,
                        );
                        if tr.count.is_multiple_of(3) {
                            self.emit(
                                Look(Glow, 2.2, 1., 0xff8030ff, 0xff300000, 0.3, 0., 30.),
                                o,
                                drift,
                                now,
                                1.,
                            );
                        }
                    }
                    4 | 32 => {
                        self.emit(
                            Look(Drop, 0.8, 0.4, 0x980c0aff, 0x480404ff, 0.7, 0.5, 500.),
                            o,
                            drift,
                            now,
                            1.,
                        );
                        if tr.count.is_multiple_of(3) {
                            self.emit(
                                Look(Smoke, 2., 7., 0x800a0890, 0x40040400, 0.45, 2., 40.),
                                o,
                                drift,
                                now,
                                1.,
                            );
                        }
                    }
                    16 => {
                        self.emit(
                            Look(Glow, 3.5, 1., 0x70ff40c0, 0x20801000, 0.5, 1., 0.),
                            o,
                            drift,
                            now,
                            1.,
                        );
                    }
                    64 => {
                        self.emit(
                            Look(Glow, 3.5, 1., 0xffa030d0, 0xff300000, 0.5, 1., 0.),
                            o,
                            drift,
                            now,
                            1.,
                        );
                    }
                    _ => {
                        self.emit(
                            Look(Glow, 4.5, 1., 0xc060ffd0, 0x6010c000, 0.6, 1., 0.),
                            o,
                            drift,
                            now,
                            1.,
                        );
                    }
                }
                tr.left += step;
                tr.count = tr.count.wrapping_add(1);
            }
            tr.left -= len;
        }
        self.paths.insert(number, tr);
        self.dye(
            since,
            if flags & 3 != 0 {
                self.trail_color
            } else if flags & 36 != 0 {
                self.blood_color
            } else {
                -1
            },
        );
    }
}
