//! Reading and writing JSON with the rules the settings file has always had: a missing key and a null
//! are the same, a whole number may be written 38.0, and a field nobody here knows is kept.

use serde_json::{Map, Number, Value};
use std::collections::BTreeMap;
use std::fmt;

pub type Object = Map<String, Value>;

/// Why a value could not be read, with the path to it (outermost key first).
#[derive(Debug, Clone, PartialEq)]
pub struct ReadError {
    pub path: Vec<String>,
    pub problem: String,
    /// Something that has to be there is not, or is null, rather than being of another kind.
    pub missing: bool,
}

impl ReadError {
    pub fn new(problem: impl Into<String>) -> Self {
        ReadError { path: Vec::new(), problem: problem.into(), missing: false }
    }

    pub fn missing(key: &str) -> Self {
        ReadError { path: vec![key.to_owned()], problem: "is missing".to_owned(), missing: true }
    }

    pub fn within(mut self, key: impl Into<String>) -> Self {
        self.path.insert(0, key.into());
        self
    }

    /// A choice this build does not know. The error does not repeat it: see `store::Unreadable`.
    pub fn unknown() -> Self {
        Self::new("unknown value")
    }

    /// The keys down to it. A key of a file may hold anything, so each stays on the line and ends.
    pub fn place(&self) -> String {
        const LONGEST: usize = 60;
        let shown = |key: &String| -> String {
            let end = key.char_indices().nth(LONGEST);
            let cut = end.map_or(key.as_str(), |(end, _)| &key[..end]);
            let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
            cut.replace(breaks, " ") + if end.is_some() { "…" } else { "" }
        };
        self.path.iter().map(shown).collect::<Vec<_>>().join(".")
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() { write!(f, "{}", self.problem) } else { write!(f, "{}: {}", self.place(), self.problem) }
    }
}

impl std::error::Error for ReadError {}

pub type ReadResult<T> = Result<T, ReadError>;

fn wrong(expected: &str, found: &Value) -> ReadError {
    let kind = match found {
        Value::Null => "null",
        Value::Bool(_) => "a true or false",
        Value::Number(_) => "a number",
        Value::String(_) => "text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    };
    ReadError { missing: found.is_null(), ..ReadError::new(format!("expected {expected}, found {kind}")) }
}

pub trait Json: Sized {
    fn read(value: &Value) -> ReadResult<Self>;
    fn write(&self) -> Value;
}

impl Json for Value {
    fn read(value: &Value) -> ReadResult<Self> {
        Ok(value.clone())
    }
    fn write(&self) -> Value {
        self.clone()
    }
}

impl Json for bool {
    fn read(value: &Value) -> ReadResult<Self> {
        value.as_bool().ok_or_else(|| wrong("true or false", value))
    }
    fn write(&self) -> Value {
        Value::Bool(*self)
    }
}

impl Json for i64 {
    fn read(value: &Value) -> ReadResult<Self> {
        let Value::Number(number) = value else { return Err(wrong("a whole number", value)) };
        if let Some(whole) = number.as_i64() {
            return Ok(whole);
        }
        match number.as_f64() {
            Some(n) if n.fract() == 0.0 && (-9.2e18..9.2e18).contains(&n) => Ok(n as i64),
            _ => Err(ReadError::new("expected a whole number, found another number")),
        }
    }
    fn write(&self) -> Value {
        Value::Number(Number::from(*self))
    }
}

impl Json for f64 {
    fn read(value: &Value) -> ReadResult<Self> {
        let Value::Number(number) = value else { return Err(wrong("a number", value)) };
        number.as_f64().filter(|n| n.is_finite()).ok_or_else(|| ReadError::new("the number is out of range"))
    }
    /// A whole value is written without a fraction, as the settings file always had it.
    fn write(&self) -> Value {
        if self.fract() == 0.0 && self.abs() < 9e15 {
            return Value::Number(Number::from(*self as i64));
        }
        Number::from_f64(*self).map_or(Value::Null, Value::Number)
    }
}

/// A number that crosses in JSON to the last bit, the sign of zero included, and as "nan", "inf" or
/// "-inf" where JSON has none: a rect comes from another program and may hold anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Exact(pub f64);

impl Json for Exact {
    fn read(value: &Value) -> ReadResult<Self> {
        let number = match value {
            Value::Number(number) => number.as_f64(),
            Value::String(name) => match name.as_str() {
                "nan" => Some(f64::NAN),
                "inf" => Some(f64::INFINITY),
                "-inf" => Some(f64::NEG_INFINITY),
                _ => None,
            },
            _ => None,
        };
        number.map(Exact).ok_or_else(|| ReadError::new("should be a number"))
    }
    fn write(&self) -> Value {
        match Number::from_f64(self.0) {
            Some(number) => Value::Number(number),
            None if self.0.is_nan() => Value::from("nan"),
            None => Value::from(if self.0 > 0.0 { "inf" } else { "-inf" }),
        }
    }
}

impl Json for String {
    fn read(value: &Value) -> ReadResult<Self> {
        value.as_str().map(str::to_owned).ok_or_else(|| wrong("text", value))
    }
    fn write(&self) -> Value {
        Value::String(self.clone())
    }
}

impl<T: Json> Json for Vec<T> {
    fn read(value: &Value) -> ReadResult<Self> {
        let list = value.as_array().ok_or_else(|| wrong("a list", value))?;
        list.iter().enumerate().map(|(i, v)| T::read(v).map_err(|e| e.within(i.to_string()))).collect()
    }
    fn write(&self) -> Value {
        Value::Array(self.iter().map(Json::write).collect())
    }
}

impl<T: Json> Json for BTreeMap<String, T> {
    fn read(value: &Value) -> ReadResult<Self> {
        let object = value.as_object().ok_or_else(|| wrong("an object", value))?;
        object.iter().map(|(k, v)| Ok((k.clone(), T::read(v).map_err(|e| e.within(k))?))).collect()
    }
    fn write(&self) -> Value {
        Value::Object(self.iter().map(|(k, v)| (k.clone(), v.write())).collect())
    }
}

impl<T: Json> Json for Option<T> {
    fn read(value: &Value) -> ReadResult<Self> {
        if value.is_null() { Ok(None) } else { T::read(value).map(Some) }
    }
    fn write(&self) -> Value {
        self.as_ref().map_or(Value::Null, Json::write)
    }
}

/// An object being read by key.
#[derive(Clone, Copy)]
pub struct Fields<'a>(pub &'a Object);

