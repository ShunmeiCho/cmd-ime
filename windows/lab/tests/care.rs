mod common;

use std::fs;

use common::Folder;
use lab::care::{Held, Kept, RunFolder, Snapshot, Vigil, added_at_the_end};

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
    assert_eq!(Held { field: None, ..ours }.problem(), None, "a window with one field only");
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
fn whoever_made_the_folder_names_every_document_that_notepad_was_given() {
    let folder = Folder::new("tabs");
    let run = RunFolder::create(&folder.0, "cmdime-run-1").unwrap();
    let guest = RunFolder::borrow(&folder.0, run.path().to_path_buf()).unwrap();
    assert!(run.tabs().is_empty(), "Notepad was not used");
    fs::write(run.path().join("editor.txt"), "x").unwrap();
    fs::create_dir(run.for_notepad()).unwrap();
    fs::write(run.for_notepad().join("b.txt"), "x").unwrap();
    fs::write(guest.for_notepad().join("a.txt"), "x").unwrap();
    assert_eq!(run.tabs(), ["a.txt", "b.txt"]);
    assert!(guest.tabs().is_empty(), "or they would be named twice");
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

#[test]
fn j03_a_decoy_that_was_typed_into_is_still_read_and_shows_it() {
    let text = "do not touch";
    let shown = |shown: &str, decoy| added_at_the_end(shown, text, decoy);
    for decoy in [false, true] {
        assert_eq!(shown("do not touch", decoy).as_deref(), Some(""));
        assert_eq!(shown("do not touch\r", decoy).as_deref(), Some("\r"), "what the program adds");
        assert_eq!(shown("", decoy), None, "not there yet");
        assert_eq!(shown("something else", decoy), None);
    }
    // Notepad puts the cursor in front of the text.
    for typed in ["hdo not touch", "do not touchh", "do not touch ", "do nhot touchdo not touch"] {
        assert_eq!(shown(typed, true).as_deref(), Some(""), "nothing of {typed:?} is taken away");
    }
    assert_eq!(shown("hdo not touch", false), None);
}

#[test]
fn what_a_run_did_not_put_back_is_kept_until_it_is() {
    let folder = Folder::new("kept");
    let kept = || Kept::new(&folder.0);
    assert_eq!((kept().check(), kept().left()), (Ok(()), Ok(None)));
    let modes = [("0804:{one}{a}".to_string(), serde_json::json!({"open": false, "conversion": 0}))];
    let before = Snapshot { source: Some("0409:00000409".into()), modes: modes.into() };
    kept().keep(&Snapshot::default()).unwrap();
    kept().keep(&before).unwrap();
    // Another run must not take the state in between for the one of the user.
    assert!(kept().check().unwrap_err().contains("lab restore"));
    assert_eq!(kept().left(), Ok(Some(before)));
    kept().done().unwrap();
    assert_eq!((kept().check(), kept().left()), (Ok(()), Ok(None)));
    kept().done().expect("it is gone already");

    folder.write("cmdime-before-run.json", "{\"source\":");
    assert!(kept().check().is_err(), "nobody knows what to put back");
    let gone = Kept::new(&folder.0.join("no such folder"));
    assert!(gone.keep(&Snapshot::default()).is_err());
}

#[test]
fn the_input_source_from_before_is_found_again_or_the_run_does_not_start() {
    let sources = ["0804:{one}{a}", "0804:{two}{b}", "0409:00000409", "0804:00000804"].map(str::to_string);
    let before = |source: Option<&str>| {
        let snapshot = Snapshot { source: source.map(str::to_string), ..Snapshot::default() };
        snapshot.before(&sources, |source| source).map(String::as_str)
    };
    assert_eq!(before(Some("0804:{TWO}{B}")), Ok("0804:{two}{b}"));
    assert_eq!(before(Some("0804:00000804")), Ok("0804:00000804"), "a layout, not one of its services");
    assert!(before(Some("0804:{gone}{c}")).unwrap_err().contains("not to be found"));
    // It may be a service on a layout that is known, and nobody can say which.
    assert!(before(None).unwrap_err().contains("cannot be named"));
}
