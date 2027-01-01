//! Shared wire-independent contracts for native saved-report readers.
mod catalog;
mod completion;
pub mod framed;
pub mod machine;
pub mod observations;
pub mod review;
pub mod stream;
pub mod tcp;

pub use completion::{CompletionCheck, CompletionRelation};
pub use tcp::Counters as TcpCounters;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Assessment {
    Observed,
    Gaps,
    NoObservations,
}

impl Assessment {
    // An upper layer inherits every transport gap, not its claim of success.
    pub fn with_annotations(&self, observed: bool, gaps: &mut Vec<usize>) -> Self {
        gaps.sort_unstable();
        gaps.dedup();
        Self::from_coverage(observed, !gaps.is_empty() || *self == Self::Gaps)
    }

    // A known gap takes precedence even if no observations survived.
    pub fn from_coverage(observed: bool, gaps: bool) -> Self {
        match (observed, gaps) {
            (_, true) => Self::Gaps,
            (true, false) => Self::Observed,
            (false, false) => Self::NoObservations,
        }
    }
}

pub fn scope_id(path: &str) -> Option<String> {
    use ring::digest::{SHA256, digest};
    gewyvern_capture_contract::saved::valid_scope(path).then(|| {
        digest(&SHA256, path.as_bytes())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    })
}
