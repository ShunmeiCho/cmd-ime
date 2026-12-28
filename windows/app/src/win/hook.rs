//! The hook thread. Every key of the desktop waits for the callback here, so it only takes a note and goes on. Nothing on
//! this thread allocates, writes or calls the core, or waits for another thread: what it has to say it leaves in
//! numbers, and the interface thread puts them into words.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::SystemInformation::{GetTickCount, GetTickCount64};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, HOOKPROC, KBDLLHOOKSTRUCT, KillTimer, LLKHF_INJECTED, LLKHF_UP, MSG,
    MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WINDOWS_HOOK_ID, WM_APP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_TIMER, WM_XBUTTONDOWN,
};

use super::{Wake, desktop, micros};
use crate::keys::{Key, LEFT_CTRL, RIGHT_CTRL};
use crate::queue::{Pace, Queue, Seen};
use crate::unseen::{Spoilt, Told, Unseen};

pub static QUEUE: Queue = Queue::new();
static PACE: Pace = Pace::new();
/// The keys the callback was called for.
static KEYS: AtomicU64 = AtomicU64::new(0);
static SEEN_AT: AtomicU64 = AtomicU64::new(0);
static TIMES: Times = Times::new();
/// The event that wakes the worker, as a number; a callback gets nothing handed to it.
static WAKE: AtomicIsize = AtomicIsize::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static INSTALLED: AtomicU32 = AtomicU32::new(0);
/// Whether the hook before this one was gone when it was to be removed.
static WAS_GONE: AtomicBool = AtomicBool::new(false);
/// Why a hook could not be installed, by the number of Windows; zero when it could.
static KEYBOARD_ERROR: AtomicI32 = AtomicI32::new(0);
static MOUSE_ERROR: AtomicI32 = AtomicI32::new(0);
/// It has been asked for a new hook and has not come to it. A thread that hangs would otherwise find many requests.
static IS_ASKED: AtomicBool = AtomicBool::new(false);
/// Whether a Ctrl key went down and is held, so that a tap may have begun. Clicks matter only then. That keys may have gone by
/// unseen since stands in the same number, until a Ctrl key goes down or up again: read apart, the two could contradict each other.
static CTRL: AtomicU8 = AtomicU8::new(UP);
const UP: u8 = 0;
const DOWN: u8 = 1;
const MISSED: u8 = 2;
/// How often the time of the last input was looked at, and how often a Ctrl key came up after input that no hook was told of.
static LOOKS: AtomicU64 = AtomicU64::new(0);
static NOT_TOLD: AtomicU64 = AtomicU64::new(0);
/// How often one came up that would have ended a tap, had a hand and a program not had one half of it each.
static HALVED: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Only this thread is told of input, and only this one looks.
    static UNSEEN: Cell<Unseen> = const { Cell::new(Unseen::new()) };
}

const FOLLOW_CTRL: u32 = WM_APP;
const AGAIN: u32 = WM_APP + 1;
#[cfg(feature = "stall")]
const TAKE_AWAY: u32 = WM_APP + 2;

/// How often this thread runs at the least while a Ctrl key is down, and looks for input that no hook was told of, in
/// milliseconds. Windows takes nothing shorter, and as it is set up it comes about every 16.
const BEAT: u32 = 10;

/// When the callback was last called, or the hook installed, in the milliseconds that Windows is running.
pub fn last_seen() -> u64 {
    SEEN_AT.load(Ordering::Relaxed)
}

pub fn keys_seen() -> u64 {
    KEYS.load(Ordering::Relaxed)
}

pub fn is_installed() -> bool {
    installed() > 0 && KEYBOARD_ERROR.load(Ordering::Relaxed) == 0
}

/// How many times.
pub fn installed() -> u32 {
    INSTALLED.load(Ordering::Acquire)
}

pub fn was_gone() -> bool {
    WAS_GONE.load(Ordering::Relaxed)
}

/// What does not work, one sentence each.
pub fn problems() -> Vec<String> {
    let hooks = [
        (&KEYBOARD_ERROR, "the keyboard hook could not be installed, and no key does anything"),
        (
            &MOUSE_ERROR,
            "the mouse hook could not be installed, and no tap counts, because it could be Ctrl and a click",
        ),
    ];
    let problem = |(error, what): (&AtomicI32, &str)| {
        let error = windows::core::HRESULT(error.load(Ordering::Relaxed));
        error.is_err().then(|| format!("{what}: {}", error.message()))
    };
    hooks.into_iter().filter_map(problem).collect()
}

