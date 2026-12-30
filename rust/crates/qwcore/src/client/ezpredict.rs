//! Our own shots at once on servers that speak EZCSQC: the server sends how each weapon works, the state of ours after every
//! command it ran, and what flies; here the commands it has not answered yet are played on top of that. The format and the
//! rules of the weapons are KTX's and unezQuake's (GPLv2+). See `docs/modulos/csqc.md`.

use std::collections::BTreeMap;
use std::fmt;

use super::camera::axes;
use super::csqc_host::model_flags;
use super::gameside::{FrameIn, GameSide, Noise, Note, Shown, Tools, setting};
use super::predict::{Pending, movevars, slot, solids};
use super::scene::{Entity, Who};
use crate::proto::consts::*;
use crate::proto::msg::{BadRead, Reader};
use crate::proto::svc::{Beam, GameStream, Parser, SoundEvent};
use crate::scan::atoi;
use crate::world::collision::{Collision, Physent, Trace, WATER};
use crate::world::{Vec3, dot, mdl};

/// What a record of the server is about.
const STATE: u8 = 1;
const FLIGHT: u8 = 2;
const WEAPON: u8 = 4;

const STAT_HEALTH: usize = 0;
const STAT_ITEMS: usize = 15;
const LIGHTNING: i32 = 64;
/// The round has not begun and the like.
const FORCE_OFF: u8 = 255;
/// KTX starts a projectile this far into its flight, and stops it this much before what it hits, in seconds.
const HEAD: f32 = 0.05;
const NEAR: f32 = 0.02;
const WEAPONS: usize = 16;
const MOST_STEPS: u8 = 32;
const MOST_FLIGHTS: usize = 512;
const FIRST_FLIGHT: usize = 1 << 24;
const TE_EXPLOSION: u8 = 3;

const SOUND: u16 = 1;
const PROJECTILE: u16 = 2;
const BEAM: u16 = 4;
const DEFAULT: u16 = 0x10;
const ATTACK: u16 = 0x20;
const BRANCH: u16 = 0x40;
/// The flags go on in a second byte.
const MORE: u16 = 0x80;
const SOUND_AUTO: u16 = 0x180;
const LOOP_TIME: u16 = 0x280;
const SOUND2: u16 = 0x480;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Read(BadRead),
    Version(u8),
    Weapon(u8),
    Steps(u8),
    Record(u8),
    /// A projectile that is nowhere, or at no time.
    Nowhere,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Read(e) => e.fmt(f),
            Error::Version(v) => write!(f, "unknown version {v}"),
            Error::Weapon(n) => write!(f, "there is no weapon {n}"),
            Error::Steps(n) => write!(f, "a weapon with {n} steps"),
            Error::Record(n) => write!(f, "unknown record {n}"),
            Error::Nowhere => write!(f, "a projectile that is nowhere"),
        }
    }
}

impl std::error::Error for Error {}

impl From<BadRead> for Error {
    fn from(e: BadRead) -> Error {
        Error::Read(e)
    }
}

type Result<T> = std::result::Result<T, Error>;

fn add(a: Vec3, b: Vec3, k: f32) -> Vec3 {
    [0, 1, 2].map(|i| a[i] + b[i] * k)
}

fn length(a: Vec3) -> f32 {
    dot(a, a).sqrt()
}

fn is_finite(v: Vec3) -> bool {
    v.iter().all(|x| x.is_finite())
}

/// One state of a weapon's animation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    pub frame: i32,
    pub flags: u16,
    pub sounds: [u16; 2],
    pub model: i32,
    /// To the right, forward and up.
    pub velocity: Vec3,
    pub offset: Vec3,
    pub next: usize,
    /// Where it goes when the button was let go.
    pub other: usize,
    /// Seconds.
    pub length: f32,
}

impl Step {
    pub fn has(&self, flags: u16) -> bool {
        self.flags & flags == flags
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub model: i32,
    pub impulse: u8,
    /// Its bit of `STAT_ITEMS`.
    pub item: i32,
    /// Seconds.
    pub attack_time: f32,
    pub steps: Vec<Step>,
}

/// The times are on the clock of our own commands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weapon {
    pub impulse: u8,
    pub weapon: usize,
    pub shells: u8,
    pub nails: u8,
    pub rockets: u8,
    pub cells: u8,
    pub frame: i32,
    pub think: usize,
    pub flags: u8,
    pub attack_finished: f32,
    pub next_think: f32,
    pub time: f32,
}

impl Weapon {
    fn ammo(&self, impulse: u8) -> u8 {
        match impulse {
            2 | 3 => self.shells,
            4 | 5 => self.nails,
            6 | 7 => self.rockets,
            8 => self.cells,
            _ => 255,
        }
    }

    fn idle(&mut self) {
        self.think = 0;
        self.next_think = 0.0;
    }

    fn rest(&mut self, step: &Step) {
        self.idle();
        if step.frame >= 0 {
            self.frame = step.frame;
        }
    }
}

/// A step with something to hear or to see, and the weapon when it began.
pub type Started = (Step, Weapon);

/// The weapon of KTX, played forward command by command.
#[derive(Clone, Debug, Default)]
pub struct Sim {
    pub rules: [Rules; WEAPONS],
    /// `STAT_ITEMS`
    pub items: i32,
    /// No attack for a moment after a respawn.
    pub guard_until: f32,
}

