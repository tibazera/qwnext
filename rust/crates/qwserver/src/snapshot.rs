//! What a player is told with every packet (`sv_ents.c`, `sv_send.c`), for a client without extensions.
use super::*;
use area::{add, dot};
use qwcore::proto::{entities::Frame, protocol::Usercmd};

/// The most a packet carries that may be lost, and what one entity may need of it.
const ROOM: usize = 1450;
const ENTITY: usize = 40;
const MOST: usize = 64;

/// What only the server remembers of a player.
#[derive(Clone, Copy)]
pub(super) struct Told {
    last: Usercmd,
    /// When that came.
    at: f64,
    stats: [i32; 17],
}

impl Default for Told {
    fn default() -> Self {
        Self {
            last: Usercmd {
                msec: 0,
                ..Usercmd::default()
            },
            at: 0.,
            stats: [0; 17],
        }
    }
}

fn delta(b: &mut Writer, old: &Entity, new: &Entity, force: bool) {
    let mut bits = 0u16;
    for (i, bit) in [1, 4096, 2].into_iter().enumerate() {
        if old.origin[i] != new.origin[i] {
            bits |= 512 << i
        }
        if old.angles[i] != new.angles[i] {
            bits |= bit
        }
    }
    let plain = [
        (new.model != old.model, 4, new.model as u8),
        (new.frame != old.frame, 8192, new.frame as u8),
        (new.colormap != old.colormap, 8, new.colormap),
        (new.skin != old.skin, 16, new.skin as u8),
        (new.effects != old.effects, 32, new.effects as u8),
    ];
    for (changed, flag, _) in plain {
        if changed {
            bits |= flag
        }
    }
    if bits == 0 && !force {
        return;
    }
    if bits & 511 != 0 {
        bits |= 32768
    }
    b.s16((bits & !511 | new.number as u16) as i16);
    if bits & 32768 != 0 {
        b.u8(bits as u8)
    }
    for (changed, _, x) in plain {
        if changed {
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
fn command(b: &mut Writer, cmd: &Usercmd) {
    let speeds = [cmd.forward, cmd.side, cmd.up];
    let mut bits = 0;
    for (i, bit) in [1, 128, 2].into_iter().enumerate() {
        if cmd.angles[i] != 0. {
            bits |= bit
        }
        if speeds[i] != 0 {
            bits |= 4 << i
        }
    }
    b.u8(bits);
    for a in cmd.angles.into_iter().filter(|&a| a != 0.) {
        b.s16((f64::from(a) * 65536. / 360.).round() as i32 as i16)
    }
    for x in speeds.into_iter().filter(|&x| x != 0) {
        b.s16(x)
    }
    b.u8(cmd.msec as u8)
}
/// Player `e` as `me` is told of it.
fn player(b: &mut Writer, v: &impl Game, w: &World, me: i32, e: i32) -> Result<()> {
    let Told { mut last, at, .. } = w.told[slot(e)?];
    let state = entity(v, w, e)?;
    let speed = v.ev(e, w.f.velocity)?;
    let weapon = v.ef(e, w.f.weaponframe)?;
    let dead = v.ef(e, w.f.health)? <= 0.;
    let body = w
        .models
        .iter()
        .position(|m| m == b"progs/player.mdl")
        .map_or(-1, |i| i as i32);
    let kind = match v.ef(e, w.f.movetype)? as i32 {
        8 => 2,
        5 => 4,
        0 => 5,
        15 => 6,
        _ => i32::from(!dead && w.players[slot(e)?].jump_held),
    };
    let own = me == e;
    let solid = v.ef(e, w.f.solid)?;
    let mut flags = kind << 11;
    for (on, bit) in [
        (!own, 1),
        (!own || kind == 6, 2), // the game turns the view
        (speed[0] != 0., 4),
        (speed[1] != 0., 8),
        (speed[2] != 0., 16),
        (state.model != body, 32),
        (v.ef(e, w.f.skin)? != 0., 64),
        (v.ef(e, w.f.effects)? != 0., 128),
        (own && weapon != 0., 256),
        (dead, 512),
        (v.ev(e, w.f.mins)?[2] != -24., 1024),
        (physics::flags(v, w, e)? & physics::ONGROUND != 0, 16384),
        (solid == 2. || solid == 3., 32768),
    ] {
        if on {
            flags |= bit
        }
    }
    b.u8(42);
    b.u8((e - 1) as u8);
    b.s16(flags as i16);
    for p in state.origin {
        b.s16(coord(p))
    }
    b.u8(v.ef(e, w.f.frame)? as i32 as u8);
    if flags & 1 != 0 {
        b.u8((1000. * (w.time - at)).min(255.) as i32 as u8)
    }
    if flags & 2 != 0 {
        if dead {
            last.angles = [0., state.angles[1], last.angles[2]] // the dead do not look around
        }
        if own {
            last = Usercmd {
                angles: v.ev(e, w.f.v_angle)?,
                msec: last.msec,
                ..Usercmd::default()
            }
        }
        last.impulse = 0;
        command(b, &last)
    }
    for x in speed.into_iter().filter(|&x| x != 0.) {
        b.s16(x as i32 as i16)
    }
    for (bit, x) in [
        (32, state.model),
        (64, i32::from(state.skin)),
        (128, state.effects as i32),
        (256, weapon as i32),
    ] {
        if flags & bit != 0 {
            b.u8(x as u8)
        }
    }
    Ok(())
}
/// What is near enough to matter: when there is too much, the farthest stays out.
fn things(v: &impl Game, w: &World, me: i32) -> Result<Vec<Entity>> {
    let eye = v.ev(me, w.f.origin)?;
    let mut found: Vec<(f32, Entity)> = vec![];
    for e in CLIENTS + 1..v.edict_count().min(512) {
        if !v.alive(e)
            || v.ef(e, w.f.modelindex)? == 0.
            || v.text(e, w.f.model)?.is_empty()
            || !seen(v, w, e)?
        {
            continue;
        }
        let twice = add(v.ev(e, w.f.absmin)?, v.ev(e, w.f.absmax)?);
        let way: Vec3 = std::array::from_fn(|i| eye[i] + -0.5 * twice[i]);
        let far = dot(way, way);
        if found.len() == MOST {
            let mut farthest = 0;
            for (i, one) in found.iter().enumerate() {
                if one.0 > found[farthest].0 {
                    farthest = i
                }
            }
            if found[farthest].0 <= far {
                continue;
            }
            found.remove(farthest);
        }
        found.push((far, entity(v, w, e)?))
    }
    Ok(found.into_iter().map(|(_, e)| e).collect())
}
pub(super) fn seen(v: &impl Game, w: &World, e: i32) -> Result<bool> {
    Ok(match &w.sight {
        Some(sight) => sight.touches(v.ev(e, w.f.absmin)?, v.ev(e, w.f.absmax)?),
        None => true,
    })
}
/// What changed since `old`, as far as it fits; returns what the client will have then.
fn changes(
    b: &mut Writer,
    w: &World,
    old: Option<&Frame>,
    now: &[Entity],
    tail: usize,
) -> Vec<Entity> {
    let before = old.map_or(&[][..], |f| &f.entities[..]);
    let header = 1 + usize::from(old.is_some());
    if ROOM - b.bytes.len().min(ROOM) < header + 2 {
        return before.to_vec();
    }
    let gone = |e: &Entity| now.binary_search_by_key(&e.number, |x| x.number).is_err();
    let removals = before.iter().filter(|e| gone(e)).count();
    // Room for what comes after, unless the world needs it.
    let mut room = ROOM;
    if b.bytes.len() + header + 2 + 2 * removals + ENTITY + tail <= ROOM {
        room -= tail
    }
    let mut left = removals.min((room - b.bytes.len() - header - 2) / 2);
    let mut known = before.len() - left;
    b.u8(47 + u8::from(old.is_some()));
    if let Some(old) = old {
        b.u8(old.sequence as u8)
    }
    let mut sent = vec![];
    let mut before = before.iter().peekable();
    let mut now = now.iter().peekable();
    loop {
        let prev = before.next_if(|p| now.peek().is_none_or(|n| p.number <= n.number));
        let new = now.next_if(|n| prev.is_none_or(|p| p.number == n.number));
        match (prev, new) {
            (None, None) => break,
            (Some(prev), None) => {
                if left > 0 {
                    b.s16((prev.number | 16384) as i16);
                    left -= 1
                } else {
                    sent.push(prev.clone())
                }
            }
            (prev, Some(new)) => {
                let at = b.bytes.len();
                if (prev.is_some() || known < MOST) && at + ENTITY + 2 * left + 2 <= room {
                    let first = w.baselines.get(new.number).cloned().unwrap_or_default();
                    delta(b, prev.unwrap_or(&first), new, prev.is_none())
                }
                if b.bytes.len() != at {
                    sent.push(new.clone());
                    known += usize::from(prev.is_none())
                } else if let Some(prev) = prev {
                    sent.push(prev.clone())
                }
            }
        }
    }
    b.s16(0);
    sent
}

impl<G: Game> Server<G> {
    /// Everything for the next packet of player `me`, and what it will know when that arrives. `old` is the last of
    /// those it said it has.
    pub fn view(&mut self, me: i32, seq: i32, old: Option<&Frame>) -> Result<(Vec<u8>, Frame)> {
        let i = slot(me)?;
        let events = self.take_datagram(me);
        let Self { vm: v, world: w } = self;
        let mut b = Writer::default();
        let optional = |v: &G, f| if f < 0 { Ok(0.) } else { v.ef(me, f) };
        let (take, save) = (optional(v, w.f.dmg_take)?, optional(v, w.f.dmg_save)?);
        if take != 0. || save != 0. {
            b.u8(19);
            b.u8(save as i32 as u8);
            b.u8(take as i32 as u8);
            let from = v.who(me, w.f.dmg_inflictor)?;
            let (at, size) = (
                v.ev(from, w.f.origin)?,
                add(v.ev(from, w.f.mins)?, v.ev(from, w.f.maxs)?),
            );
            for k in 0..3 {
                b.s16(coord((f64::from(at[k]) + 0.5 * f64::from(size[k])) as f32))
            }
            v.set_ef(me, w.f.dmg_take, 0.)?;
            v.set_ef(me, w.f.dmg_save, 0.)?
        }
        if v.ef(me, w.f.fixangle)? != 0. {
            v.set_ef(me, w.f.fixangle, 0.)?;
            b.u8(10);
            for a in v.ev(me, w.f.angles)? {
                b.u8(angle(a))
            }
        }
        if let Some(sight) = &mut w.sight {
            sight.look_around(add(v.ev(me, w.f.origin)?, v.ev(me, w.f.view_ofs)?))
        }
        for e in 1..=CLIENTS {
            if w.active[slot(e)?] && (e == me || seen(v, w, e)?) {
                player(&mut b, v, w, me, e)?
            }
        }
        let now = things(v, w, me)?;
        let frame = Frame {
            sequence: seq,
            valid: true,
            entities: changes(&mut b, w, old, &now, events.len()),
            ..Default::default()
        };
        if b.bytes.len() + events.len() <= ROOM {
            b.bytes.extend(events)
        }
        let stats = self.stats(me)?;
        self.world.direct[i].add(&stats);
        Ok((b.bytes, frame))
    }
    /// The numbers of the status bar that changed.
    fn stats(&mut self, e: i32) -> Result<Vec<u8>> {
        let i = slot(e)?;
        let Self { vm: v, world: w } = self;
        let n = |f| -> Result<i32> { if f < 0 { Ok(0) } else { Ok(v.ef(e, f)? as i32) } };
        let weapon = match w.f.weaponmodel {
            -1 => &b""[..],
            f => v.text(e, f)?,
        };
        let weapon = w.models.iter().position(|m| m == weapon).unwrap_or(0) as i32;
        let runes = if w.g.serverflags < 0 {
            0
        } else {
            v.f(w.g.serverflags)? as i32
        };
        let eyes = if v.ef(e, w.f.health)? > 0. {
            v.ev(e, w.f.view_ofs)?[2] as i32
        } else {
            0
        };
        let mut b = Writer::default();
        for (stat, value) in [
            (0, n(w.f.health)?),
            (2, weapon),
            (3, n(w.f.currentammo)?),
            (4, n(w.f.armorvalue)?),
            (6, n(w.f.ammo_shells)?),
            (7, n(w.f.ammo_nails)?),
            (8, n(w.f.ammo_rockets)?),
            (9, n(w.f.ammo_cells)?),
            (10, n(w.f.weapon)?),
            (15, n(w.f.items)? | runes << 28 | n(w.f.items2)? << 23),
            (16, eyes),
        ] {
            if std::mem::replace(&mut w.told[i].stats[stat], value) == value {
                continue;
            }
            match u8::try_from(value) {
                Ok(value) => b.bytes.extend([3, stat as u8, value]),
                Err(_) => {
                    b.bytes.extend([38, stat as u8]);
                    b.s32(value)
                }
            }
        }
        Ok(b.bytes)
    }
    /// For packets that were lost: most likely the player went on.
    pub(super) fn last_cmd(&self, i: usize) -> Usercmd {
        self.world.told[i].last
    }
    pub(super) fn heard_from(&mut self, e: i32, cmd: Usercmd) -> Result<()> {
        let told = &mut self.world.told[slot(e)?];
        told.at = self.world.time;
        told.last = Usercmd {
            buttons: 0, // avoid multiple fires on lag
            ..cmd
        };
        if cmd.msec <= 50 {
            // A longer one ran in pieces, and only those were held to what a player may look.
            told.last.angles[0] = cmd.angles[0].clamp(-70., 80.)
        }
        Ok(())
    }
}
