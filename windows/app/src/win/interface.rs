//! The interface thread: a hidden window that gets the notices of Windows, the tray icon, the indicator, the settings
//! file, the listing of input sources, and a watch over the hook.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    TokenIntegrityLevel,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_FOREGROUND,
    GetMessageTime, GetMessageW, MSG, PBT_APMRESUMEAUTOMATIC, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SW_SHOWNORMAL, SetTimer, TranslateMessage, WINDOW_EX_STYLE, WINEVENT_OUTOFCONTEXT, WM_APP,
    WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_INPUT, WM_POWERBROADCAST, WM_TIMER, WM_USER, WM_WTSSESSION_CHANGE,
    WNDCLASSW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::indicator::Indicator;
use super::profiles::{Profiles, tag_of};
use super::registry::Watch;
use super::tray::{self, Choice, Tray};
use super::{ToWorker, Wake, close, desktop, files, hook, pipe, wide, work};
use crate::plan::Plan;
use crate::sources::{self, Layout, Listing};
use crate::watchdog::Watchdog;
use crate::worker::{Input, Window};

const NEWS: u32 = WM_APP;
/// How often the layout is read for the tray, in milliseconds, and how many times that is a look at the settings file.
const LOOK: u32 = 250;
const LOOKS_PER_FILE: u64 = 8;
/// Where Windows keeps which input methods this user has.
const METHODS: &str = r"Software\Microsoft\CTF";
/// Listing the sources is worth a line in the log when it takes longer than this, and than ever before.
const LONG: Duration = Duration::from_millis(50);

/// What the other threads have for this one.
pub enum News {
    Show { window: Window, layout: Layout },
    Hide,
    Plan(Plan),
    ListSources,
}

#[derive(Clone)]
pub struct ToInterface {
    news: Sender<News>,
    window: Window,
}

impl ToInterface {
    pub fn send(&self, news: News) {
        let _ = self.news.send(news);
        // SAFETY: the message carries nothing.
        let _ = unsafe { PostMessageW(Some(desktop::handle(self.window)), NEWS, WPARAM(0), LPARAM(0)) };
    }
}

struct Interface {
    window: Window,
    to_worker: ToWorker,
    news: Receiver<News>,
    profiles: Result<Profiles, String>,
    /// Hears when an input source is added or removed.
    methods: Option<Watch>,
    /// The number of the look at which it last did.
    heard_at: u64,
    listing: Listing,
    longest_list: Duration,
    plan: Plan,
    hook_problems: Vec<String>,
    /// How many times the keyboard hook was installed, as far as it was told.
    hooks_told: u32,
    indicator: Indicator,
    tray: Tray,
    /// What the settings file held when it was last read.
    file: Option<Result<Vec<u8>, String>>,
    looks: u64,
    watchdog: Watchdog,
    front: Option<Window>,
    /// A window with more rights is in front. Its keys are not for this program.
    is_blind: bool,
    /// Windows tells this window when the session is locked and unlocked.
    hears_of_locks: bool,
    /// The message of a taskbar that has started anew.
    taskbar: u32,
}

thread_local! {
    static INTERFACE: RefCell<Option<Interface>> = const { RefCell::new(None) };
}

/// Does something with the state of this thread. Not while a menu is open or a box: those bring in more messages.
fn with(act: impl FnOnce(&mut Interface)) {
    INTERFACE.with(|interface| {
        if let Ok(mut interface) = interface.try_borrow_mut()
            && let Some(interface) = interface.as_mut()
        {
            act(interface);
        }
    });
}

