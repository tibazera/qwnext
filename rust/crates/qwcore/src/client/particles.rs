//! Quake's particles (`r_part.c`): impacts, blood, explosions, teleports and the trails of what flies.

use std::collections::HashMap;

use super::effects::Effects;
use super::look::Look;
use crate::proto::svc::{Parser, TempEvent};
use crate::world::{Vec3, mdl};

const RAMP1: [u8; 8] = [0x6f, 0x6d, 0x6b, 0x69, 0x67, 0x65, 0x63, 0x61];
const RAMP2: [u8; 8] = [0x6f, 0x6e, 0x6d, 0x6c, 0x6b, 0x6a, 0x68, 0x66];
const RAMP3: [u8; 6] = [0x6d, 0x6b, 6, 5, 4, 3];
/// Quake's `r_numparticles`.
const MOST: usize = 4096;
const GRAVITY: f32 = 800.0;
/// A thing that jumps this far has been moved, and leaves no trail on the way.
const JUMP: f32 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Static,
    Falls,
    /// Smoke of a rocket: rises, and changes colour.
    Fire,
    /// Of an explosion: one kind speeds up and the other slows down.
    Explode,
    Explode2,
    Blob,
    Blob2,
}

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub at: Vec3,
    /// Of the palette.
    pub color: u8,
    velocity: Vec3,
    ramp: f32,
    dies: f64,
    kind: Kind,
}

struct Trail {
    at: Vec3,
    /// How far it still is to the next particle.
    left: f32,
}

/// `r_explosiontype`: another effect in place of an explosion, or none.
pub(super) fn as_wanted(e: &TempEvent, kind: u8) -> Option<TempEvent> {
    let mut e = *e;
    if e.kind == Some(3) {
        (e.kind, e.count) = match kind {
            1 | 10 => return None,
            2 => (Some(11), 0),
            3 => (Some(13), 0),
            4 => (Some(12), 32),
            5 => (Some(2), 14),
            6 => (Some(4), 0),
            _ => (e.kind, e.count),
        };
    }
    Some(e)
}

#[derive(Default)]
pub struct Particles {
    live: Vec<Particle>,
    now: Option<f64>,
    /// [`Parser::temp_event_count`] of the last event taken.
    seen: u64,
    trails: HashMap<usize, Trail>,
    tracers: u32,
    seed: u32,
    /// Those of `r_particles 2`, which takes the place of all this.
    pub effects: Effects,
    ours: bool,
}

impl Particles {
    pub fn live(&self) -> &[Particle] {
        &self.live
    }

    /// 0 to 32767, as C's `rand`.
    fn random(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        self.seed >> 16 & 0x7fff
    }

    /// Around 0: from `-half` to `half - 1`.
    fn around(&mut self, half: u32) -> f32 {
        (self.random() % (half * 2)) as f32 - half as f32
    }

    fn scatter(&mut self, at: Vec3, half: u32) -> Vec3 {
        at.map(|v| v + self.around(half))
    }

    fn add(&mut self, at: Vec3, velocity: Vec3, color: u8, kind: Kind, dies: f64) {
        self.add_ramp(at, velocity, color, kind, dies, 0.0);
    }

    fn add_ramp(&mut self, at: Vec3, velocity: Vec3, color: u8, kind: Kind, dies: f64, ramp: f32) {
        if self.live.len() < MOST {
            self.live.push(Particle {
                at,
                color,
                velocity,
                ramp,
                dies,
                kind,
            });
        }
    }

    /// `R_RunParticleEffect`: sparks that fall, gone within half a second.
    fn sparks(&mut self, at: Vec3, color: u8, count: u32, now: f64) {
        for _ in 0..count {
            let dies = now + 0.1 * f64::from(self.random() % 5);
            let color = (color & !7) + (self.random() & 7) as u8;
            let at = self.scatter(at, 8);
            self.add(at, [0.0; 3], color, Kind::Falls, dies);
        }
    }

    /// Up from a square of `step` units between particles, and out from its middle.
    fn rise(&mut self, at: Vec3, toward: Vec3, color: u8, dies: f64) {
        let long = (toward[0] * toward[0] + toward[1] * toward[1] + toward[2] * toward[2]).sqrt();
        let speed = 50.0 + (self.random() & 63) as f32;
        let velocity = toward.map(|v| v / long.max(1.0) * speed);
        self.add(at, velocity, color, Kind::Falls, dies);
    }

