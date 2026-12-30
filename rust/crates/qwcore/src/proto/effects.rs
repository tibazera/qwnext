//! Sound and temporary-entity payloads, independent of renderer/audio backends.
use super::{Reader, protocol::Extensions, svc::ProtocolError};
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub entity: i32,
    pub channel: u8,
    pub sound: i32,
    pub volume: f32,
    pub attenuation: f32,
    pub position: [f32; 3],
}
impl Default for Sound {
    fn default() -> Self {
        Self {
            entity: 0,
            channel: 0,
            sound: 0,
            volume: 1.0,
            attenuation: 1.0,
            position: [0.0; 3],
        }
    }
}
pub fn position(r: &mut Reader<'_>, ext: Extensions) -> Result<[f32; 3], ProtocolError> {
    let mut out = [0.0; 3];
    for value in &mut out {
        *value = r.coord(ext.fte & 0x8000 != 0)?;
    }
    Ok(out)
}
pub fn entity_ref(r: &mut Reader<'_>, ext: Extensions) -> Result<i32, ProtocolError> {
    if ext.fte2 & 8 == 0 {
        return Ok(i32::from(r.s16()?));
    }
    let value = u32::from(r.u16()?);
    let value = if value & 0x8000 != 0 {
        ((value & 0x7fff) << 8) | u32::from(r.u8()?)
    } else {
        value
    };
    i32::try_from(value).map_err(|_| ProtocolError::Invalid("entity reference"))
}
impl Sound {
    pub fn classic(r: &mut Reader<'_>, ext: Extensions) -> Result<Self, ProtocolError> {
        let flags = r.u16()?;
        let mut s = Self {
            entity: i32::from((flags >> 3) & 1023),
            channel: (flags & 7) as u8,
            ..Self::default()
        };
        if flags & 0x8000 != 0 {
            s.volume = f32::from(r.u8()?) / 255.0;
        }
        if flags & 0x4000 != 0 {
            s.attenuation = f32::from(r.u8()?) / 64.0;
        }
        s.sound = i32::from(r.u8()?);
        s.position = position(r, ext)?;
        Ok(s)
    }
    pub fn extended(r: &mut Reader<'_>, ext: Extensions) -> Result<Self, ProtocolError> {
        let rd = ext.fte2 & 8 != 0;
        if !rd && ext.fte & 128 == 0 {
            return Err(ProtocolError::Invalid("soundextended without extension"));
        }
        let mut flags = u32::from(r.u8()?);
        if rd && flags & 4 != 0 {
            let mut first = u32::from(r.u8()?);
            let mut count = 0;
            let mut mask = 128;
            while mask != 0 && first & mask != 0 {
                first -= mask;
                count += 1;
                mask >>= 1;
            }
            let mut more = first;
            for _ in 0..count {
                let next = u32::from(r.u8()?);
                if more > 255 {
                    return Err(ProtocolError::Invalid("sound flags"));
                }
                more = (more << 8) | next;
            }
            flags |= more << 8;
        }
        let allowed = 1
            | 2
            | 8
            | 16
            | if rd {
                4 | 64 | 128 | 256 | 512 | 1024 | 8192 | 16384 | 32768
            } else {
                0
            };
        if flags & !allowed != 0 {
            return Err(ProtocolError::Invalid("sound flags"));
        }
        let mut s = Self::default();
        if flags & 1 != 0 {
            s.volume = f32::from(r.u8()?) / 255.0;
        }
        if flags & 2 != 0 {
            s.attenuation = f32::from(r.u8()?) / 64.0;
        }
        if flags & 128 != 0 {
            r.u8()?;
        }
        if flags & 64 != 0 {
            r.s16()?;
        }
        if flags & 256 != 0 {
            r.take(6)?;
        }
        if flags & 8 != 0 {
            s.entity = if rd {
                entity_ref(r, ext)?
            } else {
                i32::from(r.u16()?)
            };
            s.channel = r.u8()?;
        } else {
            let word = r.u16()?;
            s.entity = i32::from(word >> 3);
            s.channel = (word & 7) as u8;
        }
        s.sound = if flags & 16 != 0 {
            i32::from(r.u16()?)
        } else {
            i32::from(r.u8()?)
        };
        s.position = position(r, ext)?;
        if s.entity >= 32768 || s.sound >= 4096 {
            return Err(ProtocolError::Invalid("sound index"));
        }
        Ok(s)
    }
}
#[derive(Debug, Clone, PartialEq)]
pub enum Temporary {
    Particle {
        kind: u8,
        count: u8,
        position: [f32; 3],
    },
    Beam {
        entity: i32,
        kind: u8,
        start: [f32; 3],
        end: [f32; 3],
    },
    Ignored(u8),
}
pub fn temporary(r: &mut Reader<'_>, ext: Extensions) -> Result<Temporary, ProtocolError> {
    let kind = r.u8()?;
    if matches!(kind, 5 | 6 | 9) {
        return Ok(Temporary::Beam {
            entity: entity_ref(r, ext)?,
            kind: if kind == 5 {
                1
            } else if kind == 6 {
                2
            } else {
                3
            },
            start: position(r, ext)?,
            end: position(r, ext)?,
        });
    }
    if kind == 2 || kind == 12 {
        return Ok(Temporary::Particle {
            kind,
            count: r.u8()?,
            position: position(r, ext)?,
        });
    }
    let (coords, extra) = match kind {
        18 => {
            entity_ref(r, ext)?;
            (6, 0)
        }
        17 => (6, 0),
        19 => (3, 2),
        50 | 51 => (3, 4),
        74 | 77 | 79 => (6, 1),
        52 => (7, 2),
        54 => {
            for _ in 0..9 {
                r.coord(ext.fte & 0x8000 != 0)?;
            }
            r.take(4)?;
            r.coord(ext.fte & 0x8000 != 0)?;
            return Ok(Temporary::Ignored(kind));
        }
        55 | 56 => (9, 3),
        53 => (3, 3),
        73 => (3, 5),
        76 => (9, 0),
        0..=15 | 20 | 21 | 57..=59 | 70 | 72 | 75 | 78 => {
            let at = position(r, ext)?;
            return Ok(if kind <= 13 {
                Temporary::Particle {
                    kind,
                    count: 1,
                    position: at,
                }
            } else {
                Temporary::Ignored(kind)
            });
        }
        _ => return Err(ProtocolError::Invalid("temporary entity kind")),
    };
    for _ in 0..coords {
        r.coord(ext.fte & 0x8000 != 0)?;
    }
    r.take(extra)?;
    Ok(Temporary::Ignored(kind))
}
