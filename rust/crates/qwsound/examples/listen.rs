//! Joins a server and hears it, without a window: `listen HOST:PORT BASEDIR SECONDS VOLUME [FILE.wav]`. With a file the sound
//! goes there and is measured, without one to the device. With a volume below 0 it only watches, at that volume.

use std::error::Error;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use qwcore::client::live::{Options, Session};
use qwcore::fs::Vfs;
use qwcore::proto::consts::Usercmd;
use qwcore::world::collision::Collision;
use qwsound::{Ears, Sound};

const RATE: u32 = 48000;

/// Turns around, walks, jumps and shoots, a weapon after the other.
fn some_command(time: f64) -> Usercmd {
    Usercmd {
        angles: [0.0, (time * 70.0 % 360.0) as f32, 0.0],
        forward: 400,
        buttons: u8::from(time % 1.0 < 0.5) | u8::from(time % 1.5 < 0.2) << 1,
        impulse: if time % 3.0 < 0.1 {
            2 + (time / 3.0) as u8 % 7
        } else {
            0
        },
        ..Default::default()
    }
}

fn write_wav(file: &str, samples: &[[f32; 2]]) -> std::io::Result<()> {
    let bytes = samples.len() as u32 * 4;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 4).to_le_bytes());
    out.extend(b"\x04\0\x10\0data");
    out.extend(bytes.to_le_bytes());
    for s in samples.as_flattened() {
        out.extend(((s * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(file, out)
}

/// How loud each side is, and how far apart they are.
fn measure(samples: &[[f32; 2]]) {
    let all = samples.as_flattened();
    let peak = all.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    let strange = all.iter().filter(|s| !s.is_finite()).count();
    let cut = all.iter().filter(|s| s.abs() >= 1.0).count();
    let mean = |side: usize| {
        let sum: f64 = samples.iter().map(|s| f64::from(s[side]).powi(2)).sum();
        (sum / samples.len().max(1) as f64).sqrt()
    };
    println!(
        "{:.1} s, left {:.4}, right {:.4}, peak {peak:.3}, {cut} samples at the limit, {strange} not numbers",
        samples.len() as f64 / f64::from(RATE),
        mean(0),
        mean(1)
    );
    for (i, second) in samples.chunks(RATE as usize).enumerate() {
        let sum = |side: usize| second.iter().map(|s| s[side].abs()).sum::<f32>();
        let (l, r) = (sum(0) / RATE as f32, sum(1) / RATE as f32);
        println!("  {i:3} s  left {l:.4}  right {r:.4}");
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [server, base, seconds, volume, file @ ..] = args.as_slice() else {
        return Err("usage: listen HOST:PORT BASEDIR SECONDS VOLUME [FILE.wav]".into());
    };
    let volume: f32 = volume.parse()?;
    let options = Options {
        server: server.clone(),
        base: base.into(),
        spectator: volume.is_sign_negative(),
        ..Default::default()
    };
    let mut sound = if file.is_empty() {
        Sound::new(volume.abs())
    } else {
        Sound::without_device(volume.abs())
    };
    println!("device: {}", sound.device().unwrap_or("none"));
    sound.settings.ambient_level = 0.3;
    let mut session = Session::connect(options, &AtomicBool::new(false))?;
    let (mut map, mut hulls) = (None, None);
    let mut mixed: Vec<[f32; 2]> = Vec::new();
    let length = Duration::from_secs(seconds.parse()?);
    let mut start = Instant::now();
    while start.elapsed() < length {
        session.step(Duration::from_millis(5))?;
        for print in session.take_prints() {
            println!("{}", print.text);
        }
        let p = session.parser();
        if !session.is_active() {
            continue;
        }
        if map != Some(p.servercount) {
            map = Some(p.servercount);
            let vfs = Vfs::new(base, &p.gamedir);
            sound.new_map(p).read(&vfs);
            let file = p.models.get(1).and_then(|m| vfs.read(m));
            hulls = file.and_then(|f| Collision::load(&f).ok());
            println!("{} sounds of the map", p.static_sounds.len());
            start = Instant::now();
            mixed.clear();
        }
        let command = some_command(start.elapsed().as_secs_f64());
        session.hold(command);
        let p = session.parser();
        let ears = Ears {
            origin: p.player_states[p.playernum].origin,
            angles: command.angles,
            own: Some(p.playernum),
        };
        sound.frame(p, hulls.as_ref(), &ears, session.now());
        if !file.is_empty() {
            let wanted = start.elapsed().as_secs_f64() * f64::from(RATE);
            let from = mixed.len();
            mixed.resize(from.max(wanted as usize), [0.0; 2]);
            sound.mix(&mut mixed[from..], RATE);
        }
    }
    session.leave();
    let [started, missing] = sound.counts();
    println!("{started} sounds started, {missing} without a file");
    println!("device: {}", sound.device().unwrap_or("none"));
    if let [file, ..] = file {
        write_wav(file, &mixed)?;
        measure(&mixed);
    }
    Ok(())
}
