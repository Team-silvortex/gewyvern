use super::*;
use gewyvern_capture_contract::{CaptureBinding, CaptureSnapshot, CaptureState};
use ring::digest::{SHA256, digest};
use serde_json::Value;

fn check(snapshot: &ApiSnapshot) -> CaptureBinding {
    let read = |path| {
        let (code, _, body) = api_response_for_request(path, snapshot);
        assert_eq!(code, 200);
        body
    };
    let health: Value = serde_json::from_str(&read("/health")).unwrap();
    let meta: Value = serde_json::from_str(&read("/v1/latest/meta")).unwrap();
    let bytes = read("/v1/latest/export.json");
    let export: Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(health["capture"], export["capture"]);
    assert_eq!(health["capture_binding"], meta["capture_binding"]);
    assert!(health.get("capture_clock_ms").is_none());
    assert!(meta.get("capture_clock_ms").is_none());
    let binding: CaptureBinding = serde_json::from_value(meta["capture_binding"].clone()).unwrap();
    assert!(binding.valid());
    assert_eq!(binding.run_id, export["capture"]["run_id"]);
    let sha256: String = digest(&SHA256, bytes.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(binding.export_sha256, sha256);
    binding
}

#[test]
fn capture_publications_pin_one_generation_across_routes_and_archive() {
    let _lock = env_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    let root = temp_dir("capture-binding");
    fs::create_dir(&root).unwrap();
    let _state = EnvGuard::set("GEWY_STATE_HOME", root.join("state").to_string_lossy());
    let path = root.join("export.json");
    let cli = Cli::from_args(
        ["--demo", "udp", "--json", "--out", path.to_str().unwrap()].map(str::to_owned),
    )
    .unwrap();
    let binding = compile_file(&dsl_fixture_path("dns_udp_process.gewy")).unwrap();
    let mut export = annotate_export_trust(run_binding_demo(binding), &cli);
    let sample: Value =
        serde_json::from_str(include_str!("../../../docs/examples/dns-saved-a.json")).unwrap();
    let mut status: CaptureSnapshot = serde_json::from_value(sample["capture"].clone()).unwrap();
    status.kernel.matched = export.facts.len() as u64;
    status.received = status.kernel.matched;
    status.retained = status.received;
    let state = Arc::new(Mutex::new(Arc::new(ApiSnapshot::default())));
    let publish = |export: &gewyvern::export::ExportBundle| {
        crate::serve_runtime::emit_rendered(&cli, "dns", export, false, Some(&state)).unwrap();
        state.lock().unwrap().clone()
    };
    let mut running = status.clone();
    running.state = CaptureState::Running;
    running.final_accounted = false;
    export.capture = Some(running);
    let first = publish(&export);
    let first_id = check(&first);
    let mut repeated = (*publish(&export)).clone();
    repeated.updated_unix_ms = first.updated_unix_ms;
    let repeated_id = check(&repeated);
    assert_eq!(first_id.export_sha256, repeated_id.export_sha256);
    assert_ne!(first_id.generation, repeated_id.generation);
    assert!(!root.join("state/history").exists());

    export.capture = Some(status);
    let terminal = publish(&export);
    let last = check(&terminal);
    assert_eq!(first_id, check(&first));
    assert_eq!(last.run_id, first_id.run_id);
    assert_ne!(last.export_sha256, first_id.export_sha256);
    for dir in [
        root.join("state/latest/api/v1/latest"),
        root.join(format!("state/history/api/v1/{}", terminal.updated_unix_ms)),
    ] {
        let meta: Value =
            serde_json::from_slice(&fs::read(dir.join("meta.json")).unwrap()).unwrap();
        assert_eq!(
            meta["capture_binding"],
            serde_json::to_value(&last).unwrap()
        );
        assert_eq!(
            fs::read_to_string(dir.join("export.json")).unwrap(),
            terminal.export_json.as_deref().unwrap()
        );
    }
    remove_temp_tree(&root);
}
