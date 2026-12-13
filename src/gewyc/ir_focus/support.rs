use super::*;

pub(super) fn list_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "none".into()
    } else {
        items.join(",")
    }
}

pub(super) fn unique_strings(mut items: Vec<String>) -> Vec<String> {
    items.sort();
    items.dedup();
    items
}

pub(super) fn narrative_summary(narrative: &NarrativeTemplate) -> String {
    match narrative {
        NarrativeTemplate::None => "none".into(),
        NarrativeTemplate::Static(line) => format!("static:{line}"),
        NarrativeTemplate::ProcessBound => "process_bound".into(),
        NarrativeTemplate::PacketObserved => "packet_observed".into(),
        NarrativeTemplate::TransportPayloadSent => "transport_payload_sent".into(),
        NarrativeTemplate::TransportPayloadReceived => "transport_payload_received".into(),
        NarrativeTemplate::TcpStateTransition => "tcp_state_transition".into(),
        NarrativeTemplate::RouteChanged => "route_changed".into(),
        NarrativeTemplate::UdpDatagramObserved => "udp_datagram_observed".into(),
        NarrativeTemplate::UdpDatagramSent => "udp_datagram_sent".into(),
        NarrativeTemplate::UdpDatagramReceived => "udp_datagram_received".into(),
    }
}

pub(super) fn predicate_summary(predicate: &FlowPredicate) -> String {
    match predicate {
        FlowPredicate::ProcessBound => "process_bound".into(),
        FlowPredicate::StunBindingObserved { remote_port, kind } => {
            format!(
                "stun_binding_observed:remote:{remote_port}:{}",
                kind.label()
            )
        }
        FlowPredicate::NtpMessageObserved { remote_port, kind } => {
            format!("ntp_message_observed:remote:{remote_port}:{}", kind.label())
        }
        FlowPredicate::SnmpPduObserved { remote_port, kind } => {
            format!("snmp_pdu_observed:remote:{remote_port}:{}", kind.label())
        }
        FlowPredicate::ControlPacketObserved { kind } => {
            format!("control_packet_observed:{}", kind.label())
        }
        FlowPredicate::TunnelPacketObserved { dir, kind } => {
            format!(
                "tunnel_packet_observed:{}:{}",
                dir.as_flow_str(),
                kind.label()
            )
        }
        FlowPredicate::UdpMessageObserved { dir, kind } => {
            format!(
                "udp_message_observed:{}:{}",
                dir.as_flow_str(),
                kind.label()
            )
        }
        FlowPredicate::Socks5FrameObserved { kind } => {
            format!("socks5_frame_observed:{}", kind.label())
        }
        FlowPredicate::TcpMessageObserved { kind } => {
            format!("tcp_message_observed:{}", kind.label())
        }
        FlowPredicate::RoutingPacketObserved { kind } => {
            format!("routing_packet_observed:{}", kind.label())
        }
        FlowPredicate::RpcFrameObserved { port, kind } => {
            format!("rpc_frame_observed:{port}:{}", kind.label())
        }
        FlowPredicate::GraphqlRequestObserved {
            remote_port,
            kind,
            path,
        } => {
            format!(
                "graphql_request_observed:remote:{remote_port}:{}:{path}",
                kind.label()
            )
        }
        FlowPredicate::HttpRequestObserved {
            remote_port,
            method,
            path,
        } => {
            format!("http_request_observed:remote:{remote_port}:{method}:{path}")
        }
        FlowPredicate::RtspResponseObserved { remote_port, kind } => format!(
            "rtsp_response_observed(remote_port={remote_port},kind={},max_header_bytes=512)",
            kind.label()
        ),
        FlowPredicate::SocketStateObserved {
            local_port,
            remote_port,
            min_new_state,
        } => format!(
            "socket_state_observed(local_port={},remote_port={},min_new_state={})",
            optional_u16(*local_port),
            optional_u16(*remote_port),
            optional_u8(*min_new_state),
        ),
        FlowPredicate::PacketObserved {
            l4_proto,
            dir,
            local_port,
            remote_port,
            ..
        } => format!(
            "packet_observed(l4_proto={},dir={},local_port={},remote_port={},payload_offsets={:?})",
            l4_proto,
            optional_dir(*dir),
            optional_u16(*local_port),
            optional_u16(*remote_port),
            predicate.required_payload_offsets(),
        ),
        FlowPredicate::DatagramObserved {
            l4_proto,
            dir,
            local_port,
            remote_port,
            min_len,
            ..
        } => format!(
            "datagram_observed(l4_proto={},dir={},local_port={},remote_port={},min_len={},payload_offsets={:?})",
            l4_proto,
            optional_dir(*dir),
            optional_u16(*local_port),
            optional_u16(*remote_port),
            optional_u32(*min_len),
            predicate.required_payload_offsets(),
        ),
        FlowPredicate::QuicPacketObserved {
            dir,
            local_port,
            remote_port,
            min_len,
            long_header,
            packet_type,
        } => format!(
            "quic_packet_observed(dir={},local_port={},remote_port={},min_len={},long_header={},packet_type={})",
            optional_dir(*dir),
            optional_u16(*local_port),
            optional_u16(*remote_port),
            optional_u32(*min_len),
            optional_bool(*long_header),
            packet_type
                .map(|item| format!("{item:?}"))
                .unwrap_or_else(|| "none".into()),
        ),
        FlowPredicate::QuicFrameObserved {
            dir,
            local_port,
            remote_port,
            packet_type,
            frame_type,
            ..
        } => format!(
            "quic_frame_observed(dir={},local_port={},remote_port={},packet_type={},frame_type={frame_type:?},payload_offsets={:?})",
            optional_dir(*dir),
            optional_u16(*local_port),
            optional_u16(*remote_port),
            packet_type
                .map(|item| format!("{item:?}"))
                .unwrap_or_else(|| "none".into()),
            predicate.required_payload_offsets(),
        ),
        FlowPredicate::RouteResolved => "route_resolved".into(),
        FlowPredicate::All(predicates) => format!(
            "all({})",
            predicates
                .iter()
                .map(predicate_summary)
                .collect::<Vec<_>>()
                .join(" && ")
        ),
        FlowPredicate::Any(predicates) => format!(
            "any({})",
            predicates
                .iter()
                .map(predicate_summary)
                .collect::<Vec<_>>()
                .join(" || ")
        ),
    }
}

fn optional_bool(value: Option<bool>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "none".into())
}

fn optional_dir(value: Option<crate::ledger::PacketDir>) -> String {
    value
        .map(|value| format!("{value:?}").to_lowercase())
        .unwrap_or_else(|| "none".into())
}

fn optional_u8(value: Option<u8>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "none".into())
}

fn optional_u16(value: Option<u16>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "none".into())
}

fn optional_u32(value: Option<u32>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "none".into())
}
