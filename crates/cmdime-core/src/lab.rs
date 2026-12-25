//! The reliability lab: what it types for an input source, what the committed text has to look like for
//! a switch to count as working, and what a run of attempts says.

use crate::json::{Exact, Fields, Json, ReadError, ReadResult, Writer};
use crate::json_choice;
use crate::text;
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

/// What the lab types for one input source. Rows go by source id, not by language: every Chinese
/// source reports zh while pinyin, bopomofo and each Rime schema need other keys and give other text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expectation {
    /// macOS key codes to send, in order, before the commit key.
    pub key_codes: Vec<i64>,
    /// The letters those keys carry on a US layout, for the report.
    pub letters: String,
    /// Sent after the letters so that the input method commits; none for a plain layout.
    pub commit_key: Option<i64>,
    /// The text passes when at least one character is in one of these, both ends included.
    pub accepted: Vec<(u32, u32)>,
    /// A row nobody has run on a real machine yet is not judged.
    pub is_verified: bool,
}

pub const SPACE: i64 = 49;
pub const RETURN: i64 = 36;

/// nihao on a US layout.
const PINYIN_KEYS: [i64; 5] = [45, 34, 4, 0, 31];
const HAN: &[(u32, u32)] = &[(0x4E00, 0x9FFF), (0x3400, 0x4DBF)];
const KANA: &[(u32, u32)] = &[(0x3040, 0x30FF), (0x4E00, 0x9FFF)];
const HANGUL: &[(u32, u32)] = &[(0xAC00, 0xD7A3)];
/// What a plain Latin layout has to give.
const LATIN: &[(u32, u32)] = &[(0x20, 0x7E)];

impl Expectation {
    fn new(key_codes: &[i64], letters: &str, commit_key: Option<i64>, accepted: &[(u32, u32)], is_verified: bool) -> Self {
        Expectation { key_codes: key_codes.to_vec(), letters: letters.to_owned(), commit_key, accepted: accepted.to_vec(), is_verified }
    }

    pub fn pinyin() -> Self {
        Self::new(&PINYIN_KEYS, "nihao", Some(SPACE), HAN, true)
    }
    pub fn japanese() -> Self {
        Self::new(&[0, 34, 32], "aiu", Some(RETURN), KANA, true)
    }
    pub fn korean() -> Self {
        Self::new(&[2, 40, 1], "dks", Some(SPACE), HANGUL, false)
    }
    pub fn keyboard_layout() -> Self {
        Self::new(&PINYIN_KEYS, "nihao", None, LATIN, true)
    }

    /// Whether this is the row of a plain Latin layout, whose text also comes out of any other one.
    pub fn gives_latin(&self) -> bool {
        self.accepted == LATIN
    }

    /// One text the keys give when all is well.
    pub fn example(&self) -> &'static str {
        match &self.accepted[..] {
            HAN => "你好",
            KANA => "あいう",
            HANGUL => "안",
            // With the digit an attempt types after the letters.
            LATIN => "nihao1",
            _ => "",
        }
    }

    /// Whether the text holds at least one character this source should give.
    pub fn accepts(&self, text: &str) -> bool {
        text.chars().any(|c| self.accepted.iter().any(|(first, last)| (*first..=*last).contains(&u32::from(c))))
    }

    /// Why the text is not one this source gives; none when it is.
    pub fn problem(&self, text: &str) -> Option<Failure> {
        match text::trim(text) {
            "" => Some(Failure::ProducedNothing),
            typed if self.accepts(typed) => None,
            typed if typed.is_ascii() => Some(Failure::ProducedLatin),
            _ => Some(Failure::ProducedWrongScript),
        }
    }
}

impl Json for Expectation {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let ranges: Vec<Vec<i64>> = f.need("accepted")?;
        let range = |ends: &Vec<i64>| match ends[..] {
            [first, last] => u32::try_from(first).ok().zip(u32::try_from(last).ok()),
            _ => None,
        };
        let accepted = ranges.iter().map(range).collect::<Option<_>>();
        let accepted = accepted.ok_or_else(|| ReadError::new("should be pairs of code points").within("accepted"))?;
        Ok(Expectation {
            key_codes: f.need("keyCodes")?,
            letters: f.need("letters")?,
            commit_key: f.maybe("commitKeyCode")?,
            accepted,
            is_verified: f.need("isVerified")?,
        })
    }
    fn write(&self) -> Value {
        let accepted: Vec<Vec<i64>> = self.accepted.iter().map(|(first, last)| vec![i64::from(*first), i64::from(*last)]).collect();
        Writer::default()
            .put("keyCodes", &self.key_codes)
            .put("letters", &self.letters)
            .put_some("commitKeyCode", &self.commit_key)
            .put("accepted", &accepted)
            .put("isVerified", &self.is_verified)
            .done()
    }
}

