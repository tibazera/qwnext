use super::*;
use physics::{ITEM, MONSTER, ONGROUND, flags, set_flags};
pub(super) use qwcore::world::collision::Trace;
use qwcore::world::collision::{PLAYER_BOX, Physent};
pub(super) fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}
pub(super) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}
pub(super) fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn bounds(v: &impl Game, w: &World, e: i32) -> Result<(Vec3, Vec3)> {
    Ok((v.ev(e, w.f.mins)?, v.ev(e, w.f.maxs)?))
}
pub(super) fn size(v: &mut impl Game, w: &mut World, e: i32, min: Vec3, max: Vec3) -> Result<()> {
    v.set_ev(e, w.f.mins, min)?;
    v.set_ev(e, w.f.maxs, max)?;
    v.set_ev(e, w.f.size, sub(max, min))?;
    link(v, w, e)
}
fn unlink(w: &mut World, e: i32) {
    if let Some((node, list)) = w.edict(e).at.take() {
        w.links[node][list].retain(|&x| x != e)
    }
}
/// A new entity: the lowest slot that died more than half a second ago, or a new one.
pub(super) fn spawn(v: &mut impl Game, w: &mut World) -> Result<i32> {
    for e in CLIENTS + 1..v.edict_count() {
        let freed = w.edict(e).freed;
        // The first seconds of a map free and ask for many.
        if !v.alive(e) && (freed < 2. || w.time - freed > 0.5) {
            v.revive(w, e)?;
            w.edict(e).ran = 0.;
            return Ok(e);
        }
    }
    let e = v.append(w)?;
    *w.edict(e) = Edict::default();
    Ok(e)
}
/// It is gone, but what still points at it finds its fields, most of them as they were.
pub(super) fn free(v: &mut impl Game, w: &mut World, e: i32) -> Result<()> {
    unlink(w, e);
    v.bury(e)?;
    let f = &w.f;
    for word in [
        f.model,
        f.takedamage,
        f.modelindex,
        f.colormap,
        f.skin,
        f.frame,
        f.health,
        f.classname,
        f.solid,
    ] {
        v.set_ei(e, word, 0)?
    }
    v.set_ev(e, f.origin, [0.; 3])?;
    v.set_ev(e, f.angles, [0.; 3])?;
    v.set_ef(e, f.nextthink, -1.)?;
    w.edict(e).freed = f64::from(w.time as f32); // kept as a single number
    Ok(())
}
pub(super) fn link(v: &mut impl Game, w: &mut World, e: i32) -> Result<()> {
    unlink(w, e);
    if e == 0 || !v.alive(e) {
        return Ok(());
    }
    let org = v.ev(e, w.f.origin)?;
    let (lo, hi) = bounds(v, w, e)?;
    let pad = if v.ef(e, w.f.flags)? as i32 & ITEM != 0 {
        [15., 15., 0.]
    } else {
        [1.; 3]
    };
    v.set_ev(e, w.f.absmin, sub(add(org, lo), pad))?;
    v.set_ev(e, w.f.absmax, add(add(org, hi), pad))?;
    if v.ef(e, w.f.solid)? != 0. {
        let mut index = 0;
        let (mut min, mut max) = world_bounds(w)?;
        for _ in 0..4 {
            let (axis, dist) = split(min, max);
            if v.ev(e, w.f.absmin)?[axis] > dist {
                min[axis] = dist;
                index = index * 2 + 1;
            } else if v.ev(e, w.f.absmax)?[axis] < dist {
                max[axis] = dist;
                index = index * 2 + 2;
            } else {
                break;
            }
        }
        let list = usize::from(v.ef(e, w.f.solid)? == 1.);
        w.links[index][list].push(e);
        w.edict(e).at = Some((index, list))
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

pub(super) fn query(v: &impl Game, w: &World, lo: Vec3, hi: Vec3, kind: Query) -> Result<Vec<i32>> {
    let (min, max) = world_bounds(w)?;
    let mut stack = vec![(0usize, min, max)];
    let mut list = vec![];
    while let Some((index, mut min, mut max)) = stack.pop() {
        for &e in &w.links[index][usize::from(kind == Query::Triggers)] {
            if v.ef(e, w.f.solid)? == 0. {
                continue;
            }
            let a = v.ev(e, w.f.absmin)?;
            let b = v.ev(e, w.f.absmax)?;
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
pub(super) fn solids(
    v: &impl Game,
    w: &World,
    pass: i32,
    p: Vec3,
) -> Result<(Vec<Physent>, Vec<i32>)> {
    let mut list = vec![Physent::default()];
    let mut ids = vec![0];
    for e in query(v, w, sub(p, [256.; 3]), add(p, [256.; 3]), Query::Player)? {
        if list.len() == 2048 {
            break;
        }
        if e == pass || v.who(e, w.f.owner)? == pass {
            continue;
        }
        let (model, size) = match v.ef(e, w.f.solid)? as i32 {
            4 => ((v.ef(e, w.f.modelindex)? as i32).saturating_sub(1), None),
            2 | 3 => (PLAYER_BOX, Some(bounds(v, w, e)?)),
            _ => continue,
        };
        list.push(Physent {
            model,
            origin: v.ev(e, w.f.origin)?,
            size,
        });
        ids.push(e)
    }
    Ok((list, ids))
}
pub(super) const NORMAL: i32 = 0;
pub(super) const NO_MONSTERS: i32 = 1;
pub(super) const MISSILE: i32 = 2;

pub(super) fn trace(
    v: &impl Game,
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
        let solid = v.ef(e, w.f.solid)?;
        let brush = solid == 4.;
        if e == pass || solid == 1. || (!brush && mode & NO_MONSTERS != 0) {
            continue;
        }
        // With the world to ignore, as most traces of the game have, this leaves out everything without an owner.
        if v.who(pass, w.f.owner)? == e
            || v.who(e, w.f.owner)? == pass
            || (v.ev(pass, w.f.size)?[0] != 0. && v.ev(e, w.f.size)?[0] == 0.)
        {
            continue;
        }
        let (lo, hi) = if v.ef(e, w.f.flags)? as i32 & MONSTER != 0 {
            expanded
        } else {
            hull
        };
        let p = v.ev(e, w.f.origin)?;
        let mut hit = if brush {
            let model = v.ef(e, w.f.modelindex)? as usize;
            model
                .checked_sub(1)
                .and_then(|i| w.collision.trace_model(i, p, lo, hi, start, end))
                .ok_or_else(|| error("bad brush model"))?
        } else {
            let (a, b) = bounds(v, w, e)?;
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
pub(super) fn ground(v: &mut impl Game, w: &World, e: i32, t: &Trace) -> Result<()> {
    let flags = flags(v, w, e)?;
    set_flags(v, w, e, flags | ONGROUND)?;
    v.set_who(e, w.f.groundentity, t.ent.unwrap_or_default() as i32)
}
pub(super) fn bottom(v: &impl Game, w: &World, e: i32) -> Result<bool> {
    let p = v.ev(e, w.f.origin)?;
    let (lo, hi) = bounds(v, w, e)?;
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
