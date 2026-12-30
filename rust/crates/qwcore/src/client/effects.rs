//! The effects of `r_particles 2`: explosions, trails, impacts, blood, teleports, lightning and flames, as light, fire, smoke
//! and sparks. They take the same events as [`super::particles`], and only give how each piece begins: the GPU moves it.

use std::collections::HashMap;
use std::f32::consts::TAU;

use super::finish::{EffectLook, Finish, Make};
use super::look::Rgb;
use super::scene::{Scene, Who};
use crate::proto::svc::{Parser, TempEvent};
use crate::world::collision::{Collision, EMPTY, Physent, SOLID, WATER};
use crate::world::extras::Lamp;
use crate::world::{Vec3, dot, made, mdl};

/// One piece, as `fx.vert` reads it: where it begins, and how it goes on from there by the clock.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Piece {
    pub at: Vec3,
    /// Seconds on the clock of the effects; may lie ahead.
    pub born: f32,
    pub velocity: Vec3,
    /// Seconds.
    pub life: f32,
    /// It slows down as e^(-drag t).
    pub drag: f32,
    /// Units per second squared, down.
    pub gravity: f32,
    /// Half its width in units, from birth to death.
    pub sizes: [f32; 2],
    /// Red, green, blue and strength, from birth to death.
    pub colors: [[u8; 4]; 2],
    pub shape: f32,
    /// 0 to 1; -1 - this for one that began under water, which is dimmer seen from above.
    pub seed: f32,
}

/// What `fx.frag` draws. Plasma and shells are balls. Waves, scars and stains lie flat: their velocity is the way they face,
/// and gravity 1 keeps them to the wall behind them. A ribbon goes from where it is to its velocity from there; drag and
/// gravity are how far along the whole trail its ends are. A halo stands before a lamp that faces along its velocity.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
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

impl Shape {
    fn is(self, p: &Piece) -> bool {
        p.shape == self as u8 as f32
    }
}

/// The looks that only a rocket's trail has, over the flags of a model: see [`super::look::Look::trail_of`].
pub const THIN: u32 = 1 << 24;
pub const SMOKY: u32 = 1 << 25;
pub const BLUE: u32 = 1 << 26;
pub const LAVA: u32 = 1 << 27;
pub const GREEN: u32 = 1 << 28;
pub const WAVE: u32 = 1 << 29;

/// As many as wait for the renderer.
const MOST: usize = 16384;
/// A thing that jumps this far has been moved, and leaves no trail on the way.
const JUMP: f32 = 200.0;
/// Flames and halos farther than this are not seen.
const REACH: f32 = 1600.0;
const UP: Vec3 = [0.0, 0.0, 1.0];
const NONE: Vec3 = [0.0; 3];

/// Each thing has two colours: the one it burns with, and the one it dies with.
const AMBER: u32 = 0xff94_28ff;
const VIOLET: u32 = 0x8420_c8ff;
const ICE: u32 = 0x70e8_ffff;
const INDIGO: u32 = 0x4038_ffff;
const ACID: u32 = 0x90ff_50ff;
const TEAL: u32 = 0x0090_7cff;

/// What the pieces of one kind have in common: sizes, colours, life, drag and gravity.
#[derive(Clone, Copy)]
struct Kind(Shape, [f32; 2], [u32; 2], f32, f32, f32);

/// Which way pieces fly: along a direction, by `spread` (0 straight, 1 anywhere on its side, 2 every way), at a speed
/// between two, from somewhere within `jitter`.
#[derive(Clone, Copy)]
struct Throw {
    way: Vec3,
    spread: f32,
    speed: [f32; 2],
    jitter: f32,
}

fn throw(way: Vec3, spread: f32, low: f32, high: f32, jitter: f32) -> Throw {
    Throw {
        way,
        spread,
        speed: [low, high],
        jitter,
    }
}

#[derive(Default)]
struct Trail {
    at: Vec3,
    /// How far it still is to the next puff, and how many there were.
    left: f32,
    count: u32,
    /// Where the ribbon ends, and how long it is.
    last: Vec3,
    drawn: f32,
}

pub struct Effects {
    out: Vec<Piece>,
    /// Rain and halos: `fx_amount` and the like do not change them, or a drop would fall through the floor.
    fixed: Vec<Piece>,
    look: EffectLook,
    /// `r_explosiontype`.
    kind: u8,
    glow: f32,
    cleared: bool,
    /// When the clock began.
    epoch: Option<f64>,
    now: f64,
    /// [`Parser::temp_event_count`] of the last event taken.
    seen: u64,
    trails: HashMap<usize, Trail>,
    /// When the next burn of each beam and the next lick of each flame is due.
    beams: [f64; 32],
    flames: HashMap<usize, f64>,
    rain_at: f64,
    halo_at: f64,
    seed: u32,
}

impl Default for Effects {
    fn default() -> Effects {
        Effects {
            out: Vec::new(),
            fixed: Vec::new(),
            look: Finish::default().effects,
            kind: 0,
            glow: 1.0,
            cleared: true,
            epoch: None,
            now: f64::MIN,
            seen: 0,
            trails: HashMap::new(),
            beams: [0.0; 32],
            flames: HashMap::new(),
            rain_at: 0.0,
            halo_at: 0.0,
            seed: 1,
        }
    }
}

fn add(a: Vec3, b: Vec3, by: f32) -> Vec3 {
    [0, 1, 2].map(|k| a[k] + b[k] * by)
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    add(a, b, -1.0)
}

fn length(v: Vec3) -> f32 {
    dot(v, v).sqrt()
}

fn times(of: f32) -> usize {
    of.round().max(0.0) as usize
}

/// 14 ways out of a point: along the axes, and to the corners.
fn around() -> impl Iterator<Item = Vec3> {
    let steps = (0..27).map(|i| [i / 9 - 1, i / 3 % 3 - 1, i % 3 - 1]);
    steps.filter_map(
        |way: [i32; 3]| match way.iter().filter(|&&v| v != 0).count() {
            1 => Some(way.map(|v| v as f32)),
            3 => Some(way.map(|v| v as f32 * 0.57735)),
            _ => None,
        },
    )
}

/// Which way is out of the wall at a point: the places around it vote with what the map has there.
fn surface(map: Option<&Collision>, at: Vec3) -> Option<Vec3> {
    let map = map?;
    let solid = around().filter(|&way| map.world_contents(add(at, way, 6.0)) == SOLID);
    let sum = solid.fold([0.0; 3], sub);
    let long = length(sum);
    (long > 0.5).then(|| sum.map(|v| v / long))
}

/// The nearest wall within reach: a place on it, and which way it faces. A rocket goes off a few units short of what it hit.
fn nearest_wall(map: Option<&Collision>, at: Vec3, reach: f32) -> Option<(Vec3, Vec3)> {
    let map = map?;
    let (mut best, mut found) = (1.0, None);
    for way in around() {
        let t = map.trace_line(&[Physent::WORLD], at, add(at, way, reach));
        if !t.startsolid && t.fraction < best {
            best = t.fraction;
            found = Some((add(t.endpos, t.normal, 1.0), t.normal));
        }
    }
    found
}

/// The colour of what has one gets `color`; white heat and grey smoke stay.
fn dye(pieces: &mut [Piece], color: Option<Rgb>) {
    let Some(color) = color else { return };
    for c in pieces.iter_mut().flat_map(|p| &mut p.colors) {
        let [r, g, b, _] = *c;
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        for k in 0..3 {
            c[k] = least + (u32::from(most - least) * u32::from(color[k]) / 255) as u8;
        }
    }
}

