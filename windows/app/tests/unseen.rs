//! Keys that another program keeps for itself before the hook of this one is told.
mod common;

use common::*;
use winime::keys::{Held, Key};
use winime::queue::{Next, Queue, Seen};
use winime::unseen::{self, Spoilt, Unseen};
use winime::worker::Input;

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    /// The hook is told.
    Told(u16, bool),
    /// The hook is told, and a program sent it. Everything else here is pressed by hand.
    Sent(u16, bool),
    /// Another program keeps it. Which key it is, and whether it goes down or up, nobody learns.
    Kept,
    /// The same, sent with a time of its own.
    KeptWithTime(u32),
    /// Right Ctrl comes up in a window with more rights, or the hook is left out.
    ReleaseKept,
    /// The hook is told that right Ctrl goes down, and a program after it keeps that, so Windows never calls it held.
    DownKeptAfter,
    Move,
    /// The hook is told a time that whoever sent it made up, and Windows notes when it came.
    ToldWithTime(u16, bool, u32),
    MoveWithTime(u32),
    Click,
    Scroll,
    /// Another thread says that keys may have gone by unseen, and this one has come to it.
    Missed,
    /// Another thread is about to say so. It has only said that no Ctrl key is taken to be down any more.
    AboutToMiss,
}
use What::*;

const DOWN: What = Told(RIGHT_CTRL, true);
const UP: What = Told(RIGHT_CTRL, false);
/// The clock that Windows gives times by goes on in steps, in microseconds.
const STEP: u64 = 15_625;

/// What Windows does with input: it tells the hooks, notes when the last input came, and calls the timer.
#[derive(Clone, Copy)]
struct Windows {
    started: u32,
    /// How long after a Ctrl key the timer comes first, in microseconds. After that it comes once in every step.
    first_beat: u64,
    /// Whether it also comes in the middle, when a key is noted and its hook is still to be called, or the other way round.
    is_between: bool,
}

const AS_USUAL: Windows = Windows { started: 500_000, first_beat: 16_000, is_between: false };

impl Windows {
    fn time_at(&self, at: u64) -> u32 {
        self.started.wrapping_add((at / STEP * STEP / 1000) as u32)
    }

    /// How often these switch, each given with its time in milliseconds after the start.
    fn switches(&self, start: u64, inputs: &[(u64, What)]) -> usize {
        self.play(start, inputs).0
    }

    /// And how often it was looked, and how often the two halves of a hold did not belong together. The timer goes on for a
    /// minute.
    fn play(&self, start: u64, inputs: &[(u64, What)]) -> (usize, usize, usize) {
        let (queue, mut unseen, mut program) = (Queue::new(), Unseen::new(), Program::new());
        let mut last_input = self.time_at(0);
        let (mut beat_at, mut now, mut looks, mut halved) = (None, 0, 0, 0);
        // Whether the hook takes a Ctrl key for down. Only what it is told changes that.
        let mut is_followed = false;
        for (at, what) in inputs {
            let at = start + at * 1000;
            while let Some(beat) = beat_at.filter(|beat| *beat <= at) {
                if unseen.is_wanted(1_000_000 + beat) {
                    unseen.look(last_input);
                    looks += 1;
                }
                beat_at = Some(beat + STEP);
            }
            program.wait((at - now) as f64 / 1e6);
            now = at;
            let noted = self.time_at(at);
            let time = match *what {
                ToldWithTime(.., its_own) | MoveWithTime(its_own) => its_own,
                _ => noted,
            };
            let told = if *what == DownKeptAfter { DOWN } else { *what };
            match told {
                Told(key, is_down) | Sent(key, is_down) | ToldWithTime(key, is_down, _) => {
                    last_input = noted;
                    if self.is_between && beat_at.is_some() {
                        unseen.look(last_input);
                    }
                    let Seen::Key { key, before, .. } = program.happens(key, is_down) else { unreachable!() };
                    let (happened_at, is_sent) = (1_000_000 + at, matches!(told, Sent(..)));
                    let told = unseen::Told { key, is_down, before, time, happened_at, is_followed, is_sent };
                    halved += usize::from(unseen.key(&queue, told) == Some(Spoilt::Halved));
                    if *what == DownKeptAfter {
                        program.hold(&[]);
                    }
                    let has_ctrl = before.after(key, is_down).has_ctrl();
                    if has_ctrl != is_followed && matches!(key, Key::Modifier(59 | 62)) {
                        is_followed = has_ctrl;
                        beat_at = has_ctrl.then_some(at + self.first_beat);
                        if has_ctrl {
                            unseen.begin();
                        }
                    }
                }
                Kept => last_input = noted,
                ReleaseKept => {
                    last_input = noted;
                    program.happens(RIGHT_CTRL, false);
                }
                KeptWithTime(its_own) => last_input = its_own,
                DownKeptAfter => unreachable!(),
                Missed => {
                    queue.miss();
                    unseen.end();
                    (is_followed, beat_at) = (false, None);
                }
                AboutToMiss => is_followed = false,
                Move | MoveWithTime(_) | Click | Scroll => {
                    unseen.pointer(time, !matches!(told, Click | Scroll));
                    match told {
                        Click => queue.put(Seen::Click, 1_000_000 + at),
                        Scroll => queue.put(Seen::Scroll, 1_000_000 + at),
                        _ => {}
                    }
                    if self.is_between && beat_at.is_some() {
                        unseen.look(last_input);
                    }
                    last_input = noted;
                }
            }
            while let Some(next) = queue.take() {
                program.send(match next {
                    Next::Seen(seen, happened_at) => Input::Seen { seen, happened_at: happened_at as f64 / 1e6 },
                    Next::Missed => Input::Missed,
                });
            }
        }
        while let Some(beat) = beat_at.filter(|beat| *beat <= now + 60_000_000) {
            looks += usize::from(unseen.is_wanted(1_000_000 + beat));
            beat_at = Some(beat + STEP);
        }
        (program.wait(1.0).asked().len(), looks, halved)
    }
}

