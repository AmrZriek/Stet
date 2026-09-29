//! Line framing, JSON codec, request parsing and response serialization for the
//! host ⇄ `stet-p0-native-uia` protocol (P2-SCOPE §9.1).
//!
//! Wire contract: one JSON object per line on stdin/stdout, a line at most 1 MiB,
//! stderr for diagnostics only. Requests carry a `u64` id that is echoed on the
//! response; responses carry `id`, `ok`, `outcome`, `error` and `data`.
//!
//! The JSON implementation is deliberately small and strict because the pinned
//! dependency set has no serde: objects, arrays, strings (with escapes and surrogate
//! pairs), integers, booleans and null. Fractions and exponents are rejected — the
//! protocol carries no floating-point field — so a malformed number is a typed
//! `E_BAD_REQUEST` instead of a silently rounded value.

use std::io::{self, BufRead};
use std::time::{Duration, Instant};

use crate::outcomes::{ErrorCode, Outcome};

/// §9.1: one JSON object per line, ≤1 MiB.
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// Nesting limit for the hand-written parser; bounds recursion on hostile input.
pub const MAX_JSON_DEPTH: usize = 32;

/// Result of reading one framed line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineRead {
    /// One line without its terminator (a trailing `\r` is tolerated).
    Line(Vec<u8>),
    /// A line longer than the cap; it was drained and discarded.
    Oversized,
    /// stdin reached end of file.
    Eof,
}

/// Reads one newline-terminated line without ever buffering more than `max_bytes`
/// of it. An over-long line is drained to its terminator and reported as
/// `Oversized`, so framing resynchronizes on the next line instead of desynchronizing
/// on a partial object.
pub fn read_line_capped<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<LineRead> {
    let mut line: Vec<u8> = Vec::new();
    let mut oversized = false;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            if oversized {
                return Ok(LineRead::Oversized);
            }
            if line.is_empty() {
                return Ok(LineRead::Eof);
            }
            trim_carriage_return(&mut line);
            return Ok(LineRead::Line(line));
        }
        match chunk.iter().position(|byte| *byte == b'\n') {
            Some(newline) => {
                if !oversized {
                    if line.len() + newline > max_bytes {
                        oversized = true;
                        line = Vec::new();
                    } else {
                        line.extend_from_slice(&chunk[..newline]);
                    }
                }
                reader.consume(newline + 1);
                if oversized {
                    return Ok(LineRead::Oversized);
                }
                trim_carriage_return(&mut line);
                return Ok(LineRead::Line(line));
            }
            None => {
                let taken = chunk.len();
                if !oversized {
                    if line.len() + taken > max_bytes {
                        oversized = true;
                        line = Vec::new();
                    } else {
                        line.extend_from_slice(chunk);
                    }
                }
                reader.consume(taken);
            }
        }
    }
}

fn trim_carriage_return(line: &mut Vec<u8>) {
    if line.last() == Some(&b'\r') {
        line.pop();
    }
}

/// Minimal JSON value; object member order is preserved so responses stay readable
/// in evidence files.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    UInt(u64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

/// Position and reason of a rejected document; the reason is a stable short phrase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    pub reason: &'static str,
    pub offset: usize,
}

impl Json {
    pub fn parse(text: &str) -> Result<Json, JsonError> {
        let mut parser = Parser {
            bytes: text.as_bytes(),
            at: 0,
        };
        parser.skip_whitespace();
        let value = parser.value(0)?;
        parser.skip_whitespace();
        if parser.at != parser.bytes.len() {
            return Err(parser.error("trailing content after the JSON value"));
        }
        Ok(value)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Int(value) => Some(*value),
            Json::UInt(value) => i64::try_from(*value).ok(),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Int(value) if *value >= 0 => Some(*value as u64),
            Json::UInt(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        self.as_u64().and_then(|value| u32::try_from(value).ok())
    }

    /// Serializes without a trailing newline.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        write_json(&mut out, self);
        out
    }
}

/// Short constructors keeping response building readable.
pub fn jbool(value: bool) -> Json {
    Json::Bool(value)
}

pub fn jint(value: i64) -> Json {
    Json::Int(value)
}

pub fn juint(value: u64) -> Json {
    Json::UInt(value)
}

pub fn jstr(value: impl Into<String>) -> Json {
    Json::Str(value.into())
}

pub fn jarr(items: Vec<Json>) -> Json {
    Json::Arr(items)
}

