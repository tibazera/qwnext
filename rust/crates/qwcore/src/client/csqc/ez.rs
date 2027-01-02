//! KTX weapon animation, command replay and projectile reconciliation.
use super::*;
use crate::client::{camera::angle_vectors, prediction::own_slot};
use crate::proto::{
    Reader,
    effects::Temporary,
    svc::{GameStream, ProtocolError},
};
type Wire<T> = std::result::Result<T, ProtocolError>;
const SOUND: u16 = 1;
const PROJECTILE: u16 = 2;
const BEAM: u16 = 4;
const DEFAULT: u16 = 16;
const ATTACK: u16 = 32;
const BRANCH: u16 = 64;
const MORE: u16 = 128;
const AUTO: u16 = 0x180;
const LOOP: u16 = 0x280;
const SOUND2: u16 = 0x480;
const HEAD: f32 = 0.05;
const NEAR: f32 = 0.02;

#[derive(Default, Clone, Copy)]
struct Step {
    frame: i32,
    flags: u16,
    sound: u16,
    sound2: u16,
    model: u16,
    velocity: Vec3,
    offset: Vec3,
    next: u8,
    other: u8,
    length: f32,
}
impl Step {
    fn has(self, f: u16) -> bool {
        self.flags & f == f
    }
}
#[derive(Default, Clone)]
struct Rules {
    model: u16,
    impulse: u8,
    item: i32,
    attack: f32,
    steps: Vec<Step>,
}
impl Rules {
    fn ready(&self) -> bool {
        self.model != 0 && !self.steps.is_empty()
    }
    fn begin(&self, s: &mut State, c: Usercmd, index: u8, effect: &mut impl FnMut(Step, f32)) {
        let mut idle = |rest: Option<&Step>| {
            s.think = 0;
            s.next = 0.;
            if let Some(a) = rest.filter(|a| a.frame >= 0) {
                s.frame = a.frame
            }
        };
        let Some(&a) = self.steps.get(usize::from(index)) else {
            return idle(None);
        };
        if index == 0 && a.has(DEFAULT) {
            return idle(Some(&a));
        }
        if a.has(ATTACK | BRANCH) && (c.buttons & 1 == 0 || s.impulse != 0) {
            return idle(
                self.steps
                    .get(usize::from(a.other))
                    .filter(|r| r.has(DEFAULT)),
            );
        }
        if a.flags & (SOUND | PROJECTILE | BEAM) != 0 {
            effect(a, s.time)
        }
        let cycle = if self.item == 64 && a.has(ATTACK | BEAM) && !a.has(BRANCH) {
            4
        } else {
            -a.frame
        };
        s.frame = if cycle <= 0 {
            a.frame
        } else if s.frame >= cycle {
            1
        } else {
            s.frame + 1
        };
        if a.has(ATTACK) {
            s.attack = s.time
                + if a.has(BRANCH) && self.item == 64 {
                    0.2
                } else {
                    self.attack
                }
        }
        s.think = a.next;
        s.next = if a.length > 0. { s.time + a.length } else { 0. }
    }
}
#[derive(Default, Clone, Copy)]
struct State {
    impulse: u8,
    weapon: usize,
    ammo: [u8; 4],
    frame: i32,
    think: u8,
    flags: u8,
    attack: f32,
    next: f32,
    time: f32,
}
impl State {
    fn ammo(&self, impulse: u8) -> u8 {
        match impulse {
            2 | 3 => self.ammo[0],
            4 | 5 => self.ammo[1],
            6 | 7 => self.ammo[2],
            8 => self.ammo[3],
            _ => 255,
        }
    }
}
#[derive(Default)]
struct Weapons {
    rules: [Rules; 16],
    guard: f32,
    items: i32,
}
impl Weapons {
    fn ready(&self, w: usize) -> bool {
        w != 0 && self.rules.get(w).is_some_and(Rules::ready)
    }
    fn run(
        &self,
        s: &mut State,
        c: Usercmd,
        seconds: f32,
        alive: bool,
        mut effect: impl FnMut(Step, f32),
    ) {
        if !alive {
            s.impulse = 0;
            s.attack = s.time + 0.05;
            return;
        }
        s.time += seconds;
        if s.flags == 255 {
            s.impulse = 0;
            s.attack = s.attack.max(s.time + 0.05);
            return;
        }
        if c.impulse != 0 {
            s.impulse = c.impulse
        }
        if s.time < self.guard || !self.ready(s.weapon) {
            return;
        }
        if s.next > 0. && s.time >= s.next {
            let held = s.time;
            s.time = s.next;
            s.next = 0.;
            self.rules[s.weapon].begin(s, c, s.think, &mut effect);
            s.time = held;
        }
        if s.impulse != 0 {
            if s.time < s.attack {
                return;
            }
            for (i, w) in self.rules.iter().enumerate().skip(1) {
                if w.impulse != s.impulse || !w.ready() {
                    continue;
                }
                if i != s.weapon
                    && self.items & w.item != 0
                    && s.ammo(w.impulse) >= if matches!(w.impulse, 3 | 5) { 2 } else { 1 }
                {
                    s.weapon = i;
                    s.think = 0;
                    s.next = 0.;
                    s.frame = w.steps[0].frame.max(0)
                }
                break;
            }
            s.impulse = 0
        }
        let w = &self.rules[s.weapon];
        if s.time < s.attack || c.buttons & 1 == 0 || s.ammo(w.impulse) == 0 {
            return;
        }
        if let Some(a) = w.steps.iter().find(|a| a.has(DEFAULT)) {
            if !a.has(ATTACK) {
                return;
            }
            let mut first = a.next;
            if s.weapon == 1 {
                let mix = ((f64::from(s.time) * 931.75) as i64 as i32)
                    .wrapping_shl(11)
                    .wrapping_add((s.time as i32) >> 6);
                let r = (mix % 1000).abs();
                first = if (250..500).contains(&r) || r >= 750 {
                    5
                } else {
                    1
                };
            }
            w.begin(s, c, first, &mut effect);
            s.attack = s.time + w.attack;
        } else if w.steps[0].has(ATTACK) {
            w.begin(s, c, 0, &mut effect)
        }
    }
    fn read(&mut self, r: &mut Reader<'_>) -> Wire<()> {
        let fields = r.u8()?;
        let i = usize::from(r.u8()?);
        let mut w = self
            .rules
            .get(i)
            .ok_or(ProtocolError::Invalid("EZCSQC: weapon index"))?
            .clone();
        if fields & 1 != 0 {
            w.attack = f32::from(r.s16()?) / 1000.;
            w.model = r.u16()?
        }
        if fields & 2 != 0 {
            w.impulse = r.u8()?;
            let bit = r.u8()?;
            w.item = if bit < 31 { 1 << bit } else { 0 }
        }
        if fields & 4 != 0 {
            let count = r.u8()?;
            if count > 32 {
                return Err(ProtocolError::Invalid("EZCSQC: too many weapon steps"));
            }
            w.steps.clear();
            for _ in 0..count {
                let mut a = Step {
                    frame: i32::from(r.u8()?) - 127,
                    flags: u16::from(r.u8()?),
                    ..Default::default()
                };
                if a.has(MORE) {
                    a.flags |= u16::from(r.u8()?) << 8
                }
                if a.has(SOUND) {
                    a.sound = r.u16()?;
                    r.u16()?;
                }
                if a.has(SOUND2) {
                    a.sound2 = r.u16()?;
                    r.u16()?;
                }
                if a.has(PROJECTILE) {
                    a.model = r.u16()?;
                    for x in &mut a.velocity {
                        *x = f32::from(r.s16()?)
                    }
                    for x in &mut a.offset {
                        *x = f32::from(r.s8()?)
                    }
                }
                a.next = r.u8()?;
                if a.has(BRANCH) {
                    a.other = r.u8()?
                }
                a.length = f32::from(r.u8()?) / 100.;
                w.steps.push(a);
            }
        }
        self.rules[i] = w;
        Ok(())
    }
}
#[derive(Default, Clone, Copy)]
struct Flight {
    number: u16,
    key: i32,
    model: u16,
    owner: u16,
    grenade: bool,
    rocket: bool,
    resting: bool,
    ended: bool,
    drawn: bool,
    burst: bool,
    matched: bool,
    org: Vec3,
    vel: Vec3,
    angles: Vec3,
    time: f64,
    born: f64,
    until: f64,
    error: Vec3,
    shown: Vec3,
    ground: usize,
    ground_origin: Vec3,
}
fn add(a: Vec3, b: Vec3, k: f32) -> Vec3 {
    from_fn(|i| a[i] + b[i] * k)
}
fn length(a: Vec3) -> f32 {
    dot(&a, &a).sqrt()
}
impl Flight {
    fn at(&self, time: f64) -> Vec3 {
        add(self.org, self.vel, (time - self.time).clamp(0., 5.) as f32)
    }
}
#[derive(Clone, Copy, Default)]
struct Sent {
    q: i32,
    cmd: Usercmd,
    seconds: f32,
    sent: f64,
}
#[derive(Clone, Copy, Default)]
struct Saved {
    q: i32,
    revision: u32,
    state: State,
}
pub struct EzPredictor {
    pub host: Host,
    pub ready: bool,
    sim: Weapons,
    commands: [Sent; 64],
    saved: [Saved; 64],
    base: State,
    sequence: i32,
    fields: u8,
    generation: Option<u8>,
    weapon_entity: u16,
    revision: u32,
    waiting: bool,
    fired: i32,
    last_shot: f32,
    loop_until: f32,
    played: BTreeMap<Vec<u8>, f64>,
    echoed: BTreeMap<Vec<u8>, f64>,
    beam_until: f64,
    beam_shown: f64,
    attacking: bool,
    bursts: Vec<(Vec3, f64)>,
    flights: Vec<Flight>,
    trip: f64,
    wide: bool,
}
impl EzPredictor {
    pub fn new(host: Host) -> Self {
        Self {
            host,
            ready: false,
            sim: Weapons::default(),
            commands: [Sent::default(); 64],
            saved: [Saved::default(); 64],
            base: State::default(),
            sequence: 0,
            fields: 0,
            generation: None,
            weapon_entity: 0,
            revision: 0,
            waiting: false,
            fired: 0,
            last_shot: -1.,
            loop_until: 0.,
            played: BTreeMap::new(),
            echoed: BTreeMap::new(),
            beam_until: 0.,
            beam_shown: -1.,
            attacking: false,
            bursts: vec![],
            flights: vec![],
            trip: 0.05,
            wide: false,
        }
    }
    pub fn flights(&self) -> usize {
        self.flights.len()
    }
    fn now(&self) -> f64 {
        self.host.clock.now
    }
    fn server(&self) -> f64 {
        self.now() + self.host.clock.ahead
    }
    fn owner(&self) -> u16 {
        own_slot(&self.host.parser) as u16 + 1
    }
    fn number(&self, n: &str) -> i32 {
        brush_number((self.host.cvar)(n).as_bytes())
    }
    fn antilag(&self, n: &str) -> bool {
        match self.number(n) {
            1 => self
                .host
                .parser
                .serverinfo
                .get(b"sv_antilag".as_slice())
                .is_some_and(|s| brush_number(s) == 1),
            v => v >= 2,
        }
    }
    fn predicts(&self) -> bool {
        let p = &self.host.parser;
        self.sequence > 0
            && self.fields == 255
            && !self.waiting
            && !p.server.as_ref().is_some_and(|s| s.spectator)
            && p.intermission.is_none()
            && p.stats[0] > 0
            && self.base.flags != 255
            && self.sim.ready(self.base.weapon)
            && self.number("cl_nopred_weapon") == 0
    }
    fn weapon(&mut self, e: u16, r: &mut Reader<'_>) -> Wire<()> {
        let fresh = e != self.weapon_entity;
        let before = if fresh { State::default() } else { self.base };
        let mut s = before;
        let fields = r.u8()?;
        let mut generation = if fresh { None } else { self.generation };
        let mut reborn = false;
        if fields & 1 != 0 {
            s.impulse = r.u8()?;
            let packed = r.u8()?;
            s.weapon = usize::from(packed & 15);
            reborn = generation.is_some_and(|g| g != packed >> 4);
            generation = Some(packed >> 4);
        }
        for (i, x) in s.ammo.iter_mut().enumerate() {
            if fields & (2 << i) != 0 {
                *x = r.u8()?
            }
        }
        if fields & 32 != 0 {
            s.attack = r.f32()?;
            s.next = r.f32()?;
            s.think = r.u8()?
        }
        if fields & 64 != 0 {
            s.time = r.f32()?;
            s.frame = i32::from(r.u8()?)
        }
        if fields & 128 != 0 {
            s.flags = r.u8()?;
            r.u8()?;
        }
        if ![s.attack, s.next, s.time].into_iter().all(f32::is_finite) {
            return Err(ProtocolError::Invalid("EZCSQC: invalid weapon time"));
        }
        if s.weapon == 1 && s.frame >= 5 && (2..=4).contains(&s.think) {
            s.think += 4
        }
        if fresh {
            self.fields = 0;
            self.revision = self.revision.wrapping_add(1)
        }
        self.weapon_entity = e;
        self.generation = generation;
        self.base = s;
        self.fields |= fields;
        self.sequence = self.host.ack;
        if self.host.parser.stats[0] > 0 {
            self.waiting = false
        }
        if reborn {
            self.sim.guard = s.time + 0.05;
            self.beam_until = 0.;
            self.loop_until = 0.;
            self.last_shot = -1.
        }
        if reborn
            || fields & 32 != 0
            || s.weapon != before.weapon
            || (s.flags == 255) != (before.flags == 255)
        {
            self.revision = self.revision.wrapping_add(1)
        }
        Ok(())
    }
    pub fn packet(&mut self, ack: i32, now: f64) {
        self.host.clock.now = now;
        self.host.ack = ack;
        let c = self.commands[slot_of(ack)];
        let elapsed = now - c.sent;
        if c.q == ack && elapsed < 1. {
            self.trip = elapsed.max(self.trip + (elapsed - self.trip) * 0.05)
        }
    }
    pub fn command(&mut self, q: i32, cmd: Usercmd, msec: i32, now: f64) {
        self.commands[slot_of(q)] = Sent {
            q,
            cmd,
            seconds: msec as f32 / 1000.,
            sent: now,
        };
        self.attacking = cmd.buttons & 1 != 0
    }
    pub fn heard(&mut self, s: &Sound) -> bool {
        if s.entity != i32::from(self.owner())
            || !self.predicts()
            || !self.antilag("cl_predict_weaponsound")
        {
            return false;
        }
        if self
            .played
            .get(&s.name)
            .is_some_and(|&t| self.now() - t < self.trip + 0.35)
        {
            return true;
        }
        self.echoed.insert(s.name.clone(), self.now());
        false
    }
    fn sound(&mut self, index: u16, channel: i32) {
        if index == 0 || !self.antilag("cl_predict_weaponsound") {
            return;
        }
        let Some(name) = self.host.parser.sounds.get(usize::from(index)) else {
            return;
        };
        if self
            .echoed
            .remove(name)
            .is_some_and(|t| self.now() - t < 0.1)
        {
            return;
        }
        self.played.insert(name.clone(), self.now());
        self.host.sounds.push(Sound {
            entity: i32::from(self.owner()),
            channel,
            name: name.clone(),
            volume: 1.,
            attenuation: 1.,
            pos: self.host.input.origin,
        })
    }
    fn replay(&mut self, moves: &PendingMoves) {
        let last = moves.sequence;
        if !self.predicts() || last < self.sequence || last - self.sequence >= 62 {
            return;
        }
        self.sim.items = self.host.parser.stats[15];
        let mut s = self.base;
        let v = self.saved[slot_of(self.sequence)];
        if v.q == self.sequence
            && v.revision == self.revision
            && v.state.weapon == s.weapon
            && v.state.attack > s.attack
        {
            s.attack = v.state.attack;
            s.next = v.state.next;
            s.think = v.state.think;
            s.frame = v.state.frame;
        }
        let mut shown = s;
        let show = (last - self.number("cl_predict_buffer").clamp(0, 8))
            .clamp(self.sequence.saturating_add(1).min(last), last);
        let late = self.antilag("cl_predict_legacy");
        let trip = self.trip;
        let delay = |flies| {
            if late {
                (trip - if flies { 0.08 } else { 0.25 }).max(0.)
            } else {
                0.
            }
        };
        let mut open = true;
        for q in (self.sequence..last).map(|q| q + 1) {
            let c = self.commands[slot_of(q)];
            if c.q != q {
                break;
            }
            let now = open && q > self.fired && q <= show;
            let mut effects = Vec::new();
            self.sim.run(&mut s, c.cmd, c.seconds, true, |a, time| {
                if now {
                    effects.push((a, time))
                }
            });
            for (a, time) in effects {
                if c.sent + delay(a.has(PROJECTILE)) > self.now() {
                    open = false
                } else {
                    self.play(a, time, c, moves)
                }
            }
            if now && open {
                self.fired = q
            }
            if q <= show {
                let flies = self.sim.rules[s.weapon]
                    .steps
                    .iter()
                    .any(|a| a.has(PROJECTILE));
                if c.sent + delay(flies) <= self.now() {
                    shown = s
                }
            }
            self.saved[slot_of(q)] = Saved {
                q,
                revision: self.revision,
                state: s,
            }
        }
        if self.antilag("cl_predict_projectiles") || self.antilag("cl_predict_weaponsound") {
            self.host.view.weapon_model = i32::from(self.sim.rules[shown.weapon].model);
            self.host.view.weapon_frame = shown.frame
        }
    }