fn seen_now() {
    // SAFETY: takes nothing and returns a number.
    SEEN_AT.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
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
        let count = self.count.load(Ordering::Relaxed);
        self.places[count % self.places.len()].store(micros.min(u64::from(u32::MAX)) as u32, Ordering::Relaxed);
        self.count.store(count + 1, Ordering::Release);
    }

    /// From the oldest to the newest, each with its number since the start.
    fn all(&self) -> Vec<(usize, u32)> {
        let count = self.count.load(Ordering::Acquire);
        let time = |number: usize| self.places[number % self.places.len()].load(Ordering::Relaxed);
        (count.saturating_sub(self.places.len())..count).map(|number| (number + 1, time(number))).collect()
    }
}

/// For `winimectl times`.
pub fn times() -> String {
    TIMES.all().into_iter().map(|(number, time)| format!("{number} {time}\n")).collect()
}

/// For `winimectl status`.
pub fn status() -> String {
    let mut times: Vec<u32> = TIMES.all().into_iter().map(|(_, time)| time).collect();
    times.sort_unstable();
    let count = times.len();
    let at = |share: usize| times.get((count * share).div_ceil(100).saturating_sub(1)).copied().unwrap_or(0);
    let off: String = problems().into_iter().map(|problem| format!("off: {problem}\n")).collect();
    format!(
        "{off}hook: {}, {} times, {} keys seen; the last {count} callbacks took at most {} us, 99% of them at most {} us\n\
         keys that another program keeps: {} looks while Ctrl was down, {} times Ctrl did not count because of one\n\
         Ctrl pressed by hand and let go of by a program, or the other way round: {} times it did not count because of that\n",
        if is_installed() { "installed" } else { "NOT INSTALLED" },
        installed(),
        keys_seen(),
        at(100),
        at(99),
        LOOKS.load(Ordering::Relaxed),
        NOT_TOLD.load(Ordering::Relaxed),
        HALVED.load(Ordering::Relaxed),
    )
}

/// Asks for the keyboard hook to be installed again. False when that has been asked for already.
pub fn install_again() -> bool {
    let is_new = !IS_ASKED.swap(true, Ordering::Relaxed);
    if is_new {
        post(AGAIN);
    }
    is_new
}

/// Keys may have gone by unseen. No tap that has begun counts any more, so there is nothing to look out for until Ctrl
/// is pressed again. In this order: the other way round, a press between the two would count, and a click after it would
/// go by unseen.
pub fn missed() {
    CTRL.swap(MISSED, Ordering::AcqRel);
    QUEUE.miss();
    wake();
    post(FOLLOW_CTRL);
}

/// Wherever this thread comes to run. After a long pause with Ctrl down nobody knows what else was pressed.
fn runs() {
    if PACE.runs(micros()) && CTRL.load(Ordering::Relaxed) == DOWN {
        missed();
    }
}

fn wake() {
    Wake(HANDLE(WAKE.load(Ordering::Relaxed) as *mut _)).up();
}

fn post(message: u32) {
    // SAFETY: the message carries nothing; a thread that is gone only makes this fail.
    let _ = unsafe { PostThreadMessageW(THREAD.load(Ordering::Relaxed), message, WPARAM(0), LPARAM(0)) };
}

/// What it does with this calls nothing of Windows, so no other callback can come in between.
fn with_unseen<T>(what: impl FnOnce(&mut Unseen) -> T) -> T {
    let mut unseen = UNSEEN.get();
    let answer = what(&mut unseen);
    UNSEEN.set(unseen);
    answer
}

/// When the last input came, by the clock that the events carry. None when Windows does not say.
fn last_input() -> Option<u32> {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: it is valid for writes and says how large it is.
    unsafe { GetLastInputInfo(&mut last) }.as_bool().then_some(last.dwTime)
}

/// When an event happened, from the time it carries, in microseconds.
fn happened_at(message_time: u32) -> u64 {
    // The time the event carries counts in steps of up to 16 ms. An age that cannot be right counts as zero, and time
    // does not go back.
    static LAST: AtomicU64 = AtomicU64::new(0);
    // SAFETY: takes and returns numbers.
    let age = unsafe { GetTickCount() }.wrapping_sub(message_time);
    let age = if age > 60_000 { 0 } else { u64::from(age) * 1000 };
    let happened_at = micros().saturating_sub(age).max(LAST.load(Ordering::Relaxed));
    LAST.store(happened_at, Ordering::Relaxed);
    happened_at
}

