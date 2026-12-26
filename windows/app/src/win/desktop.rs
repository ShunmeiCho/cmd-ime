//! Windows as the worker sees it: the window in front, its layout, and the request to change it.

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyboardLayout};
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, PostMessageW,
    WM_INPUTLANGCHANGEREQUEST,
};

use crate::keys::{self, Key, MODIFIER_KEYS};
use crate::sources::Layout;
use crate::worker::{Desktop, Window};

pub struct Screen;

impl Desktop for Screen {
    fn front(&self) -> Option<Window> {
        front()
    }

    fn layout_in(&self, window: Window) -> Option<Layout> {
        layout_in(window)
    }

    fn ask(&self, window: Window, layout: Layout) -> Result<(), String> {
        // A layout is a handle, and one of 32 bits becomes one of 64 with its sign.
        let layout = LPARAM(layout as i32 as isize);
        // SAFETY: the message carries no pointer.
        unsafe { PostMessageW(Some(handle(window)), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), layout) }.map_err(|error| {
            if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
                "it runs with more rights".into()
            } else {
                error.to_string()
            }
        })
    }

    fn held(&self) -> Vec<i64> {
        held()
    }
}

pub fn handle(window: Window) -> HWND {
    HWND(window.0 as *mut _)
}

pub fn front() -> Option<Window> {
    // SAFETY: no arguments.
    let window = unsafe { GetForegroundWindow() };
    (!window.is_invalid()).then_some(Window(window.0 as isize))
}

/// The thread and the process a window belongs to.
pub fn owner_of(window: HWND) -> (u32, u32) {
    let mut process = 0;
    // SAFETY: process is valid for writes; a window that is gone gives zero.
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    (thread, process)
}

pub fn layout_in(window: Window) -> Option<Layout> {
    let (thread, _) = owner_of(handle(window));
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..GUITHREADINFO::default() };
    // The focus can be in a thread of its own. SAFETY: cbSize says how much may be written.
    let focus = unsafe { GetGUIThreadInfo(thread, &mut info) }.ok().map(|()| info.hwndFocus);
    let thread = focus.filter(|focus| !focus.is_invalid()).map_or(thread, |focus| owner_of(focus).0);
    if thread == 0 {
        // It would mean this thread.
        return None;
    }
    // SAFETY: takes the number of a thread.
    let layout = unsafe { GetKeyboardLayout(thread) }.0 as usize as Layout;
    (layout != 0).then_some(layout)
}

/// Whether a modifier key is down now, by the code of the core.
pub fn is_down(code: i64) -> bool {
    // SAFETY: takes the number of a key. The highest bit says that it is down.
    keys::virtual_key_of(code).is_some_and(|key| unsafe { GetAsyncKeyState(i32::from(key)) } < 0)
}

/// The modifier keys that are down now.
fn held() -> Vec<i64> {
    let held = |key: &(u16, i64, &str)| matches!(Key::of(key.0), Key::Modifier(_)) && is_down(key.1);
    MODIFIER_KEYS.iter().filter(|key| held(key)).map(|(_, code, _)| *code).collect()
}
