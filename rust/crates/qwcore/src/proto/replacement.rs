//! FTE replacement deltas. Frames publish only after the entire payload validates.
use super::{Reader, effects::entity_ref, protocol::Extensions, svc::ProtocolError};
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub number: usize,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub view: [f32; 3],
    pub model: u16,
    pub model2: u16,
    pub frame: u16,
    pub skin: i16,
    pub colormap: u8,
    pub effects: u32,
    pub movetype: u8,
    pub movement: [i16; 3],
    pub velocity: [i16; 3],
    pub msec: u8,
    pub weaponframe: u16,
    pub alpha: u8,
    pub solid: bool,
}
impl State {
    pub fn read(
        r: &mut Reader<'_>,
        ext: Extensions,
        old: Option<&Self>,
        base: Option<&Self>,
        number: usize,
    ) -> Result<Self, ProtocolError> {
        let mut bits = u32::from(r.u8()?);
        for (flag, shift) in [(1 << 7, 8), (1 << 15, 16), (1 << 23, 24)] {
            if bits & flag != 0 {
                bits |= u32::from(r.u8()?) << shift;
            }
        }
        if bits & ((1 << 18) | (1 << 30) | (1 << 31)) != 0 {
            return Err(ProtocolError::Invalid("RD unsupported bits"));
        }
        let mut e = if bits & 256 != 0 {
            base.cloned()
        } else {
            old.cloned()
        }
        .unwrap_or_default();
        e.number = number;
        let wide = bits & 512 != 0;
        if bits & 1 != 0 {
            e.frame = if wide { r.u16()? } else { u16::from(r.u8()?) };
        }
        if bits & 2 != 0 {
            e.origin[0] = r.coord(ext.fte & 0x8000 != 0 || ext.mvd1 & 1 != 0)?;
            e.origin[1] = r.coord(ext.fte & 0x8000 != 0 || ext.mvd1 & 1 != 0)?;
        }
        if bits & 4 != 0 {
            e.origin[2] = r.coord(ext.fte & 0x8000 != 0 || ext.mvd1 & 1 != 0)?;
        }
        let pred = bits & 64 != 0;
        if bits & 8 != 0 {
            e.angles[0] = r.angle(pred || ext.fte & 0x8000 != 0)?;
            e.angles[2] = r.angle(pred || ext.fte & 0x8000 != 0)?;
        }
        if bits & 16 != 0 {
            e.angles[1] = r.angle(pred || ext.fte & 0x8000 != 0)?;
        }
        e.effects = match (bits & 32 != 0, bits & (1 << 29) != 0) {
            (true, true) => u32::from_le_bytes(r.s32()?.to_le_bytes()),
            (false, true) => u32::from(r.u16()?),
            (true, false) => u32::from(r.u8()?),
            _ => e.effects,
        };
        e.movement.fill(0);
        e.velocity.fill(0);
        e.msec = 0;
        if pred {
            let p = r.u8()?;
            for (i, value) in e.movement.iter_mut().enumerate() {
                if p & (1 << i) != 0 {
                    *value = r.s16()?;
                }
            }
            if p & 8 != 0 {
                e.movetype = r.u8()?;
            }
            if p & 16 != 0 {
                e.velocity[0] = r.s16()?;
                e.velocity[1] = r.s16()?;
            }
            if p & 32 != 0 {
                e.velocity[2] = r.s16()?;
            }
            if p & 64 != 0 {
                e.msec = r.u8()?;
            }
            if p & 128 != 0 {
                e.weaponframe = u16::from(r.u8()?);
                if e.weaponframe & 128 != 0 {
                    e.weaponframe = (e.weaponframe & 127) | (u16::from(r.u8()?) << 7);
                }
            }
        }
        for i in 0..3 {
            if bits & if i == 1 { 16 } else { 8 } != 0 {
                let angle = e.angles[i]
                    * if i != 0 {
                        1.0
                    } else if pred {
                        -3.0
                    } else {
                        -1.0
                    };
                let remainder = angle - 360.0 * (angle / 360.0).round_ties_even();
                e.view[i] = if remainder == 0.0 {
                    0.0_f32.copysign(angle)
                } else {
                    remainder
                };
            }
        }
        if bits & (1 << 10) != 0 {
            e.model = if wide { r.u16()? } else { u16::from(r.u8()?) };
        }
        if bits & (1 << 11) != 0 {
            e.skin = if wide { r.s16()? } else { i16::from(r.u8()?) };
        }
        if bits & (1 << 12) != 0 {
            e.colormap = r.u8()?;
        }
        if bits & (1 << 13) != 0 {
            e.solid = r.u16()? != 0;
        }
        if bits & (1 << 14) != 0 {
            r.u8()?;
        }
        if bits & (1 << 16) != 0 {
            e.alpha = r.u8()?;
        }
        if bits & (1 << 17) != 0 {
            r.u8()?;
        }
        if bits & (1 << 19) != 0 && r.u8()? & 7 >= 6 {
            r.u8()?;
        }
        if bits & (1 << 20) != 0 {
            if entity_ref(r, ext)? >= 32768 {
                return Err(ProtocolError::Invalid("RD tag"));
            }
            r.u8()?;
        }
        if bits & (1 << 21) != 0 {
            r.take(10)?;
        }
        if bits & (1 << 22) != 0 && r.u16()? & 0x8000 != 0 {
            r.u16()?;
        }
        if bits & (1 << 24) != 0 {
            r.take(3)?;
        }
        if bits & (1 << 25) != 0 {
            r.take(5)?;
        }
        if bits & (1 << 26) != 0 {
            r.u8()?;
        }
        if bits & (1 << 27) != 0 {
            e.model2 = if wide { r.u16()? } else { u16::from(r.u8()?) };
        }
        if bits & (1 << 28) != 0 {
            r.take(2)?;
        }
        if e.model >= 4096 || e.model2 >= 4096 || !e.origin.iter().all(|v| v.is_finite()) {
            return Err(ProtocolError::Invalid("RD model or origin"));
        }
        Ok(e)
    }
}
#[derive(Debug, Default)]
pub struct Frames {
    pub entities: Vec<State>,
    pub baselines: Vec<State>,
    pub valid: bool,
    pub time: f32,
    pub resets: u64,
}
impl Frames {
    pub fn read(&mut self, r: &mut Reader<'_>, ext: Extensions) -> Result<(), ProtocolError> {
        let time = r.f32()?;
        if !time.is_finite() {
            return Err(ProtocolError::Invalid("RD time"));
        }
        if self.baselines.is_empty() {
            self.baselines.resize_with(32768, State::default);
        }
        let mut next = self.entities.clone();
        if next.len() < 33 {
            next.resize_with(33, State::default);
        }
        let mut valid = self.valid;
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
            if number >= 32768 {
                return Err(ProtocolError::Invalid("RD entity number"));
            }
            if number == 0 && remove && last == 0 {
                next.fill(State::default());
                valid = true;
                self.resets += 1;
                continue;
            }
            if number == 0 || number <= last {
                return Err(ProtocolError::Invalid("RD entity ordering"));
            }
            last = number;
            if number >= next.len() {
                if remove {
                    continue;
                }
                next.resize_with(number + 1, State::default);
            }
            if remove {
                next[number] = State::default();
                continue;
            }
            let old = if next[number].number != 0 {
                Some(&next[number])
            } else {
                None
            };
            let base = if self.baselines[number].number != 0 {
                Some(&self.baselines[number])
            } else {
                None
            };
            next[number] = State::read(r, ext, old, base, number)?;
        }
        if valid {
            self.entities = next;
            self.valid = true;
            self.time = time;
        }
        Ok(())
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            number: 0,
            origin: [0.0; 3],
            angles: [0.0; 3],
            view: [0.0; 3],
            model: 0,
            model2: 0,
            frame: 0,
            skin: 0,
            colormap: 0,
            effects: 0,
            movetype: 0,
            movement: [0; 3],
            velocity: [0; 3],
            msec: 0,
            weaponframe: 0,
            alpha: 255,
            solid: false,
        }
    }
}
impl Frames {
    pub fn update_players(&self, players: &mut [super::entities::Player; 32], sequence: i32) {
        for (slot, player) in players.iter_mut().enumerate() {
            let Some(e) = self.entities.get(slot + 1).filter(|e| e.number != 0) else {
                if player.sequence != sequence {
                    player.sequence = 0;
                }
                continue;
            };
            let kind = e.movetype & 63;
            let pmc = match kind {
                0 => 5,
                5 => 4,
                8 => 3,
                15 => 6,
                _ => u32::from(e.movetype & 64 != 0),
            };
            *player = super::entities::Player {
                sequence,
                flags: (pmc << 11)
                    | if e.movetype & 128 != 0 { 1 << 22 } else { 0 }
                    | if e.solid { 1 << 23 } else { 0 }
                    | if kind == 6 || kind == 10 { 512 } else { 0 },
                frame: e.frame,
                msec: e.msec,
                model: usize::from(e.model),
                skin: e.skin,
                effects: e.effects,
                weaponframe: e.weaponframe,
                alpha: e.alpha,
                origin: e.origin,
                velocity: e.velocity.map(|v| f32::from(v) / 8.0),
                angles: e.view,
                movement: e.movement,
                ..super::entities::Player::default()
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::Writer;
    fn packet() -> Vec<u8> {
        let mut w = Writer::default();
        w.f32(1.0);
        w.s16(i16::MIN);
        w.s16(1);
        w.u8(1);
        w.u8(7);
        w.s16(0);
        w.bytes
    }
    #[test]
    fn reset_and_truncation_publish_only_complete_frames() {
        let ext = Extensions {
            fte2: 8,
            ..Extensions::default()
        };
        let mut frames = Frames::default();
        frames.read(&mut Reader::new(&packet()), ext).unwrap();
        assert!(frames.valid);
        assert_eq!(frames.entities[1].frame, 7);
        let previous = frames.entities.clone();
        let bytes = packet();
        for end in 0..bytes.len() {
            assert!(frames.read(&mut Reader::new(&bytes[..end]), ext).is_err());
            assert_eq!(frames.entities, previous);
        }
        let mut w = Writer::default();
        w.f32(f32::NAN);
        w.s16(0);
        assert!(frames.read(&mut Reader::new(&w.bytes), ext).is_err());
    }
    #[test]
    fn predicted_angles_preserve_remainder_sign_and_half_turns() {
        let ext = Extensions::default();
        let mut w = Writer::default();
        w.u8(8 | 64);
        w.s16(0);
        w.s16(0);
        w.u8(0);
        let state = State::read(&mut Reader::new(&w.bytes), ext, None, None, 1).unwrap();
        assert_eq!(state.view[0].to_bits(), (-0.0_f32).to_bits());
        let mut w = Writer::default();
        w.u8(8 | 64);
        w.s16(i16::MIN);
        w.s16(0);
        w.u8(0);
        let state = State::read(&mut Reader::new(&w.bytes), ext, None, None, 1).unwrap();
        assert_eq!(state.view[0], -180.0);
    }
    #[test]
    fn invalid_model_and_nan_coordinates_rejected() {
        let ext = Extensions {
            fte2: 8,
            fte: 0x8000,
            ..Extensions::default()
        };
        let mut w = Writer::default();
        w.u8(128);
        w.u8(6);
        w.s16(4096);
        assert!(State::read(&mut Reader::new(&w.bytes), ext, None, None, 1).is_err());
        let mut w = Writer::default();
        w.u8(4);
        w.f32(f32::NAN);
        assert!(State::read(&mut Reader::new(&w.bytes), ext, None, None, 1).is_err());
    }
}
