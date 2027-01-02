//! What the system tells, in the words of the game.

use sdl3::event::{Event as Sdl, WindowEvent};
use sdl3::keyboard::{Keycode, Mod, Scancode};
use sdl3::mouse::MouseButton;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// `at`: when, in nanoseconds of [`crate::now`]. Places are in window units; [`crate::Screen::scale`] makes them pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Quit,
    Key {
        at: u64,
        down: bool,
        /// Held down long enough for the system to press it again.
        repeat: bool,
        /// The Quake name (`a`, `mouse1`, `kp_enter`...), empty for a key that has none.
        name: &'static str,
        /// The key left of the 1, which opens the console on every layout.
        console: bool,
        mods: Mods,
    },
    Text(String),
    /// A button goes as Quake counts them: 1 left, 2 right, 3 middle, 4 and 5 on the side.
    Button {
        at: u64,
        down: bool,
        button: u8,
        place: [f32; 2],
    },
    Motion {
        at: u64,
        /// Counts since the event before it.
        moved: [f32; 2],
        place: [f32; 2],
    },
    /// Up is positive.
    Wheel {
        at: u64,
        by: f32,
        place: [f32; 2],
    },
    Focus(bool),
    Fullscreen(bool),
    Moved(i32, i32),
    /// The size in pixels may be another: ask the window.
    Resized,
}

impl Event {
    /// Done with the keyboard or the mouse.
    pub fn by_hand(&self) -> bool {
        matches!(
            self,
            Self::Key { .. }
                | Self::Text(_)
                | Self::Button { .. }
                | Self::Motion { .. }
                | Self::Wheel { .. }
        )
    }
}

/// The Quake name of a key, empty if it has none.
pub fn key_name(key: Keycode) -> &'static str {
    use Keycode as K;
    const F: [(Keycode, &str); 12] = [
        (K::F1, "f1"),
        (K::F2, "f2"),
        (K::F3, "f3"),
        (K::F4, "f4"),
        (K::F5, "f5"),
        (K::F6, "f6"),
        (K::F7, "f7"),
        (K::F8, "f8"),
        (K::F9, "f9"),
        (K::F10, "f10"),
        (K::F11, "f11"),
        (K::F12, "f12"),
    ];
    // the letters are small; what a cfg cannot write ('"', ';') and the console key have no name
    const SIGNS: &str = "!\"#$%&'()*+,-./0123456789:;<=>?@abcdefghijklmnopqrstuvwxyz[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~";
    match key {
        K::Tab => "tab",
        K::Return => "enter",
        K::Escape => "escape",
        K::Space => "space",
        K::Backspace => "backspace",
        K::Up => "uparrow",
        K::Down => "downarrow",
        K::Left => "leftarrow",
        K::Right => "rightarrow",
        K::LAlt | K::RAlt => "alt",
        K::LCtrl | K::RCtrl => "ctrl",
        K::LShift | K::RShift => "shift",
        K::Insert => "ins",
        K::Delete => "del",
        K::PageDown => "pgdn",
        K::PageUp => "pgup",
        K::Home => "home",
        K::End => "end",
        K::Pause => "pause",
        K::CapsLock => "capslock",
        K::Kp7 => "kp_home",
        K::Kp8 => "kp_uparrow",
        K::Kp9 => "kp_pgup",
        K::Kp4 => "kp_leftarrow",
        K::Kp5 => "kp_5",
        K::Kp6 => "kp_rightarrow",
        K::Kp1 => "kp_end",
        K::Kp2 => "kp_downarrow",
        K::Kp3 => "kp_pgdn",
        K::KpEnter => "kp_enter",
        K::Kp0 => "kp_ins",
        K::KpPeriod => "kp_del",
        K::KpDivide => "kp_slash",
        K::KpMinus => "kp_minus",
        K::KpPlus => "kp_plus",
        K::KpMultiply => "kp_star",
        K::DblApostrophe | K::Semicolon | K::Grave => "",
        _ => {
            if let Some((_, name)) = F.iter().find(|(k, _)| *k == key) {
                return name;
            }
            let at = (key as usize).wrapping_sub('!' as usize);
            SIGNS.get(at..at.saturating_add(1)).unwrap_or("")
        }
    }
}

