//! The part that is Windows: three threads and a pipe, each with what only it may touch.
//!
//! The hook thread puts what it sees into a queue. The worker takes it from there and decides. The interface thread owns
//! everything with a window, the settings file and the listing of input sources. Between them there are only messages.

mod command;
mod desktop;
mod files;
mod hook;
mod indicator;
mod interface;
mod pipe;
mod profiles;
mod registry;
mod tray;
mod work;

use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Instant;

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
use windows::core::{PCWSTR, w};

pub use command::command;

use crate::worker::Input;

/// The clock of the program, in microseconds since it was first asked.
fn micros() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

fn seconds() -> f64 {
    micros() as f64 / 1e6
}

/// Text for a function of Windows, with the zero at its end.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// An event object that wakes the worker, once for all that happened before.
#[derive(Clone, Copy)]
struct Wake(HANDLE);

// SAFETY: a handle of an event may be used from every thread, and this one is never closed.
unsafe impl Send for Wake {}
// SAFETY: as above.
unsafe impl Sync for Wake {}

impl Wake {
    fn new() -> windows::core::Result<Wake> {
        // SAFETY: an event without a name and without a security descriptor.
        unsafe { CreateEventW(None, false, false, None) }.map(Wake)
    }

    fn up(self) {
        // SAFETY: the handle stays open as long as the program runs.
        let _ = unsafe { SetEvent(self.0) };
    }
}

/// Where everything that is no key goes to reach the worker.
#[derive(Clone)]
struct ToWorker {
    inputs: Sender<Input>,
    wake: Wake,
}

impl ToWorker {
    fn send(&self, input: Input) {
        // It only fails once the worker has ended, together with the program.
        let _ = self.inputs.send(input);
        self.wake.up();
    }
}

/// Runs until somebody chooses to quit.
pub fn run() {
    micros();
    // SAFETY: neither call takes a pointer that has to outlive it.
    let is_second = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        match CreateMutexW(None, true, w!("Local\\WinIME")) {
            // The handle stays open until the program ends; that is what the next one finds.
            Ok(_) => GetLastError() == ERROR_ALREADY_EXISTS,
            Err(_) => true,
        }
    };
    if is_second {
        say("WinIME is running already. Its icon is in the notification area of the taskbar.");
        return;
    }
    if let Err(error) = interface::run() {
        files::log(&format!("the program ends: {error}"));
        say(&format!("WinIME cannot run: {error}"));
    }
    files::finish_log();
}

fn say(text: &str) {
    let text = wide(text);
    // SAFETY: the text outlives the call, which waits until the box is closed.
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("WinIME"), MB_OK | MB_ICONINFORMATION) };
}

/// Closes a handle that nobody else has.
fn close(handle: HANDLE) {
    // SAFETY: the caller owns the handle and does not use it again.
    let _ = unsafe { CloseHandle(handle) };
}