/// Fire in blue, or in green.
fn recolor(pieces: &mut [Piece], green: bool) {
    for p in pieces.iter_mut().filter(|p| !Shape::Smoke.is(p)) {
        p.colors
            .iter_mut()
            .for_each(|c| c.swap(0, if green { 1 } else { 2 }));
    }
}

/// What the pack of flames of a map is, by its model: a torch, a flame, or a large one.
fn flame_kind(e: &super::scene::Entity) -> u8 {
    match (&e.model[..], e.who) {
        (b"progs/flame.mdl", Who::Static(_)) => 1,
        (b"progs/flame2.mdl", Who::Static(_)) => 2 + u8::from(e.frame == 1),
        _ => 0,
    }
}

impl Effects {
    /// 0 to 1.
    fn rnd(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (self.seed >> 16 & 0x7fff) as f32 / 32768.0
    }

    /// -1 to 1.
    fn crnd(&mut self) -> f32 {
        self.rnd() * 2.0 - 1.0
    }

    /// [`Piece::born`] of what begins at a time of the game.
    pub fn clock(&self, now: f64) -> f32 {
        (now - self.epoch.unwrap_or(now)) as f32
    }

    /// All are gone, and none is on its way.
    pub fn reset(&mut self) {
        let (seed, seen) = (self.seed, self.seen);
        *self = Effects {
            seed,
            seen,
            ..Default::default()
        };
    }

    fn emit(&mut self, k: Kind, at: Vec3, velocity: Vec3, when: f64, life: f32) {
        let Kind(shape, sizes, colors, lasts, drag, gravity) = k;
        // nobody takes them: a long jump in a recording
        if self.out.len() >= MOST {
            return;
        }
        let scale = 0.8 + 0.4 * self.rnd();
        let seed = self.rnd();
        self.out.push(Piece {
            at,
            born: self.clock(when),
            velocity,
            life: lasts * life,
            drag,
            gravity,
            sizes: sizes.map(|s| s * scale),
            colors: colors.map(u32::to_be_bytes),
            shape: shape as u8 as f32,
            seed,
        });
    }

    /// One that stays where it is.
    fn still(&mut self, k: Kind, at: Vec3, when: f64) {
        self.emit(k, at, NONE, when, 1.0);
    }

    fn burst(&mut self, k: Kind, count: usize, at: Vec3, t: Throw, when: f64) {
        for _ in 0..count.min(MOST) {
            // an even direction: a point inside of a ball
            let mut r = UP;
            for _ in 0..32 {
                let v = [self.crnd(), self.crnd(), self.crnd()];
                let long = length(v);
                if (0.05..=1.0).contains(&long) {
                    r = v.map(|v| v / long);
                    break;
                }
            }
            let away = dot(r, t.way);
            let half = t.spread < 1.5;
            if half && away < 0.0 {
                r = add(r, t.way, -2.0 * away); // into the wall: mirrored out of it
            }
            let mut way = r;
            if half {
                way = add(r.map(|v| v * t.spread), t.way, 1.0 - t.spread);
            }
            let from = [0, 1, 2].map(|k| at[k] + r[k] * t.jitter * self.rnd());
            let [low, high] = t.speed;
            let speed = (low + (high - low) * self.rnd()) / length(way).max(0.05);
            let life = 0.6 + 0.6 * self.rnd();
            self.emit(k, from, way.map(|v| v * speed), when, life);
        }
    }

    /// Lies on what faces `out`. `wall`: only where there is something behind it.
    fn flat(
        &mut self,
        shape: Shape,
        sizes: [f32; 2],
        colors: [u32; 2],
        life: f32,
        (at, out, wall): (Vec3, Vec3, bool),
        when: f64,
    ) {
        let gravity = f32::from(u8::from(wall));
        self.emit(
            Kind(shape, sizes, colors, life, 0.0, gravity),
            at,
            out,
            when,
            1.0,
        );
    }

    fn ribbon(
        &mut self,
        [from, to]: [Vec3; 2],
        along: [f32; 2],
        sizes: [f32; 2],
        colors: [u32; 2],
        life: f32,
        when: f64,
    ) {
        let before = self.out.len();
        self.emit(
            Kind(Shape::Ribbon, sizes, colors, life, along[0], along[1]),
            from,
            sub(to, from),
            when,
            1.0,
        );
        // the pieces join: nothing at random
        if let Some(p) = self.out.get_mut(before) {
            (p.sizes, p.seed) = (sizes, 0.0);
        }
    }

