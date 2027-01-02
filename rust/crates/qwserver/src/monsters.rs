//! How monsters walk (`sv_move.c`) and turn.
use super::*;
use area::*;
use physics::{FLY, NOTARGET, ONGROUND, PARTIALGROUND, SWIM, flags, set_flags};

const STEP: f32 = 18.;

/// An angle as the network has it: one of 65536.
fn anglemod(a: f32) -> f32 {
    let turn = (f64::from(a) * (65536. / 360.)) as i32 & 65535;
    (360. / 65536. * f64::from(turn)) as f32
}
/// So far in the direction `yaw`.
pub(super) fn ahead(yaw: f32, distance: f32) -> Vec3 {
    let yaw = f64::from((f64::from(yaw) * std::f64::consts::PI * 2. / 360.) as f32);
    let far = f64::from(distance);
    [(yaw.cos() * far) as f32, (yaw.sin() * far) as f32, 0.]
}
/// Turns towards `ideal_yaw`, no more than `yaw_speed`.
pub(super) fn change_yaw(v: &mut impl Game, w: &World, e: i32) -> Result<()> {
    let mut angles = v.ev(e, w.f.angles)?;
    let current = anglemod(angles[1]);
    let ideal = v.ef(e, w.f.ideal_yaw)?;
    let speed = v.ef(e, w.f.yaw_speed)?;
    if current == ideal {
        return Ok(());
    }
    let mut by = ideal - current;
    if ideal > current {
        if by >= 180. {
            by -= 360.
        }
    } else if by <= -180. {
        by += 360.
    }
    by = if by > 0. {
        if by > speed { speed } else { by }
    } else if by < -speed {
        -speed
    } else {
        by
    };
    angles[1] = anglemod(current + by);
    v.set_ev(e, w.f.angles, angles)
}
fn try_way(v: &impl Game, w: &World, e: i32, from: Vec3, to: Vec3) -> Result<Trace> {
    trace(v, w, e, from, to, bounds(v, w, e)?, NORMAL)
}
/// One step of something that walks, flies or swims. Nothing moves when it cannot be done.
pub(super) fn walk<G: Game>(
    v: &mut G,
    w: &mut World,
    e: i32,
    by: Vec3,
    relink: bool,
) -> Result<bool> {
    let from = v.ev(e, w.f.origin)?;
    let fl = flags(v, w, e)?;
    let done = |v: &mut G, w: &mut World| {
        if relink {
            physics::relink(v, w, e)?
        }
        Ok(true)
    };
    if fl & (SWIM | FLY) != 0 {
        // Once also up or down to the enemy's height, then flat.
        let enemy = v.who(e, w.f.enemy)?;
        for flat in [false, true] {
            let mut to = add(from, by);
            if !flat && enemy != 0 {
                let above = from[2] - v.ev(enemy, w.f.origin)?[2];
                if above > 40. {
                    to[2] -= 8.
                }
                if above < 30. {
                    to[2] += 8.
                }
            }
            let t = try_way(v, w, e, from, to)?;
            if t.fraction == 1. {
                if fl & SWIM != 0 && w.collision.point_contents(&t.endpos) == -1 {
                    return Ok(false); // out of the water
                }
                v.set_ev(e, w.f.origin, t.endpos)?;
                return done(v, w);
            }
            if enemy == 0 {
                break;
            }
        }
        return Ok(false);
    }
    // Down from a step above the place it wants to be.
    let mut to = add(from, by);
    to[2] += STEP;
    let end = [to[0], to[1], to[2] - STEP * 2.];
    let mut t = try_way(v, w, e, to, end)?;
    if t.allsolid {
        return Ok(false);
    }
    if t.startsolid {
        to[2] -= STEP;
        t = try_way(v, w, e, to, end)?;
        if t.allsolid || t.startsolid {
            return Ok(false);
        }
    }
    let partly = fl & PARTIALGROUND != 0;
    if t.fraction == 1. {
        if !partly {
            return Ok(false); // an edge
        }
        // The ground was pulled out from under it: fall.
        v.set_ev(e, w.f.origin, add(from, by))?;
        done(v, w)?;
        let fl = flags(v, w, e)?;
        set_flags(v, w, e, fl & !ONGROUND)?;
        return Ok(true);
    }
    v.set_ev(e, w.f.origin, t.endpos)?;
    if !bottom(v, w, e)? {
        if partly {
            return done(v, w);
        }
        v.set_ev(e, w.f.origin, from)?;
        return Ok(false);
    }
    if partly {
        set_flags(v, w, e, fl & !PARTIALGROUND)?
    }
    v.set_who(e, w.f.groundentity, t.ent.unwrap_or_default() as i32)?;
    done(v, w)
}
/// Turns that way and steps; a step while still looking elsewhere is taken back, but counts.
fn step(v: &mut impl Game, w: &mut World, e: i32, yaw: f32, distance: f32) -> Result<bool> {
    v.set_ef(e, w.f.ideal_yaw, yaw)?;
    change_yaw(v, w, v.one(w.g.this)?)?;
    let from = v.ev(e, w.f.origin)?;
    let stepped = walk(v, w, e, ahead(yaw, distance), false)?;
    if stepped {
        let off = v.ev(e, w.f.angles)?[1] - v.ef(e, w.f.ideal_yaw)?;
        if off > 45. && off < 315. {
            v.set_ev(e, w.f.origin, from)?
        }
    }
    physics::relink(v, w, e)?;
    Ok(stepped)
}
/// Another way to the goal: straight, along one axis, as before, any, or back.
fn new_way(v: &mut impl Game, w: &mut World, e: i32, goal: i32, distance: f32) -> Result<()> {
    let old = anglemod(((v.ef(e, w.f.ideal_yaw)? / 45.) as i32 * 45) as f32);
    let back = anglemod(old - 180.);
    let to = sub(v.ev(goal, w.f.origin)?, v.ev(e, w.f.origin)?);
    let mut x = if to[0] > 10. {
        Some(0.)
    } else if to[0] < -10. {
        Some(180.)
    } else {
        None
    };
    let mut y = if to[1] < -10. {
        Some(270.)
    } else if to[1] > 10. {
        Some(90.)
    } else {
        None
    };
    if let (Some(x), Some(y)) = (x, y) {
        // 215 and not 225, as it always was.
        let yaw = match (x == 0., y == 90.) {
            (true, true) => 45.,
            (true, false) => 315.,
            (false, true) => 135.,
            (false, false) => 215.,
        };
        if yaw != back && step(v, w, e, yaw, distance)? {
            return Ok(());
        }
    }
    if v.rand() & 1 != 0 || to[1].abs() > to[0].abs() {
        std::mem::swap(&mut x, &mut y)
    }
    for yaw in [x, y].into_iter().flatten() {
        if yaw != back && step(v, w, e, yaw, distance)? {
            return Ok(());
        }
    }
    if step(v, w, e, old, distance)? {
        return Ok(());
    }
    let clockwise = v.rand() & 1 == 0;
    for turn in 0..8u8 {
        let yaw = 45. * f32::from(if clockwise { 7 - turn } else { turn });
        if yaw != back && step(v, w, e, yaw, distance)? {
            return Ok(());
        }
    }
    if step(v, w, e, back, distance)? {
        return Ok(());
    }
    v.set_ef(e, w.f.ideal_yaw, old)?;
    if !bottom(v, w, e)? {
        let fl = flags(v, w, e)?;
        set_flags(v, w, e, fl | PARTIALGROUND)?
    }
    Ok(())
}
/// `movetogoal`.
pub(super) fn to_goal(v: &mut impl Game, w: &mut World, distance: f32) -> Result<()> {
    let e = v.one(w.g.this)?;
    let goal = v.who(e, w.f.goalentity)?;
    if flags(v, w, e)? & (ONGROUND | FLY | SWIM) == 0 {
        return v.set_f(RETURN, 0.);
    }
    if v.who(e, w.f.enemy)? != 0 {
        let (lo, hi) = (v.ev(e, w.f.absmin)?, v.ev(e, w.f.absmax)?);
        let (a, b) = (v.ev(goal, w.f.absmin)?, v.ev(goal, w.f.absmax)?);
        if (0..3).all(|i| a[i] <= hi[i] + distance && b[i] >= lo[i] - distance) {
            return Ok(()); // the next step hits it
        }
    }
    if v.rand() & 3 == 1 || !step(v, w, e, v.ef(e, w.f.ideal_yaw)?, distance)? {
        new_way(v, w, e, goal, distance)?
    }
    Ok(())
}
/// `droptofloor`.
pub(super) fn drop(v: &mut impl Game, w: &mut World, e: i32) -> Result<bool> {
    let from = v.ev(e, w.f.origin)?;
    let t = try_way(v, w, e, from, [from[0], from[1], from[2] - 256.])?;
    if t.fraction == 1. || t.allsolid {
        return Ok(false);
    }
    v.set_ev(e, w.f.origin, t.endpos)?;
    link(v, w, e)?;
    ground(v, w, e, &t)?;
    Ok(true)
}
/// `checkclient`: a player that may be seen from `self`; another one every tenth of a second.
pub(super) fn check_client(v: &mut impl Game, w: &mut World, e: i32) -> Result<i32> {
    if w.time - w.check.1 >= 0.1 {
        let last = w.check.0.clamp(1, CLIENTS);
        let mut found = last;
        for i in 1..CLIENTS {
            let i = (last - 1 + i) % CLIENTS + 1;
            let gone = !v.alive(i) || v.ef(i, w.f.health)? <= 0.;
            if !gone && flags(v, w, i)? & NOTARGET == 0 {
                found = i;
                break;
            }
        }
        let eye = add(v.ev(found, w.f.origin)?, v.ev(found, w.f.view_ofs)?);
        w.check = (found, w.time, eye)
    }
    let (found, _, eye) = w.check;
    if !v.alive(found) || v.ef(found, w.f.health)? <= 0. {
        return Ok(0);
    }
    let me = add(v.ev(e, w.f.origin)?, v.ev(e, w.f.view_ofs)?);
    if let Some(sight) = &mut w.sight {
        sight.look(eye);
        if !sight.sees_point(me, false) {
            return Ok(0);
        }
    }
    Ok(found)
}
