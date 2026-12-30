//! Entities and players as QuakeWorld sends them: baselines, deltas and `svc_playerinfo`.

use super::{EntityState, Error, Parser, PlayerState, Result, UPDATE_MASK};
use crate::proto::consts::*;
use crate::proto::msg::Reader;

const U_ORIGIN1: i32 = 1 << 9;
const U_ORIGIN2: i32 = 1 << 10;
const U_ORIGIN3: i32 = 1 << 11;
const U_ANGLE2: i32 = 1 << 12;
const U_FRAME: i32 = 1 << 13;
const U_REMOVE: i32 = 1 << 14;
const U_MOREBITS: i32 = 1 << 15;
const U_ANGLE1: i32 = 1 << 0;
const U_ANGLE3: i32 = 1 << 1;
const U_MODEL: i32 = 1 << 2;
const U_COLORMAP: i32 = 1 << 3;
const U_SKIN: i32 = 1 << 4;
const U_EFFECTS: i32 = 1 << 5;
const U_FTE_EVENMORE: i32 = 1 << 7;

const U_FTE_TRANS: i32 = 1 << 1;
const U_FTE_MODELDBL: i32 = 1 << 3;
const U_FTE_ENTITYDBL: i32 = 1 << 5;
const U_FTE_ENTITYDBL2: i32 = 1 << 6;
const U_FTE_YETMORE: i32 = 1 << 7;
const U_FTE_COLOURMOD: i32 = 1 << 10;

const PF_MSEC: i32 = 1 << 0;
const PF_COMMAND: i32 = 1 << 1;
const PF_VELOCITY1: i32 = 1 << 2;
const PF_MODEL: i32 = 1 << 5;
const PF_SKINNUM: i32 = 1 << 6;
const PF_EFFECTS: i32 = 1 << 7;
const PF_WEAPONFRAME: i32 = 1 << 8;
const PF_GIB: i32 = 1 << 10;
const PF_EXTRA_PFS: i32 = 1 << 15;
const PF_TRANS_Z: i32 = 1 << 17;

/// `MAX_MVD_PACKET_ENTITIES`, as ezQuake whatever was agreed: demos of KTX servers pass the 64 of the protocol.
const MAX_PACKET_ENTITIES: usize = 300;

pub(super) fn read_baseline(r: &mut Reader<'_>, e: &mut EntityState) -> Result<()> {
    e.modelindex = r.u8()?.into();
    e.frame = r.u8()?.into();
    e.colormap = r.u8()?.into();
    e.skinnum = r.u8()?.into();
    for i in 0..3 {
        e.origin[i] = r.coord()?;
        e.angles[i] = r.angle()?;
    }
    Ok(())
}

pub(super) fn read_delta(
    r: &mut Reader<'_>,
    ext: Extensions,
    from: &EntityState,
    word: u16,
) -> Result<EntityState> {
    let mut to = *from;
    let mut number = usize::from(word & 511);
    let mut bits = i32::from(word) & !511;
    if bits & U_MOREBITS != 0 {
        bits |= i32::from(r.u8()?);
    }
    let mut more = 0;
    if bits & U_FTE_EVENMORE != 0 && ext.fte != 0 {
        more = i32::from(r.u8()?);
        if more & U_FTE_YETMORE != 0 {
            more |= i32::from(r.u8()?) << 8;
        }
    }
    to.flags = bits;
    if bits & U_MODEL != 0 {
        to.modelindex = r.u8()?.into();
        if more & U_FTE_MODELDBL != 0 {
            to.modelindex += 256;
        }
    } else if more & U_FTE_MODELDBL != 0 {
        to.modelindex = r.i16()?.into();
    }
    for (bit, field) in [
        (U_FRAME, &mut to.frame),
        (U_COLORMAP, &mut to.colormap),
        (U_SKIN, &mut to.skinnum),
        (U_EFFECTS, &mut to.effects),
    ] {
        if bits & bit != 0 {
            *field = r.u8()?.into();
        }
    }
    let floats = ext.mvd1 & MVD_FLOAT_COORDS != 0;
    for (i, (origin, angle)) in [
        (U_ORIGIN1, U_ANGLE1),
        (U_ORIGIN2, U_ANGLE2),
        (U_ORIGIN3, U_ANGLE3),
    ]
    .into_iter()
    .enumerate()
    {
        if bits & origin != 0 {
            to.origin[i] = if floats { r.f32()? } else { r.coord()? };
        }
        if bits & angle != 0 {
            to.angles[i] = r.angle()?;
        }
    }
    if more & U_FTE_TRANS != 0 && ext.fte & FTE_TRANS != 0 {
        to.trans = r.u8()?;
    }
    if more & U_FTE_COLOURMOD != 0 && ext.fte & FTE_COLOUR_MOD != 0 {
        for c in &mut to.colourmod {
            *c = r.u8()?;
        }
    }
    if more & U_FTE_ENTITYDBL != 0 {
        number += 512;
    }
    if more & U_FTE_ENTITYDBL2 != 0 {
        number += 1024;
    }
    to.number = check_number(number)?;
    Ok(to)
}

