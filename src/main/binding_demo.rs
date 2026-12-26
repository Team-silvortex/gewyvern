use gewyvern::export::ExportBundle;
use gewyvern::ledger::{
    CpuId, FactEnvelope, FactId, FactKind, PacketDir, PacketMetaFact, QuicFrameType,
    QuicPacketType, SessionId, SockLineageFact, TcpStateFact,
};
use gewyvern::machine_error::{ErrorCategory, MachineError};
use gewyvern::runtime::{RuntimeSession, SessionConfig};
use gewyvern::template::TemplateBinding;
use std::time::{Duration, SystemTime};

use crate::{UiLocale, route_fact};

#[path = "binding_demo/hy2.rs"]
mod hy2;
#[path = "binding_demo/udp_transactions.rs"]
mod udp_transactions;

fn has_fragment(fragments: &[String], id: &str) -> bool {
    fragments.iter().any(|fragment| fragment == id)
}

pub(crate) fn try_run_binding_demo(binding: TemplateBinding) -> Result<ExportBundle, MachineError> {
    binding_demo_session(binding).map(RuntimeSession::into_export_bundle)
}

pub(crate) fn binding_demo_session(
    binding: TemplateBinding,
) -> Result<RuntimeSession, MachineError> {
    let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_710_000_000);
    let fragments = &binding.template.fragment_set;
    let operation =
        binding
            .template
            .program_model
            .as_ref()
            .and_then(|model| match &model.operation {
                gewyvern::flow::ProgramOperation::Custom(id) => Some(id.as_str()),
                _ => None,
            });
    let tcp_demo_dport = match operation {
        Some("postgres_connect") => 5432,
        Some("redis_connect") => 6379,
        Some("mysql_connect") => 3306,
        _ => 443,
    };
    let tcp = has_fragment(fragments, "tcp_state_fragment");
    let udp = has_fragment(fragments, "udp_packet_meta_fragment");
    let lineage = has_fragment(fragments, "sock_lineage_fragment");
    let facts = if udp && let Some(samples) = operation.and_then(udp_transactions::samples) {
        udp_transactions::facts(base, samples)?
    } else if tcp && has_fragment(fragments, "tcp_packet_meta_fragment") {
        match operation {
            Some("http_server_response") if lineage => {
                include!("binding_demo/http_server_response.rs")
            }
            Some("http_request") if lineage => include!("binding_demo/http_request.rs"),
            Some("tls_client") if lineage => include!("binding_demo/tls_client.rs"),
            _ => gewyvern::demo::tcp_packet_facts(base, tcp_demo_dport),
        }
    } else if tcp && lineage {
        include!("binding_demo/tcp_sock_lineage.rs")
    } else if udp && lineage {
        match operation {
            Some("http3_server_response") => include!("binding_demo/udp_http3_server_response.rs"),
            Some("http3_request") => include!("binding_demo/udp_http3_request.rs"),
            Some(op @ ("hy2_auth" | "hy2_tcp_relay" | "hy2_udp_relay")) => hy2::demo(base, op),
            Some("socks5_session") => include!("binding_demo/udp_socks5_session.rs"),
            Some("http_connect_tunnel") => include!("binding_demo/udp_http_connect_tunnel.rs"),
            Some("dns_lookup") => include!("binding_demo/udp_dns_lookup.rs"),
            _ => include!("binding_demo/udp_sock_default.rs"),
        }
    } else if udp {
        include!("binding_demo/udp_default.rs")
    } else {
        return Err(MachineError::new(
            "demo_fragment_combination_unsupported",
            ErrorCategory::Input,
            UiLocale::detect().msg("unsupported_fragment_combo"),
            false,
            2,
        ));
    };

    let config = SessionConfig::for_binding(binding).map_err(MachineError::from)?;
    let mut session = RuntimeSession::start(config).map_err(MachineError::from)?;
    let window_end = facts
        .iter()
        .map(|fact| fact.ts)
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH);

    for fact in facts {
        session.ingest(fact);
    }
    session.freeze(window_end);

    Ok(session)
}

#[cfg(test)]
pub(crate) fn run_binding_demo(binding: TemplateBinding) -> ExportBundle {
    try_run_binding_demo(binding).expect("test binding demo must be valid")
}
