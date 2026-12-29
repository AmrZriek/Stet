//! Wire/evidence JSON backed by serde_json. The existing value API keeps callers stable.

use stet_v2_wire::codec;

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
    UInt(u64),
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
            Json::UInt(i) => i64::try_from(*i).ok(),
            Json::Float(f) if f.fract() == 0.0 && *f >= -(2f64.powi(63)) && *f < 2f64.powi(63) => {
                Some(*f as i64)
            }
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        self.as_u64().and_then(|i| u32::try_from(i).ok())
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Json::UInt(i) => Some(*i),
            _ => self.as_i64().and_then(|i| u64::try_from(i).ok()),
        }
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
        f.write_str(&serde_json::to_string(self).map_err(|_| std::fmt::Error)?)
    }
}

impl serde::Serialize for Json {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(value) => serializer.serialize_bool(*value),
            Self::Int(value) => serializer.serialize_i64(*value),
            Self::UInt(value) => serializer.serialize_u64(*value),
            Self::Float(value) => serializer.serialize_f64(*value),
            Self::Str(value) => serializer.serialize_str(value),
            Self::Array(values) => {
                let mut sequence = serializer.serialize_seq(Some(values.len()))?;
                for value in values {
                    sequence.serialize_element(value)?;
                }
                sequence.end()
            }
            Self::Object(values) => {
                let mut object = serializer.serialize_map(Some(values.len()))?;
                for (key, value) in values {
                    object.serialize_entry(key, value)?;
                }
                object.end()
            }
        }
    }
}

fn from_value(value: serde_json::Value) -> Json {
    use serde_json::Value;
    match value {
        Value::Null => Json::Null,
        Value::Bool(value) => Json::Bool(value),
        Value::Number(value) => match value.as_i64() {
            Some(value) => Json::Int(value),
            None => match value.as_u64() {
                Some(value) => Json::UInt(value),
                None => Json::Float(value.as_f64().expect("finite JSON number")),
            },
        },
        Value::String(value) => Json::Str(value),
        Value::Array(values) => Json::Array(values.into_iter().map(from_value).collect()),
        Value::Object(values) => Json::Object(
            values
                .into_iter()
                .map(|(key, value)| (key, from_value(value)))
                .collect(),
        ),
    }
}

fn json_error(input: &str, error: serde_json::Error) -> JsonError {
    JsonError {
        offset: codec::error_offset(input, &error),
        message: error.to_string(),
    }
}

pub fn parse(input: &str) -> Result<Json, JsonError> {
    serde_json::from_str::<codec::StrictValue<{ MAX_DEPTH - 1 }>>(input)
        .map(|value| from_value(value.0))
        .map_err(|error| json_error(input, error))
}

/// Decode one value and report the first byte following it.
pub fn parse_prefix(input: &str) -> Result<(Json, usize), JsonError> {
    let mut stream = serde_json::Deserializer::from_str(input)
        .into_iter::<codec::StrictValue<{ MAX_DEPTH - 1 }>>();
    let value = stream
        .next()
        .ok_or_else(|| JsonError {
            offset: input.len(),
            message: "unexpected end of input".into(),
        })?
        .map_err(|error| json_error(input, error))?;
    Ok((from_value(value.0), stream.byte_offset()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsigned_protocol_integers_round_trip_without_rounding() {
        for number in [i64::MAX as u64 + 1, u64::MAX - 1, u64::MAX] {
            let source = number.to_string();
            let parsed = parse(&source).unwrap();
            assert_eq!(parsed.as_u64(), Some(number));
            assert_eq!(parsed.as_i64(), None);
            assert_eq!(parsed.to_string(), source);
        }
    }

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
        assert!(parse(r#""\ud83d""#).is_err());
        assert!(parse(r#""\ude00""#).is_err());
    }

    #[test]
    fn rejects_malformed_frames() {
        for input in [
            r#"{"a":1} garbage"#,
            r#"{"a":1,"a":2}"#,
            "[1,2",
            r#"{"a":01}"#,
            r#"{"a":NaN}"#,
            r#""unterminated"#,
            "",
            "{\"a\": \"\u{1}\"}",
            r#""bad\qescape"#,
        ] {
            let error = parse(input).expect_err("malformed JSON must be rejected");
            assert!(error.offset <= input.len());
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
        assert!(
            parse("1e400")
                .unwrap_err()
                .message
                .contains("number out of range")
        );
        assert_eq!(Json::Float(1.0).as_i64(), Some(1));
    }

    #[test]
    fn prefix_parse_reports_offset() {
        let (value, offset) = parse_prefix(r#"{"a":1} trailing"#).unwrap();
        assert_eq!(value.require_u64("a").unwrap(), 1);
        assert_eq!(&"{\"a\":1} trailing"[offset..], " trailing");
    }
}
