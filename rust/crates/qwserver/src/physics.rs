use super::*;
use area::*;
use qwcore::{
    client::prediction::pmove_cmd,
    proto::protocol::Usercmd,
    world::{
        collision::PLAYER_MINS,
        pmove::{self, PmType, PmoveState},
    },
};

// The native game module in stage 20 can dispatch the same game callbacks here.
pub(super) fn call(v: &mut Game, w: &mut World, e: i32, other: i32, f: i32) -> Result<()> {
    if f == 0 {
        return Ok(());
    }
    let a = v.global(b"self");
    let b = v.global(b"other");
    let saved = (v.i(a)?, v.i(b)?);
    v.set_i(a, e)?;
    v.set_i(b, other)?;
    let result = v.call(&mut Context::new(w), f, 0);
    v.set_i(a, saved.0)?;
    v.set_i(b, saved.1)?;
    result
}
fn think(v: &mut Game, w: &mut World, e: i32, dt: f32) -> Result<()> {
    let next = v.field(b"nextthink");
    for _ in 0..128 {
        let t = v.ef(e, next)?;
        if t <= 0. || f64::from(t) > w.time + f64::from(dt) {
            return Ok(());
        }
        let t = t.max(w.time as f32);
        v.set_ef(e, next, 0.)?;
        v.set_f(v.global(b"time"), t)?;
        call(v, w, e, 0, v.ei(e, v.field(b"think"))?)?;
        if !v.alive(e) || v.ef(e, next)? <= t {
            return Ok(());
        }
    }
    Err(error("think limit"))
}
fn touch(v: &mut Game, w: &mut World, e: i32, other: i32) -> Result<()> {
    if v.alive(e) && v.ef(e, v.field(b"solid"))? != 0. {
        v.set_f(v.global(b"time"), w.time as f32)?;
        call(v, w, e, other, v.ei(e, v.field(b"touch"))?)?
    }
    Ok(())
}
fn overlaps(v: &Game, e: i32, b: i32) -> Result<bool> {
    let min = v.field(b"absmin");
    let max = v.field(b"absmax");
    let (a, c) = (v.ev(e, min)?, v.ev(e, max)?);
    let (d, f) = (v.ev(b, min)?, v.ev(b, max)?);
    Ok((0..3).all(|i| a[i] <= f[i] && c[i] >= d[i]))
}
pub(super) fn relink(v: &mut Game, w: &mut World, e: i32) -> Result<()> {
    link(v, w, e)?;
    if v.ef(e, v.field(b"solid"))? == 0. {
        return Ok(());
    }
    for b in query(
        v,
        w,
        v.ev(e, v.field(b"absmin"))?,
        v.ev(e, v.field(b"absmax"))?,
        Query::Triggers,
    )? {
        if e != b && v.alive(e) && v.alive(b) && v.ef(b, v.field(b"solid"))? == 1. {
            touch(v, w, b, e)?
        }
    }
    Ok(())
}
fn push(v: &mut Game, w: &mut World, e: i32, dt: f32) -> Result<()> {
    let lt = v.field(b"ltime");
    let old = v.ef(e, lt)?;
    let nt = v.field(b"nextthink");
    let next = v.ef(e, nt)?;
    let dt = dt.min((next - old).max(0.));
    let org = v.field(b"origin");
    let d = v.ev(e, v.field(b"velocity"))?.map(|x| x * dt);
    if d != [0.; 3] {
        let mut moved = vec![(e, v.ev(e, org)?)];
        v.set_ev(e, org, add(moved[0].1, d))?;
        link(v, w, e)?;
        let candidates = 1..v.edict_count();
        for node in &mut w.links {
            node.retain(|&id| id != e);
        }
        for b in candidates {
            if b == e || !v.alive(b) || matches!(v.ef(b, v.field(b"movetype"))? as i32, 0 | 7 | 8) {
                continue;
            }
            let standing = v.ef(b, v.field(b"flags"))? as i32 & 512 != 0
                && v.ei(b, v.field(b"groundentity"))? == e;
            if !standing && !overlaps(v, e, b)? {
                continue;
            }
            let p = v.ev(b, org)?;
            let hit = trace(v, w, b, p, add(p, d), bounds(v, b)?, NORMAL)?;
            if hit.fraction < 1. && v.ef(b, v.field(b"solid"))? > 1. {
                for (id, pos) in moved {
                    v.set_ev(id, org, pos)?;
                    link(v, w, id)?
                }
                return call(v, w, e, b, v.ei(e, v.field(b"blocked"))?);
            }
            moved.push((b, p));
            v.set_ev(b, org, hit.endpos)?;
            relink(v, w, b)?
        }
        link(v, w, e)?
    }
    v.set_ef(e, lt, old + dt)?;
    if next > old && next <= old + dt {
        v.set_ef(e, nt, 0.)?;
        call(v, w, e, 0, v.ei(e, v.field(b"think"))?)?
    }
    Ok(())
}
pub(super) fn run(v: &mut Game, w: &mut World, dt: f32) -> Result<()> {
    let org = v.field(b"origin");
    let vel = v.field(b"velocity");
    let flags = v.field(b"flags");
    let mut e = CLIENTS;
    while e + 1 < v.edict_count() {
        e += 1;
        if !v.alive(e) {
            continue;
        }
        let kind = v.ef(e, v.field(b"movetype"))? as i32;
        if kind == 7 {
            push(v, w, e, dt)?;
            continue;
        }
        if kind != 4 {
            think(v, w, e, dt)?
        }
        if !v.alive(e) || matches!(kind, 0 | 15) {
            continue;
        }
        let mut speed = v.ev(e, vel)?.map(|x| x.clamp(-2000., 2000.));
        let mut fl = v.ef(e, flags)? as i32;
        if kind != 4 && speed[2] > 0. {
            fl &= !512;
            v.set_ef(e, flags, fl as f32)?
        }
        if kind == 4 && fl & 515 != 0 {
            think(v, w, e, dt)?;
            continue;
        }
        if kind != 8 && fl & 512 != 0 {
            continue;
        }
        if matches!(kind, 4 | 6 | 10) {
            speed[2] -= w.movevars[0] * dt
        }
        v.set_ev(e, vel, speed)?;
        let ang = v.field(b"angles");
        if kind != 4 {
            v.set_ev(
                e,
                ang,
                add(
                    v.ev(e, ang)?,
                    v.ev(e, v.field(b"avelocity"))?.map(|x| x * dt),
                ),
            )?
        }
        let mut left = dt;
        for _ in 0..4 {
            let p = v.ev(e, org)?;
            let end = add(p, speed.map(|x| x * left));
            if kind == 8 {
                v.set_ev(e, org, end)?;
                link(v, w, e)?;
                break;
            }
            let t = trace(
                v,
                w,
                e,
                p,
                end,
                bounds(v, e)?,
                if kind == 9 {
                    MISSILE
                } else if v.ef(e, v.field(b"solid"))? <= 1. {
                    NO_MONSTERS
                } else {
                    NORMAL
                },
            )?;
            v.set_ev(e, org, t.endpos)?;
            relink(v, w, e)?;
            if !v.alive(e) || t.fraction == 1. {
                break;
            }
            let other = t.ent.unwrap_or_default() as i32;
            touch(v, w, e, other)?;
            touch(v, w, other, e)?;
            if !v.alive(e) {
                break;
            }
            speed = v.ev(e, vel)?;
            let backoff = dot(speed, t.normal) * if kind == 10 { 1.5 } else { 1. };
            speed = sub(speed, t.normal.map(|x| x * backoff))
                .map(|x| if x.abs() < 0.1 { 0. } else { x });
            if t.normal[2] > 0.7 && (kind != 10 || speed[2] < 60.) {
                ground(v, e, &t)?;
                if kind != 4 {
                    speed = [0.; 3];
                    v.set_ev(e, v.field(b"avelocity"), [0.; 3])?
                }
            }
            v.set_ev(e, vel, speed)?;
            if kind != 4 || t.allsolid {
                break;
            }
            left -= left * t.fraction;
        }
        if kind == 4 && v.alive(e) {
            think(v, w, e, dt)?
        }
    }
    Ok(())
}
impl Server {
    pub fn usercmd(&mut self, e: i32, mut cmd: Usercmd) -> Result<()> {
        let i = slot(e)?;
        if !(0..=255).contains(&cmd.msec) || !cmd.angles.iter().all(|x| x.is_finite()) {
            return Err(error("bad usercmd"));
        }
        let Self { vm: v, world: w } = self;
        cmd.side = w.strafe[i].next(cmd.side, w.safe_strafe);
        run_cmd(v, w, e, cmd)?;
        call(v, w, e, 0, v.function(b"PlayerPostThink"))
    }
}
fn run_cmd(v: &mut Game, w: &mut World, e: i32, mut cmd: Usercmd) -> Result<()> {
    if cmd.msec > 50 {
        cmd.msec /= 2;
        run_cmd(v, w, e, cmd)?;
        cmd.impulse = 0;
        return run_cmd(v, w, e, cmd);
    }
    let i = slot(e)?;
    let dt = cmd.msec as f32 * 0.001;
    v.set_f(v.global(b"time"), w.time as f32)?;
    v.set_f(v.global(b"frametime"), dt)?;
    if v.ef(e, v.field(b"fixangle"))? == 0. {
        v.set_ev(e, v.field(b"v_angle"), cmd.angles)?;
        if v.ef(e, v.field(b"health"))? > 0. {
            v.set_ev(
                e,
                v.field(b"angles"),
                [-cmd.angles[0] / 3., cmd.angles[1], 0.],
            )?;
        }
    }
    for (key, bit) in [("button0", 0), ("button2", 1), ("button1", 2)] {
        v.set_ef(
            e,
            v.field(key.as_bytes()),
            f32::from(cmd.buttons >> bit & 1),
        )?
    }
    if cmd.impulse != 0 {
        v.set_ef(e, v.field(b"impulse"), f32::from(cmd.impulse))?
    }
    call(v, w, e, 0, v.function(b"PlayerPreThink"))?;
    think(v, w, e, dt)?;
    let (ents, ids) = solids(v, w, e)?;
    let shift = sub(bounds(v, e)?.0, PLAYER_MINS);
    let org = v.field(b"origin");
    let vel = v.field(b"velocity");
    let flags = v.field(b"flags");
    let fl = v.ef(e, flags)? as i32;
    let mut state = PmoveState {
        origin: add(v.ev(e, org)?, shift),
        velocity: v.ev(e, vel)?,
        onground: fl & 512 != 0,
        kind: match v.ef(e, v.field(b"movetype"))? as i32 {
            5 => PmType::Fly,
            0 | 15 => PmType::None,
            _ if v.ef(e, v.field(b"health"))? <= 0. => PmType::Dead,
            _ => PmType::Normal,
        },
        ..w.players[i]
    };
    if v.field(b"teleport_time") >= 0 {
        state.waterjumptime = v.ef(e, v.field(b"teleport_time"))?
    }
    let mut mv = pmove::Movevars::from(w.movevars);
    let gravity = v.ef(e, v.field(b"gravity"))?;
    if gravity != 0. {
        mv.entgravity = gravity
    }
    let maxspeed = v.ef(e, v.field(b"maxspeed"))?;
    if maxspeed > 0. {
        mv.maxspeed = maxspeed
    }
    cmd.angles = v.ev(e, v.field(b"v_angle"))?;
    let u = pmove_cmd(&cmd, cmd.msec as f32);
    if v.ef(e, v.field(b"movetype"))? == 8. {
        pmove::spectator_move(&mv, &u, &mut state.origin, &mut state.velocity)
    } else {
        pmove::player_move(&w.collision, &ents, &mv, &u, &mut state)
    }
    w.players[i] = state;
    v.set_ef(e, v.field(b"teleport_time"), state.waterjumptime)?;
    v.set_ev(e, org, sub(state.origin, shift))?;
    v.set_ev(e, vel, state.velocity)?;
    v.set_ef(
        e,
        flags,
        ((fl & !512) | if state.onground { 512 } else { 0 }) as f32,
    )?;
    v.set_ef(e, v.field(b"waterlevel"), f32::from(state.waterlevel))?;
    v.set_ef(e, v.field(b"watertype"), state.watertype as f32)?;
    let floor = state
        .ground
        .and_then(|i| ids.get(i))
        .copied()
        .unwrap_or_default();
    v.set_ei(e, v.field(b"groundentity"), floor)?;
    relink(v, w, e)?;
    if floor != 0 {
        touch(v, w, floor, e)?
    }
    Ok(())
}