pub fn jobj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn write_json(out: &mut String, value: &Json) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(inner) => out.push_str(if *inner { "true" } else { "false" }),
        Json::Int(inner) => out.push_str(&inner.to_string()),
        Json::UInt(inner) => out.push_str(&inner.to_string()),
        Json::Str(inner) => write_json_string(out, inner),
        Json::Arr(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json(out, item);
            }
            out.push(']');
        }
        Json::Obj(pairs) => {
            out.push('{');
            for (index, (key, value)) in pairs.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json_string(out, key);
                out.push(':');
                write_json(out, value);
            }
            out.push('}');
        }
    }
}

fn write_json_string(out: &mut String, value: &str) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            control if (control as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", control as u32));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Parser<'a> {
    fn error(&self, reason: &'static str) -> JsonError {
        JsonError {
            reason,
            offset: self.at,
        }
    }

    fn skip_whitespace(&mut self) {
        while let Some(byte) = self.bytes.get(self.at) {
            match byte {
                b' ' | b'\t' | b'\n' | b'\r' => self.at += 1,
                _ => break,
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, JsonError> {
        if depth > MAX_JSON_DEPTH {
            return Err(self.error("JSON nesting is too deep"));
        }
        match self.bytes.get(self.at).copied() {
            None => Err(self.error("unexpected end of JSON input")),
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => {
                self.literal("true")?;
                Ok(Json::Bool(true))
            }
            Some(b'f') => {
                self.literal("false")?;
                Ok(Json::Bool(false))
            }
            Some(b'n') => {
                self.literal("null")?;
                Ok(Json::Null)
            }
            Some(byte) if byte == b'-' || byte.is_ascii_digit() => self.number(),
            Some(_) => Err(self.error("unexpected character in JSON input")),
        }
    }

    fn literal(&mut self, word: &str) -> Result<(), JsonError> {
        let end = self.at + word.len();
        if end <= self.bytes.len() && &self.bytes[self.at..end] == word.as_bytes() {
            self.at = end;
            Ok(())
        } else {
            Err(self.error("invalid JSON literal"))
        }
    }

    fn number(&mut self) -> Result<Json, JsonError> {
        let start = self.at;
        if self.bytes.get(self.at) == Some(&b'-') {
            self.at += 1;
        }
        let digits_start = self.at;
        while matches!(self.bytes.get(self.at), Some(byte) if byte.is_ascii_digit()) {
            self.at += 1;
        }
        if self.at == digits_start {
            return Err(self.error("invalid JSON number"));
        }
        if matches!(
            self.bytes.get(self.at),
            Some(b'.') | Some(b'e') | Some(b'E')
        ) {
            return Err(self.error("fractional and exponent JSON numbers are not supported"));
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at])
            .map_err(|_| self.error("invalid JSON number encoding"))?;
        let negative = text.starts_with('-');
        let digits = if negative { &text[1..] } else { text };
        if digits.len() > 1 && digits.starts_with('0') {
            return Err(self.error("invalid JSON number (leading zero)"));
        }
        if negative {
            return text
                .parse::<i64>()
                .map(Json::Int)
                .map_err(|_| self.error("JSON integer is out of range"));
        }
        match text.parse::<u64>() {
            Ok(value) if value <= i64::MAX as u64 => Ok(Json::Int(value as i64)),
            Ok(value) => Ok(Json::UInt(value)),
            Err(_) => Err(self.error("JSON integer is out of range")),
        }
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let byte = *self
                .bytes
                .get(self.at)
                .ok_or_else(|| self.error("unterminated JSON string"))?;
            match byte {
                b'"' => {
                    self.at += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.at += 1;
                    self.escape(&mut out)?;
                }
                0x00..=0x1f => return Err(self.error("unescaped control character in JSON string")),
                _ => {
                    let start = self.at;
                    let extra = if byte < 0x80 {
                        0
                    } else if byte >= 0xf0 {
                        3
                    } else if byte >= 0xe0 {
                        2
                    } else {
                        1
                    };
                    self.at += 1 + extra;
                    if self.at > self.bytes.len() {
                        return Err(self.error("truncated UTF-8 sequence in JSON string"));
                    }
                    out.push_str(
                        std::str::from_utf8(&self.bytes[start..self.at])
                            .map_err(|_| self.error("invalid UTF-8 in JSON string"))?,
                    );
                }
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<(), JsonError> {
        let byte = *self
            .bytes
            .get(self.at)
            .ok_or_else(|| self.error("truncated JSON escape"))?;
        self.at += 1;
        let character = match byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let high = self.hex4()?;
                let scalar = if (0xd800..=0xdbff).contains(&high) {
                    // A surrogate must be paired; an unpaired one cannot be represented
                    // in a Rust string and becomes U+FFFD (documented lossy behaviour).
                    if self.bytes.get(self.at) == Some(&b'\\')
                        && self.bytes.get(self.at + 1) == Some(&b'u')
                    {
                        let saved = self.at;
                        self.at += 2;
                        let low = self.hex4()?;
                        if (0xdc00..=0xdfff).contains(&low) {
                            let combined = 0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00);
                            char::from_u32(combined).unwrap_or('\u{fffd}')
                        } else {
                            self.at = saved;
                            '\u{fffd}'
                        }
                    } else {
                        '\u{fffd}'
                    }
                } else {
                    char::from_u32(high).unwrap_or('\u{fffd}')
                };
                out.push(scalar);
                return Ok(());
            }
            _ => return Err(self.error("invalid JSON escape")),
        };
        out.push(character);
        Ok(())
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        if self.at + 4 > self.bytes.len() {
            return Err(self.error("truncated \\u escape"));
        }
        let mut value: u32 = 0;
        for index in 0..4 {
            let digit = match self.bytes[self.at + index] {
                byte @ b'0'..=b'9' => (byte - b'0') as u32,
                byte @ b'a'..=b'f' => (byte - b'a' + 10) as u32,
                byte @ b'A'..=b'F' => (byte - b'A' + 10) as u32,
                _ => return Err(self.error("invalid \\u escape digit")),
            };
            value = value * 16 + digit;
        }
        self.at += 4;
        Ok(value)
    }

    fn object(&mut self, depth: usize) -> Result<Json, JsonError> {
        self.at += 1;
        let mut pairs: Vec<(String, Json)> = Vec::new();
        self.skip_whitespace();
        if self.bytes.get(self.at) == Some(&b'}') {
            self.at += 1;
            return Ok(Json::Obj(pairs));
        }
        loop {
            self.skip_whitespace();
            if self.bytes.get(self.at) != Some(&b'"') {
                return Err(self.error("expected a JSON object key"));
            }
            let key = self.string()?;
            self.skip_whitespace();
            if self.bytes.get(self.at) != Some(&b':') {
                return Err(self.error("expected ':' after a JSON object key"));
            }
            self.at += 1;
            self.skip_whitespace();
            let value = self.value(depth + 1)?;
            pairs.push((key, value));
            self.skip_whitespace();
            match self.bytes.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Obj(pairs));
                }
                _ => return Err(self.error("expected ',' or '}' in a JSON object")),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, JsonError> {
        self.at += 1;
        let mut items: Vec<Json> = Vec::new();
        self.skip_whitespace();
        if self.bytes.get(self.at) == Some(&b']') {
            self.at += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            self.skip_whitespace();
            items.push(self.value(depth + 1)?);
            self.skip_whitespace();
            match self.bytes.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return Err(self.error("expected ',' or ']' in a JSON array")),
            }
        }
    }
}

