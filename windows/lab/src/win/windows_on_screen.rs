//! Finding our own windows and checking that they still have the focus. Windows of other programs
//! are only ever compared by handle and class; their titles and contents are not read.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GUITHREADINFO, GW_CHILD, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindow,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW, SMTO_ABORTIFHUNG,
    SW_RESTORE, SendMessageTimeoutW, SetForegroundWindow, ShowWindow, WM_CLOSE, WM_GETTEXT,
};
use windows::core::BOOL;

use super::{input, pump_messages};

pub fn visible_windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
        // SAFETY: list is the vector passed to EnumWindows below, which waits for this function.
        unsafe {
            if IsWindowVisible(hwnd).as_bool() {
                (*(list.0 as *mut Vec<HWND>)).push(hwnd);
            }
        }
        BOOL(1)
    }
    let mut found = Vec::new();
    // SAFETY: the callback runs only during the call, while found is alive.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize)) };
    found
}

pub fn class_of(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: the buffer's length goes with it.
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

/// Only for windows of the applications under test.
pub fn title_of(hwnd: HWND) -> String {
    let mut buffer = [0u16; 512];
    // SAFETY: the buffer's length goes with it.
    let length = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

/// The first control inside a window.
pub fn child_of(hwnd: HWND) -> Option<HWND> {
    // SAFETY: a stale handle only makes this fail.
    unsafe { GetWindow(hwnd, GW_CHILD) }.ok()
}

/// The text of an edit control in another process of this tool.
pub fn text_of_control(hwnd: HWND) -> Option<String> {
    let mut buffer = [0u16; 4096];
    let mut length = 0;
    // SAFETY: the system copies the text between the processes; the length of the buffer is passed.
    let answered = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_GETTEXT,
            WPARAM(buffer.len()),
            LPARAM(buffer.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut length),
        )
    };
    (answered.0 != 0).then(|| String::from_utf16_lossy(&buffer[..length]))
}

/// Thread and process that own a window.
pub fn owner(hwnd: HWND) -> (u32, u32) {
    let mut process = 0;
    // SAFETY: process is valid for writes.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
    (thread, process)
}

pub fn exists(hwnd: HWND) -> bool {
    // SAFETY: any value may be asked about.
    unsafe { IsWindow(Some(hwnd)) }.as_bool()
}

pub fn foreground() -> HWND {
    // SAFETY: no arguments.
    unsafe { GetForegroundWindow() }
}

/// The control with the keyboard focus in the thread of this window.
pub fn focused_control(hwnd: HWND) -> Option<HWND> {
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..GUITHREADINFO::default() };
    // SAFETY: cbSize says how much may be written.
    unsafe { GetGUIThreadInfo(owner(hwnd).0, &mut info) }.ok()?;
    (!info.hwndFocus.is_invalid()).then_some(info.hwndFocus)
}

pub fn bring_to_front(hwnd: HWND) -> Result<(), String> {
    for _ in 0..8 {
        if foreground() == hwnd {
            return Ok(());
        }
        input::nudge();
        // SAFETY: a stale handle only makes these fail.
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
        wait(Duration::from_millis(100));
    }
    Err("the test window could not be brought to the front".into())
}

pub fn close(hwnd: HWND) {
    // SAFETY: the message carries no pointer.
    let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

pub fn wait(time: Duration) {
    let until = Instant::now() + time;
    loop {
        pump_messages();
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        std::thread::sleep(left.min(Duration::from_millis(10)));
    }
}

/// Polls until the closure returns something.
pub fn wait_for<T>(limit: Duration, mut ready: impl FnMut() -> Option<T>) -> Option<T> {
    let until = Instant::now() + limit;
    loop {
        if let Some(value) = ready() {
            return Some(value);
        }
        if Instant::now() >= until {
            return None;
        }
        wait(Duration::from_millis(50));
    }
}
