//! The sound device: asks the mixer of `qwcore` for sound from a thread of SDL.

use std::sync::{Arc, Mutex, PoisonError};

use qwcore::client::sound::Mixer;
use sdl3::audio::{AudioCallback, AudioFormat, AudioSpec, AudioStream, AudioStreamWithCallback};

use crate::{Platform, Result};

#[derive(Clone, Copy, Debug, Default)]
pub struct SoundOptions {
    /// `s_khz`: 96, 48, and anything else 44.1.
    pub khz: i32,
    /// `s_desiredsamples`: how much sound the card asks for at a time, which is how late it is heard. 0: as the system likes.
    pub block: i32,
}

/// Sound comes out while this lives. When the device goes away, SDL moves to the new default one by itself.
pub struct Speaker {
    stream: AudioStreamWithCallback<Ask>,
    rate: u32,
    block: u32,
}

struct Ask {
    mixer: Arc<Mutex<Mixer>>,
    rate: u32,
    buffer: Vec<f32>,
}

/// Frames mixed at a time: the buffer never grows while sound plays.
const CHUNK: usize = 1024;

impl AudioCallback<f32> for Ask {
    fn callback(&mut self, stream: &mut AudioStream, requested: i32) {
        let mut left = usize::try_from(requested).unwrap_or(0) / 2;
        while left > 0 {
            let frames = left.min(CHUNK);
            let out = &mut self.buffer[..frames * 2];
            out.fill(0.0);
            self.mixer
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .mix(out, self.rate);
            if stream.put_data_f32(out).is_err() {
                return; // the device is going away
            }
            left -= frames;
        }
    }
}

impl Platform {
    /// The caller keeps the mixer and locks it only for as long as it takes to start or stop a sound.
    pub fn open_sound(&self, options: SoundOptions, mixer: Arc<Mutex<Mixer>>) -> Result<Speaker> {
        let rate = match options.khz {
            96.. => 96000,
            48.. => 48000,
            _ => 44100,
        };
        // an empty text is as good as no hint
        let block = match options.block {
            1.. => options.block.clamp(64, 8192).to_string(),
            _ => String::new(),
        };
        sdl3::hint::set("SDL_AUDIO_DEVICE_SAMPLE_FRAMES", &block);
        let spec = AudioSpec::new(Some(rate), Some(2), Some(AudioFormat::f32_sys()));
        let ask = Ask {
            mixer,
            rate: rate.unsigned_abs(),
            buffer: vec![0.0; CHUNK * 2],
        };
        let device = self.sdl.audio()?.default_playback_device();
        let stream = device.open_playback_stream_with_callback(&spec, ask)?;
        stream.resume()?;
        let block = device.format().ok().and_then(|(_, frames)| frames);
        Ok(Speaker {
            stream,
            rate: rate.unsigned_abs(),
            block: block.and_then(|b| b.try_into().ok()).unwrap_or(0),
        })
    }
}

impl Speaker {
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames the device takes at a time; 0 if it does not say.
    pub fn block(&self) -> u32 {
        self.block
    }

    /// `s_inactive`: silent while nobody looks, and back.
    pub fn pause(&self, on: bool) -> Result<()> {
        if on {
            self.stream.pause()?;
        } else {
            self.stream.resume()?;
        }
        Ok(())
    }
}
