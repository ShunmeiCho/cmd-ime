//! Injected keys. Scan codes only, so they go through the active layout and input method the way a
//! real key does.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput, VK_CAPITAL,
    VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

fn key(scan: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_SCANCODE;
    if scan > 0xff {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    flags |= if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    let ki = KEYBDINPUT { wScan: scan & 0xff, dwFlags: flags, ..KEYBDINPUT::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn send(events: &[INPUT]) -> u32 {
    // SAFETY: the size is that of the elements of the slice.
    unsafe { SendInput(events, size_of::<INPUT>() as i32) }
}

/// Down and up in one call: no other input comes between them, and a key never stays down when
/// the run stops.
pub fn press(scan: u16) -> u32 {
    send(&[key(scan, false), key(scan, true)])
}

/// All keys down in order, then up in reverse.
pub fn chord(scans: &[u16]) -> u32 {
    let down = scans.iter().map(|scan| key(*scan, false));
    let up = scans.iter().rev().map(|scan| key(*scan, true));
    send(&down.chain(up).collect::<Vec<_>>())
}

/// A mouse event that moves nothing. The process that made the last input may set the foreground
/// window. Like a key it needs a look before it, so only `Guard::bring_to_front` asks for it.
pub fn nudge() {
    let mi = MOUSEINPUT { dwFlags: MOUSEEVENTF_MOVE, ..MOUSEINPUT::default() };
    send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }]);
}

/// Why typing would not produce plain letters now.
pub fn blocked() -> Option<&'static str> {
    let held = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN];
    // SAFETY: both functions take a key code by value.
    unsafe {
        if held.iter().any(|key| GetAsyncKeyState(i32::from(key.0)) < 0) {
            return Some("a modifier key is held down");
        }
        (GetKeyState(i32::from(VK_CAPITAL.0)) & 1 == 1).then_some("Caps Lock is on")
    }
}
