use gewyvern::live_capture::CaptureClock;
use gewyvern::protocol_profiles::{ProtocolCatalogSnapshot, ProtocolSurfaceSummary};
use gewyvern::runtime::RuntimeExportContext;
use gewyvern_capture_contract::{CaptureBinding, CaptureSnapshot, CaptureState};
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use std::sync::Arc;

/// One immutable registry per continuous capture, never a global cache.
/// Individual publications keep it alive without copying the whole catalog.
#[derive(Debug)]
pub(crate) struct CaptureCatalog {
    pub(super) registry: ProtocolCatalogSnapshot,
    pub(crate) context: RuntimeExportContext,
    pub(crate) target: Option<String>,
    pub(crate) surface: Option<ProtocolSurfaceSummary>,
}

impl CaptureCatalog {
    #[cfg(any(target_os = "linux", test))]
    pub(crate) fn bind(registry: ProtocolCatalogSnapshot, display_id: Option<&str>) -> Arc<Self> {
        let target = display_id.and_then(|id| registry.target_name_for_template_id(id));
        let surface = target.as_deref().and_then(|name| {
            let (family, entry) = super::protocol_catalog::api_protocol_target_parts(name)?;
            registry.protocol_surface(family, entry)
        });
        Arc::new(Self {
            context: RuntimeExportContext::from_protocol_catalog(&registry),
            registry,
            target,
            surface,
        })
    }
}

impl super::ApiSnapshot {
    pub(super) fn capture_catalog(&self) -> Option<&CaptureCatalog> {
        self.capture.as_ref()?.catalog.as_deref()
    }
}

/// Prepared before the checkpoint. Both API views reuse the same generation.
#[derive(Clone, Debug)]
pub(crate) struct PublishedCapture {
    status_json: String,
    binding_json: String,
    clock: Option<CaptureClock>,
    pub(super) catalog: Option<Arc<CaptureCatalog>>,
}

impl PublishedCapture {
    pub(crate) fn prepare(
        status: &CaptureSnapshot,
        export: &str,
        clock: Option<CaptureClock>,
        catalog: Option<&Arc<CaptureCatalog>>,
    ) -> Result<Self, &'static str> {
        let mut generation = [0; 16];
        SystemRandom::new()
            .fill(&mut generation)
            .map_err(|_| "capture publication generation unavailable")?;
        let binding = CaptureBinding {
            schema_version: 1,
            generation: format!("{:032x}", u128::from_be_bytes(generation)),
            run_id: status.run_id.clone(),
            export_sha256: digest(&SHA256, export.as_bytes())
                .as_ref()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        };
        Ok(Self {
            catalog: catalog.cloned(),
            clock: clock.filter(|_| status.state == CaptureState::Running),
            status_json: serde_json::to_string(status).map_err(|_| "invalid capture status")?,
            binding_json: serde_json::to_string(&binding).map_err(|_| "invalid capture binding")?,
        })
    }

    pub(super) fn append_binding(&self, json: &mut String) {
        json.push_str(",\"capture_binding\":");
        json.push_str(&self.binding_json);
    }

    pub(super) fn append_health(&self, json: &mut String) {
        json.push_str(",\"capture\":");
        json.push_str(&self.status_json);
        self.append_binding(json);
        if let Some(ms) = self.clock.and_then(CaptureClock::sample_ms) {
            json.push_str(",\"capture_clock_ms\":");
            json.push_str(&ms.to_string());
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn fresh_clock_is_only_on_running_health_and_never_changes_the_binding() {
        let sample: Value =
            serde_json::from_str(include_str!("../../docs/examples/dns-saved-a.json")).unwrap();
        let mut snapshot: CaptureSnapshot =
            serde_json::from_value(sample["capture"].clone()).unwrap();
        let clock = CaptureClock::at_attachment().unwrap();
        let publish =
            |s: &CaptureSnapshot| PublishedCapture::prepare(s, "{}", Some(clock), None).unwrap();
        let read = |capture: &PublishedCapture| {
            let mut json = String::from("{\"ok\":true");
            capture.append_health(&mut json);
            json.push('}');
            serde_json::from_str::<Value>(&json).unwrap()
        };
        assert!(read(&publish(&snapshot)).get("capture_clock_ms").is_none());
        snapshot.state = CaptureState::Running;
        snapshot.final_accounted = false;
        let running = publish(&snapshot);
        let first = read(&running);
        std::thread::sleep(std::time::Duration::from_millis(4));
        let last = read(&running);
        assert!(
            last["capture_clock_ms"].as_u64().unwrap()
                > first["capture_clock_ms"].as_u64().unwrap()
        );
        assert_eq!(first["capture_binding"], last["capture_binding"]);
        assert_eq!(first["capture"], last["capture"]);
        let mut meta = String::new();
        running.append_binding(&mut meta);
        assert!(!meta.contains("capture_clock_ms"));
        snapshot.state = CaptureState::Failed;
        snapshot.incomplete = true;
        assert!(read(&publish(&snapshot)).get("capture_clock_ms").is_none());
    }
}