    fn effect(&mut self, e: &TempEvent) {
        let (at, now) = (e.at, e.time);
        let count = u32::from(e.count);
        match e.kind {
            Some(0) => self.sparks(at, 0, 10, now),
            Some(1) => self.sparks(at, 0, 20, now),
            Some(2) => self.sparks(at, 0, 20 * count, now),
            Some(7) => self.sparks(at, 20, 30, now),
            Some(8) => self.sparks(at, 226, 20, now),
            Some(12) => self.sparks(at, 73, 20 * count, now),
            Some(13) => self.sparks(at, 225, 50, now),
            Some(3) => {
                for i in 0..1024 {
                    let kind = [Kind::Explode2, Kind::Explode][i & 1];
                    let ramp = (self.random() & 3) as f32;
                    let (at, velocity) = (self.scatter(at, 16), self.scatter([0.0; 3], 256));
                    self.add_ramp(at, velocity, RAMP1[0], kind, now + 5.0, ramp);
                }
            }
            Some(4) => {
                for i in 0..1024 {
                    let (kind, color) = [(Kind::Blob2, 150), (Kind::Blob, 66)][i & 1];
                    let color = color + (self.random() % 6) as u8;
                    let dies = now + 1.0 + f64::from(self.random() & 8) * 0.05;
                    let (at, velocity) = (self.scatter(at, 16), self.scatter([0.0; 3], 256));
                    self.add(at, velocity, color, kind, dies);
                }
            }
            Some(10) => {
                for i in 0..32 * 32 {
                    let [x, y] = [i / 32, i % 32].map(|n| {
                        let n = n as f32 - 16.0;
                        n * 8.0 + (self.random() & 7) as f32
                    });
                    let from = [at[0] + x, at[1] + y, at[2] + (self.random() & 63) as f32];
                    let dies = now + 2.0 + f64::from(self.random() & 31) * 0.02;
                    let color = 224 + (self.random() & 7) as u8;
                    self.rise(from, [x, y, 256.0], color, dies);
                }
            }
            Some(11) => {
                for i in 0..8 * 8 * 14 {
                    let [x, y, z] = [i / 14 / 8 * 4, i / 14 % 8 * 4, i % 14 * 4].map(|n| n as f32);
                    let to = [y - 16.0, x - 16.0, z - 24.0];
                    let from = [x - 16.0, y - 16.0, z - 24.0];
                    let from = [0, 1, 2].map(|k| at[k] + from[k] + (self.random() & 3) as f32);
                    let dies = now + 0.2 + f64::from(self.random() & 7) * 0.02;
                    let color = 7 + (self.random() & 7) as u8;
                    self.rise(from, to.map(|v| v * 8.0), color, dies);
                }
            }
            _ => {}
        }
    }

    /// The effects that came since the last time, and the movement of all of them until `now`. Once per frame.
    pub fn frame(&mut self, p: &Parser, now: f64, look: &Look) {
        if self.seen > p.temp_event_count {
            self.seen = 0;
        }
        let fresh = (p.temp_event_count - self.seen).min(p.temp_events.len() as u64) as usize;
        self.seen = p.temp_event_count;
        if std::mem::replace(&mut self.ours, look.particles == 2) != self.ours {
            self.live.clear();
            self.trails.clear();
            self.effects.reset();
        }
        if self.ours {
            return;
        }
        for e in p.temp_events.range(p.temp_events.len() - fresh..) {
            if e.kind == Some(11) && !look.finish.splash {
                continue;
            }
            if let Some(e) = as_wanted(e, look.explosion_type) {
                self.effect(&e);
            }
        }
        if look.particles == 0 {
            self.live.clear();
        }
        self.run(now);
    }

    fn run(&mut self, now: f64) {
        let before = self.now.replace(now).unwrap_or(now);
        if now < before {
            // another game
            self.live.clear();
            self.trails.clear();
            return;
        }
        let dt = (now - before) as f32;
        let fall = dt * GRAVITY * 0.05;
        self.live.retain_mut(|p| {
            if p.dies < now {
                return false;
            }
            (0..3).for_each(|k| p.at[k] += p.velocity[k] * dt);
            let mut ramp = |colors: &[u8], speed: f32| {
                p.ramp += dt * speed;
                let color = colors.get(p.ramp as usize);
                p.color = color.copied().unwrap_or(p.color);
                color.is_some()
            };
            let (alive, faster, fall) = match p.kind {
                Kind::Static => (true, [0.0; 3], 0.0),
                Kind::Falls => (true, [0.0; 3], -fall),
                Kind::Fire => (ramp(&RAMP3, 5.0), [0.0; 3], fall),
                Kind::Explode => (ramp(&RAMP1, 10.0), [4.0; 3], -fall),
                Kind::Explode2 => (ramp(&RAMP2, 15.0), [-1.0; 3], -fall),
                Kind::Blob => (true, [4.0; 3], -fall),
                Kind::Blob2 => (true, [-4.0, -4.0, 0.0], -fall),
            };
            (0..3).for_each(|k| p.velocity[k] += p.velocity[k] * faster[k] * dt);
            p.velocity[2] += fall;
            alive
        });
    }