pub fn run() -> windows::core::Result<()> {
    // SAFETY: class and window live as long as the program, and the callbacks are functions of it.
    let (module, window) = unsafe {
        let module = HINSTANCE(GetModuleHandleW(None)?.0);
        let name = w!("WinIME");
        let class =
            WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: module, lpszClassName: name, ..WNDCLASSW::default() };
        RegisterClassW(&class);
        // Never shown. A window for messages alone would not hear of the taskbar or of the machine waking up.
        let window =
            CreateWindowExW(WINDOW_EX_STYLE(0), name, name, WS_POPUP, 0, 0, 0, 0, None, None, Some(module), None)?;
        (module, window)
    };
    let (inputs, worker_inputs) = channel();
    let (news, interface_news) = channel();
    let to_worker = ToWorker { inputs, wake: Wake::new()? };
    let to_interface = ToInterface { news, window: Window(window.0 as isize) };
    if let Err(error) = files::write_first() {
        files::log(&format!("the settings of a first run could not be written: {error}"));
    }
    let interface = Interface {
        window: to_interface.window,
        to_worker: to_worker.clone(),
        news: interface_news,
        profiles: Profiles::open().map_err(|error| error.to_string()),
        methods: Watch::new(METHODS)
            .inspect_err(|error| files::log(&format!("a new input source may be noticed late: {error}")))
            .ok(),
        heard_at: 0,
        listing: Err("not asked yet".into()),
        longest_list: LONG,
        plan: Plan::default(),
        hook_problems: Vec::new(),
        hooks_told: 1,
        indicator: Indicator::new(module)?,
        tray: Tray::new(window),
        file: None,
        looks: 0,
        watchdog: Watchdog::default(),
        front: None,
        is_blind: false,
        hears_of_locks: false,
        // SAFETY: the name is a constant.
        taskbar: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
    };
    INTERFACE.set(Some(interface));
    work::start(worker_inputs, to_worker.wake, to_interface.clone())?;
    with(|interface| {
        interface.list();
        interface.read_file();
        interface.hear_of_locks();
    });
    let wake = to_worker.wake;
    pipe::start(to_worker);
    listen(window)?;
    hook::start(wake, module);
    with(|interface| interface.front_changed(desktop::front()));
    let mut message = MSG::default();
    // SAFETY: message is valid for writes.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    with(|interface| interface.tray.remove());
    Ok(())
}

