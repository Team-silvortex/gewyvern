use super::{ExportError, JsonValue};
use crate::flow::{FlowSnapshot, ProgramFlow, ProgramOperation};
use crate::ledger::{FactEnvelope, FactId};
use crate::protocol_profiles::{
    ProtocolSummary, ProtocolSurfaceSummary, protocol_summaries, protocol_surface_from_summaries,
};
use gewylang_ir::{TimingCollector, TimingReport};
use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

mod dhcpv6;
mod exchange;
mod rpc;
mod socks5;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProtocolIr {
    pub operation: String,
    pub protocol: String,
    pub entry: String,
    pub default_entry: String,
    pub selected_is_default: bool,
    pub sibling_entries: Vec<String>,
    pub cluster_key: Option<String>,
    pub cluster_label: Option<String>,
    pub shelf_key: Option<String>,
    pub shelf_label: Option<String>,
    pub semantics_category: Option<String>,
    pub operator_focus: Option<String>,
    pub typical_signal: Option<String>,
}

pub(crate) fn infer_protocol_ir(
    model: &crate::program::ProgramModel,
    program_flows: &mut [ProgramFlow],
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
    summaries: Option<&[ProtocolSummary]>,
    end: Option<SystemTime>,
) -> (Vec<ProtocolIr>, Option<TimingReport>) {
    // Stage annotations and operation qualification must use the same retained window.
    dhcpv6::mark_uncertain_renew_replies(program_flows, facts);
    let Ok(plan) = model.resolve_completion() else {
        return (Vec::new(), None);
    };
    let (operations, timing) = if let Some(branch) = plan.branch {
        let machine = gewylang_ir::BranchMachine::new(branch);
        let mut timer = model
            .timeout_ms
            .and_then(|ms| gewylang_ir::BranchTimingCollector::new(branch, ms, end));
        for flow in program_flows.iter_mut() {
            let mut batch = exchange::branch_outcomes(
                flow,
                facts,
                branch,
                &machine,
                &plan.fields,
                timer.as_mut(),
            );
            if branch.partition().is_empty() {
                flow.outcome = batch.outcomes.pop();
            } else {
                flow.partitions = Some(batch);
            }
        }
        (
            protocol_operations(&plan, program_flows, transports, facts, None),
            timer.map(gewylang_ir::BranchTimingCollector::finish),
        )
    } else {
        let mut timer = model.timeout_ms.and_then(|ms| plan.timing(ms, end));
        let operations =
            protocol_operations(&plan, program_flows, transports, facts, timer.as_mut());
        (operations, timer.map(TimingCollector::finish))
    };
    let results = match summaries {
        _ if operations.is_empty() => Vec::new(),
        Some(snapshot) => infer_operations(operations, snapshot),
        None => infer_operations(operations, &protocol_summaries()),
    };
    (results, timing)
}

fn lookup(facts: &[FactEnvelope], id: FactId) -> Option<&FactEnvelope> {
    let i = facts.partition_point(|f| f.id < id);
    let fact = facts.get(i)?;
    (fact.id == id && facts.get(i + 1).is_none_or(|next| next.id != id)).then_some(fact)
}

fn protocol_operations<'a>(
    plan: &crate::program::CompletionPlan<'_>,
    program_flows: &'a [ProgramFlow],
    transports: &[FlowSnapshot],
    facts: &[FactEnvelope],
    mut timing: Option<&mut TimingCollector>,
) -> BTreeSet<&'a str> {
    program_flows
        .iter()
        .filter(|flow| plan.branch.is_none() || !flow.branch_outcomes().is_empty())
        .filter_map(|flow| {
            let operation = operation_id(&flow.operation)?;
            (protocol_flow_has_required_phases(plan, flow, operation, facts, timing.as_deref_mut())
                && exchange::qualified(
                    operation,
                    flow,
                    transports,
                    facts,
                    plan.udp.as_ref(),
                    timing.as_deref_mut().filter(|_| plan.sequence.is_none()),
                )
                && socks5::qualified(operation, flow, facts)
                && rpc::qualified(operation, flow, transports, facts)
                && dhcpv6::Exchange::for_operation(operation)
                    .is_none_or(|exchange| exchange.observed(flow, transports, facts)))
            .then_some(operation)
        })
        .collect()
}

