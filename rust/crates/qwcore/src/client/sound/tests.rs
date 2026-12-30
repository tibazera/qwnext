//! The numbers are those of `testSound` of the C++ client. The comparison with its mixer is `rust/parity/sound.sh`.

use super::*;
use crate::proto::svc::{SoundEvent, StaticSound, TempEvent};

/// A WAV of 11025 samples a second, with a cue at sample 2 when asked.
fn file(channels: u16, bits: u16, data: &[u8], cue: bool) -> Vec<u8> {
    let mut f = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0".to_vec();
    f.extend(channels.to_le_bytes());
    f.extend(11025_u32.to_le_bytes());
    f.extend([0; 6]);
    f.extend(bits.to_le_bytes());
    f.extend(b"data");
    f.extend((data.len() as u32).to_le_bytes());
    f.extend(data);
    if cue {
        f.extend(b"cue \x1c\0\0\0\x01\0\0\0");
        f.extend([0; 20]);
        f.extend(2_u32.to_le_bytes());
    }
    f
}

fn tone() -> Arc<Wav> {
    Arc::new(Wav {
        rate: 44100,
        samples: vec![0.5; 100],
        loop_start: None,
    })
}

fn at(entity: i32, channel: u8, y: f32) -> Source {
    Source {
        entity,
        channel,
        volume: 1.0,
        attenuation: 1.0,
        at: [0.0, y, 0.0],
    }
}

fn mixer() -> Mixer {
    let mut m = Mixer::default();
    m.set_volume(1.0);
    m.set_listener([0.0; 3], [0.0, 1.0, 0.0], Some(1));
    m
}

fn mixed<const N: usize>(m: &mut Mixer) -> [[f32; 2]; N] {
    let mut out = [[0.0; 2]; N];
    m.mix(&mut out, 44100);
    out
}

#[test]
fn files_of_every_kind() {
    let wav = Wav::load(&file(1, 8, &[128, 255, 0, 192], true)).unwrap();
    assert_eq!((wav.rate, wav.loop_start), (11025, Some(2)));
    assert_eq!(wav.samples, [0.0, 127.0 / 128.0, -1.0, 0.5]);
    let wav = Wav::load(&file(2, 16, &[0, 64, 0, 0, 0, 128, 0, 128], false)).unwrap();
    assert_eq!(wav.samples, [0.25, -1.0]);
    assert_eq!(wav.loop_start, None);
}

#[test]
fn damaged_files_are_refused_or_cut() {
    let good = file(1, 8, &[128, 255, 0, 192], true);
    for len in 0..good.len() {
        let read = Wav::load(&good[..len]);
        assert_eq!(read.is_ok(), len >= 48, "{len}");
    }
    let mut float = good.clone();
    float[20] = 3;
    assert_eq!(Wav::load(&float), Err(BadWav::Format(3)));
    assert_eq!(
        Wav::load(&file(3, 8, &[0; 6], false)),
        Err(BadWav::Channels(3))
    );
    assert_eq!(
        Wav::load(&file(1, 24, &[0; 6], false)),
        Err(BadWav::Bits(24))
    );
}

#[test]
fn a_sound_has_a_side_and_a_distance() {
    let mut m = mixer();
    m.start(&tone(), at(5, 1, 100.0));
    assert_eq!(mixed::<1>(&mut m), [[0.0, 0.45]]);
    m.start(&tone(), at(5, 1, 2000.0)); // the same channel: the other one ends
    assert_eq!(m.voices(), 1);
    assert_eq!(mixed::<1>(&mut m), [[0.0, 0.0]]);
    m.start(&tone(), at(1, 2, 2000.0)); // the player himself
    assert_eq!(mixed::<1>(&mut m), [[0.5, 0.5]]);
    mixed::<200>(&mut m);
    assert_eq!(m.voices(), 0);
}

#[test]
fn channels_replace_and_stop() {
    let mut m = mixer();
    m.start(&tone(), at(5, 0, 0.0));
    m.start(&tone(), at(5, 0, 0.0)); // channel 0 never replaces
    m.start(&tone(), at(5, 1, 0.0));
    m.start(&tone(), at(6, 1, 0.0));
    assert_eq!(m.voices(), 4);
    m.stop(5, 1);
    assert_eq!(m.voices(), 3);
    (0..100).for_each(|_| m.start(&tone(), at(7, 0, 0.0)));
    assert_eq!(m.voices(), 64);
    assert_eq!(mixed::<1>(&mut m), [[1.0, 1.0]]); // cut at the top
}

#[test]
fn a_file_with_a_cue_plays_until_it_is_replaced() {
    let mut m = mixer();
    let lift = Arc::new(Wav {
        rate: 44100,
        samples: vec![0.1, 0.2, 0.3],
        loop_start: Some(1),
    });
    m.start(&lift, Source::LOCAL);
    let left = mixed::<6>(&mut m).map(|[left, _]| left);
    assert_eq!(left, [0.1, 0.2, 0.3, 0.2, 0.3, 0.2]);
    m.start(&lift, at(9, 3, 0.0));
    m.start(&tone(), at(9, 3, 0.0));
    mixed::<200>(&mut m);
    assert_eq!(m.voices(), 1);
}

#[test]
fn an_ambient_gets_there_little_by_little() {
    let (mut m, wind) = (mixer(), tone());
    m.set_ambient(1, Some(&wind), 0.5, 0.25);
    assert_eq!(mixed::<1>(&mut m), [[0.125; 2]]);
    m.set_ambient(1, Some(&wind), 0.5, 5.0);
    assert_eq!(mixed::<1>(&mut m), [[0.25; 2]]);
    m.set_ambient(1, None, 0.0, 0.0);
    assert_eq!(mixed::<1>(&mut m), [[0.0; 2]]);
}

