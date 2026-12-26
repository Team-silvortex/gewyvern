//! Client-side packet facts, not a live service or a TCP stream decoder.
use crate::support::{
    packet_fact_with_dir_and_payload_bytes, route_fact, sock_lineage_fact,
    tcp_state_fact_with_ports,
};
use gewyvern::dsl::compile_file;
use gewyvern::export::ExportBundle;
use gewyvern::flow::ProgramStageKind;
use gewyvern::ledger::PacketDir::{self, Egress, Ingress};
use gewyvern::ledger::{FactId, SessionId};
use gewyvern::packet_capture::{CapturedUdpDatagram, PacketObservation};
use gewyvern::protocol_profiles::ProtocolCatalogSnapshot;
use gewyvern::runtime::{RuntimeExportContext, RuntimeSession, SessionConfig};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

// These fixtures compare packages with the checkout's standalone DSL. An
// independently installed release must not supply one half of the comparison.
static CHECKOUT: LazyLock<(PathBuf, ProtocolCatalogSnapshot)> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("protocols")
        .canonicalize()
        .expect("checkout protocol directory");
    let catalog = ProtocolCatalogSnapshot::discover_in(&root).expect("checkout registry");
    (root, catalog)
});

pub(super) static EXPORT_CONTEXT: LazyLock<RuntimeExportContext> =
    LazyLock::new(|| RuntimeExportContext::from_protocol_catalog(&CHECKOUT.1));

pub(super) fn checkout_package(family: &str, entry: &str) -> String {
    let (root, catalog) = &*CHECKOUT;
    let profile = catalog
        .resolve_protocol_profile(family, Some(entry))
        .expect("registered protocol package");
    assert!(
        Path::new(&profile.dsl_path).starts_with(root),
        "{family}/{entry} missing from checkout registry"
    );
    profile.dsl_path
}

pub(super) struct Entry<'a> {
    family: &'a str,
    name: &'a str,
    port: u16,
    config: SessionConfig,
}

impl<'a> Entry<'a> {
    pub(super) fn start(&self) -> RuntimeSession {
        RuntimeSession::start(self.config.clone()).unwrap()
    }

    pub(super) fn new(family: &'a str, name: &'a str, port: u16) -> Self {
        let package = checkout_package(family, name);
        let binding = compile_file(&package).unwrap();
        gewyvern::fragment::builtin_registry()
            .validate_binding(&binding)
            .unwrap_or_else(|err| panic!("{family}/{name}: {err:?}"));
        let diagnostics = gewyvern::fragment::builtin_registry()
            .binding_diagnostics(&binding)
            .unwrap();
        for model in [
            diagnostics.program_model.unwrap(),
            diagnostics.reason_model.unwrap(),
        ] {
            for rule in model.rules {
                assert!(rule.supported, "{family}/{name}: {rule:?}");
            }
        }
        let standalone = format!(
            "{}/dsl/{}.gewy",
            env!("CARGO_MANIFEST_DIR"),
            binding.template.id
        );
        let original = compile_file(&standalone).unwrap();
        assert_eq!(
            binding, original,
            "{family}/{name} disagrees with {standalone}"
        );
        Self {
            family,
            name,
            port,
            config: SessionConfig::for_binding(binding).unwrap(),
        }
    }

    pub(super) fn check(
        &self,
        packets: &[(PacketDir, &[u8])],
        expected: &[&str],
        qualified: bool,
    ) -> ExportBundle {
        let mut session = self.start();
        session.ingest(sock_lineage_fact(1, 42, 8000, "client"));
        session.ingest(tcp_state_fact_with_ports(2, 42, 1, 2, 45000, self.port));
        session.ingest(route_fact(3, 42, 6));
        for (index, (dir, bytes)) in packets.iter().enumerate() {
            let offsets: Vec<_> = (0..).zip(bytes.iter().copied()).collect();
            session.ingest(packet_fact_with_dir_and_payload_bytes(
                4 + index as u64,
                42,
                0x18,
                *dir,
                Some(45000),
                Some(self.port),
                &offsets,
            ));
        }
        self.verify(session, packets, expected, qualified)
    }

