//! The C interface to cmdime-core. include/cmdime.h is its description for the caller.
//!
//! Two ways in. cmdime_call takes a function name and JSON, for everything that is not a key press.
//! The arbiter functions take plain structs, because they run for every key. Nothing here unwinds into
//! the caller, and an arbiter is named by a number that is looked up, so a stale one is refused
//! instead of read.

use cmdime_core::auto_space::{Before, Direction, Phase};
use cmdime_core::gesture::{Arbiter, EventKind, Fate, Fired, KeyEvent, Verdict};
use cmdime_core::json::Json;
use cmdime_core::model::Binding;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Bytes borrowed from the caller for the length of one call. A null pointer is no bytes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CmdimeBytes {
    pub data: *const u8,
    pub count: usize,
}

/// Bytes the caller owns now and gives back with cmdime_free.
#[repr(C)]
pub struct CmdimeBuffer {
    pub data: *mut u8,
    pub count: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CmdimeKeyEvent {
    pub key_code: i64,
    pub flags: u64,
    pub happened_at: f64,
    pub arrived_at: f64,
    /// The one character the key types as a Unicode scalar, 0 for none.
    pub typed: u32,
    /// 0 key down, 1 key up, 2 modifiers changed.
    pub kind: u8,
    pub is_repeat: bool,
    pub is_own: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct CmdimeFired {
    pub epoch: u64,
    /// When the trigger was pressed. A tap that waited for a second one was made before this event.
    pub pressed_at: f64,
    /// The binding's place in the list given to cmdime_arbiter_set_bindings.
    pub binding: u32,
    pub has_epoch: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CmdimeVerdict {
    pub fired: [CmdimeFired; 2],
    /// When to call cmdime_arbiter_wait_over; not a number when nothing waits.
    pub deadline: f64,
    /// When a trigger was pressed just now that switches, or may once its wait is over; not a number
    /// when none was.
    pub pressed_at: f64,
    pub fired_count: u8,
    /// 0 pass, 1 swallow, 2 swallow and post a space and the key again.
    pub fate: u8,
    /// -1 no change, 0 turned off, 1 turned on.
    pub caps_lock: i8,
}

// The header repeats these layouts; it checks the same numbers.
const _: () = assert!(size_of::<CmdimeKeyEvent>() == 40 && size_of::<CmdimeFired>() == 24 && size_of::<CmdimeVerdict>() == 72);

const PASS: CmdimeVerdict = CmdimeVerdict {
    fired: [CmdimeFired { epoch: 0, pressed_at: 0.0, binding: 0, has_epoch: false }; 2],
    deadline: f64::NAN,
    pressed_at: f64::NAN,
    fired_count: 0,
    fate: 0,
    caps_lock: -1,
};

static ARBITERS: Mutex<Registry> = Mutex::new(Registry { last: 0, live: BTreeMap::new() });

struct Registry {
    last: u64,
    live: BTreeMap<u64, Arc<Mutex<Arbiter>>>,
}

/// A panic under the lock leaves the state readable: the arbiter holds no invariant between fields
/// that a missed gesture could break for good.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs work on a live arbiter. A stale number, or a panic, gives the fallback.
fn with<T>(arbiter: u64, fallback: T, work: impl FnOnce(&mut Arbiter) -> T) -> T {
    catch_unwind(AssertUnwindSafe(|| {
        let found = locked(&ARBITERS).live.get(&arbiter).cloned();
        found.map(|arbiter| work(&mut locked(&arbiter)))
    }))
    .ok()
    .flatten()
    .unwrap_or(fallback)
}

/// # Safety
/// The pointer is null, or count bytes from it are readable until the call returns.
unsafe fn bytes<'a>(input: CmdimeBytes) -> Option<&'a [u8]> {
    if input.data.is_null() {
        return None;
    }
    // SAFETY: the caller promises that count bytes are readable.
    Some(unsafe { std::slice::from_raw_parts(input.data, input.count) })
}

fn give(text: String) -> CmdimeBuffer {
    let bytes = text.into_bytes().into_boxed_slice();
    let count = bytes.len();
    CmdimeBuffer { data: Box::into_raw(bytes).cast::<u8>(), count }
}

/// Calls a core function by name. The answer is JSON with either ok or error in it.
///
/// # Safety
/// Each argument is null or readable for its count. The answer goes back through cmdime_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cmdime_call(name: CmdimeBytes, input: CmdimeBytes, file: CmdimeBytes) -> CmdimeBuffer {
    // SAFETY: passed on from the caller.
    let (name, input, file) = unsafe { (bytes(name), bytes(input), bytes(file)) };
    let answer = catch_unwind(|| {
        let name = std::str::from_utf8(name.unwrap_or_default()).unwrap_or("");
        match serde_json::from_slice(input.unwrap_or(b"{}")) {
            Ok(input) => cmdime_core::api::call(name, &input, file),
            Err(error) => serde_json::json!({ "error": "unreadableInput", "about": error.to_string() }),
        }
        .to_string()
    });
    give(answer.unwrap_or_else(|_| r#"{"error":"crashed","about":null}"#.to_owned()))
}

/// What the library was built from. Every program that links the library has it too, and
/// script/check_linked_core.sh looks for it there.
static BUILD: &str = match option_env!("CMDIME_CORE_BUILD") {
    Some(build) => build,
    None => "cmdime-core-build:unmarked;",
};

/// Names the build. The bytes are there for as long as the program runs.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_core_build() -> CmdimeBytes {
    CmdimeBytes { data: BUILD.as_ptr(), count: BUILD.len() }
}

/// Takes back an answer.
///
/// # Safety
/// The buffer came from cmdime_call and was not given back before. An empty one is ignored.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cmdime_free(buffer: CmdimeBuffer) {
    if !buffer.data.is_null() {
        // SAFETY: give made it from a boxed slice of this length.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(buffer.data, buffer.count)) });
    }
}

/// A new arbiter with no bindings.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_new() -> u64 {
    let mut registry = locked(&ARBITERS);
    registry.last += 1;
    let number = registry.last;
    registry.live.insert(number, Arc::new(Mutex::new(Arbiter::default())));
    number
}

#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_free(arbiter: u64) {
    locked(&ARBITERS).live.remove(&arbiter);
}

