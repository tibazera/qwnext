//! Sound mixer (Quake `snd_dma.c` / `snd_mix.c`): WAV effects, one voice per entity channel, distance attenuation and
//! left/right panning around a listener, looping ambient sounds. Who owns the audio device calls [`Mixer::mix`] from its
//! thread, with the mixer behind a lock.

use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wav {
    pub rate: u32,
    /// Mono, -1 to 1.
    pub samples: Vec<f32>,
    /// Sample where a looping sound restarts (the "cue" chunk).
    pub loop_start: Option<usize>,
}

/// RIFF/WAVE, PCM 8 or 16 bits, mono or stereo (mixed down); `None` for anything else or a truncated file.
pub fn load_wav(d: &[u8]) -> Option<Wav> {
    let u32_at = |p: usize| Some(u32::from_le_bytes(*d.get(p..)?.first_chunk()?));
    let u16_at = |p: usize| Some(u16::from_le_bytes(*d.get(p..)?.first_chunk()?));
    if d.len() < 12 || &d[..4] != b"RIFF" || &d[8..12] != b"WAVE" {
        return None;
    }
    let (mut channels, mut bits, mut rate, mut cue) = (0, 0, 0, 0u32);
    let mut looped = false;
    let mut pcm = None;
    let mut p = 12;
    while p + 8 <= d.len() {
        let len = u32_at(p + 4)? as usize;
        let body = p + 8;
        if len > d.len() - body {
            break; // truncated chunk: stop at what we have
        }
        match &d[p..p + 4] {
            b"fmt " if len >= 16 => {
                if u16_at(body)? != 1 {
                    return None; // PCM only
                }
                channels = usize::from(u16_at(body + 2)?);
                rate = u32_at(body + 4)?;
                bits = usize::from(u16_at(body + 14)?);
            }
            b"data" => pcm = Some(&d[body..body + len]),
            b"cue " if len >= 4 + 24 && u32_at(body)? as i32 > 0 => {
                cue = u32_at(body + 4 + 20)?; // first cue point: sample offset
                looped = true;
            }
            _ => {}
        }
        p = body + len + (len & 1);
    }
    let pcm = pcm?;
    if !matches!(channels, 1 | 2) || !matches!(bits, 8 | 16) || !(1000..=96000).contains(&rate) {
        return None;
    }
    let value = |q: &[u8]| match *q {
        [a] => (f32::from(a) - 128.0) / 128.0,
        [a, b, ..] => f32::from(i16::from_le_bytes([a, b])) / 32768.0,
        [] => 0.0,
    };
    let samples: Vec<f32> = pcm
        .chunks_exact(channels * bits / 8)
        .map(|f| f.chunks_exact(bits / 8).map(value).sum::<f32>() / channels as f32)
        .collect();
    let cue = cue as usize;
    Some(Wav {
        rate,
        loop_start: (looped && cue < samples.len()).then_some(cue),
        samples,
    })
}

/// The sound the client itself plays for a QW temp entity (`CL_ParseTEnt`): explosions, nails against walls, monster spikes.
/// The server sends no `svc_sound` for these. `dice`: any random number (4 nails in 5 clink, the rest ricochet). `None`: that
/// event is silent (blood, shotgun pellets, teleport).
pub fn temp_event_sound(kind: u8, dice: u32) -> Option<&'static str> {
    Some(match kind {
        // TE_SPIKE, TE_SUPERSPIKE
        0 | 1 => match (dice % 5, dice / 5 % 4) {
            (1.., _) => "weapons/tink1.wav",
            (_, 1) => "weapons/ric1.wav",
            (_, 2) => "weapons/ric2.wav",
            _ => "weapons/ric3.wav",
        },
        3 | 4 => "weapons/r_exp3.wav", // TE_EXPLOSION, TE_TAREXPLOSION
        7 => "wizard/hit.wav",         // TE_WIZSPIKE
        8 => "hknight/hit.wav",        // TE_KNIGHTSPIKE
        _ => return None,
    })
}

#[derive(Clone, Debug)]
struct Voice {
    wav: Arc<Wav>,
    entity: i32,
    channel: i32,
    volume: f32,
    attenuation: f32,
    pos: [f32; 3],
    at: f64, // position in source samples
    looped: bool,
}

/// One of the map's looping sounds (`svc_spawnstaticsound`).
#[derive(Clone, Debug)]
pub struct StaticSound {
    pub wav: Arc<Wav>,
    pub volume: f32,
    pub attenuation: f32,
    pub pos: [f32; 3],
}