/// One caller deadline. `deadline_ms = 0` is already expired: the safe reading of a
/// zero budget is "do not start", never "unbounded".
#[derive(Clone, Copy, Debug)]
pub struct Deadline {
    start: Instant,
    budget: Duration,
}

impl Deadline {
    pub fn from_ms(ms: u64) -> Deadline {
        Deadline {
            start: Instant::now(),
            budget: Duration::from_millis(ms),
        }
    }

    pub fn expired(&self) -> bool {
        self.expired_at(Instant::now())
    }

    pub fn expired_at(&self, now: Instant) -> bool {
        now.duration_since(self.start) >= self.budget
    }

    pub fn remaining_ms(&self) -> u64 {
        self.remaining_ms_at(Instant::now())
    }

    pub fn remaining_ms_at(&self, now: Instant) -> u64 {
        let elapsed = now.duration_since(self.start);
        self.budget.saturating_sub(elapsed).as_millis() as u64
    }
}

/// Arguments of `capture` (§9.1).
#[derive(Clone, Debug)]
pub struct CaptureArgs {
    pub hwnd: i64,
    pub pid: u32,
    pub deadline: Deadline,
}

/// Arguments of `read_range` (§9.1). The caller may supply the expectation as a
/// digest or as the expected text itself, which lets the host verify without its own
/// hash implementation.
#[derive(Clone, Debug)]
pub struct ReadRangeArgs {
    pub hwnd: i64,
    pub pid: u32,
    pub start: i64,
    pub end: i64,
    pub deadline: Deadline,
    pub expected_sha256: Option<[u8; 32]>,
    pub expected_text: Option<String>,
}

