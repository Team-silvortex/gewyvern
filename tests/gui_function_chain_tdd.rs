use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "gui_function_chain_tdd/desktop_channel.rs"]
mod desktop_channel;
#[path = "gui_function_chain_tdd/product_receipts.rs"]
mod product_receipts;

use gewyvern::gui_function_chain::{
    GUI_FUNCTION_CHAIN_SCHEMA_VERSION, GuiCoverageState, GuiFunctionChainCatalog,
    GuiOperationAudience, GuiOperationOwner, GuiSurfaceLifecycle, default_gui_function_chain_path,
    lese::{INVENTORY_PATH, LeseInventory},
};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn load_catalog() -> GuiFunctionChainCatalog {
    GuiFunctionChainCatalog::load(default_gui_function_chain_path(root()))
        .expect("GUI function-chain catalog must decode")
}

#[test]
fn product_automation_evidence_tracks_adapter_routing_native_commit_and_publication() {
    let catalog = load_catalog();
    catalog.validate(root()).unwrap();
    let chain = catalog
        .chains
        .iter()
        .find(|c| c.id == "product-leselang-automation")
        .unwrap();
    let coverage = chain
        .coverage
        .iter()
        .find(|c| c.surface == "avalonia-desktop")
        .unwrap();
    for (path, contains) in [
        (
            "crates/leselang-command/src/reference_settlement.rs",
            "host.publish_completed(image, authoritative)",
        ),
        (
            "crates/leserpent-vm/src/successor.rs",
            "self.0.journal.record_completed(image, proposed)",
        ),
        (
            "crates/leserpent-vm/src/successor.rs",
            "self.0.journal.acknowledge_dispatch(lease, now_ms, proposed)",
        ),
        (
            "crates/leserpent-vm/src/successor.rs",
            "self.visible_step(&image.token, authoritative)",
        ),
    ] {
        assert!(
            coverage
                .evidence
                .iter()
                .any(|e| e.stage == "persistence" && e.path == path && e.contains == contains),
            "{path}: {contains}"
        );
    }
}

fn ids_for_owner(catalog: &GuiFunctionChainCatalog, owner: GuiOperationOwner) -> BTreeSet<&str> {
    catalog
        .operations
        .iter()
        .filter(|operation| operation.owner == owner)
        .map(|operation| operation.id.as_str())
        .collect()
}

fn domain_enum_operation_ids(enum_name: &str) -> BTreeSet<String> {
    let source = fs::read_to_string(root().join("crates/leserpent-domain/src/lib.rs"))
        .expect("Leserpent domain source must be readable");
    enum_operation_ids(&source, enum_name)
}

fn enum_operation_ids(source: &str, enum_name: &str) -> BTreeSet<String> {
    let declaration = format!("pub enum {enum_name} {{");
    let start = source
        .find(&declaration)
        .unwrap_or_else(|| panic!("{enum_name} declaration must exist"));
    let mut depth = 0i32;
    let mut variants = BTreeSet::new();
    for line in source[start..].lines() {
        let trimmed = line.trim();
        if depth == 1
            && trimmed
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_uppercase)
        {
            let variant = trimmed
                .split(|character: char| {
                    character == '{'
                        || character == '('
                        || character == ','
                        || character.is_whitespace()
                })
                .next()
                .expect("variant line must have a name");
            variants.insert(camel_to_kebab(variant));
        }
        depth += line.matches('{').count() as i32;
        depth -= line.matches('}').count() as i32;
        if depth == 0 && line.contains('}') {
            break;
        }
    }
    assert!(!variants.is_empty(), "{enum_name} must declare variants");
    variants
}

fn camel_to_kebab(value: &str) -> String {
    let mut result = String::with_capacity(value.len() + 8);
    for (index, character) in value.chars().enumerate() {
        if index > 0 && character.is_ascii_uppercase() {
            result.push('-');
        }
        result.push(character.to_ascii_lowercase());
    }
    result
}

#[test]
fn gui_function_chain_catalog_is_complete_and_source_anchored() {
    let catalog = load_catalog();
    catalog.validate(root()).unwrap_or_else(|errors| {
        panic!(
            "GUI function-chain catalog is invalid:\n{}",
            errors.join("\n")
        )
    });

    assert_eq!(catalog.schema_version, GUI_FUNCTION_CHAIN_SCHEMA_VERSION);
    assert_eq!(catalog.release_line, "2.0");
    assert_eq!(catalog.as_of, "2027-01-01");
    assert_eq!(catalog.operations.len(), 35);
    assert_eq!(catalog.chains.len(), 11);

    assert_eq!(
        ids_for_owner(&catalog, GuiOperationOwner::DomainCommand),
        domain_enum_operation_ids("Command")
            .iter()
            .map(String::as_str)
            .collect()
    );
    assert_eq!(
        ids_for_owner(&catalog, GuiOperationOwner::DomainQuery),
        domain_enum_operation_ids("Query")
            .iter()
            .map(String::as_str)
            .collect()
    );
    assert_eq!(
        ids_for_owner(&catalog, GuiOperationOwner::Protocol),
        BTreeSet::from([
            "authority-writer-claim",
            "bootstrap-handoff",
            "bootstrap-session-bind",
            "deployment-receipt",
            "health",
            "orchestra-cancel",
            "orchestra-delete",
            "orchestra-delete-command",
            "orchestra-history",
            "orchestra-persist",
            "orchestra-plan-catalog",
            "orchestra-replay-checkpoint",
            "orchestra-replay-horizon",
            "orchestra-retry",
            "orchestra-run",
            "runtime-unregister",
            "runtime-unregistration-receipt",
        ])
    );
    assert_eq!(
        ids_for_owner(&catalog, GuiOperationOwner::Product),
        BTreeSet::from([
            "daemon-retire",
            "gewyvern-provision",
            "gewyvern-retire",
            "leselang-export",
            "reverse-daemon-bootstrap",
            "rust-web-console",
            "ui-presentation",
        ])
    );

    let release_operations = catalog
        .chains
        .iter()
        .filter(|chain| chain.release_required)
        .flat_map(|chain| chain.operations.iter().map(String::as_str))
        .collect::<BTreeSet<_>>();
    assert!(catalog.operations.iter().all(|operation| {
        operation.audience != GuiOperationAudience::Operator
            || release_operations.contains(operation.id.as_str())
    }));
}

#[test]
fn gui_summary_separates_product_closure_from_renderer_conformance() {
    let summary = load_catalog().summary();
    assert_eq!(summary.operation_count, 35);
    assert_eq!(summary.chain_count, 11);
    assert_eq!(summary.target_score, 100);

    let avalonia = summary
        .surfaces
        .iter()
        .find(|surface| surface.id == "avalonia-desktop")
        .expect("Avalonia target summary must exist");
    assert_eq!(avalonia.lifecycle, GuiSurfaceLifecycle::Target);
    assert_eq!(avalonia.score, 100);
    assert_eq!(avalonia.required_chain_count, 10);
    assert_eq!(avalonia.closed, 10);
    assert_eq!(avalonia.partial, 0);
    assert_eq!(avalonia.conformance_only, 0);
    assert_eq!(avalonia.absent, 0);
    assert!(avalonia.gaps.is_empty());

    let rust_web = summary
        .surfaces
        .iter()
        .find(|surface| surface.id == "rust-web")
        .expect("Rust Web target summary must exist");
    assert_eq!(rust_web.lifecycle, GuiSurfaceLifecycle::Target);
    assert_eq!(rust_web.score, 100);
    assert_eq!(rust_web.closed, 1);
    assert_eq!(rust_web.partial, 0);
    assert_eq!(rust_web.absent, 0);
    assert!(rust_web.gaps.is_empty());

    let bridge = summary
        .surfaces
        .iter()
        .find(|surface| surface.id == "web-1x")
        .expect("Web bridge summary must exist");
    assert_eq!(bridge.lifecycle, GuiSurfaceLifecycle::Bridge);
    assert_eq!(bridge.score, 100);
    assert_eq!(bridge.closed, 5);
    assert!(bridge.gaps.is_empty());
}

#[test]
fn gui_summary_returns_zero_when_no_target_surface_is_present() {
    let mut catalog = load_catalog();
    for surface in &mut catalog.surfaces {
        surface.lifecycle = GuiSurfaceLifecycle::Bridge;
    }

    assert_eq!(catalog.summary().target_score, 0);
}

