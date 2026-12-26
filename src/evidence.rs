//! Read-only diagnostics for saved observations. Never reattach a collector or
//! use a saved narrative, protocol IR or model opinion as primary evidence.
mod database;
pub mod dns;
pub mod http;
pub mod mysql;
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
