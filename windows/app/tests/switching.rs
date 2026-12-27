mod common;

use common::*;
use winime::worker::{Input, Output};

/// Taps right Ctrl at 0 ms with a window that follows after so long, and says what was shown and when after the
/// key was let go.
fn shown_after(delay: Option<f64>, wait: f64) -> Vec<(i64, u32)> {
    let mut program = Program::new();
    program.windows_take(delay).tap(RIGHT_CTRL).wait(wait);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE)], "asked once, and not again");
    program.shown().into_iter().map(|(at, layout)| (at - 60, layout)).collect()
}

#[test]
fn what_the_window_has_is_shown_once_it_has_what_was_asked_for() {
    // The window has not looked at the request yet when it is read for the first time.
    assert_eq!(shown_after(Some(0.0), 5.0), [(10, CHINESE)]);
    assert_eq!(shown_after(Some(0.015), 5.0), [(20, CHINESE)]);
    assert_eq!(shown_after(Some(1.985), 5.0), [(1990, CHINESE)]);
    assert_eq!(shown_after(Some(2.0), 5.0), [(2000, CHINESE)]);
}

#[test]
fn after_two_seconds_the_layout_that_is_there_is_shown_and_a_later_change_follows() {
    assert_eq!(shown_after(Some(3.3), 5.0), [(2000, ENGLISH), (3300, CHINESE)]);
    assert_eq!(shown_after(None, 60.0), [(2000, ENGLISH)]);
    assert_eq!(shown_after(None, 1.9), []);

    let mut elsewhere = Program::new();
    elsewhere.windows_take(None).tap(RIGHT_CTRL).wait(2.5).window_has(NOTEPAD, Some(0x0411_0411));
    elsewhere.wait(1.0);
    let shown: Vec<u32> = elsewhere.shown().into_iter().map(|(_, layout)| layout).collect();
    assert_eq!(shown, [ENGLISH, 0x0411_0411], "also to a layout nobody asked for");
}

#[test]
fn a_tap_during_a_command_ends_the_wait_of_the_command() {
    let mut program = Program::new();
    program.windows_take(Some(0.3)).send(Input::Switch { slot: "chinese".into(), caller: 1 }).wait(0.01);
    program.tap(LEFT_CTRL).wait(1.0);
    assert_eq!(program.answers(), [(1, false, "another switch came after it".into())]);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE), (NOTEPAD, ENGLISH)]);
}

#[test]
fn another_window_in_front_ends_it() {
    for is_back in [false, true] {
        let mut program = Program::new();
        program.windows_take(Some(0.5)).tap(RIGHT_CTRL).wait(0.1);
        program.bring(EDITOR);
        if is_back {
            program.bring(NOTEPAD);
        }
        program.wait(5.0);
        assert_eq!(program.shown(), [], "the first window is back: {is_back}");
    }
    let mut unnoticed = Program::new();
    unnoticed.windows_take(Some(0.5)).tap(RIGHT_CTRL).bring_quietly(Some(EDITOR));
    unnoticed.wait(5.0);
    assert_eq!(unnoticed.shown(), []);
}

#[test]
fn a_window_that_was_in_front_only_for_a_moment_ends_it_too() {
    let mut program = Program::new();
    program.windows_take(Some(0.5)).tap(RIGHT_CTRL).wait(0.1);
    // Both notices come when the first window is back already.
    program.send(Input::Front(Some(EDITOR))).send(Input::Front(Some(NOTEPAD))).wait(5.0);
    assert_eq!(program.shown(), []);
}

#[test]
fn a_window_that_was_left_is_no_longer_spoken_of() {
    let mut program = Program::new();
    program.windows_take(Some(0.1)).tap(RIGHT_CTRL).wait(0.1);
    assert!(program.is_shown());
    // It was left and came back before that, and the notices come only now.
    program.send(Input::Front(Some(EDITOR)));
    assert!(!program.is_shown());
    program.send(Input::Front(Some(NOTEPAD))).wait(5.0);
    assert!(!program.is_shown());
    program.tap(LEFT_CTRL).wait(1.0).send(Input::Front(None));
    assert!(!program.is_shown(), "no window at all is another one, too");
}