/// Arguments of `dump_element` (§9.1; the depth is a probe-side bound).
#[derive(Clone, Debug)]
pub struct DumpArgs {
    pub hwnd: i64,
    pub pid: u32,
    pub depth: u32,
    pub deadline: Deadline,
}

/// One parsed request.
#[derive(Clone, Debug)]
pub enum Request {
    Capture(CaptureArgs),
    /// Identity of the element that currently has focus inside the target
    /// window, for §5's pre-injection check. Same arguments as `capture`.
    FocusedSignature(CaptureArgs),
    ReadRange(ReadRangeArgs),
    DumpElement(DumpArgs),
    Ping,
    Slow {
        ms: u64,
    },
    Hang,
    Shutdown,
}

/// Parse failure with the typed code the response must carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestError {
    pub code: ErrorCode,
    pub detail: String,
}

impl RequestError {
    fn bad(detail: impl Into<String>) -> RequestError {
        RequestError {
            code: ErrorCode::BadRequest,
            detail: detail.into(),
        }
    }
}

/// Best-effort id extraction, used even for requests that fail to parse so the
/// caller can correlate the failure.
pub fn request_id(value: &Json) -> Option<u64> {
    value.get("id").and_then(Json::as_u64)
}

impl Request {
    pub fn parse(value: &Json) -> Result<Request, RequestError> {
        let op = value
            .get("op")
            .and_then(Json::as_str)
            .ok_or_else(|| RequestError {
                code: ErrorCode::BadRequest,
                detail: "missing string field 'op'".to_string(),
            })?;
        match op {
            "capture" => Ok(Request::Capture(CaptureArgs {
                hwnd: required_i64(value, "hwnd")?,
                pid: required_u32(value, "pid")?,
                deadline: Deadline::from_ms(required_u64(value, "deadline_ms")?),
            })),
            "focused_signature" => Ok(Request::FocusedSignature(CaptureArgs {
                hwnd: required_i64(value, "hwnd")?,
                pid: required_u32(value, "pid")?,
                deadline: Deadline::from_ms(required_u64(value, "deadline_ms")?),
            })),
            "read_range" => {
                let start = required_i64(value, "start")?;
                let end = required_i64(value, "end")?;
                if start < 0 || end < start {
                    return Err(RequestError {
                        code: ErrorCode::InvalidArg,
                        detail: format!(
                            "range {start}..{end} is not a forward range of non-negative characters"
                        ),
                    });
                }
                let expected_sha256 = match value.get("expected_sha256") {
                    Some(Json::Str(text)) => {
                        Some(crate::sha256::parse_hex32(text).ok_or_else(|| {
                            RequestError {
                                code: ErrorCode::InvalidArg,
                                detail: "field 'expected_sha256' is not a 64-character hex digest"
                                    .to_string(),
                            }
                        })?)
                    }
                    Some(_) => {
                        return Err(RequestError {
                            code: ErrorCode::InvalidArg,
                            detail: "field 'expected_sha256' must be a string".to_string(),
                        });
                    }
                    None => None,
                };
                let expected_text = match value.get("expected_text") {
                    Some(Json::Str(text)) => Some(text.clone()),
                    Some(_) => {
                        return Err(RequestError {
                            code: ErrorCode::InvalidArg,
                            detail: "field 'expected_text' must be a string".to_string(),
                        });
                    }
                    None => None,
                };
                Ok(Request::ReadRange(ReadRangeArgs {
                    hwnd: required_i64(value, "hwnd")?,
                    pid: required_u32(value, "pid")?,
                    start,
                    end,
                    deadline: Deadline::from_ms(required_u64(value, "deadline_ms")?),
                    expected_sha256,
                    expected_text,
                }))
            }
            "dump_element" => Ok(Request::DumpElement(DumpArgs {
                hwnd: required_i64(value, "hwnd")?,
                pid: required_u32(value, "pid")?,
                depth: match value.get("depth") {
                    Some(inner) => inner.as_u64().ok_or_else(|| {
                        RequestError::bad("field 'depth' must be a non-negative integer")
                    })? as u32,
                    None => 2,
                },
                deadline: match value.get("deadline_ms") {
                    Some(inner) => Deadline::from_ms(inner.as_u64().ok_or_else(|| {
                        RequestError::bad("field 'deadline_ms' must be a non-negative integer")
                    })?),
                    None => Deadline::from_ms(u64::MAX / 1000),
                },
            })),
            "ping" => Ok(Request::Ping),
            "slow" => Ok(Request::Slow {
                ms: match value.get("ms") {
                    Some(inner) => inner.as_u64().ok_or_else(|| {
                        RequestError::bad("field 'ms' must be a non-negative integer")
                    })?,
                    None => return Err(RequestError::bad("missing field 'ms'")),
                },
            }),
            "hang" => Ok(Request::Hang),
            "shutdown" => Ok(Request::Shutdown),
            other => Err(RequestError {
                code: ErrorCode::UnknownOp,
                detail: format!("unknown op '{other}'"),
            }),
        }
    }
}

