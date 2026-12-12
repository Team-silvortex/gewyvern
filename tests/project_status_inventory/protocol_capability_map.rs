use std::collections::BTreeSet;
use std::path::Path;

use gewyvern::project_status::{StatusCatalog, default_catalog_path};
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
    let tcp = tensor
        .cells
        .iter()
        .find(|c| c.id == "gewyvern-core/linux-ebpf/scoped-tcp-observers")
        .unwrap();
    let mut commands = BTreeSet::new();
    for record in load().records {
        assert!(!record.observed.trim().is_empty() && !record.limit.trim().is_empty());
        match record.route {
            Route::ScopedTcp => {
                let command = record
                    .surface
                    .expect("scoped TCP requires an operator command");
                assert!(
                    commands.insert(command.clone()),
                    "duplicate command: {command}"
                );
            }
            Route::ProductUdp => assert_eq!(record.surface.as_deref(), Some("--capture-udp-port")),
            Route::ValidationPeer | Route::FixtureIr => assert!(record.surface.is_none()),
        }
        assert!(
            !record.evidence.is_empty(),
            "no evidence for {:?}",
            record.families
        );
        for evidence in record.evidence {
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
                let data = std::fs::read(root.join(relative))
                    .unwrap_or_else(|err| panic!("{evidence}: {err}"));
                let proof: serde_json::Value = serde_json::from_slice(&data).unwrap();
                assert!(proof.get("schema_version").is_some(), "{evidence}");
            }
        }
    }
    assert_eq!(commands, tcp.contract.surfaces.iter().cloned().collect());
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
fn packaged_mdns_evidence_reconstructs_each_original_summary() {
    let evidence: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/gewyvern_mdns_ci108_linux_x86_64_20261212.json"
    ))
    .unwrap();
    let baseline: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/gewyvern_mdns_avahi_linux_x86_64_20261207.json"
    ))
    .unwrap();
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
    let installed: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/gewyvern_mdns_ci108_linux_x86_64_20261212.json"
    ))
    .unwrap();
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
fn http_package_reports_distinguish_prefixes_from_completed_exchanges() {
    let evidence: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/gewyvern_http_status_ci108_linux_x86_64_20261212.json"
    ))
    .unwrap();
    check_product_reports(&evidence);
    let runs = &evidence["report"]["common_cases"];
    for mode in ["caddy", "prefix", "incomplete"] {
        let run = &runs[mode];
        assert_eq!(run["exit"], if mode == "incomplete" { 3 } else { 0 });
        assert_eq!(run["incomplete"], mode == "incomplete");
        assert_eq!(run["private_fields_absent"], true);
        assert_eq!(run["zero_counters"], true);
        assert_eq!(run["detached"], true);
    }
    let real = &runs["caddy"]["cases"];
    assert_eq!(
        real["reuse-ok-first"]["client_statuses"],
        serde_json::json!([200, 503, 404])
    );
    assert_eq!(
        real["reuse-error-first"]["client_statuses"],
        serde_json::json!([503, 200])
    );
    for row in real.as_object().unwrap().values() {
        assert_eq!(row["status"], row["client_statuses"][0]);
    }
    let short = &runs["incomplete"]["cases"];
    let prefix = &runs["prefix"]["cases"];
    for (before, after, end) in [
        ("cut-before-space", "cut-after-prefix", "eof"),
        ("reset-before-space", "reset-after-prefix", "reset"),
    ] {
        assert_eq!(short[before]["close"], end);
        assert_eq!(short[before]["client_bytes"], 12);
        assert_eq!(short[before]["outcome"], "incomplete_prefix");
        assert_eq!(short[before].get("status"), Some(&Value::Null));
        assert_eq!(prefix[after]["close"], end);
        assert_eq!(prefix[after]["client_bytes"], 13);
        assert_eq!(prefix[after]["status"], 502);
    }
    assert_eq!(short["fresh-after-eof"]["status"], 201);
    assert_eq!(prefix["interim"]["status"], 103);
    assert_eq!(prefix["cut-in-body"]["status"], 200);
}

#[test]
fn workspace_http_sequences_keep_the_package_default_and_only_complete_frames() {
    let evidence: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/gewyvern_http_sequence_linux_x86_64_20261212.json"
    ))
    .unwrap();
    let previous: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/gewyvern_http_status_ci108_linux_x86_64_20261212.json"
    ))
    .unwrap();
    let report = &evidence["report"];
    assert_eq!(
        evidence["checks"]["summary_sha256"],
        report_hash(report.clone())
    );
    assert_eq!(
        report["cases"]["default"],
        previous["report"]["common_cases"]
    );
    let runs = &report["cases"]["sequence"];
    for mode in [
        "caddy",
        "framing",
        "capacity",
        "prefix",
        "incomplete",
        "boundaries",
    ] {
        let run = &runs[mode];
        let partial = !matches!(mode, "caddy" | "framing");
        assert_eq!(run["exit"], if partial { 3 } else { 0 });
        assert_eq!(run["incomplete"], partial);
        for check in ["zero_counters", "private_fields_absent", "detached"] {
            assert_eq!(run[check], true, "{mode}: {check}");
        }
    }
    let real = &runs["caddy"]["cases"];
    for (key, client) in previous["report"]["common_cases"]["caddy"]["cases"]
        .as_object()
        .unwrap()
    {
        assert_eq!(real[key]["statuses"], client["client_statuses"]);
        assert_eq!(real[key]["statuses"], real[key]["client_statuses"]);
    }
    let split = &runs["framing"]["cases"]["split"];
    assert_eq!(split["confirmed_splits"], 5);
    assert_eq!(split["statuses"], serde_json::json!([200, 204]));
    let prefix = &runs["prefix"]["cases"];
    assert_eq!(prefix["interim"]["statuses"], serde_json::json!([103, 503]));
    assert_eq!(prefix["cut-in-body"]["statuses"], serde_json::json!([]));
    let limits = &runs["capacity"]["cases"];
    let full = &limits["overflow"];
    let received = full["client_statuses"].as_array().unwrap();
    assert_eq!(received.len(), 33);
    assert_eq!(full["outcome"], "limit_reached");
    assert_eq!(full["statuses"], serde_json::json!(received[..32]));
    assert_eq!(limits["exactly-32"]["outcome"], "framed");
    assert_eq!(
        limits["fresh-after-limit"]["statuses"],
        serde_json::json!([503, 200])
    );
    let boundaries = &runs["boundaries"]["cases"];
    assert_eq!(
        boundaries["short-second"]["statuses"],
        serde_json::json!([204])
    );
    assert_eq!(boundaries["only-interim"]["outcome"], "awaiting_final");
    assert_eq!(
        boundaries["split-transfer"]["outcome"],
        "unsupported_framing"
    );
    assert_eq!(boundaries["duplicate"]["outcome"], "malformed_frame");
}

#[test]
fn dns_comparison_uses_the_verified_packages_and_preserves_each_report() {
    let evidence: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/gewyvern_dns_ci108_linux_x86_64_20261212.json"
    ))
    .unwrap();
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
    let evidence: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/gewyvern_snmp_ci108_linux_x86_64_20261212.json"
    ))
    .unwrap();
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
