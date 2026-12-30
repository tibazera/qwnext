//! The game as the server's module sees it: models, traces, our commands, the player's physics, the scene, sounds. Behaviour
//! as ezQuake's `csqc_client.c` and `csqc_builtins.c`. See `docs/modulos/csqc.md`.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::config::Config;
use super::gameside::{FrameIn, GameSide, Noise, Note, Shown, Tools, Trail, number, setting};
use super::motion::{Pose, Stairs};
use super::predict::{Solids, movevars, slot, solids};
use super::scene::{EYES, Entity, Light, is_current};
use super::script::from_bytes;
use crate::csqc::Module;
use crate::csqc::module::{Inside, Outside};
use crate::csqc::vm::{Fault, Kind, RETURN, Vector, Vm, arg, whole};
use crate::proto::consts::*;
use crate::proto::info;
use crate::proto::msg::Reader;
use crate::proto::svc::{Beam, GameStream, Parser, RD_MAX_EDICTS, SoundEvent};
use crate::proto::text::readable;
use crate::scan::atoi;
use crate::world::Vec3;
use crate::world::collision::{EMPTY, Physent, SOLID, Shape, Trace};
use crate::world::mdl;
use crate::world::pmove::{Command, PmType, State as Walk, player_move};

const SOLID_BSP: i32 = 4;
const ON_GROUND: i32 = 512;
const JUMP_HELD: i32 = 1;
/// `MOVETYPE_*`
const FLY: i32 = 5;
const NOCLIP: i32 = 8;
/// Names that a module may add to ours, of models and of effects.
const MOST_NAMES: usize = 1024;
const MOST_NOISES: usize = 256;
const MOST_TRAILS: usize = 256;
const MOST_LIGHTS: usize = 64;
const MOST_NOTES: usize = 64;
/// Seconds between two looks at the settings.
const LOOK_AGAIN: f64 = 0.25;
/// The numbers of the flights whose smoke the module draws start here, past every entity.
const FIRST_FLIGHT: usize = 1 << 24;

/// The effects of `particleeffectnum` that are the smoke of a model.
fn trail_flags(name: &[u8]) -> u32 {
    match name {
        b"TR_ROCKET" => mdl::ROCKET,
        b"TR_GRENADE" | b"TR_ALTROCKET" => mdl::GRENADE,
        b"TR_BLOOD" => mdl::GIB,
        b"TR_WIZSPIKE" => mdl::TRACER,
        b"TR_SLIGHTBLOOD" => mdl::ZOMBIE_GIB,
        b"TR_KNIGHTSPIKE" => mdl::TRACER2,
        b"TR_VORESPIKE" => mdl::TRACER3,
        _ => 0,
    }
}

fn sum(a: Vec3, b: Vec3) -> Vec3 {
    [0, 1, 2].map(|k| a[k] + b[k])
}

fn far(a: Vec3, b: Vec3) -> f32 {
    let d = [0, 1, 2].map(|k| a[k] - b[k]);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

#[derive(Clone, Copy, Default)]
struct Typed {
    sequence: i32,
    command: Usercmd,
    msec: f32,
}

#[derive(Clone, Copy, Default)]
struct Model {
    mins: Vec3,
    maxs: Vec3,
    flags: u32,
    found: bool,
}

/// The frame, without what is only there while it is made.
#[derive(Clone, Copy, Default)]
struct Eyes {
    origin: Vec3,
    velocity: Vec3,
    onground: bool,
    angles: Vec3,
    size: [f32; 2],
}

/// The fields that every trace looks at.
struct Fields {
    origin: Option<usize>,
    mins: Option<usize>,
    maxs: Option<usize>,
    absmin: Option<usize>,
    absmax: Option<usize>,
    solid: Option<usize>,
    modelindex: Option<usize>,
    owner: Option<usize>,
}

struct State {
    tools: Tools,
    fields: Fields,
    /// The models that the server did not name: number -n.
    own: Vec<Vec<u8>>,
    models: BTreeMap<Vec<u8>, Model>,
    particles: Vec<Vec<u8>>,
    commands: [Typed; UPDATE_BACKUP],
    held: Typed,
    acknowledged: i32,
    track: Option<usize>,
    began: Option<f64>,
    last: f64,
    clock: f64,
    settings_at: f64,
    /// The server's clock, in milliseconds, and how far it is before ours, without the jitter of the network.
    stamp: i32,
    ahead: f64,
    in_frame: bool,
    eyes: Eyes,
    out: Shown,
    stairs: Stairs,
    /// How long this frame is.
    dt: f32,
    climbed: bool,
    /// The entity of the module that the player stood on in the last frame, and its height then.
    ride: Option<(i32, f32)>,
    solids: Solids,
    solids_at: Option<(i32, i32)>,
    /// By entity: the flight, and where its smoke ends.
    flights: BTreeMap<i32, (usize, Vec3)>,
    next_flight: usize,
    noises: Vec<Noise>,
    notes: Vec<Note>,
}

pub struct CsqcHost {
    module: Module,
    state: State,
}

/// The game while the module runs. `poses`: where things are drawn, in a frame.
struct Game<'a> {
    s: &'a mut State,
    p: &'a mut Parser,
    poses: Option<&'a super::motion::Motion>,
}

type Result<T> = std::result::Result<T, Fault>;

