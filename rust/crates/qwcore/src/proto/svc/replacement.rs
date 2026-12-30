//! Replacement deltas (`FTE_PEXT2_REPLACEMENTDELTAS`): entities that stay until the server changes them. The players come
//! this way too, and there is no `svc_playerinfo` then. Follows ezQuake's `CL_RD_*`.

use super::{Error, PF_DEAD, PF_ON_GROUND, PF_PMC_SHIFT, PF_SOLID, Parser, PlayerState};
use super::{RD_MAX_EDICTS, RdEntity, Result};
use crate::proto::consts::*;
use crate::proto::msg::Reader;

const UF_FRAME: u32 = 1 << 0;
const UF_ORIGINXY: u32 = 1 << 1;
const UF_ORIGINZ: u32 = 1 << 2;
const UF_ANGLESXZ: u32 = 1 << 3;
const UF_ANGLESY: u32 = 1 << 4;
const UF_EFFECTS: u32 = 1 << 5;
const UF_PREDINFO: u32 = 1 << 6;
const UF_EXTEND1: u32 = 1 << 7;
const UF_RESET: u32 = 1 << 8;
const UF_16BIT: u32 = 1 << 9;
const UF_MODEL: u32 = 1 << 10;
const UF_SKIN: u32 = 1 << 11;
const UF_COLORMAP: u32 = 1 << 12;
const UF_SOLID: u32 = 1 << 13;
const UF_FLAGS: u32 = 1 << 14;
const UF_EXTEND2: u32 = 1 << 15;
const UF_ALPHA: u32 = 1 << 16;
const UF_SCALE: u32 = 1 << 17;
const UF_BONEDATA: u32 = 1 << 18;
const UF_DRAWFLAGS: u32 = 1 << 19;
const UF_TAGINFO: u32 = 1 << 20;
const UF_LIGHT: u32 = 1 << 21;
const UF_TRAILEFFECT: u32 = 1 << 22;
const UF_EXTEND3: u32 = 1 << 23;
const UF_COLORMOD: u32 = 1 << 24;
const UF_GLOW: u32 = 1 << 25;
const UF_FATNESS: u32 = 1 << 26;
const UF_MODELINDEX2: u32 = 1 << 27;
const UF_GRAVITYDIR: u32 = 1 << 28;
const UF_EFFECTS2_OLD: u32 = 1 << 29;
const UF_UNUSED1: u32 = 1 << 30;
const UF_EXTEND4: u32 = 1 << 31;

/// C's `remainderf(angle, 360)`: the nearest whole turn goes, and half a turn goes to the even one.
fn within_half_turn(angle: f32) -> f32 {
    let two_turns = angle % 720.0; // exact, and so are the subtractions
    let size = two_turns.abs();
    let left = if size <= 180.0 {
        size
    } else if size < 540.0 {
        size - 360.0
    } else {
        size - 720.0
    };
    if left == 0.0 {
        return 0.0_f32.copysign(angle);
    }
    if angle < 0.0 { -left } else { left }
}

impl Parser {
    pub(super) fn rd(&self) -> bool {
        self.ext.fte2 & FTE2_REPLACEMENT_DELTAS != 0
    }

    /// The number of an entity: with replacement deltas 15 bits, or 23; else a short.
    pub(super) fn entity_ref(&self, r: &mut Reader<'_>) -> Result<i32> {
        if !self.rd() {
            return Ok(r.i16()?.into());
        }
        let n = i32::from(r.u16()?);
        if n & 0x8000 == 0 {
            return Ok(n);
        }
        Ok((n & 0x7fff) << 8 | i32::from(r.u8()?))
    }

    /// Entities present in the current frame.
    pub fn rd_live(&self) -> usize {
        self.rd_entities.iter().filter(|e| e.number != 0).count()
    }

    /// One record, on top of the entity's last state or of its baseline.
    pub(super) fn read_rd_state(
        &self,
        r: &mut Reader<'_>,
        old: Option<&RdEntity>,
        base: Option<&RdEntity>,
        number: usize,
    ) -> Result<RdEntity> {
        let mut bits = u32::from(r.u8()?);
        for (extend, shift) in [(UF_EXTEND1, 8), (UF_EXTEND2, 16), (UF_EXTEND3, 24)] {
            if bits & extend != 0 {
                bits |= u32::from(r.u8()?) << shift;
            }
        }
        if bits & (UF_BONEDATA | UF_UNUSED1 | UF_EXTEND4) != 0 {
            return Err(Error::Invalid("bits of a replacement delta"));
        }
        let on = |bit| bits & bit != 0;
        let from = if on(UF_RESET) { base } else { old };
        let mut e = from.copied().unwrap_or_default();
        e.number = number;
        let wide = on(UF_16BIT);
        let index = |r: &mut Reader<'_>| -> Result<i32> {
            Ok(if wide {
                r.u16()?.into()
            } else {
                r.u8()?.into()
            })
        };
        let floats = self.ext.mvd1 & MVD_FLOAT_COORDS != 0;
        let coord = |r: &mut Reader<'_>| if floats { r.f32() } else { r.coord() };
        let pred = on(UF_PREDINFO);
        let angle = |r: &mut Reader<'_>| if pred { r.angle16() } else { r.angle() };