    pub(super) fn check_udp(
        &self,
        dir: PacketDir,
        bytes: &[u8],
        phase: Option<&str>,
    ) -> ExportBundle {
        let mut session = self.start();
        session.ingest(sock_lineage_fact(1, 42, 8000, "client"));
        session.ingest(route_fact(2, 42, 17));
        let local = SocketAddr::from(([192, 0, 2, 1], 45000));
        let remote = SocketAddr::from(([192, 0, 2, 2], self.port));
        let (source, destination) = if dir == Egress {
            (local, remote)
        } else {
            (remote, local)
        };
        let payload_len = u16::try_from(bytes.len()).unwrap();
        session.ingest(
            CapturedUdpDatagram {
                source,
                destination,
                ip_header_len: 20,
                total_len: 28 + u32::from(payload_len),
                payload_len,
                payload_prefix: bytes,
            }
            .into_fact(PacketObservation {
                id: FactId(4),
                session: SessionId(1),
                ts: SystemTime::UNIX_EPOCH + Duration::from_millis(40),
                cpu: 0,
                ifindex: 2,
                netns: 1,
                socket_cookie: 42,
                direction: dir,
            })
            .unwrap(),
        );
        self.verify(session, &[(dir, bytes)], phase.as_slice(), phase.is_some())
    }

    fn verify(
        &self,
        mut session: RuntimeSession,
        packets: &[(PacketDir, &[u8])],
        expected: &[&str],
        qualified: bool,
    ) -> ExportBundle {
        session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(120));
        let export = session.into_export_bundle_with_context(&EXPORT_CONTEXT);
        let [flow] = export.program_flows.as_slice() else {
            panic!("expected one client flow")
        };
        let phases: Vec<_> = flow
            .stages
            .iter()
            .filter(|stage| {
                matches!(
                    stage.kind,
                    ProgramStageKind::PacketObserved | ProgramStageKind::DatagramObserved
                )
            })
            .map(|stage| {
                let direction = packets[stage.at.0 as usize - 4].0;
                let kind = match (stage.kind == ProgramStageKind::DatagramObserved, direction) {
                    (false, Egress) => "emit_payload",
                    (false, Ingress) => "receive_payload",
                    (true, Egress) => "emit_datagram",
                    (true, Ingress) => "receive_datagram",
                };
                assert_eq!(stage.phase_kind.as_deref(), Some(kind), "{stage:?}");
                stage.phase.as_deref().unwrap()
            })
            .collect();
        let context = format!(
            "{}/{} on {}: {packets:?}",
            self.family, self.name, self.port
        );
        assert_eq!(phases, expected, "{context}");
        assert_eq!(
            export.protocol_ir.len(),
            usize::from(qualified),
            "{context}"
        );
        if qualified {
            let ir = &export.protocol_ir[0];
            assert_eq!(ir.protocol, self.family);
            assert_eq!(ir.entry, self.name);
        }
        let replay = ExportBundle::from_json(&export.to_json()).unwrap();
        assert_eq!(replay.reason_profile, export.reason_profile);
        assert_eq!(replay.protocol_ir, export.protocol_ir);
        assert_eq!(replay.program_flows, export.program_flows);
        export
    }
}

#[test]
fn tcp_fixture_without_packets_exports_only_client_setup_facts() {
    let entry = Entry::new("websocket", "upgrade", 80);
    let export = entry.check(&[], &[], false);
    assert_eq!(
        export.facts,
        [
            sock_lineage_fact(1, 42, 8000, "client"),
            tcp_state_fact_with_ports(2, 42, 1, 2, 45000, 80),
            route_fact(3, 42, 6),
        ]
    );
}