fn infer_operations(
    mut operations: BTreeSet<&str>,
    summaries: &[ProtocolSummary],
) -> Vec<ProtocolIr> {
    if operations.is_empty() {
        return Vec::new();
    }

    let mut inferred = Vec::new();
    'protocols: for summary in summaries {
        for entry in &summary.entries {
            let matched = take_matching_operation(
                &mut operations,
                summary.protocol.as_str(),
                entry.mode.as_str(),
            );
            let Some(operation) = matched else { continue };
            if let Some(surface) = protocol_surface_from_summaries(
                summaries,
                summary.protocol.as_str(),
                entry.mode.as_str(),
            ) {
                inferred.push(protocol_ir_from_surface(operation, surface));
            }
            if operations.is_empty() {
                break 'protocols;
            }
        }
    }
    inferred.sort_by(|left, right| left.operation.cmp(&right.operation));
    inferred
}

fn protocol_flow_has_required_phases(
    plan: &crate::program::CompletionPlan<'_>,
    flow: &ProgramFlow,
    operation: &str,
    facts: &[FactEnvelope],
    timing: Option<&mut TimingCollector>,
) -> bool {
    use gewylang_contract::SequenceScope;
    let observed = || {
        flow.stages
            .iter()
            .filter_map(|stage| stage.phase.as_deref())
    };
    if let Some((scope, phases)) = plan.sequence {
        let complete = match scope {
            SequenceScope::Flow => match timing {
                None => gewylang_ir::ordered_phases(observed(), phases),
                Some(timer) => timer.ordered(
                    phases,
                    flow.stages.iter().filter_map(|stage| {
                        Some((
                            stage.phase.as_deref()?,
                            lookup(facts, stage.at).map(|f| f.ts),
                        ))
                    }),
                ),
            },
            SequenceScope::Socket => exchange::socket_ordered(flow, facts, phases, timing),
        };
        if !complete {
            return false;
        }
        // For IMAP the compiled socket sequence already validates the typed
        // messages; the old phase spellings apply only to undeclared programs.
        if matches!(operation, "imap_auth" | "imap_auth_denied" | "imap_select") {
            return true;
        }
    }
    let Some(required_phases) = required_protocol_ir_phases(operation) else {
        return true;
    };
    match required_phases {
        RequiredProtocolPhases::All(phases) => {
            phases.iter().all(|phase| flow_has_phase(flow, phase))
        }
        RequiredProtocolPhases::Any(phases) => {
            phases.iter().any(|phase| flow_has_phase(flow, phase))
        }
        RequiredProtocolPhases::SocketOrdered(phases) => {
            exchange::socket_ordered(flow, facts, phases, None)
        }
        RequiredProtocolPhases::Ordered(phases) => gewylang_ir::ordered_phases(observed(), phases),
    }
}

enum RequiredProtocolPhases {
    All(&'static [&'static str]),
    Any(&'static [&'static str]),
    Ordered(&'static [&'static str]),
    SocketOrdered(&'static [&'static str]),
}

fn flow_has_phase(flow: &ProgramFlow, phase: &str) -> bool {
    flow.stages
        .iter()
        .any(|stage| stage.phase.as_deref() == Some(phase))
}