impl Sim {
    pub fn is_ready(&self, weapon: usize) -> bool {
        weapon > 0 && self.rules.get(weapon).is_some_and(|w| !w.steps.is_empty())
    }

    fn begin(&self, s: &mut Weapon, c: &Usercmd, index: usize, out: &mut Vec<Started>) {
        let w = &self.rules[s.weapon];
        let Some(a) = w.steps.get(index) else {
            return s.idle();
        };
        if index == 0 && a.has(DEFAULT) {
            return s.rest(a);
        }
        if a.has(ATTACK | BRANCH) && (c.buttons & 1 == 0 || s.impulse != 0) {
            // the button was let go
            return match w.steps.get(a.other).filter(|o| o.has(DEFAULT)) {
                Some(other) => s.rest(other),
                None => s.idle(),
            };
        }
        if a.flags & (SOUND | PROJECTILE | BEAM) != 0 {
            out.push((*a, *s));
        }
        s.frame = if w.item == LIGHTNING && a.has(ATTACK | BEAM) && !a.has(BRANCH) {
            if s.frame >= 4 { 1 } else { s.frame + 1 }
        } else if a.frame >= 0 {
            a.frame
        } else if s.frame + 1 > -a.frame {
            1 // a negative one goes round 1 to that
        } else {
            s.frame + 1
        };
        if a.has(ATTACK) {
            let lets_go = a.has(BRANCH) && w.item == LIGHTNING;
            s.attack_finished = s.time + if lets_go { 0.2 } else { w.attack_time };
        }
        s.think = a.next;
        s.next_think = if a.length > 0.0 {
            s.time + a.length
        } else {
            0.0
        };
    }

    /// One command. What began in it goes to the end of `out`.
    pub fn run(
        &self,
        s: &mut Weapon,
        c: &Usercmd,
        seconds: f32,
        alive: bool,
        out: &mut Vec<Started>,
    ) {
        if !alive {
            s.impulse = 0;
            s.attack_finished = s.time + 0.05;
            return;
        }
        s.time += seconds;
        if s.flags == FORCE_OFF {
            s.impulse = 0;
            s.attack_finished = s.attack_finished.max(s.time + 0.05);
            return;
        }
        if c.impulse != 0 {
            s.impulse = c.impulse;
        }
        if s.time < self.guard_until || !self.is_ready(s.weapon) {
            return;
        }
        if s.next_think > 0.0 && s.time >= s.next_think {
            // at its own time, not at the command's
            let held = std::mem::replace(&mut s.time, s.next_think);
            s.next_think = 0.0;
            self.begin(s, c, s.think, out);
            s.time = held;
        }
        if s.impulse != 0 {
            if s.time < s.attack_finished {
                return; // the change waits, and the old weapon does not shoot meanwhile
            }
            let wanted = |&i: &usize| self.rules[i].impulse == s.impulse && self.is_ready(i);
            if let Some(i) = (1..WEAPONS).find(wanted) {
                let w = &self.rules[i];
                let least = if matches!(w.impulse, 3 | 5) { 2 } else { 1 };
                let owned = self.items & w.item != 0;
                if i != s.weapon && owned && s.ammo(w.impulse) >= least {
                    s.weapon = i;
                    s.idle();
                    s.frame = w.steps.first().map_or(0, |a| a.frame.max(0));
                }
            }
            s.impulse = 0;
        }
        let w = &self.rules[s.weapon];
        if s.time < s.attack_finished || c.buttons & 1 == 0 || s.ammo(w.impulse) == 0 {
            return;
        }
        if let Some(a) = w.steps.iter().find(|a| a.has(DEFAULT)) {
            if !a.has(ATTACK) {
                return;
            }
            let first = if s.weapon == 1 {
                axe_swing(s.time)
            } else {
                a.next
            };
            self.begin(s, c, first, out);
            s.attack_finished = s.time + w.attack_time;
        } else if w.steps.first().is_some_and(|a| a.has(ATTACK)) {
            self.begin(s, c, 0, out);
        }
    }
}

/// KTX's choice between the two swings of the axe.
fn axe_swing(time: f32) -> usize {
    let mix =
        (((f64::from(time) * 931.75) as i64 as u32) << 11).wrapping_add(time as i32 as u32 >> 6);
    match (mix as i32 % 1000).abs() {
        250..500 | 750.. => 5,
        _ => 1,
    }
}

/// A projectile: the server's, or one of ours that it has not told of yet.
#[derive(Clone, Copy, Debug, Default)]
struct Flight {
    /// The server's entity; 0 = only ours so far.
    number: usize,
    key: usize,
    model: i32,
    owner: usize,
    is_rocket: bool,
    is_grenade: bool,
    resting: bool,
    ended: bool,
    drawn: bool,
    burst: bool,
    matched: bool,
    at: Vec3,
    velocity: Vec3,
    angles: Vec3,
    /// When it was there, on the clock of the server.
    time: f64,
    /// On ours.
    born: f64,
    until: f64,
    /// Of what is shown, fading away.
    error: Vec3,
    shown: Vec3,
}

impl Flight {
    /// Not for a grenade.
    fn after(&self, time: f64) -> Vec3 {
        let dt = (time - self.time).clamp(0.0, 5.0) as f32;
        add(self.at, self.velocity, dt)
    }
}