fn check_number(number: usize) -> Result<usize> {
    if number < MAX_EDICTS {
        return Ok(number);
    }
    Err(Error::OutOfRange {
        what: "entity number",
        value: number as i64,
    })
}

/// Reads the rest of an entity packet that cannot be used.
fn read_away(r: &mut Reader<'_>, ext: Extensions) -> Result<()> {
    loop {
        match r.u16()? {
            0 => return Ok(()),
            word => read_delta(r, ext, &EntityState::default(), word)?,
        };
    }
}

/// The entities of a packet on top of `old`. `None`: a full packet has something only a delta may have, and the caller
/// must read the rest away.
fn read_packet(
    r: &mut Reader<'_>,
    ext: Extensions,
    baselines: &[EntityState],
    old: &[EntityState],
    full: bool,
) -> Result<Option<Vec<EntityState>>> {
    let long_numbers = ext.fte & (FTE_ENTITY_DBL | FTE_ENTITY_DBL2) != 0;
    let mut out = Vec::with_capacity(old.len() + 8);
    let mut old = old.iter().peekable();
    loop {
        let word = r.u16()?;
        if word == 0 {
            out.extend(old);
            break;
        }
        let bits = i32::from(word);
        let extra = bits & U_MOREBITS != 0 && long_numbers;
        let mut number = usize::from(word & 511);
        if extra {
            // only a look: read_delta reads these bytes again
            let mut ahead = r.clone();
            if i32::from(ahead.u8()?) & U_FTE_EVENMORE != 0 {
                let more = i32::from(ahead.u8()?);
                if more & U_FTE_ENTITYDBL != 0 {
                    number += 512;
                }
                if more & U_FTE_ENTITYDBL2 != 0 {
                    number += 1024;
                }
            }
        }
        check_number(number)?;
        while let Some(e) = old.next_if(|e| e.number < number) {
            if full {
                return Ok(None);
            }
            out.push(*e);
        }
        let known = old.next_if(|e| e.number == number);
        if bits & U_REMOVE != 0 {
            if extra && i32::from(r.u8()?) & U_FTE_EVENMORE != 0 {
                r.u8()?;
            }
            if full && known.is_none() {
                return Ok(None);
            }
            continue;
        }
        let from = known.or_else(|| baselines.get(number));
        let e = read_delta(r, ext, from.unwrap_or(&EntityState::default()), word)?;
        if out.len() >= MAX_PACKET_ENTITIES {
            return Err(Error::TooMany("entities in a packet"));
        }
        out.push(e);
    }
    if out.len() > MAX_PACKET_ENTITIES {
        return Err(Error::TooMany("entities in a packet"));
    }
    Ok(Some(out))
}

