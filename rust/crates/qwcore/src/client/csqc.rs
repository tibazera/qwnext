//! Game side of a live connection. The parser and host share one snapshot during callbacks.
use super::{
    motion::{Motion, Stairs, add_players},
    number::real_of,
    prediction::{PendingMoves, Solids, movevars, player_current, slot_of},
    scene::{RD_MAX_EDICTS, SceneEntity, SceneLight},
};
use crate::{
    csqc::{Context, Module, RETURN as R, Vm, VmError, arg},
    fs::Vfs,
    proto::{
        effects::{Beam, TempEvent},
        protocol::{MVD_LAG_TELEPORT, Usercmd},
        svc::Parser,
    },
    world::{
        collision::{Collision, Physent, Trace, Vec3, dot},
        pmove::{PmType, PmoveCmd, PmoveState, player_move},
    },
};
use std::{array::from_fn, collections::BTreeMap};

type Result<T> = std::result::Result<T, VmError>;
pub type CsqcHost = Module<Host>;
type Machine = Vm<Host>;

#[derive(Clone, Copy, Default)]
pub struct Frame {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub onground: bool,
    pub track: Option<usize>,
    pub width: i32,
    pub height: i32,
    pub menu: bool,
}
#[derive(Default)]
pub struct View {
    pub drawn: bool,
    pub engine_entities: bool,
    pub engine_weapon: bool,
    pub moved: bool,
    pub turned: bool,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub entities: Vec<SceneEntity>,
    pub weapons: Vec<SceneEntity>,
    pub lights: Vec<SceneLight>,
    pub trails: Vec<Trail>,
    pub weapon_model: i32,
    pub weapon_frame: i32,
    pub screen: Vec<Draw>,
}
pub struct Trail {
    pub key: i32,
    pub flags: u32,
    pub from: Vec3,
    pub to: Vec3,
}
pub enum Ink {
    Character(i32),
    Text(Vec<u8>),
    Picture(Vec<u8>),
    Fill,
}
pub struct Draw {
    pub ink: Ink,
    pub pos: Vec3,
    pub size: Vec3,
    pub color: Vec3,
    pub alpha: f32,
    pub flags: i32,
}
#[derive(Debug, Default)]
pub struct Sound {
    pub entity: i32,
    pub channel: i32,
    pub name: Vec<u8>,
    pub volume: f32,
    pub attenuation: f32,
    pub pos: Vec3,
}

