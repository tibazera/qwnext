//! What is heard: the sounds that a frame of the game starts, and the mixer that makes them one. The device is in `qwsound`.

mod mixer;
mod wav;

use std::collections::HashMap;
use std::sync::Arc;

use super::gameside::Noise;
use crate::fs::Vfs;
use crate::proto::svc::{Parser, Sound};
use crate::world::Vec3;
use crate::world::collision::Collision;

pub use mixer::{AMBIENTS, Mixer, Source, Static};
pub use wav::{BadWav, Wav};

/// Wind and water by the leaf where the ears are, in the order in which a map has them.
const AMBIENT_NAMES: [&str; AMBIENTS] = ["ambience/water1.wav", "ambience/wind2.wav"];
/// What the client plays by itself: the impacts, the cues of KTX, the ambients, and those of messages and menus.
const OWN: [&str; 15] = [
    "weapons/tink1.wav",
    "weapons/ric1.wav",
    "weapons/ric2.wav",
    "weapons/ric3.wav",
    "weapons/r_exp3.wav",
    "wizard/hit.wav",
    "hknight/hit.wav",
    "items/protect2.wav",
    "buttons/switch04.wav",
    "ca/sffight.wav",
    AMBIENT_NAMES[0],
    AMBIENT_NAMES[1],
    "misc/talk.wav",
    "misc/menu1.wav",
    "misc/menu2.wav",
];

/// The sound that the client itself plays for a temp entity (`CL_ParseTEnt`): the server sends none for these. `dice` is any
/// random number: 4 nails in 5 clink, the rest ricochet. `None` = silent (blood, shotgun pellets, teleport).
pub fn temp_event_sound(kind: u8, dice: u32) -> Option<&'static str> {
    match kind {
        0 | 1 if !dice.is_multiple_of(5) => Some("weapons/tink1.wav"),
        0 | 1 => Some(match dice / 5 % 4 {
            1 => "weapons/ric1.wav",
            2 => "weapons/ric2.wav",
            _ => "weapons/ric3.wav",
        }),
        3 | 4 => Some("weapons/r_exp3.wav"),
        7 => Some("wizard/hit.wav"),
        8 => Some("hknight/hit.wav"),
        _ => None,
    }
}

/// The sounds read from the files, by their names in `sound/`.
#[derive(Clone, Debug, Default)]
pub struct Bank(HashMap<Vec<u8>, Arc<Wav>>);

impl Bank {
    /// Those the client plays by itself, where the game has them.
    pub fn own(vfs: &Vfs) -> Bank {
        let mut bank = Bank::default();
        for name in OWN {
            _ = bank.add(vfs, name.as_bytes());
        }
        bank
    }

    /// Reads one more, unless it is here.
    pub fn add(&mut self, vfs: &Vfs, name: &[u8]) -> Result<(), BadWav> {
        if !self.0.contains_key(name) {
            let file = vfs.read([b"sound/", name].concat());
            let wav = Wav::load(&file.ok_or(BadWav::Missing)?)?;
            self.0.insert(name.to_vec(), Arc::new(wav));
        }
        Ok(())
    }

    /// Takes what it does not have from another one.
    pub fn fill(&mut self, other: Bank) {
        for (name, wav) in other.0 {
            self.0.entry(name).or_insert(wav);
        }
    }

    pub fn get(&self, name: &[u8]) -> Option<&Arc<Wav>> {
        self.0.get(name)
    }
}

/// Where the game is heard from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ears {
    pub origin: Vec3,
    /// Pitch, yaw and roll in degrees.
    pub angles: Vec3,
    /// The slot of the player through whose eyes we look: what he does is heard in full on both sides.
    pub own: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// `cl_staticsounds`: the torches, the water and the machines of the map.
    pub static_sounds: bool,
    /// `s_ambientlevel`, 0 to 1: the wind and the water of the place where the ears are.
    pub ambient_level: f32,
    /// `s_ambientfade`: how fast that changes, in 255ths of the full volume for each second.
    pub ambient_fade: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            static_sounds: true,
            ambient_level: 0.0,
            ambient_fade: 100.0,
        }
    }
}

/// `std::minstd_rand`, as the C++ client throws its dice.
#[derive(Debug)]
struct Dice(u32);

impl Dice {
    fn throw(&mut self) -> u32 {
        self.0 = (u64::from(self.0) * 48271 % 0x7fff_ffff) as u32;
        self.0
    }
}

/// Tells the mixer what is new since the last frame.
#[derive(Debug)]
pub struct Heard {
    bank: Bank,
    /// [`Parser::sound_event_count`] and [`Parser::temp_event_count`] of the last events taken.
    seen: [u64; 2],
    /// The static sounds that play: how many the map has, 0 when they are off.
    statics: Option<usize>,
    dice: Dice,
    last: f64,
    /// Events of the server that a client-side game played already, by their number.
    left_out: Vec<u64>,
    /// How many were started, and how many could not be.
    pub started: u64,
    pub missing: u64,
}

impl Default for Heard {
    fn default() -> Self {
        Heard {
            bank: Bank::default(),
            seen: [0; 2],
            statics: None,
            dice: Dice(1),
            last: 0.0,
            left_out: Vec::new(),
            started: 0,
            missing: 0,
        }
    }
}

/// How many of the kept events are new, and takes them.
fn take_new(seen: &mut u64, count: u64, kept: usize) -> usize {
    // a count that went back is another recording, or the same one from an earlier time
    let new = count.saturating_sub(*seen);
    *seen = count;
    usize::try_from(new).unwrap_or(kept).min(kept)
}

