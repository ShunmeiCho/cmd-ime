//! The watch over the keyboard hook, with a pretended Windows that loses the hook, tells late of keys and of windows, and has
//! windows that hide their keys.
use winime::watchdog::Watchdog;

/// As the interface does it, but Raw Input tells at once and no window ever hides anything.
#[derive(Default)]
struct Simple {
    watchdog: Watchdog,
    observer: u64,
}

impl Simple {
    /// The time of the look, and when each of the two last saw a key.
    fn look(&mut self, now: u64, hook: u64, observer: u64) -> bool {
        if std::mem::replace(&mut self.observer, observer) != observer {
            self.watchdog.key(observer);
        }
        self.watchdog.was_there(now, false);
        self.watchdog.look(now, hook)
    }
}

#[test]
fn a_hook_that_misses_keys_is_dead() {
    let mut watchdog = Simple::default();
    let mut look = |now, hook, observer| watchdog.look(now, hook, observer);
    assert!(!look(0, 1, 0));
    assert!(!look(5_200, 5_000, 4_920), "the other one has yet to hear of the last key");
    assert!(!look(5_400, 5_000, 5_016), "now it has: the same key");
    assert!(!look(60_000, 5_000, 5_016), "and nobody typed since");
    assert!(!look(61_100, 5_000, 61_000), "the hook may be a moment behind");
    assert!(!look(61_400, 61_300, 61_000), "it has caught up");
    assert!(!look(90_100, 61_300, 90_000));
    assert!(!look(91_000, 61_300, 90_500));
    assert!(look(91_200, 61_300, 90_500));
    assert!(!look(99_000, 61_300, 90_500), "said once");
    assert!(!look(100_100, 61_300, 100_000));
    assert!(look(101_200, 61_300, 100_000), "and again when it misses more");
}

#[test]
fn a_hook_that_misses_only_the_release_is_found_at_the_next_key() {
    let mut watchdog = Simple::default();
    for now in [1_200, 2_300, 3_600_000] {
        assert!(!watchdog.look(now, 1_000, 1_100), "nothing was pressed since");
    }
    assert!(!watchdog.look(3_600_300, 1_000, 3_600_100));
    assert!(watchdog.look(3_601_400, 1_000, 3_600_100));
}

#[test]
fn a_hook_that_sees_keys_is_alive_however_far_the_two_are_apart() {
    for apart in [64, 200, 201, 1_000] {
        let mut watchdog = Simple::default();
        for key in 0..400 {
            let at = 1_000 + key * 250;
            assert!(!watchdog.look(at + apart + 10, at, at + apart), "{apart} ms");
        }
    }
    let mut watchdog = Simple::default();
    for now in [1_100, 2_000, 3_000] {
        assert!(!watchdog.look(now, 1_000, 1_064), "and nobody types any more");
    }
}

#[test]
fn a_dead_hook_is_found_a_second_and_a_half_after_the_first_key_it_missed() {
    // The hook saw its last key at 10.0 seconds. The interface looks every 250 ms.
    let found_after = |missed: &[u64], first_look: u64| {
        let mut watchdog = Simple::default();
        let mut looks = (0..60).map(|look| 10_000 + first_look + look * 250);
        let found = looks.find(|now| {
            let observer = missed.iter().copied().filter(|at| at <= now).max().unwrap_or(10_000);
            watchdog.look(*now, 10_000, observer)
        });
        found.map(|now| now - missed[0])
    };
    for first_look in [0, 1, 90, 249] {
        for gap in [60, 250, 1_100] {
            let typed: Vec<u64> = (0..40).map(|key| 10_201 + key * gap).collect();
            let after = found_after(&typed, first_look).unwrap();
            assert!((1_000..=1_500).contains(&after), "{after} ms, a key every {gap} ms");
        }
        assert!(found_after(&[10_201], first_look).is_some_and(|after| after <= 1_500), "a single key is enough");
        assert_eq!(found_after(&[10_200], first_look), None, "it may be the one that the hook saw");
    }
}

#[test]
fn times_have_no_end() {
    const MONTH: u64 = 30 * 24 * 60 * 60 * 1_000;
    let mut watchdog = Simple::default();
    assert!(!watchdog.look(0, 1_000, 1_000));
    assert!(!watchdog.look(MONTH + 100, 1_000, MONTH), "a month without a key does not hide the next one");
    assert!(watchdog.look(MONTH + 1_100, 1_000, MONTH));
    // The lower half of the number begins anew.
    let turn = 1 << 32;
    let mut watchdog = Simple::default();
    assert!(!watchdog.look(turn - 30, turn - 32, turn - 32));
    assert!(!watchdog.look(turn + 250, turn - 32, turn + 224));
    assert!(watchdog.look(turn + 1_250, turn - 32, turn + 224));
}

