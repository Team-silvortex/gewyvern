//! Read-only diagnostics for saved observations. Never reattach a collector or
//! use a saved narrative, protocol IR or model opinion as primary evidence.
pub mod amqp;
pub mod dns;
mod framed;
pub mod grpc;
pub mod http;
pub mod http2;
pub mod kafka;
mod machine;
pub mod memcached;
pub mod mqtt;
pub mod mysql;
pub mod nats;
pub mod otlp;
pub mod postgres;
mod receipt;
pub mod redis;
pub mod smtp;
mod tcp;
pub use framed::InputError as FramedInputError;
pub use receipt::{CaptureView, StatusCheck};
pub use tcp::Counters as TcpCounters;

#[derive(Debug, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Assessment {
    Observed,
    Gaps,
    NoObservations,
}

impl Assessment {
    // An upper layer inherits every transport gap, not its claim of success.
    fn with_annotations(&self, observed: bool, gaps: &mut Vec<usize>) -> Self {
        gaps.sort_unstable();
        gaps.dedup();
        Self::from_coverage(observed, !gaps.is_empty() || *self == Self::Gaps)
    }

    // A known gap takes precedence even if no observations survived.
    fn from_coverage(observed: bool, gaps: bool) -> Self {
        match (observed, gaps) {
            (_, true) => Self::Gaps,
            (true, false) => Self::Observed,
            (false, false) => Self::NoObservations,
        }
    }
}

fn scope_id(path: &str) -> Option<String> {
    use ring::digest::{SHA256, digest};
    gewyvern_capture_contract::saved::valid_scope(path).then(|| {
        digest(&SHA256, path.as_bytes())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    })
}
