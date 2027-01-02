//! What moves without a player's command, and what a command moves: `sv_phys.c` and `SV_RunCmd` of ezquakesv, step by step.
use super::*;
use area::*;
use qwcore::{
    client::prediction::pmove_cmd,
    proto::protocol::Usercmd,
    world::{
        collision::{PLAYER_MINS, Trace},
        pmove::{self, PmType, PmoveState},
    },
};

pub(super) const FLY: i32 = 1;
pub(super) const SWIM: i32 = 2;
pub(super) const MONSTER: i32 = 32;
pub(super) const NOTARGET: i32 = 128;
pub(super) const ITEM: i32 = 256;
pub(super) const ONGROUND: i32 = 512;
pub(super) const PARTIALGROUND: i32 = 1024;
/// `movetype`.
const NONE: i32 = 0;
const WALK: i32 = 3;
const STEP: i32 = 4;
const PLAYER_FLY: i32 = 5;
const TOSS: i32 = 6;
const PUSH: i32 = 7;
const NOCLIP: i32 = 8;
const FLYMISSILE: i32 = 9;
const BOUNCE: i32 = 10;
const LOCK: i32 = 15;

/// Calls the game with these two as `self` and `other`. They stay so, as in the reference.
pub(super) fn call(v: &mut impl Game, w: &mut World, e: i32, other: i32, f: Call) -> Result<()> {
    v.set_one(w.g.this, e)?;
    v.set_one(w.g.other, other)?;
    v.run(w, f).map(|_| ())
}
/// One of the calls about a player: `other` is whatever it was.
pub(super) fn about(v: &mut impl Game, w: &mut World, e: i32, f: Call) -> Result<()> {
    ask(v, w, e, f).map(|_| ())
}
/// The same, for what the rules answer.
pub(super) fn ask(v: &mut impl Game, w: &mut World, e: i32, f: Call) -> Result<bool> {
    v.set_f(w.g.time, w.time as f32)?;
    v.set_one(w.g.this, e)?;
    v.run(w, f)
}
pub(super) fn flags(v: &impl Game, w: &World, e: i32) -> Result<i32> {
    Ok(v.ef(e, w.f.flags)? as i32)
}
pub(super) fn set_flags(v: &mut impl Game, w: &World, e: i32, flags: i32) -> Result<()> {
    v.set_ef(e, w.f.flags, flags as f32)
}
/// What is due inside this frame; false when it removed the entity.
fn think(v: &mut impl Game, w: &mut World, e: i32) -> Result<bool> {
    // A program that always asks for a later moment of the same frame ends here, not in a hang.
    for _ in 0..10_000 {
        let due = v.ef(e, w.f.nextthink)?;
        if due <= 0. || f64::from(due) > w.time + w.frametime {
            return Ok(true);
        }
        let due = if f64::from(due) < w.time {
            w.time as f32
        } else {
            due
        };
        v.set_ef(e, w.f.nextthink, 0.)?;
        v.set_f(w.g.time, due)?;
        call(v, w, e, 0, Call::Think(v.ei(e, w.f.think)?))?;
        if !v.alive(e) {
            return Ok(false);
        }
        if v.ef(e, w.f.nextthink)? <= due {
            return Ok(true);
        }
    }
    Err(error("think limit"))
}
/// Two things met: each one's `touch`.
fn impact(v: &mut impl Game, w: &mut World, a: i32, b: i32) -> Result<()> {
    let saved = (v.i(w.g.this)?, v.i(w.g.other)?);
    v.set_f(w.g.time, w.time as f32)?;
    for (e, other) in [(a, b), (b, a)] {
        let f = v.ei(e, w.f.touch)?;
        if f != 0 && v.ef(e, w.f.solid)? != 0. {
            call(v, w, e, other, Call::Touch(f))?
        }
    }
    v.set_i(w.g.this, saved.0)?;
    v.set_i(w.g.other, saved.1)
}
/// Puts it in place and touches the triggers there.
pub(super) fn relink(v: &mut impl Game, w: &mut World, e: i32) -> Result<()> {
    link(v, w, e)?;
    // The world and what is not solid or not alive touch nothing.
    if e == 0 || !v.alive(e) || v.ef(e, w.f.solid)? == 0. {
        return Ok(());
    }
    let (lo, hi) = (v.ev(e, w.f.absmin)?, v.ev(e, w.f.absmax)?);
    for b in query(v, w, lo, hi, Query::Triggers)? {
        let f = v.ei(b, w.f.touch)?;
        if b == e || f == 0 || v.ef(b, w.f.solid)? != 1. {
            continue;
        }
        let saved = (v.i(w.g.this)?, v.i(w.g.other)?);
        v.set_f(w.g.time, w.time as f32)?;
        call(v, w, b, e, Call::Touch(f))?;
        v.set_i(w.g.this, saved.0)?;
        v.set_i(w.g.other, saved.1)?
    }
    Ok(())
}
fn clip(v: Vec3, normal: Vec3, overbounce: f32) -> Vec3 {
    let backoff = dot(v, normal) * overbounce;
    std::array::from_fn(|i| {
        let x = v[i] - normal[i] * backoff;
        if x > -0.1 && x < 0.1 { 0. } else { x }
    })
}
fn along(a: Vec3, scale: f32, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + scale * b[i])
}
fn check_velocity(v: &mut impl Game, w: &World, e: i32) -> Result<()> {
    for f in [w.f.origin, w.f.velocity] {
        let x = v.ev(e, f)?;
        if x.iter().any(|x| x.is_nan()) {
            v.set_ev(e, f, x.map(|x| if x.is_nan() { 0. } else { x }))?
        }
    }
    let speed = v.ev(e, w.f.velocity)?;
    let length = dot(speed, speed).sqrt();
    if length > 2000. {
        let by = 2000. / length;
        v.set_ev(e, w.f.velocity, speed.map(|x| x * by))?
    }
    Ok(())
}
fn gravity(v: &mut impl Game, w: &World, e: i32) -> Result<()> {
    let mut speed = v.ev(e, w.f.velocity)?;
    speed[2] = (f64::from(speed[2]) - f64::from(w.movevars[0]) * w.frametime) as f32;
    v.set_ev(e, w.f.velocity, speed)
}
fn water(v: &mut impl Game, w: &mut World, e: i32) -> Result<()> {
    let now = w.collision.point_contents(&v.ev(e, w.f.origin)?);
    let was = v.ef(e, w.f.watertype)?;
    let wet = now <= -3;
    if was != 0. && wet == (was == -1.) {
        builtins::start_sound(v, w, e, 0, b"misc/h2ohit1.wav", 255, 1.)?
    }
    let (kind, level) = if was == 0. || wet {
        (now, 1)
    } else {
        (-1, now)
    };
    v.set_ef(e, w.f.watertype, kind as f32)?;
    v.set_ef(e, w.f.waterlevel, level as f32)
}
fn sweep(v: &impl Game, w: &World, e: i32, end: Vec3, mode: i32) -> Result<Trace> {
    trace(v, w, e, v.ev(e, w.f.origin)?, end, bounds(v, w, e)?, mode)
}
/// Only what is solid to the eye stops what nobody can touch.
fn mode_of(v: &impl Game, w: &World, e: i32) -> Result<i32> {
    Ok(if matches!(v.ef(e, w.f.solid)? as i32, 0 | 1) {
        NO_MONSTERS
    } else {
        NORMAL
    })
}
fn stuck(v: &impl Game, w: &World, e: i32) -> Result<bool> {
    Ok(sweep(v, w, e, v.ev(e, w.f.origin)?, mode_of(v, w, e)?)?.startsolid)
}
/// Slides along what it meets, for what walks by itself.
fn fly_move(v: &mut impl Game, w: &mut World, e: i32, mode: i32) -> Result<()> {
    let primal = v.ev(e, w.f.velocity)?;
    let mut original = primal;
    let mut planes: Vec<Vec3> = vec![];
    let mut left = w.frametime as f32;
    for _ in 0..4 {
        let speed = v.ev(e, w.f.velocity)?;
        let t = sweep(v, w, e, along(v.ev(e, w.f.origin)?, left, speed), mode)?;
        if t.allsolid {
            return v.set_ev(e, w.f.velocity, [0.; 3]); // trapped
        }
        if t.fraction > 0. {
            v.set_ev(e, w.f.origin, t.endpos)?;
            original = speed;
            planes.clear()
        }
        if t.fraction == 1. {
            return Ok(());
        }
        let other = t.ent.unwrap_or_default() as i32;
        if t.normal[2] > 0.7 && v.ef(other, w.f.solid)? == 4. {
            ground(v, w, e, &t)?
        }
        impact(v, w, e, other)?;
        if !v.alive(e) {
            return Ok(());
        }
        left -= left * t.fraction;
        if planes.len() == 5 {
            return v.set_ev(e, w.f.velocity, [0.; 3]);
        }
        planes.push(t.normal);
        // Along every plane met, or along the crease of two.
        let way = (0..planes.len()).find_map(|i| {
            let way = clip(original, planes[i], 1.);
            (0..planes.len())
                .all(|j| j == i || dot(way, planes[j]) >= 0.)
                .then_some(way)
        });
        let speed = match (way, planes.as_slice()) {
            (Some(way), _) => way,
            (None, [a, b]) => {
                let dir = [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ];
                let d = dot(dir, v.ev(e, w.f.velocity)?);
                dir.map(|x| x * d)
            }
            _ => return v.set_ev(e, w.f.velocity, [0.; 3]),
        };
        let back = dot(speed, primal) <= 0.; // turned back: stop, or it would tremble in a corner
        v.set_ev(e, w.f.velocity, if back { [0.; 3] } else { speed })?;
        if back {
            return Ok(());
        }
    }
    Ok(())
}
/// Whether what moves ends up in the box of a player who is stuck in something else. An owner and what it owns never meet.
fn reaches(v: &impl Game, w: &World, e: i32, b: i32) -> Result<bool> {
    let (mins, maxs) = bounds(v, w, b)?;
    let p = v.ev(b, w.f.origin)?;
    Ok(v.ef(e, w.f.solid)? == 4.
        && v.who(e, w.f.owner)? != b
        && v.who(b, w.f.owner)? != e
        && (v.ev(b, w.f.size)?[0] == 0. || v.ev(e, w.f.size)?[0] != 0.)
        && w.collision
            .trace_model(
                (v.ef(e, w.f.modelindex)? as usize).saturating_sub(1),
                v.ev(e, w.f.origin)?,
                mins,
                maxs,
                p,
                p,
            )
            .is_some_and(|t| t.startsolid))
}
/// Out of the solid by 1/64, then by 1/8, to any side, as if `pusher` were not there. False leaves it where it was.
fn nudge(v: &mut impl Game, w: &mut World, pusher: i32, e: i32) -> Result<bool> {
    let solid = v.ef(pusher, w.f.solid)?;
    v.set_ef(pusher, w.f.solid, 0.)?;
    let base = v.ev(e, w.f.origin)?;
    let mut free = false;
    'found: for step in [1. / 64., 1. / 8.] {
        // 0, -1, 1 of each axis, x fastest; the first is the spot it is stuck in.
        for n in 1..27 {
            let side = |by: i32| [0., -step, step][(n / by % 3) as usize];
            let p = add(base, [side(1), side(3), side(9)]);
            v.set_ev(e, w.f.origin, p)?;
            if !stuck(v, w, e)? {
                link(v, w, e)?;
                free = true;
                break 'found;
            }
        }
    }
    if !free {
        v.set_ev(e, w.f.origin, base)?
    }
    v.set_ef(pusher, w.f.solid, solid)?;
    Ok(free)
}
/// Moves a door, a lift or a train with everything on it and in its way. False when something could not give way.
fn push(v: &mut impl Game, w: &mut World, e: i32, by: Vec3) -> Result<bool> {
    let from = v.ev(e, w.f.origin)?;
    v.set_ev(e, w.f.origin, add(from, by))?;
    link(v, w, e)?;
    let mut moved = vec![];
    let mut b = 0;
    while b + 1 < v.edict_count() {
        b += 1;
        let kind = v.ef(b, w.f.movetype)?;
        if !v.alive(b) || [PUSH, NONE, NOCLIP].iter().any(|&k| kind == k as f32) {
            continue;
        }
        let fl = flags(v, w, b)?;
        let riding = fl & ONGROUND != 0 && v.who(b, w.f.groundentity)? == e;
        if !riding {
            let (lo, hi) = (v.ev(e, w.f.absmin)?, v.ev(e, w.f.absmax)?);
            let (a, c) = (v.ev(b, w.f.absmin)?, v.ev(b, w.f.absmax)?);
            if (0..3).any(|i| a[i] >= hi[i] || c[i] <= lo[i]) {
                continue;
            }
        }
        let p = v.ev(b, w.f.origin)?;
        let solid = v.ef(e, w.f.solid)?;
        v.set_ef(e, w.f.solid, 0.)?;
        let was_stuck = stuck(v, w, b)?;
        v.set_ef(e, w.f.solid, solid)?;
        // A player touching a wall or another player counts as stuck: freed by a hair, or the door would go through him.
        let nudged = was_stuck
            && b <= CLIENTS
            && v.ef(b, w.f.solid)? == 3.
            && (riding || reaches(v, w, e, b)?)
            && nudge(v, w, e, b)?;
        if was_stuck && !nudged {
            continue;
        }
        let clear = !riding && !stuck(v, w, b)?;
        if clear && !nudged {
            continue;
        }
        if kind != WALK as f32 {
            set_flags(v, w, b, fl & !ONGROUND)?
        }
        if clear {
            moved.push((b, p)); // the nudge alone took him out of the way
            continue;
        }
        let there = add(v.ev(b, w.f.origin)?, by);
        v.set_ev(b, w.f.origin, there)?;
        if !stuck(v, w, b)? {
            moved.push((b, p));
            link(v, w, b)?;
            continue;
        }
        v.set_ev(b, w.f.origin, sub(there, by))?;
        if !stuck(v, w, b)? {
            if nudged {
                moved.push((b, p))
            }
            continue; // fine where it was
        }
        moved.push((b, p));
        let (mut min, max) = bounds(v, w, b)?;
        if min[0] == max[0] {
            link(v, w, b)?;
            continue;
        }
        if matches!(v.ef(b, w.f.solid)? as i32, 0 | 1) {
            // A body: crushed to a point.
            min[0] = 0.;
            min[1] = 0.;
            v.set_ev(b, w.f.mins, min)?;
            v.set_ev(b, w.f.maxs, min)?;
            link(v, w, b)?;
            continue;
        }
        v.set_ev(e, w.f.origin, from)?;
        link(v, w, e)?;
        let f = v.ei(e, w.f.blocked)?;
        if f != 0 {
            call(v, w, e, b, Call::Blocked(f))?
        }
        for (b, p) in moved {
            v.set_ev(b, w.f.origin, p)?;
            link(v, w, b)?
        }
        return Ok(false);
    }
    Ok(true)
}
fn pusher(v: &mut impl Game, w: &mut World, e: i32) -> Result<()> {
    let old = v.ef(e, w.f.ltime)?;
    let due = v.ef(e, w.f.nextthink)?;
    let dt = if f64::from(due) < f64::from(old) + w.frametime {
        (due - old).max(0.)
    } else {
        w.frametime as f32
    };
    if dt != 0. {
        let by = v.ev(e, w.f.velocity)?;
        if by == [0.; 3] || push(v, w, e, by.map(|x| x * dt))? {
            v.set_ef(e, w.f.ltime, v.ef(e, w.f.ltime)? + dt)?
        }
    }
    if due > old && due <= v.ef(e, w.f.ltime)? {
        let from = v.ev(e, w.f.origin)?;
        v.set_ef(e, w.f.nextthink, 0.)?;
        v.set_f(w.g.time, w.time as f32)?;
        call(v, w, e, 0, Call::Think(v.ei(e, w.f.think)?))?;
        if !v.alive(e) {
            return Ok(());
        }
        let by = sub(v.ev(e, w.f.origin)?, from);
        if f64::from(dot(by, by).sqrt()) > 1. / 64. {
            v.set_ev(e, w.f.origin, from)?;
            push(v, w, e, by)?;
        }
    }
    Ok(())
}
fn step(v: &mut impl Game, w: &mut World, e: i32) -> Result<()> {
    if flags(v, w, e)? & (ONGROUND | FLY | SWIM) == 0 {
        let hard = f64::from(v.ev(e, w.f.velocity)?[2]) < f64::from(w.movevars[0]) * -0.1;
        gravity(v, w, e)?;
        check_velocity(v, w, e)?;
        let mode = if v.ef(e, w.f.solid)? == 0. {
            NO_MONSTERS
        } else {
            NORMAL
        };
        fly_move(v, w, e, mode)?;
        relink(v, w, e)?;
        if hard && flags(v, w, e)? & ONGROUND != 0 {
            builtins::start_sound(v, w, e, 0, b"demon/dland2.wav", 255, 1.)?
        }
    }
    if think(v, w, e)? {
        water(v, w, e)?
    }
    Ok(())
}
fn toss(v: &mut impl Game, w: &mut World, e: i32) -> Result<()> {
    if !think(v, w, e)? {
        return Ok(());
    }
    let mut fl = flags(v, w, e)?;
    if v.ev(e, w.f.velocity)?[2] > 0. {
        fl &= !ONGROUND;
        set_flags(v, w, e, fl)?
    }
    if fl & ONGROUND != 0 {
        return Ok(());
    }
    check_velocity(v, w, e)?;
    let kind = v.ef(e, w.f.movetype)?;
    if kind != PLAYER_FLY as f32 && kind != FLYMISSILE as f32 {
        gravity(v, w, e)?
    }
    let dt = w.frametime as f32;
    let angles = along(v.ev(e, w.f.angles)?, dt, v.ev(e, w.f.avelocity)?);
    v.set_ev(e, w.f.angles, angles)?;
    let end = add(v.ev(e, w.f.origin)?, v.ev(e, w.f.velocity)?.map(|x| x * dt));
    let mode = if kind == FLYMISSILE as f32 {
        MISSILE
    } else {
        mode_of(v, w, e)?
    };
    let t = sweep(v, w, e, end, mode)?;
    v.set_ev(e, w.f.origin, t.endpos)?;
    relink(v, w, e)?;
    if let Some(other) = t.ent {
        impact(v, w, e, other as i32)?
    }
    if t.fraction == 1. || !v.alive(e) {
        return Ok(());
    }
    let bounce = v.ef(e, w.f.movetype)? == BOUNCE as f32;
    let over = if bounce { 1.5 } else { 1. };
    let speed = clip(v.ev(e, w.f.velocity)?, t.normal, over);
    v.set_ev(e, w.f.velocity, speed)?;
    if t.normal[2] > 0.7 && (speed[2] < 60. || !bounce) {
        ground(v, w, e, &t)?;
        v.set_ev(e, w.f.velocity, [0.; 3])?;
        v.set_ev(e, w.f.avelocity, [0.; 3])?
    }
    water(v, w, e)
}
fn entity(v: &mut impl Game, w: &mut World, e: i32) -> Result<()> {
    if w.edict(e).ran == w.time {
        return Ok(());
    }
    w.edict(e).ran = w.time;
    match v.ef(e, w.f.movetype)? as i32 {
        PUSH => pusher(v, w, e),
        NONE | LOCK => think(v, w, e).map(|_| ()),
        NOCLIP => {
            if think(v, w, e)? {
                let dt = w.frametime as f32;
                for (at, by) in [(w.f.angles, w.f.avelocity), (w.f.origin, w.f.velocity)] {
                    v.set_ev(e, at, along(v.ev(e, at)?, dt, v.ev(e, by)?))?
                }
                link(v, w, e)?
            }
            Ok(())
        }
        STEP => step(v, w, e),
        TOSS | BOUNCE | PLAYER_FLY | FLYMISSILE => toss(v, w, e),
        kind => Err(VmError(format!("bad movetype {kind}"))),
    }
}
/// A missile fired now flies at once, a twentieth of a second.
fn new_missile(v: &mut impl Game, w: &mut World) -> Result<()> {
    if w.g.newmis < 0 || v.i(w.g.newmis)? == 0 {
        return Ok(());
    }
    let e = v.one(w.g.newmis)?;
    v.set_i(w.g.newmis, 0)?;
    let saved = std::mem::replace(&mut w.frametime, 0.05);
    let result = entity(v, w, e);
    w.frametime = saved;
    result
}
/// One frame of everything but the players.
pub(super) fn run<G: Game>(v: &mut G, w: &mut World) -> Result<()> {
    v.set_f(w.g.frametime, w.frametime as f32)?;
    v.set_f(w.g.time, w.time as f32)?;
    call(v, w, 0, 0, Call::Frame(false))?;
    let retouch = |v: &G, w: &World| {
        if w.g.force_retouch < 0 {
            Ok(0.)
        } else {
            v.f(w.g.force_retouch)
        }
    };
    let mut e = 0;
    while e < v.edict_count() {
        if v.alive(e) {
            if retouch(v, w)? != 0. {
                relink(v, w, e)?
            }
            if !(1..=CLIENTS).contains(&e) {
                entity(v, w, e)?;
                new_missile(v, w)?
            }
        }
        e += 1
    }
    let left = retouch(v, w)?;
    if left != 0. {
        v.set_f(w.g.force_retouch, left - 1.)?
    }
    Ok(())
}
impl<G: Game> Server<G> {
    /// One command of a player.
    pub fn usercmd(&mut self, e: i32, cmd: Usercmd) -> Result<()> {
        self.packet(e, &[cmd])
    }
    /// The commands of one packet of a player, oldest first.
    pub fn packet(&mut self, e: i32, cmds: &[Usercmd]) -> Result<()> {
        let i = slot(e)?;
        let Self { vm: v, world: w } = self;
        let mut touched = vec![];
        for &(mut cmd) in cmds {
            if !(0..=255).contains(&cmd.msec) || !cmd.angles.iter().all(|x| x.is_finite()) {
                return Err(error("bad usercmd"));
            }
            cmd.side = w.strafe[i].next(cmd.side, w.safe_strafe);
            run_cmd(v, w, e, cmd, &mut touched, (false, true))?
        }
        undisturbed(v, w, e, Call::PostThink)?;
        new_missile(v, w)?;
        if let Some(&cmd) = cmds.last() {
            self.heard_from(e, cmd)?
        }
        Ok(())
    }
}
impl<G: Game> Server<G> {
    /// The computer players, 77 times a second: the rules decide, then each one moves.
    pub(super) fn run_bots(&mut self) -> Result<()> {
        let w = &mut self.world;
        let rate = f64::from(w.cvars.get(b"maxfps"));
        let needed = 1.
            / if (20. ..=1000.).contains(&rate) {
                rate
            } else {
                77.
            };
        let (last, left) = w.bot_time;
        let left = if last == 0. {
            needed
        } else {
            left + w.time - last
        };
        w.bot_time = (w.time, left);
        if left < needed {
            return Ok(());
        }
        w.bot_time.1 -= needed;
        w.frametime = needed;
        self.vm.set_f(w.g.frametime, needed as f32)?;
        self.vm.set_f(w.g.time, w.time as f32)?;
        call(&mut self.vm, w, 0, 0, Call::Frame(true))?;
        for i in 0..CLIENTS {
            let Some(cmd) = self.world.bots[i as usize] else {
                continue;
            };
            self.packet(i + 1, &[cmd])?;
            if let Some(cmd) = &mut self.world.bots[i as usize] {
                *cmd = Usercmd::default()
            }
        }
        Ok(())
    }
}
/// A think of the player. A program that zeroes only the speed down of one standing on something (KTeams) is not heard:
/// that speed is the fall the movement needs to see.
fn undisturbed(v: &mut impl Game, w: &mut World, e: i32, f: Call) -> Result<()> {
    let standing = flags(v, w, e)? & ONGROUND != 0;
    let before = v.ev(e, w.f.velocity)?;
    about(v, w, e, f)?;
    let after = v.ev(e, w.f.velocity)?;
    if standing && before[2] < 0. && after == [before[0], before[1], 0.] {
        v.set_ev(e, w.f.velocity, before)?
    }
    Ok(())
}
fn run_cmd(
    v: &mut impl Game,
    w: &mut World,
    e: i32,
    mut cmd: Usercmd,
    touched: &mut Vec<i32>,
    // A computer player that bumped into something tries another way, which it can choose for a whole command only.
    (again, whole): (bool, bool),
) -> Result<()> {
    if cmd.msec > 50 {
        cmd.msec /= 2;
        run_cmd(v, w, e, cmd, touched, (again, false))?;
        cmd.impulse = 0;
        return run_cmd(v, w, e, cmd, touched, (again, false));
    }
    let i = slot(e)?;
    for (f, bit) in [(w.f.button0, 0), (w.f.button2, 1), (w.f.button1, 2)] {
        v.set_ef(e, f, f32::from(cmd.buttons >> bit & 1))?
    }
    if cmd.impulse != 0 {
        v.set_ef(e, w.f.impulse, f32::from(cmd.impulse))?
    }
    let asked = [cmd.forward, cmd.side, cmd.up].map(f32::from);
    v.set_ev(e, w.f.movement, asked)?;
    cmd.angles[0] = cmd.angles[0].clamp(-70., 80.);
    let fixed = v.ef(e, w.f.fixangle)? != 0.;
    if !fixed && !again {
        v.set_ev(e, w.f.v_angle, cmd.angles)?
    }
    if v.ef(e, w.f.health)? > 0. {
        let mut angles = v.ev(e, w.f.angles)?;
        if !fixed {
            let view = v.ev(e, w.f.v_angle)?;
            angles = [-view[0] / 3., view[1], 0.]
        }
        angles[2] = 0.;
        v.set_ev(e, w.f.angles, angles)?
    }
    w.frametime = f64::from(cmd.msec) * 0.001;
    v.set_f(w.g.frametime, w.frametime as f32)?;
    if !again {
        undisturbed(v, w, e, Call::PreThink)?;
        think(v, w, e)?;
    }

    let shift = sub(v.ev(e, w.f.mins)?, PLAYER_MINS);
    let kind = v.ef(e, w.f.movetype)? as i32;
    let mut state = PmoveState {
        origin: add(v.ev(e, w.f.origin)?, shift),
        velocity: v.ev(e, w.f.velocity)?,
        waterjumptime: v.ef(e, w.f.teleport_time)?,
        onground: flags(v, w, e)? & ONGROUND != 0,
        kind: match kind {
            PLAYER_FLY => PmType::Fly,
            NONE | LOCK => PmType::None,
            _ if v.ef(e, w.f.health)? <= 0. => PmType::Dead,
            _ => PmType::Normal,
        },
        ..w.players[i]
    };
    let (ents, ids) = solids(v, w, e, state.origin)?;
    if state.velocity[2] == -270. && cmd.buttons & 2 != 0 {
        state.jump_held = true // the broken ankle of KTeams
    }
    let mut mv = pmove::Movevars::from(w.movevars);
    if w.f.gravity >= 0 {
        mv.entgravity = v.ef(e, w.f.gravity)?
    }
    if w.f.maxspeed >= 0 {
        mv.maxspeed = v.ef(e, w.f.maxspeed)?
    }
    let mut u = pmove_cmd(&cmd, cmd.msec as f32);
    let mut met = vec![];
    if kind == NOCLIP {
        u.angles = v.ev(e, w.f.v_angle)?;
        pmove::spectator_move(&mv, &u, &mut state.origin, &mut state.velocity);
        state.onground = false
    } else {
        let blocked = pmove::server_move(&w.collision, &ents, &mv, &u, &mut state, &mut met);
        let call_back = v.ei(e, w.f.blocked)?;
        if blocked != 0 && !again && call_back != 0 && w.bots[i].is_some() {
            // Nothing of this move counts: the rules see where it led, and may ask for another.
            v.set_one(w.g.this, e)?;
            v.set_v(w.g.trace_endpos, sub(state.origin, shift))?;
            v.set_v(w.g.trace_plane_normal, state.velocity)?;
            let mut fl = flags(v, w, e)? & !ONGROUND;
            if state.onground {
                fl |= ONGROUND;
                let floor = state.ground.and_then(|i| ids.get(i)).copied();
                v.set_one(w.g.trace_ent, floor.unwrap_or_default())?
            }
            v.set_f(w.g.trace_allsolid, fl as f32)?;
            v.run(w, Call::Blocked(call_back))?;
            let other = w.bots[i].filter(|_| whole).unwrap_or(cmd);
            return run_cmd(v, w, e, other, touched, (true, whole));
        }
    }
    w.players[i] = state;
    v.set_ef(e, w.f.teleport_time, state.waterjumptime)?;
    v.set_ef(e, w.f.waterlevel, f32::from(state.waterlevel))?;
    v.set_ef(e, w.f.watertype, state.watertype as f32)?;
    let fl = flags(v, w, e)? & !ONGROUND;
    if state.onground {
        let floor = state.ground.and_then(|i| ids.get(i)).copied();
        v.set_who(e, w.f.groundentity, floor.unwrap_or_default())?;
        set_flags(v, w, e, fl | ONGROUND)?
    } else {
        set_flags(v, w, e, fl)?
    }
    v.set_ev(e, w.f.origin, sub(state.origin, shift))?;
    v.set_ev(e, w.f.velocity, state.velocity)?;
    if !matches!(kind, NONE | LOCK) {
        v.set_ev(e, w.f.v_angle, cmd.angles)? // the way it went, even while the game holds the view
    }
    if v.ef(e, w.f.solid)? == 0. {
        return Ok(());
    }
    relink(v, w, e)?;
    for other in met.into_iter().filter_map(|i| ids.get(i).copied()) {
        let f = v.ei(other, w.f.touch)?;
        if f != 0 && !touched.contains(&other) {
            call(v, w, other, e, Call::Touch(f))?;
            touched.push(other)
        }
    }
    Ok(())
}