    /// The new look. False: it has none for this one.
    fn new_look(&mut self, e: &TempEvent, at: Vec3, n: Vec3, wall: bool) -> bool {
        use Shape::*;
        let t = e.time;
        let marks = wall && self.look.marks;
        let spot = (at, n, wall);
        match e.kind {
            Some(kind @ 0..=2) => {
                let m = if kind == 1 { 1.5 } else { 1.0 };
                let count = usize::from(e.count).clamp(1, 24);
                self.flat(Wave, [1.0, 7.0 * m], [AMBER, VIOLET], 0.22, spot, t);
                if marks && kind != 0 {
                    self.flat(
                        Scar,
                        [2.5 * m, 3.0 * m],
                        [0xff94_28c0, VIOLET],
                        0.9,
                        spot,
                        t,
                    );
                }
                let (sparks, jitter, motes) = match kind {
                    2 => (2 * count, 5.0, 1 + count / 3),
                    1 => (7, 0.0, 2),
                    _ => (5, 0.0, 2),
                };
                let k = Kind(Spark, [0.35, 0.12], [AMBER, VIOLET], 0.32, 2.5, 350.0);
                self.burst(k, sparks, at, throw(n, 0.7, 90.0, 330.0, jitter), t);
                let k = Kind(Mote, [0.5, 0.2], [AMBER, VIOLET], 0.8, 3.0, -10.0);
                self.burst(k, motes, at, throw(n, 0.8, 30.0, 130.0, 0.0), t);
            }
            Some(3) => {
                let big = if self.kind == 7 { 1.5 } else { 1.0 };
                let since = self.out.len();
                let c = add(e.at, n, 10.0);
                let two = [AMBER, VIOLET];
                self.still(
                    Kind(Plasma, [14.0 * big, 50.0 * big], two, 0.5, 0.0, 0.0),
                    c,
                    t,
                );
                self.still(
                    Kind(
                        Shell,
                        [10.0 * big, 78.0 * big],
                        [0xff94_28b0, VIOLET],
                        0.26,
                        0.0,
                        0.0,
                    ),
                    c,
                    t,
                );
                self.still(
                    Kind(
                        Glow,
                        [90.0 * big, 60.0 * big],
                        [0xffa0_5048, 0x8420_c800],
                        0.12,
                        0.0,
                        0.0,
                    ),
                    c,
                    t,
                );
                if wall {
                    self.flat(Wave, [14.0, 92.0 * big], two, 0.42, spot, t);
                }
                if marks {
                    self.flat(Scar, [26.0 * big, 30.0 * big], two, 2.6, spot, t);
                }
                let sparks = Kind(Spark, [0.7, 0.15], two, 0.55, 3.2, 120.0);
                self.burst(sparks, 26, c, throw(n, 0.95, 380.0, 900.0, 6.0), t);
                let pieces = Kind(Plasma, [3.0, 7.0], two, 0.5, 2.2, 260.0);
                self.burst(pieces, 6, c, throw(n, 0.9, 140.0, 330.0, 8.0), t);
                let motes = Kind(Mote, [0.9, 0.4], two, 1.7, 2.6, -14.0);
                self.burst(motes, 26, c, throw(n, 0.95, 60.0, 300.0, 14.0), t);
                if self.kind == 8 {
                    recolor(&mut self.out[since..], true);
                }
            }
            Some(kind @ 12..=13) => {
                // threads of blood, and a splash on the wall behind
                let hit = if kind == 12 {
                    f32::from(e.count.clamp(1, 60))
                } else {
                    14.0
                };
                let much = self.look.gore;
                let k = Kind(
                    Thread,
                    [1.1, 0.5],
                    [0xc810_0cff, 0x5004_04ff],
                    0.75,
                    0.6,
                    620.0,
                );
                self.burst(
                    k,
                    times((8.0 + 1.6 * hit) * much),
                    e.at,
                    throw(UP, 2.0, 90.0, 330.0, 4.0),
                    t,
                );
                let k = Kind(
                    Smoke,
                    [3.0, 13.0],
                    [0x8c0a_08c0, 0x4a04_0400],
                    0.35,
                    3.0,
                    60.0,
                );
                self.burst(
                    k,
                    times((1.0 + hit / 10.0) * much),
                    e.at,
                    throw(UP, 2.0, 15.0, 60.0, 3.0),
                    t,
                );
                if kind == 13 {
                    let k = Kind(Spark, [0.5, 0.15], [ICE, INDIGO], 0.25, 3.0, 200.0);
                    self.burst(k, 8, e.at, throw(UP, 2.0, 140.0, 420.0, 3.0), t);
                }
                if marks && much > 0.0 {
                    let sizes = [6.0 + 0.35 * hit, 9.0 + 0.45 * hit];
                    self.flat(
                        Stain,
                        sizes,
                        [0x960c_08e8, 0x3c04_04ff],
                        6.0,
                        spot,
                        t + 0.12,
                    );
                }
            }
            Some(4) => {
                let two = [ICE, INDIGO];
                self.still(Kind(Plasma, [14.0, 54.0], two, 0.55, 0.0, 0.0), e.at, t);
                self.still(Kind(Shell, [10.0, 84.0], two, 0.3, 0.0, 0.0), e.at, t);
                let k = Kind(Spark, [0.7, 0.15], two, 0.6, 3.0, 120.0);
                self.burst(k, 26, e.at, throw(UP, 2.0, 340.0, 800.0, 6.0), t);
                let k = Kind(Mote, [0.9, 0.4], two, 1.7, 2.6, -14.0);
                self.burst(k, 24, e.at, throw(UP, 2.0, 60.0, 300.0, 14.0), t);
            }
            Some(kind @ 7..=8) => {
                let two = if kind == 7 {
                    [ACID, TEAL]
                } else {
                    [AMBER, VIOLET]
                };
                self.flat(Wave, [1.0, 14.0], two, 0.3, spot, t);
                let k = Kind(Spark, [0.5, 0.15], two, 0.4, 2.5, 300.0);
                self.burst(k, 10, at, throw(n, 0.8, 80.0, 300.0, 0.0), t);
            }
            Some(11) => {
                // a shell that bursts, rings that climb, and threads of light from floor to head
                let [x, y, z] = e.at;
                let (c, two) = ([x, y, z + 4.0], [ICE, INDIGO]);
                self.still(Kind(Shell, [14.0, 46.0], two, 0.45, 0.0, 0.0), c, t);
                self.still(
                    Kind(
                        Glow,
                        [56.0, 30.0],
                        [0x70e8_ff90, 0x4038_ff00],
                        0.25,
                        0.0,
                        0.0,
                    ),
                    c,
                    t,
                );
                for i in 0..4u8 {
                    let step = f32::from(i);
                    let ring = [x, y, z - 22.0 + 18.0 * step];
                    let sizes = [10.0, 40.0 - 5.0 * step];
                    self.flat(
                        Wave,
                        sizes,
                        two,
                        0.38,
                        (ring, UP, false),
                        t + 0.05 * f64::from(i),
                    );
                }
                let k = Kind(Mote, [0.8, 0.3], two, 1.3, 2.2, -45.0);
                self.burst(k, 22, c, throw(UP, 2.0, 20.0, 110.0, 24.0), t);
                for i in 0..6u8 {
                    let i = f32::from(i);
                    let (sin, cos) = (i * TAU / 6.0 + self.rnd()).sin_cos();
                    let ends = [-24.0, 44.0].map(|h| [x + cos * 15.0, y + sin * 15.0, z + h]);
                    let life = 0.5 + 0.25 * self.rnd();
                    self.ribbon(ends, [40.0 * i, 40.0 * i + 68.0], [2.0, 7.0], two, life, t);
                }
            }
            _ => return false,
        }
        true
    }