impl<'a> Fields<'a> {
    pub fn of(value: &'a Value) -> ReadResult<Self> {
        value.as_object().map(Fields).ok_or_else(|| wrong("an object", value))
    }

    /// The value, or None when the key is missing or null.
    pub fn raw(&self, key: &str) -> Option<&'a Value> {
        self.0.get(key).filter(|v| !v.is_null())
    }

    pub fn need<T: Json>(&self, key: &str) -> ReadResult<T> {
        match self.raw(key) {
            Some(value) => T::read(value).map_err(|e| e.within(key)),
            None => Err(ReadError::missing(key)),
        }
    }

    pub fn maybe<T: Json>(&self, key: &str) -> ReadResult<Option<T>> {
        self.raw(key).map(|v| T::read(v).map_err(|e| e.within(key))).transpose()
    }

    pub fn or<T: Json>(&self, key: &str, fallback: T) -> ReadResult<T> {
        Ok(self.maybe(key)?.unwrap_or(fallback))
    }

    /// Everything under a key not in known.
    pub fn rest(&self, known: &[&str]) -> Extra {
        Extra(self.0.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect())
    }
}

/// Fields this build does not know, kept so that writing the file back loses nothing. They never
/// take part in a comparison: two settings that differ only here are the same settings.
#[derive(Debug, Clone, Default)]
pub struct Extra(pub Object);

