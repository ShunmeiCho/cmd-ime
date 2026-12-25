//! Bringing a test window to the front: what comes before the mouse event that this may take, and what is made
//! of a focus that the window loses on the way.

mod common;

use std::time::Duration;

use common::mock::{Event, Mock};
use common::{calibrated, pinyin_pair, protocol};
use lab::batch::Blocked;
use lab::care::{Front, Purpose, bring_to_front};
use lab::engine::{Halt, Trial, attempt};
use lab::judge::{Expect, judge, lost_focus};
use lab::model::{FOCUS_LOST, Path, Start, TextResult};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Look(bool),
    Nudge,
    Ask,
}

/// When the system lets the tool choose the window in front.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Grants {
    /// Only right after it made the last input.
    #[default]
    AfterANudge,
    Always,
    Never,
}

/// A desktop with the test window, a window of somebody else, and one that may push itself in front.
#[derive(Clone, Debug, Default)]
struct Desktop {
    grants: Grants,
    /// The test window is in front.
    ours: bool,
    /// So many milliseconds after the test window came to the front another one takes it, and for how long.
    popup: Option<(u32, u32)>,
    /// Milliseconds since it came to the front.
    since: Option<u32>,
    noted: Vec<Value>,
    /// Somebody is there from this look on.
    person_at: Option<usize>,
    /// And gone again at the next one.
    leaves: bool,
    acts: Vec<Act>,
}

impl Desktop {
    fn gets_it(&mut self) {
        self.ours = true;
        self.noted.push(json!({"kind": "focus_gained"}));
    }
    fn loses_it(&mut self) {
        self.ours = false;
        self.noted.push(json!({"kind": FOCUS_LOST}));
    }
    fn count(&self, wanted: Act) -> usize {
        self.acts.iter().filter(|act| **act == wanted).count()
    }
}

impl Front for Desktop {
    fn forget(&mut self) {
        self.noted.clear();
    }
    fn lost_it(&mut self) -> bool {
        lost_focus(&std::mem::take(&mut self.noted))
    }
    fn in_front(&mut self) -> bool {
        self.ours
    }
    fn alone(&mut self) -> Result<(), Blocked> {
        let looks = self.acts.iter().filter(|act| matches!(act, Act::Look(_))).count();
        let there = self.person_at.is_some_and(|at| looks == at || looks > at && !self.leaves);
        self.acts.push(Act::Look(!there));
        if there { Err(Blocked::Human("the mouse moved".into())) } else { Ok(()) }
    }
    fn nudge(&mut self) {
        self.acts.push(Act::Nudge);
    }
    fn ask(&mut self) {
        let granted = match self.grants {
            Grants::AfterANudge => self.acts.last() == Some(&Act::Nudge),
            Grants::Always => true,
            Grants::Never => false,
        };
        self.acts.push(Act::Ask);
        if granted && !self.ours {
            self.gets_it();
            self.since.get_or_insert(0);
        }
    }
    fn wait(&mut self, time: Duration) {
        for _ in 0..time.as_millis() {
            let Some(since) = &mut self.since else { return };
            *since += 1;
            let now = *since;
            match self.popup {
                Some((from, _)) if now == from && self.ours => self.loses_it(),
                Some((from, length)) if now == from + length && !self.ours => self.gets_it(),
                _ => {}
            }
        }
    }
}

/// The window comes to the front, is watched for 300 ms, and one attempt is made in it. Gives the keys that were
/// pressed, and what the attempt showed when nothing stopped it.
fn open_and_type(desktop: &mut Desktop) -> (usize, Result<TextResult, Blocked>) {
    let protocol = protocol();
    if let Err(blocked) = bring_to_front(desktop, Purpose::Typing) {
        return (0, Err(blocked));
    }
    desktop.wait(Duration::from_millis(300));
    // What the window noted is still there for the checks of the attempt.
    let noted = std::mem::take(&mut desktop.noted);
    let mut desk = Mock {
        source: "latin".into(),
        messages: noted,
        lose_focus_at: (!desktop.ours).then_some(0),
        ..Mock::default()
    };
    let pair = pinyin_pair(&protocol);
    let trial = Trial { path: Path::Both, pair, start: Start::Typed, delay_ms: 200, native_mode: None };
    let ended = attempt(&mut desk, &protocol, &trial);
    let keys = desk.log.iter().filter(|event| matches!(event, Event::Press(_))).count();
    let expect = Expect::new(&protocol, trial.path, trial.start, "lab", pair, calibrated());
    let shown = ended.map(|raw| judge(&raw, &expect).text).map_err(|halt| match halt {
        Halt::Focus(_, why) => Blocked::Focus(why),
        Halt::Human(why) => Blocked::Human(why),
    });
    (keys, shown)
}

/// The popup takes the focus and gives it back, or keeps it. The last ones come while the window is watched.
#[test]
fn j03_a_focus_that_is_lost_right_after_the_window_got_the_front_ends_the_run() {
    for from in (1..=100).chain([150, 299]) {
        for length in [1, 20, 60, 1000] {
            let mut desktop = Desktop { popup: Some((from, length)), ..Desktop::default() };
            let (keys, shown) = open_and_type(&mut desktop);
            let what = format!("after {from} ms for {length} ms: {shown:?}, {:?}", desktop.acts);
            assert!(matches!(shown, Err(Blocked::Focus(_))), "it went on: {what}");
            assert_eq!(keys, 0, "{what}");
            assert_eq!(desktop.count(Act::Nudge), 1, "it was fetched back: {what}");
        }
    }
}