    /// Fire, smoke and sparks.
    fn fire_look(&mut self, e: &TempEvent, at: Vec3, n: Vec3) {
        use Shape::*;
        let t = e.time;
        let count = usize::from(e.count).clamp(1, 24);
        match e.kind {
            Some(kind @ 0..=1) => {
                let m = usize::from(kind) + 1;
                self.still(
                    Kind(
                        Glow,
                        [7.0 + 3.0 * m as f32, 3.0],
                        [0xffb0_50a0, 0xff60_2000],
                        0.09,
                        0.0,
                        0.0,
                    ),
                    at,
                    t,
                );
                let k = Kind(
                    Spark,
                    [0.45, 0.2],
                    [0xffd0_80ff, 0xff50_10c0],
                    0.4,
                    1.5,
                    700.0,
                );
                self.burst(k, 5 * m, at, throw(n, 0.75, 80.0, 280.0, 0.0), t);
                let k = Kind(
                    Smoke,
                    [2.0, 9.0],
                    [0x9a94_8c70, 0x7a76_7000],
                    0.7,
                    3.0,
                    -20.0,
                );
                self.burst(k, 1, at, throw(n, 0.4, 15.0, 40.0, 0.0), t);
            }
            Some(2) => {
                self.still(
                    Kind(Glow, [9.0, 4.0], [0xffc0_70a0, 0xff60_2000], 0.08, 0.0, 0.0),
                    at,
                    t,
                );
                let k = Kind(
                    Spark,
                    [0.4, 0.2],
                    [0xffdc_98ff, 0xff50_10c0],
                    0.35,
                    1.5,
                    700.0,
                );
                self.burst(k, 3 * count, at, throw(n, 0.8, 80.0, 300.0, 5.0), t);
                let k = Kind(
                    Smoke,
                    [2.0, 11.0],
                    [0xa09a_9080, 0x7a76_7000],
                    0.9,
                    3.0,
                    -20.0,
                );
                self.burst(k, 1 + count / 4, at, throw(n, 0.4, 20.0, 60.0, 4.0), t);
            }
            Some(7) => {
                let k = Kind(
                    Drop,
                    [0.9, 0.3],
                    [0x70ff_40ff, 0x2080_10ff],
                    0.6,
                    1.0,
                    600.0,
                );
                self.burst(k, 10, at, throw(n, 0.8, 60.0, 200.0, 0.0), t);
                self.still(
                    Kind(
                        Glow,
                        [16.0, 8.0],
                        [0x60ff_30a0, 0x2080_1000],
                        0.25,
                        0.0,
                        0.0,
                    ),
                    at,
                    t,
                );
            }
            Some(8) => {
                let k = Kind(
                    Spark,
                    [0.6, 0.2],
                    [0xffa0_30ff, 0xff30_00c0],
                    0.5,
                    1.5,
                    400.0,
                );
                self.burst(k, 12, at, throw(n, 0.8, 60.0, 220.0, 0.0), t);
                self.still(
                    Kind(
                        Fire,
                        [5.0, 14.0],
                        [0xff90_30ff, 0xa020_0080],
                        0.35,
                        0.0,
                        0.0,
                    ),
                    at,
                    t,
                );
            }
            Some(12) => {
                // the count is the damage: 4 a pellet, 9 a nail
                let (hit, much) = (f32::from(e.count.clamp(1, 60)), self.look.gore);
                let k = Kind(
                    Smoke,
                    [4.0, 17.0],
                    [0x960a_08e0, 0x4a04_0400],
                    0.55,
                    3.0,
                    60.0,
                );
                self.burst(
                    k,
                    times((2.0 + hit / 4.0) * much),
                    e.at,
                    throw(UP, 2.0, 15.0, 75.0, 4.0),
                    t,
                );
                let k = Kind(
                    Drop,
                    [1.5, 0.7],
                    [0xb00c_0aff, 0x5004_04ff],
                    0.85,
                    0.5,
                    700.0,
                );
                self.burst(
                    k,
                    times((10.0 + 2.5 * hit) * much),
                    e.at,
                    throw(UP, 2.0, 50.0, 230.0, 5.0),
                    t,
                );
                let k = Kind(
                    Drop,
                    [0.7, 0.3],
                    [0xc814_10ff, 0x6004_04ff],
                    0.7,
                    0.5,
                    700.0,
                );
                self.burst(
                    k,
                    times((8.0 + 1.5 * hit) * much),
                    e.at,
                    throw(UP, 2.0, 120.0, 340.0, 3.0),
                    t,
                );
            }
            Some(13) => {
                let k = Kind(
                    Drop,
                    [1.3, 0.6],
                    [0xb00c_0aff, 0x5004_04ff],
                    0.8,
                    0.5,
                    700.0,
                );
                self.burst(
                    k,
                    times(22.0 * self.look.gore),
                    e.at,
                    throw(UP, 2.0, 50.0, 240.0, 4.0),
                    t,
                );
                let k = Kind(
                    Spark,
                    [0.4, 0.15],
                    [0xa0d0_ffff, 0x3060_ffc0],
                    0.25,
                    3.0,
                    200.0,
                );
                self.burst(k, 8, e.at, throw(UP, 2.0, 100.0, 320.0, 3.0), t);
                self.still(
                    Kind(
                        Glow,
                        [20.0, 8.0],
                        [0x70a0_ff90, 0x2040_c000],
                        0.12,
                        0.0,
                        0.0,
                    ),
                    e.at,
                    t,
                );
            }
            Some(3) => {
                let since = self.out.len();
                let at = add(e.at, n, 8.0);
                self.still(
                    Kind(
                        Glow,
                        [80.0, 55.0],
                        [0xffc0_70a0, 0xff60_1000],
                        0.12,
                        0.0,
                        0.0,
                    ),
                    at,
                    t,
                );
                self.still(
                    Kind(
                        Glow,
                        [75.0, 120.0],
                        [0xff70_2048, 0xa020_0000],
                        0.55,
                        0.0,
                        0.0,
                    ),
                    at,
                    t,
                );
                self.still(
                    Kind(
                        Ring,
                        [12.0, 95.0],
                        [0xffc0_8060, 0xff60_2000],
                        0.3,
                        0.0,
                        0.0,
                    ),
                    at,
                    t,
                );
                let k = Kind(
                    Fire,
                    [8.0, 27.0],
                    [0xffa0_38ff, 0x9020_04ff],
                    0.5,
                    4.5,
                    -60.0,
                );
                self.burst(k, 18, at, throw(n, 0.95, 60.0, 210.0, 10.0), t);
                let k = Kind(
                    Smoke,
                    [14.0, 46.0],
                    [0x3c36_32c0, 0x5552_4e00],
                    1.7,
                    2.4,
                    -45.0,
                );
                self.burst(k, 9, at, throw(n, 0.9, 30.0, 110.0, 16.0), t + 0.08);
                let k = Kind(
                    Spark,
                    [0.55, 0.2],
                    [0xffd8_90ff, 0xff40_08e0],
                    0.9,
                    1.1,
                    620.0,
                );
                self.burst(k, 38, at, throw(n, 0.95, 160.0, 560.0, 6.0), t);
                let embers = Kind(Glow, [1.6, 0.7], [0xff90_30ff, 0xff30_00ff], 1.6, 1.8, 90.0);
                self.burst(embers, 14, at, throw(n, 0.95, 60.0, 220.0, 14.0), t);
                if self.kind == 7 {
                    for p in &mut self.out[since..] {
                        p.sizes = p.sizes.map(|s| s * 1.5);
                        p.velocity = p.velocity.map(|v| v * 1.5);
                    }
                }
                if self.kind == 8 {
                    recolor(&mut self.out[since..], true);
                }
            }
            Some(4) => {
                self.still(
                    Kind(
                        Glow,
                        [90.0, 50.0],
                        [0xb070_ffe0, 0x4010_8000],
                        0.3,
                        0.0,
                        0.0,
                    ),
                    e.at,
                    t,
                );
                self.still(
                    Kind(
                        Ring,
                        [10.0, 100.0],
                        [0xa060_ffb0, 0x4010_8000],
                        0.4,
                        0.0,
                        0.0,
                    ),
                    e.at,
                    t,
                );
                let k = Kind(
                    Fire,
                    [9.0, 32.0],
                    [0xa060_ffff, 0x3010_80ff],
                    0.7,
                    4.0,
                    -40.0,
                );
                self.burst(k, 14, e.at, throw(UP, 2.0, 60.0, 220.0, 10.0), t);
                let k = Kind(
                    Spark,
                    [0.55, 0.2],
                    [0xd0a0_ffff, 0x6020_ffe0],
                    1.0,
                    1.1,
                    500.0,
                );
                self.burst(k, 40, e.at, throw(UP, 2.0, 150.0, 480.0, 6.0), t);
            }
            Some(10) => {
                for i in 0..140 {
                    let away = [self.crnd() * 130.0, self.crnd() * 130.0];
                    let from = [
                        e.at[0] + away[0],
                        e.at[1] + away[1],
                        e.at[2] + self.rnd() * 40.0,
                    ];
                    let velocity = [away[0] * 0.6, away[1] * 0.6, 160.0 + self.rnd() * 260.0];
                    let k = if i % 5 == 0 {
                        Kind(
                            Fire,
                            [12.0, 36.0],
                            [0xff80_20ff, 0xa020_00ff],
                            1.1,
                            1.0,
                            160.0,
                        )
                    } else {
                        Kind(
                            Glow,
                            [3.0, 1.0],
                            [0xffa0_30ff, 0xff30_00ff],
                            1.8,
                            0.3,
                            320.0,
                        )
                    };
                    self.emit(k, from, velocity, t, 1.0);
                }
            }
            Some(11) => {
                // a column of light that opens, with sparks circling up
                let [x, y, z] = e.at;
                let c = [x, y, z + 4.0];
                self.still(
                    Kind(
                        Glow,
                        [60.0, 34.0],
                        [0xa0c8_ffe0, 0x4030_ff00],
                        0.35,
                        0.0,
                        0.0,
                    ),
                    c,
                    t,
                );
                self.still(
                    Kind(Ring, [8.0, 62.0], [0x90d0_ffc0, 0x5040_ff00], 0.4, 0.0, 0.0),
                    c,
                    t,
                );
                let k = Kind(
                    Spark,
                    [0.6, 0.2],
                    [0xc0e8_ffff, 0x6040_ffd0],
                    0.6,
                    2.2,
                    -60.0,
                );
                for i in 0..64u8 {
                    let (sin, cos) = (f32::from(i) * 0.61803 * TAU).sin_cos();
                    let r = 10.0 + 14.0 * self.rnd();
                    let from = [x + cos * r, y + sin * r, z - 24.0 + 56.0 * self.rnd()];
                    let up = 30.0 + 90.0 * self.rnd();
                    let velocity = [cos * 40.0 - sin * 130.0, cos * 130.0 + sin * 40.0, up];
                    let life = 0.6 + 0.6 * self.rnd();
                    self.emit(k, from, velocity, t, life);
                }
                let k = Kind(
                    Glow,
                    [2.0, 0.6],
                    [0xb0d8_ffff, 0x7040_ffff],
                    0.9,
                    2.0,
                    -40.0,
                );
                self.burst(k, 20, c, throw(UP, 2.0, 20.0, 90.0, 26.0), t);
            }
            _ => {}
        }
    }

