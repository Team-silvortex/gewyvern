use super::Section;
use crate::ir::{
    ControlPacketKind, FlowPredicate, GraphqlRequestKind, NtpMessageKind, RoutingPacketKind,
    RpcFrameKind, RtspResponseKind, SnmpPduKind, Socks5FrameKind, StunBindingKind, TcpMessageKind,
    TunnelPacketKind, UdpMessageKind,
};
use serde_json::{Value, json};

// Resolve only requested entries. Parse concrete representatives so the
// catalog uses the same fact and offset analysis as fragment diagnostics.
pub(super) fn add_requirements(entries: &mut Section) -> Result<(), String> {
    for (name, entry) in entries {
        if matches!(name.as_str(), "all" | "any") {
            entry["requirements"] = json!({"derive_from":"children"});
        } else if let Some(kinds) = entry["kinds"].as_array() {
            let pattern = entry["syntax"]
                .as_str()
                .ok_or("missing predicate syntax")?
                .replace("{port}", "8080")
                .replace("{path}", "/demo")
                .replace("{direction}", "local_to_remote");
            let mut by_kind = Section::new();
            for kind in kinds {
                let kind = kind.as_str().ok_or("invalid predicate kind")?;
                by_kind.insert(kind.into(), requirements(&pattern.replace("{kind}", kind))?);
            }
            entry["requirements_by_kind"] = json!(by_kind);
        } else {
            let example = entry["example"]
                .as_str()
                .ok_or("missing predicate example")?;
            entry["requirements"] = requirements(example)?;
        }
    }
    Ok(())
}

fn requirements(input: &str) -> Result<Value, String> {
    let predicate = crate::dsl::parse_flow_predicate(input)
        .map_err(|e| format!("invalid catalog predicate '{input}': {e:?}"))?;
    let facts = predicate
        .required_fact_kinds()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let mut spec = json!({"fact_kinds":facts});
    if predicate.payload_matchers().is_some() {
        spec["offsets_from"] = json!("qualifiers");
    } else if let Some(&last) = predicate.required_payload_offsets().last() {
        spec["sample_prefix_bytes"] = json!(u32::from(last) + 1);
    }
    Ok(spec)
}

// Raw predicate strings (before .gewy quoting). One example per family is
// checked against the parser, including every substitution of a typed kind.
pub(super) fn families() -> Section {
    let mut entries = Section::new();
    for (name, syntax, example) in [
        ("process_bound", "process_bound", "process_bound"),
        ("route_resolved", "route_resolved", "route_resolved"),
        (
            "socket_state_observed",
            "socket_state_observed[:{local|remote}:{port}[:established]]",
            "socket_state_observed:remote:https:established",
        ),
        (
            "all",
            "all({predicate},{predicate},...)",
            "all(process_bound,route_resolved)",
        ),
        (
            "any",
            "any({predicate},{predicate},...)",
            "any(process_bound,route_resolved)",
        ),
    ] {
        entries.insert(name.into(), json!({"syntax":syntax, "example":example}));
    }

    let directions = ["local_to_remote", "remote_to_local"];
    let scope = [
        "local:{port}",
        "remote:{port}",
        "local_to_remote",
        "remote_to_local",
    ];
    let bytes = ["byte_at:{u16}:{u8}:{u8}", "bytes_at:{u16}:{u8_csv}"];
    let masks = [
        "byte0_mask:{u8}:{u8}",
        "byte13_mask:{u8}:{u8}",
        "prefix4:{u32}",
    ];
    for (name, proto, extra) in [
        ("packet_observed", "tcp", &["byte4_mask:{u8}:{u8}"][..]),
        (
            "datagram_observed",
            "udp",
            &["prefix2:{u16}", "min_len:{u32}"][..],
        ),
    ] {
        entries.insert(
            name.into(),
            json!({
                "syntax":format!("{name}:{{proto}}[:{{qualifier}}...]"),
                "example":format!("{name}:{proto}:local_to_remote"),
                "proto":["tcp","udp"], "numeric_proto":"u8",
                "qualifiers":([&scope[..], &bytes, &masks, extra].concat()),
            }),
        );
    }
    let packet_types = ["initial", "0rtt", "handshake", "retry"];
    entries.insert("quic_packet_observed".into(), json!({
        "syntax":"quic_packet_observed:{qualifier}[:{qualifier}...]",
        "example":"quic_packet_observed:remote:quic:type:initial",
        "qualifiers":([&scope[..], &["min_len:{u32}","long_header:{bool}", "type:{packet_type}"]].concat()),
        "packet_types":packet_types,
    }));
    entries.insert(
        "quic_frame_observed".into(),
        json!({
            "syntax":"quic_frame_observed:frame:{frame_type}[:{qualifier}...]",
            "example":"quic_frame_observed:frame:ack",
            "qualifiers":([&scope[..], &bytes, &["type:{packet_type}"]].concat()),
            "frame_types":["crypto","ack","stream","datagram","connection_close"],
            "packet_types":packet_types,
        }),
    );
    entries.insert(
        "http_request_observed".into(),
        json!({
            "syntax":"http_request_observed:remote:{port}:{method}:{path}",
            "example":"http_request_observed:remote:http:GET:/items/*",
            "methods": FlowPredicate::HTTP_METHODS, "min_port":1,
        }),
    );

    macro_rules! typed {
        ($name:literal, $kind:ty, $suffix:literal, $example:literal $(, $key:literal : $value:expr)*) => {{
            let kinds = <$kind>::ALL.iter().map(|k| k.label()).collect::<Vec<_>>();
            let spec = json!({
                "syntax":concat!($name, $suffix),
                "example":concat!($name, $example),
                "kinds": kinds,
                $($key: $value,)*
            });
            entries.insert($name.into(),spec);
        }};
    }
    typed!(
        "udp_message_observed",
        UdpMessageKind,
        ":{direction}:{kind}",
        ":local_to_remote:coap_get",
        "directions": directions
    );
    typed!(
        "tunnel_packet_observed",
        TunnelPacketKind,
        ":{direction}:{kind}",
        ":local_to_remote:vxlan",
        "directions": directions
    );
    typed!(
        "control_packet_observed",
        ControlPacketKind,
        ":{kind}",
        ":icmp_echo_request"
    );
    typed!(
        "routing_packet_observed",
        RoutingPacketKind,
        ":{kind}",
        ":bgp_send_open"
    );
    typed!(
        "socks5_frame_observed",
        Socks5FrameKind,
        ":{kind}",
        ":offer_none"
    );
    typed!(
        "tcp_message_observed",
        TcpMessageKind,
        ":{kind}",
        ":ws_upgrade"
    );
    typed!(
        "rpc_frame_observed",
        RpcFrameKind,
        ":{port}:{kind}",
        ":4317:grpc_request",
        "min_port": 1
    );
    typed!(
        "graphql_request_observed",
        GraphqlRequestKind,
        ":remote:{port}:{kind}:{path}",
        ":remote:http:query_post:/graphql",
        "min_port": 1
    );
    typed!(
        "rtsp_response_observed",
        RtspResponseKind,
        ":remote:{port}:{kind}",
        ":remote:rtsp:options_ok"
    );
    typed!(
        "snmp_pdu_observed",
        SnmpPduKind,
        ":remote:{port}:{kind}",
        ":remote:snmp:get"
    );
    typed!(
        "ntp_message_observed",
        NtpMessageKind,
        ":remote:{port}:{kind}",
        ":remote:ntp:request"
    );
    typed!(
        "stun_binding_observed",
        StunBindingKind,
        ":remote:{port}:{kind}",
        ":remote:stun:request"
    );
    entries
}
