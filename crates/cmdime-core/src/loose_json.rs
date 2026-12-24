//! JSON as Foundation's JSONSerialization reads it, which the recipe file has always been read with:
//! one byte order mark may open the text, one comma may come before a closing bracket, the first of
//! two equal keys counts, and a number too large for a double is refused (its negative is not).

use serde_json::{Map, Value};

/// serde_json refuses deeper nesting too.
const MAXIMUM_DEPTH: usize = 128;

pub fn parse(text: &str) -> Option<Value> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut reader = Reader { text, at: 0, depth: 0 };
    let value = reader.value()?;
    reader.space();
    (reader.at == text.len()).then_some(value)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        self.space();
        let is_there = self.peek() == Some(byte);
        if is_there {
            self.at += 1;
        }
        is_there
    }

    fn value(&mut self) -> Option<Value> {
        self.space();
        match self.peek()? {
            b'{' => self.nested(Self::object),
            b'[' => self.nested(Self::array),
            b'"' => self.string().map(Value::String),
            _ => self.scalar(),
        }
    }

    fn nested(&mut self, read: fn(&mut Self) -> Option<Value>) -> Option<Value> {
        self.depth += 1;
        if self.depth > MAXIMUM_DEPTH {
            return None;
        }
        self.at += 1;
        let value = read(self);
        self.depth -= 1;
        value
    }

    /// The items after an opening bracket, up to the closing one. A comma may follow the last item, but
    /// no comma may stand alone.
    fn items(&mut self, close: u8, mut item: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        if self.eat(close) {
            return Some(());
        }
        loop {
            item(self)?;
            if self.eat(close) {
                return Some(());
            }
            if !self.eat(b',') {
                return None;
            }
            if self.eat(close) {
                return Some(());
            }
        }
    }

    fn array(&mut self) -> Option<Value> {
        let mut list = Vec::new();
        self.items(b']', |reader| {
            list.push(reader.value()?);
            Some(())
        })?;
        Some(Value::Array(list))
    }

    fn object(&mut self) -> Option<Value> {
        let mut map = Map::new();
        self.items(b'}', |reader| {
            reader.space();
            if reader.peek() != Some(b'"') {
                return None;
            }
            let key = reader.string()?;
            if !reader.eat(b':') {
                return None;
            }
            let value = reader.value()?;
            map.entry(key).or_insert(value);
            Some(())
        })?;
        Some(Value::Object(map))
    }

    /// A string from its opening quote; serde_json reads the escapes.
    fn string(&mut self) -> Option<String> {
        let bytes = self.text.as_bytes();
        let start = self.at;
        let mut end = start + 1;
        loop {
            match bytes.get(end)? {
                b'\\' => end += 2,
                b'"' => break,
                _ => end += 1,
            }
        }
        self.at = end + 1;
        serde_json::from_str(self.text.get(start..self.at)?).ok()
    }

    /// A number, true, false or null; serde_json reads which.
    fn scalar(&mut self) -> Option<Value> {
        let start = self.at;
        while matches!(self.peek(), Some(b'-' | b'+' | b'.' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z')) {
            self.at += 1;
        }
        let word = &self.text[start..self.at];
        let value: Value = serde_json::from_str(word).ok()?;
        let is_too_large = value.is_number() && !word.starts_with('-') && word.parse::<f64>().is_ok_and(f64::is_infinite);
        (!is_too_large).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::parse;
    use serde_json::json;

    #[test]
    fn reads_what_json_serialization_reads() {
        assert_eq!(parse("\u{FEFF}{\"a\": [1,],}"), Some(json!({ "a": [1] })));
        assert_eq!(parse(r#"{"a": 1, "a": 2}"#), Some(json!({ "a": 1 })));
        assert_eq!(parse(r#"{"a": -1e400}"#).map(|v| v["a"].is_number()), Some(true));
    }

    #[test]
    fn refuses_what_json_serialization_refuses() {
        for text in ["[1,,]", "[,]", "{,}", "\u{FEFF}\u{FEFF}[]", "[] \u{FEFF}", "[1e400]", "[01]", "[NaN]", "[]{}", ""] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }
}
