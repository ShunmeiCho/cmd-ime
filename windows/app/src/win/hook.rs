//! The hook thread. Every key of the desktop waits for the callback here, so it only takes a note and goes on.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, HOOKPROC, KBDLLHOOKSTRUCT, KillTimer, LLKHF_UP, MSG, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_APP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_TIMER, WM_XBUTTONDOWN,
};

use super::{ToWorker, Wake, desktop, files, micros};
use crate::keys::{Key, LEFT_CTRL, RIGHT_CTRL};
use crate::queue::{Queue, Seen};
use crate::worker::Input;

pub static QUEUE: Queue = Queue::new();
/// The keys the callback was called for.
static KEYS: AtomicU64 = AtomicU64::new(0);
static TIMES: Times = Times::new();
/// The event that wakes the worker, as a number; a callback gets nothing handed to it.
static WAKE: AtomicIsize = AtomicIsize::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static IS_INSTALLED: AtomicBool = AtomicBool::new(false);
static INSTALLED: AtomicU32 = AtomicU32::new(0);
/// It has been asked for a new hook and has not come to it. A thread that hangs would otherwise find many requests.
static IS_ASKED: AtomicBool = AtomicBool::new(false);
/// One bit for each Ctrl key that is down. Clicks matter only then.
static CTRL: AtomicU8 = AtomicU8::new(0);

const MOUSE: u32 = WM_APP;
const AGAIN: u32 = WM_APP + 1;

/// A callback that took longer may have cost the hook, whatever the limit of this machine is.
const SLOW: u64 = 200_000;

pub fn keys_seen() -> u64 {
    KEYS.load(Ordering::Relaxed)
}

/// How long the last thousand callbacks took, in microseconds.
struct Times {
    places: [AtomicU32; 1000],
    count: AtomicUsize,
}

impl Times {
    const fn new() -> Times {
        Times { places: [const { AtomicU32::new(0) }; 1000], count: AtomicUsize::new(0) }
    }

    fn note(&self, micros: u64) {
        let count = self.count.fetch_add(1, Ordering::Relaxed);
        self.places[count % self.places.len()].store(micros.min(u64::from(u32::MAX)) as u32, Ordering::Relaxed);
    }
}

/// For `winimectl status`.
pub fn status() -> String {
    let count = TIMES.count.load(Ordering::Relaxed).min(TIMES.places.len());
    let mut times: Vec<u32> = TIMES.places[..count].iter().map(|time| time.load(Ordering::Relaxed)).collect();
    times.sort_unstable();
    let at = |share: usize| times.get((count * share).div_ceil(100).saturating_sub(1)).copied().unwrap_or(0);
    format!(
        "hook: {}, {} times, {} keys seen; the last {count} callbacks took at most {} us, 99% of them at most {} us\n",
        if IS_INSTALLED.load(Ordering::Relaxed) { "installed" } else { "NOT INSTALLED" },
        INSTALLED.load(Ordering::Relaxed),
        keys_seen(),
        at(100),
        at(99),
    )
}

/// Asks for the keyboard hook to be installed again.
pub fn install_again() {
    if !IS_ASKED.swap(true, Ordering::Relaxed) {
        post(AGAIN);
    }
}

/// Keys may have gone by unseen, so what is known about Ctrl may be wrong.
pub fn look_at_ctrl() {
    let held = desktop::held();
    CTRL.store(held.into_iter().fold(0, |bits, code| bits | bit(code)), Ordering::Relaxed);
    post(MOUSE);
}

fn post(message: u32) {
    // SAFETY: the message carries nothing; a thread that is gone only makes this fail.
    let _ = unsafe { PostThreadMessageW(THREAD.load(Ordering::Relaxed), message, WPARAM(0), LPARAM(0)) };
}

fn bit(code: i64) -> u8 {
    match code {
        LEFT_CTRL => 1,
        RIGHT_CTRL => 2,
        _ => 0,
    }
}

fn note(seen: Seen, message_time: u32) {
    // The time the event carries counts in steps of up to 16 ms. An age that cannot be right counts as zero, and time
    // does not go back.
    static LAST: AtomicU64 = AtomicU64::new(0);
    // SAFETY: takes and returns numbers.
    let age = unsafe { GetTickCount() }.wrapping_sub(message_time);
    let age = if age > 60_000 { 0 } else { u64::from(age) * 1000 };
    let happened_at = micros().saturating_sub(age).max(LAST.load(Ordering::Relaxed));
    LAST.store(happened_at, Ordering::Relaxed);
    QUEUE.put(seen, happened_at);
    Wake(HANDLE(WAKE.load(Ordering::Relaxed) as *mut _)).up();
}

unsafe extern "system" fn on_key(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    let began = micros();
    if code == HC_ACTION as i32 {
        #[cfg(feature = "stall")]
        stall::now();
        // SAFETY: with this code the parameter points to the event for as long as the callback runs.
        let event = unsafe { &*(about.0 as *const KBDLLHOOKSTRUCT) };
        let key = Key::of(event.vkCode as u16);
        let is_down = !event.flags.contains(LLKHF_UP);
        note(Seen::Key { key, is_down }, event.time);
        KEYS.fetch_add(1, Ordering::Relaxed);
        if let Key::Modifier(code @ (LEFT_CTRL | RIGHT_CTRL)) = key {
            let before = CTRL.load(Ordering::Relaxed);
            let after = if is_down { before | bit(code) } else { before & !bit(code) };
            if after != before {
                CTRL.store(after, Ordering::Relaxed);
                post(MOUSE);
            }
        }
        let took = micros() - began;
        TIMES.note(took);
        if took > SLOW {
            install_again();
        }
    }
    // SAFETY: the parameters go on as they came.
    unsafe { CallNextHookEx(None, code, what, about) }
}