type Row = (&'static str, fn() -> Expectation);

/// The longest prefix that matches wins, so a mode beats the bundle it belongs to.
const INPUT_METHODS: &[Row] = &[
    ("com.apple.inputmethod.SCIM.ITABC", Expectation::pinyin),
    ("com.tencent.inputmethod.wetype.pinyin", Expectation::pinyin),
    // Run 2026-09-24 on macOS 27.0: 29 of 30 composed 你好; the other typed nothing.
    ("com.bytedance.inputmethod.doubaoime.pinyin", Expectation::pinyin),
    ("im.rime.inputmethod.Squirrel.Hans", Expectation::pinyin),
    ("im.rime.inputmethod.Squirrel.Hant", Expectation::pinyin),
    ("dev.ensan.inputmethod.azooKeyMac.Japanese", Expectation::japanese),
    ("com.google.inputmethod.Japanese.base", Expectation::japanese),
    ("com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese", Expectation::japanese),
    ("com.apple.inputmethod.Korean.2SetKorean", Expectation::korean),
];

const KEYBOARD_LAYOUT_PREFIX: &str = "com.apple.keylayout.";

/// The layouts whose letter keys give Latin letters, by the rest of their id. A Cyrillic, Greek, Hebrew
/// or Arabic layout has the same prefix and types its own script, so one that is not here is not judged.
const LATIN_LAYOUTS: &[&str] = &[
    "ABC",
    "ABC-AZERTY",
    "ABC-India",
    "ABC-QWERTZ",
    "Australian",
    "Austrian",
    "Belgian",
    "Brazilian",
    "Brazilian-ABNT2",
    "Brazilian-Pro",
    "British",
    "British-PC",
    "Canadian",
    "Canadian-CSA",
    "CanadianFrench-PC",
    "Colemak",
    "Croatian",
    "Croatian-PC",
    "Czech",
    "Czech-QWERTY",
    "Danish",
    "DVORAK-QWERTYCMD",
    "Dutch",
    "Dvorak",
    "Dvorak-Left",
    "Dvorak-Right",
    "Estonian",
    "Finnish",
    "FinnishExtended",
    "French",
    "French-PC",
    "French-numerical",
    "German",
    "German-DIN-2137",
    "Hungarian",
    "Hungarian-QWERTY",
    "Icelandic",
    "Irish",
    "IrishExtended",
    "Italian",
    "Italian-Pro",
    "LatinAmerican",
    "Latvian",
    "Lithuanian",
    "Maltese",
    "Norwegian",
    "NorwegianExtended",
    "Polish",
    "PolishPro",
    "Portuguese",
    "Romanian",
    "Romanian-Standard",
    "Serbian-Latin",
    "Slovak",
    "Slovak-QWERTY",
    "Slovenian",
    "Spanish",
    "Spanish-ISO",
    "Swedish",
    "Swedish-Pro",
    "SwissFrench",
    "SwissGerman",
    "Turkish",
    "Turkish-QWERTY",
    "Turkish-QWERTY-PC",
    "Turkish-Standard",
    "US",
    "USExtended",
    "USInternational-PC",
    "Vietnamese",
    "Welsh",
];

pub fn is_keyboard_layout(source: &str) -> bool {
    text::starts_with(source, KEYBOARD_LAYOUT_PREFIX)
}

/// Whether this is a letter no Latin layout gives.
pub fn is_letter_of_another_script(c: char) -> bool {
    c.is_alphabetic() && !matches!(c, '\0'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}')
}

/// None for a source no row covers: it is reported, never guessed at.
pub fn expectation_for(source: &str) -> Option<Expectation> {
    if is_keyboard_layout(source) {
        let layout: String = source.graphemes(true).skip(KEYBOARD_LAYOUT_PREFIX.len()).collect();
        return LATIN_LAYOUTS.iter().any(|known| text::same(known, &layout)).then(Expectation::keyboard_layout);
    }
    let rows = INPUT_METHODS.iter().filter(|(prefix, _)| text::starts_with(source, prefix));
    rows.max_by_key(|(prefix, _)| prefix.len()).map(|(_, expectation)| expectation())
}

json_choice! {
    pub enum Failure {
        /// Plain Latin letters: the switch was reported and the user still types English.
        ProducedLatin = "producedLatin",
        /// Text came out, in another script than this source gives.
        ProducedWrongScript = "producedWrongScript",
        ProducedNothing = "producedNothing",
        /// Latin letters, but those an input method shows while it composes: the source before the switch
        /// still has the client.
        LeftComposing = "leftComposing",
    }
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Failure::ProducedLatin => "typed latin letters instead of the slot's language",
            Failure::ProducedWrongScript => "typed text in the wrong script",
            Failure::ProducedNothing => "produced no text at all",
            Failure::LeftComposing => "left the letters in the input method it was to switch away from",
        }
    }
}