/// Takes the bindings as a JSON list. False when it does not read; the old ones stay then.
///
/// # Safety
/// The bytes are null or readable for their count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cmdime_arbiter_set_bindings(arbiter: u64, bindings: CmdimeBytes, starts_epoch: bool) -> bool {
    // SAFETY: passed on from the caller.
    let input = unsafe { bytes(bindings) }.unwrap_or(b"[]");
    let read = catch_unwind(|| Vec::<Binding>::read(&serde_json::from_slice(input).ok()?).ok());
    let Ok(Some(bindings)) = read else { return false };
    with(arbiter, false, |a| {
        a.set_bindings(bindings, starts_epoch);
        true
    })
}

fn answer(arbiter: &Arbiter, verdict: Verdict) -> CmdimeVerdict {
    let mut result = PASS;
    for (slot, fired) in result.fired.iter_mut().zip(verdict.fired()) {
        *slot = CmdimeFired {
            epoch: fired.epoch.unwrap_or(0),
            pressed_at: fired.pressed_at,
            binding: u32::try_from(fired.binding).unwrap_or(u32::MAX),
            has_epoch: fired.epoch.is_some(),
        };
        result.fired_count += 1;
    }
    result.deadline = arbiter.deadline().unwrap_or(f64::NAN);
    result.pressed_at = verdict.pressed_at.unwrap_or(f64::NAN);
    result.fate = match verdict.fate {
        Fate::Pass => 0,
        Fate::Swallow => 1,
        Fate::SpaceFirst => 2,
    };
    result.caps_lock = verdict.caps_lock.map_or(-1, i8::from);
    result
}

/// The epoch a trigger pressed now belongs to.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_epoch(arbiter: u64) -> u64 {
    with(arbiter, 0, |a| a.epoch())
}