#[test]
fn too_many_keys_count_as_missed_and_only_once() {
    // All of them for a window with more rights, between two looks, which nobody can type.
    for (keys, wanted) in [(512, 0), (513, 1), (5_000, 1)] {
        let mut watchdog = Watchdog::default();
        watchdog.came(10_000, true);
        (0..keys).for_each(|key| watchdog.key(10_001 + key / 100));
        let looks = (0..60).map(|look| 10_100 + look * 250);
        let found = looks.filter(|now| {
            watchdog.was_there(*now, true);
            watchdog.look(*now, 9_000)
        });
        assert_eq!(found.count(), wanted, "{keys} keys");
    }
    // The hook saw them all, and only this program was busy with something else.
    let mut watchdog = Watchdog::default();
    (0..5_000).for_each(|key| watchdog.key(10_001 + key / 10));
    assert!(!(0..60).any(|look| watchdog.look(12_000 + look * 250, 10_501)));
    // Somebody types in such a window for an hour, ten keys a second.
    let mut watchdog = Watchdog::default();
    watchdog.came(10_000, true);
    for look in 1..14_400 {
        [20, 120, 220].iter().for_each(|key| watchdog.key(9_750 + look * 250 + key));
        watchdog.was_there(10_000 + look * 250, true);
        assert!(!watchdog.look(10_000 + look * 250, 9_000));
    }
    // The one that counts is among those without a place.
    let mut watchdog = Watchdog::default();
    watchdog.came(10_000, true);
    (0..600).for_each(|_| watchdog.key(10_050));
    watchdog.came(10_100, false);
    watchdog.key(10_250);
    assert!((0..8).any(|look| watchdog.look(10_300 + look * 250, 9_000)));
}

#[test]
fn too_many_windows_cost_a_new_hook_and_hide_no_key() {
    // Whether the first window has more rights, how many come between that and the look, when a key was typed, and whether it
    // counts as missed. Half of them have more rights, the last one too.
    for (is_above, windows, typed, wanted) in [
        (false, 1_000, None, false),
        (false, 1_000, Some(10_005), true),
        (true, 40, Some(10_005), false),
        (true, 1_000, Some(10_005), true),
        (true, 1_000, Some(11_100), false),
    ] {
        let mut watchdog = Watchdog::default();
        watchdog.came(10_000, is_above);
        (0..windows).for_each(|n| watchdog.came(10_010 + n, n % 2 == 1));
        typed.into_iter().for_each(|at| watchdog.key(at));
        let is_found = (0..8).map(|look| 11_300 + look * 250).any(|now| {
            watchdog.was_there(now, true);
            watchdog.look(now, 9_000)
        });
        assert_eq!(is_found, wanted, "{is_above} {windows} {typed:?}");
    }
}

#[test]
fn a_key_in_the_same_step_of_the_clock_as_a_window_counts_as_missed() {
    // What is known of the time of the key, in the order in which it was told. Before it a window with more rights was in
    // front, and right after it another one came.
    let cases: [(&[(bool, bool)], bool); 6] = [
        (&[], false),
        (&[(true, true)], false),
        (&[(true, false)], false),
        (&[(false, true)], true),
        (&[(true, false), (false, true)], true),
        (&[(false, true), (true, true)], true),
    ];
    for (then, wanted) in cases {
        let mut watchdog = Watchdog::default();
        watchdog.came(10_000, true);
        for (has_more_rights, has_come) in then {
            if *has_come {
                watchdog.came(10_100, *has_more_rights);
            } else {
                watchdog.was_there(10_100, *has_more_rights);
            }
        }
        watchdog.key(10_100);
        watchdog.came(10_120, true);
        let is_found = (0..8).map(|look| 10_200 + look * 250).any(|now| {
            watchdog.was_there(now, true);
            watchdog.look(now, 9_000)
        });
        assert_eq!(is_found, wanted, "{then:?}");
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    /// A key, for the window that is in front.
    Key,
    /// A window with more rights comes to the front, or any other one.
    Above,
    Ordinary,
}
use What::*;

/// The hook sees a key, and then this happens, each with the time since then in milliseconds. From one of them on the hook is
/// gone. Of every key and every window the interface is told so much later, but of each kind in its order.
#[derive(Debug)]
struct Story<'a> {
    events: &'a [(u64, What)],
    gone_from: usize,
    late: &'a [u64],
    first_look: u64,
}

const START: u64 = 10_016;

#[derive(Default)]
struct Outcome {
    /// When everything is told about the first key that was missed by more than the two may be apart, until it is found.
    missed: Option<u64>,
    /// How long after that such keys were found.
    found_after: Vec<u64>,
    needless: usize,
}