#[test]
fn a_late_notice_of_the_window_in_front_changes_nothing() {
    let mut program = Program::new();
    program.windows_take(Some(0.5)).tap(RIGHT_CTRL).send(Input::Front(Some(NOTEPAD))).wait(5.0);
    assert_eq!(program.shown(), [(560, CHINESE)]);
    program.send(Input::Front(Some(NOTEPAD)));
    assert!(program.is_shown());
}

#[test]
fn a_second_tap_is_a_second_request_and_only_its_outcome_is_shown() {
    let mut program = Program::new();
    program.windows_take(Some(0.3)).tap(RIGHT_CTRL).wait(0.1).tap(LEFT_CTRL).wait(5.0);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE), (NOTEPAD, ENGLISH)]);
    // The window had the US layout when the second tap came, so that is shown at once, before the first request
    // reached it; what the window goes through afterwards is for the tray.
    assert_eq!(program.shown(), [(220, ENGLISH)]);
    let mut slow = Program::new();
    slow.window_has(NOTEPAD, Some(CHINESE));
    slow.windows_take(Some(0.3)).tap(RIGHT_CTRL).tap(LEFT_CTRL).wait(5.0);
    assert_eq!(slow.shown(), [(60, CHINESE), (420, ENGLISH)]);
}

#[test]
fn a_switch_asks_the_window_in_front_and_no_other() {
    let mut program = Program::new();
    program.tap(RIGHT_CTRL).wait(0.1).bring(EDITOR);
    program.tap(RIGHT_CTRL).wait(0.1);
    assert_eq!(program.asked(), [(NOTEPAD, CHINESE), (EDITOR, CHINESE)]);
}

#[test]
fn a_window_that_does_not_take_the_request_is_not_asked_again() {
    let mut program = Program::new();
    program.windows_refuse("access denied");
    program.tap(RIGHT_CTRL).wait(5.0);
    assert_eq!(program.asked().len(), 1);
    assert_eq!(program.shown(), []);
    let logged = |output: &Output| matches!(output, Output::Log(line) if line.contains("access denied"));
    assert!(program.outputs.iter().any(|(_, output)| logged(output)));
}

#[test]
fn a_layout_that_windows_has_unloaded_is_asked_for_by_nobody() {
    // Pinyin was taken out of the list of Windows, and no new list has come yet. A request would take the window to some
    // other language.
    let mut program = Program::new();
    program.windows_unload(&[CHINESE]);
    program.tap(RIGHT_CTRL).wait(5.0).send(Input::Switch { slot: "chinese".into(), caller: 1 });
    assert_eq!((program.asked(), program.shown()), (vec![], vec![]));
    assert_eq!(program.answers(), [(1, false, "Windows has taken its layout away".into())]);
    assert_eq!(program.lists_sources(), 2, "the program is to know it at once");
    let why = "switch to Microsoft Pinyin: Windows has taken its layout away";
    assert_eq!(program.logged().iter().filter(|line| **line == why).count(), 2);
    program.tap(LEFT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, ENGLISH)]);

    // It is back before a list without it ever came.
    program.windows_unload(&[]);
    program.tap(RIGHT_CTRL).wait(1.0);
    assert_eq!(program.asked(), [(NOTEPAD, ENGLISH), (NOTEPAD, CHINESE)]);
}

#[test]
fn without_a_window_in_front_nothing_is_asked() {
    let mut program = Program::new();
    program.bring_quietly(None);
    program.tap(RIGHT_CTRL).wait(5.0).send(Input::Switch { slot: "chinese".into(), caller: 7 });
    assert_eq!((program.asked().len(), program.shown().len()), (0, 0));
    assert_eq!(program.answers(), [(7, false, "no window is in front".into())]);
}

