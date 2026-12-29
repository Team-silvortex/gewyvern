use super::*;
use gewyvern_capture_contract::{CaptureBinding, CaptureSnapshot, CaptureState};
use ring::digest::{SHA256, digest};
use serde_json::Value;

fn check(snapshot: &ApiSnapshot) -> CaptureBinding {
    let name = snapshot.name.as_deref().unwrap();
    assert!(Arc::ptr_eq(
        snapshot.export_json.as_ref().unwrap(),
        &snapshot.target_snapshots[name].export_json,
    ));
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
            terminal.export_json.as_deref().unwrap().as_str()
        );
    }
    remove_temp_tree(&root);
}

#[test]
fn capture_catalog_is_shared_by_running_windows_reports_and_archive_until_restart() {
    use crate::data_api::CaptureCatalog;
    use crate::serve_runtime::{CaptureCommit, emit_rendered_with_checkpoint};
    use gewyvern::protocol_profiles::ProtocolCatalogSnapshot;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    let _lock = env_test_lock().lock().unwrap_or_else(|e| e.into_inner());
    let root = temp_dir("capture-catalog");
    let _state = EnvGuard::set("GEWY_STATE_HOME", root.join("state").to_string_lossy());
    let registry = root.join("catalog");
    let pkg = registry.join("dns/udp");
    fs::create_dir_all(&pkg).unwrap();
    let dsl = dsl_fixture_path("dns_udp_process.gewy");
    fs::copy(&dsl, pkg.join("main.gewy")).unwrap();
    let extra = registry.join("dns/extra");
    fs::create_dir_all(&extra).unwrap();
    fs::write(extra.join("main.gewy"), "template :other_template\n").unwrap();
    let revise = |alias: &str| {
        fs::write(
            extra.join("gewy.pkg"),
            format!("entry=main.gewy\nregister.protocol=dns\nregister.entry={alias}\n"),
        )
        .unwrap();
        fs::write(
            pkg.join("gewy.pkg"),
            format!("entry=main.gewy\nregister.protocol=dns\nregister.entry=udp\nregister.default=true\nregister.aliases={alias}\n"),
        ).unwrap();
    };
    let bind = || {
        CaptureCatalog::bind(
            ProtocolCatalogSnapshot::discover_in(&registry).unwrap(),
            Some("dns_udp_process"),
        )
    };
    revise("beforechange");
    let first = bind();
    assert_eq!(first.target.as_deref(), Some("scan:dns:udp"));
    let path = root.join("export.json");
    let cli = Cli::from_args(
        ["--demo", "udp", "--json", "--out", path.to_str().unwrap()].map(str::to_owned),
    )
    .unwrap();
    let binding = compile_file(&dsl).unwrap();
    let facts = run_binding_demo(binding.clone()).facts;
    let state = Arc::new(Mutex::new(Arc::new(ApiSnapshot::default())));
    let sample: Value =
        serde_json::from_str(include_str!("../../../docs/examples/dns-saved-a.json")).unwrap();
    let publish = |catalog: &Arc<CaptureCatalog>, running: bool, run_id: &str| {
        let mut session =
            RuntimeSession::start(SessionConfig::for_binding(binding.clone()).unwrap()).unwrap();
        session.ingest_batch(facts.clone());
        let mut export = session.into_export_bundle_with_context(&catalog.context);
        let mut capture: CaptureSnapshot =
            serde_json::from_value(sample["capture"].clone()).unwrap();
        capture.run_id = run_id.into();
        capture.kernel.matched = export.facts.len() as u64;
        capture.received = capture.kernel.matched;
        capture.retained = capture.received;
        if running {
            capture.state = CaptureState::Running;
            capture.final_accounted = false;
        }
        export.capture = Some(capture);
        emit_rendered_with_checkpoint(
            &cli,
            || -> &'static str { panic!("rediscovered target during capture") },
            &export,
            false,
            Some(&state),
            CaptureCommit {
                catalog: Some(catalog),
                ..Default::default()
            },
            |err| panic!("archive failed: {err}"),
        )
        .unwrap();
        state.lock().unwrap().clone()
    };
    let a = publish(&first, true, "catalog-a");
    revise("afterchange");
    let b = publish(&first, false, "catalog-a");
    let next = bind();
    assert_eq!(
        api_response_for_request("/v1/protocols/dns/entries/afterchange/surface.json", &b).0,
        404
    );
    let c = publish(&next, true, "catalog-b");
    let read = |path: &str, s: &ApiSnapshot| {
        let (code, _, body) = api_response_for_request(path, s);
        assert_eq!(code, 200, "{path}: {body}");
        body.into_owned()
    };
    for path in [
        "/v1/protocols",
        "/v1/protocols/dns",
        "/v1/protocols/dns/entries/udp/surface.json",
        "/v1/latest/targets/scan:dns:udp/protocol-surface.json",
        "/v1/latest/targets/scan:dns:udp/report.json",
        "/v1/latest/targets/scan:dns:udp/protocol-reading.json",
        "/v1/latest/export.json",
    ] {
        for s in [&a, &b] {
            assert!(read(path, s).contains("beforechange"), "{path}");
        }
        assert!(read(path, &c).contains("afterchange"), "{path}");
    }
    assert_eq!(
        api_response_for_request("/v1/protocols/afterchange", &b).0,
        404
    );
    assert_eq!(
        api_response_for_request("/v1/protocols/beforechange", &c).0,
        404
    );
    assert_eq!(api_response_for_request("/v1/protocols/http", &b).0, 404);
    assert_eq!(
        api_response_for_request("/v1/protocols/afterchange", &c).0,
        200
    );
    for dir in [
        root.join("state/latest/api/v1/latest"),
        root.join(format!("state/history/api/v1/{}", b.updated_unix_ms)),
    ] {
        assert_eq!(
            fs::read_to_string(dir.join("protocols.json")).unwrap(),
            read("/v1/protocols", &b)
        );
        assert_eq!(
            fs::read_to_string(dir.join("protocol-clusters.json")).unwrap(),
            read("/v1/protocol-clusters", &b)
        );
    }
    remove_temp_tree(&root);
}