    fn play(&mut self, a: Step, time: f32, c: Sent, moves: &PendingMoves) {
        if (time - self.last_shot).abs() < 0.05 {
            return;
        }
        self.last_shot = time;
        if self.number("cl_predict_debug") != 0 {
            eprintln!(
                "ezcsqc {:.3}: shot of command {} of {}, answered {}, flags {:x}",
                self.now(),
                c.q,
                moves.sequence,
                self.sequence,
                a.flags
            )
        }
        if self.loop_until > time + 1. {
            self.loop_until = 0.
        }
        let loops = time < self.loop_until;
        if a.has(SOUND) && !(a.has(LOOP) && loops) {
            self.sound(a.sound, if a.has(AUTO) { 0 } else { 1 });
            let hum = a.has(BEAM) && !a.has(LOOP);
            if a.has(SOUND2) && !(hum && loops) {
                self.sound(a.sound2, 1)
            }
            if a.has(LOOP) || a.has(SOUND2) && hum && !loops {
                self.loop_until = time + 0.6
            }
        }
        let ago = (moves.ms + (moves.sequence - c.q).wrapping_mul(moves.msec) as f32) / 1000.;
        let from = add(self.host.input.origin, self.host.input.velocity, -ago);
        let [fw, rt, up] = angle_vectors(c.cmd.angles);
        if a.has(BEAM)
            && self.number("cl_predict_beam") != 0
            && let Some(world) = &self.host.world
            && world.point_contents(&from) > -3
        {
            let mut start = from;
            start[2] += 16.;
            let t = world.trace_line(&self.host.solids.ents, &start, &add(start, fw, 600.));
            let now = self.now();
            self.host.parser.add_beam(Beam {
                entity: i32::from(self.owner()),
                kind: 2,
                start,
                end: t.endpos,
                end_time: now + 0.2,
            });
            self.beam_shown = now;
            self.beam_until = now + (self.trip + 0.25).max(0.35);
        }
        if !a.has(PROJECTILE) || !self.antilag("cl_predict_projectiles") {
            return;
        }
        let mut f = Flight {
            model: a.model,
            owner: self.owner(),
            ..Default::default()
        };
        let now = self.now();
        if let Some(o) = self.flights.iter_mut().find(|o| {
            o.number != 0
                && !o.matched
                && o.owner == f.owner
                && o.model == f.model
                && now - o.born < 0.15
        }) {
            o.matched = true;
            return;
        }
        self.kind(&mut f);
        for k in 0..3 {
            f.org[k] = from[k]
                + rt[k] * a.offset[0]
                + fw[k] * a.offset[1]
                + if k == 2 { a.offset[2] } else { 0. };
            f.vel[k] = rt[k] * a.velocity[0] + fw[k] * a.velocity[1] + up[k] * a.velocity[2];
        }
        let [x, y, z] = f.vel;
        f.angles = [z.atan2(x.hypot(y)) * 57.29578, y.atan2(x) * 57.29578, 0.];
        f.key = self.key();
        f.time = self.server();
        f.born = now;
        f.until = now + (self.trip + 0.03).max(0.05);
        if f.grenade {
            self.bounce(&mut f, HEAD)
        } else {
            if let Some(hit) = self.blocked(f.org, add(f.org, f.vel, HEAD + NEAR)) {
                self.burst(&mut f, hit);
                f.ended = true
            }
            f.time -= f64::from(HEAD)
        }
        self.flights.push(f)
    }
    fn kind(&mut self, f: &mut Flight) {
        let name = self.host.name(i32::from(f.model)).to_vec();
        let flags = if f.model == 0 {
            0
        } else {
            self.host.model(&name).map_or(0, |m| m.flags)
        };
        f.rocket = flags & 1 != 0;
        f.grenade = flags & 2 != 0;
    }
    fn key(&mut self) -> i32 {
        let k = self.host.next;
        self.host.next = k.wrapping_add(1);
        k
    }
    fn flight(&mut self, e: u16, r: &mut Reader<'_>) -> Wire<()> {
        let index = self.flights.iter().position(|f| f.number == e);
        let old = index.map(|i| self.flights[i]).unwrap_or_default();
        let mut f = old;
        let fields = r.u8()?;
        let wide = self.wide;
        let place = |r: &mut Reader<'_>| -> Wire<Vec3> {
            Ok([r.coord(wide)?, r.coord(wide)?, r.coord(wide)?])
        };
        if fields & 1 != 0 {
            f.org = place(r)?;
            f.vel = place(r)?;
            f.time = f64::from(r.f32()?);
        }
        if fields & 2 != 0 {
            f.model = r.u16()?;
            r.u16()?;
            self.kind(&mut f)
        }
        if fields & 4 != 0 {
            for x in &mut f.angles {
                *x = r.angle(self.wide)?
            }
        }
        if fields & 8 != 0 {
            f.owner = r.u16()?
        }
        if fields & 16 != 0 {
            place(r)?;
        }
        if !f.time.is_finite()
            || !f
                .org
                .into_iter()
                .chain(f.vel)
                .chain(f.angles)
                .all(f32::is_finite)
        {
            return Err(ProtocolError::Invalid("EZCSQC: invalid projectile"));
        }
        if fields & 1 != 0 {
            if self.host.parser.stats[17] <= 0 {
                self.host.clock.ahead = f.time - self.now()
            }
            f.resting = f.grenade && length(f.vel) < 1.;
            f.ground = 0
        }
        if let Some(i) = index {
            if fields & 1 != 0 {
                if f.grenade {
                    f.angles = old.angles;
                    let dt = old.time - f.time;
                    if dt > 0. {
                        self.bounce(&mut f, dt.min(0.5) as f32)
                    }
                    f.time = f.time.max(old.time)
                }
                let (was, is) = if f.grenade {
                    (old.org, f.org)
                } else {
                    (old.at(self.server()), f.at(self.server()))
                };
                f.error = add(add(f.error, was, 1.), is, -1.);
                if old.ground != 0 || length(f.error) > 64. {
                    f.error = [0.; 3]
                }
            }
            self.flights[i] = f;
        } else if self.flights.len() < 512 {
            f.number = e;
            f.key = self.key();
            f.born = self.now();
            if !self.adopt(&mut f)
                && !f.grenade
                && self.blocked(f.org, f.at(self.server())).is_some()
            {
                f.ended = true
            }
            self.flights.push(f)
        }
        Ok(())
    }
    fn adopt(&mut self, f: &mut Flight) -> bool {
        if f.owner != self.owner() {
            return false;
        }
        let dt = (self.server() - f.time).clamp(0., 0.5) as f32;
        let mut now = add(f.org, f.vel, dt);
        if f.grenade {
            now[2] -= 0.5 * movevars(&self.host.parser).gravity * dt * dt
        }
        let mut best = None;
        let mut nearest = if f.grenade { 128. } else { 256. };
        for (i, o) in self.flights.iter().enumerate() {
            if o.number != 0 || o.model != f.model {
                continue;
            }
            let gap = add(
                now,
                if o.grenade {
                    o.org
                } else {
                    o.at(self.server())
                },
                -1.,
            );
            let far = length(gap);
            if !f.grenade {
                let speed = length(o.vel);
                if speed <= 1. || length(add(o.vel, f.vel, -1.)) > 32f32.max(speed * 0.05) {
                    continue;
                }
                let along = dot(&gap, &o.vel) / speed;
                if far * far - along * along > 64. {
                    continue;
                }
            }
            if far < nearest {
                nearest = far;
                best = Some(i)
            }
        }
        let Some(i) = best else { return false };
        let o = self.flights.remove(i);
        if self.number("cl_predict_debug") != 0 {
            eprintln!(
                "ezcsqc {:.3}: projectile {} is ours of {:.0} ms ago, {:.1} units away",
                self.now(),
                f.number,
                (self.now() - o.born) * 1000.,
                nearest
            )
        }
        f.matched = true;
        f.burst = o.burst;
        if o.ended {
            let speed = dot(&f.vel, &f.vel);
            let reach = if speed > 1. {
                dt.max(dot(&add(o.at(self.server()), f.org, -1.), &f.vel) / speed)
            } else {
                dt
            };
            f.ended = self
                .blocked(f.org, add(f.org, f.vel, reach + NEAR))
                .is_some();
        } else {
            f.key = o.key;
            f.drawn = o.drawn;
            f.shown = o.shown;
            if f.grenade {
                f.angles = o.angles
            }
            if o.drawn {
                f.error = add(o.shown, now, -1.)
            }
        }
        true
    }
    fn blocked(&self, a: Vec3, b: Vec3) -> Option<Vec3> {
        if self.host.solids.ents.is_empty() {
            return None;
        }
        let t = self
            .host
            .world
            .as_ref()?
            .trace_line(&self.host.solids.ents, &a, &b);
        (t.fraction < 1. || t.startsolid || t.allsolid).then_some(t.endpos)
    }
    fn bounce(&self, f: &mut Flight, dt: f32) {
        if f.resting || dt <= 0. {
            return;
        }
        let gravity = movevars(&self.host.parser).gravity;
        f.vel[2] -= 0.5 * dt * gravity;
        f.angles = f.angles.map(|a| (a + 300. * dt) % 360.);
        let mut left = dt;
        let solids = &self.host.solids;
        for _ in 0..5 {
            if left <= 0. {
                break;
            }
            let to = add(f.org, f.vel, left);
            let Some(w) = self.host.world.as_ref().filter(|_| !solids.ents.is_empty()) else {
                f.org = to;
                break;
            };
            let t = w.trace_line(&solids.ents, &f.org, &to);
            if t.startsolid || t.allsolid {
                return;
            }
            f.org = t.endpos;
            if t.fraction >= 1. {
                break;
            }
            left *= 1. - t.fraction;
            let n = t.normal;
            f.vel = add(f.vel, n, -1.5 * dot(&f.vel, &n));
            if n[2] > 0.7 && dot(&f.vel, &n).abs() < 60. * gravity / 800. {
                f.resting = true;
                f.vel = [0.; 3];
                if let Some(i) = t.ent.filter(|&i| i > 0 && i < solids.numbers.len()) {
                    f.ground = solids.numbers[i];
                    f.ground_origin = solids.ents[i].origin
                }
                return;
            }
        }
        f.vel[2] -= 0.5 * dt * gravity
    }
    fn ride(&self, f: &mut Flight) {
        let Some(world) = self.host.world.as_ref().filter(|_| f.resting) else {
            return;
        };
        let solids = &self.host.solids;
        if f.ground != 0 {
            let Some(i) = solids.numbers.iter().position(|&n| n == f.ground) else {
                f.ground = 0;
                f.resting = false;
                return;
            };
            let o = solids.ents[i].origin;
            for (k, x) in o.iter().enumerate() {
                f.org[k] += x - f.ground_origin[k]
            }
            f.ground_origin = o;
            return;
        }
        let mut from = f.org;
        let mut to = f.org;
        from[2] += 0.125;
        to[2] -= 1.;
        let t = world.trace_line(&solids.ents, &from, &to);
        if let Some(i) = t
            .ent
            .filter(|&i| i > 0 && i < solids.numbers.len() && t.normal[2] > 0.7)
        {
            f.ground = solids.numbers[i];
            f.ground_origin = solids.ents[i].origin
        } else if t.fraction == 1. {
            f.resting = false
        }
    }
    fn burst(&mut self, f: &mut Flight, hit: Vec3) {
        if !f.rocket
            || f.burst
            || f.owner != self.owner()
            || self.number("cl_predict_explosions") == 0
        {
            return;
        }
        let pos = add(hit, f.vel, -8. / length(f.vel).max(1.));
        let time = self.now();
        self.host.parser.add_effect(TempEvent {
            kind: 3,
            count: 1,
            pos,
            time,
        });
        self.bursts.push((pos, time));
        f.burst = true;
    }
    fn fly(&mut self, dt: f32) {
        let now = self.now();
        self.flights.retain(|f| f.number != 0 || now < f.until);
        let time = self.server();
        for i in 0..self.flights.len() {
            let mut f = self.flights[i];
            if f.ended {
                continue;
            }
            if f.grenade {
                self.ride(&mut f);
                let mut left = (time - f.time).min(0.5);
                while left > 0. {
                    self.bounce(&mut f, left.min(0.05) as f32);
                    left -= 0.05
                }
                f.time = f.time.max(time)
            }
            f.error = f.error.map(|e| e * (-dt / 0.06).exp());
            let pos = add(if f.grenade { f.org } else { f.at(time) }, f.error, 1.);
            if !f.grenade
                && let Some(hit) =
                    self.blocked(if f.drawn { f.shown } else { f.org }, add(pos, f.vel, NEAR))
            {
                self.burst(&mut f, hit);
                f.ended = true;
            } else {
                f.shown = pos;
                f.drawn = true;
                if f.model > 0
                    && let Some(name) = self.host.parser.models.get(usize::from(f.model))
                {
                    self.host.view.entities.push(SceneEntity {
                        model: String::from_utf8_lossy(name).as_ref().into(),
                        number: f.key as usize,
                        origin: pos,
                        angles: f.angles,
                        ..Default::default()
                    })
                }
            }
            self.flights[i] = f;
        }
    }
    pub fn frame(&mut self, input: Frame, motion: &Motion, moves: &PendingMoves) -> &View {
        let h = &mut self.host;
        h.view = View {
            drawn: true,
            engine_entities: true,
            engine_weapon: true,
            ..Default::default()
        };
        h.input = input;
        let now = motion.now();
        h.clock.update(h.parser.stats[17], now);
        let dt = (now - h.clock.last).clamp(0., 0.1) as f32;
        h.clock.last = now;
        if h.solids_at != Some(h.parser.incoming_sequence) {
            h.solids_at = Some(h.parser.incoming_sequence);
            h.solids = Solids::of(&h.parser)
        }
        if h.parser.stats[0] <= 0 {
            self.waiting = true
        }
        let trip = self.trip;
        self.bursts.retain(|&(_, t)| now - t <= trip + 1.);
        if !h.parser.paused {
            self.replay(moves);
            self.fly(dt)
        }
        &self.host.view
    }
}
impl GameStream for EzPredictor {
    fn set_float_coords(&mut self, wide: bool) {
        self.wide = wide
    }
    fn setup(&mut self, r: &mut Reader<'_>) -> Wire<()> {
        if r.u8()? != 1 {
            return Err(ProtocolError::Invalid("EZCSQC: setup version"));
        }
        for _ in 0..r.u8()? {
            if r.u8()? != 4 {
                return Err(ProtocolError::Invalid("EZCSQC: bad setup"));
            }
            self.sim.read(r)?
        }
        self.ready = true;
        Ok(())
    }
    fn event(&mut self, _: &mut Reader<'_>) -> Wire<bool> {
        Ok(false)
    }
    fn update_entity(&mut self, e: u16, r: &mut Reader<'_>) -> Wire<bool> {
        match r.u8()? {
            1 => self.weapon(e, r)?,
            2 => self.flight(e, r)?,
            4 => self.sim.read(r)?,
            _ => return Err(ProtocolError::Invalid("EZCSQC: entity type")),
        }
        Ok(true)
    }
    fn remove_entity(&mut self, e: u16) {
        if e == self.weapon_entity {
            self.weapon_entity = 0;
            self.fields = 0
        }
        self.flights.retain(|f| f.number != e)
    }
    fn own_beam(&mut self, b: &Temporary) -> bool {
        matches!(b,Temporary::Beam{entity,..} if *entity==i32::from(self.owner()))
            && self.now() <= self.beam_until
            && self.predicts()
            && (!self.attacking || self.now() < self.beam_shown + 0.1)
    }
    fn exploded(&mut self, pos: Vec3) -> bool {
        let now = self.now();
        self.bursts.retain(|&(_, t)| now - t <= self.trip + 1.);
        if let Some(i) = self
            .bursts
            .iter()
            .position(|&(p, _)| length(add(p, pos, -1.)) < 48.)
        {
            self.bursts.remove(i);
            true
        } else {
            false
        }
    }
}
