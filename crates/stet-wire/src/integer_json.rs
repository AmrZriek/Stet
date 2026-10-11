//! Shared integer-only wire values for UIA and the disposable target.

use crate::codec;

pub const MAX_JSON_DEPTH: usize = 32;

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
    pub reason: String,
    pub offset: usize,
}

impl Json {
    pub fn parse(text: &str) -> Result<Json, JsonError> {
        let value =
            serde_json::from_str::<codec::StrictValue<MAX_JSON_DEPTH>>(text).map_err(|error| {
                JsonError {
                    offset: codec::error_offset(text, &error),
                    reason: error.to_string(),
                }
            })?;
        from_value(value.0).map_err(|reason| JsonError {
            offset: 0,
            reason: reason.into(),
        })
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
        serde_json::to_string(self).expect("JSON serialization to a String")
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

impl serde::Serialize for Json {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(value) => serializer.serialize_bool(*value),
            Self::Int(value) => serializer.serialize_i64(*value),
            Self::UInt(value) => serializer.serialize_u64(*value),
            Self::Str(value) => serializer.serialize_str(value),
            Self::Arr(values) => {
                let mut sequence = serializer.serialize_seq(Some(values.len()))?;
                for value in values {
                    sequence.serialize_element(value)?;
                }
                sequence.end()
            }
            Self::Obj(values) => {
                let mut object = serializer.serialize_map(Some(values.len()))?;
                for (key, value) in values {
                    object.serialize_entry(key, value)?;
                }
                object.end()
            }
        }
    }
}

fn from_value(value: serde_json::Value) -> Result<Json, &'static str> {
    use serde_json::Value;
    Ok(match value {
        Value::Null => Json::Null,
        Value::Bool(value) => Json::Bool(value),
        Value::Number(value) => {
            if let Some(value) = value.as_i64() {
                Json::Int(value)
            } else if let Some(value) = value.as_u64() {
                Json::UInt(value)
            } else {
                return Err("fractional and exponent numbers are not supported");
            }
        }
        Value::String(value) => Json::Str(value),
        Value::Array(values) => Json::Arr(
            values
                .into_iter()
                .map(from_value)
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(values) => Json::Obj(
            values
                .into_iter()
                .map(|(key, value)| Ok((key, from_value(value)?)))
                .collect::<Result<_, &'static str>>()?,
        ),
    })
}
