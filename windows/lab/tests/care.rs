mod common;

use std::fs;

use common::Folder;
use lab::care::{Held, RunFolder, Snapshot, Source, Started, Vigil};
use lab::clock::Stamp;

#[test]
fn a_person_who_was_noticed_stays_noticed() {
    let mut vigil = Vigil::begin(Some((5, 5))).unwrap();
    assert_eq!(vigil.look(Some((5, 5)), None), None);
    assert_eq!(vigil.look(Some((6, 5)), None).as_deref(), Some("the mouse moved"));
    assert!(vigil.look(Some((5, 5)), None).is_some(), "the mouse is back where it was");

    let mut vigil = Vigil::begin(Some((5, 5))).unwrap();
    let key = Some("a key was pressed".to_string());
    assert_eq!(vigil.look(Some((5, 5)), key.clone()), key);
    assert_eq!(vigil.look(Some((9, 9)), None), key, "the first reason stays");

    let mut vigil = Vigil::begin(Some((5, 5))).unwrap();
    assert!(vigil.look(None, None).is_some(), "a mouse that cannot be found may have moved");
}

#[test]
fn nothing_begins_when_the_mouse_cannot_be_watched() {
    assert!(Vigil::begin(None).unwrap_err().contains("mouse"));
}

#[test]
fn j03_whatever_changes_is_a_reason_to_press_nothing() {
    let ours = Held { window: true, control: true, document: true, field: Some(true) };
    assert_eq!(ours.problem(), None);
    assert_eq!(Held { field: None, ..ours }.problem(), None, "the cheap check does not look at it");
    let changed = [
        Held { window: false, ..ours },
        Held { control: false, ..ours },
        Held { document: false, ..ours },
        Held { field: Some(false), ..ours },
    ];
    let mut reasons = changed.map(|held| held.problem().expect("a reason")).to_vec();
    reasons.dedup();
    assert_eq!(reasons.len(), 4, "{reasons:?}");
}

#[test]
fn j03_only_a_program_started_by_the_run_is_looked_at() {
    let launch = Stamp(1_000_000_000);
    let started = |program: &str, us: i64| Started { program: program.into(), time: Stamp(launch.0 + us) };
    assert!(started("msedge.exe", 300_000).may_be_ours("msedge.exe", launch));
    assert!(started("Notepad.exe", 0).may_be_ours("notepad.exe", launch));
    assert!(started("Code.exe", -100_000).may_be_ours("Code.exe", launch), "the clocks differ a little");
    assert!(!started("msedge.exe", -100_001).may_be_ours("msedge.exe", launch), "the browser of the user");
    assert!(!started("chrome.exe", 300_000).may_be_ours("msedge.exe", launch), "another program");
}

#[test]
fn only_a_folder_that_was_made_here_is_deleted() {
    let folder = Folder::new("run-folder");
    let run = RunFolder::create(&folder.0, "cmdime-run-1").unwrap();
    fs::write(run.path().join("document.txt"), "x").unwrap();
    assert!(RunFolder::create(&folder.0, "cmdime-run-1").is_err(), "it was there before");

    let borrowed = RunFolder::borrow(&folder.0, run.path().to_path_buf()).unwrap();
    assert_eq!(borrowed.path(), run.path());
    borrowed.remove().unwrap();
    assert!(run.path().join("document.txt").exists(), "another process made it");
    run.remove().unwrap();
    assert!(!run.path().exists());
}

#[test]
fn only_the_folder_of_a_run_is_borrowed() {
    let folder = Folder::new("borrowed");
    fs::create_dir(folder.0.join("cmdime-run-1")).unwrap();
    fs::create_dir(folder.0.join("documents")).unwrap();
    let borrow = |name: &str| RunFolder::borrow(&folder.0, folder.0.join(name));
    assert!(borrow("cmdime-run-1").is_ok());
    for name in ["documents", "cmdime-run-2", "cmdime-run-1/..", "", "documents/cmdime-run-1"] {
        assert!(borrow(name).is_err(), "{name}");
    }
    let elsewhere = RunFolder::borrow(&folder.0.join("documents"), folder.0.join("cmdime-run-1"));
    assert!(elsewhere.is_err(), "not where the runs of this tool are");
}

struct Known(&'static str, Option<&'static str>, bool);

impl Source for Known {
    fn id(&self) -> &str {
        self.0
    }
    fn hkl(&self) -> Option<String> {
        self.1.map(str::to_string)
    }
    fn is_service(&self) -> bool {
        self.2
    }
}

#[test]
fn the_input_source_from_before_is_found_again_or_the_run_does_not_start() {
    let services = [
        Known("0804:{one}{a}", Some("0x08040804"), true),
        Known("0804:{two}{b}", Some("0x08040804"), true),
        Known("0409:00000409", Some("0x04090409"), false),
        Known("0804:00000804", Some("0x08040804"), false),
    ];
    let before = |source: Option<&str>, hkl: Option<&str>| {
        let text = |value: Option<&str>| value.map(str::to_string);
        let snapshot = Snapshot { source: text(source), hkl: text(hkl), ..Snapshot::default() };
        snapshot.before(&services).map(|found| found.0)
    };
    assert_eq!(before(Some("0804:{TWO}{B}"), Some("0x08040804")), Ok("0804:{two}{b}"));
    assert_eq!(before(None, Some("0x04090409")), Ok("0409:00000409"));
    assert_eq!(before(None, Some("0x08040804")), Ok("0804:00000804"), "a layout, not one of its services");
    assert!(before(Some("0804:{gone}{c}"), Some("0x08040804")).is_err(), "another service would be a guess");
    assert!(before(None, Some("0x04110411")).is_err());
    assert!(before(None, None).is_err());
}
