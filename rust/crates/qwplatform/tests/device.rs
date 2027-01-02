//! The sound device and the clock, with the driver of SDL that plays into nothing: the same on every computer.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use qwcore::client::sound::{Mixer, Wav};
use qwplatform::*;

fn playing(mixer: &Mutex<Mixer>) -> usize {
    mixer.lock().unwrap().voices()
}

/// One test: SDL wants a single main thread, and the tests of a file run each on its own.
#[test]
fn sound_is_asked_for_and_waits_are_exact() {
    assert!(sdl3::hint::set("SDL_AUDIO_DRIVER", "dummy"));
    assert!(sdl3::hint::set("SDL_VIDEO_DRIVER", "dummy"));
    let mut platform = Platform::new(true).unwrap();

    let mixer = Arc::new(Mutex::new(Mixer::default()));
    for (khz, rate) in [(11, 44100), (48, 48000), (96, 96000)] {
        let options = SoundOptions { khz, block: 256 };
        let speaker = platform.open_sound(options, mixer.clone()).unwrap();
        assert_eq!((speaker.rate(), speaker.block()), (rate, 256));
        let wav = Arc::new(Wav {
            rate: 8000,
            samples: vec![0.1; 800], // a tenth of a second
            loop_start: None,
        });
        let start = now();
        mixer.lock().unwrap().start(1, 1, &wav, 1.0, 0.0, [0.0; 3]);
        assert_eq!(playing(&mixer), 1);
        while playing(&mixer) > 0 {
            assert!(now() - start < 5_000_000_000, "nobody asks for sound");
            wait_until(now() + 1_000_000);
        }
        speaker.pause(true).unwrap();
        mixer.lock().unwrap().start(1, 1, &wav, 1.0, 0.0, [0.0; 3]);
        wait_until(now() + 200_000_000);
        assert_eq!(playing(&mixer), 1, "paused, and it went on");
        mixer.lock().unwrap().clear();
    }

    for wait in [0, 50_000, 700_000, 3_000_000] {
        let due = now() + wait;
        wait_until(due);
        assert!(now() >= due);
    }
    wait_until(0); // already past

    let own = Event::Motion {
        at: 1,
        moved: [1.0, 2.0],
        place: [0.0; 2],
    };
    platform.push(own.clone());
    assert_eq!(platform.next_event(), Some(own));
    platform.set_clipboard("ação").unwrap();
    assert_eq!(platform.clipboard(), "ação");
    assert!(!platform.monitors().unwrap().is_empty());
}
