//! Prepared client-side UDP facts, not a live resolver or proof of a successful lookup.
use crate::support::{route_fact, sock_lineage_fact};
use gewyvern::dsl::compile_file;
use gewyvern::export::ExportBundle;
use gewyvern::flow::{ProgramOperation, ProgramStageKind};
use gewyvern::ledger::{FactId, PacketDir, SessionId};
use gewyvern::packet_capture::{CapturedUdpDatagram, PacketObservation};
use gewyvern::protocol_profiles::protocol_dsl_path;
use gewyvern::runtime::{RuntimeSession, SessionConfig};
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

pub(super) struct LocalNameEntry {
    family: &'static str,
    entry: &'static str,
    category: &'static str,
    config: SessionConfig,
}

impl LocalNameEntry {
    pub(super) fn new(family: &'static str, entry: &'static str, category: &'static str) -> Self {
        let package = protocol_dsl_path(family, Some(entry)).expect("registered protocol package");
        let binding = compile_file(&package).expect("compile the selected package");
        Self {
            family,
            entry,
            category,
            config: SessionConfig::for_binding(binding).unwrap(),
        }
    }

    pub(super) fn check(
        &self,
        dir: PacketDir,
        remote_port: u16,
        prefix: &[u8],
        phase: Option<&str>,
    ) {
        self.check_ports(dir, (49152, remote_port), prefix, phase, phase.is_some());
    }

    pub(super) fn check_ports(
        &self,
        dir: PacketDir,
        (local_port, remote_port): (u16, u16),
        prefix: &[u8],
        phase: Option<&str>,
        expect_ir: bool,
    ) {
        let client = SocketAddr::from(([192, 0, 2, 1], local_port));
        let peer = SocketAddr::from(([192, 0, 2, 2], remote_port));
        let (source, destination) = match dir {
            PacketDir::Egress => (client, peer),
            PacketDir::Ingress => (peer, client),
        };
        let cookie = 23;
        let payload_len = u16::try_from(prefix.len().max(12)).unwrap();
        let mut session = RuntimeSession::start(self.config.clone()).unwrap();
        session.ingest(sock_lineage_fact(1, cookie, 1000, "name-client"));
        session.ingest(route_fact(2, cookie, 7));
        session.ingest(
            CapturedUdpDatagram {
                source,
                destination,
                ip_header_len: 20,
                total_len: 28 + u32::from(payload_len),
                payload_len,
                payload_prefix: prefix,
            }
            .into_fact(PacketObservation {
                id: FactId(3),
                session: SessionId(1),
                ts: SystemTime::UNIX_EPOCH + Duration::from_millis(30),
                cpu: 0,
                ifindex: 2,
                netns: 1,
                socket_cookie: cookie,
                direction: dir,
            })
            .unwrap(),
        );
        session.freeze(SystemTime::UNIX_EPOCH + Duration::from_millis(100));
        let export = session.into_export_bundle();
        let operation = format!("{}_{}", self.family, self.entry);
        let [flow] = export.program_flows.as_slice() else {
            panic!("expected one client flow")
        };
        assert_eq!(flow.operation, ProgramOperation::Custom(operation.clone()));
        let datagrams: Vec<_> = flow
            .stages
            .iter()
            .filter(|s| s.kind == ProgramStageKind::DatagramObserved)
            .map(|s| (s.at, s.phase.as_deref()))
            .collect();
        assert_eq!(
            datagrams,
            phase.map(|p| (FactId(3), Some(p))).as_slice(),
            "{operation}: {dir:?}, remote port {remote_port}, prefix {prefix:?}"
        );
        if expect_ir {
            let [ir] = export.protocol_ir.as_slice() else {
                panic!("expected one operation: {operation}")
            };
            assert_eq!(ir.operation, operation);
            assert_eq!(ir.protocol, self.family);
            assert_eq!(ir.entry, self.entry);
            assert_eq!(ir.shelf_key.as_deref(), Some(self.entry));
            assert_eq!(ir.cluster_key.as_deref(), Some("network-control-discovery"));
            assert_eq!(ir.semantics_category.as_deref(), Some(self.category));
        } else {
            assert!(export.protocol_ir.is_empty(), "unexpected {operation} IR");
        }
        let decoded = ExportBundle::from_json(&export.to_json()).unwrap();
        assert_eq!(decoded.protocol_ir, export.protocol_ir);
        assert_eq!(decoded.program_flows, export.program_flows);
    }
}
