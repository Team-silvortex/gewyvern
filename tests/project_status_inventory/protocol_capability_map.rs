use std::collections::BTreeSet;
use std::path::Path;

use gewyvern::project_status::{EvidenceKind, EvidenceState, StatusCatalog, default_catalog_path};
use gewyvern::protocol_profiles::validate_protocol_registry_dir;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Map {
    schema_version: u32,
    baseline: String,
    review_at: String,
    registry_entries: usize,
    records: Vec<Record>,
    needs_audit: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Route {
    ScopedTcp,
    ProductUdp,
    ValidationPeer,
    FixtureIr,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    families: BTreeSet<String>,
    route: Route,
    surface: Option<String>,
    observed: String,
    limit: String,
    evidence: Vec<String>,
}

#[path = "http/mod.rs"]
mod http;

fn read_json(relative: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let data = std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
    serde_json::from_slice(&data).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn load() -> Map {
    serde_json::from_str(include_str!(
        "../../project/status/protocol-capability-map.json"
    ))
    .unwrap()
}

#[test]
fn every_registered_family_has_an_explicit_disposition() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let registry =
        validate_protocol_registry_dir(root.join("protocols").to_str().unwrap()).unwrap();
    let map = load();
    assert_eq!(map.schema_version, 1);
    assert_ne!(map.baseline, map.review_at);
    assert_eq!(
        registry.len(),
        map.registry_entries,
        "refresh the entry count"
    );
    let registered = registry
        .into_iter()
        .map(|p| p.protocol)
        .collect::<BTreeSet<_>>();
    let mut classified = BTreeSet::new();
    for record in map.records {
        assert!(!record.families.is_empty());
        classified.extend(record.families);
    }
    for family in map.needs_audit {
        assert!(
            classified.insert(family.clone()),
            "{family}: duplicate or already reviewed"
        );
    }
    assert_eq!(
        registered, classified,
        "review new families and remove retired names"
    );
}

#[test]
fn evidence_and_product_entry_points_match_the_claimed_routes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tensor = StatusCatalog::load(default_catalog_path()).unwrap();
    let cell = |id: &str| {
        tensor
            .cells
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("missing {id}"))
    };
    let tcp = cell("gewyvern-core/linux-ebpf/scoped-tcp-observers");
    let udp = cell("gewyvern-core/linux-ebpf/product-udp-observers");
    let peer = cell("gewyvern-core/linux-ebpf/linux-attach");
    let runtime = cell("gewyvern-core/runtime-evidence/evidence-reconstruction");
    let mut commands = BTreeSet::new();
    let mut udp_families = BTreeSet::new();
    for record in load().records {
        assert!(!record.observed.trim().is_empty() && !record.limit.trim().is_empty());
        let owner = match record.route {
            Route::ScopedTcp => {
                let command = record
                    .surface
                    .expect("scoped TCP requires an operator command");
                assert!(
                    commands.insert(command.clone()),
                    "duplicate command: {command}"
                );
                tcp
            }
            Route::ProductUdp => {
                assert_eq!(record.surface.as_deref(), Some("--capture-udp-port"));
                udp_families.extend(record.families.iter().cloned());
                udp
            }
            Route::ValidationPeer => {
                assert!(record.surface.is_none());
                peer
            }
            Route::FixtureIr => {
                assert!(record.surface.is_none());
                runtime
            }
        };
        assert!(
            !record.evidence.is_empty(),
            "no evidence for {:?}",
            record.families
        );
        for evidence in record.evidence {
            assert!(
                owner.evidence.iter().any(|e| e.path == evidence
                    && e.kind == EvidenceKind::Test
                    && e.state == EvidenceState::Present
                    && e.inventory.is_none()),
                "{} missing route evidence: {evidence}",
                owner.id
            );
            let relative = Path::new(&evidence);
            if matches!(record.route, Route::FixtureIr) {
                assert_eq!(
                    relative.parent(),
                    Some(Path::new("tests/protocol_runtime_cases")),
                    "{evidence}"
                );
                assert_eq!(relative.extension().and_then(|e| e.to_str()), Some("rs"));
                assert!(root.join(relative).is_file(), "{evidence}");
            } else {
                assert_eq!(
                    relative.parent(),
                    Some(Path::new("docs/fixtures")),
                    "{evidence}"
                );
                assert_eq!(relative.extension().and_then(|e| e.to_str()), Some("json"));
                let proof = read_json(&evidence);
                assert!(proof.get("schema_version").is_some(), "{evidence}");
            }
        }
    }
    assert_eq!(commands, tcp.contract.surfaces.iter().cloned().collect());
    assert_eq!(
        udp_families,
        udp.contract.surfaces.iter().cloned().collect()
    );
}

