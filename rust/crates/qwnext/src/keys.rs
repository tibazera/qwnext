//! Quake's names for the keys.

use winit::event::{KeyEvent, MouseButton};
use winit::keyboard::{Key, KeyCode, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

/// By what is written on it, so that a bind means the same letter in every layout. `None`: it cannot have a bind.
pub fn name(key: &KeyEvent) -> Option<String> {
    if let PhysicalKey::Code(code) = key.physical_key
        && let Some(name) = fixed(code)
    {
        return Some(name.to_owned());
    }
    match key.key_without_modifiers() {
        Key::Character(text) => letter(&text),
        // a dead key of a layout with accents: by its place
        _ => None,
    }
}

fn letter(text: &str) -> Option<String> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(';'), None) => Some("semicolon".to_owned()),
        (Some(c @ '!'..='~'), None) if !matches!(c, '"' | '`') => {
            Some(c.to_ascii_lowercase().to_string())
        }
        _ => None,
    }
}

fn fixed(code: KeyCode) -> Option<&'static str> {
    use KeyCode as K;
    Some(match code {
        K::Tab => "tab",
        K::Enter => "enter",
        K::Escape => "escape",
        K::Space => "space",
        K::Backspace => "backspace",
        K::ArrowUp => "uparrow",
        K::ArrowDown => "downarrow",
        K::ArrowLeft => "leftarrow",
        K::ArrowRight => "rightarrow",
        K::AltLeft | K::AltRight => "alt",
        K::ControlLeft | K::ControlRight => "ctrl",
        K::ShiftLeft | K::ShiftRight => "shift",
        K::Insert => "ins",
        K::Delete => "del",
        K::PageDown => "pgdn",
        K::PageUp => "pgup",
        K::Home => "home",
        K::End => "end",
        K::Pause => "pause",
        K::CapsLock => "capslock",
        K::Numpad7 => "kp_home",
        K::Numpad8 => "kp_uparrow",
        K::Numpad9 => "kp_pgup",
        K::Numpad4 => "kp_leftarrow",
        K::Numpad5 => "kp_5",
        K::Numpad6 => "kp_rightarrow",
        K::Numpad1 => "kp_end",
        K::Numpad2 => "kp_downarrow",
        K::Numpad3 => "kp_pgdn",
        K::NumpadEnter => "kp_enter",
        K::Numpad0 => "kp_ins",
        K::NumpadDecimal => "kp_del",
        K::NumpadDivide => "kp_slash",
        K::NumpadSubtract => "kp_minus",
        K::NumpadAdd => "kp_plus",
        K::NumpadMultiply => "kp_star",
        K::F1 => "f1",
        K::F2 => "f2",
        K::F3 => "f3",
        K::F4 => "f4",
        K::F5 => "f5",
        K::F6 => "f6",
        K::F7 => "f7",
        K::F8 => "f8",
        K::F9 => "f9",
        K::F10 => "f10",
        K::F11 => "f11",
        K::F12 => "f12",
        _ => return None,
    })
}

/// Quake counts the buttons left, right, middle.
pub fn button(button: MouseButton) -> Option<&'static str> {
    Some(match button {
        MouseButton::Left => "mouse1",
        MouseButton::Right => "mouse2",
        MouseButton::Middle => "mouse3",
        MouseButton::Back => "mouse4",
        MouseButton::Forward => "mouse5",
        MouseButton::Other(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use qwcore::client::config::key_name;

    #[test]
    fn every_name_is_one_of_the_config() {
        for text in ["a", "Z", "/", ";", "[", "~"] {
            assert!(
                letter(text).is_some_and(|n| key_name(&n) == Some(n)),
                "{text}"
            );
        }
        assert_eq!(letter("ç"), None);
        for code in [KeyCode::F12, KeyCode::NumpadMultiply, KeyCode::CapsLock] {
            assert!(fixed(code).is_some_and(|n| key_name(n).is_some()));
        }
    }
}