impl Story<'_> {
    fn play(&self) -> Outcome {
        let mut watchdog = Watchdog::default();
        watchdog.key(START);
        let at = |event: usize| START + self.events[event].0;
        let mut told = [Vec::new(), Vec::new()];
        for (event, (_, what)) in self.events.iter().enumerate() {
            let kind = &mut told[usize::from(*what == Key)];
            let before = kind.last().map_or(0, |(told_at, _)| *told_at);
            kind.push((before.max(at(event) + self.late[event % self.late.len()]), event));
        }
        let end = told.iter().flatten().map(|(told_at, _)| *told_at).max().unwrap_or(START) + 3_000;
        let (mut hook, mut is_gone, mut is_above) = (START, false, false);
        let (mut happened, mut heard) = (0, [0, 0]);
        let mut outcome = Outcome::default();
        for now in (START - 200 + self.first_look..end).step_by(250) {
            while happened < self.events.len() && at(happened) <= now {
                is_gone |= happened == self.gone_from;
                match self.events[happened].1 {
                    Key if is_above => {}
                    Key if !is_gone => hook = at(happened),
                    Key if at(happened) > hook + 200 && outcome.missed.is_none() => {
                        let told_of = |kind: &[(u64, usize)]| {
                            kind.iter().filter(|(_, event)| *event <= happened).map(|(told_at, _)| *told_at).max()
                        };
                        outcome.missed = told_of(&told[0]).max(told_of(&told[1]));
                    }
                    Key => {}
                    window => is_above = window == Above,
                }
                happened += 1;
            }
            // What waits is taken before the timer comes, in the order in which it was told.
            loop {
                let next = |kind: usize| told[kind].get(heard[kind]).filter(|(told_at, _)| *told_at <= now);
                let kind = match (next(0), next(1)) {
                    (None, None) => break,
                    (Some(window), Some(key)) => usize::from(key.0 < window.0),
                    (window, _) => usize::from(window.is_none()),
                };
                let event = told[kind][heard[kind]].1;
                heard[kind] += 1;
                match self.events[event].1 {
                    Key => watchdog.key(at(event)),
                    window => watchdog.came(at(event), window == Above),
                }
            }
            watchdog.was_there(now, is_above);
            if watchdog.look(now, hook) {
                match outcome.missed.take() {
                    Some(told_at) => outcome.found_after.push(now.saturating_sub(told_at)),
                    None => outcome.needless += 1,
                }
                (hook, is_gone) = (now, false);
            }
        }
        outcome
    }

    /// How many hooks were installed that were not needed. Whatever the hook missed has to be found.
    fn check(&self) -> usize {
        let Outcome { missed, found_after, needless } = self.play();
        assert!(
            missed.is_none() && found_after.iter().all(|after| *after <= 1_500),
            "{missed:?}, {found_after:?}: {self:?}"
        );
        let changes = self.events.iter().filter(|(_, what)| *what != Key).count();
        assert!(needless <= changes, "{needless} needless hooks: {self:?}");
        // One is only needless when a key and a window came at the same time, or when it is told very late that a window came or
        // left: what is told within a second after the first look at a key is in time, and that look is up to 250 ms after it.
        let is_tied = self.events.iter().any(|(at, what)| *what != Key && self.events.contains(&(*at, Key)));
        let is_late = self.late.iter().any(|late| *late > 750);
        assert!(needless == 0 || is_tied || is_late, "{needless} needless hooks: {self:?}");
        needless
    }
}

/// Every story of so many events with these times between them, wherever the hook goes, and however late it is told.
/// How many there are, and how many had a needless hook.
fn every_story(length: u32, gaps: &[u64], late: &[Vec<u64>], first_looks: &[u64]) -> (usize, usize) {
    let (mut all, mut needless) = (0, 0);
    for number in 0..(2 * gaps.len()).pow(length) {
        let (mut rest, mut at, mut is_above, mut events) = (number, 0, false, Vec::new());
        for _ in 0..length {
            at += gaps[rest / 2 % gaps.len()];
            events.push((
                at,
                if rest % 2 == 0 {
                    Key
                } else if is_above {
                    Ordinary
                } else {
                    Above
                },
            ));
            is_above ^= rest % 2 == 1;
            rest /= 2 * gaps.len();
        }
        for gone_from in 0..=events.len() {
            for late in late {
                for first_look in first_looks {
                    all += 1;
                    needless +=
                        usize::from(Story { events: &events, gone_from, late, first_look: *first_look }.check() > 0);
                }
            }
        }
    }
    (all, needless)
}

