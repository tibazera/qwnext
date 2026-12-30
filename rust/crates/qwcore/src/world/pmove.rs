//! How a player moves: MVDSV's `pmove.c` (id Software, with ZQuake's changes, GPLv2+). The client replays its commands
//! that the server has not answered yet, and must end where the server does: keep the order of the operations.

use super::collision::*;
use super::{Vec3, dot, least, most};

const STEP_SIZE: f32 = 18.0;
const STOP_EPSILON: f32 = 0.1;
/// Roughly 45 degrees. Compared as f64, as in C.
const MIN_STEP_NORMAL: f64 = 0.7;
/// `MAX_JUMPFIX_DOTPRODUCT`
const JUMP_FIX: f32 = -0.1;
const FLY_FRICTION: f32 = 4.0;
const BUTTON_JUMP: u8 = 2;

const BLOCKED_FLOOR: u8 = 1;
const BLOCKED_STEP: u8 = 2;
const BLOCKED_OTHER: u8 = 4;

/// The numbers of `svc_serverdata`, then the `pm_*` keys of the serverinfo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Movevars {
    pub gravity: f32,
    pub stopspeed: f32,
    pub maxspeed: f32,
    pub spectatormaxspeed: f32,
    pub accelerate: f32,
    pub airaccelerate: f32,
    pub wateraccelerate: f32,
    pub friction: f32,
    pub waterfriction: f32,
    pub entgravity: f32,
    /// 0 = none.
    pub bunnyspeedcap: f32,
    pub ktjump: f32,
    pub slidefix: bool,
    pub airstep: bool,
    pub pground: bool,
    pub rampjump: bool,
}