#[test]
fn a_command_goes_the_way_of_a_tap_and_is_answered_once_with_what_was_read() {
    let mut program = Program::new();
    program.windows_take(Some(0.2)).send(Input::Switch { slot: "Chinese".into(), caller: 1 }).wait(0.1);
    assert_eq!(program.answers(), []);
    program.wait(5.0);
    assert_eq!(program.answers(), [(1, true, "Microsoft Pinyin".into())]);
    assert_eq!((program.asked(), program.shown()), (vec![(NOTEPAD, CHINESE)], vec![(200, CHINESE)]));

    let mut stuck = Program::new();
    stuck.windows_take(Some(3.0)).send(Input::Switch { slot: "chinese".into(), caller: 2 }).wait(5.0);
    assert_eq!(stuck.answers(), [(2, false, "US".into())]);

    let mut unreadable = Program::new();
    unreadable.window_has(NOTEPAD, None);
    unreadable.windows_take(None).send(Input::Switch { slot: "chinese".into(), caller: 3 }).wait(5.0);
    assert_eq!(unreadable.answers(), [(3, false, "an unknown layout".into())]);
    assert_eq!(unreadable.shown(), []);
}

#[test]
fn a_command_that_cannot_end_well_says_why() {
    let mut program = Program::new();
    program.windows_take(None).send(Input::Switch { slot: "klingon".into(), caller: 1 });
    program.send(Input::Switch { slot: "chinese".into(), caller: 2 }).wait(0.1);
    program.send(Input::Switch { slot: "english".into(), caller: 3 });
    program.send(Input::Switch { slot: "chinese".into(), caller: 4 }).wait(0.1).bring(EDITOR);
    let answers: Vec<_> = program.answers();
    assert_eq!(
        answers,
        [
            (1, false, "there is no such slot. Slots: english, chinese".into()),
            (2, false, "another switch came after it".into()),
            (3, true, "US".into()),
            (4, false, "another window came to the front".into()),
        ]
    );
}

#[test]
fn the_sources_are_listed_again_once_after_every_switch() {
    let mut program = Program::new();
    program.tap(RIGHT_CTRL).wait(3.0);
    assert_eq!(program.lists_sources(), 1);
    program.windows_take(Some(2.5)).tap(LEFT_CTRL).wait(5.0);
    assert_eq!(program.lists_sources(), 2);
    program.windows_take(None).tap(RIGHT_CTRL).wait(0.1).bring(EDITOR);
    assert_eq!(program.lists_sources(), 3);
}

#[test]
fn the_status_says_how_often_a_window_was_asked() {
    let asked = |program: &mut Program| {
        program.send(Input::Status { caller: 9 });
        let status = program.answers().pop().unwrap().2;
        let line = status.lines().find(|line| line.starts_with("windows were asked for a layout")).unwrap().to_owned();
        line.split(' ').nth(6).unwrap().parse::<usize>().unwrap()
    };
    let mut program = Program::new();
    assert_eq!(asked(&mut program), 0);
    program.tap(RIGHT_CTRL).wait(1.0);
    assert_eq!(asked(&mut program), 1);

    // Not a tap, no window, no layout, and then no such source at all: nothing is asked for.
    program.press(RIGHT_CTRL).wait(1.0).release(RIGHT_CTRL).wait(1.0);
    program.press(RIGHT_CTRL).send(Input::Missed).release(RIGHT_CTRL).wait(1.0);
    program.bring_quietly(None);
    program.tap(RIGHT_CTRL).wait(1.0);
    program.bring(NOTEPAD);
    program.windows_unload(&[CHINESE]);
    program.tap(RIGHT_CTRL).wait(1.0);
    program.send(Input::Sources(Ok(sources()[..1].to_vec()))).tap(RIGHT_CTRL).wait(1.0);
    assert_eq!((asked(&mut program), program.asked().len()), (1, 1));

    // A window that says no was asked all the same, and so was one that a command is for.
    program.windows_refuse("access denied");
    program.tap(LEFT_CTRL).wait(1.0).send(Input::Switch { slot: "english".into(), caller: 1 }).wait(1.0);
    assert_eq!((asked(&mut program), program.asked().len()), (3, 3));
}