#[derive(Default, Clone, Copy)]
struct Command {
    sequence: i32,
    cmd: Usercmd,
    ms: f32,
}
#[derive(Default, Clone, Copy)]
struct Model {
    mins: Vec3,
    maxs: Vec3,
    flags: i32,
    found: bool,
}
#[derive(Default)]
pub(super) struct Clock {
    pub now: f64,
    stamp: i32,
    pub ahead: f64,
    pub last: f64,
}
impl Clock {
    pub fn update(&mut self, stamp: i32, now: f64) {
        self.now = now;
        if stamp != self.stamp {
            self.stamp = stamp;
            let ahead = f64::from(stamp) * 0.001 - now;
            self.ahead = if (ahead - self.ahead).abs() > 0.1 {
                ahead
            } else {
                self.ahead + (ahead - self.ahead) * 0.1
            };
        }
    }
}
pub(super) fn flags(data: &[u8]) -> i32 {
    if data.len() >= 84 && data.starts_with(b"IDPO") {
        i32::from_le_bytes([data[76], data[77], data[78], data[79]])
    } else {
        0
    }
}
pub type Cvar = Box<dyn Fn(&str) -> String>;
pub struct Host {
    pub parser: Box<Parser>,
    pub files: Vfs,
    pub world: Option<Collision>,
    pub cvar: Cvar,
    pub view: View,
    pub sounds: Vec<Sound>,
    pub prints: Vec<Vec<u8>>,
    input: Frame,
    motion: Option<Motion>,
    in_frame: bool,
    commands: [Command; 64],
    held: Command,
    ack: i32,
    clock: Clock,
    began: Option<f64>,
    cvars_at: f64,
    own: Vec<Vec<u8>>,
    models: BTreeMap<Vec<u8>, Model>,
    particles: Vec<Vec<u8>>,
    flights: BTreeMap<i32, (i32, Vec3)>,
    next: i32,
    solids: Solids,
    solids_at: Option<i32>,
    stairs: Stairs,
    ride: (i32, f32),
    dt: f32,
    climbed: bool,
}
impl Host {
    pub fn new(parser: Box<Parser>, files: Vfs, world: Option<Collision>, cvar: Cvar) -> Self {
        Self {
            parser,
            files,
            world,
            cvar,
            view: View::default(),
            sounds: vec![],
            prints: vec![],
            input: Frame::default(),
            motion: None,
            in_frame: false,
            commands: [Command::default(); 64],
            held: Command::default(),
            ack: 0,
            clock: Clock::default(),
            began: None,
            cvars_at: 0.,
            own: vec![vec![]],
            models: BTreeMap::new(),
            particles: vec![vec![]],
            flights: BTreeMap::new(),
            next: 1 << 24,
            solids: Solids {
                ents: vec![],
                numbers: vec![],
            },
            solids_at: None,
            stairs: Stairs::default(),
            ride: (0, 0.),
            dt: 0.,
            climbed: false,
        }
    }
    fn reset(&mut self) {
        self.view = View {
            origin: self.input.origin,
            velocity: self.input.velocity,
            angles: self.input.angles,
            ..View::default()
        };
    }
    fn publish(&mut self, m: &mut Machine, now: f64) -> Result<()> {
        let p = &self.parser;
        let began = *self.began.get_or_insert_with(|| {
            self.clock.last = now;
            now
        });
        self.clock.update(p.stats[17], now);
        let server = f64::from(self.clock.stamp) * 0.001;
        let player = p.server.as_ref().map_or(0, |s| s.player);
        let local = self.input.track.map_or_else(
            || {
                if p.server.as_ref().is_some_and(|s| s.spectator) {
                    0.
                } else {
                    f32::from(player) + 1.
                }
            },
            |i| i as f32 + 1.,
        );
        for (name, x) in [
            (
                "time",
                if p.paused {
                    server
                } else {
                    now + self.clock.ahead
                } as f32,
            ),
            ("servertime", server as f32),
            ("cltime", (now - began) as f32),
            ("gamespeed", f32::from(!p.paused)),
            ("intermission", f32::from(p.intermission.is_some())),
            ("maxclients", 32.),
            ("player_localnum", f32::from(player)),
            ("player_localentnum", local),
            ("clientcommandframe", self.held.sequence as f32),
            ("servercommandframe", self.ack as f32),
            ("pmove_onground", f32::from(self.input.onground)),
        ] {
            m.put(name, x)?
        }
        m.vector("view_angles", self.input.angles)?;
        m.vector("pmove_org", self.input.origin)?;
        m.vector("pmove_vel", self.input.velocity)
    }
    fn cvars(&mut self, m: &mut Machine) -> Result<()> {
        self.cvars_at = self.clock.now + 0.25;
        let values: Vec<_> = m
            .globals_with_prefix(b"autocvar_")
            .map(|(name, at)| (at, (self.cvar)(&String::from_utf8_lossy(&name[9..]))))
            .collect();
        for (at, value) in values {
            if value.is_empty() {
                continue;
            }
            match m.global_type(at) {
                b'f' => m.set_f(at, real_of(&value))?,
                b's' if m.s(at)? != value.as_bytes() => m.set_s(at, value.into_bytes())?,
                _ => {}
            }
        }
        Ok(())
    }
    fn input_state(&self, m: &mut Machine, q: i32) -> Result<bool> {
        if q <= 0 || self.parser.paused && q >= self.ack {
            return Ok(false);
        }
        let c = if q == self.held.sequence {
            self.held
        } else {
            self.commands[slot_of(q)]
        };
        if c.sequence != q {
            return Ok(false);
        }
        m.put("input_sequence", q as f32)?;
        m.put("input_timelength", c.ms / 1000.)?;
        m.vector("input_angles", c.cmd.angles)?;
        m.vector(
            "input_movevalues",
            [c.cmd.forward, c.cmd.side, c.cmd.up].map(f32::from),
        )?;
        m.put("input_buttons", f32::from(c.cmd.buttons))?;
        m.put("input_impulse", f32::from(c.cmd.impulse))?;
        Ok(true)
    }
}
/// What a module divided by nothing counts as nothing: one bad number of its own must not end it.
fn finite(x: f32) -> f32 {
    if x.is_finite() { x } else { 0. }
}
fn checked(v: Vec3) -> Vec3 {
    v.map(finite)
}
fn whole(x: f32) -> i32 {
    if x.abs() < 2e9 { x as i32 } else { 0 }
}
impl Machine {
    fn put(&mut self, name: &str, x: f32) -> Result<()> {
        let at = self.global(name.as_bytes());
        if at >= 0 {
            self.set_f(at, finite(x))?
        }
        Ok(())
    }
    fn vector(&mut self, name: &str, v: Vec3) -> Result<()> {
        let at = self.global(name.as_bytes());
        if at >= 0 {
            self.set_v(at, checked(v))?
        }
        Ok(())
    }
    fn num(&self, n: u8) -> Result<f32> {
        Ok(finite(self.f(arg(n))?))
    }
    fn vec_arg(&self, n: u8) -> Result<Vec3> {
        Ok(checked(self.v(arg(n))?))
    }
    fn field_vec(&self, e: i32, name: &str) -> Result<Vec3> {
        Ok(checked(self.ev(e, self.field(name.as_bytes()))?))
    }
    fn field_int(&self, e: i32, name: &str) -> Result<i32> {
        Ok(whole(finite(self.ef(e, self.field(name.as_bytes()))?)))
    }
    fn link(&mut self, e: i32) -> Result<()> {
        let o = self.field_vec(e, "origin")?;
        let lo = self.field_vec(e, "mins")?;
        let hi = self.field_vec(e, "maxs")?;
        self.set_ev(
            e,
            self.field(b"absmin"),
            checked(from_fn(|k| o[k] + lo[k] - 1.)),
        )?;
        self.set_ev(
            e,
            self.field(b"absmax"),
            checked(from_fn(|k| o[k] + hi[k] + 1.)),
        )
    }
    fn size(&mut self, e: i32, lo: Vec3, hi: Vec3) -> Result<()> {
        self.set_ev(e, self.field(b"mins"), lo)?;
        self.set_ev(e, self.field(b"maxs"), hi)?;
        self.set_ev(e, self.field(b"size"), checked(from_fn(|k| hi[k] - lo[k])))?;
        self.link(e)
    }
}

