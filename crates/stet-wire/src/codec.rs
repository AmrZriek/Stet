//! Serde JSON with Stet's duplicate-key and nesting policy.
//! Grammar, escaping and number decoding belong to serde_json.

use serde::de::{Deserialize, DeserializeSeed, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

pub struct StrictValue<const DEPTH: usize>(pub Value);

impl<'de, const DEPTH: usize> Deserialize<'de> for StrictValue<DEPTH> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Seed {
            depth: 0,
            limit: DEPTH,
        }
        .deserialize(deserializer)
        .map(Self)
    }
}

#[derive(Clone, Copy)]
struct Seed {
    depth: usize,
    limit: usize,
}

impl<'de> DeserializeSeed<'de> for Seed {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        if self.depth > self.limit {
            return Err(D::Error::custom("JSON nesting is too deep"));
        }
        deserializer.deserialize_any(self)
    }
}

impl Seed {
    fn child(self) -> Self {
        Self {
            depth: self.depth + 1,
            ..self
        }
    }
}

impl<'de> Visitor<'de> for Seed {
    type Value = Value;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E: Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }
    fn visit_i64<E: Error>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }
    fn visit_u64<E: Error>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }
    fn visit_f64<E: Error>(self, value: f64) -> Result<Value, E> {
        Number::from_f64(value)
            .map(Value::Number)
            .ok_or_else(|| E::custom("number out of range"))
    }
    fn visit_str<E: Error>(self, value: &str) -> Result<Value, E> {
        Ok(Value::String(value.into()))
    }
    fn visit_string<E: Error>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = sequence.next_element_seed(self.child())? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Value, A::Error> {
        let mut values = Map::new();
        while let Some(key) = object.next_key::<String>()? {
            if values.contains_key(&key) {
                return Err(A::Error::custom("duplicate object key"));
            }
            values.insert(key, object.next_value_seed(self.child())?);
        }
        Ok(Value::Object(values))
    }
}

pub fn error_offset(text: &str, error: &serde_json::Error) -> usize {
    if error.is_eof() {
        return text.len();
    }
    let preceding: usize = text
        .split_inclusive('\n')
        .take(error.line().saturating_sub(1))
        .map(str::len)
        .sum();
    (preceding + error.column().saturating_sub(1)).min(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_offsets_identify_the_rejected_byte() {
        for text in ["@", "{\"a\": @}", "{\n\"é\": @}"] {
            let error = serde_json::from_str::<StrictValue<32>>(text).err().unwrap();
            assert_eq!(
                error_offset(text, &error),
                text.find('@').unwrap(),
                "{text:?}"
            );
        }
    }

    #[test]
    fn incomplete_input_offsets_point_to_the_end() {
        for text in ["", "{\"a\":", "{\n\"é\":"] {
            let error = serde_json::from_str::<StrictValue<32>>(text).err().unwrap();
            assert!(error.is_eof());
            assert_eq!(error_offset(text, &error), text.len(), "{text:?}");
        }
    }
}
