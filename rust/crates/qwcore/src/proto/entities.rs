//! Classic packet entity and player state wire decoding.
use super::{
    Reader,
    protocol::{Extensions, MAX_EDICTS},
    svc::ProtocolError,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub number: usize,
    pub flags: u16,
    pub model: i32,
    pub frame: u16,
    pub colormap: u8,
    pub skin: i16,
    pub effects: u32,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub alpha: u8,
    pub colourmod: [u8; 3],
}
impl Default for Entity {
    fn default() -> Self {
        Self {
            number: 0,
            flags: 0,
            model: 0,
            frame: 0,
            colormap: 0,
            skin: 0,
            effects: 0,
            origin: [0.0; 3],
            angles: [0.0; 3],
            alpha: 255,
            colourmod: [32; 3],
        }
    }
}
impl Entity {
    pub fn baseline(r: &mut Reader<'_>, ext: Extensions) -> Result<Self, ProtocolError> {
        let mut e = Self {
            model: i32::from(r.u8()?),
            frame: u16::from(r.u8()?),
            colormap: r.u8()?,
            skin: i16::from(r.u8()?),
            ..Self::default()
        };
        for i in 0..3 {
            e.origin[i] = r.coord(ext.fte & 0x8000 != 0)?;
            e.angles[i] = r.angle(ext.fte & 0x8000 != 0)?;
        }
        Ok(e)
    }
    pub fn delta(
        &self,
        r: &mut Reader<'_>,
        word: u16,
        ext: Extensions,
    ) -> Result<Self, ProtocolError> {
        let mut e = self.clone();
        e.number = usize::from(word & 511);
        let mut bits = word & !511;
        if bits & 0x8000 != 0 {
            bits |= u16::from(r.u8()?);
        }
        let mut more = 0_u16;
        if bits & 128 != 0 && ext.fte != 0 {
            more = u16::from(r.u8()?);
            if more & 128 != 0 {
                more |= u16::from(r.u8()?) << 8;
            }
        }
        e.flags = bits;
        if bits & 4 != 0 {
            e.model = i32::from(r.u8()?) + if more & 8 != 0 { 256 } else { 0 };
        } else if more & 8 != 0 {
            e.model = i32::from(r.s16()?);
        }
        if bits & (1 << 13) != 0 {
            e.frame = u16::from(r.u8()?);
        }
        if bits & 8 != 0 {
            e.colormap = r.u8()?;
        }
        if bits & 16 != 0 {
            e.skin = i16::from(r.u8()?);
        }
        if bits & 32 != 0 {
            e.effects = u32::from(r.u8()?);
        }
        for (i, angle_bit) in [1, 1 << 12, 2].into_iter().enumerate() {
            if bits & (1 << (9 + i)) != 0 {
                e.origin[i] = r.coord(ext.fte & 0x8000 != 0 || ext.mvd1 & 1 != 0)?;
            }
            if bits & angle_bit != 0 {
                e.angles[i] = r.angle(ext.fte & 0x8000 != 0)?;
            }
        }
        if more & 2 != 0 && ext.fte & 8 != 0 {
            e.alpha = r.u8()?;
        }
        if more & (1 << 10) != 0 && ext.fte & 0x80000 != 0 {
            for colour in &mut e.colourmod {
                *colour = r.u8()?;
            }
        }
        if more & 32 != 0 {
            e.number += 512;
        }
        if more & 64 != 0 {
            e.number += 1024;
        }
        if e.number >= MAX_EDICTS {
            return Err(ProtocolError::Invalid("entity number"));
        }
        Ok(e)
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Frame {
    pub delta_sequence: i32,
    pub sequence: i32,
    pub valid: bool,
    pub entities: Vec<Entity>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Writer;
    #[test]
    fn baseline_signed_coordinates_and_angles() {
        let bytes = [3, 4, 5, 6, 248, 255, 128, 8, 0, 64, 0, 0, 0];
        let e = Entity::baseline(&mut Reader::new(&bytes), Extensions::default()).unwrap();
        assert_eq!(e.model, 3);
        assert_eq!(e.origin, [-1.0, 1.0, 0.0]);
        assert_eq!(e.angles, [-180.0, 90.0, 0.0]);
        for len in 0..bytes.len() {
            assert!(
                Entity::baseline(&mut Reader::new(&bytes[..len]), Extensions::default()).is_err()
            );
        }
    }
    #[test]
    fn delta_preserves_base_and_reads_high_entity_bits() {
        let base = Entity {
            model: 7,
            frame: 8,
            ..Entity::default()
        };
        let mut w = Writer::default();
        w.u8(128 | 4);
        w.u8(32);
        w.u8(9);
        w.s16(16);
        let ext = Extensions {
            fte: 0x2000,
            ..Extensions::default()
        };
        let e = base
            .delta(&mut Reader::new(&w.bytes), 1 | 0x8000 | (1 << 9), ext)
            .unwrap();
        assert_eq!(e.number, 513);
        assert_eq!(e.model, 9);
        assert_eq!(e.frame, 8);
        assert_eq!(e.origin[0], 2.0);
        assert_eq!(base.model, 7);
    }
}

/// Decodes a classic packetentities frame. The caller owns sequence history.
pub fn packet_entities(
    r: &mut Reader<'_>,
    ext: Extensions,
    baselines: &[Entity],
    old: &[Entity],
    full: bool,
) -> Result<Vec<Entity>, ProtocolError> {
    let mut out = Vec::new();
    let mut old_index = 0;
    loop {
        let word = r.u16()?;
        if word == 0 {
            out.extend_from_slice(
                old.get(old_index..)
                    .ok_or(ProtocolError::Invalid("frame cursor"))?,
            );
            break;
        }
        let mut number = usize::from(word & 511);
        if word & 0x8000 != 0 && ext.fte & 0x6000 != 0 {
            let saved = r.position();
            if r.u8()? & 128 != 0 {
                let more = r.u8()?;
                if more & 32 != 0 {
                    number += 512;
                }
                if more & 64 != 0 {
                    number += 1024;
                }
            }
            r.seek(saved)?;
        }
        if number >= MAX_EDICTS {
            return Err(ProtocolError::Invalid("packet entity number"));
        }
        while old.get(old_index).is_some_and(|e| e.number < number) {
            if full {
                return Err(ProtocolError::Invalid("full frame mismatch"));
            }
            out.push(old[old_index].clone());
            old_index += 1;
        }
        let matched = old.get(old_index).is_some_and(|e| e.number == number);
        if word & 0x4000 != 0 {
            if word & 0x8000 != 0 && ext.fte & 0x6000 != 0 && r.u8()? & 128 != 0 {
                r.u8()?;
            }
            if matched {
                old_index += 1;
            } else if full {
                return Err(ProtocolError::Invalid("remove in full frame"));
            }
            continue;
        }
        let base = if matched {
            &old[old_index]
        } else {
            baselines
                .get(number)
                .ok_or(ProtocolError::Invalid("missing baseline"))?
        };
        out.push(base.delta(r, word, ext)?);
        if matched {
            old_index += 1;
        }
        if out.len() > 300 {
            return Err(ProtocolError::Invalid("packet entity limit"));
        }
    }
    if out.len() > 300 {
        return Err(ProtocolError::Invalid("packet entity limit"));
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub sequence: i32,
    pub flags: u32,
    pub frame: u16,
    pub msec: u8,
    pub model: usize,
    pub skin: i16,
    pub effects: u32,
    pub weaponframe: u16,
    pub weapon: u8,
    pub alpha: u8,
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub angles: [f32; 3],
    pub movement: [i16; 3],
}
impl Default for Player {
    fn default() -> Self {
        Self {
            sequence: 0,
            flags: 0,
            frame: 0,
            msec: 0,
            model: 0,
            skin: 0,
            effects: 0,
            weaponframe: 0,
            weapon: 0,
            alpha: 255,
            origin: [0.0; 3],
            velocity: [0.0; 3],
            angles: [0.0; 3],
            movement: [0; 3],
        }
    }
}
impl Player {
    pub fn read(
        &self,
        r: &mut Reader<'_>,
        ext: Extensions,
        mvd: bool,
        sequence: i32,
        player_model: usize,
        vwep: bool,
    ) -> Result<Self, ProtocolError> {
        if mvd {
            let mut p =
                if self.sequence == 0 || i64::from(sequence) - i64::from(self.sequence) >= 63 {
                    Self::default()
                } else {
                    self.clone()
                };
            p.sequence = sequence;
            let flags = r.u16()?;
            p.flags =
                if flags & 256 != 0 { 512 } else { 0 } | if flags & 512 != 0 { 1024 } else { 0 };
            p.frame = u16::from(r.u8()?);
            p.msec = 0;
            for (i, value) in p.origin.iter_mut().enumerate() {
                if flags & (1 << i) != 0 {
                    *value = r.coord(ext.fte & 0x8000 != 0 || ext.mvd1 & 1 != 0)?;
                }
            }
            for (i, value) in p.angles.iter_mut().enumerate() {
                if flags & (8 << i) != 0 {
                    *value = r.angle(true)?;
                }
            }
            if flags & 2048 != 0 {
                p.model = usize::from(r.u8()?);
            } else if p.model == 0 {
                p.model = player_model;
            }
            if flags & 128 != 0 {
                p.skin = i16::from(r.u8()?);
                if p.skin & 128 != 0 && flags & 2048 != 0 {
                    p.model += 256;
                    p.skin &= 127;
                }
            }
            if flags & 64 != 0 {
                p.effects = u32::from(r.u8()?);
            }
            if flags & 1024 != 0 {
                p.weaponframe = u16::from(r.u8()?);
            }
            return Ok(p);
        }
        let mut p = Self {
            sequence,
            ..Self::default()
        };
        let mut flags = u32::from(r.u16()?);
        if ext.fte & 8 != 0 {
            if flags & 0x8000 != 0 {
                flags |= u32::from(r.u8()?) << 16;
            }
        } else {
            flags = (flags & 0x3fff) | ((flags & 0xc000) << 8);
        }
        p.flags = flags;
        for value in &mut p.origin {
            *value = r.coord(ext.fte & 0x8000 != 0 || ext.mvd1 & 1 != 0)?;
        }
        p.frame = u16::from(r.u8()?);
        if flags & 1 != 0 {
            p.msec = r.u8()?;
        }
        if flags & 2 != 0 {
            let bits = r.u8()?;
            for (i, bit) in [1, 128, 2].into_iter().enumerate() {
                if bits & bit != 0 {
                    p.angles[i] = r.angle(true)?;
                }
            }
            for (i, value) in p.movement.iter_mut().enumerate() {
                if bits & (4 << i) != 0 {
                    *value = r.s16()?;
                }
            }
            if bits & 32 != 0 {
                r.u8()?;
            }
            let impulse = if bits & 64 != 0 { r.u8()? } else { 0 };
            if vwep && flags & 1024 == 0 {
                p.weapon = impulse;
            }
            r.u8()?;
        }
        for (i, value) in p.velocity.iter_mut().enumerate() {
            if flags & (4 << i) != 0 {
                *value = f32::from(r.s16()?);
            }
        }
        p.model = if flags & 32 != 0 {
            usize::from(r.u8()?)
        } else {
            player_model
        };
        if flags & 64 != 0 {
            p.skin = i16::from(r.u8()?);
            if p.skin & 128 != 0 && flags & 32 != 0 {
                p.model += 256;
                p.skin &= 127;
            }
        }
        if flags & 128 != 0 {
            p.effects = u32::from(r.u8()?);
        }
        if flags & 256 != 0 {
            p.weaponframe = u16::from(r.u8()?);
        }
        if flags & (1 << 17) != 0 && ext.fte & 8 != 0 {
            p.alpha = r.u8()?;
        }
        Ok(p)
    }
}