    /// One event. Impacts throw their sparks away from the wall that they are on.
    fn effect(&mut self, e: &TempEvent, map: Option<&Collision>) {
        self.epoch.get_or_insert(e.time);
        let look = self.look;
        // of one that is only fire there are no particles, and here fire and particles are one thing; the new look is only
        // ever itself, large or green
        let as_it_is = self.kind == 1 || look.explosions == Make::New && self.kind < 7;
        let kind = if as_it_is { 0 } else { self.kind };
        let Some(e) = super::particles::as_wanted(e, kind) else {
            return;
        };
        let what = e.kind.unwrap_or(u8::MAX);
        let make = match what {
            3 | 4 | 10 => look.explosions,
            11 => look.teleports,
            12.. => look.blood,
            _ => look.impacts,
        };
        let out = surface(map, e.at);
        let mut wall = out.is_some();
        let mut n = out.unwrap_or(UP);
        let mut at = add(e.at, n, 1.5);
        let since = self.out.len();
        if make == Make::New && what != 11 {
            let reach = match what {
                3 => 40.0,
                12.. => 72.0,
                _ => 12.0,
            };
            let found = nearest_wall(map, e.at, reach);
            wall = found.is_some();
            (at, n) = found.unwrap_or((at, n));
        }
        if make != Make::None && !(make == Make::New && self.new_look(&e, at, n, wall)) {
            self.fire_look(&e, at, n);
        }
        let own = &mut self.out[since..];
        if look.blast_alpha < 1.0 && matches!(what, 3 | 4) {
            for c in own.iter_mut().flat_map(|p| &mut p.colors) {
                c[3] = (f32::from(c[3]) * look.blast_alpha) as u8;
            }
        }
        let color = match what {
            3 | 4 | 10 => look.blast_color,
            12.. => look.blood_color,
            _ => None,
        };
        dye(own, color);
    }

    /// Lightning that ends there, for the next 1/25 s.
    fn bolt(&mut self, end: Vec3, map: Option<&Collision>, now: f64) {
        use Shape::*;
        // in the air or in a player there is nothing to burn
        let Some(n) = surface(map, end) else { return };
        let at = add(end, n, 3.0); // out of the wall, or it hides half of it
        let share = self.glow.clamp(0.0, 1.0);
        let dim = |c: u32| c & !0xff | ((c & 0xff) as f32 * share) as u32;
        match self.look.lightning {
            Make::None => {}
            Make::New => {
                let two = [dim(ICE), dim(INDIGO)];
                self.still(Kind(Shell, [5.0, 15.0], two, 0.14, 0.0, 0.0), at, now);
                self.flat(Wave, [3.0, 24.0], two, 0.2, (at, n, true), now);
                if self.look.marks {
                    self.flat(Scar, [6.0, 7.0], [ICE, INDIGO], 1.1, (at, n, true), now);
                }
                let k = Kind(Spark, [0.6, 0.15], two, 0.3, 3.0, 200.0);
                self.burst(k, 5, at, throw(n, 0.8, 160.0, 480.0, 0.0), now);
            }
            Make::Fire => {
                self.still(
                    Kind(
                        Glow,
                        [34.0, 20.0],
                        [dim(0x90c0_ffd0), 0x3050_ff00],
                        0.1,
                        0.0,
                        0.0,
                    ),
                    at,
                    now,
                );
                // the spot stays hot: a trail where the bolt went
                self.still(
                    Kind(Glow, [7.0, 3.0], [0xffc8_90ff, 0xff40_1000], 0.7, 0.0, 0.0),
                    at,
                    now,
                );
                let k = Kind(
                    Spark,
                    [0.6, 0.2],
                    [0xe0f0_ffff, 0x4060_ffd0],
                    0.4,
                    2.0,
                    600.0,
                );
                self.burst(k, 7, at, throw(n, 0.8, 120.0, 380.0, 0.0), now);
                if self.rnd() < 0.5 {
                    let k = Kind(
                        Smoke,
                        [3.0, 14.0],
                        [0x7070_7890, 0x5050_5800],
                        0.9,
                        2.0,
                        -40.0,
                    );
                    self.burst(k, 1, at, throw(n, 0.5, 15.0, 50.0, 0.0), now);
                }
            }
        }
    }

    /// The events that came since the last time, and the ends of the lightning that is in the scene. Once per frame.
    pub fn feed(
        &mut self,
        p: &Parser,
        now: f64,
        scene: &Scene,
        look: &super::look::Look,
        map: Option<&Collision>,
    ) {
        if now < self.now {
            // another recording, or a jump back in this one
            self.reset();
        }
        self.now = now;
        self.epoch.get_or_insert(now);
        (self.look, self.kind, self.glow) =
            (look.finish.effects, look.explosion_type, look.shaft_glow);
        if p.temp_event_count < self.seen {
            self.seen = 0;
        }
        let fresh = (p.temp_event_count - self.seen).min(p.temp_events.len() as u64) as usize;
        self.seen = p.temp_event_count;
        for e in p.temp_events.range(p.temp_events.len() - fresh..) {
            // older: a recording jumped over them
            let shown = now - e.time < 2.0 && (e.kind != Some(11) || look.finish.splash);
            if shown {
                self.effect(e, map);
            }
        }
        for &(beam, end) in &scene.beams {
            if let Some(next) = self.beams.get_mut(beam).filter(|next| **next <= now) {
                *next = now + 0.04;
                self.bolt(end, map, now);
            }
        }
    }

