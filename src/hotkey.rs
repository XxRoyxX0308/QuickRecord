//! A key combination that works while another app is in front.

use std::sync::mpsc::channel;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const NAME: &str = "Ctrl+Shift+F9";

/// Listens until it is dropped.
pub struct Hotkey {
    thread: u32,
}

impl Hotkey {
    /// Fails if another app already uses the keys.
    pub fn listen(on_press: impl Fn() + Send + 'static) -> Option<Hotkey> {
        let (tx, rx) = channel();
        std::thread::spawn(move || unsafe {
            let keys = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
            let works = RegisterHotKey(None, 1, keys, VK_F9.0 as u32).is_ok();
            let _ = tx.send(works.then(|| GetCurrentThreadId()));
            let mut message = MSG::default();
            while works && GetMessageW(&mut message, None, 0, 0).as_bool() {
                if message.message == WM_HOTKEY {
                    on_press();
                }
            }
        });
        let thread = rx.recv().ok()??;
        Some(Hotkey { thread })
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}