/// Keys so late and windows so late, whichever comes first.
fn both(times: &[u64], length: usize) -> Vec<Vec<u64>> {
    // One time for every place, so that a key and a window can be late by different times.
    let one =
        |number: usize| (0..length).map(|place| times[number / times.len().pow(place as u32) % times.len()]).collect();
    (0..times.len().pow(length as u32)).map(one).collect()
}

/// Whether a key counts as missed is decided by the last key that the hook saw, by what is known of the windows right before
/// it, at the very same time and right after it, and by what was told of them by then. That is the key and three windows, so
/// four events after the hook's last key hold every case. Other keys only matter by what the hook has seen of them and by
/// how many there are. Three events are what a test has the time for; the four, and more for good measure, come below.
#[test]
fn every_missed_key_is_found_however_late_it_is_told() {
    let (all, needless) = every_story(3, &[0, 16, 190, 1_300], &both(&[0, 40, 450, 900], 3), &[0, 130]);
    println!("{all} stories, {needless} with a hook too many");
}

#[test]
#[ignore = "minutes; cargo test --release --test watchdog -- --ignored --nocapture"]
fn every_missed_key_is_found_in_longer_stories() {
    for (length, gaps, late) in [
        (4, &[0, 1, 16, 190, 1_300][..], both(&[0, 40, 450, 900], 4)),
        (5, &[0, 16, 190, 1_300], both(&[0, 450], 5)),
        (6, &[0, 16, 210], both(&[0, 300], 3)),
    ] {
        let (all, needless) = every_story(length, gaps, &late, &[0, 60, 130, 249]);
        println!("{length} events: {all} stories, {needless} with a hook too many");
    }
}

/// Its name, what happens, how late it is told, and whether the hook missed something.
type Known<'a> = (&'a str, &'a [(u64, What)], &'a [u64], bool);

#[test]
fn what_was_not_found_before() {
    // The hook saw its last key 0 ms after the start. Each of these came from a review.
    let stories: [Known; 14] = [
        ("a key and its release long after it", &[(201, Key), (261, Key)], &[0], true),
        ("only the last release", &[(32, Key)], &[0], false),
        ("at the very limit", &[(200, Key)], &[0], false),
        (
            "missed, and such a window a second later",
            &[(210, Key), (230, Key), (1_490, Above), (1_740, Ordinary)],
            &[0],
            true,
        ),
        ("missed, and such a window right after it", &[(208, Key), (224, Above), (704, Ordinary)], &[0], true),
        ("the same, and somebody types there", &[(208, Key), (224, Above), (324, Key), (704, Ordinary)], &[0], true),
        ("only typed there", &[(224, Above), (324, Key), (704, Ordinary)], &[0], false),
        ("told after that window came", &[(208, Key), (224, Above), (704, Ordinary)], &[17, 0], true),
        ("the same at the limit", &[(201, Key), (224, Above), (704, Ordinary)], &[24, 0], true),
        ("only typed there, and told late", &[(224, Above), (240, Key), (704, Ordinary)], &[0, 16], false),
        ("missed right after that window left", &[(224, Above), (704, Ordinary), (720, Key)], &[0], true),
        ("the same, told before its leaving", &[(224, Above), (704, Ordinary), (720, Key)], &[0, 900, 0], true),
        (
            "missed in a moment without such a window, which is told late",
            &[(224, Above), (704, Ordinary), (720, Key), (736, Above)],
            &[0, 900, 0, 900],
            true,
        ),
        (
            "typed there, and two changes before that are told late",
            &[(224, Above), (704, Ordinary), (720, Above), (736, Key), (3_000, Ordinary)],
            &[0, 450, 450, 0, 0],
            false,
        ),
    ];
    for (what, events, late, is_missed) in stories {
        for first_look in (0..250).step_by(10) {
            let story = Story { events, gone_from: 0, late, first_look };
            story.check();
            assert_eq!(!story.play().found_after.is_empty(), is_missed, "{what}: {story:?}");
        }
    }
}

#[test]
fn a_window_whose_leaving_nobody_told_hides_nothing_after_the_last_look_at_it() {
    let mut watchdog = Watchdog::default();
    watchdog.came(10_000, true);
    watchdog.key(10_100);
    watchdog.was_there(10_250, true);
    assert!(!watchdog.look(10_250, 9_000));
    // It left some time before the next look, and the key may have been for the window that followed.
    watchdog.key(10_400);
    let looks = (0..8).map(|look| 10_500 + look * 250);
    let found = looks.map(|now| (now, (watchdog.was_there(now, false), watchdog.look(now, 9_000)).1));
    assert_eq!(found.filter(|(_, is_dead)| *is_dead).map(|(now, _)| now).collect::<Vec<_>>(), [11_500]);
}