impl CsqcHost {
    pub fn bind(file: &[u8], host: Host) -> Result<Self> {
        let mut module = Self::new(file, host)?;
        module.vm.builtin(301, add_entities)?;
        for n in [
            2, 3, 4, 8, 16, 19, 20, 41, 45, 90, 177, 200, 300, 302, 303, 304, 305, 309, 330, 331,
            332, 333, 334, 335, 336, 339, 345, 347, 348, 349, 354, 421, 426, 428, 429, 430, 448,
            454, 455, 456, 457, 483, 504, 640,
        ] {
            module.vm.builtin(n, builtin)?;
        }
        module.vm.named_builtin(b"getplayerkeyfloat", builtin)?;

        Ok(module)
    }
    pub fn load(file: &[u8], host: Host) -> Result<Self> {
        let mut module = Self::bind(file, host)?;
        module.initialize()?;
        Ok(module)
    }
    pub fn initialize(&mut self) -> Result<()> {
        self.host.publish(&mut self.vm, self.host.parser.now)?;
        self.host.cvars(&mut self.vm)?;
        if !self.start()
            && let Some(e) = self.error()
        {
            return Err(VmError(e.0.clone()));
        }
        Ok(())
    }
    pub fn packet(&mut self, ack: i32, now: f64) {
        self.host.ack = ack;
        if self.error().is_none()
            && let Err(e) = self.host.publish(&mut self.vm, now)
        {
            self.fail(e);
        }
    }
    pub fn resent(&mut self, q: i32, cmd: Usercmd) {
        let c = &mut self.host.commands[slot_of(q)];
        if c.sequence == q {
            c.cmd = cmd
        }
    }
    pub fn command(&mut self, q: i32, c: &mut Usercmd, msec: i32, now: f64) {
        if self.error().is_some() {
            return;
        }
        self.host.held = Command {
            sequence: q,
            cmd: *c,
            ms: msec as f32,
        };
        match self.edit(*c, msec, now) {
            Ok(cmd) => *c = cmd,
            Err(e) => {
                self.fail(e);
                return;
            }
        }
        self.host.commands[slot_of(q)] = Command {
            sequence: q,
            cmd: *c,
            ms: if c.msec >= 0 { c.msec } else { msec } as f32,
        };
        self.host.held = Command {
            sequence: q.wrapping_add(1),
            cmd: Usercmd {
                impulse: 0,
                msec: -1,
                ..*c
            },
            ms: 0.,
        };
    }
    fn edit(&mut self, mut c: Usercmd, ms: i32, now: f64) -> Result<Usercmd> {
        self.host.publish(&mut self.vm, now)?;
        let f = self.vm.function(b"CSQC_Input_Frame");
        if f != 0
            && self
                .host
                .input_state(&mut self.vm, self.host.held.sequence)?
            && self.run(f, 0)
        {
            let m = &self.vm;
            let at = m.global(b"input_timelength");
            if at >= 0 && finite(m.f(at)?) != ms as f32 / 1000. {
                c.msec = whole(finite(m.f(at)? * 1000.)).clamp(0, 255)
            }
            let at = m.global(b"input_angles");
            if at >= 0 {
                c.angles = checked(m.v(at)?).map(|a| {
                    (whole((a * (65536. / 360.)).round()) & 65535) as f32 * (360. / 65536.)
                });
            }
            let at = m.global(b"input_movevalues");
            if at >= 0 {
                [c.forward, c.side, c.up] =
                    checked(m.v(at)?).map(|x| whole(x).clamp(-32768, 32767) as i16);
            }
            for (name, v) in [
                ("input_buttons", &mut c.buttons),
                ("input_impulse", &mut c.impulse),
            ] {
                let at = m.global(name.as_bytes());
                if at >= 0 {
                    *v = whole(finite(m.f(at)?)).clamp(0, 255) as u8
                }
            }
        }
        Ok(c)
    }
    pub fn heard(&mut self, s: &Sound) -> bool {
        let f = self.vm.function(b"CSQC_Event_Sound");
        if f == 0 || self.error().is_some() {
            return false;
        }
        let e = self.entity_of(s.entity as u16);
        let m = &mut self.vm;
        let args = (|| {
            let at = m.global(b"self");
            if at >= 0 {
                m.set_i(at, e)?
            }
            m.set_f(arg(0), s.entity as f32)?;
            m.set_f(arg(1), s.channel as f32)?;
            m.set_s(arg(2), s.name.clone())?;
            m.set_f(arg(3), s.volume)?;
            m.set_f(arg(4), s.attenuation)?;
            m.set_v(arg(5), s.pos)?;
            m.set_f(arg(6), 100.)?;
            m.set_f(arg(7), 0.)
        })();
        if let Err(e) = args {
            return self.fail(e);
        }
        self.run(f, 8) && self.vm.f(R).is_ok_and(|x| x != 0.)
    }
    pub fn frame(&mut self, input: Frame, motion: &Motion, moves: &PendingMoves) -> &View {
        if self.error().is_none()
            && let Err(e) = self.update(input, motion, moves)
        {
            self.fail(e);
        }
        if self.error().is_some() {
            self.host.view = View::default()
        }
        &self.host.view
    }
    fn update(&mut self, input: Frame, motion: &Motion, moves: &PendingMoves) -> Result<()> {
        let h = &mut self.host;
        let now = motion.now();
        h.input = input;
        h.motion = Some(motion.clone());
        h.held = Command {
            sequence: moves.sequence.wrapping_add(1),
            cmd: moves.held,
            ms: moves.ms,
        };
        h.dt = (now - h.clock.last).clamp(0., 0.1) as f32;
        self.vm
            .put("frametime", if h.parser.paused { 0. } else { h.dt })?;
        h.publish(&mut self.vm, now)?;
        if now >= h.cvars_at {
            h.cvars(&mut self.vm)?
        }
        h.clock.last = now;
        h.climbed = false;
        let news = h
            .parser
            .incoming_sequence
            .wrapping_mul(64)
            .wrapping_add(moves.sequence & 63);
        if h.solids_at != Some(news) {
            h.solids_at = Some(news);
            h.solids = Solids::of(&h.parser);
            add_players(&mut h.solids, &h.parser, motion);
        }
        h.reset();
        let f = self.vm.function(b"CSQC_UpdateView");
        if f == 0 {
            return Ok(());
        }
        self.vm.set_f(arg(0), input.width as f32)?;
        self.vm.set_f(arg(1), input.height as f32)?;
        self.vm.set_f(arg(2), f32::from(!input.menu))?;
        h.in_frame = true;
        let done = self.run(f, 3);
        let h = &mut self.host;
        h.in_frame = false;
        if done {
            if !h.view.moved {
                h.stairs = Stairs::default();
                h.stairs.step(h.view.origin[2], false, 0.);
                h.ride = (0, 0.);
            } else if !h.climbed {
                h.climb(&self.vm)?
            }
        }
        Ok(())
    }
    pub fn lifts(&self) -> Result<Vec<Physent>> {
        let mut ents = Vec::new();
        if self.error().is_none() {
            self.host.brushes(&self.vm, &mut ents, 0)?;
        }
        Ok(ents)
    }
}

