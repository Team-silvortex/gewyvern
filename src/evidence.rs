//! Read-only diagnostics for saved observations. Never reattach a collector or
//! use a saved narrative, protocol IR or model opinion as primary evidence.
pub mod dns;
mod framed;
pub mod grpc;
pub mod http;
pub mod http2;
pub mod kafka;
pub mod memcached;
pub mod mqtt;
pub mod mysql;
pub mod otlp;
pub mod postgres;
mod receipt;
pub mod redis;
mod tcp;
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