impl Default for Movevars {
    fn default() -> Self {
        Movevars {
            gravity: 800.0,
            stopspeed: 100.0,
            maxspeed: 320.0,
            spectatormaxspeed: 500.0,
            accelerate: 10.0,
            airaccelerate: 0.7,
            wateraccelerate: 10.0,
            friction: 4.0,
            waterfriction: 4.0,
            entgravity: 1.0,
            bunnyspeedcap: 0.0,
            ktjump: 1.0,
            slidefix: false,
            airstep: false,
            pground: false,
            rampjump: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PmType {
    #[default]
    Normal,
    Dead,
    Fly,
    /// Only the server moves it.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub kind: PmType,
    pub onground: bool,
    /// The physent stood on.
    pub ground: Option<usize>,
    /// From a jump until the button is let go: no pogo stick.
    pub jump_held: bool,
    pub waterjumptime: f32,
    /// How deep: 0 not in it, 1 feet, 2 waist, 3 eyes.
    pub waterlevel: u8,
    pub watertype: i32,
}

impl Default for State {
    fn default() -> Self {
        State {
            origin: [0.0; 3],
            velocity: [0.0; 3],
            kind: PmType::Normal,
            onground: false,
            ground: None,
            jump_held: false,
            waterjumptime: 0.0,
            waterlevel: 0,
            watertype: EMPTY,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Command {
    /// Pitch, yaw and roll in degrees.
    pub angles: Vec3,
    pub forward: f32,
    pub side: f32,
    pub up: f32,
    pub buttons: u8,
    pub msec: f32,
}

/// `PM_PlayerMove` for one command. `ents[0]` must be the world.
pub fn player_move(
    map: &Collision,
    ents: &[Physent],
    vars: &Movevars,
    command: &Command,
    state: &mut State,
) {
    if command.msec > 50.0 {
        // CL_PredictUsercmd: very long moves are split up
        let half = Command {
            msec: command.msec / 2.0,
            ..*command
        };
        player_move(map, ents, vars, &half, state);
        player_move(map, ents, vars, &half, state);
        return;
    }
    let mut pm = Pm {
        map,
        ents,
        vars,
        command,
        s: state,
        frametime: command.msec * 0.001,
        forward: [0.0; 3],
        right: [0.0; 3],
        floor: [0.0, 0.0, 1.0],
    };
    pm.run();
}

struct Pm<'a> {
    map: &'a Collision,
    ents: &'a [Physent],
    vars: &'a Movevars,
    command: &'a Command,
    s: &'a mut State,
    frametime: f32,
    forward: Vec3,
    right: Vec3,
    /// The plane stood on.
    floor: Vec3,
}

fn normalize(v: &mut Vec3) -> f32 {
    let length = dot(*v, *v).sqrt();
    if length > 0.0 {
        v.iter_mut().for_each(|k| *k /= length);
    }
    length
}

fn clip_velocity(v: Vec3, normal: Vec3) -> Vec3 {
    let backoff = dot(v, normal);
    [0, 1, 2].map(|k| {
        let out = v[k] - normal[k] * backoff;
        if out > -STOP_EPSILON && out < STOP_EPSILON {
            0.0
        } else {
            out
        }
    })
}

/// Too steep to stand on.
fn steep(normal: Vec3) -> bool {
    f64::from(normal[2]) < MIN_STEP_NORMAL
}

fn stuck(t: &Trace) -> bool {
    t.startsolid || t.allsolid
}

fn below(p: Vec3, by: f32) -> Vec3 {
    [p[0], p[1], p[2] - by]
}

impl Pm<'_> {
    fn trace(&self, start: Vec3, end: Vec3) -> Trace {
        self.map.trace(self.ents, start, end)
    }

    /// Slides along up to five planes; returns what it ran into.
    fn slide_move(&mut self) -> u8 {
        let original = self.s.velocity;
        let mut planes = [[0.0; 3]; 5];
        let mut count = 0;
        let mut blocked = 0;
        let mut time_left = self.frametime;
        for _ in 0..4 {
            let end = [0, 1, 2].map(|k| self.s.origin[k] + time_left * self.s.velocity[k]);
            let t = self.trace(self.s.origin, end);
            if stuck(&t) {
                self.s.velocity = [0.0; 3];
                return BLOCKED_FLOOR | BLOCKED_STEP;
            }
            if t.fraction > 0.0 {
                // actually covered some distance
                self.s.origin = t.endpos;
                count = 0;
            }
            if t.fraction == 1.0 {
                break;
            }
            blocked |= if f64::from(t.normal[2]) >= MIN_STEP_NORMAL {
                BLOCKED_FLOOR
            } else if t.normal[2] == 0.0 {
                BLOCKED_STEP
            } else {
                BLOCKED_OTHER
            };
            time_left -= time_left * t.fraction;
            if count >= planes.len() {
                self.s.velocity = [0.0; 3]; // this shouldn't really happen
                break;
            }
            planes[count] = t.normal;
            count += 1;
            if !self.follow(original, &planes[..count]) {
                break;
            }
            if dot(self.s.velocity, original) <= 0.0 {
                // turned back: stop dead, or it would tremble in sloping corners
                self.s.velocity = [0.0; 3];
                break;
            }
        }
        if self.s.waterjumptime != 0.0 {
            self.s.velocity = original;
        }
        blocked
    }

    /// Turns the velocity so that it runs along all of the planes. False: it cannot, and stands still.
    fn follow(&mut self, original: Vec3, planes: &[Vec3]) -> bool {
        for (i, plane) in planes.iter().enumerate() {
            let v = clip_velocity(original, *plane);
            self.s.velocity = v;
            let into = |(j, other): (usize, &Vec3)| j != i && dot(v, *other) < 0.0;
            if !planes.iter().enumerate().any(into) {
                return true;
            }
        }
        let [a, b] = planes else {
            self.s.velocity = [0.0; 3];
            return false;
        };
        // go along the crease
        let along = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let d = dot(along, self.s.velocity);
        self.s.velocity = along.map(|v| v * d);
        true
    }

    /// Tries what is in the way as a step too, and keeps the move that goes farther.
    fn step_slide_move(&mut self, in_air: bool) -> u8 {
        let (original, original_velocity) = (self.s.origin, self.s.velocity);
        let blocked = self.slide_move();
        if blocked == 0 {
            return 0;
        }
        let mut step = STEP_SIZE;
        if in_air {
            // only what is a step: solid ground below
            if blocked & BLOCKED_STEP == 0 {
                return blocked;
            }
            let from = if original_velocity[2] < 0.0 {
                self.s.origin
            } else {
                original
            };
            let t = self.trace(from, below(from, STEP_SIZE));
            if t.fraction == 1.0 || steep(t.normal) {
                return blocked;
            }
            step = STEP_SIZE - (from[2] - t.endpos[2]); // or it would climb higher steps
        }
        let (down, down_velocity) = (self.s.origin, self.s.velocity);
        self.s.origin = original;
        self.s.velocity = original_velocity;
        let mut up = original;
        up[2] += step;
        let t = self.trace(original, up);
        if !stuck(&t) {
            self.s.origin = t.endpos;
        }
        if in_air && original_velocity[2] < 0.0 {
            self.s.velocity[2] = 0.0;
        }
        self.slide_move();
        // press down the height of the step
        let t = self.trace(self.s.origin, below(self.s.origin, step));
        let too_steep = t.fraction != 1.0 && steep(t.normal);
        if !too_steep && !stuck(&t) {
            self.s.origin = t.endpos;
        }
        let far = |p: Vec3| {
            (p[0] - original[0]) * (p[0] - original[0])
                + (p[1] - original[1]) * (p[1] - original[1])
        };
        if too_steep || self.s.origin[2] < original[2] || far(down) >= far(self.s.origin) {
            self.s.origin = down;
            self.s.velocity = down_velocity;
            return blocked;
        }
        self.s.velocity[2] = down_velocity[2];
        if !self.s.onground && self.s.waterlevel < 2 && blocked & BLOCKED_STEP != 0 {
            // pm_airstep: 16 units up cost 16% of the speed
            let scale = 1.0 - 0.01 * (self.s.origin[2] - original[2]);
            self.s.velocity[0] *= scale;
            self.s.velocity[1] *= scale;
        }
        blocked
    }

    fn friction(&mut self) {
        let s = &mut *self.s;
        if s.waterjumptime != 0.0 {
            return;
        }
        let speed = dot(s.velocity, s.velocity).sqrt();
        if speed < 1.0 {
            s.velocity[0] = 0.0;
            s.velocity[1] = 0.0;
            if s.kind == PmType::Fly {
                s.velocity[2] = 0.0;
            }
            return;
        }
        let drop = if s.waterlevel >= 2 {
            speed * self.vars.waterfriction * f32::from(s.waterlevel) * self.frametime
        } else if s.kind == PmType::Fly {
            speed * FLY_FRICTION * self.frametime
        } else if s.onground {
            let ahead = |k: usize| s.origin[k] + s.velocity[k] / speed * 16.0;
            let start = [ahead(0), ahead(1), s.origin[2] + PLAYER_MINS[2]];
            let mut friction = self.vars.friction;
            if self.trace(start, below(start, 34.0)).fraction == 1.0 {
                friction *= 2.0; // the leading edge is over a dropoff
            }
            most(speed, self.vars.stopspeed) * friction * self.frametime
        } else {
            return; // in the air
        };
        let keep = most(speed - drop, 0.0) / speed;
        self.s.velocity.iter_mut().for_each(|v| *v *= keep);
    }

    fn cannot_push(&self) -> bool {
        self.s.kind == PmType::Dead || self.s.waterjumptime != 0.0
    }

    fn push(&mut self, wishdir: Vec3, by: f32) {
        for (v, way) in self.s.velocity.iter_mut().zip(wishdir) {
            *v += by * way;
        }
    }

    fn accelerate(&mut self, wishdir: Vec3, wishspeed: f32, accel: f32) {
        if self.cannot_push() {
            return;
        }
        let add = wishspeed - dot(self.s.velocity, wishdir);
        if add <= 0.0 {
            return;
        }
        self.push(wishdir, least(accel * self.frametime * wishspeed, add));
    }

    fn air_accelerate(&mut self, wishdir: Vec3, wishspeed: f32, accel: f32) {
        if self.cannot_push() {
            return;
        }
        let before = self.s.velocity[0].hypot(self.s.velocity[1]);
        let add = least(wishspeed, 30.0) - dot(self.s.velocity, wishdir);
        if add <= 0.0 {
            return;
        }
        self.push(wishdir, least(accel * wishspeed * self.frametime, add));
        let after = self.s.velocity[0].hypot(self.s.velocity[1]);
        let cap = self.vars.maxspeed * self.vars.bunnyspeedcap;
        if self.vars.bunnyspeedcap > 0.0 && after > before && after > cap {
            let keep = most(before, cap) / after;
            self.s.velocity[0] *= keep;
            self.s.velocity[1] *= keep;
        }
    }

    /// The way the player asks to go, in three dimensions, and how fast: no more than the server's maximum.
    fn wish(&self) -> (Vec3, f32) {
        let c = self.command;
        let mut way = [0, 1, 2].map(|k| self.forward[k] * c.forward + self.right[k] * c.side);
        let idle = c.forward == 0.0 && c.side == 0.0 && c.up == 0.0;
        if self.s.kind != PmType::Fly && idle {
            way[2] -= 60.0; // drift towards bottom
        } else {
            way[2] += c.up;
        }
        let speed = normalize(&mut way);
        (way, least(speed, self.vars.maxspeed))
    }

    fn water_move(&mut self) {
        let (way, speed) = self.wish();
        self.accelerate(way, speed * 0.7, self.vars.wateraccelerate);
        self.step_slide_move(false);
    }

    fn fly_move(&mut self) {
        let (way, speed) = self.wish();
        self.accelerate(way, speed, self.vars.accelerate);
        self.step_slide_move(false);
    }

    fn air_move(&mut self) {
        let (c, vars) = (self.command, self.vars);
        self.forward[2] = 0.0;
        self.right[2] = 0.0;
        normalize(&mut self.forward);
        normalize(&mut self.right);
        let along = |k: usize| self.forward[k] * c.forward + self.right[k] * c.side;
        let mut way = [along(0), along(1), 0.0];
        let speed = least(normalize(&mut way), vars.maxspeed);
        let fall = vars.entgravity * vars.gravity * self.frametime;
        if self.s.onground {
            self.s.velocity[2] = if vars.slidefix {
                least(self.s.velocity[2], 0.0)
            } else {
                0.0
            };
            self.accelerate(way, speed, vars.accelerate);
            if vars.slidefix {
                self.s.velocity[2] -= fall;
            }
            if self.s.velocity[0] == 0.0 && self.s.velocity[1] == 0.0 {
                self.s.velocity[2] = 0.0;
            } else {
                self.step_slide_move(false);
            }
            return;
        }
        self.air_accelerate(way, speed, vars.accelerate); // not on ground, so little effect on velocity
        self.s.velocity[2] -= fall;
        let blocked = if vars.airstep {
            self.step_slide_move(true)
        } else {
            self.slide_move()
        };
        if vars.pground && blocked & BLOCKED_FLOOR != 0 {
            self.s.onground = true;
        }
    }

    /// Where the player stands, and in what. The floor normals of `pm_rampjump`, a file beside the map, are not read: the
    /// plane is used.
    fn categorize_position(&mut self) {
        let mut t = Trace::default();
        if self.s.velocity[2] > 180.0 {
            self.s.onground = false;
        } else if !self.vars.pground || self.s.onground {
            t = self.trace(self.s.origin, below(self.s.origin, 1.0)); // on ground if one unit down is solid
            self.s.onground = t.fraction < 1.0 && f64::from(t.normal[2]) >= MIN_STEP_NORMAL;
            if self.s.onground {
                self.floor = t.normal;
                self.s.waterjumptime = 0.0;
            }
        }
        let s = &mut *self.s;
        s.ground = t.ent.filter(|_| s.onground);
        s.waterlevel = 0;
        s.watertype = EMPTY;
        let waist = (PLAYER_MINS[2] + PLAYER_MAXS[2]) * 0.5;
        for height in [PLAYER_MINS[2] + 1.0, waist, 22.0] {
            let at = [s.origin[0], s.origin[1], s.origin[2] + height];
            let is = self.map.world_contents(at);
            if is > WATER {
                break;
            }
            if s.waterlevel == 0 {
                s.watertype = is;
            }
            s.waterlevel += 1;
        }
        // snap to the ground, or a jump would go higher than it should
        if !self.vars.pground
            && s.onground
            && s.kind != PmType::Fly
            && s.waterlevel < 2
            && !stuck(&t)
        {
            s.origin = t.endpos;
        }
    }

    fn check_jump(&mut self) {
        let (vars, floor) = (self.vars, self.floor);
        let s = &mut *self.s;
        if s.kind == PmType::Fly {
            return;
        }
        if s.kind == PmType::Dead {
            s.jump_held = true; // don't jump on respawn
            return;
        }
        if self.command.buttons & BUTTON_JUMP == 0 {
            s.jump_held = false;
            return;
        }
        if s.waterjumptime != 0.0 {
            return;
        }
        if s.waterlevel >= 2 {
            // swimming, not jumping
            s.onground = false;
            s.velocity[2] = match s.watertype {
                WATER => 100.0,
                SLIME => 80.0,
                _ => 50.0,
            };
            return;
        }
        if !s.onground || s.jump_held {
            return; // in the air (the button may stay down until it lands), or no pogo stick
        }
        // still falling into the floor: that speed must not be taken from the jump
        if !vars.pground
            && (vars.rampjump || s.velocity[2] < 0.0)
            && dot(s.velocity, floor) < JUMP_FIX
        {
            s.velocity = clip_velocity(s.velocity, floor);
        }
        s.onground = false;
        s.velocity[2] += 270.0;
        let kt = least(vars.ktjump, 1.0);
        if kt > 0.0 && s.velocity[2] < 270.0 {
            s.velocity[2] = s.velocity[2] * (1.0 - kt) + 270.0 * kt;
        }
        s.jump_held = true; // don't jump again until released
    }

    fn check_water_jump(&mut self) {
        if self.s.waterjumptime != 0.0 || self.s.velocity[2] < -180.0 {
            return; // don't hop out if we just jumped in
        }
        let mut flat = [self.forward[0], self.forward[1], 0.0];
        normalize(&mut flat);
        let at = self.s.origin;
        let mut spot = [at[0] + 24.0 * flat[0], at[1] + 24.0 * flat[1], at[2] + 8.0];
        if self.map.point_contents(self.ents, spot) != SOLID {
            return;
        }
        spot[2] += 24.0;
        if self.map.point_contents(self.ents, spot) != EMPTY {
            return;
        }
        // jump out of water
        self.s.velocity = [50.0 * flat[0], 50.0 * flat[1], 310.0];
        self.s.waterjumptime = 2.0; // safety net
        self.s.jump_held = true; // don't jump again until released
    }

    /// In solid (the network cuts coordinates to 1/8): tries a little to each side.
    fn nudge_position(&mut self) {
        const SIGNS: [f32; 3] = [0.0, -0.125, 0.125];
        let base = self.s.origin;
        for z in SIGNS {
            for y in SIGNS {
                for x in SIGNS {
                    self.s.origin = [base[0] + x, base[1] + y, base[2] + z];
                    if self.map.fits(self.ents, self.s.origin) {
                        return;
                    }
                }
            }
        }
        for z in 1..=18_u8 {
            // some maps spawn the player several units into the ground
            self.s.origin = [base[0], base[1], base[2] + f32::from(z)];
            if self.map.fits(self.ents, self.s.origin) {
                return;
            }
        }
        self.s.origin = base;
    }

    fn run(&mut self) {
        if self.s.kind == PmType::None {
            self.categorize_position();
            return;
        }
        (self.forward, self.right) = directions(self.command.angles);
        self.nudge_position();
        self.categorize_position();
        if self.s.waterlevel == 2 && self.s.kind != PmType::Fly {
            self.check_water_jump();
        }
        if self.s.velocity[2] < 0.0 || self.s.kind == PmType::Dead {
            self.s.waterjumptime = 0.0;
        }
        self.s.waterjumptime = most(self.s.waterjumptime - self.frametime, 0.0);
        self.check_jump();
        self.friction();
        if self.s.waterlevel >= 2 {
            self.water_move();
        } else if self.s.kind == PmType::Fly {
            self.fly_move();
        } else {
            self.air_move();
        }
        self.categorize_position(); // for the final spot
        if !self.vars.pground
            && self.s.onground
            && self.s.velocity[2] < -300.0
            && dot(self.s.velocity, self.floor) < JUMP_FIX
        {
            // a hard landing counts once
            self.s.velocity = clip_velocity(self.s.velocity, self.floor);
        }
    }
}

const DEGREE: f32 = std::f32::consts::PI / 180.0;

/// Forward and right of a view (`AngleVectors`).
fn directions(angles: Vec3) -> (Vec3, Vec3) {
    let [(sp, cp), (sy, cy), (sr, cr)] = angles.map(|a| ((a * DEGREE).sin(), (a * DEGREE).cos()));
    (
        [cp * cy, cp * sy, -sp],
        [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp],
    )
}

/// The length of a vector, worked out as libstdc++'s three-dimensional `std::hypot`.
fn length(v: Vec3) -> f32 {
    let [x, y, z] = v.map(f32::abs);
    let a = most(most(x, y), z);
    if a == 0.0 {
        return 0.0;
    }
    let part = |k: f32| (k / a) * (k / a);
    a * (part(x) + part(y) + part(z)).sqrt()
}

/// `PM_SpectatorMove`: a spectator flies through everything.
pub fn spectator_move(vars: &Movevars, command: &Command, origin: &mut Vec3, velocity: &mut Vec3) {
    let dt = command.msec * 0.001;
    let [pitch, yaw] = [command.angles[0], command.angles[1]].map(|a| a * DEGREE);
    let speed = length(*velocity);
    if speed < 1.0 {
        *velocity = [0.0; 3];
    } else {
        let drop = most(speed, vars.stopspeed) * vars.friction * 1.5 * dt;
        let keep = most(0.0, speed - drop) / speed;
        velocity.iter_mut().for_each(|v| *v *= keep);
    }
    let mut wish = [
        pitch.cos() * yaw.cos() * command.forward + yaw.sin() * command.side,
        pitch.cos() * yaw.sin() * command.forward - yaw.cos() * command.side,
        -pitch.sin() * command.forward + command.up,
    ];
    let want = length(wish);
    if want > 0.0 {
        wish.iter_mut().for_each(|w| *w /= want);
        let top = least(want, vars.spectatormaxspeed);
        let more = top - dot(*velocity, wish);
        if more > 0.0 {
            let by = least(vars.accelerate * dt * top, more);
            for (v, way) in velocity.iter_mut().zip(wish) {
                *v += by * way;
            }
        }
    }
    for (at, v) in origin.iter_mut().zip(velocity) {
        *at += *v * dt;
    }
}

#[cfg(test)]
mod tests;
