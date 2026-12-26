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
    struct List<T, R, const N: usize>(fn(usize, T) -> Option<R>);
    impl<'de, T: Deserialize<'de>, R, const N: usize> Visitor<'de> for List<T, R, N> {
        type Value = Vec<R>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most {N} observations")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<R>, A::Error> {
            // Buffered tagged events know their list length. Avoid reserving
            // an entire window for each one-partition request or reply.
            let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(N).min(N).min(64));
            while let Some(Object(item)) = seq.next_element()? {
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
    deserializer.deserialize_seq(List::<T, R, LIMIT>(convert))
}