fn required_i64(value: &Json, key: &str) -> Result<i64, RequestError> {
    value
        .get(key)
        .and_then(Json::as_i64)
        .ok_or_else(|| RequestError::bad(format!("missing or invalid integer field '{key}'")))
}

fn required_u64(value: &Json, key: &str) -> Result<u64, RequestError> {
    value
        .get(key)
        .and_then(Json::as_u64)
        .ok_or_else(|| RequestError::bad(format!("missing or invalid integer field '{key}'")))
}

fn required_u32(value: &Json, key: &str) -> Result<u32, RequestError> {
    value
        .get(key)
        .and_then(Json::as_u32)
        .ok_or_else(|| RequestError::bad(format!("missing or invalid integer field '{key}'")))
}

/// One complete answer for a request: `ok` is transport/execution success while
/// `outcome` carries the §4 domain word (present for capture-shaped operations).
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub ok: bool,
    pub outcome: Option<Outcome>,
    pub error: Option<ErrorCode>,
    pub data: Option<Json>,
}

impl Answer {
    /// Non-capture operation that succeeded (ping, slow, dump_element, shutdown).
    pub fn info(data: Json) -> Answer {
        Answer {
            ok: true,
            outcome: None,
            error: None,
            data: Some(data),
        }
    }

    /// A capture-shaped operation that produced an outcome, including refusals.
    pub fn captured(outcome: Outcome, data: Json) -> Answer {
        Answer {
            ok: true,
            outcome: Some(outcome),
            error: ErrorCode::for_outcome(outcome),
            data: Some(data),
        }
    }

    /// A typed transport/execution failure: no domain outcome is claimed.
    pub fn failed(code: ErrorCode, data: Option<Json>) -> Answer {
        Answer {
            ok: false,
            outcome: None,
            error: Some(code),
            data,
        }
    }
}

/// Serializes one response line, guaranteeing the 1 MiB line limit: if the payload
/// cannot fit, the payload is replaced by `E_RESPONSE_TOO_LARGE` rather than truncated
/// into invalid JSON.
pub fn response_line(
    id: Option<u64>,
    ok: bool,
    outcome: Option<Outcome>,
    error: Option<ErrorCode>,
    data: Option<Json>,
) -> String {
    let mut line = serialize(id, ok, outcome, error, data.clone());
    if line.len() + 1 > MAX_MESSAGE_BYTES {
        line = serialize(
            id,
            false,
            None,
            Some(ErrorCode::ResponseTooLarge),
            Some(jobj(vec![(
                "detail",
                jstr(format!(
                    "response exceeded the {MAX_MESSAGE_BYTES}-byte line limit and was replaced"
                )),
            )])),
        );
    }
    line.push('\n');
    line
}

