//! Window, keyboard, mouse, sound device and the clock of a frame, over SDL 3 (built into the program on both systems).
//!
//! [`Platform`] lives on the main thread. Its events come with the time the system saw them, on the same clock as
//! [`now`]. Nothing here knows the game: names of keys are Quake's, and the rest is numbers.

#[cfg(windows)]
mod hold_keys;
mod input;
mod screen;
mod sound;

use std::collections::VecDeque;
use std::fmt;

pub use input::{Event, Mods, key_name};
pub use screen::{Mode, Monitor, Place, Screen, State, WindowOptions};
pub use sound::{SoundOptions, Speaker};

/// What the system answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<sdl3::Error> for Error {
    fn from(e: sdl3::Error) -> Self {
        Self(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Platform {
    sdl: sdl3::Sdl,
    video: sdl3::VideoSubsystem,
    events: sdl3::EventPump,
    own: VecDeque<Event>,
    unattended: bool,
}

impl Platform {
    /// On the main thread, once. `unattended`: a test or a recording, whose window takes no focus and hears no key or mouse of
    /// whoever uses the computer, only what [`Self::push`] gives it.
    pub fn new(unattended: bool) -> Result<Self> {
        if unattended {
            sdl3::hint::set("SDL_WINDOW_ACTIVATE_WHEN_SHOWN", "0");
        }
        let sdl = sdl3::init()?;
        let video = sdl.video()?;
        let events = sdl.event_pump()?;
        Ok(Self {
            sdl,
            video,
            events,
            own: VecDeque::new(),
            unattended,
        })
    }

    /// The next thing that happened, without waiting; `None` when there is no more for now.
    pub fn next_event(&mut self) -> Option<Event> {
        if let Some(own) = self.own.pop_front() {
            return Some(own);
        }
        loop {
            let event = input::read(self.events.poll_event()?);
            if let Some(event) = event.filter(|e| !self.unattended || !e.by_hand()) {
                return Some(event);
            }
        }
    }

    /// An event of a test, seen before those of the system.
    pub fn push(&mut self, event: Event) {
        self.own.push_back(event);
    }

    pub fn clipboard(&self) -> String {
        self.video.clipboard().clipboard_text().unwrap_or_default()
    }

    pub fn set_clipboard(&self, text: &str) -> Result<()> {
        Ok(self.video.clipboard().set_clipboard_text(text)?)
    }

    /// `vid_minimize_on_focus_loss`; `None`: as SDL sees fit.
    pub fn minimize_on_focus_loss(&self, on: Option<bool>) {
        let value = match on {
            None => "auto",
            Some(true) => "1",
            Some(false) => "0",
        };
        sdl3::hint::set("SDL_VIDEO_MINIMIZE_ON_FOCUS_LOSS", value);
    }
}

/// Nanoseconds on the clock of the events.
pub fn now() -> u64 {
    #[allow(unsafe_code)]
    // SAFETY: reads a clock; SDL allows it on any thread and at any time.
    unsafe {
        sdl3::sys::timer::SDL_GetTicksNS()
    }
}

/// Waits for a time of [`now`]: sleeps until half a millisecond before it and looks at the clock from there on, since a sleep
/// is never that exact.
pub fn wait_until(due: u64) {
    let start = now();
    if due > start + 1_000_000 {
        #[allow(unsafe_code)]
        // SAFETY: only puts this thread to sleep.
        unsafe {
            sdl3::sys::timer::SDL_DelayPrecise(due - start - 500_000);
        }
    }
    while now() < due {
        std::hint::spin_loop();
    }
}

/// `sys_disablewinkeys`: the left and right Windows keys do nothing; Alt+Tab goes on working. Only on Windows.
pub fn hold_system_keys(on: bool) {
    #[cfg(windows)]
    hold_keys::hold(on);
    #[cfg(not(windows))]
    let _ = on;
}

/// `sys_highpriority`: 1 high, 0 normal, -1 below normal. False where the system does not let the player choose it.
pub fn set_priority(level: i32) -> bool {
    #[cfg(windows)]
    return hold_keys::set_priority(level);
    #[cfg(not(windows))]
    {
        let _ = level;
        false
    }
}