#[test]
fn j03_what_the_window_noted_before_it_was_brought_to_the_front_was_the_tool_itself() {
    let lost = || json!({"kind": FOCUS_LOST});
    let desktops = [
        Desktop::default(),
        Desktop { noted: vec![lost()], ..Desktop::default() },
        // It got the front by itself when the window before it was closed.
        Desktop { noted: vec![lost(), json!({"kind": "focus_gained"})], ours: true, ..Desktop::default() },
    ];
    for mut desktop in desktops {
        let (keys, shown) = open_and_type(&mut desktop);
        assert_eq!((keys, shown), (10, Ok(TextResult::Correct)), "{desktop:?}");
    }
}

#[test]
fn j03_a_look_for_a_person_comes_right_before_every_mouse_event() {
    for purpose in [Purpose::Typing, Purpose::PuttingBack { by_itself: true }] {
        let mut desktop = Desktop { grants: Grants::Never, ..Desktop::default() };
        let refused = bring_to_front(&mut desktop, purpose);
        assert!(matches!(refused, Err(Blocked::Focus(_))), "{refused:?}");
        assert_eq!(desktop.count(Act::Nudge), 8, "{purpose:?}");
        for (at, _) in desktop.acts.iter().enumerate().filter(|(_, act)| **act == Act::Nudge) {
            assert_eq!(desktop.acts[..at].last(), Some(&Act::Look(true)), "{purpose:?}: {:?}", desktop.acts);
        }
    }
}

#[test]
fn j03_no_mouse_event_is_injected_after_somebody_came() {
    for (at, leaves) in (0..8).flat_map(|at| [(at, false), (at, true)]) {
        let desktop = Desktop { grants: Grants::Never, person_at: Some(at), leaves, ..Desktop::default() };
        let mut typing = desktop.clone();
        let stopped = bring_to_front(&mut typing, Purpose::Typing);
        assert_eq!(stopped, Err(Blocked::Human("the mouse moved".into())));
        assert_eq!((typing.count(Act::Nudge), typing.acts.last()), (at, Some(&Act::Look(false))), "{:?}", typing.acts);

        // The state from before is put back all the same, but without another one.
        let mut back = desktop.clone();
        let refused = bring_to_front(&mut back, Purpose::PuttingBack { by_itself: true });
        assert!(matches!(&refused, Err(Blocked::Focus(why)) if why.contains("the mouse moved")), "{refused:?}");
        assert_eq!((back.count(Act::Nudge), back.count(Act::Ask)), (at, 8), "{:?}", back.acts);
    }
}

#[test]
fn j03_nothing_is_injected_any_more_after_a_run_had_to_stop() {
    let stops = [
        Ok(Err(Blocked::Focus("another window is in front".into()))),
        Ok(Err(Blocked::Human("the mouse moved".into()))),
        // For instance when the attempt that lost the focus cannot be written to the disk.
        Ok(Err(Blocked::Unavailable("the disk is full".into()))),
        Err(Box::new("a fault of the tool") as Box<dyn std::any::Any + Send>),
    ];
    for ended in &stops {
        for (ours, grants, comes) in [
            (true, Grants::Never, true),
            (false, Grants::Always, true),
            (false, Grants::AfterANudge, false),
            (false, Grants::Never, false),
        ] {
            let mut desktop = Desktop { ours, grants, ..Desktop::default() };
            let brought = bring_to_front(&mut desktop, Purpose::after(ended));
            assert_eq!((desktop.count(Act::Nudge), brought.is_ok()), (0, comes), "{ended:?}: {:?}", desktop.acts);
            assert_eq!(desktop.count(Act::Ask) > 0, !ours, "it is asked for without one: {:?}", desktop.acts);
        }
    }
    for code in [0, 1] {
        let mut desktop = Desktop::default();
        assert_eq!(bring_to_front(&mut desktop, Purpose::after(&Ok(Ok(code)))), Ok(()), "it came to its end");
        assert_eq!(desktop.acts, [Act::Look(true), Act::Nudge, Act::Ask]);
    }
}

#[test]
fn a_window_that_is_in_front_is_left_alone() {
    for purpose in
        [Purpose::Typing, Purpose::PuttingBack { by_itself: true }, Purpose::PuttingBack { by_itself: false }]
    {
        let mut desktop = Desktop { ours: true, ..Desktop::default() };
        assert_eq!((bring_to_front(&mut desktop, purpose), desktop.acts), (Ok(()), Vec::new()));
    }
}

/// The checks that follow take over at once.
#[test]
fn a_window_that_came_to_the_front_is_not_waited_for_any_longer() {
    let mut desktop = Desktop::default();
    assert_eq!((bring_to_front(&mut desktop, Purpose::Typing), desktop.since), (Ok(()), Some(10)));
}
