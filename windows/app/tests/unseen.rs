//! Keys that another program keeps for itself before the hook of this one is told.
mod common;

use common::*;
use winime::keys::{Held, Key};
use winime::queue::{Next, Queue, Seen};
use winime::unseen::{self, Spoilt, Unseen};
use winime::worker::{Input, hand_over};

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
    /// The hook is told that a Ctrl key goes down, and a program after it keeps that, so Windows never calls it held.
    DownKeptAfter(u16),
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
    /// After which of the inputs the worker comes to take what waits for it, one bit for each. After the last one it always
    /// does.
    taken_after: u64,
}

const AS_USUAL: Windows = Windows { started: 500_000, first_beat: 16_000, is_between: false, taken_after: PROMPT };
const PROMPT: u64 = u64::MAX;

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
        self.play_with(&mut Program::new(), start, inputs)
    }

    fn play_with(&self, program: &mut Program, start: u64, inputs: &[(u64, What)]) -> (usize, usize, usize) {
        let (queue, mut unseen, began) = (Queue::new(), Unseen::new(), program.micros());
        let mut last_input = self.time_at(0);
        let (mut beat_at, mut now, mut looks, mut halved) = (None, 0, 0, 0);
        // Whether the hook takes a Ctrl key for down. Only what it is told changes that.
        let (mut is_followed, mut has_missed) = (false, false);
        for (place, (at, what)) in inputs.iter().enumerate() {
            let at = start + at * 1000;
            while let Some(beat) = beat_at.filter(|beat| *beat <= at) {
                if unseen.is_wanted(began + beat) {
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
            let told = if let DownKeptAfter(key) = *what { Told(key, true) } else { *what };
            match told {
                Told(key, is_down) | Sent(key, is_down) | ToldWithTime(key, is_down, _) => {
                    last_input = noted;
                    if self.is_between && beat_at.is_some() {
                        unseen.look(last_input);
                    }
                    let Seen::Key { key, before, .. } = program.happens(key, is_down) else { unreachable!() };
                    let (happened_at, is_sent) = (began + at, matches!(told, Sent(..)));
                    let told =
                        unseen::Told { key, is_down, before, time, happened_at, is_followed, has_missed, is_sent };
                    halved += usize::from(unseen.key(&queue, told) == Some(Spoilt::Halved));
                    if matches!(what, DownKeptAfter(_)) {
                        program.hold(&[]);
                    }
                    let has_ctrl = before.after(key, is_down).has_ctrl();
                    has_missed &= !matches!(key, Key::Modifier(59 | 62));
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
                DownKeptAfter(_) => unreachable!(),
                Missed => {
                    queue.miss();
                    unseen.end();
                    (is_followed, has_missed, beat_at) = (false, true, None);
                }
                AboutToMiss => (is_followed, has_missed) = (false, true),
                Move | MoveWithTime(_) | Click | Scroll => {
                    unseen.pointer(time, !matches!(told, Click | Scroll));
                    match told {
                        Click => queue.put(Seen::Click, began + at),
                        Scroll => queue.put(Seen::Scroll, began + at),
                        _ => {}
                    }
                    if self.is_between && beat_at.is_some() {
                        unseen.look(last_input);
                    }
                    last_input = noted;
                }
            }
            if self.taken_after >> place.min(63) & 1 == 1 || place + 1 == inputs.len() {
                hand_over(|| None, &queue, |input| _ = program.send(input));
            }
        }
        while let Some(beat) = beat_at.filter(|beat| *beat <= now + 60_000_000) {
            looks += usize::from(unseen.is_wanted(began + beat));
            beat_at = Some(beat + STEP);
        }
        (program.wait(1.0).asked_since().len(), looks, halved)
    }
}

/// How often these switch, with the keys and the timer at every millisecond of a step, and the clock about to start anew. The
/// worker takes everything at once, or nothing before the end.
fn at_every_moment(inputs: &[(u64, What)]) -> Vec<usize> {
    let mut found = Vec::new();
    for first_beat in (10_000..=26_000).step_by(1_000) {
        for start in (1_000_000..1_000_000 + STEP).step_by(1_000) {
            for (started, is_between) in [(500_000, false), (500_000, true), (u32::MAX - 1_030, true)] {
                for taken_after in [PROMPT, 0] {
                    found.push(Windows { started, first_beat, is_between, taken_after }.switches(start, inputs));
                }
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
    let repeats: Vec<_> =
        [0].into_iter().chain((500..9_000).step_by(33)).map(|at| (at, DownKeptAfter(RIGHT_CTRL))).collect();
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
fn the_last_look_may_come_a_little_after_the_longest_tap() {
    // The time that a key brings is up to 16 ms old, and the look that is for the last one before the release comes after it.
    let mut unseen = Unseen::new();
    ctrl(&mut unseen, true, 1000);
    unseen.begin();
    assert_eq!([800_000, 816_000, 900_000].map(|now| unseen.is_wanted(now)), [true, true, false]);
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
    unseen
        .key(
            &Queue::new(),
            unseen::Told { key, is_down, before, time, happened_at, is_followed, has_missed: false, is_sent },
        )
        .is_some()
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
    let press = |unseen: &mut Unseen, at, is_followed: bool| {
        let (key, before, time) = (Key::of(RIGHT_CTRL), Held::default(), (at / 1_000) as u32);
        let (is_down, happened_at, has_missed, is_sent) = (true, at, !is_followed, false);
        unseen.key(
            &Queue::new(),
            unseen::Told { key, is_down, before, time, happened_at, is_followed, has_missed, is_sent },
        );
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
fn the_release_itself_says_that_something_was_missed() {
    // The worker may take what waits at any moment, and what it has not taken by then is not to be lost.
    let (queue, mut unseen) = (Queue::new(), Unseen::new());
    ctrl(&mut unseen, true, 1000);
    unseen.begin();
    unseen.look(1000);
    unseen.look(1031);
    let (key, is_down, before) = (Key::of(RIGHT_CTRL), false, Held::ask(|key| key == RIGHT_CTRL));
    let (time, happened_at, is_followed, is_sent) = (1093, 5, true, false);
    let told = unseen::Told { key, is_down, before, time, happened_at, is_followed, has_missed: false, is_sent };
    assert_eq!(unseen.key(&queue, told), Some(Spoilt::Unseen));
    assert_eq!(
        [(); 3].map(|()| queue.take()),
        [Some(Next::Seen(Seen::Key { key, is_down, before, is_allowed: false }, 5)), None, None]
    );
}

/// How often these switch, and how often the halves of a hold do not belong together, wherever the clock stands.
fn halves(inputs: &[(u64, What)]) -> (Vec<usize>, Vec<usize>) {
    let late = Windows { taken_after: 0, ..AS_USUAL };
    let played = (0..32).map(|at| if at < 16 { AS_USUAL } else { late }.play(64 * STEP + at % 16 * 1000, inputs));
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
        &[(0, DownKeptAfter(RIGHT_CTRL)), (60, SENT_UP)],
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
            has_missed: true,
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
        unseen
            .key(
                &queue,
                unseen::Told { key, is_down, before, time, happened_at, is_followed, has_missed: false, is_sent },
            )
            .is_some()
    };
    key(&mut unseen, RIGHT_CTRL, true, 1000);
    unseen.begin();
    unseen.look(1000);
    key(&mut unseen, LEFT_CTRL, true, 1031);
    assert!(!key(&mut unseen, LEFT_CTRL, false, 1062));
    unseen.look(1093);
    assert!(key(&mut unseen, RIGHT_CTRL, false, 1125));
}

/// How often these switch, whenever the worker comes to take what waits for it. First, when it takes everything at once.
fn however_late(program: &mut Program, inputs: &[(u64, What)]) -> impl Iterator<Item = usize> {
    let sometimes = 0..(1 << (inputs.len() - 1)) - 1;
    [PROMPT].into_iter().chain(sometimes).map(|taken_after| {
        // Nothing is left of what was played with this program before.
        program.hold(&[]);
        program.wait(3.0).send(Input::Missed).outputs.clear();
        Windows { taken_after, ..AS_USUAL }.play_with(program, 64 * STEP, inputs).0
    })
}

#[test]
fn a_repeat_is_known_for_one_also_when_the_worker_never_got_it() {
    // A program after this one keeps a Ctrl key, and it is repeated. Before the worker has taken that, a window with more
    // rights comes and goes, which throws away what waits. Then the key is let through, or the other one is pressed.
    let mut program = Program::new();
    let mut story = |[first, second]: [u16; 2], press: u64, is_sent: bool, kept: &[u64]| {
        let missed = [(0, DownKeptAfter(first)), (500, DownKeptAfter(first)), (501, Missed), (505, Missed)];
        let down = if is_sent { Sent(second, true) } else { Told(second, true) };
        let kept = kept.iter().map(|after| (press + after, Kept));
        let hold = [(press, down)].into_iter().chain(kept).chain([(press + 90, Told(second, false))]);
        however_late(&mut program, &missed.into_iter().chain(hold).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    for first in [LEFT_CTRL, RIGHT_CTRL] {
        for second in [LEFT_CTRL, RIGHT_CTRL] {
            let is_never = |found: Vec<usize>| found.iter().all(|switches| *switches == 0);
            for press in (510..=1_600).step_by(10) {
                assert!(is_never(story([first, second], press, false, &[])), "{first:x} {second:x} {press}");
            }
            // Not repeated for so long it was let go, and this is a tap, unless something else speaks against it.
            for press in (510..=1_800).step_by(30) {
                assert!(is_never(story([first, second], press, true, &[])), "{first:x} {second:x} {press}, halved");
                assert!(
                    is_never(story([first, second], press, false, &[40])),
                    "{first:x} {second:x} {press}, with a key"
                );
            }
            assert!(story([first, second], 1_610, false, &[]).iter().all(|switches| *switches == 1));
        }
    }
}

#[test]
fn a_repeat_is_known_for_one_also_when_the_other_ctrl_key_was_tapped_meanwhile() {
    // A program after this one keeps the first key. The other one goes down and up, and Windows calls none held any more.
    // Then the first one is let through, still held by the hand.
    let mut program = Program::new();
    for [first, second] in [[LEFT_CTRL, RIGHT_CTRL], [RIGHT_CTRL, LEFT_CTRL]] {
        let mut story = |again: u64| {
            let inputs = [
                (0, DownKeptAfter(first)),
                (100, Told(second, true)),
                (160, Told(second, false)),
                (again, Told(first, true)),
                (again + 60, Told(first, false)),
            ];
            however_late(&mut program, &inputs).collect::<Vec<_>>()
        };
        for again in (170..=1_100).step_by(10) {
            assert!(story(again).iter().all(|switches| *switches == 0), "{first:x} {again}");
        }
        // Not repeated for so long it was let go, and this is a tap.
        assert!(story(1_110).iter().all(|switches| *switches == 1), "{first:x}");
    }
}

#[test]
fn a_tap_that_the_worker_has_not_taken_is_not_lost_to_the_hold_after_it() {
    let holds: [(&str, &[(u64, What)]); 5] = [
        ("one of a hand and a program", &[(62, Told(LEFT_CTRL, true)), (64, Sent(LEFT_CTRL, false))]),
        ("one with a key that is kept", &[(80, DOWN), (120, Kept), (160, UP)]),
        ("one with a letter", &[(80, DOWN), (120, Told(LETTER, true)), (160, UP)]),
        ("one that is too long", &[(80, DOWN), (580, DOWN), (900, UP)]),
        ("only a release", &[(80, UP)]),
    ];
    for (what, hold) in holds {
        let inputs = [&[(0, DOWN), (60, UP)], hold].concat();
        assert!(however_late(&mut Program::new(), &inputs).all(|switches| switches == 1), "{what}");
    }
}

#[test]
fn only_a_hold_that_is_short_enough_for_a_tap_counts_as_one_with_two_halves() {
    for held in 780..=870 {
        let (switched, _) = halves(&[(0, DOWN), (held, UP)]);
        assert_eq!(switched, [usize::from(held <= 800)], "{held}");
        assert_eq!(halves(&[(0, DOWN), (held, SENT_UP)]), (vec![0], switched), "{held}");
    }
}

/// Every story of so many of these inputs with these times between them, from a press of a Ctrl key to a release, whenever the
/// worker comes to take what waits for it. How many there are.
fn every_delay(length: usize, inputs: &[What], gaps: &[u64]) -> usize {
    let is_press = |what: What| {
        matches!(what, Told(key, true) if key != LETTER) || matches!(what, Sent(_, true) | DownKeptAfter(_))
    };
    let is_release = |what: What| matches!(what, Told(_, false) | Sent(_, false));
    let (mut all, mut program) = (0, Program::new());
    for number in 0..inputs.len().pow(length as u32) {
        let whats: Vec<_> =
            (0..length).map(|place| inputs[number / inputs.len().pow(place as u32) % inputs.len()]).collect();
        if !is_press(whats[0]) || !is_release(whats[length - 1]) {
            continue;
        }
        for number in 0..gaps.len().pow(length as u32 - 1) {
            let mut at = 0;
            let story: Vec<_> = (whats.iter().enumerate())
                .map(|(place, what)| {
                    if place > 0 {
                        at += gaps[number / gaps.len().pow(place as u32 - 1) % gaps.len()];
                    }
                    (at, *what)
                })
                .collect();
            let mut found = however_late(&mut program, &story);
            let prompt = found.next().unwrap();
            // What waited when something was missed is thrown away, so then it can be one less.
            let is_thrown_away = whats.contains(&Missed);
            for switches in found {
                assert!(
                    switches == prompt || is_thrown_away && switches < prompt,
                    "{switches}, not {prompt}: {story:?}"
                );
                all += 1;
            }
        }
    }
    all
}

/// The worker decides nothing that depends on when it runs: whether a key can belong to a tap was found where it was seen, and
/// comes with it.
#[test]
fn it_makes_no_difference_how_late_the_worker_is() {
    let [left, right] = [LEFT_CTRL, RIGHT_CTRL].map(|key| [Told(key, true), Told(key, false), DownKeptAfter(key)]);
    let sent = [Sent(LEFT_CTRL, true), Sent(LEFT_CTRL, false)];
    let others = [Told(LETTER, true), Kept, Missed];
    let inputs = [&left[..], &right, &sent, &others].concat();
    let all: usize = (2..=4).map(|length| every_delay(length, &inputs, &[60, 250])).sum();
    println!("{all} stories");
    let all = every_delay(5, &inputs, &[60]);
    println!("{all} stories of five");
}