#[test]
fn numbers_that_are_none_make_no_noise() {
    let mut m = mixer();
    m.start(&tone(), at(5, 0, f32::NAN));
    m.start(&tone(), at(5, 0, f32::INFINITY));
    assert_eq!(mixed::<1>(&mut m), [[0.0; 2]]);
    m.set_volume(f32::NAN);
    m.start(&tone(), Source::LOCAL);
    assert_eq!(mixed::<1>(&mut m), [[0.0; 2]]);
}

#[test]
fn nails_clink_and_ricochet() {
    let names: Vec<_> = (0..100)
        .filter_map(|d| temp_event_sound(d as u8 % 2, d))
        .collect();
    let count = |name| names.iter().filter(|n| **n == name).count();
    let parts = ["tink1", "ric1", "ric2", "ric3"].map(|n| count(format!("weapons/{n}.wav")));
    assert_eq!(parts, [80, 5, 5, 10]);
    assert_eq!(temp_event_sound(3, 7), Some("weapons/r_exp3.wav"));
    assert_eq!(temp_event_sound(2, 0), None);
    assert_eq!(temp_event_sound(12, 0), None);
}

fn event(sound: Sound) -> SoundEvent {
    SoundEvent {
        entity: 5,
        channel: 1,
        sound,
        volume: 1.0,
        attenuation: 0.0,
        at: [0.0; 3],
    }
}

fn say(p: &mut Parser, sound: Sound) {
    p.sound_events.push_back(event(sound));
    p.sound_event_count += 1;
}

#[test]
fn a_frame_starts_what_is_new() {
    let (mut heard, mut m, mut p) = (Heard::default(), mixer(), Parser::new());
    let names = ["a.wav", "weapons/r_exp3.wav", "items/protect2.wav"];
    let bank = names.map(|n| (n.as_bytes().to_vec(), tone()));
    p.sounds.extend([b"a.wav".to_vec(), b"gone.wav".to_vec()]);
    say(&mut p, Sound::Listed(1));
    heard.start(&mut m, Bank(bank.into()), &p);
    let settings = Settings::default();
    let frame = |heard: &mut Heard, m: &mut Mixer, p: &Parser, settings| {
        heard.frame(m, p, None, &Ears::default(), settings, 1.0);
        (heard.started, heard.missing, m.voices())
    };
    // before the map was here
    assert_eq!(frame(&mut heard, &mut m, &p, &settings), (0, 0, 0));
    say(&mut p, Sound::Listed(1));
    say(&mut p, Sound::Listed(2));
    say(&mut p, Sound::Listed(700));
    say(&mut p, Sound::Local("items/protect2.wav"));
    p.temp_events.push_back(TempEvent {
        kind: Some(3),
        count: 1,
        at: [0.0; 3],
        time: 0.0,
    });
    p.temp_event_count += 1;
    assert_eq!(frame(&mut heard, &mut m, &p, &settings), (3, 2, 3));
    assert_eq!(frame(&mut heard, &mut m, &p, &settings), (3, 2, 3));
    say(&mut p, Sound::Stop);
    assert_eq!(frame(&mut heard, &mut m, &p, &settings), (3, 2, 2));
    // a recording that went back does not play all of it again
    p.sound_event_count = 1;
    assert_eq!(frame(&mut heard, &mut m, &p, &settings), (3, 2, 2));
}

#[test]
fn the_sounds_of_the_map_come_and_go() {
    let (mut heard, mut m, mut p) = (Heard::default(), mixer(), Parser::new());
    p.sounds.push(b"a.wav".to_vec());
    p.static_sounds.push(StaticSound {
        sound: 1,
        volume: 0.5,
        attenuation: 3.0,
        at: [0.0; 3],
    });
    let bank = Bank([(b"a.wav".to_vec(), tone())].into());
    heard.start(&mut m, bank, &p);
    let off = Settings {
        static_sounds: false,
        ..Default::default()
    };
    for (settings, loud) in [
        (Settings::default(), 0.125),
        (off, 0.0),
        (Settings::default(), 0.125),
    ] {
        heard.frame(&mut m, &p, None, &Ears::default(), &settings, 1.0);
        assert_eq!(mixed::<300>(&mut m)[299], [loud; 2]);
    }
    heard.stop(&mut m);
    assert_eq!(mixed::<1>(&mut m), [[0.0; 2]]);
    heard.frame(
        &mut m,
        &p,
        None,
        &Ears::default(),
        &Settings::default(),
        1.0,
    );
    assert_eq!(mixed::<1>(&mut m), [[0.125; 2]]);
}

#[test]
fn what_is_on_the_right_is_heard_there() {
    let (mut heard, mut m, mut p) = (Heard::default(), mixer(), Parser::new());
    p.sounds.push(b"a.wav".to_vec());
    let bank = Bank([(b"a.wav".to_vec(), tone())].into());
    heard.start(&mut m, bank, &p);
    p.sound_events.push_back(SoundEvent {
        at: [100.0, 0.0, 0.0],
        attenuation: 1.0,
        ..event(Sound::Listed(1))
    });
    p.sound_event_count += 1;
    let ears = Ears {
        angles: [0.0, 90.0, 0.0], // along y, so x is on the right
        ..Default::default()
    };
    heard.frame(&mut m, &p, None, &ears, &Settings::default(), 1.0);
    let [[left, right]] = mixed::<1>(&mut m);
    assert!(left < 1e-6 && (right - 0.45).abs() < 1e-6);
}