#[test]
fn closed_claims_require_every_stage_and_nonclosed_claims_require_a_gap() {
    let mut catalog = load_catalog();
    let fleet = catalog
        .chains
        .iter_mut()
        .find(|chain| chain.id == "fleet-observation")
        .unwrap();
    let avalonia = fleet
        .coverage
        .iter_mut()
        .find(|coverage| coverage.surface == "avalonia-desktop")
        .unwrap();
    avalonia
        .evidence
        .retain(|evidence| evidence.stage != "transport");
    let errors = catalog
        .validate(root())
        .expect_err("a closed chain with a missing stage must be rejected")
        .join("\n");
    assert!(errors.contains("lacks 'transport' evidence"));

    let mut catalog = load_catalog();
    let rust_web = catalog
        .chains
        .iter_mut()
        .find(|chain| chain.id == "rust-web-self-host")
        .unwrap();
    let coverage = rust_web
        .coverage
        .iter_mut()
        .find(|c| c.surface == "rust-web")
        .unwrap();
    assert_eq!(coverage.state, GuiCoverageState::Closed);
    coverage.state = GuiCoverageState::Partial;
    coverage.gap = None;
    let errors = catalog
        .validate(root())
        .expect_err("a non-closed chain without a gap must be rejected")
        .join("\n");
    assert!(errors.contains("must explain its gap"));
}

#[test]
fn evidence_anchors_cannot_escape_or_drift() {
    let mut catalog = load_catalog();
    catalog.operations[0].definition.path = "../outside".to_string();
    let errors = catalog
        .validate(root())
        .expect_err("repository escape must be rejected")
        .join("\n");
    assert!(errors.contains("must stay inside the repository"));

    let mut catalog = load_catalog();
    catalog.operations[0].definition.contains = "definitely-not-a-real-variant".to_string();
    let errors = catalog
        .validate(Path::new(env!("CARGO_MANIFEST_DIR")))
        .expect_err("a drifted source anchor must be rejected")
        .join("\n");
    assert!(errors.contains("anchor is missing"));
}

#[test]
fn gui_catalog_loader_rejects_oversized_files() {
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock must follow the Unix epoch")
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "gewyvern-gui-chain-oversized-{}-{nonce}.json",
        std::process::id()
    ));
    let file = fs::File::create(&path).expect("oversized catalog must be created");
    file.set_len(2 * 1024 * 1024)
        .expect("oversized catalog length must be set");

    let error =
        GuiFunctionChainCatalog::load(&path).expect_err("oversized GUI catalog must be rejected");

    assert!(error.contains("cannot read GUI function-chain catalog"));
    fs::remove_file(path).expect("oversized catalog must be removed");
}

#[cfg(unix)]
#[test]
fn gui_catalog_loader_rejects_symlinks() {
    use std::os::unix::fs::symlink;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock must follow the Unix epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "gewyvern-gui-chain-catalog-symlink-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir_all(&root).expect("catalog sandbox must be created");
    let target = root.join("target.json");
    let link = root.join("catalog.json");
    fs::write(&target, "{}").expect("catalog target must be written");
    symlink(&target, &link).expect("catalog symlink must be created");

    let error =
        GuiFunctionChainCatalog::load(&link).expect_err("GUI catalog symlink must be rejected");

    assert!(error.contains("cannot read GUI function-chain catalog"));
    fs::remove_dir_all(root).expect("catalog sandbox must be removed");
}

#[cfg(unix)]
#[test]
fn evidence_anchors_cannot_escape_through_an_intermediate_symlink() {
    use std::os::unix::fs::symlink;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock must follow the Unix epoch")
        .as_nanos();
    let sandbox = std::env::temp_dir().join(format!(
        "gewyvern-gui-chain-symlink-{}-{nonce}",
        std::process::id()
    ));
    let repository = sandbox.join("repository");
    let outside = sandbox.join("outside");
    fs::create_dir_all(&repository).expect("temporary repository must be created");
    fs::create_dir_all(&outside).expect("temporary outside directory must be created");
    fs::write(outside.join("evidence.txt"), "trusted anchor")
        .expect("outside evidence must be written");
    symlink(&outside, repository.join("evidence-link"))
        .expect("intermediate symlink must be created");

    let mut catalog = load_catalog();
    catalog.operations[0].definition.path = "evidence-link/evidence.txt".to_string();
    catalog.operations[0].definition.contains = "trusted anchor".to_string();
    let errors = catalog
        .validate(&repository)
        .expect_err("an intermediate symlink escape must be rejected")
        .join("\n");
    assert!(errors.contains("resolves outside the repository"));

    fs::remove_dir_all(&sandbox).expect("temporary symlink sandbox must be removed");
}

fn lese_inventory() -> serde_json::Value {
    let source = fs::read_to_string(root().join(INVENTORY_PATH)).unwrap();
    serde_json::from_str(&source).unwrap()
}

const HUMAN_REQUESTS: [(&str, &str); 10] = [
    ("hub-close", "hub.request_close"),
    ("account-sign-in", "account.request_sign_in"),
    ("account-cancel-sign-in", "account.request_cancel_sign_in"),
    ("account-sign-out", "account.request_sign_out"),
    ("review-save", "review.request_save"),
    ("review-restore", "review.request_restore"),
    ("review-forget", "review.request_forget"),
    ("review-set-key", "review.request_set_key"),
    ("review-generate", "review.request_generate"),
    ("review-approve", "review.request_approve"),
];

// Action, window entry, and the VM regression's string value (None means no argument).
const REVIEW_PROTOCOL_ACTIONS: [(&str, &str, Option<&str>); 8] = [
    (
        "review-protocol",
        "protocolMode.SelectionChanged +=",
        Some("dns"),
    ),
    ("review-pick-report", "slot.Pick.Click +=", Some("report")),
    ("review-clear-report", "slot.Clear.Click +=", Some("report")),
    (
        "review-completed",
        "WatchCount(protocolCompleted);",
        Some("1"),
    ),
    (
        "review-secondary",
        "WatchCount(protocolSecondary);",
        Some("0"),
    ),
    (
        "review-timeouts",
        "WatchCount(protocolTimeouts);",
        Some("0"),
    ),
    (
        "review-retransmissions",
        "WatchCount(protocolRetransmissions);",
        Some("0"),
    ),
    ("review-diagnose", "diagnose.Click +=", None),
];

#[test]
fn lese_actions_follow_users_not_the_number_of_bindings() {
    let mut gui = load_catalog();
    let mut extra = gui
        .operations
        .iter()
        .find(|op| op.audience == GuiOperationAudience::Operator)
        .unwrap()
        .clone();
    extra.id = "a-new-user-operation".to_string();
    gui.operations.push(extra);
    let report = LeseInventory::load(&root())
        .unwrap()
        .report(&root(), &gui)
        .unwrap();
    assert_eq!((report.product.mapped, report.product.total), (26, 27));
    assert_eq!(report.product.percent, 96.3);
    assert!(
        report
            .operations
            .iter()
            .any(|op| op.id == "a-new-user-operation" && op.call().is_none())
    );

    let mut changed = lese_inventory();
    changed["bindings"]
        .as_array_mut()
        .unwrap()
        .retain(|b| b["id"] != "ui-presentation");
    changed["desktop_bindings"]["actions"]
        .as_array_mut()
        .unwrap()
        .retain(|b| b["id"] != "hub-filter-set");
    // Simulate classifying another existing entry as a distinct, ungrouped action.
    changed["desktop"][0]["actions"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "id": "hub-new-action",
            "entry": "BindClick(startLocalButton, () => OpenDaemon("
        }));
    let inventory: LeseInventory = serde_json::from_value(changed).unwrap();
    let report = inventory.report(&root(), &load_catalog()).unwrap();
    assert_eq!((report.product.mapped, report.product.total), (25, 26));
    assert_eq!((report.desktop.mapped, report.desktop.total), (82, 84));
    assert_eq!(report.desktop.remaining, 2);
    assert!(!report.desktop.complete);
    let hub = &report.desktop_areas["hub"];
    assert_eq!((hub.mapped, hub.total), (18, 20));
    let filters = &report.desktop_groups["hub-filter"];
    assert_eq!((filters.mapped, filters.total), (2, 3));
    assert!(!filters.complete);
    for id in ["hub-new-action", "hub-filter-set"] {
        let op = report.operations.iter().find(|op| op.id == id).unwrap();
        assert!(op.call().is_none(), "{id}");
    }
}