impl State {
    /// The globals that the client keeps for the module.
    fn publish(&mut self, vm: &mut Vm, p: &Parser, now: f64) {
        self.clock = now;
        let began = *self.began.get_or_insert_with(|| {
            self.last = now;
            now
        });
        if p.stats[STAT_TIME] != self.stamp {
            // a packet's own time; how late it came is evened out, or whatever flies would shake
            self.stamp = p.stats[STAT_TIME];
            let ahead = f64::from(self.stamp) * 0.001 - now;
            self.ahead = if (ahead - self.ahead).abs() > 0.1 {
                ahead
            } else {
                self.ahead + (ahead - self.ahead) * 0.1
            };
        }
        let server = f64::from(self.stamp) * 0.001;
        let time = if p.paused { server } else { now + self.ahead };
        let own = p.playernum as f64 + 1.0;
        let seen = match self.track {
            Some(slot) => slot as f64 + 1.0,
            None if p.spectator => 0.0,
            None => own,
        };
        let numbers = [
            ("time", time),
            ("servertime", server),
            ("cltime", now - began),
            ("gamespeed", f64::from(u8::from(!p.paused))),
            ("intermission", f64::from(u8::from(p.intermission))),
            ("maxclients", MAX_CLIENTS as f64),
            ("player_localnum", p.playernum as f64),
            ("player_localentnum", seen),
            ("clientcommandframe", self.held.sequence.into()),
            ("servercommandframe", self.acknowledged.into()),
            ("pmove_onground", f64::from(u8::from(self.eyes.onground))),
        ];
        for (name, x) in numbers {
            set_f(vm, name, x as f32);
        }
        for (name, v) in [
            ("view_angles", self.eyes.angles),
            ("pmove_org", self.eyes.origin),
            ("pmove_vel", self.eyes.velocity),
        ] {
            set_v(vm, name, v);
        }
    }

