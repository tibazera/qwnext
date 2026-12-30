//! RIFF/WAVE files, as the archives of the game have them.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadWav {
    Missing,
    NotWav,
    NoSamples,
    /// The number of the format: only 1, plain samples, is read.
    Format(u16),
    Channels(u16),
    Bits(u16),
    Rate(u32),
}

impl fmt::Display for BadWav {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadWav::Missing => write!(f, "missing"),
            BadWav::NotWav => write!(f, "not a WAV file"),
            BadWav::NoSamples => write!(f, "a WAV without samples"),
            BadWav::Format(n) => write!(f, "format {n} of a WAV, expected 1 (PCM)"),
            BadWav::Channels(n) => write!(f, "{n} channels, expected 1 or 2"),
            BadWav::Bits(n) => write!(f, "{n} bits for each sample, expected 8 or 16"),
            BadWav::Rate(n) => write!(f, "{n} samples a second, expected 1000 to 96000"),
        }
    }
}

impl std::error::Error for BadWav {}

#[derive(Clone, Debug, PartialEq)]
pub struct Wav {
    pub rate: u32,
    /// One channel, from -1 to 1.
    pub samples: Vec<f32>,
    /// The sample to which a sound that loops goes back, from its `cue ` chunk.
    pub loop_start: Option<usize>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..)?
        .first_chunk()
        .map(|b| u16::from_le_bytes(*b))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..)?
        .first_chunk()
        .map(|b| u32::from_le_bytes(*b))
}

impl Wav {
    /// Samples of 8 or 16 bits, in one channel or in two, which become one. A file cut in the middle of a chunk is read up to it.
    pub fn load(file: &[u8]) -> Result<Wav, BadWav> {
        if !file.starts_with(b"RIFF") || file.get(8..12) != Some(b"WAVE") {
            return Err(BadWav::NotWav);
        }
        let mut format = None;
        let mut samples = None;
        let mut cue = None;
        let mut rest = &file[12..];
        while let (Some(name), Some(len)) = (rest.get(..4), u32_at(rest, 4)) {
            let Some(body) = usize::try_from(len).ok().and_then(|n| rest[8..].get(..n)) else {
                break;
            };
            match name {
                b"fmt " if body.len() >= 16 => {
                    let number = u16_at(body, 0).unwrap_or_default();
                    if number != 1 {
                        return Err(BadWav::Format(number));
                    }
                    format = u16_at(body, 2).zip(u32_at(body, 4)).zip(u16_at(body, 14));
                }
                b"data" => samples = Some(body),
                // how many cues, then the first one: its last number is a sample
                b"cue " if u32_at(body, 0) > Some(0) && body.len() >= 28 => cue = u32_at(body, 24),
                _ => {}
            }
            // the chunks begin at even places
            let next = 8 + body.len() + body.len() % 2;
            rest = rest.get(next..).unwrap_or_default();
        }
        let (Some(data), Some(((channels, rate), bits))) = (samples, format) else {
            return Err(BadWav::NoSamples);
        };
        if !(1..=2).contains(&channels) {
            return Err(BadWav::Channels(channels));
        }
        if !(1000..=96000).contains(&rate) {
            return Err(BadWav::Rate(rate));
        }
        let all: Vec<f32> = match bits {
            8 => data
                .iter()
                .map(|&b| (f32::from(b) - 128.0) / 128.0)
                .collect(),
            16 => {
                let samples = data.as_chunks().0.iter();
                let samples = samples.map(|&b| f32::from(i16::from_le_bytes(b)) / 32768.0);
                samples.collect()
            }
            _ => return Err(BadWav::Bits(bits)),
        };
        let samples = if channels == 2 {
            let both = all.as_chunks().0.iter();
            both.map(|[left, right]| (left + right) / 2.0).collect()
        } else {
            all
        };
        let cue = cue.and_then(|c| usize::try_from(c).ok());
        Ok(Wav {
            rate,
            loop_start: cue.filter(|&c| c < samples.len()),
            samples,
        })
    }
}
