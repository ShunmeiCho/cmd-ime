//! The icon in the notification area of the taskbar, and its menu.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BLACKNESS, CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DT_CENTER, DT_SINGLELINE,
    DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FillRect, GetDC, PatBlt, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, GetSystemMetrics, HICON,
    HMENU, ICONINFO, MF_GRAYED, MF_SEPARATOR, MF_STRING, SM_CXSMICON, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD,
    TrackPopupMenu,
};
use windows::core::PCWSTR;

use super::indicator::font;
use super::{files, wide};

/// What a click on the icon sends to the window that owns it.
pub const CLICKED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

const ICON: u32 = 1;

/// Windows names an icon in its settings with the first tip it had, and a screen reader hears the tip from when the icon
/// came into sight before the present one. So the first one is this and not the name of a source, and it stays until
/// Windows has taken it in. Only when somebody has just put the icon in sight it is a source, until the next start.
const NAME: &str = "WinIME";
const TAKEN_IN: Duration = Duration::from_millis(200);

pub struct Tray {
    window: HWND,
    /// The letters in the icon and the text beside the pointer.
    shown: (String, String),
    icon: HICON,
    is_there: bool,
    /// Since when it is there with the name of the program as its tip, for as long as it has that.
    is_new_since: Option<Instant>,
    /// The log has it that the taskbar takes no icon.
    is_refused: bool,
}

impl Tray {
    pub fn new(window: HWND) -> Tray {
        Tray {
            window,
            shown: Default::default(),
            icon: HICON::default(),
            is_there: false,
            is_new_since: None,
            is_refused: false,
        }
    }

    /// Changes the icon when there is something to change.
    pub fn show(&mut self, badge: String, text: String) {
        if self.shown == (badge.clone(), text.clone()) {
            return;
        }
        let icon = draw(&badge);
        let before = std::mem::replace(&mut self.icon, icon);
        self.shown = (badge, text);
        self.is_there = self.is_there && self.tell(NIM_MODIFY, self.tip());
        self.keep();
        if !before.is_invalid() {
            // SAFETY: made by draw, and no longer shown.
            let _ = unsafe { DestroyIcon(before) };
        }
    }

    /// Puts the icon there, also again after the taskbar has started anew. The taskbar says so as well when only the scale
    /// of the screen changed and the icon is still there; it does not take the same one twice.
    pub fn add(&mut self) {
        self.remove();
        self.is_there = self.tell(NIM_ADD, NAME) && self.tell(NIM_SETVERSION, NAME);
        self.is_new_since = Some(Instant::now());
        if self.is_refused == self.is_there {
            self.is_refused = !self.is_there;
            files::log(if self.is_there {
                "the taskbar has the icon now"
            } else {
                "the taskbar does not take the icon"
            });
        }
    }

    /// Tries again when there was no taskbar to take the icon, and gives a new one its tip.
    pub fn keep(&mut self) {
        if !self.is_there {
            self.add();
        } else if self.is_new_since.is_some_and(|since| since.elapsed() >= TAKEN_IN) {
            self.is_new_since = None;
            self.is_there = self.tell(NIM_MODIFY, self.tip());
        }
    }

    fn tip(&self) -> &str {
        if self.is_new_since.is_some() { NAME } else { &self.shown.1 }
    }

    pub fn remove(&self) {
        self.tell(NIM_DELETE, NAME);
    }

    fn tell(&self, what: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE, tip: &str) -> bool {
        let mut about = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: ICON,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: CLICKED,
            hIcon: self.icon,
            ..NOTIFYICONDATAW::default()
        };
        about.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // The last place stays zero.
        let room = about.szTip.len() - 1;
        for (place, letter) in about.szTip[..room].iter_mut().zip(tip.encode_utf16()) {
            *place = letter;
        }
        // SAFETY: about says how large it is.
        unsafe { Shell_NotifyIconW(what, &about) }.as_bool()
    }
}

/// White letters on a dark square, in the size of the notification area.
fn draw(badge: &str) -> HICON {
    let mut text: Vec<u16> = badge.encode_utf16().collect();
    // SAFETY: every object made here is taken out of its context and deleted; the icon keeps copies of the bitmaps.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON);
        let screen = GetDC(None);
        let (canvas, mask_canvas) = (CreateCompatibleDC(Some(screen)), CreateCompatibleDC(Some(screen)));
        let (colour, mask) = (CreateCompatibleBitmap(screen, size, size), CreateBitmap(size, size, 1, 1, None));
        ReleaseDC(None, screen);
        let (before, mask_before) = (SelectObject(canvas, colour.into()), SelectObject(mask_canvas, mask.into()));
        // A mask of zeros: every point of the picture shows.
        let _ = PatBlt(mask_canvas, 0, 0, size, size, BLACKNESS);
        let mut area = RECT { left: 0, top: 0, right: size, bottom: size };
        let brush = CreateSolidBrush(COLORREF(0x0050_3c2a));
        FillRect(canvas, &area, brush);
        let letters = font(if text.len() > 1 { size * 6 / 10 } else { size * 8 / 10 });
        let font_before = SelectObject(canvas, letters.into());
        SetBkMode(canvas, TRANSPARENT);
        SetTextColor(canvas, COLORREF(0x00ff_ffff));
        DrawTextW(canvas, &mut text, &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        SelectObject(canvas, font_before);
        SelectObject(canvas, before);
        SelectObject(mask_canvas, mask_before);
        let about = ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: colour, ..ICONINFO::default() };
        let icon = CreateIconIndirect(&about).unwrap_or_default();
        for object in [colour.into(), mask.into(), brush.into(), letters.into()] {
            let _ = DeleteObject(object);
        }
        let _ = (DeleteDC(canvas), DeleteDC(mask_canvas));
        icon
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Settings = 1,
    Quit = 2,
}

/// Shows these lines, which only tell something, and below them what can be chosen. Waits until the menu is closed.
pub fn menu(window: HWND, lines: &[String]) -> Option<Choice> {
    // SAFETY: the menu is destroyed below, and the texts are copied into it.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for line in lines {
            add_line(menu, line, None);
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add_line(menu, "Open the settings file", Some(Choice::Settings));
        add_line(menu, "Quit WinIME", Some(Choice::Quit));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Otherwise it would stay open when somebody clicks elsewhere.
        let _ = SetForegroundWindow(window);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, at.x, at.y, None, window, None).0;
        let _ = DestroyMenu(menu);
        [Choice::Settings, Choice::Quit].into_iter().find(|choice| *choice as i32 == chosen)
    }
}

unsafe fn add_line(menu: HMENU, line: &str, choice: Option<Choice>) {
    // An ampersand would underline the letter after it.
    let text = wide(&line.replace('&', "&&"));
    let state = if choice.is_some() { MF_STRING } else { MF_STRING | MF_GRAYED };
    // SAFETY: the menu is open, and the text outlives the call.
    let _ = unsafe { AppendMenuW(menu, state, choice.map_or(0, |choice| choice as usize), PCWSTR(text.as_ptr())) };
}
