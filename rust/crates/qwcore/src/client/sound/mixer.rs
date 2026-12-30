//! Follows `snd_dma.c` and `snd_mix.c` (id Software, GPLv2+): one voice for each channel of an entity, quieter with the
//! distance, and to the left or the right of the ears.

use std::sync::Arc;

use super::Wav;
use crate::world::{Vec3, dot};

/// Water and wind.
pub const AMBIENTS: usize = 2;
/// When there are more, the oldest goes.
const MOST_VOICES: usize = 64;
/// `sound_nominal_clip_dist`: with an attenuation of 1 nothing is heard from farther away.
const REACH: f32 = 1000.0;

/// Whose a sound is, and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub entity: i32,
    /// A new sound ends the one before it on its channel; not on channel 0.
    pub channel: u8,
    pub volume: f32,
    /// 0 = the same everywhere.
    pub attenuation: f32,
    pub at: Vec3,
}

impl Source {
    /// Of nobody, at full volume, heard everywhere.
    pub const LOCAL: Source = Source {
        entity: -1,
        channel: 0,
        volume: 1.0,
        attenuation: 0.0,
        at: [0.0; 3],
    };
}

/// A sound of the map, which never ends.
#[derive(Clone, Debug)]
pub struct Static {
    pub wav: Arc<Wav>,
    pub volume: f32,
    pub attenuation: f32,
    pub at: Vec3,
}

#[derive(Debug)]
struct Voice {
    wav: Arc<Wav>,
    source: Source,
    /// In samples of the file.
    position: f64,
    /// Where it goes back to at its end; `None` = it ends.
    again: Option<usize>,
}

#[derive(Debug)]
struct Listener {
    origin: Vec3,
    right: Vec3,
    own: Option<i32>,
}

#[derive(Debug)]
pub struct Mixer {
    voices: Vec<Voice>,
    statics: Vec<Voice>,
    ambients: [Option<Voice>; AMBIENTS],
    listener: Listener,
    volume: f32,
}

impl Default for Mixer {
    fn default() -> Self {
        Mixer {
            voices: Vec::with_capacity(MOST_VOICES),
            statics: Vec::new(),
            ambients: Default::default(),
            listener: Listener {
                origin: [0.0; 3],
                right: [0.0, 1.0, 0.0],
                own: None,
            },
            volume: 0.7,
        }
    }
}

impl Listener {
    /// `SND_Spatialize`: how loud on the left and on the right.
    fn hears(&self, s: &Source) -> [f32; 2] {
        if s.attenuation == 0.0 || self.own == Some(s.entity) {
            return [s.volume; 2];
        }
        let way = [0, 1, 2].map(|k| s.at[k] - self.origin[k]);
        let far = dot(way, way).sqrt();
        let side = if far > 0.0 {
            dot(way, self.right) / far
        } else {
            0.0
        };
        let near = (1.0_f32 - far * s.attenuation / REACH).max(0.0);
        // Quake has 1 + side and 1 - side; half of it, so that both together are the volume. max also ends a NaN
        [1.0 - side, 1.0 + side].map(|part| (s.volume * near * part * 0.5).max(0.0))
    }
}

impl Voice {
    fn endless(wav: Arc<Wav>, source: Source) -> Voice {
        Voice {
            again: Some(wav.loop_start.unwrap_or(0)),
            wav,
            source,
            position: 0.0,
        }
    }

    /// Adds itself; `false` when it ended.
    fn play(&mut self, out: &mut [[f32; 2]], rate: u32, [left, right]: [f32; 2]) -> bool {
        let samples = &self.wav.samples;
        let len = samples.len() as f64;
        let step = f64::from(self.wav.rate) / f64::from(rate);
        for frame in out {
            if self.position >= len {
                let Some(again) = self.again else {
                    return false;
                };
                self.position = again as f64 + (self.position - len);
                if self.position >= len {
                    self.position = 0.0;
                }
            }
            // no interpolation, as in Quake
            let s = samples[self.position as usize];
            frame[0] += s * left;
            frame[1] += s * right;
            self.position += step;
        }
        self.again.is_some() || self.position < len
    }
}

impl Mixer {
    /// `right` is a unit vector; `own` the entity whose sounds are at full volume on both sides.
    pub fn set_listener(&mut self, origin: Vec3, right: Vec3, own: Option<i32>) {
        self.listener = Listener { origin, right, own };
    }

    /// `S_StartSound`. A file with a `cue ` chunk plays until another one takes its channel: a door that moves, a lift.
    pub fn start(&mut self, wav: &Arc<Wav>, source: Source) {
        if wav.samples.is_empty() {
            return;
        }
        if source.channel != 0 {
            self.stop(source.entity, source.channel);
        }
        if self.voices.len() >= MOST_VOICES {
            self.voices.remove(0);
        }
        self.voices.push(Voice {
            again: wav.loop_start,
            wav: wav.clone(),
            source,
            position: 0.0,
        });
    }

    pub fn stop(&mut self, entity: i32, channel: u8) {
        self.voices
            .retain(|v| (v.source.entity, v.source.channel) != (entity, channel));
    }

    /// In place of those of before.
    pub fn set_statics(&mut self, statics: impl IntoIterator<Item = Static>) {
        self.statics.clear();
        let some = statics.into_iter().filter(|s| !s.wav.samples.is_empty());
        self.statics.extend(some.map(|s| {
            let source = Source {
                entity: 0,
                volume: s.volume,
                attenuation: s.attenuation,
                at: s.at,
                ..Source::LOCAL
            };
            Voice::endless(s.wav, source)
        }));
    }

    /// Called on every frame: the volume gets there by `step` at most. `None` = silence at once.
    pub fn set_ambient(&mut self, which: usize, wav: Option<&Arc<Wav>>, volume: f32, step: f32) {
        let Some(slot) = self.ambients.get_mut(which) else {
            return;
        };
        let Some(wav) = wav.filter(|w| !w.samples.is_empty()) else {
            *slot = None;
            return;
        };
        let known = slot.take().filter(|v| Arc::ptr_eq(&v.wav, wav));
        let silent = Source {
            volume: 0.0,
            ..Source::LOCAL
        };
        let voice = slot.insert(known.unwrap_or_else(|| Voice::endless(wav.clone(), silent)));
        let now = &mut voice.source.volume;
        *now += (volume - *now).max(-step).min(step);
    }

    /// Everything ends.
    pub fn clear(&mut self) {
        self.voices.clear();
        self.statics.clear();
        self.ambients = Default::default();
    }

    /// Of all, from 0 to 1.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = if volume.is_nan() {
            0.0
        } else {
            volume.clamp(0.0, 1.0)
        };
    }

    /// How many sounds play, without those of the map.
    pub fn voices(&self) -> usize {
        self.voices.len()
    }

    /// Adds the next frames, left and right, at `rate` a second. What was there should be silence.
    pub fn mix(&mut self, out: &mut [[f32; 2]], rate: u32) {
        let Mixer {
            listener, volume, ..
        } = self;
        let mut play = |v: &mut Voice| {
            let gains = listener.hears(&v.source).map(|g| g * *volume);
            v.play(out, rate, gains)
        };
        self.voices.retain_mut(&mut play);
        for v in &mut self.statics {
            play(v);
        }
        let ambients = self.ambients.iter_mut().flatten();
        for v in ambients.filter(|v| v.source.volume > 0.0) {
            play(v);
        }
        for s in out.as_flattened_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
    }
}
