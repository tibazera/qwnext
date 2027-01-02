use super::*;
use qwcore::world::collision::{PLAYER_BOX, PLAYER_MINS, Physent, Trace};
pub(super) fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}
pub(super) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}
pub(super) fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn bounds(v: &Game, e: i32) -> Result<(Vec3, Vec3)> {
    Ok((v.ev(e, v.field(b"mins"))?, v.ev(e, v.field(b"maxs"))?))
}
pub(super) fn size(v: &mut Game, w: &mut World, e: i32, min: Vec3, max: Vec3) -> Result<()> {
    if (0..3).any(|i| min[i] > max[i]) {
        return Err(error("backwards mins/maxs"));
    }
    v.set_ev(e, v.field(b"mins"), min)?;
    v.set_ev(e, v.field(b"maxs"), max)?;
    v.set_ev(e, v.field(b"size"), sub(max, min))?;
    link(v, w, e)
}
pub(super) fn link(v: &mut Game, w: &mut World, e: i32) -> Result<()> {
    w.links.retain(|&x| x != e);
    if e == 0 || !v.alive(e) {
        return Ok(());
    }
    let org = v.ev(e, v.field(b"origin"))?;
    let (lo, hi) = bounds(v, e)?;
    let pad = if v.ef(e, v.field(b"flags"))? as i32 & 256 != 0 {
        [15., 15., 0.]
    } else {
        [1.; 3]
    };
    v.set_ev(e, v.field(b"absmin"), sub(add(org, lo), pad))?;
    v.set_ev(e, v.field(b"absmax"), add(add(org, hi), pad))?;
    if v.ef(e, v.field(b"solid"))? != 0. {
        w.links.push(e)
    }
    Ok(())
}
pub(super) fn solids(v: &Game, w: &World, pass: i32) -> Result<(Vec<Physent>, Vec<i32>)> {
    let mut list = vec![Physent::default()];
    let mut ids = vec![0];
    for &e in &w.links {
        if !v.alive(e) || e == pass || (pass != 0 && v.ei(e, v.field(b"owner"))? == pass) {
            continue;
        }
        let model = match v.ef(e, v.field(b"solid"))? as i32 {
            4 => (v.ef(e, v.field(b"modelindex"))? as i32).saturating_sub(1),
            2 | 3 => PLAYER_BOX,
            _ => continue,
        };
        list.push(Physent {
            model,
            origin: v.ev(e, v.field(b"origin"))?,
        });
        ids.push(e)
    }
    Ok((list, ids))
}
fn clip_box(start: Vec3, end: Vec3, lo: Vec3, hi: Vec3, t: &mut Trace, e: i32) {
    let d = sub(end, start);
    let mut enter = 0f32;
    let mut exit = 1f32;
    let mut normal = [0.; 3];
    let mut inside = true;
    for i in 0..3 {
        inside &= start[i] >= lo[i] && start[i] < hi[i];
        if d[i] == 0. {
            if start[i] < lo[i] || start[i] >= hi[i] {
                return;
            }
            continue;
        }
        let (near, far) = if d[i] > 0. {
            (lo[i], hi[i])
        } else {
            (hi[i], lo[i])
        };
        let f = (near - start[i]) / d[i];
        if f >= enter {
            enter = f;
            normal = [0.; 3];
            normal[i] = -d[i].signum()
        }
        exit = exit.min((far - start[i]) / d[i]);
        if exit < enter {
            return;
        }
    }
    if inside {
        t.startsolid = true;
        t.allsolid = exit >= 1.;
    } else if normal == [0.; 3] || exit <= 0. {
        return;
    }
    let f = if inside {
        0.
    } else {
        (enter - 0.03125 / dot(normal, d).abs()).max(0.)
    };
    if f < t.fraction {
        t.fraction = f;
        t.normal = normal;
        t.endpos = add(start, d.map(|x| x * f));
        t.ent = Some(e as usize)
    }
}
pub(super) fn trace(
    v: &Game,
    w: &World,
    pass: i32,
    start: Vec3,
    end: Vec3,
    hull: (Vec3, Vec3),
    brushes: bool,
) -> Result<Trace> {
    let (lo, hi) = hull;
    let (mut list, ids) = solids(v, w, pass)?;
    for p in &mut list {
        if p.model == PLAYER_BOX {
            p.model = -1
        }
    }
    let mut t = if hi[0] - lo[0] < 3. {
        w.collision.trace_line(&list, &start, &end)
    } else {
        let offset = sub(PLAYER_MINS, lo);
        let mut hit = w
            .collision
            .trace(&list, &sub(start, offset), &sub(end, offset));
        hit.endpos = add(hit.endpos, offset);
        hit
    };
    t.ent = t.ent.map(|i| ids[i] as usize);
    if !brushes {
        for (p, e) in list.iter().zip(ids) {
            if p.model != -1 || v.ei(pass, v.field(b"owner"))? == e {
                continue;
            }
            let (a, b) = bounds(v, e)?;
            clip_box(
                start,
                end,
                sub(add(p.origin, a), hi),
                sub(add(p.origin, b), lo),
                &mut t,
                e,
            )
        }
    }
    Ok(t)
}
pub(super) fn ground(v: &mut Game, e: i32, t: &Trace) -> Result<()> {
    let flags = v.field(b"flags");
    v.set_ef(e, flags, (v.ef(e, flags)? as i32 | 512) as f32)?;
    v.set_ei(
        e,
        v.field(b"groundentity"),
        t.ent.unwrap_or_default() as i32,
    )
}
pub(super) fn bottom(v: &Game, w: &World, e: i32) -> Result<bool> {
    let p = v.ev(e, v.field(b"origin"))?;
    let (lo, hi) = bounds(v, e)?;
    let (lo, hi) = (add(lo, p), add(hi, p));
    let corners = [
        [lo[0], lo[1]],
        [lo[0], hi[1]],
        [hi[0], lo[1]],
        [hi[0], hi[1]],
    ];
    if corners
        .iter()
        .all(|&[x, y]| w.collision.point_contents(&[x, y, lo[2] - 1.]) == -2)
    {
        return Ok(true);
    }
    let down = |x, y| {
        trace(
            v,
            w,
            e,
            [x, y, lo[2]],
            [x, y, lo[2] - 36.],
            ([0.; 3], [0.; 3]),
            true,
        )
    };
    let mid = down((lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5)?;
    if mid.fraction == 1. {
        return Ok(false);
    }
    for [x, y] in corners {
        let t = down(x, y)?;
        if t.fraction == 1. || mid.endpos[2] - t.endpos[2] > 18. {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) fn walk(v: &mut Game, w: &mut World, e: i32, delta: Vec3, drop: bool) -> Result<bool> {
    let org = v.ev(e, v.field(b"origin"))?;
    let flags = v.ef(e, v.field(b"flags"))? as i32;
    if !drop && flags & 515 == 0 {
        return Ok(false);
    }
    let fly = !drop && flags & 3 != 0;
    let mut start = add(org, delta);
    let mut end = start;
    if fly {
        start = org
    } else if drop {
        end[2] -= 256.
    } else {
        start[2] += 18.;
        end[2] -= 18.
    }
    let mut t = trace(v, w, e, start, end, bounds(v, e)?, false)?;
    if t.startsolid && !drop && !fly {
        start[2] -= 18.;
        t = trace(v, w, e, start, end, bounds(v, e)?, false)?
    }
    if t.allsolid || t.startsolid || (fly && t.fraction < 1.) {
        return Ok(false);
    }
    let origin = v.field(b"origin");
    if fly {
        if flags & 2 != 0 && w.collision.point_contents(&t.endpos) == -1 {
            return Ok(false);
        }
        v.set_ev(e, origin, t.endpos)?;
    } else if t.fraction == 1. {
        if drop || flags & 1024 == 0 {
            return Ok(false);
        }
        v.set_ev(e, origin, add(org, delta))?;
        v.set_ef(e, v.field(b"flags"), (flags & !512) as f32)?;
    } else {
        v.set_ev(e, origin, t.endpos)?;
        if drop {
            ground(v, e, &t)?
        } else if bottom(v, w, e)? {
            v.set_ef(e, v.field(b"flags"), (flags & !1024) as f32)?;
            v.set_ei(
                e,
                v.field(b"groundentity"),
                t.ent.unwrap_or_default() as i32,
            )?;
        } else if flags & 1024 == 0 {
            v.set_ev(e, origin, org)?;
            return Ok(false);
        }
    }
    if drop {
        link(v, w, e)?
    } else {
        physics::relink(v, w, e)?
    }
    Ok(true)
}
