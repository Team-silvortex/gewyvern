use gewyvern_capture_contract::saved::valid_id;
use gewyvern_capture_contract::{CaptureSnapshot, CaptureState, KernelCounters};
use gewyvern_evidence::observations::Object;
use gewyvern_evidence::scope_id;
use serde::Serialize;

/// Public capture metadata without the local cgroup path.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct CaptureView {
    pub run_id: String,
    pub scope_sha256: String,
    pub udp_port: u16,
    pub state: CaptureState,
    pub final_accounted: bool,
    pub incomplete: bool,
    pub kernel: KernelCounters,
    pub received: String,
    pub retained: String,
    pub userspace_dropped: String,
    pub decode_rejected: String,
}

impl CaptureView {
    pub(super) fn project(c: CaptureSnapshot) -> Option<Self> {
        if !c.valid_accounting() || !valid_id(&c.run_id) {
            return None;
        }
        Some(Self {
            run_id: c.run_id,
            scope_sha256: scope_id(&c.cgroup)?,
            udp_port: c.udp_port,
            state: c.state,
            final_accounted: c.final_accounted,
            incomplete: c.incomplete,
            kernel: c.kernel,
            received: c.received.to_string(),
            retained: c.retained.to_string(),
            userspace_dropped: c.userspace_dropped.to_string(),
            decode_rejected: c.decode_rejected.to_string(),
        })
    }
}

/// Identical cumulative metadata can accompany different (even empty)
/// windows. It is never a generation, liveness or host-identity proof.
#[derive(Debug, Serialize)]
pub struct StatusCheck {
    pub same_metadata: bool,
    pub differing_fields: Vec<&'static str>,
    pub status: CaptureView,
}

impl StatusCheck {
    pub(super) fn compare(export: &CaptureView, text: &str) -> Option<Self> {
        let Object(snapshot) = serde_json::from_str::<Object<CaptureSnapshot>>(text).ok()?;
        let status = CaptureView::project(snapshot)?;
        let differing_fields = [
            ("run_id", export.run_id != status.run_id),
            ("scope_sha256", export.scope_sha256 != status.scope_sha256),
            ("udp_port", export.udp_port != status.udp_port),
            ("state", export.state != status.state),
            (
                "final_accounted",
                export.final_accounted != status.final_accounted,
            ),
            ("incomplete", export.incomplete != status.incomplete),
            ("kernel", export.kernel != status.kernel),
            ("received", export.received != status.received),
            ("retained", export.retained != status.retained),
            (
                "userspace_dropped",
                export.userspace_dropped != status.userspace_dropped,
            ),
            (
                "decode_rejected",
                export.decode_rejected != status.decode_rejected,
            ),
        ]
        .into_iter()
        .filter_map(|(field, differs)| differs.then_some(field))
        .collect();
        Some(Self {
            same_metadata: export == &status,
            differing_fields,
            status,
        })
    }
}
