//! Sender and association facts shared across layers, not stream state.
use serde::{Deserialize, Deserializer, Serialize, de};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Client,
    Server,
}

impl<'de> Deserialize<'de> for Side {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(transparent)]
        struct Name<'a>(#[serde(borrow)] Cow<'a, str>);
        let Name(value) = Name::deserialize(d)?;
        match value.as_ref() {
            "client" => Ok(Self::Client),
            "server" => Ok(Self::Server),
            _ => Err(de::Error::custom("expected HTTP/2 sender")),
        }
    }
}

impl Side {
    pub fn peer(self) -> Self {
        match self {
            Self::Client => Self::Server,
            Self::Server => Self::Client,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Issue {
    Unmatched,
    StreamIdReuse,
    OutOfOrder,
    AfterReset,
    AfterEnd,
    WrongStage,
}
