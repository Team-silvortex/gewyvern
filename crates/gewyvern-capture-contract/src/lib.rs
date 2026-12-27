//! Shared by the Linux collector, export decoder and offline evidence readers.
use serde::{Deserialize, Serialize};

/// Common boundaries for saved observations, not live collector quotas.
pub mod saved {
    pub const MAX_FACTS: usize = 65_536;
    pub const MAX_TIMESTAMP_MS: u64 = 253_402_300_799_999;

    pub fn valid_id(id: &str) -> bool {
        (1..=96).contains(&id.len())
            && id.as_bytes()[0].is_ascii_alphanumeric()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    }

    /// Capture paths use Linux syntax even when read on another platform.
    pub fn valid_scope(path: &str) -> bool {
        path.starts_with('/') && path.len() <= 4096 && !path.chars().any(char::is_control)
    }
}

// Decimal strings retain exact u64 counts in JavaScript/UI consumers.
mod decimal {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(value: &u64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
        let text = String::deserialize(deserializer)?;
        let value = text.parse::<u64>().map_err(serde::de::Error::custom)?;
        if value.to_string() != text {
            return Err(serde::de::Error::custom("noncanonical counter"));
        }
        Ok(value)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KernelCounters {
    #[serde(with = "decimal")]
    pub matched: u64,
    #[serde(with = "decimal")]
    pub ring_dropped: u64,
    #[serde(with = "decimal")]
    pub unsupported: u64,
    #[serde(with = "decimal")]
    pub malformed: u64,
    #[serde(with = "decimal")]
    pub no_cookie: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureSnapshot {
    pub schema_version: u8,
    pub run_id: String,
    pub cgroup: String,
    pub udp_port: u16,
    pub state: CaptureState,
    pub kernel: KernelCounters,
    #[serde(with = "decimal")]
    pub received: u64,
    #[serde(with = "decimal")]
    pub retained: u64,
    #[serde(with = "decimal")]
    pub userspace_dropped: u64,
    #[serde(with = "decimal")]
    pub decode_rejected: u64,
    pub final_accounted: bool,
    pub incomplete: bool,
}

/// Equality token for a single API publication, not a clock or proof of origin.
/// The digest covers the exact bytes of the corresponding API export.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureBinding {
    pub schema_version: u8,
    pub generation: String,
    pub run_id: String,
    pub export_sha256: String,
}

impl CaptureBinding {
    pub fn valid(&self) -> bool {
        fn lower_hex(value: &str, len: usize) -> bool {
            value.len() == len
                && value
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        self.schema_version == 1
            && saved::valid_id(&self.run_id)
            && lower_hex(&self.generation, 32)
            && lower_hex(&self.export_sha256, 64)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureState {
    Running,
    Stopped,
    Failed,
}

impl CaptureSnapshot {
    /// A failed drain can publish a final batch alongside the last *earlier*
    /// counter snapshot. Never treat that tail as reconciled or add its count
    /// to the cumulative totals. See the failure path in capture_runtime.
    pub fn admits_saved_window(&self, count: usize) -> bool {
        count <= saved::MAX_FACTS
            && (count as u64 <= self.retained
                || (self.state == CaptureState::Failed && !self.final_accounted && self.incomplete))
    }

    /// Final accounting and completeness are separate claims. A running
    /// publication may have records in flight between these counters.
    pub fn valid_accounting(&self) -> bool {
        self.schema_version == 1
            && self.udp_port != 0
            && !self.run_id.is_empty()
            && (self.state != CaptureState::Stopped || self.final_accounted)
            && (!self.final_accounted || (self.state != CaptureState::Running && self.reconciles()))
            && (self.incomplete || (!self.has_loss() && self.state != CaptureState::Failed))
    }

    pub fn reconciles(&self) -> bool {
        self.received.checked_add(self.kernel.ring_dropped) == Some(self.kernel.matched)
            && self
                .retained
                .checked_add(self.userspace_dropped)
                .and_then(|n| n.checked_add(self.decode_rejected))
                == Some(self.received)
    }
    pub fn has_loss(&self) -> bool {
        self.kernel.ring_dropped != 0
            || self.kernel.unsupported != 0
            || self.kernel.malformed != 0
            || self.kernel.no_cookie != 0
            || self.userspace_dropped != 0
            || self.decode_rejected != 0
    }
}