fn serialize(
    id: Option<u64>,
    ok: bool,
    outcome: Option<Outcome>,
    error: Option<ErrorCode>,
    data: Option<Json>,
) -> String {
    jobj(vec![
        ("id", id.map(juint).unwrap_or(Json::Null)),
        ("ok", jbool(ok)),
        (
            "outcome",
            outcome
                .map(|value| jstr(value.as_str()))
                .unwrap_or(Json::Null),
        ),
        (
            "error",
            error
                .map(|value| jstr(value.as_str()))
                .unwrap_or(Json::Null),
        ),
        ("data", data.unwrap_or(Json::Null)),
    ])
    .to_json()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn read_all(input: &[u8], cap: usize) -> Vec<LineRead> {
        let mut reader = Cursor::new(input.to_vec());
        let mut out = Vec::new();
        loop {
            let item =
                read_line_capped(&mut reader, cap).expect("framing must not fail on a cursor");
            let done = item == LineRead::Eof;
            out.push(item);
            if done {
                return out;
            }
        }
    }

    #[test]
    fn framing_round_trip_and_crlf() {
        let reads = read_all(b"{\"a\":1}\n{\"b\":2}\r\n{\"c\":3}\n", 1024);
        assert_eq!(
            reads,
            vec![
                LineRead::Line(b"{\"a\":1}".to_vec()),
                LineRead::Line(b"{\"b\":2}".to_vec()),
                LineRead::Line(b"{\"c\":3}".to_vec()),
                LineRead::Eof,
            ]
        );
    }

    #[test]
    fn framing_accepts_a_final_line_without_a_terminator() {
        let reads = read_all(b"{\"a\":1}", 1024);
        assert_eq!(
            reads,
            vec![LineRead::Line(b"{\"a\":1}".to_vec()), LineRead::Eof]
        );
    }

    #[test]
    fn framing_accepts_a_line_exactly_at_the_cap() {
        let line = vec![b'x'; 16];
        let mut input = line.clone();
        input.push(b'\n');
        assert_eq!(read_all(&input, 16)[0], LineRead::Line(line));
    }

    #[test]
    fn framing_rejects_an_oversized_line_and_resynchronizes() {
        let mut input = vec![b'x'; 64];
        input.push(b'\n');
        input.extend_from_slice(b"{\"ok\":true}\n");
        let reads = read_all(&input, 16);
        assert_eq!(
            reads,
            vec![
                LineRead::Oversized,
                LineRead::Line(b"{\"ok\":true}".to_vec()),
                LineRead::Eof,
            ]
        );
    }

    #[test]
    fn framing_reports_an_oversized_line_at_eof() {
        let input = vec![b'x'; 64];
        // The drained line is reported, then the stream reports end of file.
        assert_eq!(
            read_all(&input, 16),
            vec![LineRead::Oversized, LineRead::Eof]
        );
    }

    #[test]
    fn framing_keeps_lines_in_separate_buffers() {
        let mut input = Vec::new();
        for index in 0..5u8 {
            input.extend_from_slice(format!("{{\"n\":{index}}}\n").as_bytes());
        }
        let reads = read_all(&input, 1024);
        for index in 0..5u8 {
            assert_eq!(
                reads[index as usize],
                LineRead::Line(format!("{{\"n\":{index}}}").into_bytes())
            );
        }
    }

    #[test]
    fn json_round_trip_preserves_shape_and_escapes() {
        let value = jobj(vec![
            ("id", juint(7)),
            ("ok", jbool(true)),
            ("outcome", jstr("selected")),
            ("error", Json::Null),
            (
                "data",
                jobj(vec![
                    ("text", jstr("line\n\"quoted\"\tand \\ and \u{1}")),
                    (
                        "ranges",
                        jarr(vec![jobj(vec![("start", jint(0)), ("end", jint(4))])]),
                    ),
                    ("count", jint(-3)),
                ]),
            ),
        ]);
        let text = value.to_json();
        let parsed = Json::parse(&text).expect("round trip must parse");
        // Serialization is idempotent: the AST is re-normalized (a non-negative integer
        // literal is read back as `Json::Int`), so equality is asserted on the wire form.
        assert_eq!(parsed.to_json(), text);
        assert_eq!(
            parsed
                .get("data")
                .and_then(|d| d.get("text"))
                .and_then(Json::as_str),
            Some("line\n\"quoted\"\tand \\ and \u{1}")
        );
        assert_eq!(
            parsed
                .get("data")
                .and_then(|d| d.get("count"))
                .and_then(Json::as_i64),
            Some(-3)
        );
        assert_eq!(parsed.get("id").and_then(Json::as_u64), Some(7));
    }

    #[test]
    fn json_parses_surrogate_pairs_and_rejects_malformed_input() {
        let parsed = Json::parse("{\"s\":\"\\ud83d\\ude00\"}").expect("surrogate pair");
        assert_eq!(parsed.get("s").and_then(Json::as_str), Some("\u{1f600}"));
        let lone = Json::parse("{\"s\":\"\\ud83d\"}").expect("lone surrogate becomes U+FFFD");
        assert_eq!(lone.get("s").and_then(Json::as_str), Some("\u{fffd}"));
        for bad in [
            "",
            "{",
            "{\"a\":}",
            "{\"a\":1,}",
            "[1,]",
            "{\"a\" 1}",
            "{\"a\":01}",
            "{\"a\":1.5}",
            "{\"a\":1e3}",
            "{\"a\":\"\u{1}\"}",
            "nul",
            "true false",
            "{\"a\":\"unterminated}",
            "{\"a\":\"\\q\"}",
            "{\"a\":\"\\u12\"}",
        ] {
            assert!(Json::parse(bad).is_err(), "expected rejection: {bad:?}");
        }
        assert!(Json::parse("{\"a\":-1}").is_ok());
        assert!(Json::parse("{\"a\":18446744073709551615}").is_ok());
        assert!(Json::parse("{\"a\":18446744073709551616}").is_err());
    }

    #[test]
    fn json_parser_bounds_nesting() {
        let deep = format!(
            "{}1{}",
            "[".repeat(MAX_JSON_DEPTH + 2),
            "]".repeat(MAX_JSON_DEPTH + 2)
        );
        assert!(Json::parse(&deep).is_err());
        let ok = format!(
            "{}1{}",
            "[".repeat(MAX_JSON_DEPTH),
            "]".repeat(MAX_JSON_DEPTH)
        );
        assert!(Json::parse(&ok).is_ok());
    }

    #[test]
    fn request_ids_correlate_and_survive_bad_requests() {
        let value = Json::parse("{\"id\":42,\"op\":\"ping\"}").expect("parse");
        assert_eq!(request_id(&value), Some(42));
        assert!(matches!(Request::parse(&value), Ok(Request::Ping)));
        let bad = Json::parse("{\"id\":9,\"op\":\"nope\"}").expect("parse");
        assert_eq!(request_id(&bad), Some(9));
        let error = Request::parse(&bad).expect_err("unknown op must fail");
        assert_eq!(error.code, ErrorCode::UnknownOp);
        // No id at all is not an error; the response echoes null.
        assert_eq!(request_id(&Json::parse("{\"op\":\"ping\"}").unwrap()), None);
    }

    #[test]
    fn request_parsing_covers_every_documented_op() {
        let capture = Request::parse(
            &Json::parse("{\"op\":\"capture\",\"hwnd\":123,\"pid\":7,\"deadline_ms\":250}")
                .unwrap(),
        )
        .unwrap();
        match capture {
            Request::Capture(args) => {
                assert_eq!(args.hwnd, 123);
                assert_eq!(args.pid, 7);
                // The budget is never exceeded; the exact remainder depends on the clock.
                assert!(args.deadline.remaining_ms_at(Instant::now()) <= 250);
            }
            other => panic!("wrong request: {other:?}"),
        }
        let read = Request::parse(&Json::parse(
            "{\"op\":\"read_range\",\"hwnd\":1,\"pid\":2,\"start\":0,\"end\":11,\"deadline_ms\":100,\"expected_sha256\":\"0000000000000000000000000000000000000000000000000000000000000000\"}",
        ).unwrap()).unwrap();
        match read {
            Request::ReadRange(args) => {
                assert_eq!((args.start, args.end), (0, 11));
                assert_eq!(args.expected_sha256, Some([0u8; 32]));
                assert_eq!(args.expected_text, None);
            }
            other => panic!("wrong request: {other:?}"),
        }
        let dump =
            Request::parse(&Json::parse("{\"op\":\"dump_element\",\"hwnd\":1,\"pid\":2}").unwrap())
                .unwrap();
        match dump {
            Request::DumpElement(args) => {
                assert_eq!(args.depth, 2);
                assert!(!args.deadline.expired());
            }
            other => panic!("wrong request: {other:?}"),
        }
        assert!(matches!(
            Request::parse(&Json::parse("{\"op\":\"slow\",\"ms\":400}").unwrap()).unwrap(),
            Request::Slow { ms: 400 }
        ));
        assert!(matches!(
            Request::parse(&Json::parse("{\"op\":\"hang\"}").unwrap()).unwrap(),
            Request::Hang
        ));
        assert!(matches!(
            Request::parse(&Json::parse("{\"op\":\"shutdown\"}").unwrap()).unwrap(),
            Request::Shutdown
        ));
        assert_eq!(
            Request::parse(&Json::parse("{}").unwrap())
                .unwrap_err()
                .code,
            ErrorCode::BadRequest
        );
        assert_eq!(
            Request::parse(&Json::parse("{\"op\":\"capture\"}").unwrap())
                .unwrap_err()
                .code,
            ErrorCode::BadRequest
        );
        assert_eq!(
            Request::parse(&Json::parse("{\"op\":\"read_range\",\"hwnd\":1,\"pid\":2,\"start\":5,\"end\":2,\"deadline_ms\":10}").unwrap()).unwrap_err().code,
            ErrorCode::InvalidArg
        );
        assert_eq!(
            Request::parse(&Json::parse("{\"op\":\"read_range\",\"hwnd\":1,\"pid\":2,\"start\":0,\"end\":2,\"deadline_ms\":10,\"expected_sha256\":\"abc\"}").unwrap()).unwrap_err().code,
            ErrorCode::InvalidArg
        );
        assert_eq!(
            Request::parse(&Json::parse("{\"op\":\"slow\"}").unwrap())
                .unwrap_err()
                .code,
            ErrorCode::BadRequest
        );
    }

    #[test]
    fn deadline_arithmetic_is_deterministic() {
        let deadline = Deadline::from_ms(250);
        let start = Instant::now();
        let base = Deadline {
            start,
            budget: Duration::from_millis(250),
        };
        assert_eq!(base.remaining_ms_at(start), 250);
        assert!(!base.expired_at(start + Duration::from_millis(249)));
        assert!(base.expired_at(start + Duration::from_millis(250)));
        assert!(base.expired_at(start + Duration::from_millis(251)));
        assert_eq!(
            base.remaining_ms_at(start + Duration::from_millis(100)),
            150
        );
        // An overflowing budget saturates rather than panicking.
        let huge = Deadline::from_ms(u64::MAX);
        assert!(!huge.expired());
        assert!(deadline.remaining_ms() <= 250);
    }

    #[test]
    fn zero_deadline_is_already_expired() {
        let deadline = Deadline::from_ms(0);
        assert!(deadline.expired());
        assert_eq!(deadline.remaining_ms(), 0);
    }

    #[test]
    fn response_lines_match_the_wire_contract() {
        let line = response_line(
            Some(4),
            true,
            None,
            None,
            Some(jobj(vec![("pid", juint(9))])),
        );
        assert!(line.ends_with('\n'));
        let parsed = Json::parse(line.trim_end()).expect("response must parse");
        assert_eq!(parsed.get("id").and_then(Json::as_u64), Some(4));
        assert_eq!(parsed.get("ok"), Some(&Json::Bool(true)));
        assert_eq!(parsed.get("outcome"), Some(&Json::Null));
        assert_eq!(parsed.get("error"), Some(&Json::Null));
        assert_eq!(
            parsed
                .get("data")
                .and_then(|data| data.get("pid"))
                .and_then(Json::as_u64),
            Some(9)
        );

        let refused = Answer::captured(
            Outcome::Unsupported,
            jobj(vec![("detail", jstr("no text pattern"))]),
        );
        let line = response_line(
            Some(5),
            refused.ok,
            refused.outcome,
            refused.error,
            refused.data,
        );
        let parsed = Json::parse(line.trim_end()).expect("parse");
        assert_eq!(parsed.get("ok"), Some(&Json::Bool(true)));
        assert_eq!(
            parsed.get("outcome").and_then(Json::as_str),
            Some("unsupported")
        );
        assert_eq!(
            parsed.get("error").and_then(Json::as_str),
            Some("E_NO_TEXT_PATTERN")
        );

        let failure = Answer::failed(
            ErrorCode::UiaError,
            Some(jobj(vec![("hresult", jstr("0x80004005"))])),
        );
        let line = response_line(
            None,
            failure.ok,
            failure.outcome,
            failure.error,
            failure.data,
        );
        let parsed = Json::parse(line.trim_end()).expect("parse");
        assert_eq!(parsed.get("id"), Some(&Json::Null));
        assert_eq!(parsed.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(parsed.get("outcome"), Some(&Json::Null));
        assert_eq!(
            parsed.get("error").and_then(Json::as_str),
            Some("E_UIA_ERROR")
        );
    }

    #[test]
    fn oversized_responses_are_replaced_not_truncated() {
        let huge = jstr("a".repeat(MAX_MESSAGE_BYTES));
        let line = response_line(
            Some(1),
            true,
            Some(Outcome::Selected),
            None,
            Some(jobj(vec![("text", huge)])),
        );
        assert!(line.len() <= MAX_MESSAGE_BYTES);
        let parsed = Json::parse(line.trim_end()).expect("replacement must be valid JSON");
        assert_eq!(parsed.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(parsed.get("outcome"), Some(&Json::Null));
        assert_eq!(
            parsed.get("error").and_then(Json::as_str),
            Some("E_RESPONSE_TOO_LARGE")
        );
    }
}