/// A failure whose cause has been isolated on a real machine, so that the report says what is known. A
/// guess has no place here.
pub struct KnownIssue {
    pub prefix: &'static str,
    pub failure: Failure,
    pub note: &'static str,
}

pub const KNOWN_ISSUES: &[KnownIssue] = &[
    KnownIssue {
        prefix: "im.rime.inputmethod.Squirrel",
        failure: Failure::ProducedLatin,
        note: "Known, and not caused by CmdIME: measured 2026-09-20 on macOS 27.0. It \
               happens when latin was typed just before the switch, and it happens with \
               CmdIME not running at all, through a plain system selection. Selecting \
               twice, re-activating the app and sending a warm-up key were each tried and \
               none of them fixed it. In a cross-process run that failed 21 times out of \
               40, the text client's own input context named this source as its selected \
               source every time, yet no composition ever reached the client and every \
               letter arrived as committed text. Every identity the system exposes was \
               right; the letters were latin anyway. Reported upstream: \
               https://github.com/rime/squirrel/issues/1179",
    },
    KnownIssue {
        prefix: "com.bytedance.inputmethod.doubaoime",
        failure: Failure::ProducedLatin,
        note: "Known, and not caused by CmdIME: measured 2026-09-25 on macOS 27.0. With latin \
               typed just before the switch, about 4 switches in 100 left Doubao selected while \
               the letters came out latin: 9 of 210 in a Chromium browser, 3 of 60 in TextEdit, \
               and 6 of 60 when a plain system selection was made with CmdIME not involved. \
               Re-activating the app after the switch did not help (150 attempts each way). \
               Whether the cause is in the input method or in macOS is not established yet.",
    },
];

pub fn known_issue(source: &str, failure: Failure) -> Option<&'static KnownIssue> {
    KNOWN_ISSUES.iter().find(|issue| text::starts_with(source, issue.prefix) && issue.failure == failure)
}

/// How an input method is put in its own latin mode, so that the switch under test has to get it out
/// again: the menu bar names the input method while its keys still give Latin letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatinMode {
    pub key_code: i64,
    /// A modifier is tapped, a plain key is pressed.
    pub is_modifier: bool,
}

impl LatinMode {
    /// The Eisu key: alphanumeric in a Japanese input method, on every keyboard.
    pub const JAPANESE: LatinMode = LatinMode { key_code: 102, is_modifier: false };
    /// Left Shift, which most pinyin input methods toggle their English mode with. From English it goes
    /// back to Chinese; the probe catches that and the attempt is repeated.
    pub const PINYIN: LatinMode = LatinMode { key_code: 56, is_modifier: true };

    /// a, then Space: kana mode turns it into あ, pinyin mode commits a Han character.
    pub const PROBE_KEYS: [i64; 2] = [0, SPACE];

    /// By the text the source gives, so that a row nobody has verified gets the same treatment. None
    /// where no way is known, which includes plain layouts.
    pub fn of(source: &str) -> Option<LatinMode> {
        match expectation_for(source)?.accepted {
            accepted if accepted == KANA => Some(Self::JAPANESE),
            accepted if accepted == HAN => Some(Self::PINYIN),
            _ => None,
        }
    }

    /// Whether the probe came out as Latin letters only.
    pub fn holds(probe: &str) -> bool {
        let probe = text::trim(probe);
        probe.is_ascii() && probe.contains('a')
    }
}