    /// `R_RocketTrail`: a particle every 3 units from where the entity was. `flags` are those of its model.
    pub fn trail(&mut self, entity: usize, flags: u32, at: Vec3, now: f64) {
        const LEAVE_ONE: u32 = mdl::ROCKET
            | mdl::GRENADE
            | mdl::GIB
            | mdl::ZOMBIE_GIB
            | mdl::TRACER
            | mdl::TRACER2
            | mdl::TRACER3;
        if self.ours {
            return self.effects.trail(entity, flags, at, now);
        }
        if flags & LEAVE_ONE == 0 {
            return;
        }
        let trail = self.trails.entry(entity).or_insert(Trail { at, left: 0.0 });
        let from = std::mem::replace(&mut trail.at, at);
        let mut done = trail.left;
        let mut way = [0, 1, 2].map(|k| at[k] - from[k]);
        let long = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt();
        if long <= 0.0 {
            return;
        }
        if long < JUMP {
            way = way.map(|v| v / long);
            let has = |flag| flags & flag != 0;
            while done < long {
                let at = [0, 1, 2].map(|k| from[k] + way[k] * done);
                done += if has(mdl::ZOMBIE_GIB) { 6.0 } else { 3.0 };
                if has(mdl::ROCKET | mdl::GRENADE) {
                    let older = if has(mdl::ROCKET) { 0 } else { 2 };
                    let ramp = (self.random() & 3) + older;
                    let (color, at) = (RAMP3[ramp as usize], self.scatter(at, 3));
                    let none = [0.0; 3];
                    self.add_ramp(at, none, color, Kind::Fire, now + 2.0, ramp as f32);
                } else if has(mdl::GIB | mdl::ZOMBIE_GIB) {
                    let color = 67 + (self.random() & 3) as u8;
                    let at = self.scatter(at, 3);
                    self.add(at, [0.0; 3], color, Kind::Falls, now + 2.0);
                } else if has(mdl::TRACER | mdl::TRACER2) {
                    let color = if has(mdl::TRACER) { 52 } else { 230 };
                    let color = color + ((self.tracers & 4) << 1) as u8;
                    let side = if self.tracers & 1 != 0 { 30.0 } else { -30.0 };
                    self.tracers = self.tracers.wrapping_add(1);
                    let velocity = [side * way[1], -side * way[0], 0.0];
                    self.add(at, velocity, color, Kind::Static, now + 0.5);
                } else {
                    let color = 152 + (self.random() & 3) as u8;
                    let at = self.scatter(at, 8);
                    self.add(at, [0.0; 3], color, Kind::Static, now + 0.3);
                }
            }
            done -= long;
        } else {
            done = 0.0;
        }
        if let Some(trail) = self.trails.get_mut(&entity) {
            trail.left = done;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explosion_is_seen_once_and_ends() {
        let mut p = Parser::new();
        p.add_effect(3, [0.0; 3], 1.0);
        let mut look = Look::default();
        let mut all = Particles::default();
        all.frame(&p, 1.0, &look);
        assert_eq!(all.live().len(), 1024);
        all.frame(&p, 1.1, &look);
        assert_eq!(all.live().len(), 1024);
        assert!(all.live().iter().any(|p| p.at[0].abs() > 20.0));
        for i in 0..20 {
            all.frame(&p, 1.1 + 0.1 * f64::from(i), &look);
        }
        assert!(all.live().is_empty());
        p.add_effect(3, [0.0; 3], 3.1);
        all.frame(&p, 3.1, &look);
        assert_eq!(all.live().len(), 1024);
        all.frame(&p, 0.5, &look);
        assert!(all.live().is_empty(), "the clock went back");
        look.set("r_explosiontype", "4");
        p.add_effect(3, [0.0; 3], 4.0);
        all.frame(&p, 4.0, &look);
        assert_eq!(all.live().len(), 640);
        look.set("r_particles", "0");
        all.frame(&p, 4.0, &look);
        assert!(all.live().is_empty());
    }

    #[test]
    fn a_rocket_leaves_smoke_every_three_units() {
        let mut all = Particles::default();
        all.trail(9, mdl::ROCKET, [0.0; 3], 0.0);
        all.trail(9, mdl::ROCKET, [10.0, 0.0, 0.0], 0.0);
        assert_eq!(all.live().len(), 4);
        all.trail(9, mdl::ROCKET, [15.0, 0.0, 0.0], 0.0);
        assert_eq!(all.live().len(), 5);
        all.trail(9, mdl::ROCKET, [900.0, 0.0, 0.0], 0.0);
        all.trail(8, mdl::ROTATE, [0.0; 3], 0.0);
        all.trail(8, mdl::ROTATE, [50.0, 0.0, 0.0], 0.0);
        assert_eq!(all.live().len(), 5);
    }
}
