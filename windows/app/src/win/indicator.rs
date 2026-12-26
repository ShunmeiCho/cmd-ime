//! The name of the source on the screen for a moment, at a fixed place, without taking the focus or a click.

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateRoundRectRgn, CreateSolidBrush,
    DEFAULT_CHARSET, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FW_SEMIBOLD,
    FillRect, GetDC, GetMonitorInfoW, GetTextExtentPoint32W, HFONT, InvalidateRect, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromWindow, OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
    SetWindowRgn, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, HWND_TOPMOST, IsWindowVisible, KillTimer, LWA_ALPHA, RegisterClassW, SW_HIDE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, SetWindowTextW, ShowWindow,
    WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};
use windows::core::{HSTRING, w};

use super::desktop;
use crate::worker::Window;

/// How long it stays.
const STAYS: u32 = 1200;
const HIDE: usize = 1;

pub struct Indicator {
    window: HWND,
    /// For which window, and what it says. It may be over by now.
    said: Option<(Window, String)>,
}

thread_local! {
    /// The text and the height of its letters, for whenever the window is painted.
    static SHOWN: std::cell::RefCell<(Vec<u16>, i32)> = const { std::cell::RefCell::new((Vec::new(), 0)) };
}

pub fn font(height: i32) -> HFONT {
    // SAFETY: the name of the face is a constant.
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    }
}

impl Indicator {
    pub fn new(module: HINSTANCE) -> windows::core::Result<Indicator> {
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: module,
            lpszClassName: w!("WinIME.Indicator"),
            ..WNDCLASSW::default()
        };
        let look = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT;
        // SAFETY: class and window belong to this program and live as long as it.
        unsafe {
            RegisterClassW(&class);
            let (name, title) = (class.lpszClassName, w!("WinIME"));
            let window = CreateWindowExW(look, name, title, WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None)?;
            SetLayeredWindowAttributes(window, COLORREF(0), 235, LWA_ALPHA)?;
            Ok(Indicator { window, said: None })
        }
    }

    /// As long as it is to be seen it says what is so: with another window in front, or one whose layout cannot be read,
    /// it goes, and another name takes the place of this one.
    pub fn follow(&mut self, front: Option<Window>, name: Option<&str>) {
        // SAFETY: the window belongs to this program.
        if !unsafe { IsWindowVisible(self.window) }.as_bool() {
            return;
        }
        let Some((window, said)) = &self.said else { return };
        match name.filter(|_| front == Some(*window)) {
            None => hide(self.window),
            Some(name) if name != said => self.show(name, *window),
            Some(_) => {}
        }
    }

    pub fn hide(&self) {
        hide(self.window);
    }

    /// Low in the middle of the screen that has this window.
    pub fn show(&mut self, text_shown: &str, beside: Window) {
        self.said = Some((beside, text_shown.into()));
        let text: Vec<u16> = text_shown.encode_utf16().collect();
        // SAFETY: everything is asked with buffers of the size it says, and what is made is deleted. The region belongs
        // to the window once it is set.
        unsafe {
            let monitor = MonitorFromWindow(desktop::handle(beside), MONITOR_DEFAULTTONEAREST);
            let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..MONITORINFO::default() };
            if !GetMonitorInfoW(monitor, &mut about).as_bool() {
                return;
            }
            let (mut dpi, mut same) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            let scaled = |points: i32| points * dpi as i32 / 96;
            let mut size = SIZE::default();
            let canvas = GetDC(Some(self.window));
            let letters = font(scaled(24));
            let before = SelectObject(canvas, letters.into());
            let _ = GetTextExtentPoint32W(canvas, &text, &mut size);
            SelectObject(canvas, before);
            let _ = DeleteObject(letters.into());
            ReleaseDC(Some(self.window), canvas);
            SHOWN.replace((text, scaled(24)));
            let (width, height, area) = (size.cx + scaled(48), size.cy + scaled(24), about.rcWork);
            let left = (area.left + area.right - width) / 2;
            let top = area.bottom - (area.bottom - area.top) / 8 - height;
            let shape = CreateRoundRectRgn(0, 0, width + 1, height + 1, scaled(20), scaled(20));
            if SetWindowRgn(self.window, Some(shape), false) == 0 {
                let _ = DeleteObject(shape.into());
            }
            // Nobody sees the title. A screen reader and the tests can read it.
            let _ = SetWindowTextW(self.window, &HSTRING::from(text_shown));
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), left, top, width, height, how);
            let _ = InvalidateRect(Some(self.window), None, true);
            SetTimer(Some(self.window), HIDE, STAYS, None);
        }
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, what: WPARAM, about: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => paint(window),
        WM_TIMER => hide(window),
        // SAFETY: the parameters go on as they came.
        _ => return unsafe { DefWindowProcW(window, message, what, about) },
    }
    LRESULT(0)
}

fn hide(window: HWND) {
    // SAFETY: the window belongs to this program.
    unsafe {
        let _ = KillTimer(Some(window), HIDE);
        let _ = ShowWindow(window, SW_HIDE);
    }
}

fn paint(window: HWND) {
    let (mut text, height) = SHOWN.with_borrow(Clone::clone);
    let mut about = PAINTSTRUCT::default();
    // SAFETY: between BeginPaint and EndPaint the context is valid; what is made here is deleted.
    unsafe {
        let canvas = BeginPaint(window, &mut about);
        let mut area = RECT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(window, &mut area);
        let brush = CreateSolidBrush(COLORREF(0x0032_2a24));
        FillRect(canvas, &area, brush);
        let letters = font(height);
        let before = SelectObject(canvas, letters.into());
        SetBkMode(canvas, TRANSPARENT);
        SetTextColor(canvas, COLORREF(0x00ff_ffff));
        DrawTextW(canvas, &mut text, &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(canvas, before);
        let _ = (DeleteObject(letters.into()), DeleteObject(brush.into()));
        let _ = EndPaint(window, &about);
    }
}