    /// The torches and flames of the map, near the eye, burn on until `now`; the fire of their models is left out.
    pub fn flames(&mut self, scene: &mut Scene, now: f64) {
        const STEP: f64 = 0.125;
        self.epoch.get_or_insert(now);
        for e in &scene.entities {
            let (kind, Who::Static(who)) = (flame_kind(e), e.who) else {
                continue;
            };
            if kind == 0 {
                continue;
            }
            if length(sub(e.origin, scene.eye)) > REACH {
                self.flames.remove(&who);
                continue;
            }
            let big = if kind == 3 { 1.9 } else { 1.0 };
            let foot = if kind == 1 { 1.0 } else { -12.0 };
            let at = add(e.origin, UP, foot + 15.0 * big);
            // one that just came near is already burning
            let mut next = self
                .flames
                .get(&who)
                .map_or(now - 1.0, |n| n.max(now - 1.0));
            while next <= now {
                // it looks the same in every step, as the shader moves it by the clock: so the steps join
                if self.out.len() < MOST {
                    self.out.push(Piece {
                        at,
                        born: self.clock(next),
                        life: STEP as f32,
                        sizes: [6.5 * big, 15.5 * big],
                        colors: [[255; 4]; 2],
                        shape: Shape::Flame as u8 as f32,
                        seed: (who % 61) as f32 / 61.0,
                        ..Default::default()
                    });
                }
                let (low, top) = (add(at, UP, -7.0 * big), add(at, UP, 9.0 * big));
                let halo = Kind(
                    Shape::Glow,
                    [21.0 * big, 19.0 * big],
                    [0xff78_2c1c, 0xff60_1800],
                    0.5,
                    0.0,
                    0.0,
                );
                self.still(halo, low, next);
                let rise = [
                    self.crnd() * 5.0,
                    self.crnd() * 5.0,
                    26.0 + 14.0 * self.rnd(),
                ];
                if self.rnd() < 0.4 {
                    let smoke = Kind(
                        Shape::Smoke,
                        [2.4 * big, 9.0 * big],
                        [0x3430_2c50, 0x2c2a_2800],
                        1.6,
                        0.7,
                        -12.0,
                    );
                    let life = 0.7 + 0.6 * self.rnd();
                    self.emit(smoke, top, rise, next, life);
                }
                if self.rnd() < 0.3 * big {
                    let fly = [
                        self.crnd() * 17.0,
                        self.crnd() * 17.0,
                        36.0 + 44.0 * self.rnd(),
                    ];
                    let ember = Kind(
                        Shape::Glow,
                        [0.6, 0.3],
                        [0xffa0_40ff, 0xff30_00ff],
                        1.4,
                        0.5,
                        -8.0,
                    );
                    let life = 0.6 + 0.7 * self.rnd();
                    self.emit(ember, low, fly, next, life);
                }
                next += STEP;
            }
            self.flames.insert(who, next);
        }
        scene.entities.retain_mut(|e| {
            let kind = flame_kind(e);
            if kind == 1 {
                e.model = made::TORCH.to_vec();
            }
            kind < 2
        });
    }

    /// `gl_weather_rain`: drops around the eye wherever the sky is straight above, with rings where they land.
    pub fn rain(&mut self, map: &Collision, sky: &[[Vec3; 3]], eye: Vec3, now: f64, much: f32) {
        const FALL: f32 = 900.0;
        const AROUND: f32 = 700.0;
        if much.is_nan() || much <= 0.0 || sky.is_empty() {
            return;
        }
        self.epoch.get_or_insert(now);
        let step = 1.0 / (1200.0 * f64::from(much.min(4.0)));
        let mut when = self.rain_at.max(now - 0.25);
        while when <= now {
            let time = when;
            when += step;
            let (sin, cos) = (self.rnd() * TAU).sin_cos();
            let far = AROUND * self.rnd().sqrt();
            let mut p = [eye[0] + cos * far, eye[1] + sin * far, eye[2] + 40.0];
            if map.world_contents(p) != EMPTY {
                continue;
            }
            let from = p[2];
            // many maps have no sky in their contents, only faces painted on what is solid: the lowest of them above
            let above = sky.iter().filter_map(|t| {
                let (u, v) = (sub(t[1], t[0]), sub(t[2], t[0]));
                let (x, y) = (p[0] - t[0][0], p[1] - t[0][1]);
                let area = u[0] * v[1] - u[1] * v[0];
                let (a, b) = ((x * v[1] - y * v[0]) / area, (u[0] * y - u[1] * x) / area);
                let z = t[0][2] + a * u[2] + b * v[2];
                (area.abs() >= 0.01 && a >= 0.0 && b >= 0.0 && a + b <= 1.0 && z > from)
                    .then_some(z)
            });
            let roof = above.fold(f32::MAX, f32::min);
            if roof > from + 4096.0 {
                continue;
            }
            while p[2] < roof - 2.0 && map.world_contents(p) == EMPTY {
                p[2] += 16.0;
            }
            if p[2] < roof - 2.0 {
                continue; // something is in between
            }
            let top = (roof - 2.0).min(from + 320.0);
            p[2] = from;
            let mut free = true;
            while free && p[2] > from - 1200.0 {
                p[2] -= 16.0;
                free = map.world_contents(p) == EMPTY;
            }
            for _ in 0..8 {
                if !free {
                    p[2] += 2.0;
                    free = map.world_contents(p) == EMPTY;
                }
            }
            let life = (top - p[2]) / FALL;
            if life <= 0.02 {
                continue;
            }
            let since = self.out.len();
            let drop = Kind(Shape::Spark, [0.32; 2], [0xa0b4_cc80; 2], life, 0.0, 0.0);
            self.emit(drop, [p[0], p[1], top], [0.0, 0.0, -FALL], time, 1.0);
            if far < 450.0 {
                let colors = [0x8fa4_c050, 0x5060_7000];
                self.flat(
                    Shape::Wave,
                    [0.5, 5.0],
                    colors,
                    0.3,
                    (p, UP, true),
                    time + f64::from(life),
                );
            }
            self.fixed.extend(self.out.drain(since..));
        }
        self.rain_at = when;
    }

    /// `gl_coronas`: a halo around each lamp of the map near the eye.
    pub fn coronas(&mut self, lamps: &[Lamp], eye: Vec3, now: f64, strength: f32) {
        // it looks the same in every step, so the steps join
        const STEP: f64 = 0.25;
        if strength.is_nan() || strength <= 0.0 || lamps.is_empty() || now < self.halo_at {
            return;
        }
        self.epoch.get_or_insert(now);
        let from = if now - self.halo_at < STEP {
            self.halo_at
        } else {
            now
        };
        self.halo_at = from + STEP;
        for l in lamps.iter().filter(|l| length(sub(l.at, eye)) <= REACH) {
            let [r, g, b] = l.color;
            self.fixed.push(Piece {
                at: l.at,
                velocity: l.normal,
                born: self.clock(from),
                life: STEP as f32,
                sizes: [l.size; 2],
                colors: [[r, g, b, (strength.min(2.0) * 127.0) as u8]; 2],
                shape: Shape::Halo as u8 as f32,
                ..Default::default()
            });
        }
    }

    /// The trail of what flies, from where it was. `flags` are those of its model, and [`THIN`] and the like.
    pub fn trail(&mut self, entity: usize, flags: u32, at: Vec3, now: f64) {
        let since = self.out.len();
        self.trail_as_made(entity, flags, at, now);
        let color = if flags & (mdl::ROCKET | mdl::GRENADE) != 0 {
            self.look.trail_color
        } else if flags & (mdl::GIB | mdl::ZOMBIE_GIB) != 0 {
            self.look.blood_color
        } else {
            None
        };
        dye(&mut self.out[since..], color);
    }

