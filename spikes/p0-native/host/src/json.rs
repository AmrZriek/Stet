//! Minimal strict JSON value, parser and serializer.
//!
//! The probe has exactly one dependency (`windows = 0.61.3`), so the wire
//! protocols of P2-SCOPE §9 and the evidence artifacts of §10 are encoded
//! with this module. It is deliberately small and strict:
//!
//! * Parsing rejects trailing content, duplicate object keys, leading zeros,
//!   `NaN`/`Infinity`, unescaped control characters and lone UTF-16
//!   surrogate escapes. All of those are protocol violations under §9
//!   ("parse strictly and fail loudly with typed errors on violations"), so
//!   a malformed frame is never guessed at.
//! * Serialization emits UTF-8 directly (non-ASCII code points are not
//!   `\u`-escaped); only the characters the JSON grammar requires are
//!   escaped: `"`, `\`, and U+0000..U+001F.
//! * Objects keep insertion order in a `Vec`, which keeps evidence output
//!   stable and diffable.

use std::fmt::Write as _;

/// Maximum nesting depth accepted by the parser. Frames are small,
/// flat objects; the limit exists so a hostile frame cannot recurse the
/// host stack to death.
pub const MAX_DEPTH: usize = 32;

/// A JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

/// Parse/serialization failure with the byte offset at which it was seen.
#[derive(Clone, Debug, PartialEq)]
pub struct JsonError {
    pub offset: usize,
    pub message: String,
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "json error at byte {}: {}", self.offset, self.message)
    }
}

impl std::error::Error for JsonError {}

impl Json {
    /// Convenience constructor for an object from a literal list.
    pub fn object(entries: Vec<(&str, Json)>) -> Json {
        Json::Object(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    pub fn string(value: impl Into<String>) -> Json {
        Json::Str(value.into())
    }

    /// Look up a member of an object. `None` for a non-object or a miss.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Integer view. Accepts a float that is exactly integral so that a
    /// peer serializing `1.0` is not silently mistyped.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Int(i) => Some(*i),
            Json::Float(f) if f.fract() == 0.0 && *f >= -(2f64.powi(63)) && *f < 2f64.powi(63) => {
                Some(*f as i64)
            }
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        self.as_i64().and_then(|i| u32::try_from(i).ok())
    }

    pub fn as_u64(&self) -> Option<u64> {
        self.as_i64().and_then(|i| u64::try_from(i).ok())
    }

    /// Typed accessor used by the protocol layers: a missing or
    /// wrongly-typed member is a loud error, never a default.
    pub fn require<'a>(&'a self, key: &str) -> Result<&'a Json, String> {
        self.get(key)
            .ok_or_else(|| format!("missing field `{key}`"))
    }

    pub fn require_str(&self, key: &str) -> Result<&str, String> {
        self.require(key)?
            .as_str()
            .ok_or_else(|| format!("field `{key}` is not a string"))
    }

    pub fn require_u64(&self, key: &str) -> Result<u64, String> {
        self.require(key)?
            .as_u64()
            .ok_or_else(|| format!("field `{key}` is not an unsigned integer"))
    }

    pub fn require_u32(&self, key: &str) -> Result<u32, String> {
        self.require(key)?
            .as_u32()
            .ok_or_else(|| format!("field `{key}` is not a u32"))
    }

    pub fn require_bool(&self, key: &str) -> Result<bool, String> {
        self.require(key)?
            .as_bool()
            .ok_or_else(|| format!("field `{key}` is not a bool"))
    }

    /// Serialize to a single line (no pretty printing): the evidence
    /// artifacts and wire frames are JSON Lines. Exposed as [`Display`]
    /// (`Json::to_string()` via `ToString`).
    pub fn to_line(&self) -> String {
        self.to_string()
    }
}

impl std::fmt::Display for Json {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = String::new();
        write_value(&mut out, self);
        f.write_str(&out)
    }
}

fn write_value(out: &mut String, value: &Json) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Json::Float(f) => {
            if f.is_finite() {
                let _ = write!(out, "{f}");
            } else {
                // JSON has no NaN/Infinity; the parser refuses them, so the
                // serializer must never be able to emit them.
                out.push_str("null");
            }
        }
        Json::Str(s) => write_string(out, s),
        Json::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(out, item);
            }
            out.push(']');
        }
        Json::Object(entries) => {
            out.push('{');
            for (i, (key, item)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                write_value(out, item);
            }
            out.push('}');
        }
    }
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Strict parse of exactly one JSON value occupying the whole input.
pub fn parse(input: &str) -> Result<Json, JsonError> {
    let bytes = input.as_bytes();
    let mut p = Parser {
        b: bytes,
        i: 0,
        depth: 0,
    };
    p.skip_ws();
    let value = p.value()?;
    p.skip_ws();
    if p.i != bytes.len() {
        return Err(p.err("trailing content after JSON value"));
    }
    Ok(value)
}