/// Subscribes the window to everything it has to hear of.
fn listen(window: HWND) -> windows::core::Result<()> {
    // Keyboards, also while another program is in front. Only when a key moved is looked at, and not which.
    let keyboards = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
    // SAFETY: the callback is a function of this program; the structure says how large it is.
    unsafe {
        SetTimer(Some(window), 0, LOOK, None);
        for event in [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_DESKTOPSWITCH] {
            SetWinEventHook(event, event, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        }
        RegisterRawInputDevices(&[keyboards], size_of::<RAWINPUTDEVICE>() as u32)
    }
}

impl Interface {
    fn take_news(&mut self) {
        while let Ok(news) = self.news.try_recv() {
            match news {
                News::Show { window, layout } => {
                    if desktop::front() == Some(window) {
                        self.indicator.show(&sources::name_of(layout, &self.listing), window);
                    }
                }
                News::Hide => self.indicator.hide(),
                News::Plan(plan) => self.plan = plan,
                News::ListSources => self.list(),
            }
        }
        self.show_what_is_there();
    }

    fn list(&mut self) {
        let began = Instant::now();
        let listing = self.profiles.as_ref().map_err(Clone::clone).and_then(Profiles::list);
        let took = began.elapsed();
        if took > self.longest_list {
            self.longest_list = took;
            files::log(&format!("listing the input sources took {} ms", took.as_millis()));
        }
        if listing != self.listing {
            match &listing {
                Err(error) => files::log(&format!("the input sources could not be listed: {error}")),
                Ok(sources) => {
                    for source in sources.iter().filter(|source| source.is_enabled) {
                        let layout = source.layout.map_or("no layout".into(), sources::layout_text);
                        files::log(&format!("input source {} {layout} {}", source.id, source.name));
                    }
                }
            }
            self.listing = listing.clone();
            self.to_worker.send(Input::Sources(listing));
        }
    }

    fn read_file(&mut self) {
        // Without a file the settings in force stay: an editor may be about to replace it.
        let Some(file) = files::settings() else { return };
        if self.file.as_ref() != Some(&file) {
            self.file = Some(file.clone());
            self.to_worker.send(Input::File(file));
        }
    }

    fn look(&mut self) {
        self.looks += 1;
        // A notice may have been lost while something else was going on.
        self.take_news();
        let (at, front, then) = (running_for(), desktop::front(), running_for());
        if front != self.front {
            self.front_changed(front);
        }
        // When the clock went on meanwhile, nobody knows on which side of that the window was found.
        if at == then {
            self.watchdog.was_there(at, self.is_blind);
        }
        if self.methods.as_ref().is_some_and(Watch::has_changed) {
            self.heard_at = self.looks;
        }
        // Windows writes down a change before it lists it. How long that takes is not documented, so the sources are listed
        // at once, and again after a quarter of a second, a half, one, two, four, eight and sixteen.
        let since = self.looks - self.heard_at;
        if since <= 64 && (since == 0 || since.is_power_of_two()) {
            self.list();
        }
        if self.looks.is_multiple_of(LOOKS_PER_FILE) {
            self.read_file();
            if self.listing.is_err() {
                self.list();
            }
            self.hear_of_locks();
        }
        self.look_at_hooks();
        self.watch_over_the_hook();
        self.show_what_is_there();
        self.tray.keep();
    }

    /// Puts into words what the hook thread left in numbers.
    fn look_at_hooks(&mut self) {
        let problems = hook::problems();
        for problem in problems.iter().filter(|problem| !self.hook_problems.contains(problem)) {
            files::log(problem);
        }
        self.hook_problems = problems;
        let installed = hook::installed();
        if installed > self.hooks_told {
            self.hooks_told = installed;
            let before = if hook::was_gone() { "Windows had removed it" } else { "it was still there" };
            files::log(&format!("the keyboard hook is installed again after {} keys; {before}", hook::keys_seen()));
        }
    }

    /// Compares what the hook saw with what came.
    fn watch_over_the_hook(&mut self) {
        // A hook that could not be installed is tried again by its own thread.
        let is_lost = hook::is_installed() && self.watchdog.look(running_for(), hook::last_seen());
        if is_lost && hook::install_again() {
            files::log("the hook has missed keys for a second");
        }
    }

    /// The tray icon always says what the window in front has. The indicator does while it is to be seen.
    fn show_what_is_there(&mut self) {
        let front = desktop::front();
        let layout = front.and_then(desktop::layout_in);
        let name = layout.map(|layout| sources::name_of(layout, &self.listing));
        self.indicator.follow(front, name.as_deref());
        let badge = sources::badge(&layout.map(|layout| tag_of(layout as u16)).unwrap_or_default());
        let mut text = name.unwrap_or("WinIME".into());
        if !self.problems().is_empty() {
            text += "\nSomething is off: click for the reason";
        }
        self.tray.show(badge, text);
    }

    fn problems(&self) -> Vec<String> {
        self.hook_problems.iter().chain(&self.plan.problems).cloned().collect()
    }

    /// What the menu tells: what each key does, and everything that is off.
    fn lines(&self) -> Vec<String> {
        let working = self.plan.slots.iter().filter_map(|slot| Some((slot, slot.target.as_ref().ok()?)));
        let keys = working.filter(|(slot, _)| !slot.keys.is_empty());
        let keys = keys.map(|(slot, target)| format!("{}: {}", slot.key_text(), target.name));
        keys.chain(self.problems()).collect()
    }

    /// A window has come to the front, and may have left again by now: every one of them ends what was begun for the one
    /// before.
    fn front_changed(&mut self, front: Option<Window>) {
        self.front = front;
        let was_blind = std::mem::replace(&mut self.is_blind, front.is_some_and(has_more_rights));
        self.to_worker.send(Input::Front(front));
        // What goes up and down in a window with more rights is not seen here, neither the release of a key from before it
        // came nor the press of one that is still down when it leaves.
        if was_blind || self.is_blind {
            hook::missed();
        }
        // Whoever has just added an input source did it in another window.
        self.list();
        self.show_what_is_there();
    }

    /// Right after somebody has signed in the service behind this may not be there yet.
    fn hear_of_locks(&mut self) {
        if !self.hears_of_locks {
            let window = desktop::handle(self.window);
            // SAFETY: the window lives as long as the program.
            self.hears_of_locks = unsafe { WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) }.is_ok();
        }
    }
}

