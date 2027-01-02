use super::*;
use area::*;

pub(super) fn install(v: &mut Game) -> Result<()> {
    for n in [
        2, 3, 4, 8, 11, 15, 16, 17, 18, 21, 22, 23, 24, 25, 32, 34, 35, 40, 41, 44, 45, 46, 47, 48,
        49, 52, 53, 54, 55, 56, 57, 58, 59, 67, 68, 69, 70, 72, 73, 74, 77, 78, 79, 80, 82,
    ] {
        v.builtin(n, dispatch)?
    }
    v.on_state = Some(|v, _, frame, think| {
        let e = v.i(v.global(b"self"))?;
        v.set_ef(e, v.field(b"nextthink"), v.f(v.global(b"time"))? + 0.1)?;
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
fn string(v: &Game, first: u8) -> Result<Vec<u8>> {
    let mut out = vec![];
    for i in first..v.argc() {
        append(&mut out, v.s(arg(i))?)?
    }
    Ok(out)
}
fn dispatch(v: &mut Game, ctx: &mut Context<World>, n: i32) -> Result<()> {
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
                size(v, w, e, lo, hi)?
            }
            Ok(())
        }
        4 => size(v, w, e, v.v(b)?, v.v(c)?),
        8 | 74 => {
            let sample = v.s(if n == 8 { c } else { b })?;
            let Some(i) = w.sounds.iter().position(|s| s == sample) else {
                return Ok(());
            };
            let p = if n == 8 {
                let ch = v.f(b)? as i32;
                if !(0..8).contains(&ch) || !v.alive(e) {
                    return Err(error("invalid sound"));
                }
                let vol = (v.f(arg(3))? * 255.) as u8;
                let att = v.f(arg(4))?;
                msg.u8(6);
                msg.s16(
                    ((e << 3)
                        | ch
                        | if vol != 255 { 32768 } else { 0 }
                        | if att != 1. { 16384 } else { 0 }) as i16,
                );
                if vol != 255 {
                    msg.u8(vol)
                }
                if att != 1. {
                    msg.u8((att * 64.) as u8)
                }
                msg.u8(i as u8);
                let (lo, hi) = bounds(v, e)?;
                add(v.ev(e, v.field(b"origin"))?, add(lo, hi).map(|x| x * 0.5))
            } else {
                msg.u8(29);
                v.v(a)?
            };
            for x in p {
                msg.s16(coord(x))
            }
            if n == 74 {
                msg.bytes
                    .extend([i as u8, (v.f(c)? * 255.) as u8, (v.f(arg(3))? * 64.) as u8]);
                w.signon_write(&msg.bytes)
            } else {
                multicast(v, w, p, 1, &msg.bytes)
            }
        }
        11 | 15 => {
            let id = if n == 11 { me } else { e };
            if id <= CLIENTS {
                return Err(error("reserved edict"));
            }
            v.remove(id)?;
            link(v, w, id)
        }
        16 => {
            let t = trace(
                v,
                w,
                v.i(arg(3))?,
                v.v(a)?,
                v.v(b)?,
                ([0.; 3], [0.; 3]),
                v.f(c)? != 0.,
            )?;
            let content = w.collision.point_contents(&t.endpos);
            for (key, value) in [
                ("trace_fraction", t.fraction),
                ("trace_allsolid", u8::from(t.allsolid) as f32),
                ("trace_startsolid", u8::from(t.startsolid) as f32),
                ("trace_inopen", u8::from(content == -1) as f32),
                ("trace_inwater", u8::from(content < -2) as f32),
                ("trace_plane_dist", dot(t.normal, t.endpos)),
            ] {
                v.set_f(v.global(key.as_bytes()), value)?
            }
            v.set_v(v.global(b"trace_endpos"), t.endpos)?;
            v.set_v(v.global(b"trace_plane_normal"), t.normal)?;
            v.set_i(v.global(b"trace_ent"), t.ent.unwrap_or_default() as i32)
        }
        17 => v.set_i(
            RETURN,
            (1..=CLIENTS)
                .find(|&i| v.ef(i, v.field(b"health")).is_ok_and(|h| h > 0.))
                .unwrap_or_default(),
        ),
        18 | 47 => {
            for i in e.max(0).saturating_add(1)..v.edict_count() {
                if v.alive(i)
                    && (i > CLIENTS || !w.userinfo[slot(i)?].is_empty())
                    && (n == 47 || v.string(v.ei(i, v.i(b)?)?)? == v.s(c)?)
                {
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
            let mut chain = 0;
            for i in 1..v.edict_count() {
                if !v.alive(i) || v.ef(i, v.field(b"solid"))? == 0. {
                    continue;
                }
                let (lo, hi) = bounds(v, i)?;
                let d = sub(
                    v.v(a)?,
                    add(v.ev(i, v.field(b"origin"))?, add(lo, hi).map(|f| f * 0.5)),
                );
                if dot(d, d).sqrt() <= v.f(b)? {
                    v.set_ei(i, v.field(b"chain"), chain)?;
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
        32 | 34 | 67 => {
            let yaw = if n == 67 {
                v.ef(me, v.field(b"ideal_yaw"))?
            } else {
                x
            };
            let yaw = (f64::from(yaw) * std::f64::consts::PI * 2. / 360.) as f32;
            let d = if n == 67 { x } else { v.f(b)? };
            let delta = if n == 34 {
                [0.; 3]
            } else {
                [yaw.cos() * d, yaw.sin() * d, 0.]
            };
            let ok = walk(v, w, me, delta, n == 34)?;
            v.set_f(RETURN, u8::from(ok) as f32)
        }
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
        49 => {
            let mut angles = v.ev(me, v.field(b"angles"))?;
            let speed = v.ef(me, v.field(b"yaw_speed"))?.abs();
            let diff =
                (v.ef(me, v.field(b"ideal_yaw"))? - angles[1] + 180.).rem_euclid(360.) - 180.;
            angles[1] = (angles[1] + diff.max(-speed).min(speed)).rem_euclid(360.);
            v.set_ev(me, v.field(b"angles"), angles)
        }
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
            v.remove(e)?;
            link(v, w, e)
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
fn multicast(v: &Game, w: &mut World, source: Vec3, mode: i32, bytes: &[u8]) -> Result<()> {
    if !(0..=5).contains(&mode) {
        return Err(error("bad multicast destination"));
    }
    if mode % 3 == 0 {
        return send(w, if mode >= 3 { 2 } else { 0 }, 0, bytes);
    }

    if let Some(sight) = &mut w.sight {
        sight.look(source)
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
        // shortcut: use distance and PVS for sound until the BSP loader exposes PHS.
        let near = mode % 3 == 1 && dot(delta, delta) <= 1024. * 1024.;
        if near || w.sight.as_ref().is_none_or(|s| s.sees(eye, [0.; 3])) {
            if mode >= 3 {
                append(&mut w.direct[i], bytes)?
            } else if w.unreliable[i].len() + bytes.len() <= 1450 {
                w.unreliable[i].extend(bytes)
            }
        }
    }
    Ok(())
}