#[derive(Debug)]
pub struct Mixer {
    voices: Vec<Voice>,
    statics: Vec<Voice>,
    ambients: [Option<Voice>; Mixer::AMBIENTS],
    origin: [f32; 3],
    right: [f32; 3],
    me: i32,
    volume: f32,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            voices: Vec::with_capacity(Self::MOST),
            statics: Vec::new(),
            ambients: [const { None }; Self::AMBIENTS],
            origin: [0.0; 3],
            right: [0.0, 1.0, 0.0],
            me: -1,
            volume: 0.7,
        }
    }
}

impl Mixer {
    /// Wind and water.
    pub const AMBIENTS: usize = 2;
    const MOST: usize = 64; // ponytail: about Quake's MAX_CHANNELS; the oldest voice goes when full

    /// Listener position and its right vector; sounds of entity `me` (the followed player) play at full volume.
    pub fn set_listener(&mut self, origin: [f32; 3], right: [f32; 3], me: i32) {
        self.origin = origin;
        self.right = right;
        self.me = me;
    }

    /// A new sound; a voice on the same entity and channel (not 0) is cut (Quake `S_StartSound`). Attenuation 0 = everywhere at
    /// full volume.
    pub fn start(
        &mut self,
        entity: i32,
        channel: i32,
        wav: &Arc<Wav>,
        volume: f32,
        attenuation: f32,
        pos: [f32; 3],
    ) {
        if wav.samples.is_empty() {
            return;
        }
        if channel != 0 {
            self.stop(entity, channel);
        }
        if self.voices.len() >= Self::MOST {
            self.voices.remove(0);
        }
        self.voices.push(Voice {
            wav: wav.clone(),
            entity,
            channel,
            volume,
            attenuation,
            pos,
            at: 0.0,
            looped: false,
        });
    }

    pub fn stop(&mut self, entity: i32, channel: i32) {
        self.voices
            .retain(|v| v.entity != entity || v.channel != channel);
    }

    /// Replaces the previous set.
    pub fn set_statics(&mut self, statics: impl IntoIterator<Item = StaticSound>) {
        self.statics.clear();
        let heard = statics.into_iter().filter(|s| !s.wav.samples.is_empty());
        self.statics.extend(heard.map(|s| Voice {
            wav: s.wav,
            entity: 0,
            channel: 0,
            volume: s.volume,
            attenuation: s.attenuation,
            pos: s.pos,
            at: 0.0,
            looped: true,
        }));
    }

    /// Wind and water of the place the listener is in, the same in both ears; it gets there little by little (on every frame).
    pub fn set_ambient(&mut self, which: usize, wav: Option<&Arc<Wav>>, volume: f32, step: f32) {
        let Some(slot) = self.ambients.get_mut(which) else {
            return;
        };
        let Some(wav) = wav.filter(|w| !w.samples.is_empty()) else {
            *slot = None;
            return;
        };
        if slot.as_ref().is_some_and(|v| !Arc::ptr_eq(&v.wav, wav)) {
            *slot = None;
        }
        let v = slot.get_or_insert_with(|| Voice {
            wav: wav.clone(),
            entity: 0,
            channel: 0,
            volume: 0.0,
            attenuation: 0.0,
            pos: [0.0; 3],
            at: 0.0,
            looped: true,
        });
        v.volume += (volume - v.volume).min(step).max(-step);
    }

    /// Every voice and static sound goes (map change, source closed).
    pub fn clear(&mut self) {
        self.ambients = [const { None }; Self::AMBIENTS];
        self.voices.clear();
        self.statics.clear();
    }

    /// Of everything, 0 to 1.
    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
    }

    /// One-shot voices playing.
    pub fn voices(&self) -> usize {
        self.voices.len()
    }

    /// Adds interleaved stereo at `rate` Hz into `out`, which the caller zeroed. Allocates nothing.
    pub fn mix(&mut self, out: &mut [f32], rate: u32) {
        let ears = Ears {
            origin: self.origin,
            right: self.right,
            me: self.me,
            volume: self.volume,
        };
        self.voices.retain_mut(|v| ears.play(v, out, rate));
        for v in &mut self.statics {
            ears.play(v, out, rate);
        }
        for v in self.ambients.iter_mut().flatten() {
            if v.volume > 0.0 {
                ears.play(v, out, rate);
            }
        }
        for s in out {
            *s = s.clamp(-1.0, 1.0);
        }
    }
}

struct Ears {
    origin: [f32; 3],
    right: [f32; 3],
    me: i32,
    volume: f32,
}