impl Parser {
    /// The frame of a packet.
    pub(super) fn frame_index(sequence: i32) -> usize {
        (sequence & UPDATE_MASK) as usize
    }

    /// Reads away what cannot be used and leaves this packet without a frame.
    fn drop_packet(&mut self, r: &mut Reader<'_>, frame: usize) -> Result<()> {
        self.entity_flushes += 1;
        read_away(r, self.ext)?;
        self.valid_sequence = 0;
        self.frames[frame].valid = false;
        Ok(())
    }

    pub(super) fn read_packet_entities(
        &mut self,
        r: &mut Reader<'_>,
        delta: bool,
        incoming: i32,
        outgoing: i32,
    ) -> Result<()> {
        let new = Self::frame_index(incoming);
        self.frames[new].valid = true;
        let mut old: &[EntityState] = &[];
        if delta {
            let mut from = i32::from(r.u8()?);
            let mut base = self.frames[new].delta_sequence;
            let mut outgoing = outgoing;
            if self.mvd {
                base = incoming.wrapping_sub(1);
                from = base;
                outgoing = incoming;
            }
            let old_frame = &self.frames[Self::frame_index(base)];
            let most = UPDATE_MASK;
            if base <= 0
                || outgoing.wrapping_sub(incoming) >= most
                || from & UPDATE_MASK != base & UPDATE_MASK
                || outgoing.wrapping_sub(base) >= most
                || !old_frame.valid
                || old_frame.sequence != base
            {
                return self.drop_packet(r, new);
            }
            old = &old_frame.entities;
        }
        self.valid_sequence = incoming;
        let read = read_packet(r, self.ext, &self.baselines, old, !delta);
        self.frames[new].sequence = incoming;
        match read? {
            Some(entities) => self.frames[new].entities = entities,
            None => self.drop_packet(r, new)?,
        }
        Ok(())
    }

    pub(super) fn read_playerinfo(&mut self, r: &mut Reader<'_>) -> Result<()> {
        let slot = self.client(r)?;
        if self.mvd {
            return self.read_mvd_playerinfo(r, slot);
        }
        let (ext, player_model) = (self.ext, self.player_model);
        let hands = self.zext() & Z_EXT_VWEP != 0;
        let st = &mut self.player_states[slot];
        *st = PlayerState {
            sequence: self.last_sequence,
            ..Default::default()
        };
        let mut flags = i32::from(r.u16()?);
        if ext.fte & FTE_TRANS != 0 {
            if flags & PF_EXTRA_PFS != 0 {
                flags |= i32::from(r.u8()?) << 16;
            }
        } else {
            flags = (flags & 0x3fff) | (flags & 0xc000) << 8;
        }
        st.flags = flags;
        for v in &mut st.origin {
            *v = if ext.mvd1 & MVD_FLOAT_COORDS != 0 {
                r.f32()?
            } else {
                r.coord()?
            };
        }
        st.frame = r.u8()?.into();
        if flags & PF_MSEC != 0 {
            st.msec = r.u8()?.into();
        }
        if flags & PF_COMMAND != 0 {
            let held = read_command(r, st)?;
            if hands && flags & PF_GIB == 0 {
                st.weapon = held;
            }
        }
        for (i, v) in st.velocity.iter_mut().enumerate() {
            if flags & (PF_VELOCITY1 << i) != 0 {
                *v = r.i16()?.into();
            }
        }
        st.modelindex = if flags & PF_MODEL != 0 {
            r.u8()?.into()
        } else {
            player_model
        };
        if flags & PF_SKINNUM != 0 {
            read_skin(r, st, flags & PF_MODEL != 0)?;
        }
        if flags & PF_EFFECTS != 0 {
            st.effects = r.u8()?.into();
        }
        if flags & PF_WEAPONFRAME != 0 {
            st.weaponframe = r.u8()?.into();
        }
        if flags & PF_TRANS_Z != 0 && ext.fte & FTE_TRANS != 0 {
            st.alpha = r.u8()?;
        }
        Ok(())
    }