unsafe extern "system" fn on_pointer(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let seen = match what.0 as u32 {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => Some(Seen::Click),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(Seen::Scroll),
            _ => None,
        };
        // Its time does not matter: it only has to come before or after a key.
        if let Some(seen) = seen {
            // SAFETY: takes and returns numbers.
            note(seen, unsafe { GetTickCount() });
        }
    }
    // SAFETY: the parameters go on as they came.
    unsafe { CallNextHookEx(None, code, what, about) }
}

/// Starts the thread and says once whether the keyboard hook is in place, and again whenever that changes.
pub fn start(to_worker: ToWorker, tell: impl Fn(Option<String>) + Send + 'static) {
    WAKE.store(to_worker.wake.0.0 as isize, Ordering::Relaxed);
    let (ready, is_ready): (Sender<()>, _) = channel();
    std::thread::spawn(move || run(&to_worker, &tell, &ready));
    // Until then a message to the thread would be lost.
    let _ = is_ready.recv();
}

fn run(to_worker: &ToWorker, tell: &impl Fn(Option<String>), ready: &Sender<()>) {
    let mut message = MSG::default();
    // SAFETY: changes only this thread.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        // The thread has no queue for messages before it has asked for one.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
    }
    let (mut keyboard, mut mouse) = (None, None);
    let mut failures = 0;
    let mut install = |keyboard: &mut Option<HHOOK>| {
        remove(keyboard);
        match set(WH_KEYBOARD_LL, Some(on_key)) {
            Ok(hook) => {
                *keyboard = Some(hook);
                failures = 0;
                INSTALLED.fetch_add(1, Ordering::Relaxed);
                tell(None);
            }
            Err(error) => {
                // One second, two, four, and so on up to a minute.
                failures = (failures + 1).min(7);
                let wait = Duration::from_secs(1 << (failures - 1)).min(Duration::from_secs(60));
                // SAFETY: a timer of the thread, without a window and without a callback.
                unsafe { SetTimer(None, 0, wait.as_millis() as u32, None) };
                files::log(&format!(
                    "the keyboard hook could not be installed: {error}; next try in {} s",
                    wait.as_secs()
                ));
                tell(Some(format!("the keyboard hook could not be installed: {error}")));
            }
        }
        IS_INSTALLED.store(keyboard.is_some(), Ordering::Relaxed);
    };
    install(&mut keyboard);
    let _ = ready.send(());
    // SAFETY: message is valid for writes. The hooks are called while this waits.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            MOUSE if CTRL.load(Ordering::Relaxed) == 0 => remove(&mut mouse),
            MOUSE if mouse.is_none() => {
                mouse = set(WH_MOUSE_LL, Some(on_pointer))
                    .inspect_err(|error| {
                        files::log(&format!("the mouse hook could not be installed: {error}"));
                    })
                    .ok();
            }
            #[cfg(feature = "stall")]
            stall::LOSE => remove(&mut keyboard),
            AGAIN => {
                IS_ASKED.store(false, Ordering::Relaxed);
                files::log(&format!("the keyboard hook is installed again after {} keys", keys_seen()));
                install(&mut keyboard);
                to_worker.send(Input::Missed);
            }
            WM_TIMER => {
                // SAFETY: the number of the timer is the one the message came with.
                let _ = unsafe { KillTimer(None, message.wParam.0) };
                if keyboard.is_none() {
                    install(&mut keyboard);
                    to_worker.send(Input::Missed);
                }
            }
            _ => {}
        }
    }
}

fn set(
    kind: windows::Win32::UI::WindowsAndMessaging::WINDOWS_HOOK_ID,
    callback: HOOKPROC,
) -> windows::core::Result<HHOOK> {
    // SAFETY: the callback is a function of this program and stays where it is.
    unsafe {
        let module = GetModuleHandleW(None)?;
        SetWindowsHookExW(kind, callback, Some(HINSTANCE(module.0)), 0)
    }
}

fn remove(hook: &mut Option<HHOOK>) {
    if let Some(hook) = hook.take() {
        // SAFETY: the handle is used once. It fails when Windows has removed the hook already.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
}

#[cfg(feature = "stall")]
pub mod stall {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    /// The hook goes and nobody is told, which is what it looks like when Windows removes it.
    pub const LOSE: u32 = super::AGAIN + 1;

    static NEXT: AtomicU64 = AtomicU64::new(0);

    pub fn lose() {
        super::post(LOSE);
    }

    pub fn ask(milliseconds: u64) {
        NEXT.store(milliseconds, Ordering::Relaxed);
    }

    pub fn now() {
        let milliseconds = NEXT.swap(0, Ordering::Relaxed);
        if milliseconds > 0 {
            std::thread::sleep(Duration::from_millis(milliseconds));
        }
    }
}
