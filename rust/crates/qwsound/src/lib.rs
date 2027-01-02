//! The sound of the game: `qwcore::client::sound` mixed into the device of the system. Without a device the game goes on
//! silent.

mod output;

use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use qwcore::client::gameside::Noise;
use qwcore::client::sound::{Bank, Heard, Mixer, Settings};
use qwcore::fs::Vfs;
use qwcore::proto::svc::Parser;
use qwcore::proto::text::readable;
use qwcore::world::collision::Collision;

pub use output::Error;
pub use qwcore::client::sound::{self, Ears};

use output::Output;

/// How often a device that went away is looked for again, in seconds, and how many times.
const RETRY: f64 = 2.0;
const MOST_RETRIES: u32 = 30;

type Shared = Arc<Mutex<Mixer>>;

fn lock(mixer: &Shared) -> MutexGuard<'_, Mixer> {
    // whoever panicked with it left nothing half done that matters: at worst a sound is missing
    mixer.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads the sounds of a map, in any thread.
pub struct Loader {
    names: Vec<Vec<u8>>,
    extra: BTreeSet<Vec<u8>>,
    ready: Sender<Bank>,
}

impl Loader {
    /// They are played from the next [`Sound::frame`] on.
    pub fn read(self, vfs: &Vfs) {
        let mut bank = Bank::own(vfs);
        for name in self.names.iter().filter(|n| !n.is_empty()) {
            if let Err(why) = bank.add(vfs, name) {
                eprintln!("without sound/{}: {why}", readable(name));
            }
        }
        for name in &self.extra {
            _ = bank.add(vfs, name);
        }
        // nobody waits for it when the map changed again or the game ended
        _ = self.ready.send(bank);
    }
}

pub struct Sound {
    // it ends before the mixer
    output: Option<Output>,
    mixer: Shared,
    heard: Heard,
    coming: Option<Receiver<Bank>>,
    /// Those that [`Sound::load`] was asked for: every map has them too.
    extra: BTreeSet<Vec<u8>>,
    volume: f32,
    muted: bool,
    /// Since when a device that went away is waited for, and how many times it was looked for.
    lost: Option<(f64, u32)>,
    /// `cl_staticsounds`, `s_ambientlevel` and `s_ambientfade`.
    pub settings: Settings,
}

impl Sound {
    /// Opens the device of the system; `volume` is from 0 to 1.
    pub fn new(volume: f32) -> Sound {
        let mut sound = Sound::without_device(volume);
        match Output::open(&sound.mixer) {
            Ok(output) => sound.output = Some(output),
            Err(e) => eprintln!("no sound: {e}"),
        }
        sound
    }

    /// Heard only by who calls [`Sound::mix`].
    pub fn without_device(volume: f32) -> Sound {
        let sound = Sound {
            output: None,
            mixer: Shared::default(),
            heard: Heard::default(),
            coming: None,
            extra: BTreeSet::new(),
            volume,
            muted: false,
            lost: None,
            settings: Settings::default(),
        };
        sound.apply_volume();
        sound
    }

    /// The device in use, as "name, rate, buffer".
    pub fn device(&self) -> Option<&str> {
        self.output.as_ref().map(|o| o.about.as_str())
    }

    /// What is ours to read now, for a menu before any game, and the `extra` names of [`Sound::play_local`], which the maps to
    /// come will have as well: the files of messages and hits that the player chose.
    pub fn load(&mut self, vfs: &Vfs, extra: &[&str]) {
        let own = Bank::own(vfs);
        let bank = self.heard.bank();
        bank.fill(own);
        for name in extra {
            if let Err(why) = bank.add(vfs, name.as_bytes()) {
                eprintln!("without sound/{name}: {why}");
            }
            self.extra.insert(name.as_bytes().to_vec());
        }
    }

    /// A new map, when the lists of the server are here: silence until the loader has read them.
    pub fn new_map(&mut self, p: &Parser) -> Loader {
        self.stop();
        let (ready, coming) = channel();
        self.coming = Some(coming);
        Loader {
            names: p.sounds.clone(),
            extra: self.extra.clone(),
            ready,
        }
    }

    /// The event of the server with this number is not to be heard in the next frame: a client-side game played it.
    pub fn leave_out(&mut self, number: u64) {
        self.heard.leave_out(number);
    }

    /// A sound of that game, read when it is first asked for. False: there is none.
    pub fn make(&mut self, noise: &Noise, vfs: &Vfs) -> bool {
        if self.coming.is_some() {
            return true; // silence until the sounds of the map are here
        }
        if !noise.name.is_empty() && self.heard.bank().add(vfs, &noise.name).is_err() {
            return false;
        }
        self.heard.make(&mut lock(&self.mixer), noise)
    }

