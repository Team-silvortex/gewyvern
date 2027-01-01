//! Compact views of already diagnosed reports, never a second reading of the input.
use super::{MachineError, READERS, input};
use gewyvern::evidence::dns;
use gewyvern_evidence::review::{Coverage, Review, Udp};
use std::io::{self, Read};

pub(super) fn stdio(rest: &[String]) -> Result<i32, MachineError> {
    const LIMIT: u64 = 16 * 1024;
    let invalid = || {
        input(
            "evidence_review_options_invalid",
            "invalid evidence review request",
        )
    };
    if !rest.is_empty() {
        return Err(invalid());
    }
    let mut request = String::new();
    let size = io::stdin()
        .lock()
        .take(LIMIT + 1)
        .read_to_string(&mut request)
        .map_err(|_| invalid())?;
    if size > LIMIT as usize {
        return Err(invalid());
    }
    let mut args: Vec<String> = serde_json::from_str(&request).map_err(|_| invalid())?;
    let protocol = args.first().ok_or_else(invalid)?;
    let reader = READERS
        .iter()
        .find(|r| r.name == protocol)
        .ok_or_else(invalid)?;
    if args
        .iter()
        .any(|a| matches!(a.as_str(), "-h" | "--help" | "--json" | "--review-json"))
    {
        return Err(invalid());
    }
    args.push("--review-json".into());
    (reader.run)(&args[1..])
}

pub(super) fn dns(report: &dns::Report) -> Review {
    let context = report.client_context.as_ref();
    let udp = report.udp.as_ref().map(|u| Udp {
        matched_pairs: u.matched_pairs as u64,
        query_only: u.gaps.query_only as u64,
        response_only: u.gaps.response_only as u64,
        ambiguous_id: u.gaps.ambiguous_id as u64,
        question_mismatch: u.gaps.question_mismatch as u64,
        incomplete: u.capture.incomplete,
        same_metadata: report.status_check.as_ref().map(|s| s.same_metadata),
        client_timeouts: context.and_then(|c| c.client_timeouts),
        client_retransmissions: context.and_then(|c| c.client_retransmissions),
    });
    Review::new(
        "dns",
        report.assessment,
        report.completion_check.as_ref(),
        Coverage::Dns {
            udp,
            tcp_candidates: report.tcp.as_ref().map(|t| t.candidate_pairs as u64),
            tcp_incomplete: report.tcp.as_ref().map(|t| t.incomplete),
        },
    )
}

// Capture state belongs to the transport. Gaps and the population eligible
// for --client-completed belong to the outer report.
macro_rules! project {
    ($protocol:ident, $r:ident) => {{
        let (incomplete, comparable) = review::project!(@source $protocol, $r);
        Review::new(
            stringify!($protocol),
            $r.assessment,
            $r.completion_check.as_ref(),
            gewyvern_evidence::review::Coverage::Connections {
                connections: $r.connections as u64,
                gap_connections: $r.gap_connection_indexes.len() as u64,
                incomplete,
                comparable,
            },
        )
    }};
    (@source http, $r:ident) => { (Some($r.incomplete), $r.timing_summary.is_some()) };
    (@source redis, $r:ident) => { (Some($r.incomplete), $r.timing_summary.is_some()) };
    (@source grpc, $r:ident) => { ($r.transport.incomplete, $r.exchange_summary.is_some()) };
    (@source otlp, $r:ident) => {{
        use gewyvern::evidence::otlp::Transport;
        let incomplete = match &$r.transport {
            Transport::Http(h) => Some(h.incomplete),
            Transport::Http2(h) => h.incomplete,
            Transport::Grpc(g) => g.transport.incomplete,
        };
        (incomplete, $r.exchange_summary.is_some())
    }};
    // Both captured DATA turns and ordered submission traces support counts.
    (@source smtp, $r:ident) => { ($r.incomplete, true) };
    (@source $protocol:ident, $r:ident) => { ($r.incomplete, $r.exchange_summary.is_some()) };
}
pub(super) use project;
