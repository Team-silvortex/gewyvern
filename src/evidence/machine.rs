//! Typed dispatch over decoded evidence. Only report values need name lookup.
mod bindings;
mod lifecycle;
pub use crate::{events, policy, settle};
pub use lifecycle::append;

use serde::de::{
    DeserializeOwned,
    value::{Error, StrDeserializer},
};

pub fn name<T: DeserializeOwned>(atom: &str) -> Result<T, &'static str> {
    T::deserialize(StrDeserializer::<Error>::new(atom)).map_err(|_| "unknown transition symbol")
}
