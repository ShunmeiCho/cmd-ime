//! keyboardctl source, called the way im-select and macism are.

use cmdime_core::model::InputSource;
use cmdime_core::source_command::*;

const ABC: &str = "com.apple.keylayout.ABC";
const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";

fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_owned).collect()
}

fn select(source: &str, wait_ms: Option<i64>) -> Request {
    Request::Select { source: source.to_owned(), wait_ms }
}

#[test]
fn arguments_read_or_select() {
    for (line, request) in [
        ("", Request::Read),
        ("--json", Request::Read),
        ("current", Request::Read),
        ("current com.example.x", Request::Read),
        ("select", Request::Read),
        ("com.example.x", select("com.example.x", None)),
        ("select com.example.x", select("com.example.x", None)),
        ("--quiet com.example.x 150", select("com.example.x", Some(150))),
        ("com.example.x --select-only -5", select("com.example.x", Some(0))),
        ("com.example.x soon", select("com.example.x", None)),
        ("com.example.x 1.5 20", select("com.example.x", None)),
        ("com.example.x +7", select("com.example.x", Some(7))),
        ("com.example.x 99999999999999999999", select("com.example.x", None)),
        ("select current", select("current", None)),
    ] {
        assert_eq!(parse(&words(line)), request, "{line}");
    }
}

#[test]
fn a_child_that_only_selects_reads_back_as_that() {
    let arguments = select_only_arguments(PINYIN);
    assert_eq!(arguments[0], "source");
    assert_eq!(parse(&arguments[1..]), select(PINYIN, None));
    assert!(arguments.iter().any(|a| a == SELECT_ONLY));
    assert!(arguments.iter().filter(|a| a.starts_with("--")).all(|flag| FLAGS.contains(&flag.as_str())));
}

#[test]
fn an_id_has_a_dot_and_is_no_command() {
    let commands = words("scan source app.rule");
    for (word, is_id) in
        [(ABC, true), ("scan", false), ("scn", false), ("app.rule", false), ("-x.y", false), ("--a.b", false), (".", true), ("", false)]
    {
        assert_eq!(looks_like_source(word, &commands), is_id, "{word}");
    }
}

#[test]
fn a_refusal_says_what_to_do_next() {
    let (selectable, keyboard) = (words("a.b c.d"), words("a.b"));
    assert_eq!(rejection("a.b", &selectable, &keyboard, true), None);
    assert_eq!(rejection("c.d", &selectable, &keyboard, true), Some(Rejection::NotAKeyboardSource));
    assert_eq!(rejection("e.f", &selectable, &keyboard, true), Some(Rejection::InstalledButNotEnabled));
    assert_eq!(rejection("e.f", &selectable, &keyboard, false), Some(Rejection::Unknown));
    let words = |rejection: Rejection| rejection.message("e.f");
    assert!(words(Rejection::Unknown).contains("keyboardctl scan"));
    assert!(words(Rejection::InstalledButNotEnabled).contains("System Settings"));
    assert!(Rejection::ALL.iter().all(|r| words(*r).contains("\"e.f\"")));
}

fn source(id: &str, language: &str) -> InputSource {
    InputSource { id: id.into(), name: id.into(), languages: vec![language.into()], is_selectable: true }
}

#[test]
fn the_kana_key_goes_first_only_where_it_may() {
    let google = source("com.google.inputmethod.Japanese.base", "ja");
    let abc = source(ABC, "en");
    let of = |current: Option<&InputSource>, can_post, line: &str| step(&google, current, &[], can_post, &words(line));
    assert_eq!(of(Some(&google), true, ""), Step::AlreadyCurrent);
    assert_eq!(of(Some(&abc), true, ""), Step::Select { posts_kana: true });
    assert_eq!(of(Some(&abc), false, ""), Step::NeedsAccessibility);
    assert_eq!(of(Some(&abc), false, "--select-only"), Step::Select { posts_kana: false });
    assert_eq!(step(&abc, None, &[], false, &[]), Step::Select { posts_kana: false });
}

#[test]
fn a_selection_is_repeated_only_while_nothing_else_moved_it() {
    for (current, previous, again) in [
        (Some(PINYIN), Some(ABC), false),
        (Some(ABC), Some(ABC), true),
        (Some("x.y"), Some(ABC), false),
        (Some(ABC), None, false),
        (None, Some(ABC), true),
        (None, None, true),
    ] {
        assert_eq!(should_retry(current, PINYIN, previous), again, "{current:?} {previous:?}");
    }
}

#[test]
fn an_accent_written_either_way_is_the_same_id() {
    let (composed, decomposed) = ("caf\u{E9}.im", "cafe\u{301}.im");
    assert!(!should_retry(Some(composed), decomposed, None));
    assert_eq!(rejection(composed, &words(decomposed), &words(decomposed), false), None);
}
