//! Current capture projection. Skip derived results and keep only observations.
mod packet;

use super::observations::{Object, bounded, object};
use super::validate_offload_groups;
use crate::ledger::{FactEnvelope, FactKind};
use crate::live_capture::CaptureSnapshot;
use gewyvern_capture_contract::saved::MAX_FACTS;
use serde::Deserialize;
use serde::de::IgnoredAny;
use std::collections::BTreeSet;

#[derive(Deserialize)]
pub(crate) struct Window {
    #[serde(deserialize_with = "object")]
    pub capture: CaptureSnapshot,
    #[serde(deserialize_with = "packet::decode")]
    pub facts: Vec<FactEnvelope>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_FACTS>")]
    pub rejected_facts: Vec<IgnoredAny>,
    #[serde(deserialize_with = "object")]
    pub debug_summary: Counts,
    ingest_trust_mode: String,
}

#[derive(Deserialize)]
pub(crate) struct Counts {
    accepted_facts: usize,
    rejected_facts: usize,
    pub degraded: bool,
}

impl Window {
    pub fn decode(text: &str) -> Option<Self> {
        let Object(window) = serde_json::from_str::<Object<Self>>(text).ok()?;
        let count = window.facts.len() + window.rejected_facts.len();
        let capture = &window.capture;
        // Capture counters are cumulative; export facts cover only one window.
        if !capture.admits_saved_window(count)
            || window.ingest_trust_mode != "unverified-local"
            || window.debug_summary.accepted_facts != window.facts.len()
            || window.debug_summary.rejected_facts != window.rejected_facts.len()
        {
            return None;
        }
        let mut ids = BTreeSet::new();
        for fact in &window.facts {
            let FactKind::PacketMeta(packet) = &fact.kind else {
                return None;
            };
            if !ids.insert(fact.id)
                || (packet.local_port != Some(capture.udp_port)
                    && packet.remote_port != Some(capture.udp_port))
            {
                return None;
            }
        }
        validate_offload_groups(&window.facts).ok()?;
        Some(window)
    }
}
