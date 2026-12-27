//! Client-side DNS observations, reconstructed from saved inputs only.
//! A matching observation is neither proof of resolution nor a transport retry.
mod policy;
mod receipt;
mod tcp;
mod udp;

pub use gewyvern_evidence::Assessment;
pub use policy::{GapReason, Gaps, Messages};
pub use receipt::{CaptureView, StatusCheck};
use serde::Serialize;
use std::collections::BTreeMap;
pub use tcp::Tcp;
pub use udp::{Packet, Udp, UdpWindow};

pub const MAX_UDP_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_TCP_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_STATUS_BYTES: u64 = 64 * 1024;
const MAX_EXAMPLES: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    NoInput,
    InvalidUdp,
    InvalidTcp,
    InvalidStatus,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u8,
    pub kind: &'static str,
    pub assessment: Assessment,
    pub tcp_retry: &'static str,
    pub udp: Option<Udp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_check: Option<StatusCheck>,
    pub tcp: Option<Tcp>,
}

/// Status alone never supplies DNS evidence. UDP and TCP have independent scopes.
pub fn read(
    udp: Option<UdpWindow<impl ExactSizeIterator<Item = Option<Packet>>>>,
    tcp: Option<&str>,
    status: Option<&str>,
) -> Result<Report, InputError> {
    if status.is_some() && udp.is_none() {
        return Err(InputError::InvalidStatus);
    }
    if udp.is_none() && tcp.is_none() {
        return Err(InputError::NoInput);
    }
    let udp = udp
        .map(|s| udp::read(s).ok_or(InputError::InvalidUdp))
        .transpose()?;
    let tcp = tcp
        .map(|s| tcp::read(s).ok_or(InputError::InvalidTcp))
        .transpose()?;
    let status_check = match (&udp, status) {
        (Some(u), Some(s)) if s.len() as u64 <= MAX_STATUS_BYTES => {
            Some(StatusCheck::compare(&u.capture, s).ok_or(InputError::InvalidStatus)?)
        }
        (_, Some(_)) => return Err(InputError::InvalidStatus),
        (_, None) => None,
    };
    let gaps = udp.as_ref().is_some_and(Udp::has_gaps)
        || tcp.as_ref().is_some_and(Tcp::has_gaps)
        || status_check
            .as_ref()
            .is_some_and(|check| !check.same_metadata);
    let observed = udp.as_ref().is_some_and(|u| u.matched_pairs != 0)
        || tcp.as_ref().is_some_and(|t| t.candidate_pairs != 0);
    Ok(Report {
        schema_version: 1,
        kind: "dns_evidence",
        assessment: Assessment::from_coverage(observed, gaps),
        tcp_retry: "not_established",
        udp,
        status_check,
        tcp,
    })
}

impl Messages {
    fn observe(&mut self, response: bool, tc: bool, rcode: u8) {
        self.apply(policy::compiled().message(response, tc));
        if response {
            *self.header_rcode_counts.entry(rcode).or_default() += 1;
        }
    }
}

// Count scoped IDs across the window, not individual messages.
impl Gaps {
    fn any(&self) -> bool {
        self.query_only + self.response_only + self.ambiguous_id + self.question_mismatch != 0
    }

    fn classify<'a, T>(&mut self, group: &'a Group<T>) -> Result<(&'a T, &'a T), GapReason> {
        let p = policy::compiled();
        let state = p
            .finish(
                group.query.is_some(),
                group.response.is_some(),
                group.repeated.is_some(),
            )
            .next
            .unwrap_or_default();
        if let Some(reason) = self.apply(p.summary(state, None)).reason {
            return Err(reason);
        }
        group
            .query
            .as_ref()
            .zip(group.response.as_ref())
            .ok_or(GapReason::AmbiguousId)
    }
}

/// UDP locations are decimal fact IDs. TCP locations are zero-based frame
/// indexes within the corresponding direction of one connection.
#[derive(Debug, Serialize)]
pub struct GapExample<L> {
    pub reason: GapReason,
    pub message_id: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_index: Option<usize>,
    pub query: Option<L>,
    pub response: Option<L>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeated_query: Option<L>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeated_response: Option<L>,
}

// Keep the first observation per direction and the first conflict. Repetition
// invalidates the candidate even when it arrives after an apparent match.
struct Group<T> {
    query: Option<T>,
    response: Option<T>,
    repeated: Option<(bool, T)>,
}

impl<T> Default for Group<T> {
    fn default() -> Self {
        Self {
            query: None,
            response: None,
            repeated: None,
        }
    }
}

impl<T> Group<T> {
    fn add(&mut self, response: bool, message: T) {
        let slot = if response {
            &mut self.response
        } else {
            &mut self.query
        };
        if slot.is_none() {
            *slot = Some(message);
        } else if self.repeated.is_none() {
            self.repeated = Some((response, message));
        }
    }

    fn explain<L>(
        &self,
        examples: &mut Vec<GapExample<L>>,
        reason: GapReason,
        message_id: u16,
        connection_index: Option<usize>,
        locate: impl Fn(&T) -> L,
    ) {
        if examples.len() == MAX_EXAMPLES {
            return;
        }
        let (repeated_query, repeated_response) = match &self.repeated {
            Some((false, value)) => (Some(locate(value)), None),
            Some((true, value)) => (None, Some(locate(value))),
            None => (None, None),
        };
        examples.push(GapExample {
            reason,
            message_id,
            connection_index,
            query: self.query.as_ref().map(&locate),
            response: self.response.as_ref().map(&locate),
            repeated_query,
            repeated_response,
        });
    }
}

#[derive(Debug, Serialize)]
pub struct Pair {
    pub message_id: u16,
    pub question_type: u16,
    pub question_class: u16,
    pub header_rcode: u8,
    pub tc: bool,
}

#[cfg(test)]
#[path = "../machine/tests.rs"]
mod oracle;