/// Decides about one event. Carry out what fired first, then let the event go its way.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_handle(arbiter: u64, event: CmdimeKeyEvent) -> CmdimeVerdict {
    let kind = match event.kind {
        0 => EventKind::KeyDown,
        1 => EventKind::KeyUp,
        2 => EventKind::FlagsChanged,
        _ => return PASS,
    };
    with(arbiter, PASS, |a| {
        let verdict = a.handle(&KeyEvent {
            kind,
            key_code: event.key_code,
            flags: event.flags,
            is_repeat: event.is_repeat,
            is_own: event.is_own,
            typed: char::from_u32(event.typed).filter(|c| *c != '\0'),
            happened_at: event.happened_at,
            arrived_at: event.arrived_at,
        });
        answer(a, verdict)
    })
}

/// The timer for the last verdict's deadline went off at this time. The answer has a deadline again
/// when the wait goes on.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_wait_over(arbiter: u64, now: f64) -> CmdimeVerdict {
    with(arbiter, PASS, |a| {
        let fired: Option<Fired> = a.wait_over(now);
        answer(a, Verdict { fired: [fired, None], ..Verdict::default() })
    })
}

/// Whether the next key's character matters. The caller reads it from the event only then.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_wants_text(arbiter: u64) -> bool {
    with(arbiter, false, |a| a.auto_space.phase != Phase::Idle)
}

/// Until when a click or a scroll would cancel something, as things stand at this time: 0 when there is
/// nothing to cancel, and endless for a tap that waits or a space to come.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_watches_pointer_until(arbiter: u64, now: f64) -> f64 {
    with(arbiter, 0.0, |a| a.watches_pointer_until(now).unwrap_or(0.0))
}

/// A mouse button went down, or with is_click false the user scrolled.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_pointer_used(arbiter: u64, is_click: bool) -> CmdimeVerdict {
    with(arbiter, PASS, |a| {
        a.pointer_used(is_click);
        answer(a, Verdict::default())
    })
}

/// Drops a tap that waits for a second one when it was made in a launcher panel that has closed since:
/// seen last without the panel at opened_after, and last with it at closed_after.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_drop_waiting_tap(arbiter: u64, opened_after: f64, closed_after: f64) -> CmdimeVerdict {
    with(arbiter, PASS, |a| {
        a.drop_waiting_tap(opened_after, closed_after);
        answer(a, Verdict::default())
    })
}

/// The settings window records a shortcut, or stopped.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_set_capturing(arbiter: u64, is_capturing: bool) {
    with(arbiter, (), |a| a.set_capturing(is_capturing));
}

/// Events may have gone by unseen: the listener was stopped, the tap was off, the machine slept or the
/// screen was locked.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_interrupted(arbiter: u64) {
    with(arbiter, (), Arbiter::interrupted);
}

#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_seed_caps_lock(arbiter: u64, is_on: bool) {
    with(arbiter, (), |a| a.seed_caps_lock(is_on));
}

/// A trigger switch crossed into Latin (0) or into Chinese (1). Gives the number to report the
/// character before the caret with.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_arm_space(arbiter: u64, direction: u8) -> i64 {
    let direction = if direction == 0 { Direction::IntoLatin } else { Direction::IntoChinese };
    with(arbiter, 0, |a| a.auto_space.arm(direction))
}

/// What is before the caret: 0 Han, 1 a letter or digit, 2 something that needs no space, 3 unknown.
#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_read_before_caret(arbiter: u64, before: u8, generation: i64) {
    let before = match before {
        0 => Before::Han,
        1 => Before::AsciiLetterOrDigit,
        2 => Before::NoSpaceNeeded,
        _ => Before::Unknown,
    };
    with(arbiter, (), |a| a.auto_space.read(before, generation));
}

#[unsafe(no_mangle)]
pub extern "C" fn cmdime_arbiter_cancel_space(arbiter: u64) {
    with(arbiter, (), |a| a.auto_space.cancel());
}
