// Compile and link the protocol behavior suite and its packet fixtures once.
mod support;

#[path = "protocol_behavior_cases/amqp.rs"]
mod amqp;
#[path = "protocol_behavior_cases/memcached.rs"]
mod memcached;
#[path = "protocol_behavior_cases/mqtt.rs"]
mod mqtt;
#[path = "protocol_behavior_cases/ntp.rs"]
mod ntp;
#[path = "protocol_behavior_cases/pop3.rs"]
mod pop3;
#[path = "protocol_behavior_cases/rtsp.rs"]
mod rtsp;
#[path = "protocol_behavior_cases/smtp.rs"]
mod smtp;
#[path = "protocol_behavior_cases/snmp.rs"]
mod snmp;
#[path = "protocol_behavior_cases/stun.rs"]
mod stun;

use gewyvern::dsl::compile_file;
use gewyvern::export::ExportBundle;
use gewyvern::ledger::PacketDir;
use gewyvern::runtime::{RuntimeSession, SessionConfig};
use std::time::{Duration, SystemTime};
use support::{packet_fact_with_dir_and_payload_bytes, tcp_state_fact_with_ports};

fn check_tcp_phase(
    family: &str,
    entry: &str,
    phase: &str,
    payload: &[u8],
    matched: bool,
    (direction, port): (PacketDir, u16),
) {
    for path in [
        format!("protocols/{family}/{entry}/main.gewy"),
        format!("dsl/{family}_{}_path.gewy", entry.replace('-', "_")),
    ] {
        let binding = compile_file(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(&path)
                .to_string_lossy(),
        )
        .unwrap();
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding).unwrap()).unwrap();
        session.ingest(tcp_state_fact_with_ports(1, 90, 1, 2, 45000, port));
        let bytes: Vec<_> = payload
            .iter()
            .enumerate()
            .map(|(at, b)| (at as u16, *b))
            .collect();
        session.ingest(packet_fact_with_dir_and_payload_bytes(
            2,
            90,
            0x18,
            direction,
            Some(45000),
            Some(port),
            &bytes,
        ));
        session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(120));
        let export = session.export_bundle();
        assert_eq!(
            export
                .program_flows
                .iter()
                .flat_map(|f| &f.stages)
                .any(|s| s.phase.as_deref() == Some(phase)),
            matched,
            "{path} {phase} {payload:?}"
        );
        let decoded = ExportBundle::from_json(&export.to_json()).unwrap();
        for result in [&decoded, &decoded.replay().unwrap()] {
            assert_eq!(result.program_flows, export.program_flows, "{path}");
            assert_eq!(result.reasons, export.reasons, "{path}");
            assert_eq!(result.protocol_ir, export.protocol_ir, "{path}");
        }
    }
}
