use super::*;
use area::*;
use std::f64::consts::PI;

pub(super) fn install(v: &mut Code) -> Result<()> {
    for n in [
        1, 2, 3, 4, 7, 8, 9, 11, 13, 14, 15, 16, 17, 18, 21, 22, 23, 24, 25, 32, 34, 35, 40, 41,
        44, 45, 46, 47, 48, 49, 51, 52, 53, 54, 55, 56, 57, 58, 59, 67, 68, 69, 70, 72, 73, 74, 77,
        78, 79, 80, 82, 91,
    ] {
        v.builtin(n, dispatch)?
    }
    v.on_state = Some(|v, _, frame, think| {
        let e = v.i(v.global(b"self"))?;
        let next = f64::from(v.f(v.global(b"time"))?) + 0.1;
        v.set_ef(e, v.field(b"nextthink"), next as f32)?;
        v.set_ef(e, v.field(b"frame"), frame)?;
        v.set_ei(e, v.field(b"think"), think)
    });
    Ok(())
}
fn append(buf: &mut Vec<u8>, b: &[u8]) -> Result<()> {
    if buf.len() + b.len() > 1450 {
        return Err(error("message overflow"));
    }
    buf.extend(b);
    Ok(())
}
fn send(w: &mut World, dest: i32, to: i32, b: &[u8]) -> Result<()> {
    match dest {
        0 => {
            for (buf, active) in w.unreliable.iter_mut().zip(w.active) {
                if active && buf.len() + b.len() <= 1450 {
                    buf.extend(b)
                }
            }
            Ok(())
        }
        1 => append(
            w.direct
                .get_mut(slot(to)?)
                .ok_or_else(|| error("bad recipient"))?,
            b,
        ),
        2 => append(&mut w.reliable, b),
        3 => w.signon_write(b),
        4 => append(&mut w.multicast, b),
        _ => Err(error("bad destination")),
    }
}
fn string(v: &Code, first: u8) -> Result<Vec<u8>> {
    let mut out = vec![];
    for i in first..v.argc() {
        append(&mut out, v.s(arg(i))?)?
    }
    Ok(out)
}
fn dispatch(v: &mut Code, ctx: &mut Context<World>, n: i32) -> Result<()> {
    let w = &mut *ctx.host;
    let me = v.i(v.global(b"self"))?;
    let a = arg(0);
    let b = arg(1);
    let c = arg(2);
    let e = v.i(a)?;
    let x = v.f(a)?;
    let mut msg = Writer::default();
    match n {
        2 => {
            v.set_ev(e, v.field(b"origin"), v.v(b)?)?;
            link(v, w, e)
        }
        3 => {
            let name = v.s(b)?;
            let i = w
                .models
                .iter()
                .position(|m| m == name)
                .ok_or_else(|| error("model not precached"))?;
            let inline = name.starts_with(b"*");
            v.set_ei(e, v.field(b"model"), v.i(b)?)?;
            v.set_ef(e, v.field(b"modelindex"), i as f32)?;
            if inline {
                let (lo, hi) = w
                    .collision
                    .bounds(i.saturating_sub(1))
                    .ok_or_else(|| error("bad inline model"))?;
                size(v, w, e, sub(lo, [1.; 3]), add(hi, [1.; 3]))?
            }
            Ok(())
        }
        4 => size(v, w, e, v.v(b)?, v.v(c)?),
        8 => {
            let (ch, volume, far) = (v.f(b)? as i32, v.f(arg(3))? * 255., v.f(arg(4))?);
            let sample = v.s(c)?.to_vec();
            start_sound(v, w, e, ch, &sample, volume as i32, far)
        }
        74 => {
            let Some(i) = w.sounds.iter().position(|s| v.s(b).is_ok_and(|x| x == s)) else {
                return Ok(());
            };
            msg.u8(29);
            for x in v.v(a)? {
                msg.s16(coord(x))
            }
            msg.bytes
                .extend([i as u8, (v.f(c)? * 255.) as u8, (v.f(arg(3))? * 64.) as u8]);
            w.signon_write(&msg.bytes)
        }
        1 => {
            // As AngleVectors: the angles and their sines cut to single numbers, one by one.
            let [(sp, cp), (sy, cy), (sr, cr)] = v.v(a)?.map(|x| {
                let x = f64::from((f64::from(x) * (PI * 2. / 360.)) as f32);
                (x.sin() as f32, x.cos() as f32)
            });
            v.set_v(w.g.v_forward, [cp * cy, cp * sy, -sp])?;
            let right = [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp];
            v.set_v(w.g.v_right, right)?;
            let up = [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp];
            v.set_v(w.g.v_up, up)
        }
        7 => {
            let x = (v.rand() & 0x7fff) as f32 / 32767.;
            v.set_f(RETURN, x)
        }
        91 => loop {
            let p: Vec3 =
                std::array::from_fn(|_| (f64::from(v.rand() & 0x7fff) * (2. / 32767.) - 1.) as f32);
            if dot(p, p) < 1. {
                return v.set_v(RETURN, p);
            }
        },
        9 => {
            let p = v.v(a)?;
            let length = dot(p, p).sqrt();
            let by = if length == 0. { 0. } else { 1. / length };
            v.set_v(RETURN, p.map(|x| x * by))
        }
        13 | 51 => {
            let p = v.v(a)?;
            let degrees = |y: f32, x: f32| {
                let d = (f64::from(y).atan2(f64::from(x)) * 180. / PI) as f32;
                if d < 0. { d + 360. } else { d }
            };
            let level = p[0] == 0. && p[1] == 0.;
            let yaw = if level { 0. } else { degrees(p[1], p[0]) };
            if n == 13 {
                return v.set_f(RETURN, yaw);
            }
            let pitch = if !level {
                degrees(p[2], (p[0] * p[0] + p[1] * p[1]).sqrt())
            } else if p[2] > 0. {
                90.
            } else {
                270.
            };
            v.set_v(RETURN, [pitch, yaw, 0.])
        }
        14 => {
            let e = spawn(v, w)?;
            v.set_i(RETURN, e)
        }
        11 | 15 => {
            let id = if n == 11 { me } else { e };
            if id <= CLIENTS {
                return Err(error("reserved edict"));
            }
            free(v, w, id)
        }
        16 => {
            let t = trace(
                v,
                w,
                v.i(arg(3))?,
                v.v(a)?,
                v.v(b)?,
                ([0.; 3], [0.; 3]),
                v.f(c)? as i32,
            )?;
            for (key, value) in [
                ("trace_fraction", t.fraction),
                ("trace_allsolid", u8::from(t.allsolid) as f32),
                ("trace_startsolid", u8::from(t.startsolid) as f32),
                ("trace_inopen", u8::from(t.inopen) as f32),
                ("trace_inwater", u8::from(t.inwater) as f32),
                ("trace_plane_dist", t.plane_dist),
            ] {
                v.set_f(v.global(key.as_bytes()), value)?
            }
            v.set_v(v.global(b"trace_endpos"), t.endpos)?;
            v.set_v(v.global(b"trace_plane_normal"), t.normal)?;
            v.set_i(v.global(b"trace_ent"), t.ent.unwrap_or_default() as i32)
        }
        17 => {
            let seen = monsters::check_client(v, w, me)?;
            v.set_i(RETURN, seen)
        }
        18 | 47 => {
            for i in e.max(0).saturating_add(1)..v.edict_count() {
                if v.alive(i) && (n == 47 || v.string(v.ei(i, v.i(b)?)?)? == v.s(c)?) {
                    return v.set_i(RETURN, i);
                }
            }
            v.set_i(RETURN, 0)
        }
        21 | 23 | 24 | 73 => {
            let first = match n {
                21 => {
                    msg.u8(9);
                    1
                }
                73 => {
                    msg.u8(26);
                    1
                }
                _ => {
                    msg.u8(8);
                    msg.u8(v.f(if n == 23 { a } else { b })? as u8);
                    if n == 23 { 1 } else { 2 }
                }
            };
            msg.string(&string(v, first)?);
            send(w, if n == 23 { 2 } else { 1 }, e, &msg.bytes)
        }
        22 => {
            let (p, far) = (v.v(a)?, v.f(b)?);
            let lo = p.map(|x| x - far - 1.);
            let hi = p.map(|x| x + far + 1.);
            let mut near = query(v, w, lo, hi, Query::Solids)?;
            near.extend(query(v, w, lo, hi, Query::Triggers)?);
            let mut chain = 0;
            for i in near {
                let (min, max) = bounds(v, w, i)?;
                let (at, size) = (v.ev(i, w.f.origin)?, add(min, max));
                let d: Vec3 = std::array::from_fn(|k| {
                    let middle = f64::from(at[k]) + f64::from(size[k]) * 0.5;
                    (f64::from(p[k]) - middle) as f32
                });
                if dot(d, d) <= far * far {
                    v.set_ei(i, w.f.chain, chain)?;
                    chain = i
                }
            }
            v.set_i(RETURN, chain)
        }
        25 | 46 | 79 => {
            if w.events.len() >= 256 {
                return Err(error("game event overflow"));
            }
            w.events.push(match n {
                79 => Event::Frag(e, v.i(b)?),
                46 => Event::Command(string(v, 0)?),
                _ => Event::Print(string(v, 0)?),
            });
            Ok(())
        }
        32 => {
            let walks =
                physics::flags(v, w, me)? & (physics::ONGROUND | physics::FLY | physics::SWIM);
            let ok = walks != 0 && monsters::walk(v, w, me, monsters::ahead(x, v.f(b)?), true)?;
            v.set_i(w.g.this, me)?;
            v.set_f(RETURN, u8::from(ok) as f32)
        }
        34 => {
            let ok = monsters::drop(v, w, me)?;
            v.set_f(RETURN, u8::from(ok) as f32)
        }
        67 => monsters::to_goal(v, w, x),
        35 => {
            let style = w
                .styles
                .get_mut(x as usize)
                .ok_or_else(|| error("bad lightstyle"))?;
            if v.s(b)?.len() > 64 {
                return Err(error("lightstyle overflow"));
            }
            *style = v.s(b)?.to_vec();
            if !w.loading {
                msg.u8(12);
                msg.u8(x as u8);
                msg.string(style);
                append(&mut w.reliable, &msg.bytes)?
            }
            Ok(())
        }
        40 => v.set_f(RETURN, u8::from(bottom(v, w, e)?) as f32),
        41 => v.set_f(RETURN, w.collision.point_contents(&v.v(a)?) as f32),
        44 => v.set_v(RETURN, v.v(v.global(b"v_forward"))?),
        45 => v.set_f(RETURN, w.cvars.get(v.s(a)?).copied().unwrap_or_default()),
        48 => {
            let effect = if v.argc() >= 5 {
                v.f(arg(4))? as i32
            } else if v.f(arg(3))? == 255. {
                3
            } else {
                match v.f(c)? as i32 {
                    73 => 12,
                    225 => 13,
                    _ => 0,
                }
            };
            if !matches!(effect, 2 | 3 | 12 | 13) {
                return Ok(());
            }
            msg.u8(23);
            msg.u8(effect as u8);
            if matches!(effect, 2 | 12) {
                msg.u8(if v.argc() >= 6 { v.f(arg(5))? as u8 } else { 1 })
            }
            for x in v.v(a)? {
                msg.s16(coord(x))
            }
            multicast(v, w, v.v(a)?, 2, &msg.bytes)
        }
        49 => monsters::change_yaw(v, w, me),
        52..=59 => {
            match n {
                52 | 53 => msg.u8(v.f(b)? as i32 as u8),
                54 => msg.s16(v.f(b)? as i32 as i16),
                55 => msg.s32(v.f(b)? as i32),
                56 => msg.s16(coord(v.f(b)?)),
                57 => msg.u8(angle(v.f(b)?)),
                58 => msg.string(v.s(b)?),
                _ => msg.s16(v.i(b)? as i16),
            }
            send(w, x as i32, v.i(v.global(b"msg_entity"))?, &msg.bytes)
        }
        68 | 77 => v.set_i(RETURN, e),
        69 => {
            if e <= CLIENTS {
                return Err(error("reserved edict"));
            }
            msg.u8(20);
            msg.bytes.extend(&baseline(&entity(v, e)?)[3..]);
            w.signon_write(&msg.bytes)?;
            free(v, w, e)
        }
        70 => {
            if w.next_map.is_none() {
                w.next_map = Some(string(v, 0)?)
            }
            Ok(())
        }
        72 => {
            if w.cvars.len() >= 256 || v.s(a)?.len() > 64 {
                return Err(error("cvar limit"));
            }
            w.cvars.insert(
                v.s(a)?.to_vec(),
                String::from_utf8_lossy(v.s(b)?).parse().unwrap_or_default(),
            );
            Ok(())
        }
        78 => {
            let i = slot(e)?;
            for (j, &f) in w.parms[i].iter().enumerate() {
                v.set_f(v.global(format!("parm{}", j + 1).as_bytes()), f)?
            }
            Ok(())
        }
        80 => {
            let data = if e == 0 {
                &w.serverinfo
            } else {
                &w.userinfo[slot(e)?]
            };
            let value = info::pairs(data).remove(v.s(b)?).unwrap_or_default();
            v.set_s(RETURN, value)
        }
        82 => {
            let bytes = std::mem::take(&mut w.multicast);
            multicast(v, w, v.v(a)?, v.f(b)? as i32, &bytes)
        }
        _ => Err(error("unknown server builtin")),
    }
}
/// Everybody near hears it: from the middle of a door or an unseen trigger, else from the entity's origin.
pub(super) fn start_sound(
    v: &impl Game,
    w: &mut World,
    e: i32,
    channel: i32,
    sample: &[u8],
    volume: i32,
    attenuation: f32,
) -> Result<()> {
    if !(0..=255).contains(&volume)
        || !(0. ..=4.).contains(&attenuation)
        || !(0..16).contains(&channel)
    {
        return Err(error("invalid sound"));
    }
    let Some(sound) = w.sounds.iter().skip(1).position(|s| s == sample) else {
        return Ok(());
    };
    let mut p = v.ev(e, w.f.origin)?;
    let solid = v.ef(e, w.f.solid)?;
    if solid == 4. || (solid == 1. && v.ef(e, w.f.modelindex)? == 0.) {
        let (lo, hi) = bounds(v, w, e)?;
        let size = add(lo, hi);
        p = std::array::from_fn(|i| (f64::from(p[i]) + 0.5 * f64::from(size[i])) as f32)
    }
    let mut msg = Writer::default();
    msg.u8(6);
    let (quiet, near) = (volume != 255, attenuation != 1.);
    let word = e << 3 | channel & 7 | i32::from(quiet) << 15 | i32::from(near) << 14;
    msg.s16(word as i16);
    if quiet {
        msg.u8(volume as u8)
    }
    if near {
        msg.u8((attenuation * 64.) as u8)
    }
    msg.u8(sound as u8 + 1);
    for x in p {
        msg.s16(coord(x))
    }
    // Channels above 7 are the ones nobody may miss.
    multicast(v, w, p, if channel & 8 != 0 { 3 } else { 1 }, &msg.bytes)
}
fn multicast(v: &impl Game, w: &mut World, source: Vec3, mode: i32, bytes: &[u8]) -> Result<()> {
    if !(0..=5).contains(&mode) {
        return Err(error("bad multicast destination"));
    }
    if mode % 3 == 0 {
        return send(w, if mode >= 3 { 2 } else { 0 }, 0, bytes);
    }

    if let Some(sight) = &mut w.sight {
        if mode % 3 == 1 {
            sight.hear(source)
        } else {
            sight.look(source)
        }
    }
    for (i, &active) in w.active.iter().enumerate() {
        if !active {
            continue;
        }
        let id = i as i32 + 1;
        let eye = add(
            v.ev(id, v.field(b"origin"))?,
            v.ev(id, v.field(b"view_ofs"))?,
        );
        let delta = sub(source, eye);
        let near = mode % 3 == 1 && dot(delta, delta).sqrt() <= 1024.;
        if near || w.sight.as_ref().is_none_or(|s| s.sees_point(eye, true)) {
            if mode >= 3 {
                append(&mut w.direct[i], bytes)?
            } else if w.unreliable[i].len() + bytes.len() <= 1450 {
                w.unreliable[i].extend(bytes)
            }
        }
    }
    Ok(())
}