impl Ears {
    /// `SND_Spatialize`: left and right.
    fn gains(&self, v: &Voice) -> [f32; 2] {
        // the followed player has no panning, and ATTN_NONE is heard everywhere
        if (v.entity == self.me && self.me > 0 && !v.looped) || v.attenuation == 0.0 {
            return [v.volume; 2];
        }
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let d: [f32; 3] = std::array::from_fn(|i| v.pos[i] - self.origin[i]);
        let len = dot(d, d).sqrt();
        let side = if len > 0.0 {
            dot(d, self.right) / len
        } else {
            0.0
        };
        let scale = (1.0 - len * v.attenuation / 1000.0).max(0.0); // sound_nominal_clip_dist
        // Quake: rscale = 1 + dot, lscale = 1 - dot, then halved here so a centred sound keeps its volume
        [-side, side].map(|s| (v.volume * scale * (1.0 + s) * 0.5).max(0.0))
    }

    /// False when the voice ended.
    fn play(&self, v: &mut Voice, out: &mut [f32], rate: u32) -> bool {
        let [left, right] = self.gains(v).map(|g| g * self.volume);
        let step = f64::from(v.wav.rate) / f64::from(rate.max(1));
        let n = v.wav.samples.len();
        for frame in out.as_chunks_mut::<2>().0 {
            let mut k = v.at as usize;
            if k >= n {
                if !v.looped {
                    return false;
                }
                v.at = v.wav.loop_start.unwrap_or(0) as f64 + (v.at - n as f64);
                k = v.at as usize;
                if k >= n {
                    v.at = 0.0;
                    k = 0;
                }
            }
            let s = v.wav.samples[k];
            frame[0] += s * left;
            frame[1] += s * right;
            v.at += step;
        }
        v.at < n as f64 || v.looped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(format: u8) -> Vec<u8> {
        let mut f = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        f.extend([
            format, 0, 1, 0, 0x11, 0x2b, 0, 0, 0x11, 0x2b, 0, 0, 1, 0, 8, 0,
        ]); // 11025 Hz, mono, 8 bits
        f.extend(b"data\x04\0\0\0\x80\xff\x00\xc0cue \x1c\0\0\0\x01\0\0\0");
        f.extend([0; 20]);
        f.extend([2, 0, 0, 0]);
        f
    }

    #[test]
    fn wav_is_read_or_refused() {
        let w = load_wav(&file(1)).unwrap();
        assert_eq!((w.rate, w.loop_start), (11025, Some(2)));
        assert_eq!(w.samples, [0.0, 127.0 / 128.0, -1.0, 0.5]);
        assert_eq!(load_wav(&file(3)), None); // floating point
        for end in 0..file(1).len() {
            load_wav(&file(1)[..end]); // cut anywhere: no panic
        }
    }

    #[test]
    fn mixer_places_cuts_and_ends_voices() {
        let tone = Arc::new(Wav {
            rate: 44100,
            samples: vec![0.5; 100],
            loop_start: None,
        });
        let mut m = Mixer::default();
        let hear = |m: &mut Mixer, frames: usize| {
            let mut out = vec![0.0; frames * 2];
            m.mix(&mut out, 44100);
            [out[0], out[1]]
        };
        let far = [0.0, 2000.0, 0.0];
        m.set_volume(1.0);
        m.set_listener([0.0; 3], [0.0, 1.0, 0.0], 1);
        m.start(5, 1, &tone, 1.0, 1.0, [0.0, 100.0, 0.0]);
        let [left, right] = hear(&mut m, 4);
        assert!(right > 0.4 && left < 0.01);
        m.start(5, 1, &tone, 1.0, 1.0, far); // same entity and channel
        assert_eq!((hear(&mut m, 4), m.voices()), ([0.0; 2], 1));
        m.start(1, 2, &tone, 1.0, 1.0, far); // the followed player
        assert_eq!(hear(&mut m, 1), [0.5; 2]);
        hear(&mut m, 200);
        assert_eq!(m.voices(), 0);
        for (step, heard) in [(0.25, 0.125), (5.0, 0.25)] {
            m.set_ambient(1, Some(&tone), 0.5, step);
            assert_eq!(hear(&mut m, 1), [heard; 2]);
        }
        m.set_ambient(1, None, 0.0, 0.0);
        assert_eq!(hear(&mut m, 1), [0.0; 2]);
        for _ in 0..100 {
            m.start(0, 0, &tone, 1.0, 1.0, far);
        }
        assert_eq!(m.voices(), 64);
    }
}