    fn trail_as_made(&mut self, entity: usize, flags: u32, at: Vec3, now: f64) {
        use Shape::*;
        const KINDS: [u32; 7] = [
            mdl::ROCKET,
            mdl::GRENADE,
            mdl::GIB,
            mdl::ZOMBIE_GIB,
            mdl::TRACER,
            mdl::TRACER2,
            mdl::TRACER3,
        ];
        let Some(kind) = KINDS.into_iter().find(|k| flags & k != 0) else {
            return;
        };
        if self.look.trails == Make::None {
            return;
        }
        self.epoch.get_or_insert(now);
        let new = Trail {
            at,
            last: at,
            ..Default::default()
        };
        let mut tr = self.trails.remove(&entity).unwrap_or(new);
        let from = std::mem::replace(&mut tr.at, at);
        let way = sub(at, from);
        let long = length(way);
        if long >= JUMP {
            (tr.left, tr.last) = (0.0, at);
        }
        let moved = long > 0.0 && long < JUMP;
        let ribbon = self.look.trails == Make::New
            && matches!(kind, mdl::ROCKET | mdl::GRENADE)
            && flags & (THIN | SMOKY | LAVA | WAVE) == 0;
        if moved && ribbon {
            self.wind(&mut tr, kind == mdl::ROCKET, flags, now);
        } else if moved {
            let way = way.map(|v| v / long);
            let step = match kind {
                mdl::ROCKET => 5.0,
                mdl::GRENADE => 7.0,
                mdl::ZOMBIE_GIB => 14.0,
                _ => 8.0,
            };
            while tr.left < long {
                let o = add(from, way, tr.left);
                let drift = [self.crnd() * 8.0, self.crnd() * 8.0, self.crnd() * 8.0];
                let every = |n: u32| tr.count.is_multiple_of(n);
                match kind {
                    mdl::ROCKET => self.rocket(flags, o, way, drift, tr.count, now),
                    mdl::GRENADE => {
                        let k = Kind(
                            Smoke,
                            [2.0, 9.0],
                            [0x7672_7080, 0x6060_6000],
                            0.8,
                            1.5,
                            -14.0,
                        );
                        let life = 0.7 + 0.6 * self.rnd();
                        self.emit(k, o, drift, now, life);
                        if every(3) {
                            let k =
                                Kind(Glow, [2.2, 1.0], [0xff80_30ff, 0xff30_0000], 0.3, 0.0, 30.0);
                            self.emit(k, o, drift, now, 1.0);
                        }
                    }
                    mdl::GIB | mdl::ZOMBIE_GIB => {
                        let k = Kind(
                            Drop,
                            [0.8, 0.4],
                            [0x980c_0aff, 0x4804_04ff],
                            0.7,
                            0.5,
                            500.0,
                        );
                        self.emit(k, o, drift, now, 1.0);
                        if every(3) {
                            let k = Kind(
                                Smoke,
                                [2.0, 7.0],
                                [0x800a_0890, 0x4004_0400],
                                0.45,
                                2.0,
                                40.0,
                            );
                            self.emit(k, o, drift, now, 1.0);
                        }
                    }
                    _ => {
                        let k = match kind {
                            mdl::TRACER => {
                                Kind(Glow, [3.5, 1.0], [0x70ff_40c0, 0x2080_1000], 0.5, 1.0, 0.0)
                            }
                            mdl::TRACER2 => {
                                Kind(Glow, [3.5, 1.0], [0xffa0_30d0, 0xff30_0000], 0.5, 1.0, 0.0)
                            }
                            _ => Kind(Glow, [4.5, 1.0], [0xc060_ffd0, 0x6010_c000], 0.6, 1.0, 0.0),
                        };
                        self.emit(k, o, drift, now, 1.0);
                    }
                }
                tr.left += step;
                tr.count += 1;
            }
            tr.left -= long;
        }
        self.trails.insert(entity, tr);
    }

    /// The new trail of a rocket or a grenade is one ribbon, a piece at a time: what is not there yet hides behind the model.
    fn wind(&mut self, tr: &mut Trail, rocket: bool, flags: u32, now: f64) {
        let piece = length(sub(tr.at, tr.last));
        if piece < 12.0 {
            return;
        }
        let since = self.out.len();
        let (sizes, colors, life) = if rocket {
            ([5.0, 13.0], [AMBER, VIOLET], 0.75)
        } else {
            ([2.5, 6.0], [ACID, TEAL], 0.6)
        };
        self.ribbon(
            [tr.last, tr.at],
            [tr.drawn, tr.drawn + piece],
            sizes,
            colors,
            life,
            now,
        );
        if flags & (BLUE | GREEN) != 0 {
            recolor(&mut self.out[since..], flags & GREEN != 0);
        }
        if self.rnd() < piece / 60.0 {
            let k = Kind(Shape::Mote, [0.6, 0.25], colors, 0.9, 1.5, -8.0);
            self.burst(k, 1, tr.at, throw(UP, 2.0, 8.0, 40.0, 0.0), now);
        }
        tr.last = tr.at;
        // whole turns of its threads: the shader makes 0.11 of one in a unit
        tr.drawn = (tr.drawn + piece) % 5711.986;
    }

    fn rocket(&mut self, flags: u32, o: Vec3, way: Vec3, drift: Vec3, count: u32, now: f64) {
        use Shape::*;
        let every = |n: u32| count.is_multiple_of(n);
        if flags & WAVE != 0 {
            // two threads around the way
            let flat = way[0].hypot(way[1]);
            let side = if flat < 0.01 {
                [1.0, 0.0, 0.0]
            } else {
                [-way[1] / flat, way[0] / flat, 0.0]
            };
            let up = [0, 1, 2].map(|k| {
                way[(k + 1) % 3] * side[(k + 2) % 3] - way[(k + 2) % 3] * side[(k + 1) % 3]
            });
            for turn in [0.0, TAU / 2.0] {
                let (sin, cos) = (count as f32 * 0.35 + turn).sin_cos();
                let at = add(add(o, side, cos * 5.0), up, sin * 5.0);
                self.still(
                    Kind(Glow, [2.6, 0.8], [0xff80_30ff, 0xff20_0000], 0.45, 0.0, 0.0),
                    at,
                    now,
                );
            }
        } else if flags & LAVA != 0 {
            // drops that fall burning
            let k = Kind(
                Fire,
                [4.0, 9.0],
                [0xff70_20ff, 0xa018_04ff],
                0.4,
                1.5,
                -20.0,
            );
            self.emit(k, o, drift, now, 1.0);
            if every(2) {
                let k = Kind(
                    Drop,
                    [1.2, 0.4],
                    [0xffa0_30ff, 0xc020_00ff],
                    0.8,
                    0.5,
                    500.0,
                );
                self.emit(k, o, drift, now, 1.0);
            }
        } else if flags & (THIN | SMOKY) != 0 {
            let k = Kind(Fire, [2.4, 3.5], [0xffa0_40ff, 0xd030_08ff], 0.1, 2.0, 0.0);
            self.emit(k, o, drift, now, 1.0);
            if flags & SMOKY != 0 {
                let k = Kind(
                    Smoke,
                    [4.0, 17.0],
                    [0x8c86_7c90, 0x7070_6c00],
                    1.6,
                    1.5,
                    -14.0,
                );
                let life = 0.7 + 0.6 * self.rnd();
                self.emit(k, o, drift, now, life);
            } else if every(3) {
                let k = Kind(
                    Smoke,
                    [2.0, 7.0],
                    [0x807a_7460, 0x6664_6200],
                    0.6,
                    1.5,
                    -14.0,
                );
                self.emit(k, o, drift, now, 1.0);
            }
        } else {
            let since = self.out.len();
            let back = add(drift, way, -60.0);
            let k = Kind(Fire, [3.2, 5.5], [0xffa0_40ff, 0xd030_08ff], 0.16, 2.0, 0.0);
            self.emit(k, o, back, now, 1.0);
            if every(2) {
                let k = Kind(
                    Smoke,
                    [3.0, 13.0],
                    [0x807a_7490, 0x6664_6200],
                    1.1,
                    1.5,
                    -14.0,
                );
                let life = 0.7 + 0.6 * self.rnd();
                self.emit(k, o, drift, now, life);
            }
            if every(3) {
                let k = Kind(
                    Spark,
                    [0.4, 0.15],
                    [0xffd0_80ff, 0xff40_08c0],
                    0.35,
                    1.0,
                    300.0,
                );
                self.burst(k, 1, o, throw(back, 2.0, 30.0, 110.0, 0.0), now);
            }
            if flags & (BLUE | GREEN) != 0 {
                recolor(&mut self.out[since..], flags & GREEN != 0);
            }
        }
    }

