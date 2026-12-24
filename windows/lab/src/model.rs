//! The raw record of one attempt, and the names the judgement uses.
//!
//! Raw fields are optional on purpose. A field that is absent or has the wrong type reads as
//! None, and the judge calls that attempt undecided; it never guesses the missing part.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).ok())
}

/// How the switch was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Path {
    /// WM_INPUTLANGCHANGEREQUEST posted to the foreground window.
    A,
    /// ITfInputProcessorProfileMgr::ActivateProfile.
    B,
    /// B, then A.
    C,
    /// The system's own switching keys. Nothing is called, so nothing reports success.
    #[serde(rename = "control")]
    Control,
    /// The product, triggered from outside through its own keyboard hook.
    #[serde(rename = "product")]
    Product,
    /// Self test: the tool claims a switch and makes none.
    #[serde(rename = "not_switched")]
    NotSwitched,
    /// Self test: the target was selected beforehand and nothing is switched.
    #[serde(rename = "held")]
    Held,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextResult {
    Invalid,
    Undecided,
    Old,
    Correct,
    FirstKeyLeak,
    Empty,
    Other,
}

impl TextResult {
    pub const ALL: [TextResult; 7] = [
        TextResult::Invalid,
        TextResult::Undecided,
        TextResult::Old,
        TextResult::Correct,
        TextResult::FirstKeyLeak,
        TextResult::Empty,
        TextResult::Other,
    ];

    pub fn decidable(self) -> bool {
        !matches!(self, TextResult::Invalid | TextResult::Undecided)
    }

    /// The text shows which input source produced it.
    pub fn names_a_language(self) -> bool {
        matches!(self, TextResult::Old | TextResult::Correct | TextResult::FirstKeyLeak)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallResult {
    None,
    Ok,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateResult {
    NotTarget,
    Partial,
    Target,
}

/// What a state that is not the target looks like instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffTarget {
    /// Still the source.
    Old,
    /// Neither the source nor the target.
    Third,
    /// The right input source, but its internal mode differs.
    Mode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judged {
    pub text: TextResult,
    pub call: CallResult,
    pub state: StateResult,
}

/// One reading of the target thread. null means "could not be read"; a key that is absent makes
/// the whole reading missing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StateReading {
    #[serde(deserialize_with = "Option::deserialize")]
    pub hkl: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub tsf: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub mode: Option<String>,
    /// Everything else that was read, for people; the judge does not look at it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub interactive: bool,
    pub tool_elevated: bool,
    /// The target window runs at a higher integrity level than the tool.
    pub target_elevated: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Baseline {
    /// What the baseline keys produced on the source; null when nothing was typed or nothing
    /// could be read back.
    #[serde(deserialize_with = "Option::deserialize")]
    pub text: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub state: Option<StateReading>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub api: String,
    /// The raw return value: BOOL for PostMessageW, HRESULT for ActivateProfile, as 0x… hex.
    pub ret: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    pub at_us: u64,
    pub done_us: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyEvent {
    pub scan: String,
    pub up: bool,
    pub at_us: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FocusCheck {
    pub step: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_us: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadBack {
    pub at_us: u64,
    pub ok: bool,
    /// Only what appeared after the switch.
    #[serde(deserialize_with = "Option::deserialize")]
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Commit {
    pub confirmed: bool,
    pub by: String,
}

/// The measured half of an "end" line. Self-test groups store the same thing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Raw {
    #[serde(default, deserialize_with = "lenient")]
    pub session: Option<Session>,
    #[serde(default, deserialize_with = "lenient")]
    pub baseline: Option<Baseline>,
    #[serde(default, deserialize_with = "lenient")]
    pub calls: Option<Vec<Call>>,
    #[serde(default, deserialize_with = "lenient")]
    pub state_before: Option<StateReading>,
    #[serde(default, deserialize_with = "lenient")]
    pub state_after: Option<StateReading>,
    #[serde(default, deserialize_with = "lenient")]
    pub keys: Option<Vec<KeyEvent>>,
    #[serde(default, deserialize_with = "lenient")]
    pub events_expected: Option<u32>,
    #[serde(default, deserialize_with = "lenient")]
    pub events_injected: Option<u32>,
    #[serde(default, deserialize_with = "lenient")]
    pub commit_at_us: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub focus: Option<Vec<FocusCheck>>,
    #[serde(default, deserialize_with = "lenient")]
    pub reads: Option<Vec<ReadBack>>,
    #[serde(default, deserialize_with = "lenient")]
    pub commit: Option<Commit>,
    /// Composition messages, own window only. Kept for people.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub composition: Option<Vec<Value>>,
}

/// Written before anything is done for the attempt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartRow {
    pub kind: String,
    pub attempt: String,
    pub batch: String,
    pub boot: String,
    pub at: String,
    pub exe_sha256: String,
    pub protocol: u32,
    pub cell: String,
    pub path: Path,
    pub host: String,
    pub pair: String,
    pub start: String,
    pub interval_ms: u32,
}

/// Written when the attempt is over. The cell is repeated so that a torn start line can still be
/// charged to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndRow {
    pub kind: String,
    pub attempt: String,
    pub protocol: u32,
    pub cell: String,
    pub at: String,
    #[serde(flatten)]
    pub raw: Raw,
    pub judged: Judged,
}