#[test]
fn lese_refresh_enabled_readback_does_not_cover_the_refresh_operation() {
    let mut changed = lese_inventory();
    changed["desktop_bindings"]["actions"]
        .as_array_mut()
        .unwrap()
        .retain(|b| b["id"] != "hub-refresh");
    let inventory: LeseInventory = serde_json::from_value(changed).unwrap();
    let report = inventory.report(&root(), &load_catalog()).unwrap();
    assert_eq!(report.observation_count(), 10);
    assert_eq!((report.product.mapped, report.product.total), (26, 26));
    assert_eq!((report.desktop.mapped, report.desktop.total), (82, 83));
    assert_eq!(report.desktop_groups["hub-operations"].remaining, 1);
    let refresh = report
        .operations
        .iter()
        .find(|op| op.id == "hub-refresh")
        .unwrap();
    assert!(refresh.call().is_none());
}

#[test]
fn lese_inventory_rejects_false_credit_and_broken_evidence() {
    let gui = load_catalog();
    let baseline = lese_inventory();
    let rejects = |value: serde_json::Value, expected: &str| {
        let ledger: LeseInventory = serde_json::from_value(value).unwrap();
        let errors = ledger
            .report(&root(), &gui)
            .err()
            .expect("bad inventory accepted");
        assert!(errors.iter().any(|s| s.contains(expected)), "{errors:?}");
    };
    let mut invented = baseline.clone();
    invented["percent"] = 100.into();
    assert!(serde_json::from_value::<LeseInventory>(invented).is_err());
    let mut moved = baseline.clone();
    let index = moved["product_session"]
        .as_array()
        .unwrap()
        .iter()
        .position(|entry| entry["id"] == "runtime-unregister")
        .unwrap();
    moved["product_session"]
        .as_array_mut()
        .unwrap()
        .remove(index);
    let mut forged = moved["bindings"][0].clone();
    forged["id"] = "runtime-unregister".into();
    forged["call"] = "runtime.request_unregister".into();
    moved["bindings"].as_array_mut().unwrap().push(forged);
    rejects(moved, "invalid direct Lese binding");
    for (pointer, replacement, reason) in [
        (
            "/product_session/0/id",
            "runtime-register",
            "anchor is missing",
        ),
        (
            "/product_session/1/parameter/name",
            "command_id",
            "anchor is missing",
        ),
        (
            "/product_session/1/parameter/type",
            "integer",
            "invalid product Lese parameters",
        ),
        (
            "/product_session/5/call",
            "orchestra.run",
            "anchor is missing",
        ),
        (
            "/bindings/0/id",
            "runtime-discovery-intake",
            "unknown or internal",
        ),
        ("/bindings/0/id", "hub-refresh", "own Lese host"),
        ("/bindings/0/call", "gui.observe", "invalid Lese action"),
        ("/bindings/0/call", "runtime.lis", "anchor is missing"),
        (
            "/bindings/0/call",
            "runtime.inspect",
            "duplicate Lese binding",
        ),
        (
            "/bindings/0/proof/contains",
            "fn does_not_exist()",
            "anchor is missing",
        ),
        (
            "/desktop/0/actions/0/id",
            "hub-refresh",
            "duplicate Lese operation",
        ),
        (
            "/desktop/0/actions/0/entry",
            "nonexistent button",
            "anchor is missing",
        ),
        ("/desktop/0/source", "../HubWindow.cs", "invalid or empty"),
        (
            "/desktop_bindings/actions/0/call",
            "hub.open_language",
            "duplicate Lese binding",
        ),
        (
            "/desktop_bindings/actions/0/call",
            "hub.open_tutoria",
            "anchor is missing from apps/leserpent-lese/src/desktop.rs",
        ),
        (
            "/desktop_bindings/actions/0/id",
            "hub-refresh",
            "mismatched desktop Lese binding",
        ),
        (
            "/desktop_bindings/proof/path",
            "apps/leserpent-lese/src/desktop.rs",
            "invalid desktop Lese regression",
        ),
        (
            "/desktop_bindings/proof/contains",
            "fn desktop_requires_one_direct_request_not_a_result_or_a_sequence()",
            "invalid desktop Lese regression",
        ),
        (
            "/desktop_bindings/proof/contains",
            "fn does_not_exist()",
            "anchor is missing from apps/leserpent-lese/tests/desktop.rs",
        ),
        (
            "/observations/0/control",
            "refresh",
            "invalid Lese readback",
        ),
    ] {
        let mut candidate = baseline.clone();
        *candidate
            .pointer_mut(pointer)
            .unwrap_or_else(|| panic!("missing test input: {pointer}")) = replacement.into();
        rejects(candidate, reason);
    }
    let mut invalid_group = baseline.clone();
    invalid_group["desktop"][0]["actions"][0]["group"] = "bad group".into();
    rejects(invalid_group, "desktop group");
    let mut missing_route = baseline;
    missing_route["desktop"][0]["actions"][0]["id"] = "hub-new-action".into();
    let binding = missing_route["desktop_bindings"]["actions"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|b| b["id"] == "hub-add-daemon")
        .unwrap();
    binding["id"] = "hub-new-action".into();
    binding["call"] = "hub.new_action".into();
    rejects(
        missing_route,
        "DesktopLeseRoutes.cs: case \"hub-new-action\":",
    );
}