/// What a projectile runs into.
struct Walls<'a> {
    map: Option<&'a Collision>,
    ents: &'a [Physent],
}

impl Walls<'_> {
    fn trace(&self, a: Vec3, b: Vec3) -> Option<Trace> {
        let map = self.map.filter(|_| !self.ents.is_empty())?;
        if !is_finite(a) || !is_finite(b) {
            return Some(Trace {
                startsolid: true,
                fraction: 0.0,
                ..Default::default()
            });
        }
        Some(map.trace_line(self.ents, a, b))
    }

    fn hit(&self, a: Vec3, b: Vec3) -> Option<Vec3> {
        let t = self.trace(a, b)?;
        (t.fraction < 1.0 || t.startsolid || t.allsolid).then_some(t.endpos)
    }

    /// `MOVETYPE_BOUNCE`
    fn bounce(&self, f: &mut Flight, gravity: f32, dt: f32) {
        if f.resting || dt <= 0.0 {
            return;
        }
        f.velocity[2] -= 0.5 * dt * gravity;
        f.angles = f.angles.map(|a| (a + 300.0 * dt) % 360.0);
        let mut left = dt;
        for _ in 0..5 {
            if left <= 0.0 {
                break;
            }
            let to = add(f.at, f.velocity, left);
            let Some(t) = self.trace(f.at, to) else {
                f.at = to;
                break;
            };
            f.at = t.endpos;
            if t.fraction >= 1.0 {
                break;
            }
            left *= 1.0 - t.fraction;
            f.velocity = add(f.velocity, t.normal, -1.5 * dot(f.velocity, t.normal));
            let rise = dot(f.velocity, t.normal).abs();
            if t.normal[2] > 0.7 && rise < 60.0 * gravity / 800.0 {
                f.resting = true;
                f.velocity = [0.0; 3];
                return;
            }
        }
        f.velocity[2] -= 0.5 * dt * gravity;
    }
}

#[derive(Clone, Copy, Default)]
struct Typed {
    sequence: i32,
    command: Usercmd,
    seconds: f32,
    sent: f64,
}

#[derive(Clone, Copy, Default)]
struct Saved {
    sequence: i32,
    revision: u32,
    weapon: Weapon,
}

pub struct EzPredictor {
    tools: Tools,
    /// [`mdl::Model::flags`] by name.
    flags: BTreeMap<Vec<u8>, u32>,
    sim: Sim,
    commands: [Typed; UPDATE_BACKUP],
    saved: [Saved; UPDATE_BACKUP],
    /// After the command that it was sent for.
    base: Weapon,
    base_sequence: i32,
    /// Those that came.
    fields: u8,
    generation: Option<u8>,
    weapon_entity: usize,
    revision: u32,
    /// Dead: what comes before we live again says nothing about the new weapon.
    waiting: bool,
    /// The newest command whose effects were shown.
    fired: i32,
    last_shot: f32,
    loop_until: f32,
    /// Sounds of ours, and those of the server: the second to come is not to be heard.
    played: BTreeMap<Vec<u8>, f64>,
    echoed: BTreeMap<Vec<u8>, f64>,
    beam_until: f64,
    /// Explosions shown before the server told.
    bursts: Vec<(Vec3, f64)>,
    flights: Vec<Flight>,
    next_key: usize,
    acknowledged: i32,
    stamp: i32,
    clock: f64,
    last: f64,
    /// The clock of the server minus ours.
    ahead: f64,
    /// How long an answer takes.
    trip: f64,
    ents: Vec<Physent>,
    ents_at: Option<i32>,
    origin: Vec3,
    velocity: Vec3,
    noises: Vec<Noise>,
    notes: Vec<Note>,
    failed: bool,
}

impl EzPredictor {
    pub fn new(tools: Tools) -> EzPredictor {
        EzPredictor {
            tools,
            flags: BTreeMap::new(),
            sim: Sim::default(),
            commands: [Typed::default(); UPDATE_BACKUP],
            saved: [Saved::default(); UPDATE_BACKUP],
            base: Weapon::default(),
            base_sequence: 0,
            fields: 0,
            generation: None,
            weapon_entity: 0,
            revision: 0,
            waiting: false,
            fired: 0,
            last_shot: -1.0,
            loop_until: 0.0,
            played: BTreeMap::new(),
            echoed: BTreeMap::new(),
            beam_until: 0.0,
            bursts: Vec::new(),
            flights: Vec::new(),
            next_key: FIRST_FLIGHT,
            acknowledged: 0,
            stamp: 0,
            clock: 0.0,
            last: 0.0,
            ahead: 0.0,
            trip: 0.05,
            ents: Vec::new(),
            ents_at: None,
            origin: [0.0; 3],
            velocity: [0.0; 3],
            noises: Vec::new(),
            notes: Vec::new(),
            failed: false,
        }
    }

    pub fn sim(&self) -> &Sim {
        &self.sim
    }

    fn server(&self) -> f64 {
        self.clock + self.ahead
    }

    fn number(&self, name: &str) -> i32 {
        atoi(setting(&self.tools.settings, name).as_bytes())
    }

    fn is_on(&self, name: &str) -> bool {
        self.number(name) != 0
    }