    /// ezQuake's `CL_ParsePlayerinfo` with `cls.mvdplayback`: `DF_*` bits over the last state of this player.
    fn read_mvd_playerinfo(&mut self, r: &mut Reader<'_>, slot: usize) -> Result<()> {
        const DF_ORIGIN: i32 = 1;
        const DF_ANGLES: i32 = 1 << 3;
        const DF_EFFECTS: i32 = 1 << 6;
        const DF_SKINNUM: i32 = 1 << 7;
        const DF_DEAD: i32 = 1 << 8;
        const DF_GIB: i32 = 1 << 9;
        const DF_WEAPONFRAME: i32 = 1 << 10;
        const DF_MODEL: i32 = 1 << 11;
        let floats = self.ext.mvd1 & MVD_FLOAT_COORDS != 0;
        let st = &mut self.player_states[slot];
        if st.sequence == 0 || self.last_sequence.wrapping_sub(st.sequence) >= UPDATE_MASK {
            *st = PlayerState::default(); // nothing recent to build on
        }
        st.sequence = self.last_sequence;
        let bits = i32::from(r.u16()?);
        let when = |bit, flag| if bits & bit != 0 { flag } else { 0 };
        st.flags = when(DF_DEAD, super::PF_DEAD) | when(DF_GIB, PF_GIB);
        st.frame = r.u8()?.into();
        st.msec = 0;
        for (i, v) in st.origin.iter_mut().enumerate() {
            if bits & (DF_ORIGIN << i) != 0 {
                *v = if floats { r.f32()? } else { r.coord()? };
            }
        }
        for (i, v) in st.viewangles.iter_mut().enumerate() {
            if bits & (DF_ANGLES << i) != 0 {
                *v = r.angle16()?;
            }
        }
        if bits & DF_MODEL != 0 {
            st.modelindex = r.u8()?.into();
        } else if st.modelindex == 0 {
            st.modelindex = self.player_model; // cl_fix_mvd: old demos never send the player model
        }
        if bits & DF_SKINNUM != 0 {
            read_skin(r, st, bits & DF_MODEL != 0)?;
        }
        if bits & DF_EFFECTS != 0 {
            st.effects = r.u8()?.into();
        }
        if bits & DF_WEAPONFRAME != 0 {
            st.weaponframe = r.u8()?.into();
        }
        Ok(())
    }
}

/// The skin; with a model just read, its high bit is the ninth of the model.
fn read_skin(r: &mut Reader<'_>, st: &mut PlayerState, with_model: bool) -> Result<()> {
    st.skinnum = r.u8()?.into();
    if st.skinnum & 128 != 0 && with_model {
        st.modelindex += 256;
        st.skinnum &= 127;
    }
    Ok(())
}

/// The player's last command, as a delta from an empty one. Returns its impulse.
fn read_command(r: &mut Reader<'_>, st: &mut PlayerState) -> Result<u8> {
    const CM_ANGLES: [u8; 3] = [1 << 0, 1 << 7, 1 << 1]; // not consecutive bits; read in this order
    const CM_FORWARD: u8 = 1 << 2;
    const CM_BUTTONS: u8 = 1 << 5;
    const CM_IMPULSE: u8 = 1 << 6;
    let bits = r.u8()?;
    for (v, bit) in st.viewangles.iter_mut().zip(CM_ANGLES) {
        if bits & bit != 0 {
            *v = r.angle16()?;
        }
    }
    for (i, v) in st.movement.iter_mut().enumerate() {
        if bits & (CM_FORWARD << i) != 0 {
            *v = r.i16()?;
        }
    }
    if bits & CM_BUTTONS != 0 {
        r.u8()?;
    }
    let impulse = if bits & CM_IMPULSE != 0 { r.u8()? } else { 0 };
    r.u8()?; // msec, always sent in protocol 28
    Ok(impulse)
}
