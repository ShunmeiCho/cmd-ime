//! Notices a person at the machine: any key that was not injected, any mouse movement or click.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEKEYBOARD,
    RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, HWND_MESSAGE, MSG, RegisterClassW, SM_CXSCREEN, SW_SHOWNOACTIVATE, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT, WNDCLASSW, WS_BORDER, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

type Seen = Arc<Mutex<Option<String>>>;

pub struct Watch {
    seen: Seen,
    cursor: Option<(i32, i32)>,
}

impl Watch {
    /// Shows a note on the screen and starts listening. Events are ignored until arm is called.
    pub fn start() -> Result<Watch, String> {
        let seen = Seen::default();
        let (ready, started) = mpsc::channel();
        let shared = Arc::clone(&seen);
        std::thread::spawn(move || listen(shared, &ready));
        started.recv().map_err(|_| "the input watcher ended early".to_string())??;
        Ok(Watch { seen, cursor: None })
    }

    pub fn arm(&mut self) {
        if let Ok(mut seen) = self.seen.lock() {
            *seen = None;
        }
        self.cursor = cursor();
    }

    /// Why the run should stop, once armed.
    pub fn interruption(&self) -> Option<String> {
        self.cursor?;
        if self.cursor != cursor() {
            // Precision touchpads do not name a device, so their events look injected.
            return Some("the mouse moved".into());
        }
        self.seen.lock().map_or_else(|_| Some("the input watcher failed".into()), |seen| seen.clone())
    }
}

fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: point is valid for writes.
    unsafe { GetCursorPos(&mut point) }.ok()?;
    Some((point.x, point.y))
}

fn listen(seen: Seen, ready: &mpsc::Sender<Result<(), String>>) {
    let setup = || -> windows::core::Result<()> {
        // SAFETY: the class name is a constant; the window's user data keeps the shared flag alive
        // for as long as the process lives.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: w!("CmdImeLabWatch"),
                ..WNDCLASSW::default()
            };
            RegisterClassW(&class);
            let sink = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("CmdImeLabWatch"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )?;
            SetWindowLongPtrW(sink, GWLP_USERDATA, Arc::into_raw(seen) as isize);
            // Usage page 1: generic desktop; 6 is the keyboard, 2 the mouse.
            let device =
                |usage| RAWINPUTDEVICE { usUsagePage: 1, usUsage: usage, dwFlags: RIDEV_INPUTSINK, hwndTarget: sink };
            RegisterRawInputDevices(&[device(6), device(2)], size_of::<RAWINPUTDEVICE>() as u32)?;

            let width = 560;
            let banner = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("  CmdIME lab is typing. Press any key or move the mouse to stop it."),
                WS_POPUP | WS_BORDER,
                (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
                0,
                width,
                24,
                None,
                None,
                None,
                None,
            )?;
            let _ = ShowWindow(banner, SW_SHOWNOACTIVATE);
        }
        Ok(())
    };
    let result = setup().map_err(|error| format!("real input cannot be watched: {error}"));
    let failed = result.is_err();
    if ready.send(result).is_err() || failed {
        return;
    }
    let mut message = MSG::default();
    // SAFETY: message is valid for writes.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the user data is the pointer stored in listen, or null before that; the buffer is as
    // large as the size that is passed.
    unsafe {
        if message == WM_INPUT {
            let shared = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Mutex<Option<String>>;
            let mut input = RAWINPUT::default();
            let mut size = size_of::<RAWINPUT>() as u32;
            let read = GetRawInputData(
                HRAWINPUT(lparam.0 as *mut _),
                RID_INPUT,
                Some((&raw mut input).cast()),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            );
            if read != u32::MAX
                && !shared.is_null()
                && let Some(what) = by_a_person(&input)
                && let Ok(mut seen) = (*shared).lock()
            {
                seen.get_or_insert(what.into());
            }
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

/// Injected events carry no device.
fn by_a_person(input: &RAWINPUT) -> Option<&'static str> {
    if input.header.hDevice.0.is_null() {
        return None;
    }
    if input.header.dwType == RIM_TYPEKEYBOARD.0 {
        return Some("a key was pressed");
    }
    if input.header.dwType == RIM_TYPEMOUSE.0 {
        // SAFETY: the type says which member of the union was filled in.
        let mouse = unsafe { input.data.mouse };
        // SAFETY: both members cover the same button bits.
        let buttons = unsafe { mouse.Anonymous.ulButtons };
        return (mouse.lLastX != 0 || mouse.lLastY != 0 || buttons != 0).then_some("the mouse was used");
    }
    None
}
