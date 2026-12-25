//! Everything that talks to Windows.

pub mod apps;
pub mod bench;
pub mod env;
pub mod input;
pub mod own;
pub mod registry;
pub mod run;
pub mod selftest;
pub mod session;
pub mod sink;
pub mod sources;
pub mod uia;
pub mod watch;
pub mod windows_on_screen;

use std::fmt::Display;
use std::io::Write;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
};

/// Exit code of a run that stopped because somebody used the machine.
pub const EXIT_HUMAN: i32 = 4;
/// Exit code when the input source or a mode could not be put back.
pub const EXIT_NOT_RESTORED: i32 = 5;

/// Says something to whoever started the tool. That nobody can hear it, because the output was closed or
/// the disk is full, must not keep anything from being put back.
pub fn say(text: impl Display) {
    let _ = writeln!(std::io::stderr(), "{text}");
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// A window handle as a number that can be sent to another process.
pub fn handle(hwnd: HWND) -> u64 {
    hwnd.0 as usize as u64
}

pub fn window(handle: u64) -> HWND {
    HWND(handle as usize as *mut _)
}

/// The text service framework's objects belong to a single-threaded apartment.
pub fn start_com() -> Result<(), String> {
    // SAFETY: no pointer is passed.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().map_err(|error| error.to_string())
}

/// Handles messages until the thread is asked to end.
pub fn run_messages() {
    let mut message = MSG::default();
    // SAFETY: message is valid for writes.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Lets COM and the framework deliver what they posted to this thread.
pub fn pump_messages() {
    let mut message = MSG::default();
    // SAFETY: message is valid for writes and used only on this thread.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