impl Json for LatinMode {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(LatinMode { key_code: f.need("keyCode")?, is_modifier: f.need("isModifier")? })
    }
    fn write(&self) -> Value {
        Writer::default().put("keyCode", &self.key_code).put("isModifier", &self.is_modifier).done()
    }
}

/// What one attempt left in the text client.
#[derive(Debug, Clone, Default)]
pub struct Observation {
    /// Before anything was typed; empty in an attempt that counts.
    pub before: String,
    /// What a letter gave in the plain layout the attempt started in. An input method still attached to
    /// the client shows up here, before the slot under test is blamed for it.
    pub baseline: String,
    /// After the keys and the commit key.
    pub text: String,
}

/// Void says something about the run, not about the product, and is repeated instead of counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail(Failure),
    Unjudged(&'static str),
    /// The text is there to see, but the app under test did not make the switch, so it is no result of the app's.
    NotThroughApp(&'static str),
    Void(&'static str),
}

json_choice! {
    /// A verdict without its reason.
    pub enum Outcome {
        Pass = "pass",
        Fail = "fail",
        Unjudged = "unjudged",
        NotThroughApp = "notThroughApp",
        Void = "void",
    }
}

impl Outcome {
    /// Whether the switch worked. None says nothing about it, so the attempt is not in the rate.
    pub fn passed(self) -> Option<bool> {
        match self {
            Outcome::Pass => Some(true),
            Outcome::Fail => Some(false),
            Outcome::Unjudged | Outcome::NotThroughApp | Outcome::Void => None,
        }
    }
}

impl Verdict {
    pub fn write(self) -> Value {
        let (outcome, failure, reason) = match self {
            Verdict::Pass => (Outcome::Pass, None, None),
            Verdict::Fail(failure) => (Outcome::Fail, Some(failure), None),
            Verdict::Unjudged(reason) => (Outcome::Unjudged, None, Some(reason.to_owned())),
            Verdict::NotThroughApp(reason) => (Outcome::NotThroughApp, None, Some(reason.to_owned())),
            Verdict::Void(reason) => (Outcome::Void, None, Some(reason.to_owned())),
        };
        Writer::default().put("kind", &outcome).put_some("failure", &failure).put_some("reason", &reason).done()
    }
}

/// The committed text decides. What the system reports as the current source never does: it has been
/// seen to name one source while another was typing.
pub fn judge(seen: &Observation, expectation: Option<&Expectation>) -> Verdict {
    if !seen.before.is_empty() {
        return Verdict::Void("the text field was not empty before the attempt");
    }
    if seen.baseline.is_empty() {
        return Verdict::Void("the baseline latin source produced nothing");
    }
    if !seen.baseline.is_ascii() {
        return Verdict::Void("the baseline latin source did not produce latin letters");
    }
    let Some(expectation) = expectation else { return Verdict::Unjudged("no expectation covers this input source") };
    if !expectation.is_verified {
        return Verdict::Unjudged("the expectation for this input source has never been verified on a real Mac");
    }
    expectation.problem(&seen.text).map_or(Verdict::Pass, Verdict::Fail)
}

/// The shape of a run's failures. A pass rate alone misleads: one unchanged build gave nine failures in a
/// row and then sixteen passes in a row, and what tells the two rates apart is whether failures come in runs.
#[derive(Debug, Clone, PartialEq)]
pub struct RunShape {
    pub attempts: i64,
    pub failures: i64,
    pub longest_failure_streak: i64,
    pub longest_pass_streak: i64,
    pub clustering: Clustering,
}

impl RunShape {
    /// From whether each judged attempt passed.
    pub fn of(outcomes: &[bool]) -> Self {
        let longest = |value: bool| outcomes.split(|o| *o != value).map(<[bool]>::len).max().unwrap_or(0) as i64;
        RunShape {
            attempts: outcomes.len() as i64,
            failures: outcomes.iter().filter(|passed| !**passed).count() as i64,
            longest_failure_streak: longest(false),
            longest_pass_streak: longest(true),
            clustering: Clustering::of(outcomes),
        }
    }

    pub fn failure_rate(&self) -> f64 {
        if self.attempts == 0 { 0.0 } else { self.failures as f64 / self.attempts as f64 }
    }

    pub fn summary(&self) -> String {
        if self.attempts <= 0 {
            return "no judged attempts".to_owned();
        }
        let percent = (self.failure_rate() * 100.0).round() as i64;
        let mut line = format!("{} attempts, {} failed ({percent}%)", self.attempts, self.failures);
        if self.failures > 0 {
            line += &format!("; longest run of failures {}, of passes {}", self.longest_failure_streak, self.longest_pass_streak);
        }
        format!("{line}. {}", self.clustering.summary())
    }
}

/// Whether failures come independently or in runs: the number of blocks of equal results, against what
/// independent results of the same rate would give. How often a failure follows a failure cannot tell,
/// because at a high failure rate it has no room left to rise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Clustering {
    TooFewFailures(i64),
    /// No pass, so there is no order to read.
    EveryAttemptFailed(i64),
    Clustered {
        runs: i64,
        expected: f64,
    },
    NoPattern {
        runs: i64,
        expected: f64,
    },
}

/// With fewer failures than this the normal approximation behind the test does not hold.
const MINIMUM_FAILURES: i64 = 5;
/// Two standard deviations below the expected count.
const SIGNIFICANT_Z: f64 = -1.96;

impl Clustering {
    pub fn of(outcomes: &[bool]) -> Self {
        let failures = outcomes.iter().filter(|passed| !**passed).count() as i64;
        let passes = outcomes.len() as i64 - failures;
        if passes == 0 {
            return if failures > 0 { Clustering::EveryAttemptFailed(failures) } else { Clustering::TooFewFailures(0) };
        }
        if failures < MINIMUM_FAILURES {
            return Clustering::TooFewFailures(failures);
        }
        let runs = 1 + outcomes.windows(2).filter(|pair| pair[0] != pair[1]).count() as i64;
        let total = outcomes.len() as f64;
        let product = 2.0 * passes as f64 * failures as f64;
        let expected = product / total + 1.0;
        let variance = product * (product - total) / (total * total * (total - 1.0));
        if variance <= 0.0 {
            return Clustering::TooFewFailures(failures);
        }
        let z = (runs as f64 - expected) / variance.sqrt();
        if z <= SIGNIFICANT_Z { Clustering::Clustered { runs, expected } } else { Clustering::NoPattern { runs, expected } }
    }

    pub fn summary(&self) -> String {
        match self {
            Clustering::EveryAttemptFailed(count) => {
                format!("Every one of the {count} attempts failed; there is no passing run to compare against.")
            }
            Clustering::TooFewFailures(0) => "No failures here, which is not the same as none.".to_owned(),
            Clustering::TooFewFailures(count) => format!("Only {count} failures: too few to say whether they come in runs."),
            Clustering::Clustered { runs, expected } => format!(
                "Failures come in blocks: {runs} runs where {expected:.1} would be expected if each attempt stood alone. \
                 A short passing run proves little here."
            ),
            Clustering::NoPattern { runs, expected } => {
                format!("No blocking: {runs} runs against {expected:.1} expected if each attempt stood alone.")
            }
        }
    }
}

impl Json for Clustering {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        let kind: String = f.need("kind")?;
        Ok(match kind.as_str() {
            "everyAttemptFailed" => Clustering::EveryAttemptFailed(f.need("failures")?),
            "clustered" => Clustering::Clustered { runs: f.need("runs")?, expected: f.need::<Exact>("expected")?.0 },
            "noPattern" => Clustering::NoPattern { runs: f.need("runs")?, expected: f.need::<Exact>("expected")?.0 },
            "tooFewFailures" => Clustering::TooFewFailures(f.need("failures")?),
            _ => return Err(ReadError::new(format!("unknown value \"{kind}\"")).within("kind")),
        })
    }
    fn write(&self) -> Value {
        let kind = |kind: &str| Writer::default().put("kind", &kind.to_owned());
        match self {
            Clustering::TooFewFailures(count) => kind("tooFewFailures").put("failures", count),
            Clustering::EveryAttemptFailed(count) => kind("everyAttemptFailed").put("failures", count),
            Clustering::Clustered { runs, expected } => kind("clustered").put("runs", runs).put("expected", &Exact(*expected)),
            Clustering::NoPattern { runs, expected } => kind("noPattern").put("runs", runs).put("expected", &Exact(*expected)),
        }
        .done()
    }
}