fn required_protocol_ir_phases(operation: &str) -> Option<RequiredProtocolPhases> {
    if let Some(phases) = crate::protocol_profiles::alternative_phases(operation) {
        return Some(RequiredProtocolPhases::Any(phases));
    }
    match operation {
        "cassandra_startup" => Some(RequiredProtocolPhases::All(&["send_startup"])),
        "cassandra_authenticate" => Some(RequiredProtocolPhases::All(&["receive_authenticate"])),
        "cassandra_query" => Some(RequiredProtocolPhases::All(&["send_query"])),
        "cassandra_result" => Some(RequiredProtocolPhases::All(&["receive_result"])),
        "cassandra_error" => Some(RequiredProtocolPhases::All(&["receive_error"])),
        "dhcp_discover" => Some(RequiredProtocolPhases::All(&["receive_offer"])),
        "dhcp_nak" => Some(RequiredProtocolPhases::All(&["receive_nak"])),
        "dhcp_request" => Some(RequiredProtocolPhases::All(&["receive_ack"])),
        "etcd_range" => Some(RequiredProtocolPhases::All(&["send_range"])),
        "etcd_put" => Some(RequiredProtocolPhases::All(&["send_put"])),
        "etcd_lease" => Some(RequiredProtocolPhases::All(&["send_lease"])),
        "etcd_watch" => Some(RequiredProtocolPhases::All(&["open_watch"])),
        "graphql_mutation" => Some(RequiredProtocolPhases::All(&["send_mutation"])),
        "graphql_subscription" => Some(RequiredProtocolPhases::All(&["send_subscription"])),
        "prometheus_scrape" => Some(RequiredProtocolPhases::All(&["send_scrape"])),
        "prometheus_remote_write" => Some(RequiredProtocolPhases::All(&["send_remote_write"])),
        "prometheus_rule_eval" => Some(RequiredProtocolPhases::All(&["read_rules"])),
        "prometheus_alertmanager" => Some(RequiredProtocolPhases::All(&["send_alerts"])),
        "loki_labels" => Some(RequiredProtocolPhases::All(&["send_metadata_query"])),
        "loki_tail" => Some(RequiredProtocolPhases::All(&["request_tail"])),
        "loki_push" => Some(RequiredProtocolPhases::All(&["send_push_request"])),
        "jaeger_query" => Some(RequiredProtocolPhases::All(&["send_trace_query"])),
        "jaeger_dependencies" => Some(RequiredProtocolPhases::All(&["read_dependencies"])),
        "jaeger_sampling" => Some(RequiredProtocolPhases::All(&["read_sampling_strategy"])),
        "jaeger_collector" => Some(RequiredProtocolPhases::All(&["send_collector_request"])),
        "jaeger_agent_thrift" => Some(RequiredProtocolPhases::All(&["send_agent_packet"])),
        "consul_catalog" => Some(RequiredProtocolPhases::All(&["send_catalog_query"])),
        "consul_service" => Some(RequiredProtocolPhases::All(&["send_service_query"])),
        "consul_health" => Some(RequiredProtocolPhases::All(&["send_health_query"])),
        "consul_session" => Some(RequiredProtocolPhases::All(&["send_session_mutation"])),
        "elasticsearch_health" => Some(RequiredProtocolPhases::All(&["send_health"])),
        "elasticsearch_bulk" => Some(RequiredProtocolPhases::All(&["send_bulk"])),
        "dns_tcp_query" => Some(RequiredProtocolPhases::All(&["receive_response"])),
        "dhcpv6_release" => Some(RequiredProtocolPhases::All(&["send_release"])),
        "dhcpv6_rebind" => Some(RequiredProtocolPhases::Ordered(&[
            "send_rebind",
            "receive_reply",
        ])),
        "dhcpv6_renew" => Some(RequiredProtocolPhases::Ordered(&[
            "send_renew",
            "receive_reply",
        ])),
        "dhcpv6_request" => Some(RequiredProtocolPhases::Ordered(&[
            "send_request",
            "receive_reply",
        ])),
        "dhcpv6_solicit" => Some(RequiredProtocolPhases::All(&[
            "send_solicit",
            "receive_advertise",
        ])),
        "ftp_denied" => Some(RequiredProtocolPhases::All(&["receive_auth_denied"])),
        "grpc_call" | "grpc_stream" => Some(RequiredProtocolPhases::Ordered(&[
            "send_headers",
            "send_message",
            "receive_message",
        ])),
        "grpc_status" => Some(RequiredProtocolPhases::Ordered(&[
            "send_headers",
            "receive_status",
        ])),
        "http_connect_denied" => Some(RequiredProtocolPhases::All(&["receive_connect_denied"])),
        "arp_request" => Some(RequiredProtocolPhases::All(&["send_who_has"])),
        "arp_reply" => Some(RequiredProtocolPhases::All(&["receive_is_at"])),
        "ndp_solicit" => Some(RequiredProtocolPhases::All(&["send_neighbor_solicitation"])),
        "ndp_advertise" => Some(RequiredProtocolPhases::All(&[
            "receive_neighbor_advertisement",
        ])),
        "icmp_echo" | "icmpv6_echo" => Some(RequiredProtocolPhases::Ordered(&[
            "send_echo_request",
            "receive_echo_reply",
        ])),
        "icmp_unreachable" => Some(RequiredProtocolPhases::All(&["receive_unreachable"])),
        "icmpv6_unreachable" => Some(RequiredProtocolPhases::All(&["receive_unreachable"])),
        "imap_auth" => Some(RequiredProtocolPhases::SocketOrdered(&[
            "receive_banner",
            "send_auth_request",
            "receive_auth_ok",
        ])),
        "imap_auth_denied" => Some(RequiredProtocolPhases::SocketOrdered(&[
            "receive_banner",
            "send_auth_request",
            "receive_auth_denied",
        ])),
        "imap_select" => Some(RequiredProtocolPhases::SocketOrdered(&[
            "receive_banner",
            "send_auth_request",
            "receive_auth_ok",
            "send_select",
            "receive_mailbox_selected",
        ])),
        "amqp_connection_start" => Some(RequiredProtocolPhases::Ordered(&[
            "send_protocol_header",
            "receive_start",
            "send_start_ok",
        ])),
        "amqp_auth_denied" => Some(RequiredProtocolPhases::Ordered(&[
            "send_protocol_header",
            "receive_start",
            "send_start_ok",
            "receive_connection_close",
        ])),
        "amqp_basic_publish" => Some(RequiredProtocolPhases::Ordered(&[
            "send_publish",
            "receive_ack",
        ])),
        "amqp_basic_consume" => Some(RequiredProtocolPhases::Ordered(&[
            "send_consume",
            "receive_deliver",
        ])),
        "amqp_publish_session" => Some(RequiredProtocolPhases::Ordered(&[
            "send_protocol_header",
            "receive_start",
            "send_start_ok",
            "send_publish",
            "receive_ack",
        ])),
        "kafka_api_versions" => Some(RequiredProtocolPhases::All(&["send_api_versions_request"])),
        "kafka_metadata" => Some(RequiredProtocolPhases::All(&["send_metadata_request"])),
        "kafka_produce" => Some(RequiredProtocolPhases::All(&["send_produce_request"])),
        "kafka_fetch" => Some(RequiredProtocolPhases::All(&["send_fetch_request"])),
        "ldap_bind_denied" => Some(RequiredProtocolPhases::All(&["receive_bind_denied"])),
        "ldap_modify_denied" => Some(RequiredProtocolPhases::All(&["receive_modify_denied"])),
        "llmnr_error" => Some(RequiredProtocolPhases::Any(&[
            "receive_formerr",
            "receive_servfail",
            "receive_nxdomain",
        ])),
        "llmnr_query" => Some(RequiredProtocolPhases::All(&["send_query"])),
        "mdns_query" => Some(RequiredProtocolPhases::All(&["send_query"])),
        "mdns_response" => Some(RequiredProtocolPhases::All(&["receive_answer"])),
        "mdns_probe" => Some(RequiredProtocolPhases::All(&["send_probe"])),
        "llmnr_response" => Some(RequiredProtocolPhases::All(&["receive_response"])),
        "nbns_negative" => Some(RequiredProtocolPhases::Any(&[
            "receive_name_error",
            "receive_refused",
        ])),
        "nbns_query" => Some(RequiredProtocolPhases::All(&["send_query"])),
        "nbns_response" => Some(RequiredProtocolPhases::All(&["receive_response"])),
        "ipsec_esp" => Some(RequiredProtocolPhases::Any(&[
            "send_esp_packet",
            "receive_esp_packet",
        ])),
        "ipsec_ah" => Some(RequiredProtocolPhases::Any(&[
            "send_ah_packet",
            "receive_ah_packet",
        ])),
        "wireguard_transport" => Some(RequiredProtocolPhases::Any(&[
            "send_transport_data",
            "receive_transport_data",
        ])),
        "gtpu_echo" => Some(RequiredProtocolPhases::Ordered(&[
            "send_echo_request",
            "receive_echo_response",
        ])),
        "l2tp_control" | "pptp_control" => Some(RequiredProtocolPhases::Any(&[
            "send_control_message",
            "receive_control_message",
        ])),
        "l2tp_session" => Some(RequiredProtocolPhases::Any(&[
            "send_session_packet",
            "receive_session_packet",
        ])),
        "pptp_data" => Some(RequiredProtocolPhases::Any(&[
            "send_gre_data",
            "receive_gre_data",
        ])),
        "gre_encap" => Some(RequiredProtocolPhases::Any(&[
            "send_encapsulated_packet",
            "receive_encapsulated_packet",
        ])),
        "gre_keepalive" => Some(RequiredProtocolPhases::Any(&[
            "send_keepalive",
            "receive_keepalive",
        ])),
        "vxlan_encap" | "geneve_encap" => Some(RequiredProtocolPhases::Any(&[
            "send_overlay_packet",
            "receive_overlay_packet",
        ])),
        "vxlan_vni" => Some(RequiredProtocolPhases::Any(&[
            "send_vni_marked_packet",
            "receive_vni_marked_packet",
        ])),
        "geneve_options" => Some(RequiredProtocolPhases::Any(&[
            "send_optioned_packet",
            "receive_optioned_packet",
        ])),
        "bgp_open" => Some(RequiredProtocolPhases::Any(&["send_open", "receive_open"])),
        "bgp_keepalive" => Some(RequiredProtocolPhases::Any(&[
            "send_keepalive",
            "receive_keepalive",
        ])),
        "ospf_hello" => Some(RequiredProtocolPhases::Any(&[
            "send_hello",
            "receive_hello",
        ])),
        "ospf_dbdesc" => Some(RequiredProtocolPhases::Any(&[
            "send_dbdesc",
            "receive_dbdesc",
        ])),
        "rip_request" => Some(RequiredProtocolPhases::All(&["send_request"])),
        "rip_response" => Some(RequiredProtocolPhases::All(&["receive_response"])),
        "rip_unreachable" => Some(RequiredProtocolPhases::All(&["receive_metric16"])),
        "mongodb_command" => Some(RequiredProtocolPhases::All(&["send_op_msg"])),
        "mongodb_legacy_query" => Some(RequiredProtocolPhases::All(&["send_op_query"])),
        "mongodb_reply" => Some(RequiredProtocolPhases::Any(&[
            "receive_op_msg",
            "receive_op_reply",
        ])),
        "mongodb_query_failure" => Some(RequiredProtocolPhases::All(&["receive_query_failure"])),
        "mssql_prelogin" => Some(RequiredProtocolPhases::All(&["send_prelogin"])),
        "mssql_login" => Some(RequiredProtocolPhases::All(&["send_login"])),
        "mssql_query" => Some(RequiredProtocolPhases::All(&["send_sql_batch"])),
        "mssql_response" => Some(RequiredProtocolPhases::All(&["receive_tabular_response"])),
        "mssql_colmetadata" => Some(RequiredProtocolPhases::All(&["receive_colmetadata"])),
        "mssql_row" => Some(RequiredProtocolPhases::Any(&[
            "receive_row",
            "receive_nbcrow",
        ])),
        "mssql_done" => Some(RequiredProtocolPhases::Any(&[
            "receive_done",
            "receive_doneproc",
            "receive_doneinproc",
        ])),
        "mssql_envchange" => Some(RequiredProtocolPhases::All(&["receive_envchange"])),
        "mssql_error" => Some(RequiredProtocolPhases::All(&["receive_error_token"])),
        "mysql_auth_denied" => Some(RequiredProtocolPhases::All(&["receive_auth_denied"])),
        "mysql_query_error" => Some(RequiredProtocolPhases::All(&["receive_error"])),
        "nats_error" => Some(RequiredProtocolPhases::All(&["receive_error"])),
        "ntp_query" => Some(RequiredProtocolPhases::All(&["receive_response"])),
        "ntp_sync" => Some(RequiredProtocolPhases::All(&[
            "send_sync_request",
            "receive_sync_response",
        ])),
        "otlp_traces_export" | "otlp_traces" => {
            Some(RequiredProtocolPhases::All(&["send_traces_export"]))
        }
        "otlp_metrics_export" | "otlp_metrics" => {
            Some(RequiredProtocolPhases::All(&["send_metrics_export"]))
        }
        "otlp_logs_export" | "otlp_logs" => {
            Some(RequiredProtocolPhases::All(&["send_logs_export"]))
        }
        "otlp_partial_success" => Some(RequiredProtocolPhases::Ordered(&[
            "send_export",
            "receive_partial_rejection",
        ])),
        "otlp_export_error" => Some(RequiredProtocolPhases::Ordered(&[
            "send_export",
            "receive_error_status",
        ])),
        "http3_request" => Some(RequiredProtocolPhases::Ordered(&[
            "send_request_stream",
            "receive_response_stream",
        ])),
        "http3_server_response" | "http3_server" => Some(RequiredProtocolPhases::Ordered(&[
            "receive_request_stream",
            "send_response_stream",
        ])),
        "http3_close_observation" | "http3_close" => Some(RequiredProtocolPhases::Ordered(&[
            "send_request_stream",
            "receive_close",
        ])),
        "http3_server_close_observation" | "http3_server_close" => {
            Some(RequiredProtocolPhases::Ordered(&[
                "receive_request_stream",
                "send_response_stream",
                "send_close",
            ]))
        }
        "quic_close_observation" => Some(RequiredProtocolPhases::All(&["receive_close"])),
        "quic_retry_validation" => Some(RequiredProtocolPhases::All(&["receive_retry"])),
        "rdp_denied" => Some(RequiredProtocolPhases::Any(&[
            "receive_x224_disconnect",
            "receive_negotiation_failure",
        ])),
        "redis_wrongtype" => Some(RequiredProtocolPhases::All(&[
            "receive_wrongtype_constraint",
        ])),
        "snmp_bulk" => Some(RequiredProtocolPhases::All(&["receive_bulk_response"])),
        "snmp_inform" => Some(RequiredProtocolPhases::All(&["receive_inform_response"])),
        "snmp_set" => Some(RequiredProtocolPhases::All(&["receive_set_response"])),
        "snmp_v3_priv" => Some(RequiredProtocolPhases::All(&["receive_v3_priv_response"])),
        "sip_denied" => Some(RequiredProtocolPhases::Any(&[
            "receive_4xx",
            "receive_5xx",
            "receive_6xx",
        ])),
        "ssh_auth_denied" => Some(RequiredProtocolPhases::All(&["receive_auth_denied"])),
        "smtp_rcpt_denied" => Some(RequiredProtocolPhases::All(&["receive_rcpt_denied"])),
        "smtp_auth_denied" => Some(RequiredProtocolPhases::All(&["receive_auth_denied"])),
        "smtp_data_denied" => Some(RequiredProtocolPhases::All(&["receive_message_denied"])),
        "postgres_auth_denied" => Some(RequiredProtocolPhases::All(&["receive_auth_denied"])),
        "postgres_query_error" => Some(RequiredProtocolPhases::All(&["receive_error"])),
        "pop3_auth_denied" => Some(RequiredProtocolPhases::All(&["receive_auth_denied"])),
        "stun_allocate" => Some(RequiredProtocolPhases::All(&["receive_allocate_response"])),
        "stun_binding_error" => Some(RequiredProtocolPhases::All(&["receive_error_response"])),
        "stun_refresh" => Some(RequiredProtocolPhases::All(&["receive_refresh_response"])),
        "syslog_tcp_message" => Some(RequiredProtocolPhases::All(&["send_syslog_frame"])),
        "syslog_tls_transport" => Some(RequiredProtocolPhases::All(&["send_tls_client_hello"])),
        "tls_alert" => Some(RequiredProtocolPhases::Any(&[
            "send_alert",
            "receive_alert",
        ])),
        "tls_client" => Some(RequiredProtocolPhases::All(&["send_client_hello"])),
        "https_connect" => Some(RequiredProtocolPhases::All(&["send_client_hello"])),
        "websocket_frame" => Some(RequiredProtocolPhases::Any(&[
            "send_text_frame",
            "receive_text_frame",
            "send_binary_frame",
            "receive_binary_frame",
        ])),
        "websocket_close" => Some(RequiredProtocolPhases::Any(&[
            "send_close",
            "receive_close",
        ])),
        "websocket_upgrade" => Some(RequiredProtocolPhases::Ordered(&[
            "send_upgrade_request",
            "receive_switching_protocols",
        ])),
        "zookeeper_connect" => Some(RequiredProtocolPhases::Ordered(&[
            "send_connect",
            "receive_connect",
        ])),
        "zookeeper_read" => Some(RequiredProtocolPhases::All(&["send_read"])),
        "zookeeper_write" => Some(RequiredProtocolPhases::All(&["send_write"])),
        "zookeeper_watch" => Some(RequiredProtocolPhases::Any(&[
            "register_watch",
            "watch_event",
        ])),
        "zookeeper_auth_denied" => Some(RequiredProtocolPhases::All(&["receive_denial"])),
        _ => None,
    }
}

