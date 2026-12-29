//! Decode the high-volume fact array one row at a time. Keep a single serde
//! deserializer for the entire document, including its nesting and EOF checks.
use super::json::{JsonValue, convert_json_value};
use super::{ExportError, FactEnvelope, parse_fact};
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::{collections::BTreeMap, fmt};

type Facts = Result<Vec<FactEnvelope>, ExportError>;

pub(super) struct BundleInput {
    pub fields: BTreeMap<String, JsonValue>,
    pub facts: Facts,
}

struct FactArray;

impl<'de> DeserializeSeed<'de> for FactArray {
    type Value = Facts;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Facts, D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for FactArray {
    type Value = Facts;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a fact array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Facts, A::Error> {
        let mut result = Ok(Vec::new());
        while let Some(raw) = seq.next_element::<Value>()? {
            // Keep only the first codec error. Serde still checks the full
            // document for truncation and excessive nesting after that row.
            if let Ok(facts) = &mut result {
                match convert_json_value(raw).and_then(|value| parse_fact(&value)) {
                    Ok(fact) => facts.push(fact),
                    Err(error) => result = Err(error),
                }
            }
        }
        Ok(result)
    }
}

struct BundleVisitor;

impl<'de> Visitor<'de> for BundleVisitor {
    type Value = (serde_json::Map<String, Value>, Option<Facts>);

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an export bundle object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut fields = serde_json::Map::new();
        let mut rows = None;
        while let Some(key) = map.next_key::<String>()? {
            if key == "facts" {
                rows = Some(map.next_value_seed(FactArray)?);
            } else {
                fields.insert(key, map.next_value()?);
            }
        }
        Ok((fields, rows))
    }
}

pub(super) fn decode(input: &str) -> Result<BundleInput, ExportError> {
    let mut decoder = serde_json::Deserializer::from_str(input);
    let (fields, rows) = decoder.deserialize_map(BundleVisitor).map_err(|e| {
        if e.is_data() {
            let shape = if input.trim_start().starts_with('{') {
                "expected array"
            } else {
                "expected object"
            };
            ExportError::InvalidShape(shape.into())
        } else {
            ExportError::InvalidJson(e.to_string())
        }
    })?;
    decoder
        .end()
        .map_err(|e| ExportError::InvalidJson(e.to_string()))?;
    Ok(BundleInput {
        fields: convert_json_value(Value::Object(fields))?.into_object()?,
        facts: rows.unwrap_or_else(|| Err(ExportError::InvalidShape("missing facts".into()))),
    })
}