        if on(UF_FRAME) {
            e.frame = index(r)?;
        }
        if on(UF_ORIGINXY) {
            e.origin[0] = coord(r)?;
            e.origin[1] = coord(r)?;
        }
        if on(UF_ORIGINZ) {
            e.origin[2] = coord(r)?;
        }
        if on(UF_ANGLESXZ) {
            e.angles[0] = angle(r)?;
            e.angles[2] = angle(r)?;
        }
        if on(UF_ANGLESY) {
            e.angles[1] = angle(r)?;
        }
        match (on(UF_EFFECTS), on(UF_EFFECTS2_OLD)) {
            (true, true) => e.effects = r.u32()?,
            (false, true) => e.effects = r.u16()?.into(),
            (true, false) => e.effects = r.u8()?.into(),
            (false, false) => {}
        }
        e.movement = [0; 3];
        e.velocity = [0; 3];
        e.msec = 0;
        if pred {
            read_prediction(r, &mut e)?;
        }
        for (i, scale) in [if pred { -3.0 } else { -1.0 }, 1.0, 1.0]
            .into_iter()
            .enumerate()
        {
            if on(if i == 1 { UF_ANGLESY } else { UF_ANGLESXZ }) {
                e.view[i] = within_half_turn(e.angles[i] * scale);
            }
        }
        if on(UF_MODEL) {
            e.modelindex = index(r)?;
        }
        if on(UF_SKIN) {
            e.skinnum = if wide {
                r.i16()?.into()
            } else {
                r.u8()?.into()
            };
        }
        if on(UF_COLORMAP) {
            e.colormap = r.u8()?.into();
        }
        if on(UF_SOLID) {
            e.solid = r.u16()? != 0;
        }
        if on(UF_FLAGS) {
            r.u8()?;
        }
        if on(UF_ALPHA) {
            e.alpha = r.u8()?;
        }
        if on(UF_SCALE) {
            r.u8()?;
        }
        if on(UF_DRAWFLAGS) && r.u8()? & 7 >= 6 {
            r.u8()?; // abslight with MLS_ADDLIGHT and above
        }
        if on(UF_TAGINFO) {
            let tag = self.entity_ref(r)?;
            check_edict(tag.into())?;
            r.u8()?;
        }
        if on(UF_LIGHT) {
            r.skip(10)?;
        }
        if on(UF_TRAILEFFECT) && r.u16()? & 0x8000 != 0 {
            r.u16()?; // emit effect
        }
        if on(UF_COLORMOD) {
            r.skip(3)?;
        }
        if on(UF_GLOW) {
            r.skip(5)?;
        }
        if on(UF_FATNESS) {
            r.u8()?;
        }
        if on(UF_MODELINDEX2) {
            e.modelindex2 = index(r)?;
        }
        if on(UF_GRAVITYDIR) {
            r.skip(2)?;
        }
        for model in [e.modelindex, e.modelindex2] {
            if model >= 4096 {
                return Err(Error::OutOfRange {
                    what: "model index",
                    value: model.into(),
                });
            }
        }
        if !e.origin.iter().all(|v| v.is_finite()) {
            return Err(Error::Invalid("origin: not finite"));
        }
        Ok(e)
    }

    /// `svc_fte_updateentities`: builds the next frame aside and publishes it only when it is complete.
    pub(super) fn read_rd_entities(&mut self, r: &mut Reader<'_>, incoming: i32) -> Result<()> {
        let time = r.f32()?;
        if !time.is_finite() {
            return Err(Error::Invalid("frame time: not finite"));
        }
        let mut next = self.rd_entities.clone();
        next.resize(next.len().max(MAX_CLIENTS + 1), RdEntity::default());
        let mut valid = self.rd_valid;
        let mut last = 0;
        loop {
            let word = r.u16()?;
            if word == 0 {
                break;
            }
            let remove = word & 0x8000 != 0;
            let mut number = usize::from(word & 0x3fff);
            if word & 0x4000 != 0 {
                number |= usize::from(r.u8()?) << 14;
            }
            check_edict(number as i64)?;
            if number == 0 && remove && last == 0 {
                // the reset-world marker
                next.fill(RdEntity::default());
                valid = true;
                self.rd_resets += 1;
                continue;
            }
            if number <= last {
                return Err(Error::Invalid("order of the entity numbers"));
            }
            last = number;
            if remove {
                if let Some(e) = next.get_mut(number) {
                    *e = RdEntity::default();
                }
                continue;
            }
            if number >= next.len() {
                next.resize(number + 1, RdEntity::default());
            }
            let old = Some(&next[number]).filter(|e| e.number != 0);
            let base = self.rd_baselines.get(number).filter(|e| e.number != 0);
            next[number] = self.read_rd_state(r, old, base, number)?;
        }
        if !valid {
            return Ok(()); // wait for the reset-world marker
        }
        self.rd_entities = next;
        self.rd_valid = true;
        self.rd_time = time;
        self.valid_sequence = incoming;
        for (st, e) in self.player_states.iter_mut().zip(&self.rd_entities[1..]) {
            if e.number != 0 {
                *st = as_player(e, self.last_sequence);
            } else if st.sequence != self.last_sequence {
                st.sequence = 0; // not in this frame, unless a svc_playerinfo just brought him
            }
        }
        Ok(())
    }
}