unsafe extern "system" fn on_key(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    let began = micros();
    let is_key = code == HC_ACTION as i32;
    runs();
    if is_key {
        // SAFETY: with this code the parameter points to the event for as long as the callback runs.
        let event = unsafe { &*(about.0 as *const KBDLLHOOKSTRUCT) };
        #[cfg(feature = "stall")]
        stall::sleep();
        let (key, is_down) = (Key::of(event.vkCode as u16), !event.flags.contains(LLKHF_UP));
        let before = desktop::held();
        let happened_at = happened_at(event.time);
        let ctrl = CTRL.load(Ordering::Acquire);
        let (is_followed, has_missed) = (ctrl == DOWN, ctrl == MISSED);
        // Also set for what a program with fewer rights sent.
        let is_sent = event.flags.contains(LLKHF_INJECTED);
        let time = event.time;
        let told = Told { key, is_down, before, time, happened_at, is_followed, has_missed, is_sent };
        if let Some(spoilt) = with_unseen(|unseen| unseen.key(&QUEUE, told)) {
            let count = match spoilt {
                Spoilt::Unseen => &NOT_TOLD,
                Spoilt::Halved => &HALVED,
            };
            count.fetch_add(1, Ordering::Relaxed);
        }
        wake();
        KEYS.fetch_add(1, Ordering::Relaxed);
        seen_now();
        if let Key::Modifier(LEFT_CTRL | RIGHT_CTRL) = key {
            let has_ctrl = before.after(key, is_down).has_ctrl();
            if (CTRL.swap(if has_ctrl { DOWN } else { UP }, Ordering::AcqRel) == DOWN) != has_ctrl {
                post(FOLLOW_CTRL);
            }
        }
    }
    // SAFETY: the parameters go on as they came.
    let answer = unsafe { CallNextHookEx(None, code, what, about) };
    if is_key {
        // With the hooks of other programs behind this one: Windows counts them too.
        TIMES.note(micros() - began);
        if PACE.runs(micros()) {
            // So long a callback may have cost keys, and the hook itself, whatever the limit of this machine is.
            missed();
            install_again();
        }
    }
    answer
}

unsafe extern "system" fn on_pointer(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    runs();
    if code == HC_ACTION as i32 {
        // SAFETY: with this code the parameter points to the event for as long as the callback runs.
        let event = unsafe { &*(about.0 as *const MSLLHOOKSTRUCT) };
        let seen = match what.0 as u32 {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => Some(Seen::Click),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(Seen::Scroll),
            _ => None,
        };
        with_unseen(|unseen| unseen.pointer(event.time, seen.is_none()));
        // Its time does not matter: it only has to come before or after a key.
        if let Some(seen) = seen {
            // SAFETY: takes and returns numbers.
            QUEUE.put(seen, happened_at(unsafe { GetTickCount() }));
            wake();
        }
    }
    // SAFETY: the parameters go on as they came.
    unsafe { CallNextHookEx(None, code, what, about) }
}

/// Starts the thread, which installs the keyboard hook.
pub fn start(worker: Wake, module: HINSTANCE) {
    WAKE.store(worker.0.0 as isize, Ordering::Relaxed);
    let module = module.0 as isize;
    std::thread::spawn(move || run(HINSTANCE(module as *mut _)));
    // Until then a message to the thread would be lost.
    while THREAD.load(Ordering::Relaxed) == 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The hooks, which belong to the thread that installs them.
struct Hooks {
    module: HINSTANCE,
    keyboard: Option<HHOOK>,
    mouse: Option<HHOOK>,
    /// The timer that makes this thread run while Ctrl is down.
    beat: Option<usize>,
    failures: u32,
}

fn run(module: HINSTANCE) {
    let mut message = MSG::default();
    // SAFETY: changes only this thread.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        // The thread has no queue for messages before it has asked for one.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
    }
    let mut hooks = Hooks { module, keyboard: None, mouse: None, beat: None, failures: 0 };
    hooks.install();
    // SAFETY: message is valid for writes. The hooks are called while this waits.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        runs();
        match message.message {
            FOLLOW_CTRL => hooks.follow_ctrl(),
            AGAIN => {
                IS_ASKED.store(false, Ordering::Relaxed);
                #[cfg(feature = "stall")]
                if stall::is_on() {
                    continue;
                }
                WAS_GONE.store(!remove(&mut hooks.keyboard), Ordering::Relaxed);
                hooks.install();
            }
            // The program goes on as if it still had the hook, as it does when Windows takes it away.
            #[cfg(feature = "stall")]
            TAKE_AWAY => _ = remove(&mut hooks.keyboard.clone()),
            WM_TIMER if hooks.beat == Some(message.wParam.0) => {
                if with_unseen(|unseen| unseen.is_wanted(micros())) {
                    LOOKS.fetch_add(1, Ordering::Relaxed);
                    if let Some(time) = last_input() {
                        with_unseen(|unseen| unseen.look(time));
                    }
                }
            }
            WM_TIMER => {
                // SAFETY: the number of the timer is the one the message came with.
                let _ = unsafe { KillTimer(None, message.wParam.0) };
                if hooks.keyboard.is_none() {
                    hooks.install();
                }
            }
            _ => {}
        }
    }
}