impl Host {
    fn name(&self, i: i32) -> &[u8] {
        let list = if i < 0 {
            &self.own
        } else {
            &self.parser.models
        };
        list.get(i.unsigned_abs() as usize)
            .map_or(&[], Vec::as_slice)
    }
    fn model(&mut self, name: &[u8]) -> Result<Model> {
        if let Some(model) = self.models.get(name) {
            return Ok(*model);
        }
        if self.models.len() >= 4096 || name.len() > 4096 {
            return Err(VmError("csqc: model cache limit".into()));
        }
        let mut model = Model::default();
        if let Some(digits) = name.strip_prefix(b"*") {
            if let Some((lo, hi)) = self
                .world
                .as_ref()
                .and_then(|w| w.bounds(brush_number(digits) as usize))
            {
                model.mins = lo.map(|x| x - 1.);
                model.maxs = hi.map(|x| x + 1.);
                model.found = true;
            }
        } else if !name.is_empty()
            && let Some(bytes) = self.files.read(&String::from_utf8_lossy(name), true, 0)
        {
            model = Model {
                mins: [-16.; 3],
                maxs: [16.; 3],
                flags: flags(&bytes),
                found: true,
            }
        }
        self.models.insert(name.to_vec(), model);
        Ok(model)
    }
    fn index(&mut self, name: &[u8]) -> Result<i32> {
        if name.is_empty() {
            return Ok(0);
        }
        if let Some(i) = self.parser.models.iter().position(|n| n == name) {
            return Ok(i as i32);
        }
        if let Some(i) = self.own.iter().position(|n| n == name) {
            return Ok(-(i as i32));
        }
        if self.own.len() >= 1024 || !self.model(name)?.found {
            return Ok(0);
        }
        self.own.push(name.to_vec());
        Ok(1 - self.own.len() as i32)
    }
    fn brush(&self, m: &Machine, e: i32) -> Result<i32> {
        if !m.alive(e) || m.field_int(e, "solid")? != 4 {
            return Ok(0);
        }
        Ok(self
            .name(m.field_int(e, "modelindex")?)
            .strip_prefix(b"*")
            .map_or(0, brush_number))
    }
    fn brushes(&self, m: &Machine, ents: &mut Vec<Physent>, skip: i32) -> Result<Vec<i32>> {
        let mut of = vec![0; ents.len()];
        let owner = m.field(b"owner");
        for n in 1..m.edict_count() {
            if n == skip {
                continue;
            }
            let model = self.brush(m, n)?;
            if model == 0 || skip != 0 && (m.ei(n, owner)? == skip || m.ei(skip, owner)? == n) {
                continue;
            }
            ents.push(Physent {
                model,
                origin: m.field_vec(n, "origin")?,
                ..Default::default()
            });
            of.push(n)
        }
        Ok(of)
    }
    fn climb(&mut self, m: &Machine) -> Result<()> {
        let mut ents = self.solids.ents.clone();
        let of = self.brushes(m, &mut ents, 0)?;
        let o = self.view.origin;
        let ground = self.view.velocity[2] < 180. && self.input.onground && self.world.is_some();
        let ride = self
            .world
            .as_ref()
            .filter(|_| ground)
            .and_then(|w| w.trace(&ents, &o, &[o[0], o[1], o[2] - 1.]).ent)
            .and_then(|i| of.get(i))
            .copied()
            .unwrap_or(0);
        let z = if ride != 0 {
            m.field_vec(ride, "origin")?[2]
        } else {
            0.
        };
        if ride != 0 && ride == self.ride.0 {
            self.stairs.z += z - self.ride.1
        }
        self.ride = (ride, z);
        self.view.origin[2] +=
            self.stairs
                .step(o[2], ground, if self.climbed { 0. } else { self.dt });
        self.climbed = true;
        Ok(())
    }
    fn trace(&self, m: &mut Machine, boxed: bool) -> Result<()> {
        let from = m.vec_arg(0)?;
        let to = m.vec_arg(if boxed { 3 } else { 1 })?;
        let mut ents = vec![Physent::default()];
        let of = self.brushes(m, &mut ents, m.i(arg(if boxed { 5 } else { 3 }))?)?;
        let t = if let Some(w) = &self.world {
            if boxed && m.num(2)? - m.num(1)? >= 3. {
                let lo = m.vec_arg(1)?;
                let off = [lo[0] + 16., lo[1] + 16., lo[2] + 24.];
                let mut t = w.trace(
                    &ents,
                    &checked(from_fn(|k| from[k] + off[k])),
                    &checked(from_fn(|k| to[k] + off[k])),
                );
                t.endpos = from_fn(|k| t.endpos[k] - off[k]);
                t
            } else {
                w.trace_line(&ents, &from, &to)
            }
        } else {
            Trace {
                endpos: to,
                ..Default::default()
            }
        };
        let hit = t.ent.and_then(|i| of.get(i)).copied().unwrap_or(0);
        let contents = self
            .world
            .as_ref()
            .map_or(-1, |w| w.point_contents(&t.endpos));
        let end = if hit != 0 {
            1.
        } else {
            match contents {
                -2 => 1.,
                -3 => 32.,
                -4 => 16.,
                -5 => 8.,
                -6 => 2147483648.,
                _ => 0.,
            }
        };
        for (name, v) in [
            ("trace_fraction", t.fraction),
            ("trace_allsolid", f32::from(t.allsolid)),
            ("trace_startsolid", f32::from(t.startsolid)),
            ("trace_plane_dist", dot(&t.normal, &t.endpos)),
            ("trace_inopen", f32::from(contents == -1)),
            ("trace_inwater", f32::from(!matches!(contents, -1 | -2))),
            ("trace_networkentity", 0.),
            ("trace_endcontents", end),
        ] {
            m.put(name, v)?
        }
        m.vector("trace_endpos", t.endpos)?;
        m.vector("trace_plane_normal", t.normal)?;
        let at = m.global(b"trace_ent");
        if at >= 0 {
            m.set_i(at, hit)?
        }
        Ok(())
    }
    fn physics(&self, m: &mut Machine, e: i32) -> Result<()> {
        let Some(w) = &self.world else { return Ok(()) };
        if e == 0 || !m.alive(e) {
            return Ok(());
        }
        let flags = m.field_int(e, "flags")?;
        let mut s = PmoveState {
            origin: m.field_vec(e, "origin")?,
            velocity: m.field_vec(e, "velocity")?,
            onground: flags & 512 != 0,
            jump_held: m.field_int(e, "pmove_flags")? & 1 != 0,
            waterjumptime: finite(m.ef(e, m.field(b"teleport_time"))?).clamp(0., 2.),
            kind: if matches!(m.field_int(e, "movetype")?, 5 | 8) {
                PmType::Fly
            } else {
                PmType::Normal
            },
            ..Default::default()
        };
        let v = |n: &[u8]| {
            let at = m.global(n);
            if at < 0 {
                Ok([0.; 3])
            } else {
                Ok(checked(m.v(at)?))
            }
        };
        let f = |n: &[u8]| {
            let at = m.global(n);
            if at < 0 { Ok(0.) } else { Ok(finite(m.f(at)?)) }
        };
        let angles = v(b"input_angles")?;
        let [forward, side, up] = v(b"input_movevalues")?;
        let mut c = PmoveCmd {
            angles,
            forward,
            side,
            up,
            buttons: whole(f(b"input_buttons")?) as u8,
            msec: 0.,
        };
        let mut mv = movevars(&self.parser);
        let gravity = finite(m.ef(e, m.field(b"gravity"))?);
        if gravity != 0. {
            mv.entgravity = gravity
        }
        let mut ents = self.solids.ents.clone();
        self.brushes(m, &mut ents, e)?;
        let mut left = (f(b"input_timelength")? * 1000.).clamp(0., 1000.);
        while left > 0. {
            c.msec = left.min(50.);
            player_move(w, &ents, &mv, &c, &mut s);
            left -= 50.;
        }
        m.set_ev(e, m.field(b"origin"), checked(s.origin))?;
        m.set_ev(e, m.field(b"velocity"), checked(s.velocity))?;
        m.set_ev(
            e,
            m.field(b"angles"),
            [-angles[0] / 3., angles[1], angles[2]],
        )?;
        m.set_ef(
            e,
            m.field(b"flags"),
            if s.onground {
                flags | 512
            } else {
                flags & !512
            } as f32,
        )?;
        m.set_ef(e, m.field(b"teleport_time"), s.waterjumptime)?;
        m.set_ef(e, m.field(b"pmove_flags"), f32::from(s.jump_held))?;
        m.link(e)
    }
}
fn brush_number(bytes: &[u8]) -> i32 {
    super::number::integer_prefix(String::from_utf8_lossy(bytes).trim_ascii_start())
        .parse()
        .unwrap_or(0)
}
impl Host {
    fn entity(&self, n: usize, field: i32) -> Vec3 {
        let p = &self.parser;
        let one = |x: i32| [x as f32, 0., 0.];
        if field == -1 {
            return one(if p.replacement.valid {
                p.replacement.entities.len() as i32
            } else {
                2048
            });
        }
        let (mut origin, mut angles, model, skin, effects, frame) = if (1..=32).contains(&n) {
            if !player_current(p, n - 1) {
                return [0.; 3];
            }
            let s = &p.players[n - 1];
            (
                s.origin,
                s.angles,
                s.model as i32,
                s.skin,
                s.effects,
                s.frame,
            )
        } else if p.replacement.valid {
            let Some(s) = p
                .replacement
                .entities
                .get(n)
                .filter(|s| n != 0 && s.number == n)
            else {
                return [0.; 3];
            };
            (
                s.origin,
                s.angles,
                i32::from(s.model),
                s.skin,
                s.effects,
                s.frame,
            )
        } else {
            let Some(s) = p.frames[slot_of(p.valid_sequence)]
                .entities
                .iter()
                .find(|s| p.valid_sequence != 0 && s.number == n)
            else {
                return [0.; 3];
            };
            (s.origin, s.angles, s.model, s.skin, s.effects, s.frame)
        };
        if let Some(m) = &self.motion {
            let pose = if (1..=32).contains(&n) {
                m.player(n - 1, &p.players[n - 1])
            } else {
                m.entity(n, &origin, &angles)
            };
            origin = pose.origin;
            angles = pose.angles;
        }
        match field {
            0 => one(1),
            1 => origin,
            11 => one(i32::from(skin)),
            200 => one(model),
            202 => one(effects as i32),
            203 => one(i32::from(frame)),
            204 => angles,
            _ => [0.; 3],
        }
    }
    fn seen(&mut self, m: &Machine, e: i32) -> Result<()> {
        if e <= 0 || !m.alive(e) {
            return Ok(());
        }
        let name = self.name(m.field_int(e, "modelindex")?);
        if name.is_empty() {
            return Ok(());
        }
        if self.view.entities.len() + self.view.weapons.len() >= 4096 || name.len() > 4096 {
            return Err(VmError("csqc: scene limit".into()));
        }
        let se = SceneEntity {
            model: String::from_utf8_lossy(name).as_ref().into(),
            frame: m.field_int(e, "frame")?,
            skinnum: m.field_int(e, "skin")? as i16,
            origin: m.field_vec(e, "origin")?,
            angles: m.field_vec(e, "angles")?,
            ..Default::default()
        };
        if m.field_int(e, "renderflags")? & 1 != 0 {
            self.view.weapons.push(se)
        } else {
            self.view.entities.push(se)
        }
        Ok(())
    }
    fn property(&mut self, m: &mut Machine) -> Result<()> {
        let what = whole(m.num(0)?);
        let group = match what {
            11..=14 => 11,
            15..=18 => 15,
            33..=36 => 33,
            _ => 0,
        };
        let mut now = match group {
            11 => {
                let mut eye = self.view.origin;
                eye[2] += 22.;
                eye
            }
            15 => self.view.angles,
            33 => self.input.angles,
            _ if matches!(what, 4 | 204 | 205) => {
                [self.input.width as f32, self.input.height as f32, 0.]
            }
            _ => [0.; 3],
        };
        if m.argc() < 2 {
            return m.set_v(
                R,
                if group != 0 && what != group {
                    [now[(what - group - 1) as usize], 0., 0.]
                } else {
                    now
                },
            );
        }
        m.set_v(R, [1., 0., 0.])?;
        if group == 0 {
            return Ok(());
        }
        if what == group {
            now = m.vec_arg(1)?
        } else {
            now[(what - group - 1) as usize] = m.num(1)?
        }
        if group == 33 {
            self.input.angles = now;
            self.parser.set_angles = now;
            self.parser.set_angle_count = self.parser.set_angle_count.wrapping_add(1)
        } else if self.in_frame {
            if group == 11 {
                now[2] -= 22.;
                self.view.origin = now;
                self.view.moved = true
            } else {
                self.view.angles = now;
                self.view.turned = true
            }
        }
        Ok(())
    }
    fn trail(&mut self, m: &Machine) -> Result<()> {
        let Some(name) = self.particles.get(whole(m.num(0)?) as usize) else {
            return Ok(());
        };
        let flags = match name.as_slice() {
            b"TR_ROCKET" => 1,
            b"TR_GRENADE" | b"TR_ALTROCKET" => 2,
            b"TR_BLOOD" => 4,
            b"TR_WIZSPIKE" => 16,
            b"TR_SLIGHTBLOOD" => 32,
            b"TR_KNIGHTSPIKE" => 64,
            b"TR_VORESPIKE" => 128,
            _ => return Ok(()),
        };
        let from = m.vec_arg(2)?;
        let to = m.vec_arg(3)?;
        if from == to || self.view.trails.len() >= 256 {
            return Ok(());
        }
        let e = m.i(arg(1))?;
        if !(0..4096).contains(&e) {
            return Err(VmError("csqc: invalid trail entity".into()));
        }
        let key = match self.flights.get(&e) {
            Some(&(key, at))
                if (at[0] - from[0])
                    .hypot(at[1] - from[1])
                    .hypot(at[2] - from[2])
                    <= 1. =>
            {
                key
            }
            _ => {
                let k = self.next;
                self.next = k.wrapping_add(1);
                k
            }
        };
        self.flights.insert(e, (key, to));
        self.view.trails.push(Trail {
            key,
            flags,
            from,
            to,
        });
        Ok(())
    }
    fn sound(&mut self, m: &Machine, n: i32) -> Result<()> {
        if self.sounds.len() >= 256 {
            return Ok(());
        }
        let (entity, channel, name, volume, attenuation, pos) = match n {
            8 => {
                let e = m.i(arg(0))?;
                let mut o = m.field_vec(e, "origin")?;
                if self.brush(m, e)? != 0 {
                    let lo = m.field_vec(e, "mins")?;
                    let hi = m.field_vec(e, "maxs")?;
                    for k in 0..3 {
                        o[k] += (lo[k] + hi[k]) / 2.
                    }
                }
                let v = m.num(3)?;
                (
                    e,
                    whole(m.num(1)?),
                    if v < 0. { &[][..] } else { m.s(arg(2))? },
                    v,
                    m.num(4)?,
                    checked(o),
                )
            }
            483 => (0, 0, m.s(arg(1))?, m.num(2)?, m.num(3)?, m.vec_arg(0)?),
            _ => (
                -1,
                if m.argc() > 1 { whole(m.num(1)?) } else { 0 },
                m.s(arg(0))?,
                if m.argc() > 2 {
                    m.num(2)?.clamp(0., 1.)
                } else {
                    1.
                },
                0.,
                [0.; 3],
            ),
        };
        if name.len() > 4096 {
            return Err(VmError("csqc: sound name too long".into()));
        }
        self.sounds.push(Sound {
            entity: (-1000i32).wrapping_sub(entity),
            channel,
            name: name.to_vec(),
            volume,
            attenuation,
            pos,
        });
        Ok(())
    }
    fn draw(&mut self, m: &mut Machine, n: i32) -> Result<()> {
        if !self.in_frame {
            return m.set_f(R, 0.);
        }
        if self.view.screen.len() >= 4096 {
            return Err(VmError("csqc: drawing limit".into()));
        }
        let ink = match n {
            454 => Ink::Character(whole(m.num(1)?)),
            457 => Ink::Fill,
            _ => {
                let s = m.s(arg(1))?;
                if s.len() > 4096 {
                    return Err(VmError("csqc: drawing string too long".into()));
                }
                if n == 455 {
                    Ink::Text(s.to_vec())
                } else {
                    Ink::Picture(s.to_vec())
                }
            }
        };
        let size = if n == 457 { 1 } else { 2 };
        self.view.screen.push(Draw {
            ink,
            pos: m.vec_arg(0)?,
            size: m.vec_arg(size)?,
            color: m.vec_arg(size + 1)?,
            alpha: m.num(size + 2)?,
            flags: if m.argc() > size + 3 {
                whole(m.num(size + 3)?)
            } else {
                0
            },
        });
        m.set_f(R, 1.)
    }
}
fn add_entities(m: &mut Machine, ctx: &mut Context<'_, '_, Host>, _: i32) -> Result<()> {
    let h = &mut *ctx.host;
    if !h.in_frame {
        return Ok(());
    }

    let mask = whole(m.num(0)?);
    h.view.engine_entities |= mask & 1 != 0;
    h.view.engine_weapon |= mask & 2 != 0;
    let mut i = 0;
    while i < m.edict_count() - 1 {
        i += 1;
        if !m.alive(i) || m.field_int(i, "drawmask")? & mask == 0 {
            continue;
        }
        let f = m.ei(i, m.field(b"predraw"))?;
        if f > 0 {
            let at = m.global(b"self");
            let before = if at >= 0 {
                let v = m.i(at)?;
                m.set_i(at, i)?;
                v
            } else {
                0
            };
            m.call(ctx, f, 0)?;
            if at >= 0 {
                m.set_i(at, before)?
            }
            if finite(m.f(R)?) != 0. {
                continue;
            }
        }
        ctx.host.seen(m, i)?
    }
    Ok(())
}