fn take_matching_operation(
    operations: &mut BTreeSet<&str>,
    protocol: &str,
    entry: &str,
) -> Option<String> {
    let canonical = format!("{}_{}", protocol, entry.replace('-', "_"));
    if operations.remove(canonical.as_str()) {
        return Some(canonical);
    }

    operation_aliases(protocol, entry)
        .iter()
        .find(|alias| operations.remove(**alias))
        .map(|alias| (*alias).to_string())
}

fn operation_aliases(protocol: &str, entry: &str) -> &'static [&'static str] {
    match (protocol, entry) {
        ("dns", "udp") => &["dns_lookup"][..],
        ("dns", "tcp") => &["dns_tcp_query"][..],
        ("dns", "tcp-error") => &["dns_tcp_error"][..],
        ("http", "response") => &["http_server_response"][..],
        ("http", "connect") => &["http_connect_tunnel"][..],
        ("http", "denied") => &["http_connect_denied"][..],
        ("http", "auth-required") => &["http_connect_auth_required"][..],
        ("http", "auth-tunnel") => &["http_connect_authenticated_tunnel"][..],
        ("amqp", "start") => &["amqp_connection_start"][..],
        ("amqp", "publish") => &["amqp_basic_publish"][..],
        ("amqp", "consume") => &["amqp_basic_consume"][..],
        ("amqp", "session") => &["amqp_publish_session"][..],
        ("mysql", "connect") => &["mysql_connect"][..],
        ("mysql", "query") => &["mysql_simple_query"][..],
        ("mysql", "session") => &["mysql_query_session"][..],
        ("mysql", "error") => &["mysql_query_error"][..],
        ("postgres", "connect") => &["postgres_connect"][..],
        ("postgres", "query") => &["postgres_simple_query"][..],
        ("postgres", "session") => &["postgres_query_session"][..],
        ("postgres", "error") => &["postgres_query_error"][..],
        ("quic", "retry") => &["quic_retry_validation"][..],
        ("quic", "close") => &["quic_close_observation"][..],
        ("quic", "local-close") => &["quic_local_close_observation"][..],
        ("hy2", "tcp") => &["hy2_tcp_relay"][..],
        ("hy2", "udp") => &["hy2_udp_relay"][..],
        ("hy2", "close") => &["hy2_close_observation"][..],
        ("hy2", "tcp-close") => &["hy2_tcp_close_observation"][..],
        ("hy2", "udp-close") => &["hy2_udp_close_observation"][..],
        ("http3", "close") => &["http3_close_observation"][..],
        ("http3", "server") => &["http3_server_response"][..],
        ("http3", "server-close") => &["http3_server_close_observation"][..],
        ("otlp", "traces") => &["otlp_traces_export"][..],
        ("otlp", "metrics") => &["otlp_metrics_export"][..],
        ("otlp", "logs") => &["otlp_logs_export"][..],
        ("dhcpv6", "release") => &["dhcpv6_release"][..],
        ("dhcpv6", "renew") => &["dhcpv6_renew"][..],
        ("dhcpv6", "rebind") => &["dhcpv6_rebind"][..],
        ("dhcpv6", "request") => &["dhcpv6_request"][..],
        ("dhcpv6", "solicit") => &["dhcpv6_solicit"][..],
        ("llmnr", "error") => &["llmnr_error"][..],
        ("llmnr", "query") => &["llmnr_query"][..],
        ("llmnr", "response") => &["llmnr_response"][..],
        ("nbns", "negative") => &["nbns_negative"][..],
        ("nbns", "query") => &["nbns_query"][..],
        ("nbns", "response") => &["nbns_response"][..],
        ("rip", "request") => &["rip_request"][..],
        ("rip", "response") => &["rip_response"][..],
        ("rip", "unreachable") => &["rip_unreachable"][..],
        ("syslog", "udp") => &["syslog_udp_message"][..],
        ("syslog", "tcp") => &["syslog_tcp_message"][..],
        ("syslog", "tls") => &["syslog_tls_transport"][..],
        ("ldap", "bind-denied") => &["ldap_bind_denied"][..],
        ("ldap", "denied") => &["ldap_modify_denied"][..],
        ("ldap", "constraint") => &["ldap_modify_constraint_violation"][..],
        ("ldap", "session") => &["ldap_directory_session"][..],
        ("ldap", "write") => &["ldap_directory_write_session"][..],
        ("ldap", "sync") => &["ldap_directory_sync_session"][..],
        ("ssh", "channel") => &["ssh_channel_session"][..],
        _ => &[],
    }
}