    /// 0 never, 1 where the server has antilag 1, 2 always.
    fn antilag(&self, p: &Parser, name: &str) -> bool {
        match self.number(name) {
            1 => p
                .serverinfo
                .get(&b"sv_antilag"[..])
                .is_some_and(|v| atoi(v) == 1),
            mode => mode >= 2,
        }
    }

    fn debug(&mut self, text: impl FnOnce(&Self) -> String) {
        if self.notes.len() < 64 && self.is_on("cl_predict_debug") {
            let text = format!("ezcsqc {:.3}: {}", self.clock, text(self));
            self.notes.push(Note::Said(text));
        }
    }

    fn walls(&self) -> Walls<'_> {
        Walls {
            map: self.tools.map.as_ref(),
            ents: &self.ents,
        }
    }

    fn key(&mut self) -> usize {
        self.next_key += 1;
        self.next_key - 1
    }

    /// The weapon is ours to play: we have all of its state, and it is recent.
    fn predicts(&self, p: &Parser) -> bool {
        self.base_sequence > 0
            && self.fields == 0xff
            && !self.waiting
            && !p.spectator
            && !p.intermission
            && p.stats[STAT_HEALTH] > 0
            && self.base.flags != FORCE_OFF
            && self.sim.is_ready(self.base.weapon)
            && !self.is_on("cl_nopred_weapon")
    }

    // What the server says.

    fn read_rules(&mut self, r: &mut Reader<'_>) -> Result<()> {
        let fields = r.u8()?;
        let index = r.u8()?;
        let rules = self.sim.rules.get_mut(usize::from(index));
        let w = rules.ok_or(Error::Weapon(index))?;
        if fields & 1 != 0 {
            w.attack_time = f32::from(r.i16()?) / 1000.0;
            w.model = r.u16()?.into();
        }
        if fields & 2 != 0 {
            w.impulse = r.u8()?;
            let bit = r.u8()?;
            w.item = if bit < 31 { 1 << bit } else { 0 };
        }
        if fields & 4 == 0 {
            return Ok(());
        }
        let count = r.u8()?;
        if count > MOST_STEPS {
            return Err(Error::Steps(count));
        }
        w.steps.clear();
        for _ in 0..count {
            let mut a = Step {
                frame: i32::from(r.u8()?) - 127,
                flags: r.u8()?.into(),
                ..Default::default()
            };
            if a.has(MORE) {
                a.flags |= u16::from(r.u8()?) << 8;
            }
            for (k, flags) in [SOUND, SOUND2].into_iter().enumerate() {
                if a.has(flags) {
                    a.sounds[k] = r.u16()?;
                    r.u16()?;
                }
            }
            if a.has(PROJECTILE) {
                a.model = r.u16()?.into();
                for v in &mut a.velocity {
                    *v = r.i16()?.into();
                }
                for v in &mut a.offset {
                    *v = r.i8()?.into();
                }
            }
            a.next = r.u8()?.into();
            if a.has(BRANCH) {
                a.other = r.u8()?.into();
            }
            a.length = f32::from(r.u8()?) / 100.0;
            w.steps.push(a);
        }
        Ok(())
    }

    fn read_setup(&mut self, r: &mut Reader<'_>) -> Result<()> {
        let version = r.u8()?;
        if version != 1 {
            return Err(Error::Version(version));
        }
        for _ in 0..r.u8()? {
            match r.u8()? {
                WEAPON => self.read_rules(r)?,
                other => return Err(Error::Record(other)),
            }
        }
        self.notes.push(Note::Ready);
        Ok(())
    }

    fn read_weapon(&mut self, p: &Parser, entity: usize, r: &mut Reader<'_>) -> Result<()> {
        if entity != self.weapon_entity {
            // another player's, or a new one of ours: it comes whole
            self.weapon_entity = entity;
            self.base = Weapon::default();
            self.fields = 0;
            self.generation = None;
            self.revision = self.revision.wrapping_add(1);
        }
        let before = self.base;
        let b = &mut self.base;
        let fields = r.u8()?;
        let mut reborn = false;
        if fields & 1 != 0 {
            b.impulse = r.u8()?;
            let packed = r.u8()?;
            b.weapon = usize::from(packed & 15);
            let generation = Some(packed >> 4);
            reborn = self.generation.is_some() && self.generation != generation;
            self.generation = generation;
        }
        let ammo = [&mut b.shells, &mut b.nails, &mut b.rockets, &mut b.cells];
        for (k, count) in ammo.into_iter().enumerate() {
            if fields & 2 << k != 0 {
                *count = r.u8()?;
            }
        }
        if fields & 32 != 0 {
            b.attack_finished = r.f32()?;
            b.next_think = r.f32()?;
            b.think = r.u8()?.into();
        }
        if fields & 64 != 0 {
            b.time = r.f32()?;
            b.frame = r.u8()?.into();
        }
        if fields & 128 != 0 {
            b.flags = r.u8()?;
            r.u8()?;
        }
        if b.weapon == 1 && b.frame >= 5 && (2..=4).contains(&b.think) {
            b.think += 4; // the second swing uses the numbers of the first
        }
        self.fields |= fields;
        self.base_sequence = self.acknowledged;
        if p.stats[STAT_HEALTH] > 0 {
            self.waiting = false;
        }
        if reborn {
            self.sim.guard_until = self.base.time + 0.05;
            self.beam_until = 0.0;
            self.loop_until = 0.0;
            self.last_shot = -1.0;
        }
        let off = |w: &Weapon| w.flags == FORCE_OFF;
        let changed = self.base.weapon != before.weapon || off(&self.base) != off(&before);
        if reborn || fields & 32 != 0 || changed {
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(())
    }

    /// What its model says it is.
    fn sort(&mut self, p: &Parser, f: &mut Flight) {
        let name = usize::try_from(f.model).ok().and_then(|n| p.models.get(n));
        let name = name.filter(|_| f.model > 0).cloned().unwrap_or_default();
        let files = &self.tools.files;
        let flags = *self.flags.entry(name).or_insert_with_key(|name| {
            let file = Some(name).filter(|n| !n.is_empty());
            file.and_then(|n| files.read(n))
                .map_or(0, |b| model_flags(&b))
        });
        f.is_rocket = flags & mdl::ROCKET != 0;
        f.is_grenade = flags & mdl::GRENADE != 0;
    }

    fn read_flight(&mut self, p: &Parser, entity: usize, r: &mut Reader<'_>) -> Result<()> {
        let known = self.flights.iter().position(|f| f.number == entity);
        let old = known.map(|at| self.flights[at]);
        let mut f = old.unwrap_or_default();
        let fields = r.u8()?;
        if fields & 1 != 0 {
            f.at = [r.coord()?, r.coord()?, r.coord()?];
            f.velocity = [r.coord()?, r.coord()?, r.coord()?];
            f.time = r.f32()?.into();
            if !is_finite(f.at) || !is_finite(f.velocity) || !f.time.is_finite() {
                return Err(Error::Nowhere);
            }
            if p.stats[STAT_TIME] <= 0 {
                self.ahead = f.time - self.clock; // no clock of the server's but this one
            }
        }
        if fields & 2 != 0 {
            f.model = r.u16()?.into();
            r.u16()?;
            self.sort(p, &mut f);
        }
        if fields & 4 != 0 {
            f.angles = [r.angle()?, r.angle()?, r.angle()?];
        }
        if fields & 8 != 0 {
            f.owner = r.u16()?.into();
        }
        if fields & 16 != 0 {
            // where it started
            for _ in 0..3 {
                r.coord()?;
            }
        }
        if fields & 1 != 0 {
            f.resting = f.is_grenade && length(f.velocity) < 1.0;
        }
        let (Some(at), Some(old)) = (known, old) else {
            if self.flights.len() >= MOST_FLIGHTS {
                return Ok(());
            }
            f.number = entity;
            f.key = self.key();
            f.born = self.clock;
            if !self.adopt(p, &mut f) && !f.is_grenade {
                f.ended = self.walls().hit(f.at, f.after(self.server())).is_some();
            }
            self.flights.push(f);
            return Ok(());
        };
        if fields & 1 != 0 {
            // what it shows now goes over to the new way little by little
            let [was, is] = if f.is_grenade {
                f.angles = old.angles;
                let dt = (old.time - f.time).min(0.5) as f32;
                self.walls().bounce(&mut f, movevars(p).gravity, dt);
                f.time = f.time.max(old.time);
                [old.at, f.at]
            } else {
                [old, f].map(|f| f.after(self.server()))
            };
            f.error = add(add(f.error, was, 1.0), is, -1.0);
            if !is_finite(f.error) || length(f.error) > 64.0 {
                f.error = [0.0; 3];
            }
        }
        self.flights[at] = f;
        Ok(())
    }

    /// The server's projectile is one that we already show: it goes on as the same.
    fn adopt(&mut self, p: &Parser, theirs: &mut Flight) -> bool {
        if theirs.owner != p.playernum + 1 {
            return false;
        }
        let server = self.server();
        let dt = (server - theirs.time).clamp(0.0, 0.5) as f32;
        let mut now = add(theirs.at, theirs.velocity, dt);
        if theirs.is_grenade {
            now[2] -= 0.5 * movevars(p).gravity * dt * dt;
        }
        let mut nearest = if theirs.is_grenade { 128.0 } else { 256.0 };
        let mut best = None;
        for (at, f) in self.flights.iter().enumerate() {
            if f.number != 0 || f.model != theirs.model {
                continue;
            }
            let place = if f.is_grenade { f.at } else { f.after(server) };
            let gap = add(now, place, -1.0);
            let far = length(gap);
            if !theirs.is_grenade {
                let speed = length(f.velocity);
                let differs = length(add(f.velocity, theirs.velocity, -1.0));
                if speed <= 1.0 || differs > (speed * 0.05).max(32.0) {
                    continue;
                }
                let along = dot(gap, f.velocity) / speed;
                if far * far - along * along > 64.0 {
                    continue; // beside it: another shot
                }
            }
            if far < nearest {
                (nearest, best) = (far, Some(at));
            }
        }
        let number = theirs.number;
        let Some(best) = best else {
            self.debug(|_| format!("projectile {number} of ours was not foreseen"));
            return false;
        };
        let ours = self.flights.remove(best);
        self.debug(|me| {
            let ago = (me.clock - ours.born) * 1000.0;
            let over = if ours.ended { ", over" } else { "" };
            format!("projectile {number} is ours of {ago:.0} ms ago, {nearest:.1} units away{over}")
        });
        theirs.matched = true;
        theirs.burst = ours.burst;
        if ours.ended {
            // it hit a wall here; does the server's reach one too?
            let speed2 = dot(theirs.velocity, theirs.velocity);
            let way = add(ours.after(server), theirs.at, -1.0);
            let reach = if speed2 > 1.0 {
                dt.max(dot(way, theirs.velocity) / speed2)
            } else {
                dt
            };
            let end = add(theirs.at, theirs.velocity, reach + NEAR);
            theirs.ended = self.walls().hit(theirs.at, end).is_some();
            return true;
        }
        theirs.key = ours.key;
        theirs.drawn = ours.drawn;
        theirs.shown = ours.shown;
        if theirs.is_grenade {
            theirs.angles = ours.angles;
        }
        if ours.drawn {
            theirs.error = add(ours.shown, now, -1.0);
        }
        true
    }

    fn done(&mut self, result: Result<()>) -> bool {
        if let Err(why) = &result {
            self.failed = true;
            self.notes.push(Note::Off(why.to_string()));
        }
        result.is_ok()
    }

    // Our commands on top of it.

    fn sound(&mut self, p: &Parser, index: u16, channel: i32) {
        let name = p.sounds.get(usize::from(index)).filter(|_| index > 0);
        let Some(name) = name.filter(|_| self.antilag(p, "cl_predict_weaponsound")) else {
            return;
        };
        if let Some(when) = self.echoed.remove(name)
            && self.clock - when < 0.1
        {
            return; // on a near server its sound came first
        }
        self.played.insert(name.clone(), self.clock);
        self.noises.push(Noise {
            entity: p.playernum as i32 + 1,
            channel,
            name: name.clone(),
            volume: 1.0,
            attenuation: 1.0,
            at: self.origin,
        });
    }

    /// `ago`: seconds since the command `c` left.
    fn play(&mut self, p: &mut Parser, (a, s): &Started, c: &Typed, ago: f32) {
        if (s.time - self.last_shot).abs() < 0.05 {
            return; // the same shot, a command earlier or later after a correction
        }
        self.last_shot = s.time;
        self.debug(|me| {
            let (q, base) = (c.sequence, me.base_sequence);
            format!("shot of command {q}, answered {base}, flags {:x}", a.flags)
        });
        if self.loop_until > s.time + 1.0 {
            self.loop_until = 0.0;
        }
        let loops = s.time < self.loop_until;
        if a.has(SOUND) && !(a.has(LOOP_TIME) && loops) {
            let channel = if a.has(SOUND_AUTO) { 0 } else { 1 };
            self.sound(p, a.sounds[0], channel);
            // the lightning's start may repeat, its hum may not
            let hum = a.has(BEAM) && !a.has(LOOP_TIME);
            if a.has(SOUND2) && !(hum && loops) {
                self.sound(p, a.sounds[1], 1);
            }
            if a.has(LOOP_TIME) || (a.has(SOUND2) && hum && !loops) {
                self.loop_until = s.time + 0.6;
            }
        }
        // Where we were when it left: the frame's own place, taken back along our way.
        let from = add(self.origin, self.velocity, -ago);
        let [forward, right, up] = axes(c.command.angles);
        if !is_finite(from) || !is_finite(forward) || !is_finite(right) || !is_finite(up) {
            return;
        }
        if a.has(BEAM) && self.is_on("cl_predict_beam") {
            self.beam(p, from, forward);
        }
        if a.has(PROJECTILE) && self.antilag(p, "cl_predict_projectiles") {
            self.launch(p, a, from, [forward, right, up]);
        }
    }

    fn beam(&mut self, p: &mut Parser, from: Vec3, forward: Vec3) {
        let map = self.tools.map.as_ref();
        if !map.is_some_and(|m| m.world_contents(from) > WATER) {
            return;
        }
        let start = add(from, [0.0, 0.0, 1.0], 16.0);
        let end = add(start, forward, 600.0);
        let t = self.walls().trace(start, end);
        p.add_beam(Beam {
            entity: p.playernum as i32 + 1,
            kind: 2,
            start,
            end: t.map_or(end, |t| t.endpos),
            end_time: self.clock + 0.2,
        });
        self.beam_until = self.clock + (self.trip + 0.25).max(0.35);
    }

    fn launch(&mut self, p: &mut Parser, a: &Step, from: Vec3, [forward, right, up]: [Vec3; 3]) {
        let owner = p.playernum + 1;
        let clock = self.clock;
        let first = self.flights.iter_mut().find(|o| {
            let theirs = o.number != 0 && !o.matched && o.owner == owner;
            theirs && o.model == a.model && clock - o.born < 0.15
        });
        if let Some(o) = first {
            o.matched = true; // that of a near server came first
            return;
        }
        if self.flights.len() >= MOST_FLIGHTS {
            return;
        }
        let at = add(add(from, right, a.offset[0]), forward, a.offset[1]);
        let velocity = add(
            add(right.map(|x| x * a.velocity[0]), forward, a.velocity[1]),
            up,
            a.velocity[2],
        );
        let [x, y, z] = velocity;
        let mut f = Flight {
            key: self.key(),
            model: a.model,
            owner,
            at: add(at, [0.0, 0.0, 1.0], a.offset[2]),
            velocity,
            angles: [z.atan2(x.hypot(y)), y.atan2(x), 0.0].map(f32::to_degrees),
            time: self.server(),
            born: clock,
            until: clock + (self.trip + 0.03).max(0.05),
            ..Default::default()
        };
        self.sort(p, &mut f);
        if f.is_grenade {
            self.walls().bounce(&mut f, movevars(p).gravity, HEAD);
        } else {
            if let Some(hit) = self.walls().hit(f.at, add(f.at, velocity, HEAD + NEAR)) {
                self.burst(p, &mut f, hit);
                f.ended = true;
            }
            f.time -= f64::from(HEAD);
        }
        self.flights.push(f);
    }

    fn replay(&mut self, p: &mut Parser, pending: &Pending, since: f32, out: &mut Shown) {
        let (last, base) = (pending.sequence, self.base_sequence);
        if !self.predicts(p) || last < base || last - base >= UPDATE_BACKUP as i32 - 2 {
            return;
        }
        self.sim.items = p.stats[STAT_ITEMS];
        let mut s = self.base;
        // The packet that answers a shot may lack what the shot did to the weapon: then what we made of it stands.
        let v = &self.saved[slot(base)];
        let ours = v.sequence == base && v.revision == self.revision;
        if ours && v.weapon.weapon == s.weapon && v.weapon.attack_finished > s.attack_finished {
            s.attack_finished = v.weapon.attack_finished;
            s.next_think = v.weapon.next_think;
            s.think = v.weapon.think;
            s.frame = v.weapon.frame;
        }
        let mut shown = s;
        let show_to = last - self.number("cl_predict_buffer").clamp(0, 8);
        let show_to = show_to.max((base + 1).min(last));
        // no earlier than the server's antilag reaches back
        let late = self.antilag(p, "cl_predict_legacy");
        let trip = self.trip;
        let delay = |flies: bool| match late {
            true => (trip - if flies { 0.08 } else { 0.25 }).max(0.0),
            false => 0.0,
        };
        let mut open = true;
        let mut started = Vec::new();
        for q in base + 1..=last {
            let c = self.commands[slot(q)];
            if c.sequence != q {
                break;
            }
            let now = open && q > self.fired && q <= show_to;
            started.clear();
            self.sim
                .run(&mut s, &c.command, c.seconds, true, &mut started);
            for one in started.iter().filter(|_| now) {
                if c.sent + delay(one.0.has(PROJECTILE)) > self.clock {
                    open = false;
                } else {
                    let behind = (last - q) as f32 * f32::from(pending.msec);
                    self.play(p, one, &c, (since + behind) / 1000.0);
                }
            }
            if now && open {
                self.fired = q;
            }
            if q <= show_to {
                let steps = &self.sim.rules[s.weapon].steps;
                let flies = steps.iter().any(|a| a.has(PROJECTILE));
                if c.sent + delay(flies) <= self.clock {
                    shown = s;
                }
            }
            self.saved[slot(q)] = Saved {
                sequence: q,
                revision: self.revision,
                weapon: s,
            };
        }
        let with_it = ["cl_predict_projectiles", "cl_predict_weaponsound"];
        if with_it.iter().any(|name| self.antilag(p, name)) {
            let model = self.sim.rules[shown.weapon].model;
            out.weapon = (model > 0).then_some((model, shown.frame));
        }
    }

    // What flies.

    fn burst(&mut self, p: &mut Parser, f: &mut Flight, hit: Vec3) {
        let ours = f.owner == p.playernum + 1;
        if !f.is_rocket || f.burst || !ours || !self.is_on("cl_predict_explosions") {
            return;
        }
        // KTX draws it 8 units before the wall
        let at = add(hit, f.velocity, -8.0 / length(f.velocity).max(1.0));
        p.add_effect(TE_EXPLOSION, at, self.clock);
        self.bursts.push((at, self.clock));
        f.burst = true;
    }

    fn fly(&mut self, p: &mut Parser, dt: f32, out: &mut Shown) {
        let clock = self.clock;
        let never = |f: &Flight| f.number == 0 && clock >= f.until;
        let lost = self.flights.iter().filter(|f| never(f) && !f.ended);
        for _ in 0..lost.count() {
            self.debug(|_| "a projectile of ours never came".to_owned());
        }
        self.flights.retain(|f| !never(f));
        let time = self.server();
        let gravity = movevars(p).gravity;
        let mut flights = std::mem::take(&mut self.flights);
        for f in flights.iter_mut().filter(|f| !f.ended) {
            if f.is_grenade {
                let mut left = (time - f.time).min(0.5);
                while left > 0.0 {
                    self.walls().bounce(f, gravity, left.min(0.05) as f32);
                    left -= 0.05;
                }
                f.time = f.time.max(time);
            }
            f.error = f.error.map(|e| e * (-dt / 0.06).exp());
            let place = if f.is_grenade { f.at } else { f.after(time) };
            let now = add(place, f.error, 1.0);
            if !f.is_grenade {
                let from = if f.drawn { f.shown } else { f.at };
                if let Some(hit) = self.walls().hit(from, add(now, f.velocity, NEAR)) {
                    self.burst(p, f, hit);
                    f.ended = true;
                    continue;
                }
            }
            f.shown = now;
            f.drawn = true;
            let model = usize::try_from(f.model).ok().and_then(|n| p.models.get(n));
            if let Some(model) = model.filter(|_| f.model > 0 && is_finite(now)) {
                out.entities.push(Entity {
                    who: Who::Entity(f.key), // the trail follows it
                    model: model.clone(),
                    origin: now,
                    angles: f.angles,
                    ..Default::default()
                });
            }
        }
        self.flights = flights;
    }
}