    /// The globals `autocvar_NAME` follow the settings.
    fn follow_settings(&mut self, vm: &mut Vm) -> Result<()> {
        self.settings_at = self.clock + LOOK_AGAIN;
        for (name, kind, at) in vm.globals_with("autocvar_") {
            let value = setting(&self.tools.settings, &name).into_bytes();
            match kind {
                _ if value.is_empty() => {} // one that we do not have: the module's own default
                Kind::Float => vm.set_f(at, number(&value)),
                Kind::Text if vm.s(at)? != value => vm.set_s(at, value)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Puts a command into the `input_*` globals.
    fn input(&self, vm: &mut Vm, p: &Parser, sequence: i32) -> bool {
        if sequence <= 0 || (p.paused && sequence >= self.acknowledged) {
            return false;
        }
        let c = if sequence == self.held.sequence {
            &self.held
        } else {
            &self.commands[slot(sequence)]
        };
        if c.sequence != sequence {
            return false;
        }
        let u = &c.command;
        set_f(vm, "input_sequence", sequence as f32);
        set_f(vm, "input_timelength", c.msec / 1000.0);
        set_v(vm, "input_angles", u.angles);
        let keys = [u.forward, u.side, u.up].map(f32::from);
        set_v(vm, "input_movevalues", keys);
        set_f(vm, "input_buttons", u.buttons.into());
        set_f(vm, "input_impulse", u.impulse.into());
        true
    }

    // The models: the server's list by number, then those that only the module asked for, below 0.

    fn model_name<'a>(&'a self, p: &'a Parser, index: i32) -> &'a [u8] {
        let list = if index < 0 { &self.own } else { &p.models };
        let name = list.get(index.unsigned_abs() as usize);
        name.map_or(&[], Vec::as_slice)
    }

    fn model(&mut self, name: &[u8]) -> Model {
        if let Some(m) = self.models.get(name) {
            return *m;
        }
        let mut m = Model::default();
        if let Some(number) = name.strip_prefix(b"*") {
            let bounds = usize::try_from(atoi(number)).ok();
            let bounds = bounds.and_then(|n| self.tools.map.as_ref()?.bounds(n));
            if let Some([mins, maxs]) = bounds {
                // Quake makes them a unit larger
                m.mins = mins.map(|v| v - 1.0);
                m.maxs = maxs.map(|v| v + 1.0);
                m.found = true;
            }
        } else if !name.is_empty()
            && let Some(file) = self.tools.files.read(name)
        {
            // as Quake gives every alias model
            (m.mins, m.maxs) = ([-16.0; 3], [16.0; 3]);
            m.flags = model_flags(&file);
            m.found = true;
        }
        if self.models.len() < 4 * MOST_NAMES {
            self.models.insert(name.to_vec(), m);
        }
        m
    }

    fn model_index(&mut self, p: &Parser, name: &[u8]) -> i32 {
        if name.is_empty() {
            return 0;
        }
        let place = |list: &[Vec<u8>]| list.iter().position(|n| n == name).map(|at| at as i32);
        if let Some(at) = place(&p.models) {
            return at;
        }
        if let Some(at) = place(&self.own) {
            return -at;
        }
        if self.own.len() >= MOST_NAMES || !self.model(name).found {
            return 0;
        }
        self.own.push(name.to_vec());
        -(self.own.len() as i32 - 1)
    }

    fn link(&self, vm: &mut Vm, ent: i32) -> Result<()> {
        let f = &self.fields;
        let at = vm.ev(ent, f.origin)?;
        let low = sum(at, vm.ev(ent, f.mins)?);
        let high = sum(at, vm.ev(ent, f.maxs)?);
        vm.set_ev(ent, f.absmin, low.map(|v| v - 1.0))?;
        vm.set_ev(ent, f.absmax, high.map(|v| v + 1.0))
    }

    fn set_size(&self, vm: &mut Vm, ent: i32, mins: Vec3, maxs: Vec3) -> Result<()> {
        vm.set_ev(ent, self.fields.mins, mins)?;
        vm.set_ev(ent, self.fields.maxs, maxs)?;
        let size = [0, 1, 2].map(|k| maxs[k] - mins[k]);
        vm.set_ev(ent, vm.field("size"), size)?;
        self.link(vm, ent)
    }

    fn set_model(&mut self, vm: &mut Vm, ent: i32, index: i32, name: &[u8]) -> Result<()> {
        vm.set_ef(ent, self.fields.modelindex, index as f32)?;
        if let Some(field) = vm.field("model") {
            let text = vm.new_string(name.to_vec())?;
            vm.set_ei(ent, Some(field), text)?;
        }
        let m = self.model(name);
        vm.set_ef(ent, vm.field("modelflags"), m.flags as f32)?;
        self.set_size(vm, ent, m.mins, m.maxs)
    }

    /// The model of the map that a solid entity of the module is made of.
    fn brush(&self, vm: &Vm, p: &Parser, ent: i32) -> Option<usize> {
        let f = &self.fields;
        if !vm.is_alive(ent) || whole(vm.ef(ent, f.solid).ok()?) != SOLID_BSP {
            return None;
        }
        let name = self.model_name(p, whole(vm.ef(ent, f.modelindex).ok()?));
        let number = name.strip_prefix(b"*").filter(|n| !n.is_empty())?;
        usize::try_from(atoi(number)).ok().filter(|&n| n > 0)
    }

    /// Those entities, and their numbers. Not `skip`, nor what is its own.
    fn add_brushes(&self, vm: &Vm, p: &Parser, to: &mut Vec<Physent>, skip: i32) -> Vec<i32> {
        let owner = |e| vm.ei(e, self.fields.owner).unwrap_or(0);
        let mut numbers = Vec::new();
        for e in vm.edicts() {
            if e == skip || (skip != 0 && (owner(e) == skip || owner(skip) == e)) {
                continue;
            }
            if let Some(model) = self.brush(vm, p, e)
                && let Ok(origin) = vm.ev(e, self.fields.origin)
            {
                let shape = Shape::Model(model);
                to.push(Physent { shape, origin });
                numbers.push(e);
            }
        }
        numbers
    }

    /// The world and the module's own doors and lifts. Other solid entities stop nothing.
    fn trace(
        &self,
        vm: &mut Vm,
        p: &Parser,
        [from, to]: [Vec3; 2],
        size: Option<[Vec3; 2]>,
        skip: i32,
    ) -> Result<()> {
        vm.charge(200 + vm.edicts().len())?;
        let mut ents = vec![Physent::WORLD];
        let numbers = self.add_brushes(vm, p, &mut ents, skip);
        let mut t = Trace {
            endpos: to,
            ..Default::default()
        };
        let map = self.tools.map.as_ref();
        if let Some(map) = map.filter(|_| from.iter().chain(&to).all(|x| x.is_finite())) {
            match size {
                // SV_HullForEntity: anything that is no point is as big as a player
                Some([mins, maxs]) if maxs[0] - mins[0] >= 3.0 => {
                    let off = sum(mins, [16.0, 16.0, 24.0]);
                    t = map.trace(&ents, sum(from, off), sum(to, off));
                    t.endpos = sum(t.endpos, off.map(|v| -v));
                }
                _ => t = map.trace_line(&ents, from, to),
            }
        }
        let hit = t.ent.and_then(|n| numbers.get(n.checked_sub(1)?));
        let hit = hit.copied().unwrap_or(0);
        let inside = map.map_or(EMPTY, |m| m.world_contents(t.endpos));
        let plane = (0..3).map(|k| t.normal[k] * t.endpos[k]).sum();
        set_f(vm, "trace_fraction", t.fraction);
        set_f(vm, "trace_allsolid", t.allsolid.into());
        set_f(vm, "trace_startsolid", t.startsolid.into());
        set_f(vm, "trace_plane_dist", plane);
        set_f(vm, "trace_inopen", (inside == EMPTY).into());
        let wet = inside != EMPTY && inside != SOLID;
        set_f(vm, "trace_inwater", wet.into());
        set_f(vm, "trace_networkentity", 0.0);
        let contents = match inside {
            _ if hit != 0 => 1.0,
            -2 => 1.0,
            -3 => 32.0,
            -4 => 16.0,
            -5 => 8.0,
            -6 => 2_147_483_648.0,
            _ => 0.0,
        };
        set_f(vm, "trace_endcontents", contents);
        set_v(vm, "trace_endpos", t.endpos);
        set_v(vm, "trace_plane_normal", t.normal);
        if let Some(at) = vm.global("trace_ent") {
            vm.set_i(at, hit);
        }
        Ok(())
    }

    /// `runstandardplayerphysics`: one command, from the `input_*` globals, moves the entity as the server moves a player.
    fn physics(&self, vm: &mut Vm, p: &Parser, ent: i32) -> Result<()> {
        let Some(map) = self.tools.map.as_ref().filter(|_| ent != 0) else {
            return Ok(());
        };
        if !vm.is_alive(ent) {
            return Ok(());
        }
        let number = |vm: &Vm, name| vm.global(name).map_or(0.0, |at| vm.f(at));
        let vector = |vm: &Vm, name| vm.global(name).map_or([0.0; 3], |at| vm.v(at));
        let flags = whole(vm.ef(ent, vm.field("flags"))?);
        // as on the server, what is left of a jump out of water
        let water = vm.field("teleport_time");
        let kind = whole(vm.ef(ent, vm.field("movetype"))?);
        let mut s = Walk {
            origin: vm.ev(ent, self.fields.origin)?,
            velocity: vm.ev(ent, vm.field("velocity"))?,
            onground: flags & ON_GROUND != 0,
            jump_held: whole(vm.ef(ent, vm.field("pmove_flags"))?) & JUMP_HELD != 0,
            waterjumptime: vm.ef(ent, water)?.max(0.0).min(2.0),
            kind: if kind == FLY || kind == NOCLIP {
                PmType::Fly
            } else {
                PmType::Normal
            },
            ..Default::default()
        };
        let angles = vector(vm, "input_angles");
        let [forward, side, up] = vector(vm, "input_movevalues");
        let mut c = Command {
            angles,
            forward,
            side,
            up,
            buttons: whole(number(vm, "input_buttons")) as u8,
            msec: 0.0,
        };
        let mut vars = movevars(p);
        let gravity = vm.ef(ent, vm.field("gravity"))?;
        if gravity != 0.0 {
            vars.entgravity = gravity;
        }
        let mut ents = self.solids.ents.clone();
        self.add_brushes(vm, p, &mut ents, ent);
        let sane = [s.origin, s.velocity, angles, [forward, side, up]]
            .iter()
            .flatten()
            .all(|x| x.is_finite())
            && gravity.is_finite();
        let time = number(vm, "input_timelength") * 1000.0;
        // what is no number is no time at all
        let mut left = if sane && time > 0.0 {
            time.min(1000.0)
        } else {
            0.0
        };
        while left > 0.0 {
            vm.charge(4000)?;
            c.msec = left.min(50.0);
            player_move(map, &ents, &vars, &c, &mut s);
            left -= 50.0;
        }
        vm.set_ev(ent, self.fields.origin, s.origin)?;
        vm.set_ev(ent, vm.field("velocity"), s.velocity)?;
        let leaning = [-angles[0] / 3.0, angles[1], angles[2]];
        vm.set_ev(ent, vm.field("angles"), leaning)?;
        let ground = if s.onground { ON_GROUND } else { 0 };
        let flags = (flags & !ON_GROUND | ground) as f32;
        vm.set_ef(ent, vm.field("flags"), flags)?;
        vm.set_ef(ent, water, s.waterjumptime)?;
        let held = if s.jump_held { JUMP_HELD } else { 0 } as f32;
        vm.set_ef(ent, vm.field("pmove_flags"), held)?;
        self.link(vm, ent)
    }

    /// Stairs are climbed, not jumped; a lift of the module's carries the eye.
    fn climb(&mut self, vm: &Vm, p: &Parser) {
        let at = self.out.origin;
        let ground = self.out.velocity[2] < 180.0 && self.eyes.onground;
        let map = self.tools.map.as_ref();
        let map = map.filter(|_| ground && at.iter().all(|x| x.is_finite()));
        let ride = map.and_then(|map| {
            let mut ents = self.solids.ents.clone();
            let before = ents.len();
            let numbers = self.add_brushes(vm, p, &mut ents, 0);
            let on = map.trace(&ents, at, [at[0], at[1], at[2] - 1.0]).ent?;
            let e = *numbers.get(on.checked_sub(before)?)?;
            Some((e, vm.ev(e, self.fields.origin).ok()?[2]))
        });
        if let (Some((e, z)), Some((was, before))) = (ride, self.ride)
            && e == was
        {
            self.stairs.z += z - before;
        }
        self.ride = ride;
        let dt = if self.climbed { 0.0 } else { self.dt };
        self.out.origin[2] += self.stairs.step(at[2], map.is_some(), dt);
        self.climbed = true;
    }

    fn seen(&mut self, vm: &Vm, p: &Parser, ent: i32) -> Result<()> {
        let number = |name| vm.ef(ent, vm.field(name)).map(whole);
        let model = self.model_name(p, whole(vm.ef(ent, self.fields.modelindex)?));
        if model.is_empty() {
            return Ok(());
        }
        let entity = Entity {
            model: model.to_vec(),
            frame: number("frame")?,
            skin: number("skin")?,
            origin: vm.ev(ent, self.fields.origin)?,
            angles: vm.ev(ent, vm.field("angles"))?,
            ..Default::default()
        };
        let fine = |v: Vec3| v.iter().all(|x| x.is_finite());
        if !fine(entity.origin) || !fine(entity.angles) {
            return Ok(());
        }
        // RF_VIEWMODEL
        if number("renderflags")? & 1 != 0 {
            self.out.weapons.push(entity);
        } else {
            self.out.entities.push(entity);
        }
        Ok(())
    }

    fn noise(&mut self, noise: Noise) {
        if self.noises.len() < MOST_NOISES {
            self.noises.push(noise);
        }
    }

    fn note(&mut self, note: Note) {
        if self.notes.len() < MOST_NOTES {
            self.notes.push(note);
        }
    }
}

/// `Model::flags` of an alias model.
pub(super) fn model_flags(file: &[u8]) -> u32 {
    let flags = file.get(76..80).and_then(<[u8]>::first_chunk);
    let alias = file.starts_with(b"IDPO") && file.len() >= 84;
    flags
        .filter(|_| alias)
        .map_or(0, |b| u32::from_le_bytes(*b))
}

fn set_f(vm: &mut Vm, name: &str, x: f32) {
    if let Some(at) = vm.global(name) {
        vm.set_f(at, x);
    }
}

fn set_v(vm: &mut Vm, name: &str, v: Vector) {
    if let Some(at) = vm.global(name) {
        vm.set_v(at, v);
    }
}

impl Game<'_> {
    fn add_entity(
        &mut self,
        vm: &mut Vm,
        inside: &mut Inside,
        ent: i32,
        predraw: bool,
    ) -> Result<()> {
        if ent <= 0 || !vm.is_alive(ent) {
            return Ok(());
        }
        let function = if predraw {
            vm.ei(ent, vm.field("predraw"))?
        } else {
            0
        };
        if function > 0 {
            let place = vm.global("self");
            let before = place.map(|at| vm.i(at));
            if let Some(at) = place {
                vm.set_i(at, ent);
            }
            inside.call(vm, function, 0, self)?;
            let skip = vm.f(RETURN) != 0.0;
            if let (Some(at), Some(before)) = (place, before) {
                vm.set_i(at, before);
            }
            if skip || !vm.is_alive(ent) {
                return Ok(());
            }
        }
        self.s.seen(vm, self.p, ent)
    }

    /// `setproperty` and `getproperty`: where the eye is, how it looks, how large the screen is. No viewport, field of view or
    /// HUD of the module's.
    fn property(&mut self, vm: &mut Vm) {
        let (s, what) = (&mut *self.s, whole(vm.f(arg(0))));
        let group = match what {
            11..=14 => 11,
            15..=18 => 15,
            33..=36 => 33,
            _ => 0,
        };
        let mut now = match (group, what) {
            (11, _) => sum(s.out.origin, [0.0, 0.0, EYES]),
            (15, _) => s.out.angles,
            (33, _) => s.eyes.angles,
            (_, 4 | 204 | 205) => [s.eyes.size[0], s.eyes.size[1], 0.0],
            _ => [0.0; 3],
        };
        let part = usize::try_from(what - group - 1).ok().filter(|_| group > 0);
        if vm.argc() < 2 {
            let answer = part.map_or(now, |k| [now[k], 0.0, 0.0]);
            return vm.set_v(RETURN, answer);
        }
        let given = vm.v(arg(1));
        vm.set_v(RETURN, [1.0, 0.0, 0.0]);
        match part {
            _ if group == 0 => return,
            Some(k) => now[k] = given[0],
            None => now = given,
        }
        if !now.iter().all(|x| x.is_finite()) {
            return;
        }
        match group {
            // where the player looks from now on, as when the server turns them
            33 => {
                s.eyes.angles = now;
                self.p.set_angles = now;
                self.p.set_angle_count += 1;
            }
            _ if !s.in_frame => {}
            11 => {
                s.out.origin = [now[0], now[1], now[2] - EYES];
                s.out.moved = true;
            }
            _ => {
                s.out.angles = now;
                s.out.turned = true;
            }
        }
    }

    /// `getentity`: what the client draws, by the server's number.
    fn entity_state(&self, number: i32, field: i32) -> Vector {
        let p = &*self.p;
        let one = |x: f32| [x, 0.0, 0.0];
        if field == -1 {
            let count = if p.rd_valid {
                p.rd_entities.len()
            } else {
                MAX_EDICTS
            };
            return one(count as f32);
        }
        let Some(number) = usize::try_from(number).ok().filter(|&n| n > 0) else {
            return [0.0; 3];
        };
        let place = |origin, angles| match self.poses {
            Some(m) => m.entity(number, origin, angles),
            None => Pose { origin, angles },
        };
        let (at, model, frame, skin, effects) = if number <= MAX_CLIENTS {
            let s = &p.player_states[number - 1];
            if !is_current(p, number - 1) {
                return [0.0; 3];
            }
            let at = match self.poses {
                Some(m) => m.player(number - 1, s),
                None => Pose {
                    origin: s.origin,
                    angles: s.viewangles,
                },
            };
            (at, s.modelindex, s.frame, s.skinnum, s.effects)
        } else if p.rd_valid {
            let Some(e) = p.rd_entities.get(number).filter(|e| e.number == number) else {
                return [0.0; 3];
            };
            let at = place(e.origin, e.angles);
            (at, e.modelindex, e.frame, e.skinnum, e.effects as i32)
        } else {
            let entities = &p.frames[slot(p.valid_sequence)].entities;
            let found = entities.iter().rfind(|e| e.number == number);
            let Some(e) = found.filter(|_| p.valid_sequence != 0) else {
                return [0.0; 3];
            };
            let at = place(e.origin, e.angles);
            (at, e.modelindex, e.frame, e.skinnum, e.effects)
        };
        match field {
            0 => one(1.0),
            1 => at.origin,
            11 => one(skin as f32),
            200 => one(model as f32),
            202 => one(effects as f32),
            203 => one(frame as f32),
            204 => at.angles,
            _ => [0.0; 3],
        }
    }

    /// A key of a player's userinfo.
    fn player_key(&self, vm: &mut Vm) -> Result<Vec<u8>> {
        let n = usize::try_from(whole(vm.f(arg(0)))).ok();
        let key = vm.s(arg(1))?;
        let player = n.and_then(|n| self.p.players.get(n));
        Ok(player.map_or(Vec::new(), |p| info::get(&p.userinfo, &key).to_vec()))
    }

    fn trail(&mut self, vm: &mut Vm) {
        let s = &mut *self.s;
        let effect = usize::try_from(whole(vm.f(arg(0)))).ok();
        let name = effect.and_then(|n| s.particles.get(n));
        let flags = name.map_or(0, |n| trail_flags(n));
        let (ent, from, to) = (vm.i(arg(1)), vm.v(arg(2)), vm.v(arg(3)));
        let fine = from.iter().chain(&to).all(|x| x.is_finite());
        if flags == 0 || !fine || from == to || s.out.trails.len() >= MOST_TRAILS {
            return;
        }
        if s.flights.len() > 4 * MOST_TRAILS {
            s.flights.clear();
        }
        let next = &mut s.next_flight;
        let mut fresh = || {
            *next += 1;
            *next - 1
        };
        let flight = s.flights.entry(ent).or_insert_with(|| (fresh(), from));
        if far(flight.1, from) > 1.0 {
            flight.0 = fresh(); // another shot took the entity
        }
        flight.1 = to;
        s.out.trails.push(Trail {
            key: flight.0,
            flags,
            from,
            to,
        });
    }

    fn effect(&mut self, vm: &Vm, kind: u8) {
        let at = vm.v(arg(0));
        if at.iter().all(|x| x.is_finite()) {
            self.p.add_effect(kind, at, self.s.clock);
        }
    }
}

impl Outside for Game<'_> {
    fn builtin(&mut self, vm: &mut Vm, inside: &mut Inside, n: i32, name: &[u8]) -> Result<bool> {
        let (i, f, v) = (|vm: &Vm, k| vm.i(arg(k)), |vm: &Vm, k| vm.f(arg(k)), {
            |vm: &Vm, k| vm.v(arg(k))
        });
        match n {
            2 => {
                let e = i(vm, 0);
                vm.set_ev(e, self.s.fields.origin, v(vm, 1))?;
                self.s.link(vm, e)?;
            }
            3 => {
                let name = vm.s(arg(1))?;
                let index = self.s.model_index(self.p, &name);
                self.s.set_model(vm, i(vm, 0), index, &name)?;
            }
            4 => self.s.set_size(vm, i(vm, 0), v(vm, 1), v(vm, 2))?,
            333 => {
                let index = whole(f(vm, 1));
                let name = self.s.model_name(self.p, index).to_vec();
                self.s.set_model(vm, i(vm, 0), index, &name)?;
            }
            200 | 20 => {
                let name = vm.s(arg(0))?;
                vm.charge(500)?;
                let index = self.s.model_index(self.p, &name);
                if n == 200 {
                    vm.set_f(RETURN, index as f32);
                }
            }
            334 => {
                let name = self.s.model_name(self.p, whole(f(vm, 0))).to_vec();
                vm.set_s(RETURN, name)?;
            }
            19 => {} // sounds are read when they first play

            16 => {
                let ends = [v(vm, 0), v(vm, 1)];
                self.s.trace(vm, self.p, ends, None, i(vm, 3))?;
            }
            90 => {
                let (ends, size) = ([v(vm, 0), v(vm, 3)], [v(vm, 1), v(vm, 2)]);
                self.s.trace(vm, self.p, ends, Some(size), i(vm, 5))?;
            }
            41 => {
                vm.charge(20)?;
                let map = self.s.tools.map.as_ref();
                let inside = map.map_or(EMPTY, |m| m.world_contents(v(vm, 0)));
                vm.set_f(RETURN, inside as f32);
            }
            345 => {
                let there = self.s.input(vm, self.p, whole(f(vm, 0)));
                vm.set_f(RETURN, there.into());
            }
            347 => self.s.physics(vm, self.p, i(vm, 0))?,

            45 => {
                let name = from_bytes(&vm.s(arg(0))?);
                let x = if name == "cl_pext_lagteleport" {
                    // what this server does
                    f32::from(self.p.ext.mvd1 & MVD_LAG_TELEPORT != 0)
                } else {
                    number(setting(&self.s.tools.settings, &name).as_bytes())
                };
                vm.set_f(RETURN, x);
            }
            448 => {
                let name = from_bytes(&vm.s(arg(0))?);
                vm.set_s(RETURN, setting(&self.s.tools.settings, &name))?;
            }
            349 => vm.set_f(RETURN, if self.p.mvd { 2.0 } else { 0.0 }),
            354 => {
                let key = vm.s(arg(0))?;
                let value = self.p.serverinfo.get(&key).cloned();
                vm.set_s(RETURN, value.unwrap_or_default())?;
            }
            348 => {
                let value = self.player_key(vm)?;
                vm.set_s(RETURN, value)?;
            }
            0 if name == b"getplayerkeyfloat" => {
                let none = if vm.argc() > 2 { f(vm, 2) } else { 0.0 };
                let value = self.player_key(vm)?;
                let x = if value.is_empty() {
                    none
                } else {
                    number(&value)
                };
                vm.set_f(RETURN, x);
            }
            330..=332 => {
                let at = u8::try_from(whole(f(vm, 0))).ok();
                let x = at.map_or(0.0, |at| self.p.stat_numbers[usize::from(at)]);
                match n {
                    330 => vm.set_i(RETURN, whole(x)),
                    332 => {
                        let text = at.and_then(|at| self.p.stat_texts.get(&at)).cloned();
                        vm.set_s(RETURN, text.unwrap_or_default())?;
                    }
                    _ if vm.argc() < 2 => vm.set_f(RETURN, x),
                    // a first bit and a count: those bits of the whole number
                    _ => {
                        let first = whole(f(vm, 1)).clamp(0, 31);
                        let count = if vm.argc() > 2 { whole(f(vm, 2)) } else { 1 };
                        let count = count.clamp(0, 31.min(32 - first));
                        let all = at.and_then(|at| self.p.stats.get(usize::from(at)));
                        let bits = all.copied().unwrap_or(whole(x)) as u32;
                        let bits = bits >> first & ((1 << count) - 1);
                        vm.set_f(RETURN, bits as f32);
                    }
                }
            }
            504 => {
                vm.charge(50)?;
                let state = self.entity_state(whole(f(vm, 0)), whole(f(vm, 1)));
                vm.set_v(RETURN, state);
            }
            339 => {
                let mut text = Vec::new();
                for k in 0..vm.argc().min(8) {
                    text.extend(vm.s(arg(k))?);
                }
                text.truncate(1000);
                self.s.note(Note::Said(readable(&text)));
            }

            // the scene
            300 if self.s.in_frame => {
                self.s.out = Shown {
                    origin: self.s.eyes.origin,
                    velocity: self.s.eyes.velocity,
                    angles: self.s.eyes.angles,
                    ..Default::default()
                };
            }
            301 if self.s.in_frame => {
                let mask = whole(f(vm, 0));
                self.s.out.engine_entities |= mask & 1 != 0;
                self.s.out.engine_weapon |= mask & 2 != 0;
                let field = vm.field("drawmask");
                let mut e = 1;
                while e < vm.edicts().end {
                    vm.charge(2)?;
                    if vm.is_alive(e) && whole(vm.ef(e, field)?) & mask != 0 {
                        self.add_entity(vm, inside, e, true)?;
                    }
                    e += 1;
                }
            }
            302 if self.s.in_frame => {
                vm.charge(50)?;
                if self.s.out.entities.len() + self.s.out.weapons.len() < MAX_ADDED {
                    self.add_entity(vm, inside, i(vm, 0), false)?;
                }
            }
            304 => self.s.out.drawn |= self.s.in_frame,
            300..=302 => {}
            303 | 309 => self.property(vm),
            // the brightness stays that of Quake, so only the tint is taken
            305 => {
                let (origin, radius, color) = (v(vm, 0), f(vm, 1), v(vm, 2));
                let mean = (color[0] + color[1] + color[2]) / 3.0;
                let lights = &mut self.s.out.lights;
                let fine = origin.iter().chain(&color).all(|x| x.is_finite());
                if self.s.in_frame
                    && fine
                    && mean > 0.0
                    && radius > 0.0
                    && lights.len() < MOST_LIGHTS
                {
                    lights.push(Light {
                        origin,
                        radius: radius.min(1000.0),
                        color: color.map(|c| c / mean),
                    });
                }
                vm.set_f(RETURN, lights.len() as f32);
            }
            // V_CalcRefdef
            640 => {
                let e = i(vm, 0);
                if self.s.in_frame && vm.is_alive(e) {
                    vm.charge(200 + vm.edicts().len())?;
                    let origin = vm.ev(e, self.s.fields.origin)?;
                    if origin.iter().all(|x| x.is_finite()) {
                        self.s.out.origin = origin;
                        self.s.out.velocity = vm.ev(e, vm.field("velocity"))?;
                        self.s.out.angles = self.s.eyes.angles;
                        let flags = whole(vm.ef(e, vm.field("flags"))?);
                        self.s.eyes.onground = flags & ON_GROUND != 0;
                        self.s.out.moved = true;
                        self.s.out.turned = false;
                        // now: a module's lightning starts under the eye
                        self.s.climb(vm, self.p);
                    }
                }
            }

            335 => {
                vm.charge(100)?;
                let name = vm.s(arg(0))?;
                let known = &mut self.s.particles;
                let mut at = known.iter().skip(1).position(|k| *k == name);
                if at.is_none() && known.len() < MOST_NAMES {
                    known.push(name);
                    at = Some(known.len() - 2);
                }
                vm.set_f(RETURN, at.map_or(0.0, |at| at as f32 + 1.0));
            }
            336 => self.trail(vm),
            421 => self.effect(vm, 3),
            426 => self.effect(vm, 11),
            // te_lightning1 to 3: their owners are past every entity of the server
            428..=430 => {
                let (start, end) = (v(vm, 1), v(vm, 2));
                if start.iter().chain(&end).all(|x| x.is_finite()) {
                    // no length: how a module takes its beam back
                    let gone = start == end;
                    self.p.add_beam(Beam {
                        entity: i(vm, 0).saturating_add(RD_MAX_EDICTS as i32),
                        kind: (n - 427) as u8,
                        start,
                        end,
                        end_time: if gone { 0.0 } else { self.s.clock + 0.2 },
                    });
                }
            }

            8 => {
                let e = i(vm, 0);
                let mut at = vm.ev(e, self.s.fields.origin)?;
                if self.s.brush(vm, self.p, e).is_some() {
                    let middle = sum(vm.ev(e, self.s.fields.mins)?, vm.ev(e, self.s.fields.maxs)?);
                    at = sum(at, middle.map(|v| v / 2.0));
                }
                let volume = f(vm, 3);
                let name = if volume < 0.0 {
                    Vec::new()
                } else {
                    vm.s(arg(2))?
                };
                self.s.noise(Noise {
                    entity: -1000 - e,
                    channel: whole(f(vm, 1)),
                    name,
                    volume,
                    attenuation: f(vm, 4),
                    at,
                });
            }
            483 => {
                let name = vm.s(arg(1))?;
                self.s.noise(Noise {
                    entity: -1000,
                    channel: 0,
                    name,
                    volume: f(vm, 2),
                    attenuation: f(vm, 3),
                    at: v(vm, 0),
                });
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// Entities that a module may add to one frame by itself.
const MAX_ADDED: usize = 8192;

impl CsqcHost {
    /// Refuses a file that is no module, and one that fails to start.
    pub fn new(file: &[u8], p: &mut Parser, tools: Tools) -> Result<CsqcHost> {
        let module = Module::new(file)?;
        let vm = &module.vm;
        let fields = Fields {
            origin: vm.field("origin"),
            mins: vm.field("mins"),
            maxs: vm.field("maxs"),
            absmin: vm.field("absmin"),
            absmax: vm.field("absmax"),
            solid: vm.field("solid"),
            modelindex: vm.field("modelindex"),
            owner: vm.field("owner"),
        };
        let mut host = CsqcHost {
            module,
            state: State {
                tools,
                fields,
                own: vec![Vec::new()],
                models: BTreeMap::new(),
                particles: vec![Vec::new()],
                commands: [Typed::default(); UPDATE_BACKUP],
                held: Typed::default(),
                acknowledged: 0,
                track: None,
                began: None,
                last: 0.0,
                clock: 0.0,
                settings_at: 0.0,
                stamp: 0,
                ahead: 0.0,
                in_frame: false,
                eyes: Eyes::default(),
                out: Shown::default(),
                stairs: Stairs::default(),
                dt: 0.0,
                climbed: false,
                ride: None,
                solids: Solids {
                    ents: vec![Physent::WORLD],
                    numbers: vec![0],
                },
                solids_at: None,
                flights: BTreeMap::new(),
                next_flight: FIRST_FLIGHT,
                noises: Vec::new(),
                notes: Vec::new(),
            },
        };
        let now = p.now;
        host.state.publish(&mut host.module.vm, p, now);
        host.state.follow_settings(&mut host.module.vm)?;
        let (module, mut game) = host.parts(p);
        module.start(&mut game);
        match module.news() {
            Some(why) => Err(why.clone()),
            None => Ok(host),
        }
    }

    fn parts<'a>(&'a mut self, p: &'a mut Parser) -> (&'a mut Module, Game<'a>) {
        let game = Game {
            s: &mut self.state,
            p,
            poses: None,
        };
        (&mut self.module, game)
    }

    pub fn module(&self) -> &Module {
        &self.module
    }

    /// Runs a function of this name, if the module has one.
    fn run(&mut self, p: &mut Parser, name: &str, argc: usize) -> bool {
        let (module, mut game) = self.parts(p);
        let function = module.vm.function(name);
        module.run(function, argc, &mut game)
    }
}

impl GameStream for CsqcHost {
    fn update_entity(&mut self, p: &mut Parser, number: usize, r: &mut Reader<'_>) -> bool {
        let (module, mut game) = self.parts(p);
        module.update_entity(number, r, &mut game)
    }

    fn remove_entity(&mut self, p: &mut Parser, number: usize) {
        let (module, mut game) = self.parts(p);
        module.remove_entity(number, &mut game);
    }

    fn event(&mut self, p: &mut Parser, r: &mut Reader<'_>) -> bool {
        let (module, mut game) = self.parts(p);
        module.event(r, &mut game)
    }

    fn temp_entity(&mut self, p: &mut Parser, r: &mut Reader<'_>) -> bool {
        let (module, mut game) = self.parts(p);
        module.temp_entity(r, &mut game)
    }

    fn turned(&mut self, p: &mut Parser, angles: [f32; 3]) -> bool {
        let (module, mut game) = self.parts(p);
        module.turned(angles, &mut game)
    }
}

impl GameSide for CsqcHost {
    fn is_ok(&self) -> bool {
        self.module.is_ok()
    }

    fn use_settings(&mut self, settings: Arc<Config>) {
        self.state.tools.settings = settings;
    }

    fn packet(&mut self, p: &mut Parser, acknowledged: i32, now: f64) {
        self.state.acknowledged = acknowledged;
        self.state.publish(&mut self.module.vm, p, now);
    }

    fn command(&mut self, p: &mut Parser, sequence: i32, c: &mut Usercmd, msec: u8, now: f64) {
        let typed = |sequence, command, msec| Typed {
            sequence,
            command,
            msec,
        };
        let (state, vm) = (&mut self.state, &mut self.module.vm);
        state.held = typed(sequence, *c, msec.into());
        state.publish(vm, p, now);
        if vm.function("CSQC_Input_Frame") != 0
            && state.input(vm, p, sequence)
            && self.run(p, "CSQC_Input_Frame", 0)
        {
            let vm = &self.module.vm;
            let angles = vm.global("input_angles").map(|at| vm.v(at));
            c.angles = angles.map_or(c.angles, |to| {
                [0, 1, 2].map(|k| {
                    if to[k].is_finite() {
                        to[k]
                    } else {
                        c.angles[k]
                    }
                })
            });
            if let Some(at) = vm.global("input_movevalues") {
                let part = |x| whole(x).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
                [c.forward, c.side, c.up] = vm.v(at).map(part);
            }
            let byte = |name| {
                let x = vm.global(name).map(|at| vm.f(at));
                x.map(|x| whole(x).clamp(0, 255) as u8)
            };
            c.buttons = byte("input_buttons").unwrap_or(c.buttons);
            c.impulse = byte("input_impulse").unwrap_or(c.impulse);
        }
        let state = &mut self.state;
        state.commands[slot(sequence)] = typed(sequence, *c, msec.into());
        state.held = typed(sequence + 1, Usercmd { impulse: 0, ..*c }, 0.0);
    }

    fn resent(&mut self, sequence: i32, c: &Usercmd) {
        let mine = &mut self.state.commands[slot(sequence)];
        if mine.sequence == sequence {
            mine.command = *c;
        }
    }

    fn frame(&mut self, p: &mut Parser, f: &FrameIn<'_>) -> Shown {
        self.state.out = Shown::default();
        if !self.is_ok() {
            return Shown::default();
        }
        let (state, vm) = (&mut self.state, &mut self.module.vm);
        state.eyes = Eyes {
            origin: f.origin,
            velocity: f.velocity,
            onground: f.onground,
            angles: f.angles,
            size: f.size,
        };
        state.track = f.track;
        let now = f.motion.now();
        // As in FTE, the newest command is the one still being typed: it grows with the frame, so nothing is drawn late.
        state.held = Typed {
            sequence: f.pending.sequence + 1,
            command: f.pending.held,
            msec: f.since,
        };
        state.publish(vm, p, now);
        state.dt = (now - state.last).clamp(0.0, 0.1) as f32;
        set_f(vm, "frametime", if p.paused { 0.0 } else { state.dt });
        if now >= state.settings_at
            && let Err(why) = state.follow_settings(vm)
        {
            self.module.fail(why);
        }
        state.climbed = false;
        state.last = now;
        let news = Some((p.last_sequence, f.pending.sequence));
        if news != state.solids_at {
            state.solids_at = news;
            state.solids = solids(p);
            f.motion.add_players(p, &mut state.solids);
        }
        state.out.origin = f.origin;
        state.out.velocity = f.velocity;
        state.out.angles = f.angles;
        let vm = &mut self.module.vm;
        let function = vm.function("CSQC_UpdateView");
        if function == 0 {
            return std::mem::take(&mut state.out);
        }
        vm.set_f(arg(0), f.size[0]);
        vm.set_f(arg(1), f.size[1]);
        vm.set_f(arg(2), f.in_game.into());
        state.in_frame = true;
        let mut game = Game {
            s: state,
            p,
            poses: Some(f.motion),
        };
        let done = self.module.run(function, 3, &mut game);
        let state = &mut self.state;
        state.in_frame = false;
        if !done {
            state.out = Shown::default();
        } else if !state.out.moved {
            state.stairs = Stairs::at(state.out.origin[2]);
            state.ride = None;
        } else if !state.climbed {
            state.climb(&self.module.vm, p);
        }
        std::mem::take(&mut state.out)
    }

    fn heard(&mut self, p: &mut Parser, event: &SoundEvent, name: &[u8]) -> bool {
        if !self.is_ok() || self.module.vm.function("CSQC_Event_Sound") == 0 {
            return false;
        }
        let whose = usize::try_from(event.entity).ok();
        let whose = whose.map_or(0, |n| self.module.entity_of(n));
        self.module.set_self(whose);
        let vm = &mut self.module.vm;
        vm.set_f(arg(0), event.entity as f32);
        vm.set_f(arg(1), event.channel.into());
        if let Err(why) = vm.set_s(arg(2), name) {
            self.module.fail(why);
            return false;
        }
        vm.set_f(arg(3), event.volume);
        vm.set_f(arg(4), event.attenuation);
        vm.set_v(arg(5), event.at);
        vm.set_f(arg(6), 100.0);
        vm.set_f(arg(7), 0.0);
        self.run(p, "CSQC_Event_Sound", 8) && self.module.vm.f(RETURN) != 0.0
    }

    fn take_noises(&mut self) -> Vec<Noise> {
        std::mem::take(&mut self.state.noises)
    }

    fn lifts(&self, p: &Parser) -> Vec<Physent> {
        let mut to = Vec::new();
        self.state.add_brushes(&self.module.vm, p, &mut to, 0);
        to
    }

    fn take_notes(&mut self) -> Vec<Note> {
        if let Some(why) = self.module.news() {
            let why = why.to_string();
            self.state.notes.push(Note::Off(why));
        }
        std::mem::take(&mut self.state.notes)
    }
}

#[cfg(test)]
mod tests;