impl PartialEq for Extra {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for Extra {}

impl Extra {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Adds these fields to an object about to be written; a known field already there stands.
    pub fn add_to(&self, object: &mut Object) {
        for (key, value) in &self.0 {
            object.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
}

/// A list entry this build cannot read, and how many readable entries stood before it.
#[derive(Debug, Clone)]
pub struct Unread {
    pub after: usize,
    pub value: Value,
}

/// The entries of a list this build cannot read.
#[derive(Debug, Clone, Default)]
pub struct Unreadable(pub Vec<Unread>);

impl Unreadable {
    /// Splits a list into the entries that read and the ones that do not.
    pub fn split<T: Json>(value: Option<&Value>) -> ReadResult<(Vec<T>, Unreadable)> {
        let Some(value) = value else { return Ok((Vec::new(), Unreadable::default())) };
        let list = value.as_array().ok_or_else(|| wrong("a list", value))?;
        let mut read = Vec::new();
        let mut unread = Vec::new();
        for entry in list {
            match T::read(entry) {
                Ok(item) => read.push(item),
                Err(_) => unread.push(Unread { after: read.len(), value: entry.clone() }),
            }
        }
        Ok((read, Unreadable(unread)))
    }

    /// The list to write: the readable entries with the unreadable ones back where they stood.
    pub fn merge<T: Json>(&self, items: &[T]) -> Value {
        let mut out = Vec::with_capacity(items.len() + self.0.len());
        let mut unread = self.0.iter().peekable();
        for (index, item) in items.iter().enumerate() {
            while let Some(entry) = unread.next_if(|u| u.after <= index) {
                out.push(entry.value.clone());
            }
            out.push(item.write());
        }
        out.extend(unread.map(|u| u.value.clone()));
        Value::Array(out)
    }
}

/// Builds an object from known fields.
#[derive(Default)]
pub struct Writer(pub Object);

impl Writer {
    pub fn put<T: Json>(mut self, key: &str, value: &T) -> Self {
        self.0.insert(key.to_owned(), value.write());
        self
    }

    /// Leaves the key out when there is no value.
    pub fn put_some<T: Json>(self, key: &str, value: &Option<T>) -> Self {
        match value {
            Some(value) => self.put(key, value),
            None => self,
        }
    }

    pub fn put_if<T: Json>(self, condition: bool, key: &str, value: &T) -> Self {
        if condition { self.put(key, value) } else { self }
    }

    pub fn extra(mut self, extra: &Extra) -> Self {
        extra.add_to(&mut self.0);
        self
    }

    pub fn done(self) -> Value {
        Value::Object(self.0)
    }
}

/// A string-valued choice.
#[macro_export]
macro_rules! json_choice {
    ($(#[$meta:meta])* $vis:vis enum $name:ident { $($(#[$vmeta:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        $vis enum $name { $($(#[$vmeta])* $variant),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn text(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }

            pub fn from_text(text: &str) -> Option<Self> {
                match text { $($text => Some($name::$variant),)+ _ => None }
            }
        }

        impl $crate::json::Json for $name {
            fn read(value: &serde_json::Value) -> $crate::json::ReadResult<Self> {
                let text = <String as $crate::json::Json>::read(value)?;
                Self::from_text(&text).ok_or_else($crate::json::ReadError::unknown)
            }
            fn write(&self) -> serde_json::Value {
                serde_json::Value::String(self.text().to_owned())
            }
        }
    };
}

/// Decodes file bytes the way the settings file has always been read: UTF-8 with or without a byte
/// order mark, or UTF-16 and UTF-32 in either byte order.
pub fn text_of(bytes: &[u8]) -> ReadResult<String> {
    let invalid = || ReadError::new("the file is not text");
    let utf16 = |data: &[u8], big: bool| -> ReadResult<String> {
        if !data.len().is_multiple_of(2) {
            return Err(invalid());
        }
        let units = data.as_chunks().0.iter().map(|c| if big { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) });
        char::decode_utf16(units).collect::<Result<String, _>>().map_err(|_| invalid())
    };
    let utf32 = |data: &[u8], big: bool| -> ReadResult<String> {
        if !data.len().is_multiple_of(4) {
            return Err(invalid());
        }
        data.as_chunks()
            .0
            .iter()
            .map(|c| char::from_u32(if big { u32::from_be_bytes(*c) } else { u32::from_le_bytes(*c) }).ok_or_else(invalid))
            .collect()
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).map_err(|_| invalid()),
        [0x00, 0x00, 0xFE, 0xFF, rest @ ..] => utf32(rest, true),
        [0xFF, 0xFE, 0x00, 0x00, rest @ ..] => utf32(rest, false),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, true),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, false),
        [0, 0, 0, _, ..] => utf32(bytes, true),
        [_, 0, 0, 0, ..] => utf32(bytes, false),
        [0, _, ..] => utf16(bytes, true),
        [_, 0, ..] => utf16(bytes, false),
        _ => String::from_utf8(bytes.to_vec()).map_err(|_| invalid()),
    }
}

pub fn parse(text: &str) -> ReadResult<Value> {
    if text.is_empty() {
        return Err(ReadError::new("invalid JSON (the file is empty)"));
    }
    serde_json::from_str(text).map_err(|e| ReadError::new(format!("invalid JSON ({e})")))
}

/// The settings file's own layout: two spaces, a space on both sides of the colon, keys in order.
pub fn pretty(value: &Value) -> String {
    let mut out = String::new();
    pretty_into(value, 0, &mut out);
    out
}

fn pretty_into(value: &Value, depth: usize, out: &mut String) {
    let indent = |out: &mut String, depth: usize| (0..depth).for_each(|_| out.push_str("  "));
    match value {
        Value::Array(list) => {
            out.push('[');
            for (i, item) in list.iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                indent(out, depth + 1);
                pretty_into(item, depth + 1, out);
            }
            out.push_str(if list.is_empty() { "\n\n" } else { "\n" });
            indent(out, depth);
            out.push(']');
        }
        Value::Object(object) => {
            out.push('{');
            for (i, (key, item)) in object.iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                indent(out, depth + 1);
                quote(key, out);
                out.push_str(" : ");
                pretty_into(item, depth + 1, out);
            }
            out.push_str(if object.is_empty() { "\n\n" } else { "\n" });
            indent(out, depth);
            out.push('}');
        }
        Value::String(text) => quote(text, out),
        other => out.push_str(&other.to_string()),
    }
}

/// Foundation escapes the slash; the file keeps that so that saving does not touch every path in it.
fn quote(text: &str, out: &mut String) {
    let quoted = Value::String(text.to_owned()).to_string();
    out.push_str(&quoted.replace('/', "\\/"));
}
