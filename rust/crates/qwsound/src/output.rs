//! The device of the system: WASAPI on Windows, ALSA on Linux.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::{Shared, lock};

/// Of ALSA, in frames: about 10 ms. WASAPI already gives the least that it can.
const BUFFER: u32 = 512;

#[derive(Debug)]
pub enum Error {
    NoDevice,
    /// The samples of the device are of a kind that we do not make.
    Format(SampleFormat),
    System(cpal::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoDevice => write!(f, "the system has no device for it"),
            Error::Format(format) => write!(f, "the device wants {format} samples"),
            Error::System(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<cpal::Error> for Error {
    fn from(e: cpal::Error) -> Self {
        Error::System(e)
    }
}

pub struct Output {
    lost: Arc<AtomicBool>,
    pub about: String,
    /// Plays until it is dropped.
    _stream: cpal::Stream,
}

/// Two channels into as many as the device has: one gets both, and those past the second are silent.
fn spread<T: SizedSample + FromSample<f32>>(mixed: &[[f32; 2]], out: &mut [T], channels: usize) {
    for (frame, &[left, right]) in out.chunks_mut(channels).zip(mixed) {
        match frame {
            [one] => *one = T::from_sample((left + right) / 2.0),
            [l, r, rest @ ..] => {
                *l = T::from_sample(left);
                *r = T::from_sample(right);
                rest.fill(T::EQUILIBRIUM);
            }
            [] => {}
        }
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: StreamConfig,
    mixer: &Shared,
    lost: &Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error> {
    let (mixer, lost) = (mixer.clone(), lost.clone());
    let (rate, channels) = (config.sample_rate, usize::from(config.channels).max(1));
    let mut mixed = Vec::with_capacity(16384);
    device.build_output_stream(
        config,
        move |out: &mut [T], _| {
            mixed.clear();
            mixed.resize(out.len() / channels, [0.0; 2]);
            lock(&mixer).mix(&mut mixed, rate);
            spread(&mixed, out, channels);
        },
        move |e| {
            let goes_on = [
                ErrorKind::Xrun,
                ErrorKind::DeviceChanged,
                ErrorKind::RealtimeDenied,
            ];
            if !goes_on.contains(&e.kind()) && !lost.swap(true, Ordering::Relaxed) {
                eprintln!("the sound stopped: {e}");
            }
        },
        None,
    )
}

impl Output {
    pub fn open(mixer: &Shared) -> Result<Output, Error> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or(Error::NoDevice)?;
        let wanted = device.default_output_config()?;
        let format = wanted.sample_format();
        let build = match format {
            SampleFormat::F32 => build::<f32>,
            SampleFormat::F64 => build::<f64>,
            SampleFormat::I16 => build::<i16>,
            SampleFormat::I24 => build::<cpal::I24>,
            SampleFormat::I32 => build::<i32>,
            SampleFormat::U8 => build::<u8>,
            SampleFormat::U16 => build::<u16>,
            other => return Err(Error::Format(other)),
        };
        let lost = Arc::new(AtomicBool::new(false));
        let mut config = wanted.config();
        config.buffer_size = if cfg!(windows) {
            BufferSize::Default
        } else {
            BufferSize::Fixed(BUFFER)
        };
        let stream = build(&device, config, mixer, &lost).or_else(|_| {
            config.buffer_size = BufferSize::Default;
            build(&device, config, mixer, &lost)
        })?;
        stream.play()?;
        let buffer = stream.buffer_size().unwrap_or_default();
        Ok(Output {
            about: format!("{device}, {} Hz, {buffer} frames", config.sample_rate),
            lost,
            _stream: stream,
        })
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_number_of_channels() {
        let mixed = [[0.5, -0.5], [1.0, 1.0]];
        let mut one = [9.0_f32; 2];
        spread(&mixed, &mut one, 1);
        assert_eq!(one, [0.0, 1.0]);
        let mut four = [9_i16; 8];
        spread(&mixed, &mut four, 4);
        assert_eq!(four, [16384, -16384, 0, 0, 32767, 32767, 0, 0]);
    }
}