impl GameStream for EzPredictor {
    fn update_entity(&mut self, p: &mut Parser, number: usize, r: &mut Reader<'_>) -> bool {
        let result = match r.u8() {
            Ok(STATE) => self.read_weapon(p, number, r),
            Ok(FLIGHT) => self.read_flight(p, number, r),
            Ok(WEAPON) => self.read_rules(r),
            Ok(other) => Err(Error::Record(other)),
            Err(e) => Err(e.into()),
        };
        self.done(result)
    }

    fn remove_entity(&mut self, _p: &mut Parser, number: usize) {
        if number == self.weapon_entity {
            self.weapon_entity = 0;
            self.fields = 0;
        }
        self.flights.retain(|f| f.number != number);
    }

    fn event(&mut self, _p: &mut Parser, _r: &mut Reader<'_>) -> bool {
        false
    }

    fn temp_entity(&mut self, _p: &mut Parser, _r: &mut Reader<'_>) -> bool {
        false
    }

    fn setup(&mut self, _p: &mut Parser, r: &mut Reader<'_>) -> bool {
        let result = self.read_setup(r);
        self.done(result)
    }

    fn own_beam(&mut self, p: &mut Parser, beam: &Beam) -> bool {
        let ours = beam.entity == p.playernum as i32 + 1;
        ours && self.clock <= self.beam_until && self.predicts(p)
    }

