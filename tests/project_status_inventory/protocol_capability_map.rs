use std::collections::BTreeSet;
use std::path::Path;

use gewyvern::project_status::{StatusCatalog, default_catalog_path};
use gewyvern::protocol_profiles::validate_protocol_registry_dir;
use serde::Deserialize;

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
