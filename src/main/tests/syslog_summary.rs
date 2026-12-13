use super::summary_json;
use gewyvern::dsl::compile_file;

#[test]
fn syslog_udp_capture_summary_counts_observations_without_message_content() {
    use gewyvern::ledger::{FactId, PacketDir, SessionId};
    use gewyvern::live_capture::{CaptureOptions, session_config};
    use gewyvern::packet_capture::{
        CapturedUdpDatagram, MAX_UDP_CAPTURE_PREFIX, PacketObservation,
    };
    use gewyvern::runtime::{RuntimeSession, SessionConfig};
    use std::time::{Duration, SystemTime};

    let binding = compile_file(
        &gewyvern::protocol_profiles::protocol_dsl_path("syslog", Some("udp")).unwrap(),
    )
    .unwrap();
    let config = session_config(
        SessionConfig::for_binding(binding).unwrap(),
        &CaptureOptions {
            cgroup: "/sys/fs/cgroup/test".into(),
            udp_port: 514,
            ring_bytes: 8192,
            max_facts: 16,
        },
    )
    .unwrap();
    let mut session = RuntimeSession::start(config.clone()).unwrap();
    let packet = |id: u64, bytes: &[u8], port: u16, direction: PacketDir| {
        let len = bytes.len();
        let (source, destination, ip_header_len) = if id % 2 == 1 {
            ("127.0.0.1:51000", "127.0.0.1:514", 20u8)
        } else {
            ("[::1]:51000", "[::1]:514", 40u8)
        };
        let mut peer: std::net::SocketAddr = destination.parse().unwrap();
        peer.set_port(port);
        let local = source.parse().unwrap();
        let (source, destination) = if direction == PacketDir::Egress {
            (local, peer)
        } else {
            (peer, local)
        };
        CapturedUdpDatagram {
            source,
            destination,
            ip_header_len,
            total_len: u32::from(ip_header_len) + 8 + len as u32,
            payload_len: len as u16,
            payload_prefix: &bytes[..len.min(MAX_UDP_CAPTURE_PREFIX)],
        }
        .into_fact(PacketObservation {
            id: FactId(id),
            session: SessionId(1),
            cpu: 0,
            ifindex: 1,
            netns: 1,
            socket_cookie: 40 + id % 2,
            direction,
            ts: SystemTime::UNIX_EPOCH + Duration::from_millis(id),
        })
        .unwrap()
    };
    let modern = "<13>1 - host fixture - id - private-marker";
    let boundary = format!("<13>1 - {} fixture - id -", "h".repeat(105));
    assert_eq!(boundary.len(), 128);
    let long = format!("{modern}{}", "x".repeat(180));
    let partial = format!("{boundary}extra");
    for (index, line) in [
        modern,
        "<191>Feb  3 04:05:06 host private-marker",
        modern,
        &long,
        "<192>1 - - - - - -",
        &boundary,
        &partial,
    ]
    .into_iter()
    .enumerate()
    {
        session.ingest(packet(
            index as u64 + 1,
            line.as_bytes(),
            514,
            PacketDir::Egress,
        ));
    }
    session.ingest(packet(8, modern.as_bytes(), 514, PacketDir::Ingress));
    session.ingest(packet(9, modern.as_bytes(), 515, PacketDir::Egress));
    let export = session.into_export_bundle();
    let stages = export
        .program_flows
        .iter()
        .flat_map(|flow| &flow.stages)
        .filter(|s| s.phase.as_deref() == Some("send_syslog_message"))
        .count();
    assert_eq!(stages, 5);
    assert_eq!(export.protocol_ir.len(), 1);
    let text = summary_json("syslog", &export);
    assert!(!text.contains("private-marker"));
    let data: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        data["syslog_udp_counts"],
        serde_json::json!({
            "outbound_datagrams": 7, "rfc5424_headers": 4, "bsd_headers": 1,
            "unclassified": 2, "partial_samples": 2, "severity_counts": [0,0,0,0,0,4,0,1]
        })
    );
    assert!(data.get("facts").is_none());
    let mut only_partial = RuntimeSession::start(config).unwrap();
    only_partial.ingest(packet(1, partial.as_bytes(), 514, PacketDir::Egress));
    let export = only_partial.into_export_bundle();
    assert!(export.protocol_ir.is_empty());
    let json: serde_json::Value = serde_json::from_str(&summary_json("syslog", &export)).unwrap();
    assert_eq!(json["syslog_udp_counts"]["unclassified"], 1);
    assert_eq!(json["syslog_udp_counts"]["partial_samples"], 1);
}
