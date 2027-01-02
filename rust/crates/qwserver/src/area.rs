use super::*;
use qwcore::world::collision::{PLAYER_BOX, Physent, Trace};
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
    for node in &mut w.links {
        node.retain(|&x| x != e);
    }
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
        let mut index = 0;
        let (mut min, mut max) = world_bounds(w)?;
        for _ in 0..4 {
            let (axis, dist) = split(min, max);
            if v.ev(e, v.field(b"absmin"))?[axis] > dist {
                min[axis] = dist;
                index = index * 2 + 1;
            } else if v.ev(e, v.field(b"absmax"))?[axis] < dist {
                max[axis] = dist;
                index = index * 2 + 2;
            } else {
                break;
            }
        }
        w.links[index].push(e)
    }
    Ok(())
}
fn world_bounds(w: &World) -> Result<(Vec3, Vec3)> {
    let (lo, hi) = w
        .collision
        .bounds(0)
        .ok_or_else(|| error("missing world"))?;
    Ok((sub(lo, [1.; 3]), add(hi, [1.; 3])))
}
fn split(lo: Vec3, hi: Vec3) -> (usize, f32) {
    let axis = usize::from(hi[0] - lo[0] <= hi[1] - lo[1]);
    (axis, (hi[axis] + lo[axis]) * 0.5)
}

#[derive(PartialEq)]
pub(super) enum Query {
    Triggers,
    Solids,
    Player,
}

pub(super) fn query(v: &Game, w: &World, lo: Vec3, hi: Vec3, kind: Query) -> Result<Vec<i32>> {
    let (min, max) = world_bounds(w)?;
    let mut stack = vec![(0usize, min, max)];
    let mut list = vec![];
    while let Some((index, mut min, mut max)) = stack.pop() {
        for &e in &w.links[index] {
            if !v.alive(e) {
                continue;
            }
            let solid = v.ef(e, v.field(b"solid"))?;
            if solid == 0. || (solid == 1.) != (kind == Query::Triggers) {
                continue;
            }
            let a = v.ev(e, v.field(b"absmin"))?;
            let b = v.ev(e, v.field(b"absmax"))?;
            if (0..3).all(|i| lo[i] <= b[i] && hi[i] >= a[i]) {
                list.push(e);
            }
        }
        if index >= 15 {
            continue;
        }
        let (axis, d) = split(min, max);
        let (low, high) = (min, max);
        min[axis] = d;
        max[axis] = d;
        let above = (index * 2 + 1, min, high);
        let below = (index * 2 + 2, low, max);
        // AddLinksToPmove visits the high child first, SV_AreaEdicts the low one.
        let mut children = [(hi[axis] > d, above), (lo[axis] < d, below)];
        if kind == Query::Player {
            children.reverse();
        }
        for (visit, child) in children {
            if visit {
                stack.push(child)
            }
        }
    }
    Ok(list)
}
pub(super) fn solids(v: &Game, w: &World, pass: i32) -> Result<(Vec<Physent>, Vec<i32>)> {
    let mut list = vec![Physent::default()];
    let mut ids = vec![0];
    let p = v.ev(pass, v.field(b"origin"))?;
    for e in query(v, w, sub(p, [256.; 3]), add(p, [256.; 3]), Query::Player)? {
        if list.len() == 2048 {
            break;
        }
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
pub(super) const NORMAL: i32 = 0;
pub(super) const NO_MONSTERS: i32 = 1;
pub(super) const MISSILE: i32 = 2;

pub(super) fn trace(
    v: &Game,
    w: &World,
    pass: i32,
    start: Vec3,
    end: Vec3,
    hull: (Vec3, Vec3),
    mode: i32,
) -> Result<Trace> {
    let (lo, hi) = hull;
    let mut t = w
        .collision
        .trace_model(0, [0.; 3], lo, hi, start, end)
        .ok_or_else(|| error("missing world"))?;
    if t.fraction < 1. || t.startsolid {
        t.ent = Some(0)
    }
    let expanded = if mode & MISSILE != 0 {
        ([-15.; 3], [15.; 3])
    } else {
        hull
    };
    let min = std::array::from_fn(|i| start[i].min(end[i]) + expanded.0[i] - 1.);
    let max = std::array::from_fn(|i| start[i].max(end[i]) + expanded.1[i] + 1.);
    for e in query(v, w, min, max, Query::Solids)? {
        if t.allsolid {
            break;
        }
        let brush = v.ef(e, v.field(b"solid"))? == 4.;
        if e == pass || (!brush && mode & NO_MONSTERS != 0) {
            continue;
        }
        if pass != 0
            && (v.ei(pass, v.field(b"owner"))? == e
                || v.ei(e, v.field(b"owner"))? == pass
                || (v.ev(pass, v.field(b"size"))?[0] != 0. && v.ev(e, v.field(b"size"))?[0] == 0.))
        {
            continue;
        }
        let (lo, hi) = if v.ef(e, v.field(b"flags"))? as i32 & 32 != 0 {
            expanded
        } else {
            hull
        };
        let p = v.ev(e, v.field(b"origin"))?;
        let mut hit = if brush {
            let model = v.ef(e, v.field(b"modelindex"))? as usize;
            model
                .checked_sub(1)
                .and_then(|i| w.collision.trace_model(i, p, lo, hi, start, end))
                .ok_or_else(|| error("bad brush model"))?
        } else {
            let (a, b) = bounds(v, e)?;
            let mut hit = Collision::trace_box(sub(a, hi), sub(b, lo), sub(start, p), sub(end, p));
            hit.endpos = add(hit.endpos, p);
            hit
        };
        t.startsolid |= hit.startsolid;
        if hit.allsolid || hit.fraction < t.fraction {
            hit.ent = Some(e as usize);
            hit.startsolid = t.startsolid;
            t = hit;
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
            NO_MONSTERS,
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
    let mut t = trace(v, w, e, start, end, bounds(v, e)?, NORMAL)?;
    if t.startsolid && !drop && !fly {
        start[2] -= 18.;
        t = trace(v, w, e, start, end, bounds(v, e)?, NORMAL)?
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
