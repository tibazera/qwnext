//! Player movement: a port of the server's `pmove.c`, matching `src/world/pmove.cpp` (id Software and ZQuake, GPLv2+).
//! A replay must end where the server does, so the order of the operations is the one of the reference.

use super::collision::{
    CONTENTS_EMPTY, CONTENTS_SLIME, CONTENTS_SOLID, CONTENTS_WATER, Collision, PLAYER_MAXS,
    PLAYER_MINS, Physent, Trace, Vec3, dot,
};

const STEP_SIZE: f32 = 18.0;
const STOP_EPSILON: f32 = 0.1;
const MIN_STEP_NORMAL: f64 = 0.7; // roughly 45 degrees
const JUMP_FIX: f32 = -0.1; // MAX_JUMPFIX_DOTPRODUCT
const FLY_FRICTION: f32 = 4.0;
const BLOCKED_FLOOR: u8 = 1;
const BLOCKED_STEP: u8 = 2;
const BLOCKED_OTHER: u8 = 4;
const BUTTON_JUMP: u8 = 2;
/// The longest command [`player_move`] runs, in ms. The protocol sends at most 255.
pub const MAX_MSEC: f32 = 1000.0;

/// `svc_serverdata` movevars, then the serverinfo keys `pm_*`.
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
    pub bunnyspeedcap: f32,
    pub ktjump: f32,
    pub slidefix: bool,
    pub airstep: bool,
    pub pground: bool,
    pub rampjump: bool,
}

impl Default for Movevars {
    fn default() -> Self {
        Self::from([800.0, 100.0, 320.0, 500.0, 10.0, 0.7, 10.0, 4.0, 4.0, 1.0])
    }
}

