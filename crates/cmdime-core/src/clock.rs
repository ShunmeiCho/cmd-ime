//! Times come from the platform's own clock, in seconds.

use crate::json::{Json, ReadResult};
use serde_json::Value;

/// A time that is no time, not a number or endless, counts as not known.
pub fn known(time: f64) -> Option<f64> {
    time.is_finite().then_some(time)
}

/// The same for a moment that has to have a time: zero, when the clock started, is before all others.
pub fn known_or_long_ago(time: f64) -> f64 {
    known(time).unwrap_or(0.0)
}

/// A time as it comes in JSON, which has no numbers for the ones that are no time: they come as words.
pub struct Time(pub f64);

const WORDS: [(&str, f64); 3] = [("NaN", f64::NAN), ("Infinity", f64::INFINITY), ("-Infinity", f64::NEG_INFINITY)];

impl Json for Time {
    fn read(value: &Value) -> ReadResult<Self> {
        match WORDS.iter().find(|(word, _)| value == word) {
            Some((_, time)) => Ok(Time(*time)),
            None => f64::read(value).map(Time),
        }
    }
    fn write(&self) -> Value {
        self.0.write()
    }
}
