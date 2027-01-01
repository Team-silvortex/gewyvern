//! Project the product's validated UDP capture window into the DNS reader.
//! The policy package owns pairing, never ledger decoding or offload validation.
use crate::export::capture_window::Window;
use crate::ledger::{FactKind, PacketDir, system_time_to_millis};
use gewyvern_evidence_dns::{self as host, Packet, UdpWindow};
pub use host::{
    Assessment, ClientContext, CompletionCheck, CompletionRelation, DirectionGap, GapExample,
    GapReason, Gaps, InputError, MAX_STATUS_BYTES, MAX_TCP_BYTES, MAX_UDP_BYTES, Messages, Pair,
    Report, Tcp, Udp,
};

fn project(text: &str) -> Option<UdpWindow<impl ExactSizeIterator<Item = Option<Packet>>>> {
    if text.len() as u64 > MAX_UDP_BYTES {
        return None;
    }
    let window = Window::decode(text)?;
    Some(UdpWindow {
        capture: window.capture,
        rejected: window.rejected_facts.len(),
        degraded: window.debug_summary.degraded,
        facts: window.facts.into_iter().map(|fact| {
            let FactKind::PacketMeta(p) = fact.kind else {
                return None;
            };
            Some(Packet {
                id: fact.id.0,
                timestamp: system_time_to_millis(fact.ts),
                session: fact.session.0,
                netns: p.netns,
                cookie: p.sk_cookie,
                family: p.l3_proto,
                local_port: p.local_port,
                remote_port: p.remote_port,
                ingress: p.dir == PacketDir::Ingress,
                from_aggregate: p.udp_offload.is_some(),
                prefix: p.payload_prefix2,
                bytes: p.payload_bytes,
            })
        }),
    })
}

/// Read the product UDP export and/or the capture-dns-tcp report. Scope and
/// timing are independent: never join two transports on message ID.
pub fn diagnose(udp: Option<&str>, tcp: Option<&str>) -> Result<Report, InputError> {
    diagnose_with_status(udp, tcp, None)
}

/// Compare one UDP export with a client count from the same window.
/// For multiple inputs or client context, use `Report::with_udp_client_counts`.
pub fn diagnose_with_client_completed(
    text: &str,
    client_completed: u64,
) -> Result<Report, InputError> {
    diagnose(Some(text), None)?
        .with_udp_client_counts(Some(client_completed), ClientContext::default())
}

/// Optionally check the separately saved UDP status. Never replace export
/// metadata with a newer snapshot or use a status alone as evidence of DNS.
pub fn diagnose_with_status(
    udp: Option<&str>,
    tcp: Option<&str>,
    status: Option<&str>,
) -> Result<Report, InputError> {
    let udp = udp
        .map(|s| project(s).ok_or(InputError::InvalidUdp))
        .transpose()?;
    host::read(udp, tcp, status)
}