fn builtin(m: &mut Machine, ctx: &mut Context<'_, '_, Host>, n: i32) -> Result<()> {
    let h = &mut *ctx.host;
    let e = m.i(arg(0))?;
    match n {
        2 => {
            m.set_ev(e, m.field(b"origin"), m.vec_arg(1)?)?;
            m.link(e)
        }
        3 | 333 => {
            let (i, name) = if n == 3 {
                let name = m.s(arg(1))?;
                (h.index(name)?, name.to_vec())
            } else {
                let i = whole(m.num(1)?);
                (i, h.name(i).to_vec())
            };
            m.set_ef(e, m.field(b"modelindex"), i as f32)?;
            let model = h.model(&name)?;
            let at = m.field(b"model");
            if at >= 0 {
                let id = m.new_string(name)?;
                m.set_ei(e, at, id)?
            }
            m.size(e, model.mins, model.maxs)?;
            m.set_ef(e, m.field(b"modelflags"), model.flags as f32)
        }
        4 => m.size(e, m.vec_arg(1)?, m.vec_arg(2)?),
        8 | 177 | 483 => h.sound(m, n),
        19 => Ok(()),
        20 | 200 => {
            let i = h.index(m.s(arg(0))?)?;
            if n == 200 {
                m.set_f(R, i as f32)?
            }
            Ok(())
        }
        334 => m.set_s(R, h.name(whole(m.num(0)?)).to_vec()),
        16 | 90 => h.trace(m, n == 90),
        41 => {
            let o = m.vec_arg(0)?;
            m.set_f(
                R,
                h.world.as_ref().map_or(-1, |w| w.point_contents(&o)) as f32,
            )
        }
        345 => {
            let ok = h.input_state(m, whole(m.num(0)?))?;
            m.set_f(R, f32::from(ok))
        }
        347 => h.physics(m, e),
        45 | 448 => {
            let name = m.s(arg(0))?;
            if n == 45 && name == b"cl_pext_lagteleport" {
                return m.set_f(
                    R,
                    f32::from(h.parser.extensions().mvd1 & MVD_LAG_TELEPORT != 0),
                );
            }
            let value = (h.cvar)(&String::from_utf8_lossy(name));
            if n == 448 {
                m.set_s(R, value.into_bytes())
            } else {
                m.set_f(R, finite(real_of(&value)))
            }
        }
        349 => m.set_f(R, if h.parser.mvd { 2. } else { 0. }),
        354 => m.set_s(
            R,
            h.parser
                .serverinfo
                .get(m.s(arg(0))?)
                .cloned()
                .unwrap_or_default(),
        ),
        0 | 348 => {
            let key = m.s(arg(1))?;
            let v = h
                .parser
                .userinfo
                .get(whole(m.num(0)?) as usize)
                .and_then(|p| crate::proto::info::pairs(&p.info).remove(key))
                .unwrap_or_default();
            if n == 348 {
                m.set_s(R, v)
            } else if !v.is_empty() {
                m.set_f(R, finite(real_of(&String::from_utf8_lossy(&v))))
            } else {
                m.set_f(R, if m.argc() > 2 { m.num(2)? } else { 0. })
            }
        }
        330..=332 => {
            let i = whole(m.num(0)?) as usize;
            let x = finite(h.parser.stat_numbers.get(i).copied().unwrap_or(0.));
            if n == 330 {
                return m.set_i(R, whole(x));
            }
            if n == 332 {
                return m.set_s(
                    R,
                    u8::try_from(i)
                        .ok()
                        .and_then(|i| h.parser.stat_texts.get(&i))
                        .cloned()
                        .unwrap_or_default(),
                );
            }
            if m.argc() < 2 {
                return m.set_f(R, x);
            }
            let first = whole(m.num(1)?).clamp(0, 31);
            let count =
                if m.argc() > 2 { whole(m.num(2)?) } else { 1 }.clamp(0, 31.min(32 - first));
            let bits = h.parser.stats.get(i).copied().unwrap_or_else(|| whole(x)) as u32;
            m.set_f(R, ((bits >> first) & ((1u32 << count) - 1)) as f32)
        }
        504 => m.set_v(
            R,
            checked(h.entity(whole(m.num(0)?) as usize, whole(m.num(1)?))),
        ),
        339 => {
            let mut line = vec![];
            for i in 0..m.argc() {
                let s = m.s(arg(i))?;
                if s.len() > 65536 - line.len() {
                    return Err(VmError("csqc: print limit".into()));
                }
                line.extend_from_slice(s)
            }
            if h.prints.len() < 256 {
                h.prints.push(line)
            }
            Ok(())
        }
        300 => {
            if h.in_frame {
                h.reset()
            }
            Ok(())
        }
        302 if h.in_frame => h.seen(m, e),
        303 | 309 => h.property(m),
        304 => {
            h.view.drawn |= h.in_frame;
            Ok(())
        }
        305 => {
            let o = m.vec_arg(0)?;
            let c = m.vec_arg(2)?;
            let mean = finite((c[0] + c[1] + c[2]) / 3.);
            let radius = m.num(1)?;
            if h.in_frame && mean > 0. && radius > 0. && h.view.lights.len() < 64 {
                h.view.lights.push(SceneLight {
                    origin: o,
                    radius: radius.min(1000.),
                    color: checked(c.map(|x| x / mean)),
                    ..Default::default()
                })
            }
            m.set_f(R, h.view.lights.len() as f32)
        }
        640 if h.in_frame && m.alive(e) => {
            h.view.origin = m.field_vec(e, "origin")?;
            h.view.velocity = m.field_vec(e, "velocity")?;
            h.view.angles = h.input.angles;
            h.input.onground = m.field_int(e, "flags")? & 512 != 0;
            h.view.moved = true;
            h.view.turned = false;
            h.climb(m)
        }
        335 => {
            let name = m.s(arg(0))?;
            if name.len() > 4096 {
                return Err(VmError("csqc: particle name too long".into()));
            }
            let i = if let Some(i) = h.particles[1..].iter().position(|s| s == name) {
                i + 1
            } else if h.particles.len() < 1024 {
                h.particles.push(name.to_vec());
                h.particles.len() - 1
            } else {
                0
            };
            m.set_f(R, i as f32)
        }
        336 => h.trail(m),
        421 | 426 => {
            h.parser.add_effect(TempEvent {
                kind: if n == 421 { 3 } else { 11 },
                count: 1,
                pos: m.vec_arg(0)?,
                time: h.clock.now,
            });
            Ok(())
        }
        428..=430 => {
            let start = m.vec_arg(1)?;
            let end = m.vec_arg(2)?;
            h.parser.add_beam(Beam {
                entity: (RD_MAX_EDICTS as i32).wrapping_add(e),
                kind: (n - 427) as u8,
                start,
                end,
                end_time: if start == end { 0. } else { h.clock.now + 0.2 },
            });
            Ok(())
        }
        454..=457 => h.draw(m, n),
        _ => Ok(()),
    }
}
mod ez;
pub use ez::EzPredictor;

mod live;
pub use live::{Live, Offer, Signon};
