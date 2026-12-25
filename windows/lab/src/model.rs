//! The stored record of an attempt, and the three columns it is judged by.
//!
//! Field names and values are those of the project's acceptance check, which reads the same files
//! without using this code. The check is written in Chinese, and so are the values.
//!
//! The measured fields are optional on purpose. One that is absent or has the wrong type reads as
//! None, and the judge calls that attempt undecided; it never guesses the missing part.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::clock::Stamp;

fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).ok())
}

/// Like lenient, one check at a time: what is missing in one of them does not hide what another says.
fn checks<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<FocusCheck>>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let read = |check: &Value| FocusCheck::deserialize(check).unwrap_or_default();
    Ok(value.as_array().map(|checks| checks.iter().map(read).collect()))
}

/// Like lenient, one reading at a time. A value that is no text was not read.
fn readings<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Reading>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let text = |(key, value): (&String, &Value)| Some((key.clone(), value.as_str()?.to_string()));
    Ok(value.as_object().map(|values| values.iter().filter_map(text).collect()))
}

/// How the switch was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Path {
    /// WM_INPUTLANGCHANGEREQUEST posted to the foreground window.
    #[serde(rename = "甲")]
    Message,
    /// ITfInputProcessorProfileMgr::ActivateProfile.
    #[serde(rename = "乙")]
    Profile,
    /// The profile, then the message.
    #[serde(rename = "丙")]
    Both,
    /// The system's own switching keys. Nothing is called, so nothing reports success.
    #[serde(rename = "对照")]
    Control,
    /// The product, triggered from outside through its own keyboard hook.
    #[serde(rename = "产品")]
    Product,
    /// Self test: the tool claims a switch and makes none.
    #[serde(rename = "假切")]
    Pretended,
    /// Self test: the target was selected beforehand and nothing is switched.
    #[serde(rename = "预切")]
    Preset,
}

/// What the source was doing before the switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Start {
    /// The source's baseline keys were typed just before.
    #[serde(rename = "刚打过拉丁字母")]
    Typed,
    /// Nothing was typed since the text field was created.
    #[serde(rename = "没打过")]
    Fresh,
    /// As typed, and the target was left in its internal latin mode beforehand.
    #[serde(rename = "输入法停在内部英文模式")]
    LatinMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TextResult {
    #[serde(rename = "无效")]
    Invalid,
    #[serde(rename = "判不了")]
    Undecided,
    #[serde(rename = "旧语言")]
    Old,
    #[serde(rename = "正确")]
    Correct,
    #[serde(rename = "首键漏出")]
    FirstKeyLeak,
    #[serde(rename = "没出字")]
    Empty,
    #[serde(rename = "别的文字")]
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
pub enum CallResult {
    #[serde(rename = "没有调用")]
    None,
    #[serde(rename = "成功")]
    Ok,
    #[serde(rename = "被拒")]
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StateResult {
    #[serde(rename = "不是目标")]
    NotTarget,
    #[serde(rename = "读不全")]
    Partial,
    #[serde(rename = "是目标")]
    Target,
}

/// What a state that is not the target looks like instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OffTarget {
    /// Still the source.
    #[serde(rename = "旧的")]
    Old,
    /// Neither the source nor the target.
    #[serde(rename = "第三种")]
    Third,
    /// The right input source, but its internal mode differs.
    #[serde(rename = "内部英文模式")]
    Mode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judged {
    #[serde(rename = "typing")]
    pub text: TextResult,
    pub call: CallResult,
    #[serde(rename = "pre_state")]
    pub state: StateResult,
}

impl Judged {
    /// It belongs to the wide N: the call succeeded and the text names a language.
    pub fn counts_as_wide(&self) -> bool {
        self.call == CallResult::Ok && self.text.names_a_language()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    /// A keyboard layout: only the HKL says which one is active.
    #[serde(rename = "layout")]
    Layout,
    /// A text service: HKL, TSF identity and internal mode are three separate readings.
    #[serde(rename = "ime")]
    Tip,
}

/// One reading of the target thread, under the keys hkl, tsf and mode. A key that is absent was
/// never asked for; one that could not be read says so.
pub type Reading = BTreeMap<String, String>;

pub const UNREAD: &str = "读不到";
/// What the own test window writes into `composition` when it loses the focus, however soon it is back.
pub const FOCUS_LOST: &str = "focus_lost";

pub fn reading(hkl: Option<String>, tsf: Option<String>, mode: Option<String>) -> Reading {
    let named = [("hkl", hkl), ("tsf", tsf), ("mode", mode)];
    named.into_iter().map(|(key, value)| (key.to_string(), value.unwrap_or_else(|| UNREAD.into()))).collect()
}

/// The value read under a key, when there is one.
pub fn known<'a>(reading: &'a Reading, key: &str) -> Option<&'a str> {
    reading.get(key).map(String::as_str).filter(|value| *value != UNREAD)
}

/// Where an attempt belongs, in every file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dims {
    pub id: String,
    pub version: String,
    pub path: Path,
    pub source: String,
    pub target: String,
    pub host: String,
    pub state: Start,
    /// Milliseconds between the switch and the first key.
    pub delay: u32,
}

