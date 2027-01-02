//! The Windows keys do nothing while the game holds the mouse, and the priority of the program.
#![allow(unsafe_code)]

use std::ptr::{null, null_mut};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
    SetPriorityClass,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_RWIN};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, SetWindowsHookExW,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

static HELD: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn key(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    // going up always passes: none stays down
    let down = matches!(what as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    if code == HC_ACTION as i32 && down && HELD.load(Ordering::Relaxed) {
        // SAFETY: with HC_ACTION the system gives a KBDLLHOOKSTRUCT that lives for the whole call.
        let pressed = unsafe { (*(data as *const KBDLLHOOKSTRUCT)).vkCode };
        if pressed == u32::from(VK_LWIN) || pressed == u32::from(VK_RWIN) {
            return 1;
        }
    }
    // SAFETY: hands on what the system gave, unchanged; the first argument is not used.
    unsafe { CallNextHookEx(null_mut(), code, what, data) }
}

pub fn hold(on: bool) {
    static START: Once = Once::new();
    HELD.store(on, Ordering::Relaxed);
    if !on {
        return;
    }
    START.call_once(|| {
        // A thread of its own answers at once: every key of the computer passes here, and must not wait for a frame. It goes
        // with the program.
        std::thread::spawn(|| {
            // SAFETY: `key` has the signature this hook asks for and lives as long as the program; the message is written by
            // the system into memory of this thread.
            unsafe {
                let hook =
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(key), GetModuleHandleW(null()), 0);
                if hook.is_null() {
                    return;
                }
                let mut message: MSG = std::mem::zeroed();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {}
            }
        });
    });
}

pub fn set_priority(level: i32) -> bool {
    let class = match level {
        1.. => HIGH_PRIORITY_CLASS,
        0 => NORMAL_PRIORITY_CLASS,
        _ => BELOW_NORMAL_PRIORITY_CLASS,
    };
    // SAFETY: the handle is the constant that stands for this program.
    unsafe { SetPriorityClass(GetCurrentProcess(), class) != 0 }
}