/// The milliseconds that Windows is running.
fn running_for() -> u64 {
    // SAFETY: takes nothing and returns a number.
    unsafe { GetTickCount64() }
}

/// The same for something that says when it happened with the lower half of that number.
fn running_at(time: u32) -> u64 {
    let now = running_for();
    now.saturating_sub((now as u32).wrapping_sub(time).into())
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, window: HWND, _: i32, _: i32, _: u32, time: u32) {
    if event == EVENT_SYSTEM_DESKTOPSWITCH {
        // The screen that asks for more rights comes or goes. Keys let go there are not seen here.
        hook::missed();
    } else {
        with(|interface| {
            interface.front_changed(Some(Window(window.0 as isize)));
            interface.watchdog.came(running_at(time), interface.is_blind);
        });
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, what: WPARAM, about: LPARAM) -> LRESULT {
    match message {
        NEWS => with(Interface::take_news),
        WM_TIMER => with(Interface::look),
        WM_INPUT => {
            // SAFETY: takes nothing and returns a number.
            let at = running_at(unsafe { GetMessageTime() } as u32);
            with(|interface| interface.watchdog.key(at));
            // SAFETY: the parameters go on as they came. Windows frees the event there.
            return unsafe { DefWindowProcW(window, message, what, about) };
        }
        WM_WTSSESSION_CHANGE => {
            hook::missed();
            with(Interface::list);
        }
        WM_POWERBROADCAST if what.0 as u32 == PBT_APMRESUMEAUTOMATIC => {
            hook::missed();
            with(Interface::list);
        }
        // A click, the Enter key and the key for menus.
        tray::CLICKED if [WM_CONTEXTMENU, WM_USER, WM_USER + 1].contains(&(about.0 as u32 & 0xffff)) => {
            open_menu(window)
        }
        // SAFETY: both only end the loop of this thread.
        WM_CLOSE | WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => {
            let mut is_taskbar = false;
            with(|interface| {
                is_taskbar = message == interface.taskbar && message != 0;
                if is_taskbar {
                    interface.tray.add();
                }
            });
            if !is_taskbar {
                // SAFETY: the parameters go on as they came.
                return unsafe { DefWindowProcW(window, message, what, about) };
            }
        }
    }
    LRESULT(0)
}

fn open_menu(window: HWND) {
    let mut lines = Vec::new();
    with(|interface| lines = interface.lines());
    match tray::menu(window, &lines) {
        Some(Choice::Settings) => {
            let path = files::settings_path().map(|path| wide(&path.to_string_lossy()));
            if let Some(path) = path {
                // SAFETY: the path outlives the call.
                unsafe { ShellExecuteW(Some(window), w!("open"), PCWSTR(path.as_ptr()), None, None, SW_SHOWNORMAL) };
            }
        }
        // SAFETY: ends the loop of this thread.
        Some(Choice::Quit) => unsafe { PostQuitMessage(0) },
        None => {}
    }
}

/// Whether a window runs above this program, which then gets none of its keys. One that cannot be asked counts as well, but
/// not one that is gone by now.
fn has_more_rights(window: Window) -> bool {
    let (_, process) = desktop::owner_of(desktop::handle(window));
    if process == 0 {
        return false;
    }
    // SAFETY: the handles are closed after use; the one of this process needs no closing.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else { return true };
        let theirs = rights_of(handle);
        close(handle);
        theirs.is_none_or(|theirs| rights_of(GetCurrentProcess()).is_some_and(|own| theirs > own))
    }
}

/// The integrity level of a process.
unsafe fn rights_of(process: HANDLE) -> Option<u32> {
    let mut token = HANDLE::default();
    let mut buffer = [0u64; 16];
    let (mut length, size) = (0, size_of_val(&buffer) as u32);
    // SAFETY: the buffer is aligned for the label and large enough for it and its SID, to which the label points.
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let read = GetTokenInformation(token, TokenIntegrityLevel, Some(buffer.as_mut_ptr().cast()), size, &mut length);
        close(token);
        read.ok()?;
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let count = *GetSidSubAuthorityCount(label.Label.Sid);
        Some(*GetSidSubAuthority(label.Label.Sid, u32::from(count).checked_sub(1)?))
    }
}
