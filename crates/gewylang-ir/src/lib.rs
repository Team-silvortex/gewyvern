#![forbid(unsafe_code)]

//! Stable, product-independent GewyLang IR values, validation, and wire exchange.

mod analysis;
mod binding;
mod branch;
mod diagnostics;
mod diff;
mod fingerprint;
mod matching;
mod observation;
mod predicate_diff;
mod predicates;
mod projection;
mod timing;
mod validation;
mod wire;

pub use analysis::*;
pub use binding::*;
pub use branch::*;
pub use diagnostics::*;
pub use diff::*;
pub use fingerprint::*;
pub use matching::*;
pub use observation::*;
pub use predicate_diff::*;
pub use predicates::*;
pub use projection::*;
pub use timing::*;
pub use validation::*;
pub use wire::*;