    /// Those that came since the last time, and whether to drop first the ones that are there. `map` marks those under water.
    pub fn take(&mut self, map: Option<&Collision>) -> (Vec<Piece>, bool) {
        let look = self.look;
        let mut out = std::mem::take(&mut self.out);
        // the torches of the map stay as they are
        let ours = |p: &Piece| !Shape::Flame.is(p);
        if look.alpha < 1.0 {
            for c in out
                .iter_mut()
                .filter(|p| ours(p))
                .flat_map(|p| &mut p.colors)
            {
                c[3] = (f32::from(c[3]) * look.alpha) as u8;
            }
        }
        if [look.amount, look.size, look.time] != [1.0; 3] {
            use Shape::*;
            let mut kept = Vec::with_capacity(out.len());
            for mut p in out {
                if ours(&p) {
                    p.sizes = p.sizes.map(|s| s * look.size);
                    p.life *= look.time;
                }
                let small = [Smoke, Spark, Fire, Drop, Thread, Mote]
                    .iter()
                    .any(|s| s.is(&p));
                let mut count = 1;
                if small {
                    let part = look.amount.fract();
                    count = look.amount as usize + usize::from(part > 0.0 && self.rnd() < part);
                }
                for n in 0..count {
                    if kept.len() >= MOST {
                        break;
                    }
                    if n > 0 {
                        // a twin goes its own way
                        p.velocity = p
                            .velocity
                            .map(|v| v * (0.7 + 0.6 * self.rnd()) + self.crnd() * 12.0);
                    }
                    kept.push(p);
                }
            }
            out = kept;
        }
        out.append(&mut self.fixed);
        if let Some(map) = map {
            for p in out.iter_mut().filter(|p| p.seed >= 0.0) {
                if map.world_contents(p.at) == WATER {
                    p.seed = -1.0 - p.seed;
                }
            }
        }
        (out, std::mem::take(&mut self.cleared))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::look::Look;
    use crate::client::scene::Entity;

    fn fed(look: &Look, kinds: &[u8]) -> Vec<Piece> {
        let mut p = Parser::new();
        for &kind in kinds {
            p.add_effect(kind, [10.0, 0.0, 0.0], 1.0);
        }
        let mut fx = Effects::default();
        fx.feed(&p, 1.0, &Scene::default(), look, None);
        let (out, cleared) = fx.take(None);
        assert!(cleared);
        fx.feed(&p, 1.1, &Scene::default(), look, None);
        assert_eq!(fx.take(None), (Vec::new(), false), "once each");
        out
    }

    #[test]
    fn a_piece_is_as_the_shader_reads_it() {
        assert_eq!(size_of::<Piece>(), 64);
        assert_eq!(std::mem::offset_of!(Piece, colors), 48);
        assert_eq!(std::mem::offset_of!(Piece, shape), 56);
    }

    #[test]
    fn each_kind_of_event_has_both_looks() {
        let mut look = Look::default();
        for make in ["1", "2"] {
            for name in ["fx_explosions", "fx_impacts", "fx_blood", "fx_teleports"] {
                look.set(name, make);
            }
            for kind in [0, 1, 2, 3, 4, 7, 8, 10, 11, 12, 13] {
                let out = fed(&look, &[kind]);
                assert!(out.len() > 2, "{kind} {make}");
                assert!(
                    out.iter()
                        .all(|p| p.life > 0.0 && p.at.iter().all(|v| v.is_finite()))
                );
            }
        }
        look.set("fx_explosions", "0");
        look.set("r_telesplash", "0");
        assert!(fed(&look, &[3, 11]).is_empty());
    }

    #[test]
    fn settings_change_what_is_made() {
        let mut look = Look::default();
        let usual = fed(&look, &[3]);
        look.set("fx_amount", "0");
        look.set("fx_size", "2");
        let few = fed(&look, &[3]);
        assert!(few.len() < usual.len());
        assert_eq!(few[0].sizes[0], usual[0].sizes[0] * 2.0);
        look.set("fx_explosions_alpha", "0.5");
        look.set("fx_explosion_color", "0 0 255");
        let [r, g, b, a] = fed(&look, &[3])[0].colors[0];
        assert!(r == g && b == 255 && a == 127, "{r} {g} {b} {a}");
    }

    #[test]
    fn a_rocket_winds_a_ribbon_and_the_other_look_smokes() {
        let mut fx = Effects::default();
        fx.trail(5, mdl::ROCKET, [0.0; 3], 1.0);
        for i in 1..=10u8 {
            fx.trail(5, mdl::ROCKET, [f32::from(i) * 10.0, 0.0, 0.0], 1.0);
        }
        let ribbons = |all: &[Piece]| {
            all.iter()
                .filter(|p| Shape::Ribbon.is(p))
                .copied()
                .collect::<Vec<_>>()
        };
        let all = ribbons(&fx.take(None).0);
        assert_eq!(all.len(), 5);
        assert!(
            all.windows(2)
                .all(|w| w[0].gravity == w[1].drag && add(w[0].at, w[0].velocity, 1.0) == w[1].at)
        );
        fx.trail(5, mdl::ROCKET, [1000.0, 0.0, 0.0], 1.0);
        assert!(fx.take(None).0.is_empty(), "it was moved");
        fx.look.trails = Make::Fire;
        fx.trail(5, mdl::ROCKET, [1050.0, 0.0, 0.0], 1.0);
        let (smoke, _) = fx.take(None);
        assert!(smoke.len() > 10 && ribbons(&smoke).is_empty());
    }

    #[test]
    fn torches_burn_and_lose_the_fire_of_their_model() {
        let flame = |model: &[u8], who| Entity {
            who,
            model: model.to_vec(),
            ..Default::default()
        };
        let mut scene = Scene {
            entities: vec![
                flame(b"progs/flame.mdl", Who::Static(1)),
                flame(b"progs/flame2.mdl", Who::Static(2)),
                flame(b"progs/flame.mdl", Who::Entity(3)),
            ],
            ..Default::default()
        };
        let mut fx = Effects::default();
        fx.flames(&mut scene, 5.0);
        let (first, _) = fx.take(None);
        let burning = first.iter().filter(|p| Shape::Flame.is(p)).count();
        assert_eq!(burning, 2 * 9);
        let left: Vec<_> = scene.entities.iter().map(|e| &e.model[..]).collect();
        assert_eq!(left, [made::TORCH, b"progs/flame.mdl"]);
    }
}