#[test]
fn lese_product_catalog_matches_native_routes_and_profile_without_counting_internal_operations() {
    let report = LeseInventory::load(&root())
        .unwrap()
        .report(&root(), &load_catalog())
        .unwrap();
    let bindings = report
        .operations
        .iter()
        .filter(|op| op.scope == "product")
        .map(|op| {
            (
                op.id.as_str(),
                serde_json::to_value(op).unwrap()["binding"].clone(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut native = BTreeSet::new();
    for path in ["RemoteMainWindow.Product.cs", "DesktopProductForm.cs"] {
        let source = fs::read_to_string(
            root()
                .join("apps/leserpent-avalonia/src/Leserpent.Avalonia")
                .join(path),
        )
        .unwrap();
        for case in source
            .lines()
            .filter_map(|line| line.trim().strip_prefix("case \""))
        {
            let (id, _) = case.split_once("\":").unwrap();
            assert!(native.insert(id.to_owned()), "{id}");
            let binding = &bindings[id];
            assert_eq!(binding["profile"], "product", "{id}");
            assert!(binding["route"]["path"].as_str().unwrap().ends_with(path));
            assert_eq!(
                binding["proof"]["path"],
                "crates/leserpentd/tests/product_lese.rs"
            );
        }
    }
    assert_eq!(native.len(), 17);
    let mut requests = 0;
    for entry in leserpent_hir::session_call::signatures() {
        let id = entry.operation.id();
        assert!(native.remove(id), "{id}");
        let binding = &bindings[id];
        assert_eq!(binding["call"], entry.name);
        let param = entry
            .parameter
            .map(|name| serde_json::json!({"name":name, "type":"string"}));
        assert_eq!(binding.get("parameter"), param.as_ref(), "{id}");
        assert!(binding.get("parameters").is_none());
        assert_eq!(
            binding.get("requires_human_confirmation"),
            entry
                .requires_human_confirmation
                .then_some(&serde_json::Value::Bool(true))
        );
        requests += usize::from(entry.requires_human_confirmation);
    }
    assert!(native.is_empty());
    assert_eq!(requests, 12);
    assert!(!bindings.contains_key("orchestra-delete-command"));
    for id in ["rust-web-console", "runtime-unregister"] {
        assert_eq!(bindings[id]["requires_human_confirmation"], true);
        assert_eq!(bindings[id]["parameter"]["name"], "row");
    }
}

#[test]
fn lese_desktop_requests_are_not_interchangeable_with_direct_actions() {
    let mut changed = lese_inventory();
    let bindings = changed["desktop_bindings"]["actions"]
        .as_array_mut()
        .unwrap();
    for (id, call) in HUMAN_REQUESTS {
        let binding = bindings.iter_mut().find(|b| b["id"] == id).unwrap();
        assert_eq!(binding["call"], call);
        binding["call"] = call.replace(".request_", ".").into();
    }
    let refresh = bindings
        .iter_mut()
        .find(|b| b["id"] == "hub-refresh")
        .unwrap();
    refresh["call"] = "hub.request_refresh".into();
    let inventory: LeseInventory = serde_json::from_value(changed).unwrap();
    let errors = inventory.report(&root(), &load_catalog()).err().unwrap();
    for id in HUMAN_REQUESTS
        .map(|(id, _)| id)
        .into_iter()
        .chain(["hub-refresh"])
    {
        assert!(
            errors.contains(&format!("mismatched desktop Lese binding: {id}")),
            "{errors:?}"
        );
    }

    let mut forged = lese_inventory();
    let request = forged["desktop_bindings"]["actions"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|b| b["id"] == "review-approve")
        .unwrap();
    request["requires_human_confirmation"] = false.into();
    assert!(serde_json::from_value::<LeseInventory>(forged).is_err());
}

#[test]
fn lese_desktop_rejects_mixed_or_malformed_review_signatures() {
    use serde_json::{Value, json};

    let baseline = lese_inventory();
    let gui = load_catalog();
    let rejects = |id: &str, signature: Value| {
        let mut candidate = baseline.clone();
        let binding = candidate["desktop_bindings"]["actions"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|b| b["id"] == id)
            .unwrap()
            .as_object_mut()
            .unwrap();
        binding.remove("parameter");
        binding.remove("parameters");
        binding.extend(signature.as_object().unwrap().clone());
        // Array arity and field types are structural; names and allowed calls
        // are checked when joining the inventory with desktop operations.
        if let Ok(inventory) = serde_json::from_value::<LeseInventory>(candidate) {
            let errors = inventory
                .report(&root(), &gui)
                .err()
                .unwrap_or_else(|| panic!("accepted {id}: {signature}"));
            assert!(
                errors.contains(&format!("invalid desktop Lese parameters: {id}")),
                "{errors:?}"
            );
        }
    };
    let side = json!({"name": "side", "type": "string"});
    let value = json!({"name": "value", "type": "string"});
    let pair = json!([side, value]);
    for signature in [
        json!({}),
        json!({"parameter": side}),
        json!({"parameter": side, "parameters": pair}),
        json!({"parameter": null, "parameters": pair}),
        json!({"parameters": side}),
        json!({"parameters": []}),
        json!({"parameters": [side]}),
        json!({"parameters": [side, value, value]}),
        json!({"parameters": [value, side]}),
        json!({"parameters": [side, side]}),
        json!({"parameters": [side, {"name": "value", "type": "integer"}]}),
    ] {
        for id in [
            "review-alias",
            "review-select-daemon",
            "review-select-instance",
        ] {
            rejects(id, signature.clone());
        }
    }
    rejects("review-revision", json!({"parameter": value}));
    rejects("review-verify-records", json!({"parameter": side}));
    rejects("review-pick-record", json!({"parameter": value}));
    rejects("review-clear-record", json!({"parameters": pair}));
    rejects(
        "review-pick-file",
        json!({"parameter": side, "parameters": pair}),
    );
    rejects("review-compare", json!({"parameters": pair}));
    rejects("hub-filter-set", json!({"parameters": pair}));
    rejects("hub-filter-set", json!({}));
    rejects("hub-open-daemon", json!({"parameter": value}));
    rejects(
        "tutorial-select",
        json!({"parameter": {"name": "step", "type": "string"}}),
    );
    for (id, _) in HUMAN_REQUESTS {
        rejects(id, json!({"parameter": value}));
    }
    for id in [
        "hub-refresh",
        "hub-add-daemon",
        "review-cancel-run",
        "review-local-work",
    ] {
        rejects(id, json!({"parameter": side}));
        rejects(id, json!({"parameters": pair}));
    }
    for id in ["review-live", "review-draft"] {
        rejects(id, json!({}));
        rejects(id, json!({"parameter": side}));
        rejects(
            id,
            json!({"parameter": {"name": "value", "type": "integer"}}),
        );
        rejects(id, json!({"parameter": value, "parameters": pair}));
        rejects(id, json!({"parameter": value, "parameters": null}));
    }
    for (id, _, example) in REVIEW_PROTOCOL_ACTIONS {
        if example.is_some() {
            rejects(id, json!({}));
            rejects(id, json!({"parameter": side}));
            rejects(
                id,
                json!({"parameter": {"name": "value", "type": "integer"}}),
            );
        } else {
            rejects(id, json!({"parameter": value}));
            rejects(id, json!({"parameter": side}));
        }
        rejects(id, json!({"parameter": null}));
        rejects(id, json!({"parameters": pair}));
        rejects(id, json!({"parameter": value, "parameters": pair}));
    }
}

fn planner_probe(app: &Path) -> String {
    let layout = fs::read_to_string(app.join("SavedEvidenceWindow.Planner.cs")).unwrap();
    let target = layout.split_once("workDetails = new Expander").unwrap().1;
    assert!(
        target
            .split_once("};")
            .unwrap()
            .0
            .contains("Content = localWork,")
    );
    let planner = fs::read_to_string(app.join("SavedEvidenceWindow.LesePlanner.cs")).unwrap();
    assert!(planner.contains("ToggleReview(workDetails)"));
    let planner_probe =
        fs::read_to_string(app.join("SavedEvidenceWindow.LesePlannerProbe.cs")).unwrap();
    // This fixture builds the source and action from a method, and checks the
    // human response separately from the operation receipt.
    for anchor in [
        r#"$"review.{method}({argument})""#,
        r#""review-" + method.Replace("request_", "").Replace('_', '-')"#,
        r#"Step(string method, string status = "applied""#,
        "receipt.Status == status && receipt.Action ==",
        "answered == accept.HasValue && exact",
        "OwnedWindows.OfType<TimelineKeyWindow>()",
        r#"cancelledKey == (method == "request_set_key" && accept == true)"#,
    ] {
        assert!(
            planner_probe.contains(anchor),
            "missing planner proof: {anchor}"
        );
    }
    planner_probe
}

fn positive_native_step(
    probe: &str,
    group: &str,
    id: &str,
    call: &str,
    name: &str,
    paired_example: Option<(&str, &str)>,
) -> bool {
    if group == "review-planner" {
        let method = call.strip_prefix("review.").unwrap();
        let args = match method {
            // The request succeeds by opening setup. The fixture then
            // cancels that dialog without ever entering or saving a key.
            "request_set_key" => r#", "cancelled", accept: true"#,
            "request_generate" | "request_approve" => ", accept: true",
            "draft" => ", proposal: Proposal(card)",
            _ => "",
        };
        return probe.contains(&format!(r#"await Step("{method}"{args})"#));
    }

    // Two-argument Step checks a positive receipt (requested for refresh/account,
    // not completion of a background effect). Negative cases cannot substitute.
    let step = if id == "review-select-daemon" || id == "review-select-instance" {
        // The native fixture uses the window's current handle, not the VM sample.
        format!("\"{call}(side:")
    } else if let Some((side, value)) = paired_example {
        format!(r#""{call}(side: \"{side}\", value: \"{value}\")""#)
    } else if name.is_empty() {
        format!("\"{call}()\"")
    } else {
        format!("\"{call}({name}:")
    };
    let receipt = format!(", \"{id}\");");
    probe.lines().any(|line| {
        let Some(source) = line
            .trim()
            .strip_prefix("await Step(")
            .and_then(|s| s.strip_suffix(&receipt))
        else {
            return false;
        };
        source.contains(&step)
    })
}

#[test]
fn lese_desktop_calls_match_the_vm_catalog_host_dispatch_and_regression() {
    fn section<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
        let (_, rest) = source
            .split_once(start)
            .unwrap_or_else(|| panic!("missing {start}"));
        let (body, _) = rest
            .split_once(end)
            .unwrap_or_else(|| panic!("missing {end}"));
        body
    }

    fn dispatch_cases(source: &str) -> BTreeSet<&str> {
        source
            .lines()
            .filter_map(|line| {
                let case = line.trim_start().strip_prefix("case \"")?;
                Some(case.split_once("\":")?.0)
            })
            .collect()
    }

    let inventory = lese_inventory();
    let proof = &inventory["desktop_bindings"]["proof"];
    let vm = fs::read_to_string(root().join("apps/leserpent-lese/src/desktop.rs")).unwrap();
    let tests = fs::read_to_string(root().join("apps/leserpent-lese/tests/desktop.rs")).unwrap();
    let app = root().join("apps/leserpent-avalonia/src/Leserpent.Avalonia");
    let host = fs::read_to_string(app.join("DesktopLeseRoutes.cs")).unwrap();
    let review = fs::read_to_string(app.join("SavedEvidenceWindow.Lese.cs")).unwrap();
    let probe = fs::read_to_string(app.join("LeserpentApp.DesktopLeseProbe.cs")).unwrap();
    let hub_probe = fs::read_to_string(app.join("LeserpentApp.DesktopLeseHubProbe.cs")).unwrap();
    let review_probe =
        fs::read_to_string(app.join("LeserpentApp.DesktopLeseReviewProbe.cs")).unwrap();
    let progress_probe =
        fs::read_to_string(app.join("SavedEvidenceWindow.LeseProgressProbe.cs")).unwrap();
    let planner_probe = planner_probe(&app);
    let groups: BTreeMap<_, _> = inventory["desktop"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|area| area["actions"].as_array().unwrap())
        .map(|a| (a["id"].as_str().unwrap(), a["group"].as_str().unwrap()))
        .collect();

    // Count the two tuple tables and dispatch cases, not negative test strings,
    // window events or the Hub's secondary control switches.
    let compact = |s: &str| s.split_ascii_whitespace().collect::<String>();
    let operations = compact(section(&vm, "const OPERATIONS:", "];"));
    let regression = section(&tests, proof["contains"].as_str().unwrap(), "\n}");
    let cases = compact(section(regression, "let cases = [", "];"));
    let regression = compact(regression);
    let routes = dispatch_cases(section(&host, "DispatchAsync(", "default:"));
    let review_routes = dispatch_cases(&review);
    let bindings = inventory["desktop_bindings"]["actions"].as_array().unwrap();
    assert_eq!(bindings.len(), 83);
    assert_eq!(groups.len(), bindings.len());
    assert!(
        hub_probe.contains("exercised.Count == 11 && applied == 6 && requested == 5 && human == 4")
    );
    assert_eq!(review_routes.len(), 46);
    assert_eq!(routes.len() + review_routes.len(), bindings.len());
    assert_eq!(operations.matches("(\"").count(), bindings.len());
    assert_eq!(
        operations.matches("Input::HumanRequest").count(),
        HUMAN_REQUESTS.len()
    );
    assert_eq!(cases.matches("(\"").count(), bindings.len());
    for binding in bindings {
        let id = binding["id"].as_str().unwrap();
        let call = binding["call"].as_str().unwrap();
        let pair = format!("(\"{id}\",\"{call}\",");
        if let Some(&(_, request)) = HUMAN_REQUESTS.iter().find(|row| row.0 == id) {
            assert_eq!(call, request, "{id}");
            assert!(
                operations.contains(&format!("{pair}Input::HumanRequest")),
                "{id}"
            );
        } else {
            assert_eq!(call.replace(['.', '_'], "-"), id);
        }
        let (routes, probe) = match groups[id] {
            "hub-operations" | "account" => (&routes, &hub_probe),
            "review-planner" => (&review_routes, &planner_probe),
            "review-source" | "review-progress" => (&review_routes, &progress_probe),
            _ if id.starts_with("review-") => (&review_routes, &review_probe),
            _ => (&routes, &probe),
        };
        assert!(routes.contains(id), "missing dispatch: {id}");
        assert!(operations.contains(&pair), "missing VM pair: {pair}");
        // The four-field VM table carries the side; its second value is bound separately.
        let paired_example = match id {
            "review-alias" => Some(("A", "east/dns")),
            "review-revision" => Some(("B", "11")),
            "review-select-daemon" => Some(("A", "d0123456789abcdef0123456789abcdef")),
            "review-select-instance" => Some(("B", "i0123456789abcdef0123456789abcdef")),
            _ => None,
        };
        let parameter = if let Some((side, value)) = paired_example {
            assert!(
                cases.contains(&format!("{pair}\"side\",\"{side}\"")),
                "{id}"
            );
            assert!(
                regression.contains(&format!("\"{call}\"=>Some(\"{value}\")")),
                "wrong second VM example for {id}"
            );
            assert!(binding.get("parameter").is_none(), "{id}");
            assert_eq!(
                binding["parameters"],
                serde_json::json!([
                    {"name": "side", "type": "string"},
                    {"name": "value", "type": "string"}
                ]),
                "{id}"
            );
            &binding["parameters"][0]
        } else {
            assert!(binding.get("parameters").is_none(), "{id}");
            &binding["parameter"]
        };
        let name = parameter["name"].as_str().unwrap_or("");
        if let Some(&(_, _, example)) = REVIEW_PROTOCOL_ACTIONS.iter().find(|row| row.0 == id) {
            if let Some(value) = example {
                assert_eq!(name, "value", "{id}");
                assert!(
                    cases.contains(&format!("{pair}\"value\",\"{value}\"")),
                    "{id}"
                );
            } else {
                assert!(binding.get("parameter").is_none(), "{id}");
                assert!(cases.contains(&format!("{pair}\"\",\"\"")), "{id}");
            }
        } else if id.starts_with("review-") {
            match id {
                "review-alias"
                | "review-revision"
                | "review-select-daemon"
                | "review-select-instance" => {
                    assert_eq!(name, "side", "{id}");
                }
                "review-live" | "review-draft" => {
                    let value = if id == "review-live" {
                        "on"
                    } else {
                        "bounded proposal text"
                    };
                    assert_eq!(name, "value", "{id}");
                    assert!(
                        cases.contains(&compact(&format!("{pair}\"value\",\"{value}\""))),
                        "{id}"
                    );
                }
                "review-pick-file"
                | "review-clear-file"
                | "review-pick-record"
                | "review-clear-record" => {
                    assert_eq!(name, "side", "{id}");
                    assert!(
                        ["A", "B"]
                            .iter()
                            .any(|side| cases.contains(&format!("{pair}\"side\",\"{side}\""))),
                        "expected an A/B side, not a path: {id}"
                    );
                }
                "review-verify-records" => {
                    assert_eq!(name, "mode", "{id}");
                    assert!(
                        ["on", "off"]
                            .iter()
                            .any(|mode| cases.contains(&format!("{pair}\"mode\",\"{mode}\""))),
                        "expected an on/off mode: {id}"
                    );
                }
                "review-since" => assert_eq!(name, "value", "{id}"),
                _ => assert!(parameter.is_null(), "{id}"),
            }
        }
        assert!(
            positive_native_step(probe, groups[id], id, call, name, paired_example),
            "missing native success path: {call} -> {id}"
        );
        assert!(
            cases.contains(&format!("{pair}\"{name}\",")),
            "missing case: {id}"
        );
        if name.is_empty() {
            assert!(parameter.is_null(), "{id}");
            assert!(cases.contains(&format!("{pair}\"\",\"\"")), "{id}");
        } else {
            let kind = if name == "step" { "integer" } else { "string" };
            assert_eq!(parameter["type"], kind, "{id}");
        }
    }
}

#[test]
fn desktop_coverage_receipts_keep_requests_and_key_cancellation_distinct() {
    // Historical native evidence stands on its own, not on today's inventory.
    let file = root().join("project/status/evidence/leserpent_desktop_coverage_20270101.json");
    let proof: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    let native = &proof["native"];
    let recorded = native["receipts"].as_object().unwrap();
    let mut positions = BTreeSet::new();
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut review = 0;
    for (id, row) in recorded {
        let section = row[0].as_str().unwrap();
        let position = row[1].as_u64().unwrap();
        let status = row[2].as_str().unwrap();
        let maximum = native["with_reader"]["sections"][section].as_u64().unwrap();
        assert!((1..=maximum).contains(&position), "{id}");
        assert!(positions.insert((section, position)), "{id}");
        let expected = match id.as_str() {
            "review-set-key" => "cancelled",
            "hub-refresh"
            | "hub-refresh-all"
            | "account-sign-in"
            | "account-sign-out"
            | "account-cancel-sign-in" => "requested",
            _ => "applied",
        };
        assert_eq!(status, expected, "{id}");
        review += usize::from(id.starts_with("review-"));
        *counts.entry(status).or_default() += 1;
    }
    assert_eq!((recorded.len(), review), (83, 46));
    assert_eq!(
        counts,
        BTreeMap::from([("applied", 77), ("cancelled", 1), ("requested", 5)])
    );
    let added = proof["inventory"]["additional"].as_object().unwrap();
    let mut new_ids = BTreeSet::new();
    for id in added.values().flat_map(|group| group.as_array().unwrap()) {
        let id = id.as_str().unwrap();
        assert!(new_ids.insert(id));
        assert_eq!(
            recorded[id][0],
            if id.starts_with("review-") {
                "review"
            } else {
                "hub"
            }
        );
    }
    assert_eq!(new_ids.len(), 30);
    assert_eq!(
        new_ids
            .iter()
            .filter(|id| id.starts_with("review-"))
            .count(),
        19
    );
    for (name, steps, recomputed) in [
        ("managed", 524, 14),
        ("with_reader", 524, 14),
        ("default_bundle", 459, 0),
    ] {
        let run = &native[name];
        assert_eq!(run["exit_code"], 0);
        assert_eq!(run["steps"], steps);
        assert_eq!(run["protocol_recomputations"], recomputed);
        assert_eq!(run["distinct"], serde_json::json!(counts));
        for group in ["sections", "all_statuses"] {
            let total: u64 = run[group]
                .as_object()
                .unwrap()
                .values()
                .map(|value| value.as_u64().unwrap())
                .sum();
            assert_eq!(total, steps, "{name}/{group}");
        }
    }
    assert_eq!(native["key_dialog"], "opened_then_cancelled");
    assert_eq!(native["source_reads"], 0);
    assert_eq!(native["external_model_requests"], 0);
}

#[test]
fn desktop_card_proof_separates_mapped_actions_receipts_and_native_activation() {
    // This checks the recorded run, not whether a later binary was exercised.
    let record = root().join("project/status/evidence/leserpent_desktop_cards_20261230.json");
    let proof: serde_json::Value = serde_json::from_slice(&fs::read(record).unwrap()).unwrap();
    let groups = proof["inventory"]["groups"].as_object().unwrap();
    let native = &proof["native"];
    let steps = native["first_applied_step"].as_object().unwrap();
    let ids = groups
        .values()
        .flat_map(|g| g.as_array().unwrap())
        .map(|id| id.as_str().unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), 26);
    assert!(ids.iter().all(|id| !id.starts_with("review-")));
    assert_eq!(
        steps.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        ids
    );
    assert_eq!(native["distinct_applied"], steps.len());
    let stdio = &proof["stdio"];
    assert_eq!(
        stdio["app_sha256"],
        proof["build"]["sha256"]["Leserpent.Avalonia.dll"]
    );
    let trace = stdio["steps"].as_array().unwrap();
    assert_eq!(stdio["requests"], trace.len());
    let mut applied = BTreeSet::new();
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for (index, row) in trace.iter().enumerate() {
        assert_eq!(row[0], index + 1);
        *counts.entry(row[2].as_str().unwrap()).or_default() += 1;
        if row[2] == "applied" {
            let action = row[6].as_str().unwrap();
            assert!(ids.contains(action), "unmapped receipt: {row}");
            applied.insert(action);
        }
        if row[3] != "hub" {
            assert_eq!(row[5], false, "filter focus outside Hub: {row}");
        }
    }
    assert_eq!(stdio["counts"], serde_json::json!(counts));
    assert_eq!(stdio["distinct_applied"], applied.len());
    assert_eq!(trace[24][5], true);
    assert_eq!(trace[25][2], "stale");
    assert_eq!(trace[25][5], true);
    assert_eq!(trace[26][3], "blocked");
    assert_eq!(trace[27][5], true);
    for group in ["hub-card-navigation", "rule"] {
        let added = groups[group].as_array().unwrap();
        assert_eq!(added.len(), 4);
        for action in added {
            assert!(stdio["action_ids"].as_array().unwrap().contains(action));
            assert!(applied.contains(action.as_str().unwrap()));
        }
    }
    for run in [native, stdio] {
        let total: u64 = run["counts"]
            .as_object()
            .unwrap()
            .values()
            .map(|v| v.as_u64().unwrap())
            .sum();
        assert_eq!(run["requests"], total);
        assert_eq!(run["exit_code"], 0);
    }
    let aot = &proof["nativeaot"];
    assert_eq!(
        aot["sha256"]["leserpent-lese"],
        proof["build"]["sha256"]["leserpent-lese"]
    );
    assert_eq!(aot["native"]["requests_per_run"], native["requests"]);
    assert_eq!(aot["native"]["repetitions"], native["repetitions"]);
    assert_eq!(aot["native"]["identical_step_lines"], true);
    assert_eq!(aot["stdio"]["requests"], stdio["requests"]);
    assert_eq!(aot["stdio"]["identical_normalized_receipts"], true);
    let focus = &proof["focus"];
    assert_eq!(focus["logical"]["native_activation_required"], false);
    assert_eq!(focus["foreground"]["native_activation_required"], true);
    for build in [focus, aot] {
        assert_eq!(
            build["foreground"]["validated_runs"],
            serde_json::json!([true, true, true, true, true, true])
        );
    }
}

#[test]
fn saved_review_proof_includes_native_choices_and_respects_human_control() {
    // The historical run must stand on its own even as new operations are mapped.
    let record = root().join("project/status/evidence/leserpent_desktop_review_20261230.json");
    let proof: serde_json::Value = serde_json::from_slice(&fs::read(record).unwrap()).unwrap();
    let groups = &proof["review_groups"];
    let mut expected = BTreeSet::new();
    for (name, size) in [
        ("review-conditions", 10),
        ("review-comparison", 6),
        ("review-handoff", 3),
    ] {
        let actions = groups[name].as_array().unwrap();
        assert_eq!(actions.len(), size);
        for id in actions {
            let id = id.as_str().unwrap();
            assert!(id.starts_with("review-") && expected.insert(id));
        }
    }
    for key in ["native", "stdio"] {
        let run = &proof[key];
        let mut seen = BTreeSet::new();
        let mut counts = std::collections::BTreeMap::<&str, usize>::new();
        let steps = run["steps"].as_array().unwrap();
        assert_eq!(run["exit_code"], 0);
        assert_eq!(run["requests"], steps.len());
        for (index, step) in steps.iter().enumerate() {
            assert_eq!(step[0], index + 1);
            let action = step[1].as_str().unwrap();
            let status = step[2].as_str().unwrap();
            *counts.entry(status).or_default() += 1;
            if status == "applied" && action.starts_with("review-") {
                assert_eq!(step[3], "review");
                if key == "stdio" {
                    assert!(matches!(step[4].as_str(), Some("ready" | "paused")));
                }
                seen.insert(action);
            }
        }
        assert_eq!(seen, expected, "{key}");
        assert_eq!(run["counts"], serde_json::json!(counts));
    }
    let stdio = &proof["stdio"];
    assert_eq!(stdio["picker"], "NSOpenPanel");
    assert_eq!(stdio["sha256"], proof["build"]["sha256"]["nativeaot"]);
    let steps = stdio["steps"].as_array().unwrap();
    for action in ["review-hand-back", "review-end-takeover"] {
        assert!(
            steps
                .iter()
                .any(|step| step[1] == action && step[2] == "disabled" && step[4] == "human")
        );
    }
    let resumed = &stdio["after_manual_return"];
    assert_eq!(resumed["owner"], "ready");
    assert_eq!(resumed["before_cutoff_a"], 1);
    assert_eq!(resumed["full_receipt"], false);
    let work = &resumed["work"];
    assert_eq!(
        work["still_supported"],
        serde_json::json!(["timeline.recorded"])
    );
    assert_eq!(work["checked_now"], serde_json::json!(["timeline.gap_a"]));
    assert_eq!(work["pending"], serde_json::json!([]));
}

#[test]
fn lese_desktop_inventory_tracks_the_audited_event_surfaces() {
    let inventory = lese_inventory();
    let groups = inventory["desktop"].as_array().unwrap();
    let app = root().join("apps/leserpent-avalonia/src/Leserpent.Avalonia");
    // A shortcut is not a second action. Generic button factories and the
    // account button delegate to the individual handlers listed in the inventory.
    for file in fs::read_dir(app).unwrap() {
        let file = file.unwrap();
        let name = file.file_name().into_string().unwrap();
        if !name.ends_with(".cs")
            || ![
                "HubWindow.",
                "HubRuleWindow.",
                "SavedEvidenceWindow.",
                "DesktopLanguageWindow.",
                "DesktopTutorialWindow.",
                "SilvortexAccountControl.",
            ]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            continue;
        }
        let anchors = groups
            .iter()
            .filter(|g| g["source"] == name)
            .flat_map(|g| g["actions"].as_array().unwrap())
            .map(|action| action["entry"].as_str().unwrap())
            .collect::<Vec<_>>();
        let source = fs::read_to_string(file.path()).unwrap();
        for line in source.lines().map(str::trim) {
            let event = [
                ".Click +=",
                ".SelectionChanged +=",
                ".IsCheckedChanged +=",
                ".TextChanged +=",
            ]
            .iter()
            .any(|event| line.contains(event))
                || line.starts_with("BindClick(")
                || line.starts_with("ActionButton(")
                || (name == "SavedEvidenceWindow.Restart.cs" && line.starts_with("Action("))
                || line.starts_with("WatchInput(")
                || line.starts_with("WatchCount(");
            if !event || anchors.iter().any(|entry| line.contains(entry)) {
                continue;
            }
            let delegated = match name.as_str() {
                "HubWindow.cs" => {
                    line.starts_with("BindClick(startLocalButton, () => OpenDaemon(")
                        || line == "button.Click += (_, _) =>"
                }
                "SilvortexAccountControl.cs" => line == "actionButton.Click += OnAction;",
                "HubRuleWindow.cs" => {
                    line.starts_with("editor.TextChanged += (_, _) => InvalidateResult(")
                }
                "SavedEvidenceWindow.Restart.cs" => line == "button.Click += (_, e) =>",
                "SavedEvidenceWindow.Planner.cs" => line == "button.Click += async (_, _) =>",
                _ => false,
            };
            assert!(delegated, "classify new Lese parity entry {name}: {line}");
        }
    }
}

#[test]
fn lese_typed_ui_actions_are_a_subset_of_product_operations() {
    let rust = fs::read_to_string(root().join("crates/leselang-ui/src/lib.rs")).unwrap();
    let actions = enum_operation_ids(&rust, "UiAction");
    assert_eq!(actions, enum_operation_ids(&rust, "UiActionKind"));
    assert_eq!(actions.len(), 5);
    let report = LeseInventory::load(&root())
        .unwrap()
        .report(&root(), &load_catalog())
        .unwrap();
    for id in actions {
        assert!(
            report
                .operations
                .iter()
                .any(|op| op.scope == "product" && op.id == id && op.call().is_some()),
            "missing typed UI action: {id}"
        );
    }
}

#[test]
fn lese_presentation_vocabulary_matches_the_renderer_and_samples() {
    let rust = fs::read_to_string(root().join("crates/leselang-ui/src/lib.rs")).unwrap();
    let atoms: BTreeSet<_> = enum_operation_ids(&rust, "UiPresentationAtom")
        .into_iter()
        .map(|s| s.replace('-', "_"))
        .collect();
    assert_eq!(atoms.len(), 62);
    let renderer = fs::read_to_string(
        root().join("apps/leserpent-avalonia/src/Leserpent.RendererCore/Program.cs"),
    )
    .unwrap()
    .replace("\r\n", "\n");
    for kind in ["UiPresentationOperationKind", "UiPresentationAtom"] {
        let variants = renderer
            .split_once(&format!("public enum {kind}\n"))
            .unwrap()
            .1
            .split_once("\n}")
            .unwrap()
            .0;
        let ids: BTreeSet<_> = variants
            .lines()
            .filter(|s| s.contains("JsonStringEnumMemberName"))
            .map(|line| line.split('"').nth(1).unwrap().to_owned())
            .collect();
        assert_eq!(ids, atoms, "{kind}");
    }
    let fixture: serde_json::Value = serde_json::from_slice(
        &fs::read(
            root()
                .join("apps/leserpent-avalonia/fixtures/renderer-presentation-conformance-v1.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let samples: BTreeSet<_> = fixture
        .as_object()
        .unwrap()
        .iter()
        .filter(|(name, _)| name.ends_with("_operation"))
        .map(|(_, value)| value["kind"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(samples, atoms);
    for key in ["adapter_manifest", "generated_adapter_manifest"] {
        let manifest = &fixture[key];
        let names = manifest["presentation_atoms"].as_array().unwrap();
        let profiles = manifest["presentation_atom_profiles"].as_array().unwrap();
        assert_eq!(names.len(), atoms.len());
        assert_eq!(profiles.len(), atoms.len());
        assert_eq!(
            names
                .iter()
                .map(|s| s.as_str().unwrap().to_owned())
                .collect::<BTreeSet<_>>(),
            atoms
        );
        assert_eq!(
            profiles
                .iter()
                .map(|p| p["atom"].as_str().unwrap().to_owned())
                .collect::<BTreeSet<_>>(),
            atoms
        );
        for (kind, expected) in [("mutation", 10), ("wait", 26), ("assertion", 26)] {
            assert_eq!(
                profiles.iter().filter(|p| p["effect"] == kind).count(),
                expected
            );
        }
    }
}

#[test]
fn lese_parity_is_not_gui_closure_or_permission_to_act() {
    let binary = env!("CARGO_BIN_EXE_gewyvern_status");
    let output = Command::new(binary)
        .args(["lese", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["target_percent"], 100);
    assert_eq!(report["product"]["total"], 26);
    assert_eq!(report["product"]["mapped"], 26);
    assert_eq!(report["product"]["percent"], 100.0);
    assert_eq!(report["product"]["remaining"], 0);
    assert_eq!(report["product"]["complete"], true);
    assert_eq!(report["desktop"]["total"], 83);
    assert_eq!(report["desktop"]["mapped"], 83);
    assert_eq!(report["desktop"]["remaining"], 0);
    assert_eq!(report["desktop"]["percent"], 100.0);
    assert_eq!(report["desktop"]["complete"], true);
    for (area, total) in [
        ("hub", 19),
        ("account", 3),
        ("language", 7),
        ("rule", 4),
        ("tutorial", 4),
        ("review", 46),
    ] {
        let summary = &report["desktop_areas"][area];
        assert_eq!(summary["mapped"], total, "{area}");
        assert_eq!(summary["total"], total, "{area}");
        assert_eq!(summary["remaining"], 0, "{area}");
        assert_eq!(summary["percent"], 100.0, "{area}");
        assert_eq!(summary["complete"], true, "{area}");
    }
    assert_eq!(report["desktop_groups"].as_object().unwrap().len(), 15);
    assert_eq!(report["observations"].as_array().unwrap().len(), 10);
    let observations = report["observations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| (o["control"].as_str().unwrap(), o["field"].as_str().unwrap()))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        observations,
        BTreeSet::from([
            ("topology_phase", "value"),
            ("snapshot_revision", "value"),
            ("runtime_count", "value"),
            ("visible_runtime_count", "value"),
            ("refresh", "enabled"),
            ("timeline", "value"),
            ("timeline.recorded", "value"),
            ("timeline.clock", "value"),
            ("timeline.gap_a", "value"),
            ("timeline.gap_b", "value"),
        ])
    );
    let entries = report["operations"].as_array().unwrap();
    let inventory = lese_inventory();
    let bindings = inventory["desktop_bindings"]["actions"].as_array().unwrap();
    let mut desktop_ids = BTreeSet::new();
    for row in entries.iter().filter(|row| row["scope"] == "desktop") {
        let id = row["id"].as_str().unwrap();
        assert!(desktop_ids.insert(id), "{id}");
        assert_eq!(row["area"], id.split_once('-').unwrap().0, "{id}");
        let group = match id {
            "hub-add-daemon"
            | "hub-deploy-daemon"
            | "hub-retire-daemon"
            | "hub-provision-runtime"
            | "hub-retire-runtime"
            | "hub-refresh"
            | "hub-refresh-all"
            | "hub-close" => "hub-operations",
            "account-sign-in" | "account-cancel-sign-in" | "account-sign-out" => "account",
            "hub-open-tutorial" | "hub-open-language" | "hub-open-review" | "hub-advanced" => {
                "hub-navigation"
            }
            "hub-filter-focus" | "hub-filter-set" | "hub-filter-clear" => "hub-filter",
            "hub-open-rule" | "hub-open-daemon" | "hub-manage" | "hub-open-runtime" => {
                "hub-card-navigation"
            }
            "rule-edit" | "rule-run" | "rule-reset" | "rule-close" => "rule",
            "tutorial-select" | "tutorial-previous" | "tutorial-next" | "tutorial-close" => {
                "tutorial"
            }
            "language-select"
            | "language-pack-source"
            | "language-pack-download"
            | "language-pack-install"
            | "language-pack-remove"
            | "language-apply"
            | "language-cancel" => "language",
            "review-live" | "review-select-daemon" | "review-select-instance" => "review-source",
            "review-cancel"
            | "review-clear-previous"
            | "review-restart"
            | "review-save"
            | "review-restore"
            | "review-forget"
            | "review-cancel-run" => "review-progress",
            "review-planner" | "review-set-key" | "review-prepare" | "review-fresh"
            | "review-generate" | "review-draft" | "review-check" | "review-approve"
            | "review-local-work" => "review-planner",
            "review-pick-file"
            | "review-clear-file"
            | "review-since"
            | "review-pick-rule"
            | "review-clear-rule"
            | "review-verify-records"
            | "review-pick-record"
            | "review-clear-record"
            | "review-alias"
            | "review-revision" => "review-conditions",
            "review-compare"
            | "review-compare-verify"
            | "review-run"
            | "review-continue"
            | "review-why"
            | "review-previous" => "review-comparison",
            "review-take-over" | "review-hand-back" | "review-end-takeover" => "review-handoff",
            _ => {
                let &(_, entry, _) = REVIEW_PROTOCOL_ACTIONS
                    .iter()
                    .find(|a| a.0 == id)
                    .unwrap_or_else(|| panic!("unclassified desktop operation: {id}"));
                assert_eq!(row["area"], "review", "{id}");
                assert_eq!(
                    row["entry"]["path"],
                    "apps/leserpent-avalonia/src/Leserpent.Avalonia/SavedEvidenceWindow.Protocol.cs",
                    "{id}"
                );
                assert_eq!(row["entry"]["contains"], entry, "{id}");
                "review-protocol"
            }
        };
        assert_eq!(row["group"], group, "{id}");
        if id == "review-local-work" {
            assert_eq!(row["entry"]["contains"], "Content = localWork,");
        }
        let binding = &row["binding"];
        let expected = bindings.iter().find(|b| b["id"] == id).unwrap();
        for key in ["call", "parameter", "parameters"] {
            assert_eq!(binding.get(key), expected.get(key), "{id}: {key}");
        }
        let call = binding["call"].as_str().unwrap();
        if let Some(&(_, request)) = HUMAN_REQUESTS.iter().find(|row| row.0 == id) {
            assert_eq!(call, request, "{id}");
            assert_eq!(binding["requires_human_confirmation"], true, "{id}");
        } else {
            assert!(binding.get("requires_human_confirmation").is_none(), "{id}");
        }
        assert_eq!(binding["implementation"]["contains"], format!("\"{call}\""));
        assert_eq!(binding["route"]["contains"], format!("case \"{id}\":"));
        let route = if id.starts_with("review-") {
            "SavedEvidenceWindow.Lese.cs"
        } else {
            "DesktopLeseRoutes.cs"
        };
        assert_eq!(
            binding["route"]["path"],
            format!("apps/leserpent-avalonia/src/Leserpent.Avalonia/{route}"),
            "{id}"
        );
        assert_eq!(
            binding["proof"]["path"],
            "apps/leserpent-lese/tests/desktop.rs"
        );
    }
    assert_eq!(desktop_ids.len(), 83);
    assert_eq!(entries.len(), 26 + 83);
    assert!(
        !entries
            .iter()
            .any(|entry| entry["id"] == "runtime-discovery-intake")
    );
    for (id, call) in [
        ("runtime-inspect", "runtime.inspect"),
        ("runtime-history", "runtime.history"),
        ("runtime-logs", "runtime.logs"),
        ("runtime-list", "runtime.list"),
        ("runtime-refresh", "runtime.refresh"),
        (
            "runtime-capabilities-refresh",
            "runtime.refresh_capabilities",
        ),
        ("runtime-deploy", "runtime.deploy"),
        ("debugger-cancel", "debugger.cancel"),
        ("ui-presentation", "ui.activate"),
    ] {
        let operation = entries.iter().find(|row| row["id"] == id).unwrap();
        assert_eq!(operation["binding"]["call"], call);
    }
    let plain = Command::new(binary).arg("lese").output().unwrap();
    assert!(plain.status.success());
    let text = String::from_utf8(plain.stdout).unwrap();
    assert!(text.contains("target=100%"));
    assert!(text.contains("Static mappings"));
    assert!(text.contains("request_ calls require human confirmation"));
    assert!(text.contains("profile=product"));
    assert!(text.contains("readbacks=10 (excluded)"));
    assert!(text.contains("product: 26/26 (100.00%) remaining=0"));
    assert!(text.contains("desktop: 83/83 (100.00%) remaining=0"));
    assert!(text.contains("area hub: 19/19"));
    assert!(text.contains("area account: 3/3"));
    assert!(text.contains("area rule: 4/4"));
    assert!(text.contains("area review: 46/46 (100.00%) remaining=0"));
    for (group, count) in [
        ("tutorial", 4),
        ("language", 7),
        ("hub-navigation", 4),
        ("hub-filter", 3),
        ("hub-card-navigation", 4),
        ("hub-operations", 8),
        ("account", 3),
        ("rule", 4),
        ("review-conditions", 10),
        ("review-comparison", 6),
        ("review-handoff", 3),
        ("review-protocol", 8),
        ("review-source", 3),
        ("review-progress", 7),
        ("review-planner", 9),
    ] {
        let summary = &report["desktop_groups"][group];
        assert_eq!(summary["total"], count, "{group}");
        assert_eq!(summary["mapped"], count, "{group}");
        assert_eq!(summary["remaining"], 0, "{group}");
        assert_eq!(summary["complete"], true, "{group}");
        assert!(text.contains(&format!("group {group}: {count}/{count}")));
    }
    assert!(text.contains("review-hand-back: review.hand_back"));
    assert!(text.contains("review-diagnose: review.diagnose"));
    assert_eq!(
        text.matches(" [human confirmation]").count(),
        HUMAN_REQUESTS.len() + 12
    );
    for (id, call) in HUMAN_REQUESTS.into_iter().chain([
        ("orchestra-run", "orchestra.request_run"),
        ("orchestra-cancel", "orchestra.request_cancel"),
        ("orchestra-retry", "orchestra.request_retry"),
        ("orchestra-delete", "orchestra.request_delete"),
        ("runtime-register", "runtime.request_register"),
        ("reverse-daemon-bootstrap", "lifecycle.request_bootstrap"),
        ("gewyvern-provision", "lifecycle.request_provision"),
        ("gewyvern-retire", "lifecycle.request_retire_runtime"),
        ("daemon-retire", "lifecycle.request_retire_daemon"),
        (
            "runtime-registration-update",
            "runtime.request_registration_update",
        ),
    ]) {
        assert!(
            text.contains(&format!("{id}: {call} [human confirmation]")),
            "{id}"
        );
    }
}

#[test]
fn native_status_cli_reports_gui_closure_without_hiding_gaps() {
    let binary = env!("CARGO_BIN_EXE_gewyvern_status");
    let output = Command::new(binary)
        .args(["gui", "--json"])
        .output()
        .expect("GUI status view must run");
    assert!(output.status.success());
    let payload: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("GUI status view must be JSON");
    assert_eq!(payload["target_score"], 100);
    assert_eq!(payload["operation_count"], 35);
    assert_eq!(payload["chain_count"], 11);
    assert_eq!(payload["surfaces"][0]["id"], "avalonia-desktop");
    assert_eq!(payload["surfaces"][0]["score"], 100);
    assert_eq!(payload["surfaces"][0]["gaps"], serde_json::json!([]));
    assert_eq!(payload["surfaces"][1]["id"], "rust-web");
    assert_eq!(payload["surfaces"][1]["score"], 100);
    assert_eq!(payload["surfaces"][1]["gaps"], serde_json::json!([]));

    let validation = Command::new(binary)
        .args(["validate", "--json"])
        .output()
        .expect("combined status validation must run");
    assert!(validation.status.success());
    let payload: serde_json::Value =
        serde_json::from_slice(&validation.stdout).expect("combined validation must be JSON");
    assert_eq!(payload["gui_target_score"], 100);
    assert_eq!(payload["gui_operations"], 35);
    assert_eq!(payload["lese_product"]["remaining"], 0);
    assert_eq!(payload["lese_product"]["mapped"], 26);
    assert_eq!(payload["lese_product"]["total"], 26);
    assert_eq!(payload["lese_desktop"]["mapped"], 83);
    assert_eq!(payload["lese_desktop"]["total"], 83);
    assert_eq!(payload["lese_desktop"]["remaining"], 0);
}