pub(crate) fn protocol_ir_json(ir: &ProtocolIr) -> JsonValue {
    JsonValue::Object(BTreeMap::from([
        ("operation".into(), JsonValue::String(ir.operation.clone())),
        ("protocol".into(), JsonValue::String(ir.protocol.clone())),
        ("entry".into(), JsonValue::String(ir.entry.clone())),
        (
            "default_entry".into(),
            JsonValue::String(ir.default_entry.clone()),
        ),
        (
            "selected_is_default".into(),
            JsonValue::Bool(ir.selected_is_default),
        ),
        ("sibling_entries".into(), string_array(&ir.sibling_entries)),
        ("cluster_key".into(), optional_string(&ir.cluster_key)),
        ("cluster_label".into(), optional_string(&ir.cluster_label)),
        ("shelf_key".into(), optional_string(&ir.shelf_key)),
        ("shelf_label".into(), optional_string(&ir.shelf_label)),
        (
            "semantics_category".into(),
            optional_string(&ir.semantics_category),
        ),
        ("operator_focus".into(), optional_string(&ir.operator_focus)),
        ("typical_signal".into(), optional_string(&ir.typical_signal)),
    ]))
}

pub(crate) fn parse_protocol_ir(value: &JsonValue) -> Result<ProtocolIr, ExportError> {
    let object = value.as_object()?;
    Ok(ProtocolIr {
        operation: required_string(object, "protocol_ir.operation")?,
        protocol: required_string(object, "protocol_ir.protocol")?,
        entry: required_string(object, "protocol_ir.entry")?,
        default_entry: required_string(object, "protocol_ir.default_entry")?,
        selected_is_default: object
            .get("selected_is_default")
            .ok_or_else(|| ExportError::InvalidShape("protocol_ir.selected_is_default".into()))?
            .as_bool()?,
        sibling_entries: object
            .get("sibling_entries")
            .unwrap_or(&JsonValue::Array(vec![]))
            .as_array()?
            .iter()
            .map(|item| Ok(item.as_str()?.to_string()))
            .collect::<Result<Vec<_>, _>>()?,
        cluster_key: optional_string_value(object.get("cluster_key").unwrap_or(&JsonValue::Null))?,
        cluster_label: optional_string_value(
            object.get("cluster_label").unwrap_or(&JsonValue::Null),
        )?,
        shelf_key: optional_string_value(object.get("shelf_key").unwrap_or(&JsonValue::Null))?,
        shelf_label: optional_string_value(object.get("shelf_label").unwrap_or(&JsonValue::Null))?,
        semantics_category: optional_string_value(
            object.get("semantics_category").unwrap_or(&JsonValue::Null),
        )?,
        operator_focus: optional_string_value(
            object.get("operator_focus").unwrap_or(&JsonValue::Null),
        )?,
        typical_signal: optional_string_value(
            object.get("typical_signal").unwrap_or(&JsonValue::Null),
        )?,
    })
}