impl Hooks {
    fn install(&mut self) {
        match self.set(WH_KEYBOARD_LL, Some(on_key)) {
            Ok(hook) => {
                self.keyboard = Some(hook);
                self.failures = 0;
                seen_now();
                KEYBOARD_ERROR.store(0, Ordering::Relaxed);
                INSTALLED.fetch_add(1, Ordering::Release);
                // Keys that are down already were pressed unseen.
                missed();
            }
            Err(error) => {
                KEYBOARD_ERROR.store(error.code().0, Ordering::Relaxed);
                // One second, two, four, and so on up to a minute.
                let wait = Duration::from_secs(1 << self.failures.min(6)).min(Duration::from_secs(60));
                self.failures += 1;
                // SAFETY: a timer of the thread, without a window and without a callback.
                unsafe { SetTimer(None, 0, wait.as_millis() as u32, None) };
            }
        }
    }

    /// Clicks are only looked at while Ctrl is down, and so are pauses of this thread and input that no hook was told of.
    fn follow_ctrl(&mut self) {
        // Nothing says that a hook from an earlier press is still there.
        remove(&mut self.mouse);
        if CTRL.load(Ordering::Relaxed) != DOWN {
            with_unseen(Unseen::end);
            // SAFETY: a timer of this thread.
            self.beat.take().map(|beat| unsafe { KillTimer(None, beat) });
            return;
        }
        if self.beat.is_none() {
            // SAFETY: a timer of the thread, without a window and without a callback.
            let beat = unsafe { SetTimer(None, 0, BEAT, None) };
            self.beat = (beat != 0).then_some(beat);
        }
        let hook = self.set(WH_MOUSE_LL, Some(on_pointer));
        MOUSE_ERROR.store(hook.as_ref().err().map_or(0, |error| error.code().0), Ordering::Relaxed);
        if hook.is_err() {
            // A click would go by unseen, so this is no tap.
            missed();
        }
        self.mouse = hook.ok();
        // From here on every movement of the mouse is told, or it would look like a key.
        with_unseen(Unseen::begin);
    }

    fn set(&self, kind: WINDOWS_HOOK_ID, callback: HOOKPROC) -> windows::core::Result<HHOOK> {
        // SAFETY: the callback is a function of this program and stays where it is.
        unsafe { SetWindowsHookExW(kind, callback, Some(self.module), 0) }
    }
}

/// False when Windows has removed it already.
fn remove(hook: &mut Option<HHOOK>) -> bool {
    // SAFETY: the handle is used once.
    hook.take().is_none_or(|hook| unsafe { UnhookWindowsHookEx(hook) }.is_ok())
}

#[cfg(feature = "stall")]
pub mod stall {
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
    use std::time::Duration;

    static LEFT: AtomicU32 = AtomicU32::new(0);
    static MILLISECONDS: AtomicU64 = AtomicU64::new(0);

    /// The next so many callbacks take so long. Until they are through no hook is installed again, so that it can be seen
    /// what Windows has done to this one.
    pub fn begin(callbacks: u32, milliseconds: u64) {
        MILLISECONDS.store(milliseconds, Ordering::Relaxed);
        LEFT.store(callbacks, Ordering::Relaxed);
    }

    /// What Windows does to a hook that it removes: it is gone, and nobody is told.
    pub fn take_away() {
        super::post(super::TAKE_AWAY);
    }

    pub fn is_on() -> bool {
        LEFT.load(Ordering::Relaxed) > 0
    }

    pub fn sleep() {
        let left = LEFT.load(Ordering::Relaxed);
        if left > 0 && LEFT.compare_exchange(left, left - 1, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            std::thread::sleep(Duration::from_millis(MILLISECONDS.load(Ordering::Relaxed)));
        }
    }
}
