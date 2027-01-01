//! Client-side DNS observations, reconstructed from saved inputs only.
//! A matching observation is neither proof of resolution nor a transport retry.
mod policy;
mod receipt;
mod tcp;
mod udp;

pub use gewyvern_evidence::{Assessment, CompletionCheck, CompletionRelation};
pub use policy::{GapReason, Gaps, Messages};
pub use receipt::{CaptureView, StatusCheck};
use serde::Serialize;
use std::collections::BTreeMap;
pub use tcp::{DirectionGap, Tcp};
pub use udp::{Packet, Udp, UdpWindow};

pub const MAX_UDP_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_TCP_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_STATUS_BYTES: u64 = 64 * 1024;
const MAX_EXAMPLES: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub enum InputError {
    NoInput,
    UdpRequired,
    InvalidUdp,
    InvalidTcp,
    InvalidStatus,
}

/// Counts from the client, not estimates from repeated IDs or missing replies.
/// Missing values are distinct from an explicit zero.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct ClientContext {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_retransmissions: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_timeouts: Option<u64>,
}

impl ClientContext {
    pub fn is_empty(&self) -> bool {
        self.client_retransmissions.is_none() && self.client_timeouts.is_none()
    }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_check: Option<CompletionCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_context: Option<ClientContext>,
}

impl Report {
    /// TCP supplies candidates only. A truncated or negative UDP reply is
    /// still a completed UDP exchange, not a completed resolution.
    /// Rechecking this window updates only supplied counts, including zero.
    pub fn with_udp_client_counts(
        mut self,
        completed: Option<u64>,
        context: ClientContext,
    ) -> Result<Self, InputError> {
        if completed.is_none() && context.is_empty() {
            return Ok(self);
        }
        let udp = self.udp.as_ref().ok_or(InputError::UdpRequired)?;
        if let Some(n) = completed {
            CompletionCheck::replace(
                &mut self.completion_check,
                n,
                udp.matched_pairs as u64,
                &mut self.assessment,
            );
        }
        if !context.is_empty() {
            let prior = self
                .client_context
                .get_or_insert_with(ClientContext::default);
            prior.client_retransmissions = context
                .client_retransmissions
                .or(prior.client_retransmissions);
            prior.client_timeouts = context.client_timeouts.or(prior.client_timeouts);
        }
        Ok(self)
    }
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
        completion_check: None,
        client_context: None,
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

    fn classify<'a, T, P>(&mut self, group: &'a Group<T, P>) -> Result<(&'a T, &'a T), GapReason> {
        let p = policy::compiled();
        let state = p
            .finish(
                group.query.is_some(),
                group.response.is_some(),
                group.repeated_query.is_some() || group.repeated_response.is_some(),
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

impl<L> GapExample<L> {
    fn category(&self) -> (GapReason, bool, bool) {
        (
            self.reason,
            self.repeated_query.is_some(),
            self.repeated_response.is_some(),
        )
    }
}

// Keep only a position for each direction's first conflict. Repetition
// invalidates the candidate even when it arrives after an apparent match.
struct Group<T, P> {
    query: Option<T>,
    response: Option<T>,
    repeated_query: Option<P>,
    repeated_response: Option<P>,
}

impl<T, P> Default for Group<T, P> {
    fn default() -> Self {
        Self {
            query: None,
            response: None,
            repeated_query: None,
            repeated_response: None,
        }
    }
}

impl<T, P: Copy> Group<T, P> {
    fn add(&mut self, response: bool, message: T, position: P) {
        let (slot, repeat) = if response {
            (&mut self.response, &mut self.repeated_response)
        } else {
            (&mut self.query, &mut self.repeated_query)
        };
        if slot.is_none() {
            *slot = Some(message);
        } else {
            repeat.get_or_insert(position);
        }
    }

    fn explain<L>(
        &self,
        examples: &mut Vec<GapExample<L>>,
        reason: GapReason,
        message_id: u16,
        connection_index: Option<usize>,
        locate: impl Fn(&T) -> P,
        label: impl Fn(P) -> L,
    ) {
        if examples.len() == MAX_EXAMPLES {
            // Keep the earliest representative of every kind. A long run of
            // unanswered IDs must not hide a later repeat or orphan response.
            let category = (
                reason,
                self.repeated_query.is_some(),
                self.repeated_response.is_some(),
            );
            if examples.iter().any(|g| g.category() == category) {
                return;
            }
            let Some(i) = (1..examples.len()).rfind(|&i| {
                examples[..i]
                    .iter()
                    .any(|e| e.category() == examples[i].category())
            }) else {
                return;
            };
            examples.remove(i);
        }
        examples.push(GapExample {
            reason,
            message_id,
            connection_index,
            query: self.query.as_ref().map(&locate).map(&label),
            response: self.response.as_ref().map(&locate).map(&label),
            repeated_query: self.repeated_query.map(&label),
            repeated_response: self.repeated_response.map(&label),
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