    fn exploded(&mut self, _p: &mut Parser, at: [f32; 3]) -> bool {
        let old = self.clock - self.trip - 1.0;
        self.bursts.retain(|b| b.1 >= old);
        let shown = |b: &(Vec3, f64)| length(add(b.0, at, -1.0)) < 48.0;
        let shown = self.bursts.iter().position(shown);
        shown.map(|n| self.bursts.remove(n)).is_some()
    }
}

impl GameSide for EzPredictor {
    fn is_ok(&self) -> bool {
        !self.failed
    }

    fn use_settings(&mut self, settings: std::sync::Arc<super::config::Config>) {
        self.tools.settings = settings;
    }

    fn packet(&mut self, _p: &mut Parser, acknowledged: i32, now: f64) {
        self.clock = now;
        self.acknowledged = acknowledged;
        let c = &self.commands[slot(acknowledged)];
        let took = now - c.sent;
        if c.sequence == acknowledged && took < 1.0 {
            self.trip = took.max(self.trip + (took - self.trip) * 0.05);
        }
    }

    fn command(&mut self, _p: &mut Parser, sequence: i32, c: &mut Usercmd, msec: u8, now: f64) {
        self.commands[slot(sequence)] = Typed {
            sequence,
            command: *c,
            seconds: f32::from(msec) / 1000.0,
            sent: now,
        };
    }