/// How often these switch, with the keys and the timer at every millisecond of a step, and the clock about to start anew.
fn at_every_moment(inputs: &[(u64, What)]) -> Vec<usize> {
    let mut found = Vec::new();
    for first_beat in (10_000..=26_000).step_by(1_000) {
        for start in (1_000_000..1_000_000 + STEP).step_by(1_000) {
            for (started, is_between) in [(500_000, false), (500_000, true), (u32::MAX - 1_030, true)] {
                found.push(Windows { started, first_beat, is_between }.switches(start, inputs));
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    found
}

fn moves(from: u64, to: u64, apart: usize) -> impl Iterator<Item = (u64, What)> {
    (from..to).step_by(apart).map(|at| (at, Move))
}

fn in_order(inputs: impl IntoIterator<Item = (u64, What)>) -> Vec<(u64, What)> {
    let mut inputs: Vec<_> = inputs.into_iter().collect();
    inputs.sort_by_key(|(at, _)| *at);
    inputs
}

#[test]
fn ctrl_with_a_key_that_another_program_keeps_is_no_tap() {
    let kept: [(&str, &[(u64, What)]); 7] = [
        ("the letter comes up first", &[(0, DOWN), (60, Kept), (100, Kept), (160, UP)]),
        ("Ctrl comes up first", &[(0, DOWN), (60, Kept), (100, UP), (160, Kept)]),
        ("only its press is kept", &[(0, DOWN), (60, Kept), (100, Told(LETTER, false)), (160, UP)]),
        ("it is kept to the end", &[(0, DOWN), (60, Kept), (560, Kept), (593, Kept), (626, Kept), (700, UP)]),
        (
            "many keys",
            &[(0, DOWN), (60, Kept), (100, Kept), (140, Kept), (180, Kept), (220, Kept), (260, Kept), (300, UP)],
        ),
        ("Ctrl is repeated after it", &[(0, DOWN), (60, Kept), (100, Kept), (500, DOWN), (533, DOWN), (600, UP)]),
        ("the time it brings is from long before", &[(0, DOWN), (60, KeptWithTime(7)), (160, UP)]),
    ];
    for (what, inputs) in kept {
        assert_eq!(at_every_moment(inputs), [0], "{what}");
        let next = [inputs, &[(1000, DOWN), (1060, UP)]].concat();
        assert_eq!(at_every_moment(&next), [1], "{what}, and a tap after it");
    }
}

#[test]
fn a_tap_counts_whatever_else_the_hooks_were_told_of() {
    let long: Vec<_> = moves(0, 1000, 1).collect();
    let taps: [(&str, Vec<(u64, What)>); 9] = [
        ("nothing else", vec![(0, DOWN), (60, UP)]),
        ("a very short one", vec![(0, DOWN), (3, UP)]),
        ("just short enough", vec![(0, DOWN), (799, UP)]),
        ("Windows repeats the Ctrl key", vec![(0, DOWN), (500, DOWN), (533, DOWN), (566, DOWN), (600, UP)]),
        (
            "a letter from before is let go",
            vec![(0, Told(LETTER, true)), (100, DOWN), (140, Told(LETTER, false)), (190, UP)],
        ),
        ("the mouse moves", in_order([(100, DOWN), (160, UP)].into_iter().chain(moves(0, 200, 8)))),
        ("a fast mouse moves all the time", in_order([(100, DOWN), (850, UP)].into_iter().chain(long))),
        ("the mouse stops halfway", in_order([(100, DOWN), (300, UP)].into_iter().chain(moves(0, 180, 8)))),
        // It was under way when its hook was put in, and nobody was told.
        ("the last movement before its hook", vec![(0, DOWN), (1, Kept), (60, UP)]),
    ];
    for (what, inputs) in taps {
        assert_eq!(at_every_moment(&inputs), [1], "{what}");
    }
}

/// Its name, what happens, and how often it may be looked at most.
type Hold<'a> = (&'a str, &'a [(u64, What)], usize);

#[test]
fn nobody_looks_any_more_when_no_tap_can_come_of_it() {
    // 0.8 seconds and a little more, in steps of about 16 ms, and no more in the minute after that.
    let most = 55;
    let repeats: Vec<_> = [0].into_iter().chain((500..9_000).step_by(33)).map(|at| (at, DownKeptAfter)).collect();
    let holds: [Hold; 18] = [
        ("a tap", &[(0, DOWN), (60, UP)], 4),
        ("held for ten seconds", &[(0, DOWN), (10_000, UP)], most),
        ("its release goes to another window", &[(0, DOWN), (200, ReleaseKept)], most),
        ("Windows repeats it", &[(0, DOWN), (500, DOWN), (533, DOWN), (5_000, DOWN), (9_000, UP)], most),
        ("another key goes down with it", &[(0, DOWN), (60, Told(LETTER, true)), (5_000, UP)], 4),
        ("and a second Ctrl key", &[(0, DOWN), (60, Told(LETTER, true)), (5_000, Told(LEFT_CTRL, true))], 4),
        ("one that is let go does not end it", &[(0, DOWN), (60, Told(LETTER, false)), (700, UP)], most),
        ("a program after this one keeps it", &repeats, most),
        ("the other Ctrl key goes down with it", &[(0, DOWN), (60, Told(LEFT_CTRL, true)), (5_000, UP)], 4),
        ("Shift goes down with it", &[(0, DOWN), (60, Told(LEFT_SHIFT, true)), (5_000, UP)], 4),
        ("and comes up again", &[(0, DOWN), (60, Told(LEFT_SHIFT, true)), (100, Told(LEFT_SHIFT, false))], 4),
        ("Alt goes down with it", &[(0, DOWN), (60, Told(RIGHT_ALT, true)), (5_000, UP)], 4),
        ("Win goes down with it", &[(0, DOWN), (60, Told(LEFT_WIN, true)), (5_000, UP)], 4),
        ("Shift is held already", &[(0, Told(LEFT_SHIFT, true)), (100, DOWN), (5_000, UP)], 0),
        ("a click", &[(0, DOWN), (60, Click), (5_000, UP)], 4),
        ("the wheel", &[(0, DOWN), (60, Scroll), (5_000, UP)], 4),
        ("the mouse moves", &[(0, DOWN), (60, Move), (5_000, UP)], most),
        ("something was missed", &[(0, DOWN), (60, Missed), (500, DOWN), (533, DOWN), (5_000, UP)], 4),
    ];
    for (what, inputs, limit) in holds {
        let (_, looks, _) = AS_USUAL.play(64 * STEP, inputs);
        assert!((limit / 2..=limit).contains(&looks), "{what}: {looks} looks");
    }
    // A key that is kept near the end of the longest tap is still found.
    for at in (20..=760).step_by(20) {
        assert_eq!(AS_USUAL.switches(64 * STEP, &[(0, DOWN), (at, Kept), (799, UP)]), 0, "{at}");
    }
}

#[test]
fn a_tap_of_one_ctrl_key_is_looked_at_although_nobody_told_that_the_other_came_up() {
    let story = |kept: &[(u64, What)]| {
        let tap = [(5_000, Told(LEFT_CTRL, true)), (5_160, Told(LEFT_CTRL, false))];
        AS_USUAL.switches(
            64 * STEP,
            &in_order([(0, DOWN), (200, ReleaseKept)].into_iter().chain(tap).chain(kept.iter().copied())),
        )
    };
    assert_eq!(story(&[]), 1);
    assert_eq!(story(&[(5_060, Kept), (5_100, Kept)]), 0);
}

#[test]
fn what_comes_in_the_same_step_of_the_clock_cannot_be_told_apart() {
    // Each of these is a switch that nobody asked for. They stand here so that nobody takes them for solved.
    let at = |inputs: &[(u64, What)]| AS_USUAL.switches(64 * STEP, inputs);
    assert_eq!(at(&[(0, DOWN), (10, Kept), (60, UP)]), 1, "right after Ctrl");
    assert_eq!(at(&[(0, DOWN), (65, Kept), (75, UP), (140, Kept)]), 1, "right before Ctrl is let go");
    let with_the_mouse = in_order([(0, DOWN), (60, Kept), (100, Kept), (160, UP)].into_iter().chain(moves(1, 200, 8)));
    assert_eq!(at(&with_the_mouse), 1, "while the mouse moves");
    assert_eq!(at(&[(0, DOWN), (60, Kept), (100, Kept), (160, UP)]), 0, "and without the mouse");
}

#[test]
fn input_that_brings_a_time_of_its_own_costs_the_tap_and_no_more() {
    // Whoever sends input can give it a time. Which one Windows notes then is not measured; here it is its own.
    let between: [(&str, &[(u64, What)]); 3] = [
        ("the mouse", &[(0, DOWN), (60, MoveWithTime(7)), (120, UP)]),
        ("a letter let go", &[(0, DOWN), (60, ToldWithTime(LETTER, false, 7)), (120, UP)]),
        ("the Ctrl key again", &[(0, DOWN), (60, ToldWithTime(RIGHT_CTRL, true, 7)), (120, UP)]),
    ];
    for (what, inputs) in between {
        assert_eq!(at_every_moment(inputs), [0], "{what}");
        let next = [inputs, &[(1000, DOWN), (1060, UP)]].concat();
        assert_eq!(at_every_moment(&next), [1], "{what}, and a tap after it");
    }
    let whole = [(0, ToldWithTime(RIGHT_CTRL, true, 7)), (60, ToldWithTime(RIGHT_CTRL, false, 9))];
    assert_eq!(AS_USUAL.switches(64 * STEP, &whole), 1, "a tap that is sent like that still counts");
}

/// The hook is told of the right Ctrl key. Whether something was missed before it.
fn ctrl(unseen: &mut Unseen, is_down: bool, time: u32) -> bool {
    let (key, before) = (Key::of(RIGHT_CTRL), Held::ask(|key| !is_down && key == RIGHT_CTRL));
    let (happened_at, is_followed, is_sent) = (0, !is_down, false);
    unseen.key(&Queue::new(), unseen::Told { key, is_down, before, time, happened_at, is_followed, is_sent }).is_some()
}

#[test]
fn the_time_of_the_last_input_may_go_back() {
    let looks = |times: &[u32]| {
        let mut unseen = Unseen::new();
        ctrl(&mut unseen, true, 1000);
        unseen.begin();
        unseen.look(1000);
        unseen.pointer(1031, true);
        unseen.pointer(1046, true);
        times.iter().for_each(|time| unseen.look(*time));
        ctrl(&mut unseen, false, 1093)
    };
    assert!(!looks(&[1046, 1031, 1000, 1046]), "to times that the hooks were told of");
    assert!(!looks(&[1093]), "nor does the time of its own release count, however early it is noted");
    assert!(looks(&[1046, 1015, 1046]), "to one that nobody was told of, between two that are known");
    assert!(looks(&[984]), "or before all of them");
    assert!(looks(&[1062, 1046]), "and what was found stays found when it goes back");
}

#[test]
fn nothing_is_looked_for_once_ctrl_is_up() {
    let mut unseen = Unseen::new();
    ctrl(&mut unseen, true, 1000);
    unseen.begin();
    unseen.look(1000);
    unseen.look(1031);
    assert!(ctrl(&mut unseen, false, 1093));
    // The timer comes once more, and the next press and its release before the hooks are changed.
    unseen.look(1500);
    ctrl(&mut unseen, true, 2000);
    assert!(!ctrl(&mut unseen, false, 2060), "nothing is left of the hold before");
    unseen.begin();
    unseen.look(3000);
    unseen.look(3500);
    unseen.end();
    unseen.look(3600);
    assert!(!ctrl(&mut unseen, false, 4000), "nor of one that was given up");
}

#[test]
fn a_press_after_something_was_missed_begins_anew() {
    // Windows calls none of these held, so a program after this one keeps them, or their releases went by unseen.
    let press = |unseen: &mut Unseen, at, is_followed| {
        let (key, before, time) = (Key::of(RIGHT_CTRL), Held::default(), (at / 1_000) as u32);
        let (is_down, happened_at, is_sent) = (true, at, false);
        unseen.key(&Queue::new(), unseen::Told { key, is_down, before, time, happened_at, is_followed, is_sent });
        unseen.begin();
        unseen.is_wanted(at + 16_000)
    };
    let mut unseen = Unseen::new();
    assert_eq!([(1_000_000, false), (1_500_000, true)].map(|(at, told)| press(&mut unseen, at, told)), [true, false]);
    let mut unseen = Unseen::new();
    press(&mut unseen, 1_000_000, false);
    assert!(press(&mut unseen, 1_500_000, false), "for the worker it may be a tap, too");
    unseen.end();
    assert!(!unseen.is_wanted(1_516_000));
}

#[test]
fn the_worker_hears_that_something_was_missed_before_it_gets_the_release() {
    // It may take what waits at any moment, so the other way round the release could still end a tap.
    let (queue, mut unseen) = (Queue::new(), Unseen::new());
    ctrl(&mut unseen, true, 1000);
    unseen.begin();
    unseen.look(1000);
    unseen.look(1031);
    let release = Seen::Key { key: Key::of(RIGHT_CTRL), is_down: false, before: Held::ask(|key| key == RIGHT_CTRL) };
    let Seen::Key { key, is_down, before } = release else { unreachable!() };
    let (time, happened_at, is_followed, is_sent) = (1093, 5, true, false);
    let told = unseen::Told { key, is_down, before, time, happened_at, is_followed, is_sent };
    assert_eq!(unseen.key(&queue, told), Some(Spoilt::Unseen));
    assert_eq!([(); 3].map(|()| queue.take()), [Some(Next::Missed), Some(Next::Seen(release, 5)), None]);
}

/// How often these switch, and how often the halves of a hold do not belong together, wherever the clock stands.
fn halves(inputs: &[(u64, What)]) -> (Vec<usize>, Vec<usize>) {
    let played = (0..16).map(|at| AS_USUAL.play(64 * STEP + at * 1000, inputs));
    let (mut switched, mut halved): (Vec<_>, Vec<_>) = played.map(|(switched, _, halved)| (switched, halved)).unzip();
    switched.dedup();
    halved.dedup();
    (switched, halved)
}

const SENT_DOWN: What = Sent(RIGHT_CTRL, true);
const SENT_UP: What = Sent(RIGHT_CTRL, false);

#[test]
fn a_hold_that_a_hand_and_a_program_have_halves_of_is_no_tap() {
    let cells = [(DOWN, UP, true), (SENT_DOWN, SENT_UP, true), (DOWN, SENT_UP, false), (SENT_DOWN, UP, false)];
    for (down, up, is_tap) in cells {
        let wanted = (vec![usize::from(is_tap)], vec![usize::from(!is_tap)]);
        assert_eq!(halves(&[(0, down), (60, up)]), wanted, "{down:?} {up:?}");
        // Held long enough to be repeated, by whom ever: the press that began it is the one that counts.
        for repeat in [DOWN, SENT_DOWN] {
            let hold = [(0, down), (500, repeat), (533, repeat), (600, up)];
            assert_eq!(halves(&hold), wanted, "{down:?} {repeat:?} {up:?}");
        }
        // And nothing is left of it for the next tap, nor for one of the other key.
        for next in [[DOWN, UP], [SENT_DOWN, SENT_UP], [Told(LEFT_CTRL, true), Told(LEFT_CTRL, false)]] {
            let both = [(0, down), (60, up), (1000, next[0]), (1060, next[1])];
            assert_eq!(halves(&both), (vec![1 + wanted.0[0]], wanted.1.clone()), "{down:?} {up:?} {next:?}");
        }
    }
    // Only what would have been a tap is counted.
    let no_taps: [&[(u64, What)]; 6] = [
        &[(0, DOWN), (60, Told(LETTER, true)), (120, SENT_UP)],
        &[(0, DOWN), (60, Click), (120, SENT_UP)],
        &[(0, DOWN), (2_000, SENT_UP)],
        &[(0, SENT_UP), (60, SENT_UP)],
        &[(0, DownKeptAfter), (60, SENT_UP)],
        &[(0, Told(LEFT_SHIFT, true)), (60, DOWN), (120, SENT_UP)],
    ];
    for inputs in no_taps {
        assert_eq!(halves(inputs), (vec![0], vec![0]), "{inputs:?}");
    }
}

#[test]
fn a_program_that_sends_other_keys_in_the_place_of_a_kept_one_does_not_switch() {
    // It lets go of the Ctrl key for them and presses it again, while the hand still holds it.
    let instead = [(61, SENT_UP), (62, Sent(ARROW, true)), (63, Sent(ARROW, false))];
    let again = (64, SENT_DOWN);
    let with = |more: &[(u64, What)]| in_order([(0, DOWN)].into_iter().chain(instead).chain(more.iter().copied()));
    let (seen, let_go) = (Told(LETTER, true), Told(LETTER, false));
    let stories = [
        ("the hand lets go of the letter first", with(&[(60, Kept), again, (110, Kept), (160, UP)])),
        ("the hand lets go of Ctrl first", with(&[(60, Kept), again, (110, UP), (160, Kept)])),
        ("the Ctrl key goes on being repeated", with(&[(60, Kept), again, (560, DOWN), (593, DOWN), (640, UP)])),
        ("the program does not press it again", with(&[(60, Kept), (110, Kept), (160, UP)])),
        ("this hook is told of the letter", with(&[(60, seen), again, (110, let_go), (160, UP)])),
        ("and the hand lets go of Ctrl first", with(&[(60, seen), again, (110, UP), (160, let_go)])),
    ];
    for (what, inputs) in stories {
        let (switched, halved) = halves(&inputs);
        assert_eq!(switched, [0], "{what}");
        assert!(halved.iter().all(|count| *count <= 2), "{what}: {halved:?}");
        let next = [&inputs[..], &[(1_500, DOWN), (1_560, UP)]].concat();
        assert_eq!(halves(&next).0, [1], "{what}, and a tap after it");
    }
}

#[test]
fn a_tap_does_not_end_while_another_thread_says_that_something_was_missed() {
    // It says so in two steps, and the release comes after the first or after both.
    for missed in [AboutToMiss, Missed] {
        assert_eq!(at_every_moment(&[(0, DOWN), (60, missed), (100, UP)]), [0], "{missed:?}");
        assert_eq!(at_every_moment(&[(0, DOWN), (60, missed), (100, UP), (1000, DOWN), (1060, UP)]), [1], "{missed:?}");
        // The end of a tap that the worker is still to hear of is not lost to a letter that comes up.
        let queue = Queue::new();
        let mut unseen = Unseen::new();
        let told = unseen::Told {
            key: Key::Another,
            is_down: false,
            before: Held::default(),
            time: 1000,
            happened_at: 5,
            is_followed: false,
            is_sent: false,
        };
        assert_eq!(unseen.key(&queue, told), None);
        assert!(matches!(queue.take(), Some(Next::Seen(..))));
    }
}

#[test]
fn what_was_found_stays_when_the_hook_for_the_mouse_is_put_in_late() {
    let mut unseen = Unseen::new();
    ctrl(&mut unseen, true, 1000);
    unseen.begin();
    unseen.look(1000);
    unseen.look(1031);
    // The message that asks for the hook waited, and the timer of an earlier press went on meanwhile.
    unseen.begin();
    unseen.look(1031);
    assert!(ctrl(&mut unseen, false, 1093));
}

#[test]
fn one_ctrl_key_does_not_end_the_look_while_the_other_is_down() {
    let (queue, mut unseen, mut held) = (Queue::new(), Unseen::new(), Held::default());
    let mut key = |unseen: &mut Unseen, virtual_key, is_down, time| {
        let (key, before) = (Key::of(virtual_key), held);
        held = before.after(key, is_down);
        let (happened_at, is_followed, is_sent) = (0, before.has_ctrl(), false);
        unseen.key(&queue, unseen::Told { key, is_down, before, time, happened_at, is_followed, is_sent }).is_some()
    };
    key(&mut unseen, RIGHT_CTRL, true, 1000);
    unseen.begin();
    unseen.look(1000);
    key(&mut unseen, LEFT_CTRL, true, 1031);
    assert!(!key(&mut unseen, LEFT_CTRL, false, 1062));
    unseen.look(1093);
    assert!(key(&mut unseen, RIGHT_CTRL, false, 1125));
}
