//! Reads, plays and mixes made-up sounds. It writes to standard output what each step gave, and to FILE the steps, for
//! parity/sound.cpp to do the same: `sound_state SEED STEPS FILE`.

use std::fmt::Write;
use std::sync::Arc;

use qwcore::client::sound::{Mixer, Source, Static, Wav, temp_event_sound};

#[path = "common/random.rs"]
mod random;
use random::Random;

fn hex(numbers: &[f32]) -> String {
    numbers.iter().fold(String::new(), |mut all, n| {
        _ = write!(all, " {:08x}", n.to_bits());
        all
    })
}

/// A file of any kind, some damaged. Without a cue most of the time: a sound of an entity with one loops only here.
fn some_wav(r: &mut Random) -> (Vec<u8>, bool) {
    let bits = [8, 8, 16, 16, 24][r.below(5) as usize];
    let (channels, cue) = (1 + r.below(2), r.below(3) == 0);
    let rate = [11025, 22050, 44100, 8000, 999, 96001][(r.below(40) as usize).min(39) / 7];
    let count = r.below(120);
    let mut f = b"RIFF\0\0\0\0WAVE".to_vec();
    let mut chunk = |name: &[u8], body: &[u8]| {
        f.extend(name);
        f.extend((body.len() as u32).to_le_bytes());
        f.extend(body);
        f.extend(&[0][..body.len() % 2]);
    };
    let mut format = vec![1, 0, channels as u8, 0];
    format.extend((rate as u32).to_le_bytes());
    format.extend([0; 6]);
    format.extend([bits, 0]);
    chunk(b"fmt ", &format);
    if cue {
        let mut body = vec![0; 28];
        body[0] = 1;
        body[24] = r.below(120) as u8;
        chunk(b"cue ", &body);
    }
    let data: Vec<u8> = (0..count).map(|_| r.below(256) as u8).collect();
    chunk(b"data", &data);
    match r.below(12) {
        0 => f.truncate(r.below(f.len() as u32) as usize),
        1 => {
            let at = r.below(f.len() as u32) as usize;
            f[at] = r.below(256) as u8;
        }
        _ => {}
    }
    let loops = Wav::load(&f).is_ok_and(|w| w.loop_start.is_some());
    (f, loops)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, seed, steps, file] = args.as_slice() else {
        eprintln!("usage: sound_state SEED STEPS FILE");
        std::process::exit(2);
    };
    let mut r = Random(seed.parse().unwrap_or(1));
    let (mut script, mut wavs, mut once) = (String::new(), Vec::new(), Vec::new());
    for _ in 0..40 {
        let (file, loops) = some_wav(&mut r);
        script.push_str("wav ");
        file.iter().for_each(|b| _ = write!(script, "{b:02x}"));
        script.push('\n');
        let Ok(wav) = Wav::load(&file) else {
            println!("refused");
            continue;
        };
        let again = wav.loop_start.map_or(-1, |n| n as i64);
        println!("{} {again}{}", wav.rate, hex(&wav.samples));
        if !loops {
            once.push(wavs.len());
        }
        wavs.push(Arc::new(wav));
    }
    let mut mixer = Mixer::default();
    let mut statics: Vec<Static> = Vec::new();
    let steps: u32 = steps.parse().unwrap_or(1000);
    for _ in 0..steps {
        let place = [0; 3].map(|_| r.between(-900.0, 900.0));
        let any = r.below(wavs.len() as u32) as usize;
        let volume = r.below(256) as f32 / 255.0;
        let attenuation = r.below(5) as f32 / 2.0;
        let (entity, channel) = (r.below(6) as i32 - 1, r.below(5) as u8);
        match r.below(16) {
            0..=6 => {
                let wav = once[r.below(once.len() as u32) as usize];
                let numbers = [volume, attenuation, place[0], place[1], place[2]];
                _ = writeln!(script, "start {entity} {channel} {wav}{}", hex(&numbers));
                let source = Source {
                    entity,
                    channel,
                    volume,
                    attenuation,
                    at: place,
                };
                mixer.start(&wavs[wav], source);
            }
            7 => {
                _ = writeln!(script, "stop {entity} {channel}");
                mixer.stop(entity, channel);
            }
            8 => {
                let (sin, cos) = r.between(-3.0, 3.0).sin_cos();
                let own = r.below(5) as i32;
                let right = [sin, -cos, 0.0];
                let numbers = [place, right].concat();
                _ = writeln!(script, "listen {own}{}", hex(&numbers));
                mixer.set_listener(place, right, (own > 0).then_some(own));
            }
            9 if r.below(4) == 0 => {
                // one more, or none
                if statics.len() < 5 {
                    let numbers = [volume, attenuation, place[0], place[1], place[2]];
                    _ = writeln!(script, "static {any}{}", hex(&numbers));
                    statics.push(Static {
                        wav: wavs[any].clone(),
                        volume,
                        attenuation,
                        at: place,
                    });
                } else {
                    _ = writeln!(script, "nostatics");
                    statics.clear();
                }
                mixer.set_statics(statics.clone());
            }
            10 => {
                let which = r.below(2) as usize;
                let wav = (r.below(4) > 0).then_some(any % 3);
                let step = r.between(0.0, 0.3);
                let number = wav.map_or(-1, |w| w as i32);
                _ = writeln!(script, "ambient {which} {number}{}", hex(&[volume, step]));
                mixer.set_ambient(which, wav.map(|w| &wavs[w]), volume, step);
            }
            11 => {
                let volume = r.between(-0.2, 1.2);
                _ = writeln!(script, "volume{}", hex(&[volume]));
                mixer.set_volume(volume);
            }
            12 => {
                let (kind, dice) = (r.below(14), r.below(1000));
                _ = writeln!(script, "event {kind} {dice}");
                let name = temp_event_sound(kind as u8, dice);
                println!("{}", name.unwrap_or("silent"));
            }
            _ => {
                let rate = [44100, 48000, 11025, 96000][r.below(4) as usize];
                let count = 1 + r.below(64) as usize;
                _ = writeln!(script, "mix {count} {rate}");
                let mut out = vec![[0.0; 2]; count];
                mixer.mix(&mut out, rate);
                println!("{}{}", mixer.voices(), hex(out.as_flattened()));
            }
        }
    }
    if let Err(e) = std::fs::write(file, script) {
        eprintln!("{file}: {e}");
        std::process::exit(1);
    }
}