    fn frame(&mut self, p: &mut Parser, f: &FrameIn<'_>) -> Shown {
        let mut out = Shown {
            drawn: true,
            engine_entities: true,
            engine_weapon: true,
            ..Default::default()
        };
        self.origin = f.origin;
        self.velocity = f.velocity;
        self.clock = f.motion.now();
        if p.stats[STAT_TIME] != self.stamp {
            // how late a packet came is evened out
            self.stamp = p.stats[STAT_TIME];
            let ahead = f64::from(self.stamp) * 0.001 - self.clock;
            self.ahead = if (ahead - self.ahead).abs() > 0.1 {
                ahead
            } else {
                self.ahead + (ahead - self.ahead) * 0.1
            };
        }
        let dt = (self.clock - self.last).clamp(0.0, 0.1) as f32;
        self.last = self.clock;
        if self.ents_at != Some(p.last_sequence) {
            self.ents_at = Some(p.last_sequence);
            self.ents = solids(p).ents;
        }
        if p.stats[STAT_HEALTH] <= 0 {
            self.waiting = true;
        }
        if !p.paused && !self.failed {
            self.replay(p, f.pending, f.since, &mut out);
            self.fly(p, dt, &mut out);
        }
        out
    }

    fn heard(&mut self, p: &mut Parser, event: &SoundEvent, name: &[u8]) -> bool {
        let ours = event.entity == p.playernum as i32 + 1 && self.predicts(p);
        if !ours || !self.antilag(p, "cl_predict_weaponsound") {
            return false;
        }
        let ago = self.played.get(name).map(|when| self.clock - when);
        let known = ago.filter(|&ago| ago < self.trip + 0.35);
        self.debug(|_| {
            let name = String::from_utf8_lossy(name);
            match known {
                Some(ago) => format!("heard {name} {:.0} ms after ours", ago * 1000.0),
                None => format!("heard {name}, not foreseen"),
            }
        });
        if known.is_none() {
            // before ours, or a shot that we did not foresee: never a silent one
            self.echoed.insert(name.to_vec(), self.clock);
        }
        known.is_some()
    }

    fn take_noises(&mut self) -> Vec<Noise> {
        std::mem::take(&mut self.noises)
    }

    fn take_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }
}

#[cfg(test)]
mod tests;