pub const PERMISSION_NOT_ABOVE: &str = "target not above tool";
pub const PERMISSION_TARGET_ABOVE: &str = "target above tool";

/// What had the focus at one step.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FocusCheck {
    #[serde(default, deserialize_with = "lenient")]
    pub step: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub ok: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub window: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub control: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub document: Option<String>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub time: Option<Stamp>,
}

impl FocusCheck {
    pub fn is_complete(&self) -> bool {
        let named = [&self.step, &self.window, &self.control, &self.document];
        self.ok.is_some() && named.into_iter().all(Option::is_some)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub api: String,
    /// Hexadecimal, exactly as it came back.
    pub ret: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    pub time: Stamp,
    pub done: Stamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadBack {
    pub time: Stamp,
    pub ok: bool,
    /// Only what appeared after the switch; empty when the read failed.
    pub text: String,
}

/// The measured half of a 结束 line. The groups of the self test store the same thing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Raw {
    #[serde(default, deserialize_with = "lenient")]
    pub permission: Option<String>,
    #[serde(default, deserialize_with = "checks")]
    pub focus: Option<Vec<FocusCheck>>,
    /// What the baseline keys produced on the source; empty when nothing could be read.
    #[serde(default, deserialize_with = "lenient")]
    pub baseline_text: Option<String>,
    #[serde(default, deserialize_with = "readings")]
    pub baseline_state: Option<Reading>,
    /// What each call returned, in the order of the calls.
    #[serde(default, deserialize_with = "lenient")]
    pub returns: Option<Vec<String>>,
    #[serde(default, deserialize_with = "readings")]
    pub pre: Option<Reading>,
    #[serde(default, deserialize_with = "readings")]
    pub post: Option<Reading>,
    /// One per key of the probe.
    #[serde(default, deserialize_with = "lenient")]
    pub scancodes: Option<Vec<u16>>,
    #[serde(default, deserialize_with = "lenient")]
    pub expected_events: Option<u32>,
    #[serde(default, deserialize_with = "lenient")]
    pub injected_events: Option<u32>,
    /// When the last key of the probe was sent.
    #[serde(default, deserialize_with = "lenient")]
    pub submit_time: Option<Stamp>,
    #[serde(default, deserialize_with = "lenient")]
    pub reads: Option<Vec<ReadBack>>,
    #[serde(default, deserialize_with = "lenient")]
    pub stable: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub committed: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub commit_evidence: Option<String>,
    /// When one more Enter key was pressed, in hosts that do not say what is committed.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub enter_time: Option<Stamp>,
    /// How many events of that key were injected; two are the whole key.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub enter_events: Option<u32>,
    /// What the document held after that key.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub after_enter: Option<ReadBack>,

    // For people; the judge does not look at these.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub calls: Option<Vec<Call>>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub key_times: Option<Vec<Stamp>>,
    /// Composition messages, own window only.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub composition: Option<Vec<Value>>,
    /// The numbers behind the mode readings before and after typing.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub mode_numbers: Option<Vec<Value>>,
}

/// Written before anything is done for the attempt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StartRow {
    pub event: String,
    pub attempt: String,
    pub batch: String,
    pub boot: Stamp,
    pub time: Stamp,
    /// The name the owner gave to the machine. Self tests of another one do not count.
    pub machine: String,
    /// SHA-256 of the exe.
    pub lab: String,
    #[serde(flatten)]
    pub cell: Dims,
    pub target_kind: SourceKind,
    /// Somebody could have typed on this desktop.
    pub interactive: bool,
    pub calibration: String,
    pub probe: String,
    pub readback: String,
}

/// Written when the attempt is over. The cell is repeated so that a torn start line can still be
/// charged to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndRow {
    pub event: String,
    pub attempt: String,
    pub id: String,
    pub version: String,
    pub time: Stamp,
    #[serde(flatten)]
    pub judged: Judged,
    #[serde(flatten)]
    pub raw: Raw,
}

/// Stands in for an end line that was torn, whose bytes were moved to a file of their own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BadRow {
    pub event: String,
    pub attempt: String,
    pub time: Stamp,
    pub file: String,
    pub sha256: String,
    pub reason: String,
}

pub const START: &str = "开始";
pub const END: &str = "结束";
pub const BAD_LINE: &str = "坏行";
