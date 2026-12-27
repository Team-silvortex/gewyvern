#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]

//! Stable, product-independent GewyLang IR values, validation, and wire exchange.
//! Without default features, only the event runtime is built (`core` + `alloc`).

extern crate alloc;

mod branch;
mod clock;
mod matching;
mod observation;
mod timing;
mod transaction_key;
mod transaction_reply;
mod transitions;

pub use branch::*;
pub use clock::*;
pub use matching::*;
pub use observation::*;
pub use timing::*;
pub use transaction_key::*;
pub use transaction_reply::*;
pub use transitions::{TransitionGuard, TransitionInput, TransitionTable};

#[cfg(feature = "std")]
mod analysis;
#[cfg(feature = "std")]
mod binding;
#[cfg(feature = "std")]
mod diagnostics;
#[cfg(feature = "std")]
mod diff;
#[cfg(feature = "std")]
mod fingerprint;
#[cfg(feature = "std")]
mod predicate_diff;
#[cfg(feature = "std")]
mod predicates;
#[cfg(feature = "std")]
mod projection;
#[cfg(feature = "std")]
mod validation;
#[cfg(feature = "std")]
mod wire;

#[cfg(feature = "std")]
pub use {
    analysis::*, binding::*, diagnostics::*, diff::*, fingerprint::*, predicate_diff::*,
    predicates::*, projection::*, validation::*, wire::*,
};
