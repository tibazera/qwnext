use super::*;
use area::{add, sub};
use qwcore::proto::entities::Frame;

fn delta(b: &mut Writer, old: &Entity, new: &Entity, force: bool) {
    let mut bits = 0u16;
    for (i, bit) in [1, 4096, 2].into_iter().enumerate() {
        if coord(old.origin[i]) != coord(new.origin[i]) {
            bits |= 512 << i
        }
        if angle(old.angles[i]) != angle(new.angles[i]) {
            bits |= bit
        }
    }
    for (changed, flag) in [
        (new.model != old.model, 4),
        (new.frame != old.frame, 8192),
        (new.colormap != old.colormap, 8),
        (new.skin != old.skin, 16),
        (new.effects != old.effects, 32),
    ] {
        if changed {
            bits |= flag
        }
    }
    if bits == 0 && !force {
        return;
    }
    if bits & 255 != 0 {
        bits |= 32768
    }
    b.s16(((bits & !511) | new.number as u16) as i16);
    if bits & 32768 != 0 {
        b.u8(bits as u8)
    }
    for (flag, x) in [
        (4, new.model as u8),
        (8192, new.frame as u8),
        (8, new.colormap),
        (16, new.skin as u8),
        (32, new.effects as u8),
    ] {
        if bits & flag != 0 {
            b.u8(x)
        }
    }
    for (i, bit) in [1, 4096, 2].into_iter().enumerate() {
        if bits & (512 << i) != 0 {
            b.s16(coord(new.origin[i]))
        }
        if bits & bit != 0 {
            b.u8(angle(new.angles[i]))
        }
    }
}

pub(super) fn snapshot(
    s: &mut Server,
    me: i32,
    seq: i32,
    old: Option<&Frame>,
) -> Result<(Vec<u8>, Frame)> {
    let Server { vm: v, world: w } = s;
    let mut b = Writer::default();
    if let Some(sight) = &mut w.sight {
        sight.look(add(
            v.ev(me, v.field(b"origin"))?,
            v.ev(me, v.field(b"view_ofs"))?,
        ))
    }
    let mut frame = Frame {
        sequence: seq,
        valid: true,
        ..Default::default()
    };
    for e in 1..v.edict_count().min(512) {
        if !v.alive(e) {
            continue;
        }
        let state = entity(v, e)?;
        if e != me {
            if state.model == 0 || state.effects & 128 != 0 {
                continue;
            }
            let (lo, hi) = area::bounds(v, e)?;
            if let Some(sight) = &w.sight
                && !sight.sees(
                    add(state.origin, add(lo, hi).map(|x| x * 0.5)),
                    sub(hi, lo).map(|x| x * 0.5),
                )
            {
                continue;
            }
        }
        if e <= CLIENTS {
            if e != me && !w.active[slot(e)?] {
                continue;
            }
            let mut flags = 4 | 8 | 16 | 32 | 64 | 128 | 256;
            if v.ef(e, v.field(b"health"))? <= 0. {
                flags |= 512
            }
            if v.ef(e, v.field(b"flags"))? as i32 & 512 != 0 {
                flags |= 16384
            }
            if e != me {
                flags |= 2
            }
            b.u8(42);
            b.u8((e - 1) as u8);
            b.s16(flags);
            for p in state.origin {
                b.s16(coord(p))
            }
            b.u8(state.frame as u8);
            if e != me {
                b.u8(131);
                for a in state.angles {
                    b.s16((f64::from(a) * 65536. / 360.).round() as i32 as i16)
                }
                b.u8(0)
            }
            for speed in v.ev(e, v.field(b"velocity"))? {
                b.s16(speed as i16)
            }
            b.bytes.extend([
                state.model as u8,
                state.skin as u8,
                state.effects as u8,
                v.ef(e, v.field(b"weaponframe"))? as u8,
            ]);
        } else if frame.entities.len() < 64 {
            frame.entities.push(state)
        }
    }
    for (stat, key) in [
        (0, "health"),
        (2, "weaponmodel"),
        (3, "currentammo"),
        (4, "armorvalue"),
        (6, "ammo_shells"),
        (7, "ammo_nails"),
        (8, "ammo_rockets"),
        (9, "ammo_cells"),
        (10, "weapon"),
        (15, "items"),
    ] {
        let f = v.field(key.as_bytes());
        let value = if stat == 2 {
            let model = v.string(v.ei(me, f)?)?;
            w.models.iter().position(|m| m == model).unwrap_or_default() as i32
        } else {
            v.ef(me, f)? as i32
        };
        b.u8(38);
        b.u8(stat);
        b.s32(value)
    }
    if let Some(old) = old {
        b.u8(48);
        b.u8(old.sequence as u8)
    } else {
        b.u8(47)
    }
    let mut before = old.map_or(&[][..], |f| &f.entities[..]).iter().peekable();
    let mut count = 0;
    for new in &frame.entities {
        if b.bytes.len() + 24 + 2 * before.len() > 1450 {
            break;
        }
        while let Some(prev) = before.next_if(|prev| prev.number < new.number) {
            b.s16((prev.number | 16384) as i16)
        }
        if let Some(prev) = before.next_if(|prev| prev.number == new.number) {
            delta(&mut b, prev, new, false)
        } else {
            delta(
                &mut b,
                w.baselines.get(new.number).unwrap_or(&Entity::default()),
                new,
                true,
            )
        }
        count += 1;
    }
    frame.entities.truncate(count);
    for prev in before {
        b.s16((prev.number | 16384) as i16)
    }
    b.s16(0);
    Ok((b.bytes, frame))
}