fn report_hash(mut report: Value) -> String {
    use ring::digest::{SHA256, digest};

    report.sort_all_objects();
    digest(&SHA256, &serde_json::to_vec_pretty(&report).unwrap())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn syslog_udp_proof_separates_sample_coverage_from_loss_and_delivery() {
    let evidence = read_json("docs/fixtures/gewyvern_syslog_udp_linux_x86_64_20261213.json");
    let report = &evidence["report"];
    for mode in ["full", "summary"] {
        let run = &report[mode];
        assert_eq!(run["receiver_datagrams"], 8);
        for field in ["matched", "received", "retained"] {
            assert_eq!(run[field], run["receiver_datagrams"]);
        }
        assert_eq!(run["loss"], false);
        for field in ["reconciles", "final_accounted", "detached"] {
            assert_eq!(run[field], true);
        }
    }
    let full = &report["full"];
    assert_eq!(full["prefixes_matched"], full["retained"]);
    assert_eq!(full["operation"], "syslog_udp_message");
    let summary = &report["summary"];
    assert_eq!(summary["fixture_marker_present"], false);
    assert_eq!(summary["primary_failure_mode"], "none");
    let counts = &summary["syslog_udp_counts"];
    let recognized =
        counts["rfc5424_headers"].as_u64().unwrap() + counts["bsd_headers"].as_u64().unwrap();
    assert_eq!(full["message_stages"], recognized);
    assert_eq!(
        counts["outbound_datagrams"],
        recognized + counts["unclassified"].as_u64().unwrap()
    );
    assert_eq!(counts["outbound_datagrams"], summary["retained"]);
    assert_eq!(counts["partial_samples"], 2);
    assert_eq!(
        counts["severity_counts"],
        serde_json::json!([0, 0, 0, 1, 0, 4, 0, 1])
    );
}

#[test]
fn packaged_mdns_evidence_reconstructs_each_original_summary() {
    let evidence: Value = read_json("docs/fixtures/gewyvern_mdns_ci108_linux_x86_64_20261212.json");
    let baseline: Value = read_json("docs/fixtures/gewyvern_mdns_avahi_linux_x86_64_20261207.json");
    let common = &evidence["common_summary"];
    assert_eq!(
        common["package_main_sha256"],
        baseline["package_main_sha256"]
    );
    let cases = common["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 5);
    for (i, case) in cases.iter().enumerate() {
        assert_eq!(case["cli_exit"], 0);
        assert_eq!(case["detached"], true);
        assert_eq!(case["final_accounted"], true);
        assert_eq!(case["loss"], false);
        for (key, expected) in baseline["cases"][i].as_object().unwrap() {
            assert_eq!(&case[key], expected, "case {i}: {key}");
        }
    }

    // The fixture stores identical fields just once. Rebuild each original
    // pretty-printed report before checking its independently recorded hash.
    for origin in ["deb", "rpm", "workspace"] {
        let run = &evidence["runs"][origin];
        if origin != "workspace" {
            assert_eq!(run["install_smoke"]["family"], origin);
            assert_eq!(run["install_smoke"]["status"], "ok");
        }
        let mut report = common.clone();
        report["cli_origin"] = origin.into();
        report["cli_sha256"] = run["cli_sha256"].clone();
        assert_eq!(run["summary_sha256"], report_hash(report), "{origin}");
    }
}

fn check_product_reports(evidence: &Value) {
    let installed: Value =
        read_json("docs/fixtures/gewyvern_mdns_ci108_linux_x86_64_20261212.json");
    assert_eq!(evidence["ci"], installed["ci"]);
    let report = &evidence["report"];
    let checks = &evidence["checks"];
    assert_eq!(checks["summary_sha256"], report_hash(report.clone()));
    let cases = &report["common_cases"];
    for origin in ["workspace", "deb", "rpm"] {
        let product = &report["products"][origin];
        assert_eq!(
            product.get("entries"),
            report["products"]["workspace"].get("entries")
        );
        if origin != "workspace" {
            let run = &installed["runs"][origin];
            assert_eq!(product["cli_sha256"], run["cli_sha256"]);
            assert_eq!(
                evidence["packages"][origin],
                run["install_smoke"]["artifact_sha256"]
            );
        }
        let individual = serde_json::json!({"product":product, "cases":cases});
        assert_eq!(
            checks["product_summary_sha256"][origin],
            report_hash(individual),
            "{origin}"
        );
    }
}

#[test]
fn dns_comparison_uses_the_verified_packages_and_preserves_each_report() {
    let evidence: Value = read_json("docs/fixtures/gewyvern_dns_ci108_linux_x86_64_20261212.json");
    check_product_reports(&evidence);
    let cases = &evidence["report"]["common_cases"];
    for case in ["a", "nodata", "nxdomain", "tc-only"] {
        let error = &cases["error"][case];
        assert_eq!(error["dig"], cases[case]["dig"]);
        assert_eq!(
            error["udp"]["protocol_ir"],
            if case == "nxdomain" {
                serde_json::json!(["dns_error"])
            } else {
                serde_json::json!([])
            }
        );
    }
    assert_eq!(cases["fallback"]["udp"], cases["tc-only"]["udp"]);
    assert!(cases["tc-only"]["tcp"].is_null());
    assert!(cases["direct"]["udp"].is_null());
    assert_eq!(cases["fallback"]["tcp"], cases["direct"]["tcp"]);
}

#[test]
fn snmp_package_control_and_workspace_counts_remain_distinct() {
    let evidence: Value = read_json("docs/fixtures/gewyvern_snmp_ci108_linux_x86_64_20261212.json");
    check_product_reports(&evidence);
    let report = &evidence["report"];
    let cases = &report["common_cases"];
    let counts = &report["products"]["workspace"]["snmp_response_counts"];
    assert_eq!(counts["no-such-name"]["error_status_pdus"], 1);
    assert_eq!(counts["no-such-object"]["no_such_object_bindings"], 1);
    assert_eq!(counts["timeout-only"]["response_pdus"], 0);
    assert_eq!(counts["timeout-recovery"]["response_pdus"], 1);
    assert_eq!(cases["timeout-recovery"]["requests"], 2);
    assert_eq!(
        cases["timeout-only"]["summary_only"]["primary_failure_mode"],
        "no_response"
    );
    for origin in ["deb", "rpm"] {
        assert_eq!(
            report["products"][origin].get("snmp_response_counts"),
            Some(&Value::Null)
        );
    }
    // Reconstruct the control without pretending the original packages had the new field.
    let mut control = report.clone();
    for product in control["products"].as_object_mut().unwrap().values_mut() {
        product
            .as_object_mut()
            .unwrap()
            .remove("snmp_response_counts");
    }
    control["products"]["workspace"]["cli_sha256"] =
        evidence["control"]["workspace_cli_sha256"].clone();
    assert_eq!(evidence["control"]["summary_sha256"], report_hash(control));
}