/// The ten numbers of `svc_serverdata`, in their order there.
impl From<[f32; 10]> for Movevars {
    fn from(v: [f32; 10]) -> Self {
        Self {
            gravity: v[0],
            stopspeed: v[1],
            maxspeed: v[2],
            spectatormaxspeed: v[3],
            accelerate: v[4],
            airaccelerate: v[5],
            wateraccelerate: v[6],
            friction: v[7],
            waterfriction: v[8],
            entgravity: v[9],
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
    /// Only the server moves it (`PM_NONE`, `PM_LOCK`).
    None,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PmoveState {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub kind: PmType,
    pub onground: bool,
    /// The physent stood on.
    pub ground: Option<usize>,
    /// From a jump until the button is let go: no pogo stick.
    pub jump_held: bool,
    pub waterjumptime: f32,
    /// 0 dry, 1 feet, 2 waist, 3 eyes.
    pub waterlevel: u8,
    pub watertype: i32,
}

impl Default for PmoveState {
    fn default() -> Self {
        Self {
            origin: [0.0; 3],
            velocity: [0.0; 3],
            kind: PmType::Normal,
            onground: false,
            ground: None,
            jump_held: false,
            waterjumptime: 0.0,
            waterlevel: 0,
            watertype: CONTENTS_EMPTY,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PmoveCmd {
    pub angles: Vec3,
    pub forward: f32,
    pub side: f32,
    pub up: f32,
    pub buttons: u8,
    pub msec: f32,
}

fn normalize(v: &mut Vec3) -> f32 {
    let l = dot(v, v).sqrt();
    if l > 0.0 {
        for x in v {
            *x /= l;
        }
    }
    l
}

/// `VectorNormalize` of the server multiplies where the client divides: the last bit differs.
fn normalize_as(server: bool, v: &mut Vec3) -> f32 {
    if !server {
        return normalize(v);
    }
    let l = dot(v, v).sqrt();
    if l > 0.0 {
        let by = 1.0 / l;
        for x in v {
            *x *= by;
        }
    }
    l
}

/// A number of the sums the server does in double.
fn narrow(x: f64) -> f32 {
    x as f32
}

/// `AngleVectors` of ezquakesv: forward, right and up. The angles and their sines are cut to single numbers, one by one.
pub fn server_vectors(angles: Vec3) -> [Vec3; 3] {
    let [(sp, cp), (sy, cy), (sr, cr)] = angles.map(|a| {
        let a = a + 0.0; // never -0, whose sine keeps the sign
        let a = f64::from(narrow(f64::from(a) * std::f64::consts::PI / 180.0));
        (narrow(a.sin()), narrow(a.cos()))
    });
    let forward = [cp * cy, cp * sy, -sp];
    if angles[2] == 0.0 {
        return [forward, [sy, -cy, 0.0], [sp * cy, sp * sy, cp]];
    }
    let (right, up) = (-(sr * sp), cr * sp);
    [
        forward,
        [right * cy + cr * sy, right * sy - cr * cy, -sr * cp],
        [up * cy + sr * sy, up * sy - sr * cy, cr * cp],
    ]
}

fn is_floor(normal: &Vec3) -> bool {
    f64::from(normal[2]) >= MIN_STEP_NORMAL
}

fn clip_velocity(v: &Vec3, normal: &Vec3) -> Vec3 {
    let backoff = dot(v, normal);
    std::array::from_fn(|i| {
        let out = v[i] - normal[i] * backoff;
        if out > -STOP_EPSILON && out < STOP_EPSILON {
            0.0
        } else {
            out
        }
    })
}

struct Pm<'a> {
    world: &'a Collision,
    ents: &'a [Physent],
    mv: &'a Movevars,
    cmd: PmoveCmd,
    s: &'a mut PmoveState,
    frametime: f32,
    forward: Vec3,
    right: Vec3,
    floor: Vec3, // groundnormal: the plane stood on
    /// What was run into, for a server: the order of the contacts, each once.
    touched: Option<&'a mut Vec<usize>>,
}

impl Pm<'_> {
    fn sweep(&self, from: &Vec3, to: &Vec3) -> Trace {
        self.world.trace(self.ents, from, to)
    }

    fn test_position(&self, p: &Vec3) -> bool {
        !self.ents.iter().enumerate().any(|(i, ent)| {
            // A hull can be solid outside the box of its model, where nothing is traced either.
            let away = self.server() && i > 0 && self.world.away(ent, p);
            !away && self.world.inside(ent, p)
        })
    }

    fn server(&self) -> bool {
        self.touched.is_some()
    }

    fn touch(&mut self, ent: Option<usize>) {
        if let (Some(list), Some(ent)) = (&mut self.touched, ent)
            && !list.contains(&ent)
        {
            list.push(ent);
        }
    }

    /// Slides along up to 5 planes; returns what it ran into.
    fn slide_move(&mut self) -> u8 {
        let primal = self.s.velocity;
        let original = primal;
        let mut planes = [[0.0f32; 3]; 5];
        let (mut count, mut blocked, mut left) = (0, 0, self.frametime);
        for _ in 0..4 {
            let end = std::array::from_fn(|i| self.s.origin[i] + left * self.s.velocity[i]);
            let t = self.sweep(&self.s.origin, &end);
            if t.startsolid || t.allsolid {
                self.s.velocity = [0.0; 3]; // trapped in another solid
                return BLOCKED_FLOOR | BLOCKED_STEP;
            }
            if t.fraction > 0.0 {
                self.s.origin = t.endpos; // actually covered some distance
                count = 0;
            }
            if t.fraction == 1.0 {
                break;
            }
            self.touch(t.ent);
            blocked |= if is_floor(&t.normal) {
                BLOCKED_FLOOR
            } else if t.normal[2] == 0.0 {
                BLOCKED_STEP
            } else {
                BLOCKED_OTHER
            };
            left -= left * t.fraction;
            if count >= planes.len() {
                self.s.velocity = [0.0; 3]; // this shouldn't really happen
                break;
            }
            planes[count] = t.normal;
            count += 1;
            let planes = &planes[..count];
            // Modify the velocity so it parallels all of the clip planes.
            let parallel = (0..count).find(|&i| {
                self.s.velocity = clip_velocity(&original, &planes[i]);
                let mut others = planes.iter().enumerate().filter(|(j, _)| *j != i);
                !others.any(|(_, plane)| dot(&self.s.velocity, plane) < 0.0)
            });
            if parallel.is_none() {
                let [a, b] = planes else {
                    self.s.velocity = [0.0; 3];
                    break;
                };
                // Go along the crease.
                let dir = [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ];
                let d = dot(&dir, &self.s.velocity);
                self.s.velocity = dir.map(|v| v * d);
            }
            if dot(&self.s.velocity, &primal) <= 0.0 {
                self.s.velocity = [0.0; 3]; // turned back: stop dead, or it would tremble in sloping corners
                break;
            }
        }
        if self.s.waterjumptime != 0.0 {
            self.s.velocity = primal;
        }
        blocked
    }

    /// Tries what is in the way as a step too, and keeps the move that goes farther.
    fn step_slide_move(&mut self, in_air: bool) -> u8 {
        let (original, original_vel) = (self.s.origin, self.s.velocity);
        let blocked = self.slide_move();
        if blocked == 0 {
            return 0;
        }
        let mut step = STEP_SIZE;
        if in_air {
            // Only what is a step: solid ground below.
            if blocked & BLOCKED_STEP == 0 {
                return blocked;
            }
            let from = if original_vel[2] < 0.0 {
                self.s.origin
            } else {
                original
            };
            let t = self.sweep(&from, &[from[0], from[1], from[2] - STEP_SIZE]);
            if t.fraction == 1.0 || !is_floor(&t.normal) {
                return blocked;
            }
            step = STEP_SIZE - (from[2] - t.endpos[2]); // or it would climb steps higher than STEP_SIZE
        }
        let (down, down_vel) = (self.s.origin, self.s.velocity);
        self.s.origin = original;
        self.s.velocity = original_vel;
        // Move up a stair height.
        let t = self.sweep(&original, &[original[0], original[1], original[2] + step]);
        if !t.startsolid && !t.allsolid {
            self.s.origin = t.endpos;
        }
        if in_air && original_vel[2] < 0.0 {
            self.s.velocity[2] = 0.0;
        }
        self.slide_move();
        // Press down the step height.
        let from = self.s.origin;
        let t = self.sweep(&from, &[from[0], from[1], from[2] - step]);
        let steep = t.fraction != 1.0 && !is_floor(&t.normal);
        if !steep && !t.startsolid && !t.allsolid {
            self.s.origin = t.endpos;
        }
        let far = |p: &Vec3| {
            (p[0] - original[0]) * (p[0] - original[0])
                + (p[1] - original[1]) * (p[1] - original[1])
        };
        if steep || self.s.origin[2] < original[2] || far(&down) >= far(&self.s.origin) {
            self.s.origin = down;
            self.s.velocity = down_vel;
            return blocked;
        }
        self.s.velocity[2] = down_vel[2]; // copy z value from slide move
        if !self.s.onground && self.s.waterlevel < 2 && blocked & BLOCKED_STEP != 0 {
            // pm_airstep: 16 units up cost 16% of the speed
            let up = self.s.origin[2] - original[2];
            let scale = if self.server() {
                narrow(1.0 - 0.01 * f64::from(up))
            } else {
                1.0 - 0.01 * up
            };
            self.s.velocity[0] *= scale;
            self.s.velocity[1] *= scale;
        }
        blocked
    }

    fn friction(&mut self) {
        if self.s.waterjumptime != 0.0 {
            return;
        }
        let speed = dot(&self.s.velocity, &self.s.velocity).sqrt();
        if speed < 1.0 {
            self.s.velocity[0] = 0.0;
            self.s.velocity[1] = 0.0;
            if self.s.kind == PmType::Fly {
                self.s.velocity[2] = 0.0;
            }
            return;
        }
        let drop = if self.s.waterlevel >= 2 {
            speed * self.mv.waterfriction * f32::from(self.s.waterlevel) * self.frametime
        } else if self.s.kind == PmType::Fly {
            speed * FLY_FRICTION * self.frametime
        } else if self.s.onground {
            let ahead = |i: usize| self.s.origin[i] + self.s.velocity[i] / speed * 16.0;
            let start = [ahead(0), ahead(1), self.s.origin[2] + PLAYER_MINS[2]];
            let end = [start[0], start[1], start[2] - 34.0];
            let mut friction = self.mv.friction;
            if self.sweep(&start, &end).fraction == 1.0 {
                friction *= 2.0; // the leading edge is over a dropoff
            }
            speed.max(self.mv.stopspeed) * friction * self.frametime
        } else {
            return; // in the air
        };
        let keep = (speed - drop).max(0.0) / speed;
        for v in &mut self.s.velocity {
            *v *= keep;
        }
    }

    fn accelerate(&mut self, dir: &Vec3, speed: f32, accel: f32) {
        if self.s.kind == PmType::Dead || self.s.waterjumptime != 0.0 {
            return;
        }
        let add = speed - dot(&self.s.velocity, dir);
        if add <= 0.0 {
            return;
        }
        let a = (accel * self.frametime * speed).min(add);
        for (v, d) in self.s.velocity.iter_mut().zip(dir) {
            *v += a * d;
        }
    }

    fn air_accelerate(&mut self, dir: &Vec3, speed: f32, accel: f32) {
        if self.s.kind == PmType::Dead || self.s.waterjumptime != 0.0 {
            return;
        }
        let before = self.s.velocity[0].hypot(self.s.velocity[1]);
        let add = speed.min(30.0) - dot(&self.s.velocity, dir);
        if add <= 0.0 {
            return;
        }
        let a = (accel * speed * self.frametime).min(add);
        for (v, d) in self.s.velocity.iter_mut().zip(dir) {
            *v += a * d;
        }
        let after = self.s.velocity[0].hypot(self.s.velocity[1]);
        let cap = self.mv.maxspeed * self.mv.bunnyspeedcap;
        if self.mv.bunnyspeedcap > 0.0 && after > before && after > cap {
            let keep = before.max(cap) / after;
            self.s.velocity[0] *= keep;
            self.s.velocity[1] *= keep;
        }
    }

    /// The way the player asks to go, in three dimensions, and how fast (no more than the server's maximum).
    fn wish(&self) -> (Vec3, f32) {
        let c = &self.cmd;
        let mut dir: Vec3 =
            std::array::from_fn(|i| self.forward[i] * c.forward + self.right[i] * c.side);
        let still = c.forward == 0.0 && c.side == 0.0 && c.up == 0.0;
        if self.s.kind != PmType::Fly && still {
            dir[2] -= 60.0; // drift towards bottom
        } else {
            dir[2] += c.up;
        }
        let speed = normalize_as(self.server(), &mut dir).min(self.mv.maxspeed);
        (dir, speed)
    }

    fn water_move(&mut self) -> u8 {
        let (dir, speed) = self.wish();
        let speed = if self.server() {
            narrow(f64::from(speed) * 0.7)
        } else {
            speed * 0.7
        };
        self.accelerate(&dir, speed, self.mv.wateraccelerate);
        self.step_slide_move(false)
    }

    fn fly_move(&mut self) -> u8 {
        let (dir, speed) = self.wish();
        self.accelerate(&dir, speed, self.mv.accelerate);
        self.step_slide_move(false)
    }

    fn air_move(&mut self) -> u8 {
        self.forward[2] = 0.0;
        self.right[2] = 0.0;
        let server = self.server();
        normalize_as(server, &mut self.forward);
        normalize_as(server, &mut self.right);
        let along = |i: usize| self.forward[i] * self.cmd.forward + self.right[i] * self.cmd.side;
        let mut dir = [along(0), along(1), 0.0];
        let speed = normalize_as(server, &mut dir).min(self.mv.maxspeed);
        let fall = self.mv.entgravity * self.mv.gravity * self.frametime;
        if self.s.onground {
            self.s.velocity[2] = if self.mv.slidefix {
                self.s.velocity[2].min(0.0)
            } else {
                0.0
            };
            self.accelerate(&dir, speed, self.mv.accelerate);
            if self.mv.slidefix {
                self.s.velocity[2] -= fall;
            }
            if self.s.velocity[0] == 0.0 && self.s.velocity[1] == 0.0 {
                self.s.velocity[2] = 0.0;
                return 0;
            }
            return self.step_slide_move(false);
        }
        self.air_accelerate(&dir, speed, self.mv.accelerate); // not on ground, so little effect on velocity
        self.s.velocity[2] -= fall;
        let blocked = if self.mv.airstep {
            self.step_slide_move(true)
        } else {
            self.slide_move()
        };
        if self.mv.pground && blocked & BLOCKED_FLOOR != 0 {
            self.s.onground = true;
        }
        blocked
    }

    // ponytail: pm_rampjump's own floor normals (a file beside the map) are not read, as in the reference; the plain plane is used
    fn categorize_position(&mut self) {
        let at = self.s.origin;
        let mut t = Trace::default();
        if self.s.velocity[2] > 180.0 {
            self.s.onground = false;
        } else if !self.mv.pground || self.s.onground {
            t = self.sweep(&at, &[at[0], at[1], at[2] - 1.0]); // on ground if one unit down is solid
            self.s.onground = t.fraction < 1.0 && is_floor(&t.normal);
            if self.s.onground {
                self.floor = t.normal;
                self.s.waterjumptime = 0.0;
            }
            self.touch(t.ent.filter(|&ent| ent > 0)); // stood on, or too steep to
        }
        self.s.ground = if self.s.onground { t.ent } else { None };
        self.s.waterlevel = 0;
        self.s.watertype = CONTENTS_EMPTY;
        let waist = (PLAYER_MINS[2] + PLAYER_MAXS[2]) * 0.5;
        for height in [PLAYER_MINS[2] + 1.0, waist, 22.0] {
            let is = self.world.point_contents(&[at[0], at[1], at[2] + height]);
            if is > CONTENTS_WATER {
                break;
            }
            if self.s.waterlevel == 0 {
                self.s.watertype = is;
            }
            self.s.waterlevel += 1;
        }
        // Snap to the ground, or a jump would go higher than it should.
        if !self.mv.pground
            && self.s.onground
            && self.s.kind != PmType::Fly
            && self.s.waterlevel < 2
            && !t.startsolid
            && !t.allsolid
        {
            self.s.origin = t.endpos;
        }
    }

    fn check_jump(&mut self) {
        let s = &mut *self.s;
        match s.kind {
            PmType::Fly => return,
            PmType::Dead => {
                s.jump_held = true; // don't jump on respawn
                return;
            }
            PmType::Normal | PmType::None => {}
        }
        if self.cmd.buttons & BUTTON_JUMP == 0 {
            s.jump_held = false;
            return;
        }
        if s.waterjumptime != 0.0 {
            return;
        }
        if s.waterlevel >= 2 {
            s.onground = false; // swimming, not jumping
            s.velocity[2] = match s.watertype {
                CONTENTS_WATER => 100.0,
                CONTENTS_SLIME => 80.0,
                _ => 50.0,
            };
            return;
        }
        if !s.onground || s.jump_held {
            return; // in the air (the button may stay down until it lands), or no pogo stick
        }
        // Still falling into the floor: that speed must not be taken from the jump.
        if !self.mv.pground
            && (self.mv.rampjump || s.velocity[2] < 0.0)
            && dot(&s.velocity, &self.floor) < JUMP_FIX
        {
            s.velocity = clip_velocity(&s.velocity, &self.floor);
        }
        s.onground = false;
        s.velocity[2] += 270.0;
        let kt = self.mv.ktjump.min(1.0);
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
        normalize_as(self.server(), &mut flat);
        let at = self.s.origin;
        let mut spot = [at[0] + 24.0 * flat[0], at[1] + 24.0 * flat[1], at[2] + 8.0];
        if self.world.point_contents_of(self.ents, &spot) != CONTENTS_SOLID {
            return;
        }
        spot[2] += 24.0;
        if self.world.point_contents_of(self.ents, &spot) != CONTENTS_EMPTY {
            return;
        }
        self.s.velocity = [50.0 * flat[0], 50.0 * flat[1], 310.0]; // jump out of water
        self.s.waterjumptime = 2.0; // safety net
        self.s.jump_held = true; // don't jump again until released
    }

    /// In solid (the network cuts coordinates to 1/8): try a little to each side.
    fn nudge_position(&mut self) {
        const SIGN: [f32; 3] = [0.0, -0.125, 0.125];
        let base = self.s.origin;
        for z in SIGN {
            for y in SIGN {
                for x in SIGN {
                    self.s.origin = [base[0] + x, base[1] + y, base[2] + z];
                    if self.test_position(&self.s.origin) {
                        return;
                    }
                }
            }
        }
        for z in 1..=18u8 {
            self.s.origin = [base[0], base[1], base[2] + f32::from(z)]; // some maps spawn the player several units into the ground
            if self.test_position(&self.s.origin) {
                return;
            }
        }
        self.s.origin = base;
    }

    fn run(&mut self) -> u8 {
        if self.s.kind == PmType::None {
            self.categorize_position();
            return 0;
        }
        let d = std::f32::consts::PI / 180.0;
        if self.server() {
            [self.forward, self.right, _] = server_vectors(self.cmd.angles);
        } else {
            let [(sp, cp), (sy, cy), (sr, cr)] =
                self.cmd.angles.map(|a| ((a * d).sin(), (a * d).cos()));
            self.forward = [cp * cy, cp * sy, -sp];
            self.right = [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp];
        }
        self.nudge_position();
        self.categorize_position();
        if self.s.waterlevel == 2 && self.s.kind != PmType::Fly {
            self.check_water_jump();
        }
        if self.s.velocity[2] < 0.0 || self.s.kind == PmType::Dead {
            self.s.waterjumptime = 0.0;
        }
        self.s.waterjumptime = (self.s.waterjumptime - self.frametime).max(0.0);
        self.check_jump();
        self.friction();
        let blocked = if self.s.waterlevel >= 2 {
            self.water_move()
        } else if self.s.kind == PmType::Fly {
            self.fly_move()
        } else {
            self.air_move()
        };
        self.categorize_position(); // for the final spot
        if !self.mv.pground
            && self.s.onground
            && self.s.velocity[2] < -300.0
            && dot(&self.s.velocity, &self.floor) < JUMP_FIX
        {
            self.s.velocity = clip_velocity(&self.s.velocity, &self.floor); // a hard landing counts once
        }
        blocked
    }
}

/// `PM_PlayerMove` for one command, split in halves above 50 ms as `CL_PredictUsercmd` does. `ents[0]` must be the world.
/// A command longer than [`MAX_MSEC`], or whose time is no number, moves nothing.
pub fn player_move(
    world: &Collision,
    ents: &[Physent],
    mv: &Movevars,
    cmd: &PmoveCmd,
    s: &mut PmoveState,
) {
    if cmd.msec.is_nan() || cmd.msec > MAX_MSEC {
        return;
    }
    if cmd.msec > 50.0 {
        let half = PmoveCmd {
            msec: cmd.msec / 2.0,
            ..*cmd
        };
        player_move(world, ents, mv, &half, s);
        player_move(world, ents, mv, &half, s);
        return;
    }
    Pm {
        world,
        ents,
        mv,
        cmd: *cmd,
        s,
        frametime: cmd.msec * 0.001,
        forward: [0.0; 3],
        right: [0.0; 3],
        floor: [0.0, 0.0, 1.0],
        touched: None,
    }
    .run();
}

/// `PM_PlayerMove` as ezquakesv does it, to the last bit: `touched` gets the physents run into, in order, and the answer
/// is not 0 when something was in the way. A command above 50 ms is the caller's to split.
pub fn server_move(
    world: &Collision,
    ents: &[Physent],
    mv: &Movevars,
    cmd: &PmoveCmd,
    s: &mut PmoveState,
    touched: &mut Vec<usize>,
) -> u8 {
    touched.clear();
    Pm {
        world,
        ents,
        mv,
        cmd: *cmd,
        s,
        frametime: narrow(f64::from(cmd.msec) * 0.001),
        forward: [0.0; 3],
        right: [0.0; 3],
        floor: [0.0, 0.0, 1.0],
        touched: Some(touched),
    }
    .run()
}

/// `PM_SpectatorMove`: a spectator flies through everything.
pub fn spectator_move(mv: &Movevars, cmd: &PmoveCmd, origin: &mut Vec3, velocity: &mut Vec3) {
    let length = |v: &Vec3| {
        let most = v.iter().fold(0.0f32, |most, x| most.max(x.abs()));
        if most == 0.0 {
            return 0.0;
        }
        most * v
            .map(|x| (x / most) * (x / most))
            .iter()
            .sum::<f32>()
            .sqrt()
    };
    let dt = cmd.msec * 0.001;
    let r = std::f32::consts::PI / 180.0;
    let (sp, cp) = ((cmd.angles[0] * r).sin(), (cmd.angles[0] * r).cos());
    let (sy, cy) = ((cmd.angles[1] * r).sin(), (cmd.angles[1] * r).cos());
    let speed = length(velocity);
    if speed < 1.0 {
        *velocity = [0.0; 3];
    } else {
        let drop = speed.max(mv.stopspeed) * mv.friction * 1.5 * dt;
        let left = (speed - drop).max(0.0) / speed;
        *velocity = velocity.map(|v| v * left);
    }
    let mut wish = [
        cp * cy * cmd.forward + sy * cmd.side,
        cp * sy * cmd.forward - cy * cmd.side,
        -sp * cmd.forward + cmd.up,
    ];
    let want = length(&wish);
    if want > 0.0 {
        wish = wish.map(|w| w / want);
        let top = want.min(mv.spectatormaxspeed);
        let more = top - dot(velocity, &wish);
        if more > 0.0 {
            let a = (mv.accelerate * dt * top).min(more);
            for (v, w) in velocity.iter_mut().zip(wish) {
                *v += a * w;
            }
        }
    }
    for (at, v) in origin.iter_mut().zip(velocity) {
        *at += *v * dt;
    }
}