pub(super) fn check_edict(number: i64) -> Result<()> {
    if number < RD_MAX_EDICTS as i64 {
        return Ok(());
    }
    Err(Error::OutOfRange {
        what: "entity number",
        value: number,
    })
}

/// `UF_PREDINFO`: the last command of a player and how he moves.
fn read_prediction(r: &mut Reader<'_>, e: &mut RdEntity) -> Result<()> {
    let bits = r.u8()?;
    for (i, v) in e.movement.iter_mut().enumerate() {
        if bits & (1 << i) != 0 {
            *v = r.i16()?;
        }
    }
    if bits & 8 != 0 {
        e.pmovetype = r.u8()?;
    }
    if bits & 16 != 0 {
        e.velocity[0] = r.i16()?;
        e.velocity[1] = r.i16()?;
    }
    if bits & 32 != 0 {
        e.velocity[2] = r.i16()?;
    }
    if bits & 64 != 0 {
        e.msec = r.u8()?.into();
    }
    if bits & 128 != 0 {
        // 7 or 15 bits
        e.weaponframe = r.u8()?.into();
        if e.weaponframe & 128 != 0 {
            e.weaponframe = (e.weaponframe & 127) | i32::from(r.u8()?) << 7;
        }
    }
    Ok(())
}

/// `CL_RD_ToPlayer`.
fn as_player(e: &RdEntity, sequence: i32) -> PlayerState {
    let kind = e.pmovetype & 63; // MOVETYPE_*: 0 none, 5 fly, 6 toss, 8 noclip, 10 bounce, 15 lock
    let pmc = match kind {
        0 => 5,
        5 => 4,
        8 => 3,
        15 => 6,
        _ => i32::from(e.pmovetype & 64 != 0),
    };
    let when = |on, flag| if on { flag } else { 0 };
    PlayerState {
        flags: pmc << PF_PMC_SHIFT
            | when(e.pmovetype & 128 != 0, PF_ON_GROUND)
            | when(e.solid, PF_SOLID)
            | when(matches!(kind, 6 | 10), PF_DEAD),
        frame: e.frame,
        msec: e.msec,
        modelindex: e.modelindex,
        skinnum: e.skinnum,
        effects: e.effects.cast_signed(),
        weaponframe: e.weaponframe,
        alpha: e.alpha,
        origin: e.origin,
        velocity: e.velocity.map(|v| f32::from(v) / 8.0),
        viewangles: e.view,
        movement: e.movement,
        weapon: 0,
        sequence,
    }
}

#[cfg(test)]
mod tests {
    use super::within_half_turn;

    #[test]
    fn half_turns_go_to_the_even_side() {
        for (angle, want) in [
            (0.0, 0.0),
            (180.0, 180.0),
            (-180.0, -180.0),
            (181.0, -179.0),
            (360.0, 0.0),
            (539.0, 179.0),
            (540.0, -180.0),
            (-540.0, 180.0),
            (900.0, 180.0),
            (-725.5, -5.5),
        ] {
            assert_eq!(within_half_turn(angle), want, "{angle}");
        }
    }
}