fn protocol_ir_from_surface(operation: String, surface: ProtocolSurfaceSummary) -> ProtocolIr {
    ProtocolIr {
        operation,
        protocol: surface.protocol,
        entry: surface.entry,
        default_entry: surface.default_entry,
        selected_is_default: surface.selected_is_default,
        sibling_entries: surface.sibling_entries,
        cluster_key: surface.cluster_hint.as_ref().map(|hint| hint.key.clone()),
        cluster_label: surface.cluster_hint.as_ref().map(|hint| hint.label.clone()),
        shelf_key: surface.shelf.as_ref().map(|shelf| shelf.key.clone()),
        shelf_label: surface.shelf.as_ref().map(|shelf| shelf.label.clone()),
        semantics_category: surface
            .entry_semantics
            .as_ref()
            .map(|semantics| semantics.category.clone()),
        operator_focus: surface
            .entry_semantics
            .as_ref()
            .map(|semantics| semantics.operator_focus.clone()),
        typical_signal: surface
            .entry_semantics
            .and_then(|semantics| semantics.typical_signal),
    }
}

fn operation_id(operation: &ProgramOperation) -> Option<&str> {
    match operation {
        ProgramOperation::Custom(value) => Some(value),
        _ => None,
    }
}

fn string_array(items: &[String]) -> JsonValue {
    JsonValue::Array(
        items
            .iter()
            .map(|item| JsonValue::String(item.clone()))
            .collect(),
    )
}

fn optional_string(value: &Option<String>) -> JsonValue {
    value
        .as_ref()
        .map_or(JsonValue::Null, |value| JsonValue::String(value.clone()))
}

fn optional_string_value(value: &JsonValue) -> Result<Option<String>, ExportError> {
    match value {
        JsonValue::Null => Ok(None),
        JsonValue::String(value) => Ok(Some(value.clone())),
        _ => Err(ExportError::InvalidShape("expected optional string".into())),
    }
}

fn required_string(
    object: &BTreeMap<String, JsonValue>,
    field: &str,
) -> Result<String, ExportError> {
    object
        .get(field.rsplit('.').next().unwrap_or(field))
        .ok_or_else(|| ExportError::InvalidShape(field.into()))?
        .as_str()
        .map(str::to_string)
}