    /// What happened since the last frame. `now` is the clock of the game, in seconds.
    pub fn frame(&mut self, p: &Parser, hulls: Option<&Collision>, ears: &Ears, now: f64) {
        self.keep_device(now);
        let mut mixer = lock(&self.mixer);
        if let Some(bank) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            self.coming = None;
            self.heard.start(&mut mixer, bank, p);
        } else if self.coming.is_some() {
            self.heard.skip(p);
            return;
        }
        let settings = &self.settings;
        self.heard.frame(&mut mixer, p, hulls, ears, settings, now);
    }

    /// Looks for a device after the one in use went away.
    fn keep_device(&mut self, now: f64) {
        if self.output.as_ref().is_some_and(Output::is_lost) {
            self.output = None;
            self.lost = Some((now, 0));
        }
        if let Some((since, tries)) = self.lost
            && (now - since).abs() >= RETRY
        {
            self.output = Output::open(&self.mixer).ok();
            let again = self.output.is_none() && tries < MOST_RETRIES;
            self.lost = again.then_some((now, tries + 1));
        }
    }

    /// A sound of the client itself, such as `misc/talk.wav`; `false` when there is none, or [`Sound::load`] was not asked for it.
    pub fn play_local(&mut self, name: &str) -> bool {
        self.play_at_volume(name, 1.0)
    }

    pub fn play_at_volume(&mut self, name: &str, volume: f32) -> bool {
        let mut mixer = lock(&self.mixer);
        self.heard.local(&mut mixer, name.as_bytes(), volume)
    }

    /// `stopsound`: all ends; the sounds of the map come back with the next frame.
    pub fn stop(&mut self) {
        self.heard.stop(&mut lock(&self.mixer));
    }

    /// After a jump in a recording: what was jumped over is not heard, and what played ends.
    pub fn skip(&mut self, p: &Parser) {
        self.stop();
        self.heard.skip(p);
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        self.apply_volume();
    }

    /// The sounds go on, unheard: `sys_inactivesound 0` without the focus, `mutesound`.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.apply_volume();
    }

    fn apply_volume(&self) {
        let volume = if self.muted { 0.0 } else { self.volume };
        lock(&self.mixer).set_volume(volume);
    }

    /// How many sounds were started and how many had no file.
    pub fn counts(&self) -> [u64; 2] {
        [self.heard.started, self.heard.missing]
    }

    /// The next frames, for a file: only of one [`Sound::without_device`], as a device takes its own.
    pub fn mix(&self, out: &mut [[f32; 2]], rate: u32) {
        out.fill([0.0; 2]);
        lock(&self.mixer).mix(out, rate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the game with one sound, gone at the end.
    struct Base(std::path::PathBuf);

    impl Base {
        fn new(name: &str) -> Base {
            let base = std::env::temp_dir().join(format!("qwsound-{}-{name}", std::process::id()));
            let folder = base.join("id1/sound");
            std::fs::create_dir_all(folder.join("misc")).unwrap();
            let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
            wav.extend(8000_u32.to_le_bytes());
            wav.extend([0, 0, 0, 0, 1, 0, 8, 0]);
            wav.extend(b"data\x04\0\0\0");
            wav.extend([192; 4]);
            std::fs::write(folder.join("misc/talk.wav"), &wav).unwrap();
            std::fs::write(folder.join("mine.wav"), &wav).unwrap();
            Base(base)
        }
    }

    impl Drop for Base {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn first(sound: &Sound) -> f32 {
        let mut out = [[9.0; 2]; 1];
        sound.mix(&mut out, 8000);
        out[0][0]
    }

    #[test]
    fn a_map_brings_its_sounds_and_keeps_ours() {
        let base = Base::new("map");
        let vfs = Vfs::new(&base.0, b"");
        let mut sound = Sound::without_device(1.0);
        assert!(!sound.play_local("mine.wav"));
        sound.load(&vfs, &["mine.wav", "gone.wav"]);
        assert!(sound.play_local("mine.wav"));
        assert_eq!(first(&sound), 0.5);
        let p = Parser::new();
        let late = sound.new_map(&p);
        assert_eq!(first(&sound), 0.0);
        let loader = sound.new_map(&p);
        // the map changed before the first one was read
        late.read(&vfs);
        std::thread::spawn(move || loader.read(&vfs))
            .join()
            .unwrap();
        sound.frame(&p, None, &Ears::default(), 1.0);
        assert!(sound.play_local("misc/talk.wav") && sound.play_local("mine.wav"));
        assert_eq!(first(&sound), 1.0);
    }

    #[test]
    fn the_volume_comes_back_after_the_silence() {
        let base = Base::new("volume");
        let mut sound = Sound::without_device(0.5);
        sound.load(&Vfs::new(&base.0, b""), &[]);
        sound.play_local("misc/talk.wav");
        assert_eq!(first(&sound), 0.25);
        sound.set_muted(true);
        sound.set_volume(1.0);
        assert_eq!(first(&sound), 0.0);
        sound.set_muted(false);
        assert_eq!(first(&sound), 0.5);
    }
}
