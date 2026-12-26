//! Deserialize a bounded collection of named records without accepting
//! serde's positional-array representation of a struct.
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::{fmt, marker::PhantomData};

pub(crate) struct Object<T>(pub T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        object(d).map(Self)
    }
}

pub(crate) fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    struct Record<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Record<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a named observation record")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(de::value::MapAccessDeserializer::new(map))
        }
    }
    d.deserialize_map(Record::<T>(PhantomData))
}

/// With `default`, absence is None. A supplied field must decode as T, so
/// only a deliberately nullable T (e.g. MQTT's Option<u16>) accepts null.
pub(crate) mod present {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(crate) fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
        d: D,
    ) -> Result<Option<T>, D::Error> {
        T::deserialize(d).map(Some)
    }

    // Require the matching skip_serializing_if on output. Never turn a
    // field we did not observe into an explicit null on the way back out.
    pub(crate) fn serialize<S: Serializer, T: Serialize>(
        field: &Option<T>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        let value = field
            .as_ref()
            .ok_or_else(|| serde::ser::Error::custom("omit absent observation fields"))?;
        s.serialize_some(value)
    }
}

/// Same presence contract, but a record must be a map, not a positional array.
pub(crate) mod named {
    pub(crate) use super::present::serialize;
    use serde::{Deserialize, Deserializer};

    pub(crate) fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
        d: D,
    ) -> Result<Option<T>, D::Error> {
        super::object(d).map(Some)
    }
}

/// Bound work while decoding, before allocating the entire input array.
pub(crate) fn bounded<'de, D, T, const LIMIT: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    bounded_map::<_, T, T, LIMIT>(deserializer, |_, item| Some(item))
}

/// Convert one record at a time. A full window of wire records and a second
/// full window of decoded facts should never have to coexist.
pub(crate) fn bounded_map<'de, D, T, R, const LIMIT: usize>(
    deserializer: D,
    convert: fn(usize, T) -> Option<R>,
) -> Result<Vec<R>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    sequence::<_, Object<T>, _, LIMIT>(deserializer, |i, Object(item)| convert(i, item))
}

/// Bounded scalar arrays do not use the named-record adapter.
pub(crate) fn values<'de, D: Deserializer<'de>, T: Deserialize<'de>, const LIMIT: usize>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    sequence::<_, T, _, LIMIT>(d, |_, item| Some(item))
}

pub(crate) fn present_values<'de, D: Deserializer<'de>, T: Deserialize<'de>, const LIMIT: usize>(
    d: D,
) -> Result<Option<Vec<T>>, D::Error> {
    values::<_, T, LIMIT>(d).map(Some)
}

fn sequence<'de, D: Deserializer<'de>, T: Deserialize<'de>, R, const LIMIT: usize>(
    deserializer: D,
    convert: impl Fn(usize, T) -> Option<R>,
) -> Result<Vec<R>, D::Error> {
    struct List<T, R, F, const N: usize>(F, PhantomData<fn(T) -> R>);
    impl<'de, T: Deserialize<'de>, R, F: Fn(usize, T) -> Option<R>, const N: usize> Visitor<'de>
        for List<T, R, F, N>
    {
        type Value = Vec<R>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most {N} observations")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<R>, A::Error> {
            // Buffered tagged events know their list length. Avoid reserving
            // an entire window for each one-partition request or reply.
            let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(N).min(N).min(64));
            while let Some(item) = seq.next_element()? {
                if items.len() == N {
                    return Err(de::Error::custom("observation limit exceeded"));
                }
                items.push(
                    self.0(items.len(), item)
                        .ok_or_else(|| de::Error::custom("invalid saved observation"))?,
                );
            }
            Ok(items)
        }
    }
    deserializer.deserialize_seq(List::<T, R, _, LIMIT>(convert, PhantomData))
}

#[cfg(test)]
mod tests {
    use super::{named, present};
    use serde::{Deserialize, Serialize};
    use serde_json::{Value, from_value, json, to_value};

    #[derive(Debug, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Sample {
        count: u8,
    }

    #[derive(Debug, Deserialize, Serialize)]
    struct Record {
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        flag: Option<bool>,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        nullable: Option<Option<u16>>,
        #[serde(default, with = "named", skip_serializing_if = "Option::is_none")]
        sample: Option<Sample>,
    }

    #[test]
    fn absence_is_not_a_placeholder_for_an_observed_zero_false_or_explicit_null() {
        for doc in [
            json!({}),
            json!({"flag": false, "sample": {"count": 0}}),
            json!({"nullable": null}),
            json!({"nullable": 0}),
        ] {
            let observed: Record = from_value(doc.clone()).unwrap();
            assert_eq!(to_value(observed).unwrap(), doc);
        }
        for doc in [
            json!({"flag": null}),
            json!({"sample": null}),
            json!({"sample": [0]}),
        ] {
            assert!(from_value::<Record>(doc).is_err());
        }
    }

    #[test]
    fn scalar_arrays_and_named_records_share_limits_not_shapes() {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Lists {
            #[serde(default, deserialize_with = "super::present_values::<_, _, 2>")]
            codes: Option<Vec<u8>>,
            #[serde(deserialize_with = "super::bounded::<_, _, 1>")]
            rows: Vec<Sample>,
        }

        let data: Lists = from_value(json!({"codes":[0,128],"rows":[{"count":9}]})).unwrap();
        assert_eq!(data.codes.unwrap(), [0, 128]);
        assert_eq!(data.rows[0].count, 9);
        assert!(
            from_value::<Lists>(json!({"rows":[]}))
                .unwrap()
                .codes
                .is_none()
        );
        for input in [
            json!({"codes":null,"rows":[]}),
            json!({"codes":[null],"rows":[]}),
            json!({"codes":[1,2,3],"rows":[]}),
            json!({"codes":[{"count":1}],"rows":[]}),
            json!({"rows":[[7]]}),
            json!({"rows":[{"count":1},{"count":2}]}),
        ] {
            assert!(from_value::<Lists>(input).is_err());
        }
    }

    #[test]
    fn a_missing_skip_rule_cannot_emit_a_false_observation() {
        #[derive(Serialize)]
        struct Broken {
            #[serde(with = "present")]
            field: Option<Value>,
        }
        assert!(to_value(Broken { field: None }).is_err());
    }
}
