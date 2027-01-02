//! What moves the eyes besides the player: the steps (`cl_bob`), hits and shots, `v_viewheight`, and the camera behind the
//! player that is watched (`cl_chasecam`). Only what is seen; the aim stays.

use qwcore::client::camera::axes;
use qwcore::client::config::Config;
use qwcore::client::viewkick::ViewKick;
use qwcore::proto::svc::Parser;
use qwcore::world::Vec3;
use qwcore::world::collision::{Collision, Physent};

/// How far behind the player that camera is, and how much above.
const BEHIND: f32 = 100.0;
const ABOVE: f32 = 16.0;
/// Closer than this the body would fill the view.
pub const NEAR: f32 = 48.0;

#[derive(Default)]
pub struct Sway {
    bob: f32,
    kick: ViewKick,
    seen: (u64, u64),
}

/// `V_CalcBob`.
fn bob(speed: f32, now: f64, c: &Config) -> f32 {
    let cycle = f64::from(c.number("cl_bobcycle"));
    let up = f64::from(c.number("cl_bobup").clamp(0.01, 0.99));
    let share = c.number("cl_bob");
    if share <= 0.0 || cycle <= 0.0 {
        return 0.0;
    }
    let part = now.rem_euclid(cycle) / cycle;
    let part = if part < up {
        part / up
    } else {
        1.0 + (part - up) / (1.0 - up)
    };
    let high = speed * share;
    let wave = (part * std::f64::consts::PI).sin() as f32;
    (high * 0.3 + high * 0.7 * wave).clamp(-7.0, 4.0)
}

impl Sway {
    /// Moves the eyes of whoever is seen. `ours`: `Some(on the ground)` while we play. The answer is where the weapon goes.
    pub fn apply(
        &mut self,
        p: &Parser,
        c: &Config,
        [now, past]: [f64; 2],
        ours: Option<bool>,
        velocity: Vec3,
        [eye, angles]: [&mut Vec3; 2],
    ) -> Vec3 {
        // in the air it stays as it was
        if ours != Some(false) {
            self.bob = bob(velocity[0].hypot(velocity[1]), now, c);
        }
        let fixed = c.number("v_viewheight");
        if fixed != 0.0 {
            self.bob = fixed.clamp(-7.0, 4.0);
        }
        eye[2] += self.bob;
        let [forward, right, _] = axes(*angles);
        let along = |v: Vec3, w: Vec3| v[0] * w[0] + v[1] * w[1] + v[2] * w[2];
        if p.damage_count > self.seen.0 && !p.mvd {
            let from: Vec3 = std::array::from_fn(|i| p.damage_from[i] - eye[i]);
            let far = along(from, from).sqrt().max(1.0);
            let damage = (f32::from(p.damage_armor as i16) + f32::from(p.damage_blood as i16)) / 2.0;
            let (side, front) = (along(from, right) / far, along(from, forward) / far);
            self.kick.hurt(damage.max(10.0), side, front, c);
        }
        if p.kick_count > self.seen.1 && !p.mvd {
            self.kick.shot(p.kick_big);
        }
        self.seen = (p.damage_count, p.kick_count);
        let lean = self.kick.step(along(velocity, right), past as f32, c);
        angles[0] += lean.pitch;
        angles[2] += lean.roll;
        for i in 0..3 {
            eye[i] += forward[i] * lean.forward;
        }
        let [forward, ..] = axes(*angles);
        std::array::from_fn(|i| eye[i] + forward[i] * self.bob * 0.4)
    }
}

/// From the eyes to a place behind the player, pulled in by the walls. The second: how far it got.
pub fn behind(eye: Vec3, angles: Vec3, map: &Collision) -> (Vec3, f32) {
    let [forward, ..] = axes(angles);
    let mut to: Vec3 = std::array::from_fn(|i| eye[i] - forward[i] * BEHIND);
    to[2] += ABOVE;
    let part = map.trace_line(&[Physent::WORLD], eye, to).fraction;
    let part = (part - 0.05).max(0.0);
    let way: Vec3 = std::array::from_fn(|i| (to[i] - eye[i]) * part);
    let far = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt();
    (std::array::from_fn(|i| eye[i] + way[i]), far)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps() {
        let mut c = Config::default();
        c.set("cl_bob", "0");
        assert_eq!(bob(320.0, 0.2, &c), 0.0);
        c.set("cl_bob", "0.02");
        c.set("cl_bobcycle", "0.6");
        c.set("cl_bobup", "0.5");
        assert_eq!(bob(0.0, 0.1, &c), 0.0);
        let (top, low) = (bob(320.0, 0.15, &c), bob(320.0, 0.45, &c));
        assert!(top == 4.0 && low < 0.0, "{top} {low}");
    }

    #[test]
    fn a_fixed_height() {
        let mut c = Config::default();
        c.set("cl_bob", "0.02");
        c.set("v_viewheight", "-20");
        let (p, mut sway) = (Parser::default(), Sway::default());
        let (mut eye, mut angles) = ([0.0; 3], [0.0; 3]);
        let v = [320.0, 0.0, 0.0];
        sway.apply(&p, &c, [1.0, 0.01], Some(true), v, [&mut eye, &mut angles]);
        assert_eq!((eye, angles), ([0.0, 0.0, -7.0], [0.0; 3]));
    }
}
