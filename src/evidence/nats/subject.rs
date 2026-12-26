//! Trace-local aliases preserve token boundaries without storing any names.
use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::sync::Arc;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Token {
    Id(u32),
    One,
    Tail,
}

impl Serialize for Token {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Id(n) => s.serialize_u32(*n),
            Self::One => s.serialize_str("*"),
            Self::Tail => s.serialize_str(">"),
        }
    }
}

impl<'de> Deserialize<'de> for Token {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Word;
        impl Visitor<'_> for Word {
            type Value = Token;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a numeric alias, * or >")
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> Result<Token, E> {
                u32::try_from(n).map(Token::Id).map_err(E::custom)
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Token, E> {
                match s {
                    "*" => Ok(Token::One),
                    ">" => Ok(Token::Tail),
                    _ => Err(E::custom("expected NATS wildcard")),
                }
            }
        }
        d.deserialize_any(Word)
    }
}

// The event, exchange summary and inbox lookup share the same tokens.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Subject(Arc<[Token]>);

impl Serialize for Subject {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(s)
    }
}

impl<'de> Deserialize<'de> for Subject {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Tokens;
        impl<'de> Visitor<'de> for Tokens {
            type Value = Subject;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("one to 32 numeric tokens or NATS wildcards")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Subject, A::Error> {
                let mut tokens = Vec::with_capacity(seq.size_hint().unwrap_or(1).min(32));
                while let Some(token) = seq.next_element::<Token>()? {
                    if tokens.len() == 32 || tokens.last() == Some(&Token::Tail) {
                        return Err(de::Error::custom("invalid NATS filter"));
                    }
                    tokens.push(token);
                }
                if tokens.is_empty() {
                    return Err(de::Error::custom("empty NATS subject"));
                }
                Ok(Subject(tokens.into()))
            }
        }
        d.deserialize_seq(Tokens)
    }
}

impl Subject {
    pub(super) fn concrete(&self) -> bool {
        self.0.iter().all(|token| matches!(token, Token::Id(_)))
    }

    pub(super) fn matches(&self, subject: &Subject) -> bool {
        // Even a trailing > consumes at least one token.
        if self.0.len() > subject.0.len() {
            return false;
        }
        for (token, actual) in self.0.iter().zip(subject.0.iter()) {
            match token {
                Token::Tail => return true,
                Token::Id(_) if token != actual => return false,
                _ => {}
            }
        }
        self.0.len() == subject.0.len()
    }
}