/// Parse one JSON value from the front of `input`, returning the value and
/// the offset one past it. Used by the framed readers, which then check the
/// remainder is only the frame terminator.
pub fn parse_prefix(input: &str) -> Result<(Json, usize), JsonError> {
    let mut p = Parser {
        b: input.as_bytes(),
        i: 0,
        depth: 0,
    };
    p.skip_ws();
    let value = p.value()?;
    Ok((value, p.i))
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

impl Parser<'_> {
    fn err(&self, message: impl Into<String>) -> JsonError {
        JsonError {
            offset: self.i,
            message: message.into(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), JsonError> {
        if self.peek() == Some(byte) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.err(format!("expected `{}`", byte as char)))
        }
    }

    fn literal(&mut self, word: &str, value: Json) -> Result<Json, JsonError> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(value)
        } else {
            Err(self.err(format!("expected `{word}`")))
        }
    }

    fn value(&mut self) -> Result<Json, JsonError> {
        if self.depth >= MAX_DEPTH {
            return Err(self.err(format!("nesting deeper than {MAX_DEPTH}")));
        }
        match self.peek() {
            None => Err(self.err("unexpected end of input")),
            Some(b'n') => self.literal("null", Json::Null),
            Some(b't') => self.literal("true", Json::Bool(true)),
            Some(b'f') => self.literal("false", Json::Bool(false)),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b'[') => self.array(),
            Some(b'{') => self.object(),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(c) => Err(self.err(format!("unexpected byte 0x{c:02x}"))),
        }
    }

    fn array(&mut self) -> Result<Json, JsonError> {
        self.expect(b'[')?;
        self.depth += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            self.depth -= 1;
            return Ok(Json::Array(items));
        }
        loop {
            self.skip_ws();
            items.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b']') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err(self.err("expected `,` or `]` in array")),
            }
        }
    }

    fn object(&mut self) -> Result<Json, JsonError> {
        self.expect(b'{')?;
        self.depth += 1;
        let mut entries: Vec<(String, Json)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            self.depth -= 1;
            return Ok(Json::Object(entries));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.err("expected object key string"));
            }
            let key = self.string()?;
            if entries.iter().any(|(k, _)| *k == key) {
                return Err(self.err(format!("duplicate object key `{key}`")));
            }
            self.skip_ws();
            self.expect(b':')?;
            self.skip_ws();
            let value = self.value()?;
            entries.push((key, value));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b'}') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(Json::Object(entries));
                }
                _ => return Err(self.err("expected `,` or `}` in object")),
            }
        }
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let start = self.i;
            // Fast path: copy a run of plain UTF-8 bytes.
            while let Some(c) = self.peek() {
                if c == b'"' || c == b'\\' || c < 0x20 {
                    break;
                }
                self.i += 1;
            }
            if self.i > start {
                let run = std::str::from_utf8(&self.b[start..self.i])
                    .map_err(|_| self.err("invalid UTF-8 in string"))?;
                out.push_str(run);
            }
            match self.peek() {
                None => return Err(self.err("unterminated string")),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.i += 1;
                    let esc = self.peek().ok_or_else(|| self.err("unterminated escape"))?;
                    self.i += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            let ch = if (0xD800..0xDC00).contains(&hi) {
                                // High surrogate: a low surrogate escape must
                                // follow, per the JSON/RFC 8259 grammar.
                                if self.peek() == Some(b'\\')
                                    && self.b.get(self.i + 1) == Some(&b'u')
                                {
                                    self.i += 2;
                                    let lo = self.hex4()?;
                                    if !(0xDC00..0xE000).contains(&lo) {
                                        return Err(self.err("high surrogate not followed by low"));
                                    }
                                    let cp = 0x10000
                                        + (((hi as u32) - 0xD800) << 10)
                                        + ((lo as u32) - 0xDC00);
                                    char::from_u32(cp)
                                        .ok_or_else(|| self.err("invalid code point"))?
                                } else {
                                    return Err(self.err("lone high surrogate escape"));
                                }
                            } else if (0xDC00..0xE000).contains(&hi) {
                                return Err(self.err("lone low surrogate escape"));
                            } else {
                                char::from_u32(hi as u32)
                                    .ok_or_else(|| self.err("invalid code point"))?
                            };
                            out.push(ch);
                        }
                        other => {
                            return Err(self.err(format!("invalid escape `\\{}`", other as char)));
                        }
                    }
                }
                Some(c) if c < 0x20 => {
                    return Err(self.err("unescaped control character in string"));
                }
                Some(_) => unreachable!("fast path consumed plain bytes"),
            }
        }
    }

    fn hex4(&mut self) -> Result<u16, JsonError> {
        let slice = self
            .b
            .get(self.i..self.i + 4)
            .ok_or_else(|| self.err("truncated \\u escape"))?;
        let text = std::str::from_utf8(slice).map_err(|_| self.err("invalid \\u escape"))?;
        let value =
            u16::from_str_radix(text, 16).map_err(|_| self.err("invalid \\u escape digits"))?;
        self.i += 4;
        Ok(value)
    }

    fn number(&mut self) -> Result<Json, JsonError> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        // Integer part: `0` or [1-9][0-9]* (leading zeros are a violation).
        match self.peek() {
            Some(b'0') => {
                self.i += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.err("leading zero in number"));
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
            }
            _ => return Err(self.err("expected digit")),
        }
        let mut integral = true;
        if self.peek() == Some(b'.') {
            integral = false;
            self.i += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digit after `.`"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            integral = false;
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digit in exponent"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.i]).expect("ascii digits");
        if integral && let Ok(i) = text.parse::<i64>() {
            return Ok(Json::Int(i));
        }
        let f = text
            .parse::<f64>()
            .map_err(|_| self.err("number out of range"))?;
        if !f.is_finite() {
            return Err(self.err("number out of range"));
        }
        Ok(Json::Float(f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(value: &str) -> Json {
        parse(value).expect("parse")
    }

    #[test]
    fn parses_flat_protocol_frame() {
        let value = round(r#"{"id":7,"ok":true,"outcome":"selected","data":{"pid":42}}"#);
        assert_eq!(value.require_u64("id").unwrap(), 7);
        assert!(value.require_bool("ok").unwrap());
        assert_eq!(value.require_str("outcome").unwrap(), "selected");
        let data = value.require("data").unwrap();
        assert_eq!(data.require_u32("pid").unwrap(), 42);
    }

    #[test]
    fn requires_fields_loudly() {
        let value = round(r#"{"id":1}"#);
        assert_eq!(
            value.require_str("outcome").unwrap_err(),
            "missing field `outcome`"
        );
        let value = round(r#"{"outcome":3}"#);
        assert_eq!(
            value.require_str("outcome").unwrap_err(),
            "field `outcome` is not a string"
        );
    }

    #[test]
    fn round_trips_unicode_and_escapes() {
        let original = Json::object(vec![
            ("text", Json::string("مرحبا hello \"quoted\"\n\ttab")),
            ("n", Json::Int(-12)),
            ("ok", Json::Bool(false)),
            ("none", Json::Null),
            ("arr", Json::Array(vec![Json::Int(1), Json::string("x")])),
        ]);
        let text = original.to_string();
        assert_eq!(round(&text), original);
        // Non-ASCII stays raw UTF-8, control characters are escaped.
        assert!(text.contains("مرحبا"));
        assert!(text.contains("\\n"));
    }

    #[test]
    fn escapes_surrogate_pairs_in_input() {
        let value = round(r#""\ud83d\ude00""#);
        assert_eq!(value.as_str().unwrap(), "\u{1f600}");
        let err = parse(r#""\ud83d""#).unwrap_err();
        assert!(err.message.contains("lone high surrogate"), "{err}");
        let err = parse(r#""\ude00""#).unwrap_err();
        assert!(err.message.contains("lone low surrogate"), "{err}");
    }

    #[test]
    fn rejects_malformed_frames() {
        for (input, needle) in [
            (r#"{"a":1} garbage"#, "trailing content"),
            (r#"{"a":1,"a":2}"#, "duplicate object key"),
            ("[1,2", "expected `,` or `]`"),
            (r#"{"a":01}"#, "leading zero"),
            (r#"{"a":NaN}"#, "unexpected byte"),
            (r#""unterminated"#, "unterminated string"),
            ("", "unexpected end of input"),
            ("{\"a\": \"\u{1}\"}", "unescaped control character"),
            (r#""bad\qescape""#, "invalid escape"),
        ] {
            let err = parse(input).unwrap_err();
            assert!(
                err.message.contains(needle),
                "input {input:?} gave {err} (wanted {needle})"
            );
        }
    }

    #[test]
    fn enforces_depth_limit() {
        let deep = "[".repeat(MAX_DEPTH + 1) + &"]".repeat(MAX_DEPTH + 1);
        let err = parse(&deep).unwrap_err();
        assert!(err.message.contains("nesting"), "{err}");
    }

    #[test]
    fn parses_numbers_and_rejects_infinities() {
        assert_eq!(round("2.5"), Json::Float(2.5));
        assert_eq!(round("10").as_i64(), Some(10));
        assert_eq!(round("-3").as_i64(), Some(-3));
        assert_eq!(parse("1e400").unwrap_err().message, "number out of range");
        assert_eq!(Json::Float(1.0).as_i64(), Some(1));
    }

    #[test]
    fn prefix_parse_reports_offset() {
        let (value, offset) = parse_prefix(r#"{"a":1} trailing"#).unwrap();
        assert_eq!(value.require_u64("a").unwrap(), 1);
        assert_eq!(&"{\"a\":1} trailing"[offset..], " trailing");
    }
}