fn mods(m: Mod) -> Mods {
    Mods {
        ctrl: m.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD),
        shift: m.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD),
        alt: m.intersects(Mod::LALTMOD | Mod::RALTMOD),
    }
}

fn button(b: MouseButton) -> Option<u8> {
    Some(match b {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 3,
        MouseButton::X1 => 4,
        MouseButton::X2 => 5,
        MouseButton::Unknown => return None,
    })
}

/// `None`: nothing the game cares about.
pub(crate) fn read(event: Sdl) -> Option<Event> {
    let key = |at, down, repeat, code: Option<Keycode>, physical, keymod| Event::Key {
        at,
        down,
        repeat,
        name: code.map_or("", key_name),
        console: physical == Some(Scancode::Grave),
        mods: mods(keymod),
    };
    Some(match event {
        Sdl::Quit { .. } => Event::Quit,
        Sdl::KeyDown {
            timestamp,
            keycode,
            scancode,
            keymod,
            repeat,
            ..
        } => key(timestamp, true, repeat, keycode, scancode, keymod),
        Sdl::KeyUp {
            timestamp,
            keycode,
            scancode,
            keymod,
            ..
        } => key(timestamp, false, false, keycode, scancode, keymod),
        Sdl::TextInput { text, .. } => Event::Text(text),
        Sdl::MouseMotion {
            timestamp,
            x,
            y,
            xrel,
            yrel,
            ..
        } => Event::Motion {
            at: timestamp,
            moved: [xrel, yrel],
            place: [x, y],
        },
        Sdl::MouseButtonDown {
            timestamp,
            mouse_btn,
            x,
            y,
            ..
        } => Event::Button {
            at: timestamp,
            down: true,
            button: button(mouse_btn)?,
            place: [x, y],
        },
        Sdl::MouseButtonUp {
            timestamp,
            mouse_btn,
            x,
            y,
            ..
        } => Event::Button {
            at: timestamp,
            down: false,
            button: button(mouse_btn)?,
            place: [x, y],
        },
        Sdl::MouseWheel {
            timestamp,
            y,
            mouse_x,
            mouse_y,
            ..
        } if y != 0.0 => Event::Wheel {
            at: timestamp,
            by: y,
            place: [mouse_x, mouse_y],
        },
        Sdl::Window { win_event, .. } => match win_event {
            WindowEvent::CloseRequested => Event::Quit,
            WindowEvent::FocusGained => Event::Focus(true),
            WindowEvent::FocusLost => Event::Focus(false),
            WindowEvent::EnterFullscreen => Event::Fullscreen(true),
            WindowEvent::LeaveFullscreen => Event::Fullscreen(false),
            WindowEvent::Moved(x, y) => Event::Moved(x, y),
            WindowEvent::Resized(..) | WindowEvent::PixelSizeChanged(..) => Event::Resized,
            _ => return None,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use qwcore::client::settings::Settings;

    #[test]
    fn every_key_has_the_name_a_cfg_gives_it() {
        let mut named = 0;
        // characters, and the keys SDL numbers by their place on the keyboard
        for code in (0..0x180).chain(0x4000_0000..0x4000_0200) {
            let Some(key) = Keycode::from_u32(code) else {
                continue;
            };
            let name = key_name(key);
            if name.is_empty() {
                continue;
            }
            named += 1;
            assert_eq!(Settings::key_name(name).as_deref(), Some(name), "{key:?}");
            if (0x21..0x7f).contains(&code) {
                assert_eq!(
                    name,
                    char::from(code as u8).to_ascii_lowercase().to_string()
                );
            }
        }
        assert!(named > 90, "{named}");
        for key in [Keycode::Semicolon, Keycode::DblApostrophe, Keycode::Grave] {
            assert_eq!(key_name(key), "");
        }
    }
}