impl Heard {
    /// A new map, or none: what played ends, and what happened until now is not heard any more.
    pub fn start(&mut self, mixer: &mut Mixer, bank: Bank, p: &Parser) {
        self.bank = bank;
        self.stop(mixer);
        self.skip(p);
    }

    /// Forgets the events that were not heard yet: after a jump in a recording.
    pub fn skip(&mut self, p: &Parser) {
        self.seen = [p.sound_event_count, p.temp_event_count];
    }

    /// The event with this number, by the count of the parser, is not to be heard.
    pub fn leave_out(&mut self, number: u64) {
        self.left_out.push(number);
    }

    /// One of a client-side game, like those of the server. `false` when it is not in the bank.
    pub fn make(&mut self, mixer: &mut Mixer, noise: &Noise) -> bool {
        let channel = noise.channel.clamp(0, 255) as u8;
        if noise.name.is_empty() {
            mixer.stop(noise.entity, channel);
            return true;
        }
        let numbers = noise.at.iter().chain([&noise.volume, &noise.attenuation]);
        if !numbers.into_iter().all(|x| x.is_finite()) {
            return true;
        }
        let source = Source {
            entity: noise.entity,
            channel,
            volume: noise.volume.clamp(0.0, 1.0),
            attenuation: noise.attenuation.max(0.0),
            at: noise.at,
        };
        self.play(mixer, &noise.name, source)
    }

    /// `stopsound`: the sounds of the map come back.
    pub fn stop(&mut self, mixer: &mut Mixer) {
        mixer.clear();
        self.statics = None;
    }

    pub fn bank(&mut self) -> &mut Bank {
        &mut self.bank
    }

    fn play(&mut self, mixer: &mut Mixer, name: &[u8], source: Source) -> bool {
        let wav = self.bank.get(name);
        if let Some(wav) = wav {
            mixer.start(wav, source);
            self.started += 1;
        } else {
            self.missing += 1;
        }
        wav.is_some()
    }

    /// One that is not of the world: the same on both sides, wherever the ears are. `false` when it is not in the bank.
    pub fn local(&mut self, mixer: &mut Mixer, name: &[u8], volume: f32) -> bool {
        let source = Source {
            volume,
            ..Source::LOCAL
        };
        self.play(mixer, name, source)
    }

    pub fn frame(
        &mut self,
        mixer: &mut Mixer,
        p: &Parser,
        hulls: Option<&Collision>,
        ears: &Ears,
        settings: &Settings,
        now: f64,
    ) {
        let past = (now - self.last).max(0.0) as f32;
        self.last = now;
        let statics = if settings.static_sounds {
            p.static_sounds.as_slice()
        } else {
            &[]
        };
        if self.statics != Some(statics.len()) {
            self.statics = Some(statics.len());
            let known = statics.iter().filter_map(|s| {
                Some(Static {
                    wav: self.bank.get(p.sounds.get(s.sound)?)?.clone(),
                    volume: s.volume,
                    attenuation: s.attenuation,
                    at: s.at,
                })
            });
            mixer.set_statics(known);
        }
        let new = take_new(&mut self.seen[0], p.sound_event_count, p.sound_events.len());
        let left_out = std::mem::take(&mut self.left_out);
        let numbers = p.sound_event_count - new as u64..;
        for (number, e) in numbers.zip(p.sound_events.range(p.sound_events.len() - new..)) {
            if left_out.contains(&number) {
                continue;
            }
            match e.sound {
                Sound::Stop => mixer.stop(e.entity, e.channel),
                Sound::Local(name) => _ = self.local(mixer, name.as_bytes(), 1.0),
                Sound::Listed(0) => {}
                Sound::Listed(number) => {
                    let name = p.sounds.get(number).map_or(&[][..], Vec::as_slice);
                    let source = Source {
                        entity: e.entity,
                        channel: e.channel,
                        volume: e.volume,
                        attenuation: e.attenuation,
                        at: e.at,
                    };
                    self.play(mixer, name, source);
                }
            }
        }
        let new = take_new(&mut self.seen[1], p.temp_event_count, p.temp_events.len());
        for e in p.temp_events.range(p.temp_events.len() - new..) {
            let dice = self.dice.throw();
            if let Some(name) = e.kind.and_then(|k| temp_event_sound(k, dice)) {
                let source = Source {
                    attenuation: 1.0,
                    at: e.at,
                    ..Source::LOCAL
                };
                self.play(mixer, name.as_bytes(), source);
            }
        }
        self.ambients(mixer, hulls, ears, settings, past);
        // AngleVectors without the roll: right does not depend on the pitch
        let (sin, cos) = ears.angles[1].to_radians().sin_cos();
        let own = ears.own.and_then(|slot| i32::try_from(slot + 1).ok());
        mixer.set_listener(ears.origin, [sin, -cos, 0.0], own);
    }

    /// `S_UpdateAmbientSounds`.
    fn ambients(
        &self,
        mixer: &mut Mixer,
        hulls: Option<&Collision>,
        ears: &Ears,
        settings: &Settings,
        past: f32,
    ) {
        let level = settings.ambient_level.clamp(0.0, 1.0);
        let hulls = hulls.filter(|_| level > 0.0);
        let here = hulls.map(|h| h.ambient(ears.origin));
        let step = settings.ambient_fade.max(0.0) / 255.0 * past;
        for (which, name) in AMBIENT_NAMES.into_iter().enumerate() {
            let loud = here.map_or(0.0, |h| f32::from(h[which]) * level);
            let loud = if loud < 8.0 { 0.0 } else { loud / 255.0 };
            let wav = here.and_then(|_| self.bank.get(name.as_bytes()));
            mixer.set_ambient(which, wav, loud, step);
        }
    }
}

#[cfg(test)]
mod tests;
