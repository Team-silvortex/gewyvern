use std::fs;
use std::path::{Path, PathBuf};

#[path = "support/leselang_upstream.rs"]
pub mod upstream;

const MODULES: &[&str] = &[
    "runtime.md",
    "gewylang.md",
    "leselang.md",
    "protocols.md",
    "operations.md",
    "project.md",
];

fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn repository_map_names_each_workspace_member_and_client_shelf() {
    let root = repository_root();
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let members = manifest
        .split_once("members = [")
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0;
    let map = fs::read_to_string(root.join("docs/monorepo-stack.md")).unwrap();
    let map = map
        .split_once("## Repository Map\n")
        .unwrap()
        .1
        .split_once("\n## ")
        .unwrap()
        .0;
    let mut count = 0;
    for member in members.split(',').map(str::trim).filter(|v| !v.is_empty()) {
        let path = member.strip_prefix('"').unwrap().strip_suffix('"').unwrap();
        let path = if path == "." { "src" } else { path };
        let link = format!("| [`{path}/`](../{path}) |");
        assert!(map.contains(&link), "workspace member has no owner: {path}");
        assert!(root.join(path).is_dir(), "missing member directory: {path}");
        count += 1;
    }
    assert!(count > 1, "the workspace inventory must not be empty");

    let apps = fs::read_to_string(root.join("apps/README.md")).unwrap();
    for path in [
        "gewylang-playground",
        "leserpent-avalonia",
        "leserpent-mobile",
        "leserpent",
        "etragon",
    ] {
        assert!(
            apps.contains(&format!("({path}/README.md)")),
            "application entry is missing: {path}"
        );
        assert!(root.join("apps").join(path).join("README.md").is_file());
    }
    assert!(apps.contains("../docs/monorepo-stack.md"));
    assert!(apps.contains("../crates/leserpentd"));
    assert!(apps.contains("compatibility bridge"));
}

#[test]
fn repository_guide_keeps_native_extraction_and_disk_retention_separate() {
    let root = repository_root();
    let map = fs::read_to_string(root.join("docs/monorepo-stack.md")).unwrap();
    for boundary in [
        "## Leselang Extraction Boundary",
        "default-features = false",
        "leserpent-profile",
        "vm-bridge",
        "sqlite-journal",
        "Cargo features are additive",
        "complete_vm=false",
        "full_extraction_gate=false",
        "project/status/catalog.json",
    ] {
        assert!(map.contains(boundary), "missing boundary: {boundary}");
    }
    let development = fs::read_to_string(root.join("docs/development.md")).unwrap();
    for retained in [
        "target/dev-workflow/",
        "target/package/",
        "target/validation/",
        "export-manifest.json",
        "docs/fixtures/",
        "Git history",
    ] {
        assert!(
            development.contains(retained),
            "missing retention rule: {retained}"
        );
    }
}

#[test]
fn repository_guide_routes_acceptance_to_current_owners_and_the_independent_repository() {
    let root = repository_root();
    let map = fs::read_to_string(root.join("docs/monorepo-stack.md")).unwrap();
    let owners = map
        .split_once("### Acceptance Owners\n")
        .unwrap()
        .1
        .split_once("## Toolchain Boundaries\n")
        .unwrap()
        .0;
    for path in [
        "crates/leserpent-vm/tests",
        "crates/leserpent-vm/tests/support",
        "crates/leselang-hir/tests",
        "crates/leselang-vm/tests",
        "tests",
    ] {
        assert!(root.join(path).is_dir(), "missing owner: {path}");
        assert!(
            owners.contains(&format!("(../{path})")),
            "unmapped owner: {path}"
        );
    }
    assert!(owners.contains("product oracles are not native prerequisites"));
    assert!(owners.contains("individual classification; do not delete them wholesale"));
    let development = fs::read_to_string(root.join("docs/development.md")).unwrap();
    assert!(development.contains("The five independent crates are"));
    let state: serde_json::Value =
        serde_json::from_str(include_str!("../project/leselang-repository.json")).unwrap();
    let crates = state["crates"].as_array().unwrap();
    assert_eq!(crates.len(), 5);
    for name in crates {
        let name = name.as_str().unwrap();
        assert!(
            development.contains(&format!("`{name}`")),
            "missing independent package: {name}"
        );
    }
}

#[test]
fn optional_leserpent_profile_docs_preserve_default_api_and_native_vm_boundaries() {
    let embedding =
        fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = embedding
        .split_once("### Optional Leserpent Profile\n")
        .unwrap()
        .1
        .split_once("## Execution And Safety\n")
        .unwrap()
        .0;
    for required in [
        "enabled by default",
        "default-features = false",
        "Cargo features are additive",
        "not a second IR or lowerer",
        "Compile-fail tests enforce their absence",
        "generic",
        "full groups",
        "not the complete independent VM or repository extraction gate",
    ] {
        assert!(
            section.to_lowercase().contains(&required.to_lowercase()),
            "{required}"
        );
    }
    let module = fs::read_to_string(repository_root().join("docs/modules/leselang.md")).unwrap();
    assert!(module.contains("leserpent-profile"));
    assert!(module.contains("Full independent VM acceptance remains open"));
}

#[test]
fn leselang_boolean_projection_contract_keeps_acknowledgements_and_upgrade_fences_explicit() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Boolean GUI Projections")
        .nth(1)
        .unwrap()
        .split("## Text GUI Projections")
        .next()
        .unwrap();
    for invariant in [
        "successful correlated acknowledgement",
        "not an arbitrary UI read",
        "projection_version: 2",
        "unversioned v1 wire shape",
        "never synthesizes absent booleans",
        "both cold conditional paths",
        "committed raw result",
        "LSV1405",
        "LSV3003",
        "journal schema 10 remain unchanged",
        "shared fuel",
    ] {
        assert!(
            section.contains(invariant),
            "missing boolean projection boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(program.function.result_type, leserpent_hir::Type::UiFocus);
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn leselang_text_projection_contract_matches_typed_hir_and_legacy_budget_fences() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Text GUI Projections")
        .nth(1)
        .unwrap()
        .split("## Kind GUI Projections")
        .next()
        .unwrap();
    let normalized = section.replace('\n', " ");
    for invariant in [
        "successful correlated acknowledgement",
        "acknowledged expectation",
        "submitted value",
        "live-property query",
        "not exported",
        "256 bytes",
        "128 bytes",
        "1024 bytes",
        "4096 bytes",
        "LSV1404",
        "projection_version: 3",
        "canonical order",
        "v1 and explicit v2 frames remain byte-exact",
        "never synthesizes missing text fields",
        "Cold branches",
        "LSV1405",
        "committed raw receipt",
        "shared fuel",
        "64 KiB",
        "LSV3002",
        "one transaction",
        "Continuation schemas 1-11 and journal schema 10 remain unchanged",
        "secret-handling",
        "no public private frames",
    ] {
        assert!(
            normalized.contains(invariant),
            "missing text-projection contract: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn leselang_kind_projection_contract_keeps_token_domains_legacy_and_authority_fences_explicit() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Kind GUI Projections")
        .nth(1)
        .unwrap()
        .split("## Optional GUI Projections")
        .next()
        .unwrap();
    let normalized = section.replace('\n', " ");
    for invariant in [
        "canonical enum token string",
        "successful correlated acknowledgement",
        "not a live-property query",
        "no case folding",
        "ordinal conversion",
        "own operation domain",
        "LSV1404",
        "projection_version: 4",
        "Legacy v1/v2/v3 frames stay byte-exact",
        "never synthesizes missing kind fields",
        "cold branches and conditional aliases",
        "high-bit",
        "LSV1405",
        "committed raw receipt",
        "shared fuel",
        "64 KiB",
        "absolute deadline",
        "current-effect cancellation",
        "one transaction",
        "Continuation schemas 1-11 and journal schema 10 remain unchanged",
        "without exposing private frames",
        "nullable projections",
    ] {
        assert!(
            normalized.contains(invariant),
            "missing kind-projection contract: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(program.function.result_type, leserpent_hir::Type::UiFocus);
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn leselang_optional_projection_contract_distinguishes_missing_empty_and_cold_defaults() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Optional GUI Projections")
        .nth(1)
        .unwrap()
        .split("## Named Group Result Bindings")
        .next()
        .unwrap();
    let normalized = section.replace('\n', " ");
    for invariant in [
        "distinct scalar type",
        "Absent and empty are different",
        "evaluates the fallback only when absent",
        "no implicit lifting or unwrapping",
        "acknowledged nullable expectation",
        "not a live-property query",
        "optional-text host arguments",
        "projection_version: 5",
        "v1-v4 frames remain byte-exact",
        "Missing payload is rejected",
        "committed raw receipt",
        "1024 bytes",
        "4096 bytes",
        "256 bytes",
        "LSV1404",
        "LSV1405",
        "shared fuel",
        "64 KiB",
        "one transaction",
        "Continuation schemas 1-11 and journal schema 10 remain unchanged",
        "without exposing private frames",
    ] {
        assert!(
            normalized.contains(invariant),
            "missing optional-projection contract: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::UiSetFormValue
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn leselang_pure_function_contract_keeps_types_hygiene_and_durable_bounds_explicit() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Reusable Pure Functions")
        .nth(1)
        .unwrap()
        .split("## Explicit Scalar Conversions")
        .next()
        .unwrap();
    for invariant in [
        "32 declarations",
        "8 parameters",
        "parameter declaration order",
        "hygienic expansion",
        "before cloning",
        "1024-node",
        "16-level",
        "shared fuel",
        "unused helpers",
        "recursion",
        "unchanged",
        "restart needs no source",
        "LSH1504",
    ] {
        assert!(
            section.contains(invariant),
            "missing helper boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::UiSetFormValue
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
    let reference =
        fs::read_to_string(repository_root().join("docs/leselang-language.md")).unwrap();
    assert!(reference.contains("helper-call"));
    assert!(reference.contains("parameter     ="));
    assert!(!reference.contains("excludes group-result\nbindings"));
}

#[test]
fn leselang_effectful_function_contract_preserves_existing_flow_and_wire_boundaries() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Reusable Effectful Functions")
        .nth(1)
        .unwrap()
        .split("## Explicit Scalar Conversions")
        .next()
        .unwrap();
    for invariant in [
        "Every normal return",
        "pure typed data",
        "parameter declaration order",
        "hygienically renamed",
        "cold returns",
        "before\ncloning",
        "1024 nodes",
        "16 levels",
        "256 KiB canonical source",
        "SQL failures roll back",
        "No hidden call stack",
        "Continuation schemas 1-11 and journal schema 10 remain unchanged",
        "v1-v5",
        "wrong-node rejection",
        "effectful loops",
        "host-error recovery/cleanup",
    ] {
        assert!(
            section.contains(invariant),
            "missing effectful helper boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
    let canonical = leserpent_hir::canonical_source(&program.function.effect).unwrap();
    assert_eq!(
        leserpent_hir::lower(&leselang_syntax::parse(&canonical)).unwrap(),
        program
    );
    for path in ["docs/leselang-language.md", "docs/leselang-embedding.md"] {
        let reference = fs::read_to_string(repository_root().join(path)).unwrap();
        assert!(reference.contains("normal-return splicing"));
        assert!(
            reference.contains("no hidden call stack")
                || reference.contains("not a hidden call stack")
        );
        assert!(!reference.contains("excludes effectful helper functions"));
    }
}

#[test]
fn leselang_prepared_group_members_keep_precomputation_and_dispatch_boundaries_explicit() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Prepared Atomic Members")
        .nth(1)
        .unwrap()
        .split("## Explicit Scalar Conversions")
        .next()
        .unwrap();
    for invariant in [
        "Every path produces exactly one atomic operation",
        "same `HostOperation` signature",
        "parameter declaration order",
        "before cloning",
        "bounded iterative traversal",
        "A later preparation failure admits no member",
        "resolved atomic requests",
        "all-success barrier",
        "not reused",
        "parallel debugger starts still fail preflight",
        "1024-node",
        "16-level",
        "64-effect",
        "Continuation schemas 1-11 and journal schema 10 remain unchanged",
        "result-dependent members",
    ] {
        assert!(
            section.contains(invariant),
            "missing prepared member boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Structured
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
    let canonical = leserpent_hir::canonical_source(&program.function.effect).unwrap();
    assert_eq!(
        leserpent_hir::lower(&leselang_syntax::parse(&canonical)).unwrap(),
        program
    );
    for path in ["docs/leselang-language.md", "docs/leselang-embedding.md"] {
        let reference = fs::read_to_string(repository_root().join(path)).unwrap();
        assert!(reference.contains("Prepared atomic members"));
        assert!(reference.contains("HostOperation"));
    }
}

#[test]
fn leselang_selected_group_contract_keeps_closed_exports_and_one_time_selection() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Selected Named Groups")
        .nth(1)
        .unwrap()
        .split("## Explicit Scalar Conversions")
        .next()
        .unwrap();
    for invariant in [
        "same group mode",
        "same ordered\nmember names",
        "same `HostOperation` signatures",
        "closed signature, not a union",
        "selected group",
        "Restart does not reselect",
        "resolved requests only",
        "all-success barrier",
        "SQL failures roll back",
        "Continuation schemas 1-11 and journal schema 10 remain unchanged",
        "Native parallel starts still fail preflight before session journals",
        "effectful loops",
        "not dynamic topology",
    ] {
        assert!(
            section.contains(invariant),
            "missing selected group boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::String)
    );
    let canonical = leserpent_hir::canonical_source(&program.function.effect).unwrap();
    assert_eq!(
        leserpent_hir::lower(&leselang_syntax::parse(&canonical)).unwrap(),
        program
    );
    for path in ["docs/leselang-language.md", "docs/leselang-embedding.md"] {
        let reference = fs::read_to_string(repository_root().join(path)).unwrap();
        assert!(reference.contains("Selected named groups"));
        assert!(reference.contains("restart does not reselect"));
    }
}

#[test]
fn leselang_prepared_result_binding_contract_keeps_capture_and_recovery_fences() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Prepared Atomic Result Bindings")
        .nth(1)
        .unwrap()
        .split("## Explicit Scalar Conversions")
        .next()
        .unwrap();
    for invariant in [
        "Every cold\npath produces exactly one atomic operation",
        "same `HostOperation`\nsignature",
        "do not leak into the continuation",
        "One capture reserves one atomic slot",
        "selected request is resolved before suspension",
        "uncommitted",
        "legacy fields are not synthesized",
        "Simultaneous workers commit one successor",
        "SQL failures",
        "all-success barrier",
        "Continuation schemas 1-11 and journal schema 10 remain unchanged",
        "No effectful loops or host-error cleanup",
    ] {
        assert!(
            section.contains(invariant),
            "missing prepared binding boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
    let canonical = leserpent_hir::canonical_source(&program.function.effect).unwrap();
    assert_eq!(
        leserpent_hir::lower(&leselang_syntax::parse(&canonical)).unwrap(),
        program
    );
    for path in ["docs/leselang-language.md", "docs/leselang-embedding.md"] {
        let reference = fs::read_to_string(repository_root().join(path)).unwrap();
        assert!(reference.contains("Prepared atomic result bindings"));
        assert!(reference.contains("HostOperation"));
    }
}

#[test]
fn leselang_selected_function_contract_keeps_typed_joins_and_recovery_boundaries() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Selected Data-Returning Functions")
        .nth(1)
        .unwrap()
        .split("## Explicit Scalar Conversions")
        .next()
        .unwrap();
    for invariant in [
        "only returned typed data",
        "`choose` or direct helper\ncalls",
        "pure data fallbacks",
        "Only the selected call's arguments run",
        "every cold return before cloning",
        "no hidden call stack",
        "uncommitted",
        "Simultaneous workers commit one successor",
        "all-success barrier",
        "Continuation schemas 1-11 and journal schema 10 remain unchanged",
        "parallel helper still fails preflight",
    ] {
        assert!(
            section.contains(invariant),
            "missing selected function boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
    let canonical = leserpent_hir::canonical_source(&program.function.effect).unwrap();
    assert_eq!(
        leserpent_hir::lower(&leselang_syntax::parse(&canonical)).unwrap(),
        program
    );
    for path in ["docs/leselang-language.md", "docs/leselang-embedding.md"] {
        assert!(
            fs::read_to_string(repository_root().join(path))
                .unwrap()
                .contains("Selected data-returning functions")
        );
    }
}

#[test]
fn leselang_reference_separates_current_contract_from_roadmap_design() {
    let root = repository_root();
    let reference = fs::read_to_string(root.join("docs/leselang-language.md"))
        .expect("Leselang language reference must exist");
    let module = fs::read_to_string(root.join("docs/modules/leselang.md"))
        .expect("Leselang documentation module must exist");
    let roadmap = fs::read_to_string(root.join("docs/leserpent-2-roadmap.md"))
        .expect("Leserpent 2.0 roadmap must exist");

    for invariant in [
        "fn main() = runtime.list(",
        "runtime.read",
        "protocolized GUI and control automation",
        "independent embeddable control language",
        "Leserpent is a reference host",
        "Zero product dependencies do not yet mean host-neutral",
        "hostable Rust crate",
        "narrow FFI boundary",
        "no GUI framework is automatically compatible",
        "developer-owned adapter",
        "generated framework binding",
        "UiAdapterManifest",
        "bind-call",
        "loop-call",
        "choose-call",
        "recover-call",
        "field-call",
        "result bindings",
        "bounded result chains",
        "computed groups",
        "128 UTF-8",
        "durable local",
        "Effect",
        "64 KiB",
        "durable continuation guarantee",
        "SQLite effect journal",
        "LSE",
        "LSH",
        "LSV",
    ] {
        assert!(
            reference.contains(invariant),
            "Leselang reference must preserve current invariant: {invariant}"
        );
    }

    assert!(reference.contains("do not expose\n`async`/`await`"));
    assert!(module.contains("(../leselang-language.md)"));
    assert!(roadmap.contains("(leselang-language.md)"));
}

#[test]
fn leselang_successor_documentation_preserves_atomicity_and_authority_boundaries() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    for invariant in [
        "## Result-Driven Successor",
        "schema-3 representation",
        "schema 3",
        "Journal schema 8",
        "one\ntransaction",
        "original authority envelope",
        "Vm::restore_request",
        "without reevaluating",
        "third suspension",
        "as one unit",
    ] {
        assert!(
            source.contains(invariant),
            "missing successor boundary: {invariant}"
        );
    }
    let mut examples = 0;
    for block in source.split("```leselang\n").skip(1) {
        leserpent_hir::lower(&leselang_syntax::parse(block.split("```").next().unwrap())).unwrap();
        examples += 1;
    }
    assert!(examples >= 8);
}

#[test]
fn leselang_dataflow_documentation_keeps_typed_frames_and_finite_boundaries_explicit() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    for invariant in [
        "## Durable Result Chains",
        "schema 4",
        "typed result\nprojections",
        "Journal schema 9",
        "64 KiB",
        "16-level scope limit",
        "64 steps",
        "mixed exits use",
        "does not replenish",
        "before admitting another effect",
        "as one unit",
    ] {
        assert!(
            source.contains(invariant),
            "missing dataflow contract: {invariant}"
        );
    }
    let section = source.split("## Durable Result Chains").nth(1).unwrap();
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
}

#[test]
fn leselang_conditional_exit_contract_keeps_recovery_and_budget_boundaries_explicit() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    for invariant in [
        "## Conditional Exits",
        "schema 5",
        "Journal schema 10",
        "same scalar",
        "cannot have a child",
        "never reevaluates its predicate",
        "before scalar projection",
        "LSV2404",
        "type, scope and capability preflight",
        "Image-only restore",
        "without rewriting old images",
        "private result frames",
    ] {
        assert!(
            source.contains(invariant),
            "missing conditional-exit contract: {invariant}"
        );
    }
    let example = source
        .split("## Conditional Exits")
        .nth(1)
        .unwrap()
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
}

#[test]
fn named_group_result_contract_keeps_static_members_and_whole_journal_recovery_explicit() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Named Group Result Bindings")
        .nth(1)
        .unwrap()
        .split("## Result-Driven Successor")
        .next()
        .unwrap();
    for invariant in [
        "literal step",
        "pure scalar body",
        "schema 6",
        "bound_parallel",
        "bound_sequential",
        "64 KiB",
        "complete original journal",
        "Vm::restore_request(request)",
        "LSV1409",
        "one transaction",
        "before projection",
        "single-member sequences",
        "schema 10",
    ] {
        assert!(
            section.contains(invariant),
            "missing group-result boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn sequential_group_tail_contract_matches_typed_hir_and_transactional_limits() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Sequential Group Tails")
        .nth(1)
        .unwrap()
        .split("## Result-Driven Successor")
        .next()
        .unwrap();
    for invariant in [
        "63 members",
        "schema 7",
        "group_tail",
        "successor_sequence",
        "reservation is not a dispatch",
        "one transaction",
        "complete journal",
        "LSV1409",
        "original principal",
        "shared fuel",
        "before projection",
        "LSV1404",
        "schema 10",
        "Parallel `all` tails",
        "further result capture",
        "one logical record",
    ] {
        assert!(
            section.contains(invariant),
            "missing group-tail boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(program.function.result_type, leserpent_hir::Type::UiFocus);
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn captured_sequential_successor_contract_preserves_raw_receipts_and_closed_member_frames() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Captured Sequential Successors")
        .nth(1)
        .unwrap()
        .split("## Parallel Group Successors")
        .next()
        .unwrap();
    for invariant in [
        "one captured atomic successor",
        "pure scalar body",
        "schema 8",
        "group_capture",
        "63-member prefix",
        "`groups`",
        "projection version",
        "cold branches",
        "shared fuel",
        "64 KiB",
        "LSV3002",
        "raw receipt",
        "before scalar projection",
        "LSV2404",
        "one transaction",
        "complete journal",
        "LSV1409",
        "schema 10",
        "second",
        "parallel `all`",
    ] {
        assert!(
            section.contains(invariant),
            "missing captured-group boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn parallel_group_successor_contract_keeps_barrier_budget_and_native_batch_boundaries() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Parallel Group Successors")
        .nth(1)
        .unwrap()
        .split("## Group Result Chains")
        .next()
        .unwrap();
    let normalized = section.replace('\n', " ");
    for invariant in [
        "one atomic tail",
        "pure scalar body",
        "2 to 63",
        "schema 9",
        "parallel_group_tail",
        "parallel_group_capture",
        "all-success",
        "out of order",
        "declared member order",
        "one transaction",
        "exactly one request",
        "one journal snapshot",
        "original authority",
        "shared fuel",
        "64 KiB",
        "LSV3002",
        "before scalar projection",
        "durable `LSV2404`",
        "8 MiB",
        "every individual receipt",
        "complete owned",
        "committed successful prefix",
        "LSV1409",
        "Journal schema 10",
        "Rust batch API",
        "single-presentation channel",
        "debugger_session_not_suspended",
        "before creating a session",
        "schema-10 chain contract",
        "Multi-request",
    ] {
        assert!(
            normalized.contains(invariant),
            "missing parallel-tail contract: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Integer)
    );
    assert_eq!(
        program.function.required_capabilities,
        ["runtime.read", "ui.presentation"]
    );
}

#[test]
fn group_result_chain_contract_matches_typed_hir_and_owned_transaction_boundaries() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Group Result Chains")
        .nth(1)
        .unwrap()
        .split("## Group Conditional Exits")
        .next()
        .unwrap();
    let normalized = section.replace('\n', " ");
    for invariant in [
        "multiple captured atomic successors",
        "longest cold chain",
        "64 graph slots",
        "62 prefix members",
        "additional_successor_sequences",
        "Unused reservations",
        "one successor is pending",
        "schema 10",
        "group_dataflow",
        "parallel_group_dataflow",
        "journal schema 10 is unchanged",
        "versioned",
        "legacy v1",
        "raw receipt and next request commit in one transaction",
        "original authority",
        "shared fuel",
        "before every admission",
        "before scalar projection",
        "LSV2404",
        "LSV3002",
        "8 MiB",
        "64 KiB",
        "complete owned journal",
        "frame continuity",
        "LSV1409",
        "retention unit",
        "native single-presentation debugger",
        "Rust batch API",
        "mixed scalar early exits",
        "effectful loops",
        "cold branches",
    ] {
        assert!(
            normalized.contains(invariant),
            "missing group-chain contract: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn group_conditional_exit_contract_keeps_cold_paths_and_atomic_replay_explicit() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Group Conditional Exits")
        .nth(1)
        .unwrap()
        .split("## Result-Driven Successor")
        .next()
        .unwrap();
    let normalized = section.replace('\n', " ");
    for invariant in [
        "before the first capture or between captures",
        "same scalar type",
        "schema 11",
        "group_conditional",
        "parallel_group_conditional",
        "Journal schema 10 is unchanged",
        "schemas 1-10",
        "longest cold path",
        "64 graph slots",
        "type and capability preflight",
        "Unused reservations",
        "all-success barrier",
        "pending or failed member",
        "raw receipt and scalar exit commit in one transaction",
        "first committed exit or successor",
        "original authority",
        "shared fuel",
        "before any scalar exit or admission",
        "LSV2404",
        "LSV3002",
        "8 MiB",
        "64 KiB",
        "complete owned journal",
        "without reevaluating source",
        "can return without another suspension",
        "mandatory capture",
        "schema downgrades",
        "LSV1409",
        "retention unit",
        "native single-presentation debugger",
        "Rust batch API",
        "before creating a session",
        "effectful guards/operands",
    ] {
        assert!(
            normalized.contains(invariant),
            "missing group-conditional contract: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Boolean)
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
    let leserpent_hir::Effect::Compute { expression } = program.function.effect else {
        panic!()
    };
    let leserpent_hir::computation::Computation::Bind { body, .. } = *expression else {
        panic!()
    };
    assert!(body.is_result_flow());
    assert!(!body.is_result_chain());
    assert_eq!(body.atomic_flow_bound(), Some(2));
}

#[test]
fn leselang_conversion_contract_connects_computation_to_validated_host_text() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Explicit Scalar Conversions")
        .nth(1)
        .unwrap()
        .split("## Bounded Pure Loops")
        .next()
        .unwrap();
    for invariant in [
        "to_string",
        "parse_integer",
        "parse_boolean",
        "non-empty ASCII decimal",
        "Leading zeros in text",
        "LSV1408",
        "never the input",
        "4096-byte",
        "shared fuel",
        "original host validators",
        "all-or-nothing",
        "unknown operators",
        "journal schema 10",
        "no storage-layout migration",
    ] {
        assert!(
            section.contains(invariant),
            "missing conversion boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::UiSetFormValue
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn leselang_recovery_documentation_keeps_data_errors_separate_from_host_failures() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Pure Calculation Recovery")
        .nth(1)
        .unwrap()
        .split("## Result Bindings")
        .next()
        .unwrap();
    for invariant in [
        "same scalar type",
        "enclosing scope",
        "even when cold",
        "LSH1411",
        "set is closed",
        "LSV1401",
        "LSV1408",
        "never refunded",
        "not recoverable",
        "host failure",
        "journal schema 10",
        "duplicate results replay",
        "not implement recovery around host effects",
    ] {
        assert!(
            section.contains(invariant),
            "missing recovery boundary: {invariant}"
        );
    }
    let examples = section
        .split("```leselang\n")
        .skip(1)
        .map(|block| {
            leserpent_hir::lower(&leselang_syntax::parse(block.split("```").next().unwrap()))
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(examples.len(), 2);
    assert_eq!(
        examples[0].function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::Integer)
    );
    assert!(examples[0].function.required_capabilities.is_empty());
    assert_eq!(
        examples[1].function.result_type,
        leserpent_hir::Type::UiSetFormValue
    );
    assert_eq!(
        examples[1].function.required_capabilities,
        ["ui.presentation"]
    );
}

#[test]
fn leselang_loop_documentation_is_executable_and_keeps_the_pure_boundary_explicit() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    for invariant in [
        "## Bounded Pure Loops",
        "0 through 1024",
        "state transitions, not condition checks",
        "LSV1406",
        "does not receive fresh fuel",
        "no mid-loop checkpoint or host effect",
        "This does not add effectful loops",
    ] {
        assert!(
            source.contains(invariant),
            "missing loop boundary: {invariant}"
        );
    }
    let mut examples = 0;
    for block in source.split("```leselang\n").skip(1) {
        let program = block.split("```").next().unwrap();
        if program.contains("loop(") {
            leserpent_hir::lower(&leselang_syntax::parse(program)).unwrap();
            examples += 1;
        }
    }
    assert!(
        examples >= 2,
        "pure and result-bound loop examples must compile"
    );
}

#[test]
fn leselang_concurrency_contract_separates_engines_roots_batches_and_host_namespaces() {
    let source = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = source
        .split("## Concurrency Model")
        .nth(1)
        .unwrap()
        .split("## Current Boundary And Next Proof")
        .next()
        .unwrap();
    for invariant in [
        "multiple isolated execution contexts with bounded host workers",
        "One mutable engine is entered serially",
        "one VM can suspend multiple roots",
        "all-success barrier",
        "No process-global interpreter lock",
        "same journal namespace",
        "does not rerun source or refill fuel",
        "attempt-fenced leases",
        "local cache, not a global\nqueue count",
        "journal-local, not globally unique",
        "persisted, validated\nadapter-level identity mapping",
        "resource lane",
        "fewest delivery attempts",
        "numeric admission order",
        "fixed eligible cohort",
        "without changing wire formats",
        "reports `LSV4017`",
        "not a global FIFO or tenant-fairness guarantee",
        "Host Admission And Backpressure",
        "trusted host policy",
        "inside the admission write transaction",
        "DispatchClaim::Backpressured",
        "not\n`None`",
        "does not issue a lease or increment attempts",
        "Already admitted chains and group tails",
        "the same limits to all workers in one journal namespace",
        "outbox bounds, not\na total memory or CPU ceiling",
        "not persisted in continuation or journal wire formats",
        "native\nparallel batches still fail preflight",
        "Scheduler faults use `LSV2500` through `LSV2503`",
        "`LSV2401` through `LSV2404` retain their meanings",
        "Restore And Allocator Recovery",
        "high-water mark in the same transaction",
        "one consistent write-locked snapshot",
        "unused cold group\nreservations",
        "original watermark before repair",
        "a high imported identity cannot legitimize a forged reservation",
        "Compaction never lowers the watermark",
        "Repair cannot reconstruct identities",
        "does not scan\nthe journal on every allocation",
        "Bounded Host Ingress",
        "host-owned, single-use pre-admission handle",
        "total attempts including the first",
        "VM-free and journal-free",
        "pinned at submission",
        "bounded pure preparation may repeat",
        "no accepted root receives fresh fuel through this API",
        "not cloneable or deserializable",
        "observations, not checkpoint/replay authority",
        "no hidden queue, timer,\nworker pool or global lock",
        "Backoff supplies neither jitter nor fairness",
        "Native debugger starts do not automatically opt into deferred admission",
    ] {
        assert!(
            section.contains(invariant),
            "missing concurrency boundary: {invariant}"
        );
    }
    let reference =
        fs::read_to_string(repository_root().join("docs/leselang-language.md")).unwrap();
    assert!(reference.contains("(leselang-embedding.md#concurrency-model)"));
    assert!(reference.contains("(leselang-embedding.md#dispatch-selection)"));
    assert!(reference.contains("(leselang-embedding.md#host-admission-and-backpressure)"));
    assert!(reference.contains("(leselang-embedding.md#bounded-host-ingress)"));
}

#[test]
fn leselang_embedding_separates_language_hosts_and_future_shell() {
    let root = repository_root();
    let embedding = fs::read_to_string(root.join("docs/leselang-embedding.md"))
        .expect("Leselang embedding architecture must exist");
    for invariant in [
        "fully independent of Gewyvern and Leserpent",
        "GUI automation is one host profile",
        "## Agent-First Syntax",
        "### Shared Helper Source Instance",
        "helper_instance::lower_helper_instance",
        "Current-limit cache checks precede argument callbacks",
        "Combined output fits before materialization",
        "Source reservation commits before the single native factory",
        "Mandatory whole-output admission runs once",
        "one helper instance, not a complete independent compiler",
        "### Shared Bounded Helper Return Join",
        "### Shared Staged Helper Instance Completion",
        "helper_instance_finish::finish_helper_instance",
        "frontend now uses this shared completion stage",
        "One original source counter crosses the recursive/completion boundary",
        "Complete cold output and all scalar facts precede native operand checks",
        "including\nunused parameters",
        "staged instance completion, not a complete independent compiler",
        "helper_join::HelperJoin",
        "The product compiler now delegates return joining to this shared entry",
        "Both cold inputs and combined folded weights precede native observation",
        "Original native cost hooks run once per Host occurrence",
        "merged by native pointer identity",
        "bounded return joining, not a complete independent compiler",
        "caller reservations are neither altered nor refunded",
        "capability references, not syntax or",
        "generation, validation, composition and recovery",
        "edited source must not silently reuse an old continuation",
        "Untrusted GUI text and host results remain data",
        "this section introduces no new syntax",
        "shell for nuis OS and sirius kernel",
        "does not require an OS implementation now",
        "host/profile -> language contracts and core",
        "explicit developer-owned adapters or schema-generated bindings",
        "VM fuel cannot preempt arbitrary",
        "never host stack frames or native object pointers",
        "not full semantic independence",
        "reference VM can disable its default SQLite backend",
        "full host-neutral runtime/recovery separation remains work",
        "Two independent host schemas",
        "leselang/language-vm/host-neutral-embedding",
        "leselang-runtime-core",
        "AdmissionAdapter<Input>",
        "independent repository has its own manifests, version and CI",
        "core directory has no Cargo manifest and is not a package entry point",
        &format!(
            "facades, not the independent repository's {} packages",
            upstream::NATIVE_VERSION
        ),
        "remain product adapters despite their historical names",
        "not a second scheduler implementation",
        "typed language-operation schema or complete evaluator acceptance gate",
        "### Shared Bounded Pure Execution",
        "evaluate_pure_in_scope",
        "not cold static type checking",
        "delegates pure operand, loop, fold, list and operator execution",
        "pure execution, not complete source-to-effect suspension or durable host-neutral VM",
        "### Shared Atomic Call Preparation",
        "prepare_call_in_scope",
        "All values are evaluated before native domain callbacks",
        "there is no per-argument prefix clone or repeat physical-tree walk",
        "This module never dispatches effects or creates receipts",
        "catalog entry charges one call-root fuel unit",
        "preparation, not full effect dispatch, suspension or durable host-neutral execution",
        "### Shared Effect Control And Capture",
        "### Shared Native Source Call Bridge",
        "### Shared Scalar Source Lowering",
        "### Shared Scalar Source Control",
        "### Shared Scalar Source Bindings",
        "### Shared Scalar Source Loops",
        "### Shared Scalar Source Folds",
        "### Shared Native Projection Source",
        "### Shared Helper Body Hygiene",
        "helper_hygiene::hygienic_helper_body",
        "Whole physical and cold lexical preflight precedes every fresh-name callback",
        "stable owned source-name pool",
        "Native slots need no Clone/Debug/serde/Send bound",
        "Failure/unwind drops the consumed body",
        "Hygiene is not a type certificate or a complete helper compiler",
        "Cached reference template cloning remains adapter policy",
        "### Shared Helper Signatures And Arguments",
        "helper_source::helper_parameters",
        "helper_source::lower_helper_arguments",
        "six exact scalar parameter tokens",
        "Arguments lower once in declaration order",
        "separate aggregate physical budgets",
        "Dynamic observations are not helper argument type certificates",
        "shared helper argument preparation, not declaration graph compilation",
        "### Shared Helper Declaration Admission",
        "helper_declarations::accept_helper_declarations",
        "Declaration checks retain supplied-order error priority",
        "Pending-frontier bounds precede reservation growth",
        "borrowed header/physical admission, not complete helper lowering or\nexecution authority",
        "Complete helper body/return lowering and registry lifecycle",
        "### Shared Helper Dependency Planning",
        "helper_dependencies::helper_dependency_order",
        "All physical helper trees precede dependency scanning",
        "lexically smallest ready helper",
        "planned, not compiled or dispatched",
        "Discard the cursor on lowering failure",
        "not an IR-to-bytecode compiler",
        "dependency planning, not complete declaration validation or template\nexpansion",
        "### Shared Helper Parameter Wrappers",
        "helper_bindings::bind_helper_arguments",
        "One aggregate meter includes wrappers, operands and body",
        "Parameter aliases cannot capture caller operands",
        "Output shape is not complete cold lexical or scalar type acceptance",
        "owned parameter wrapper\nconstruction, not a generic template cache",
        "### Shared Owned Helper Templates",
        "helper_templates::HelperTemplate",
        "Physical template shape is not source-expanded cost",
        "each attempt before the native factory",
        "Node count and maximum depth must match exactly",
        "template storage and materialization, not a global registry, durable cache",
        "### Shared Helper Expansion Reservation",
        "### Shared Source Cost Measurement",
        "### Shared Normal Return Composition",
        "### Shared Lowered Helper Body Admission",
        "### Shared Helper Body Source Preparation",
        "### Shared Helper Registry Assembly",
        "### Shared Program Assembly",
        "program_source::assemble_program",
        "explicit once-only native entry lowerer",
        "Public entry source preflight precedes native helper work",
        "Complete registry -> entry lowering -> mandatory final admission",
        "original entry, native output and",
        "State may move between assembly stages",
        "not a stable-address or pinning guarantee",
        "shared program assembly, not complete generic recursive",
        "Only fully admitted output reaches product `HirProgram` creation",
        "multi-function product compiler",
        "legacy single-function compiler retains its existing path",
        "helper_registry::assemble_helper_registry",
        "owned caller-supplied registry state",
        "Prepare and register one ready helper before advancing",
        "Registration requires the exact original declaration signature",
        "Return owned state only after complete assembly",
        "not transactional rollback of external storage or native side effects",
        "product compiler now delegates dependency-ordered registry assembly",
        "shared registry orchestration, not complete generic recursive compilation",
        "exact source charges 1, 4, 4",
        "fuel advances 100 -> 97",
        "helper_body_source::lower_helper_body",
        "The core owns the exact scalar signature",
        "Whole cold source checks precede native lowering",
        "One original source counter crosses body recursion and admission",
        "product helper compiler now delegates source preparation",
        "helper source preparation, not a complete independent compiler",
        "body accounting advances 10 -> 13",
        "fuel\nadvances 100 -> 95",
        "### Shared Native Result Binding Source",
        "binding_source::lower_binding_source",
        "Value, Body, then Finish, each at most once",
        "Whole cold source and lexical preflight precedes every native hook",
        "One aggregate physical output meter precedes Finish",
        "Full generic native child compilation",
        "### Shared Native Choice Source",
        "choice_source::lower_choice_source",
        "Whole cold source and nested choice signatures precede every hook",
        "Complete bounded pure When preflight precedes boolean corroboration",
        "Both bounded branches precede the explicit fallible type comparator",
        "native choice construction, not a complete independent source",
        "### Shared Flat Native Group Source",
        "group_source::lower_flat_group_source",
        "All root names and cold source headers precede member lowering",
        "Lower all members, then admit all members, in declaration order",
        "Atomic candidacy is not a type or schema certificate",
        "flat native group source assembly, not complete child source compilation",
        "### Shared Flat Native Repeat Source",
        "repeat_source::lower_flat_repeat_source",
        "Complete shifted physical and source reservations precede every factory",
        "The original body becomes iteration_1; only later instances call a native factory",
        "All generated atomic candidates precede native admission",
        "bounded repeat source assembly,\nnot a loop executor, dispatcher, complete child compiler or suspension lifecycle",
        "### Shared Owned Sequential Source",
        "sequence_source::lower_sequence_source",
        "Cold headers and the whole source precede child lowering",
        "Expanded names and one shifted output budget precede every admission",
        "owned\nsequential source composition, not complete child compilation",
        "### Shared Owned Repeat-Sequence Source",
        "repeat_sequence_source::lower_repeat_sequence_source",
        "All cold repeat and group headers precede one sequence-template lowering",
        "Reserve the complete flattened member forest before every factory",
        "The first template moves; later factories borrow its exact unprefixed rows",
        "owned repeat-sequence\nassembly, not complete child compilation",
        "### Shared Sequential Reply Sessions",
        "sequence_evaluation::SequenceEvaluation::start",
        "Whole cold shape and declarations precede fuel and preparation",
        "Exactly one member may await a reply",
        "Accepted replies advance before handoff, never implicitly prepare successors",
        "a parsed sequential\nin-memory vertical slice, not the complete independent language/VM gate",
        "this session does not replace or wrap that scheduler",
        "### Shared Accepted Binding Re-entry",
        "effect_reentry::resume_accepted_effects",
        "preflights the whole original body and current cold schemas before restoration",
        "in-memory accepted binding re-entry, not a\ncomplete generic compiler or durable VM",
        "does not preempt or pay for arbitrary native work",
        "### Shared Borrowed Control Sessions",
        "effect_session::EffectSession",
        "Waiting and terminal polls are inert",
        "Acceptance marks Ready but never restores, prepares or projects output",
        "Close before callbacks and owned cleanup",
        "an in-memory borrowed control session, not a complete independent VM",
        "### Shared Recursive Native Control Source",
        "control_source::lower_control_source",
        "Whole cold checks precede every native hook",
        "Borrow original native type observations, never clone a type frame",
        "One aggregate shifted output budget",
        "Whole-output native admission runs once before handoff",
        "source composition, not a complete independent compiler",
        "### Shared Bound Native Projection Source",
        "### Shared Native Host Source",
        "### Shared Opaque Host Flow Typing",
        "### Shared Fixed Source Signatures",
        "### Shared Exact IR Child Cursors",
        "### Shared Cursor Purity Inspection",
        "### Catalog-Driven Expression Compilation",
        "### Catalog-Driven Multi-Function Compilation",
        "catalog_program::compile_catalog_program",
        "All declarations, including unused helpers, precede native compilation hooks",
        "closed parameter scopes",
        "recompiles bodies instead of cloning native",
        "max_compilation_nodes",
        "max_expansion_depth",
        "the acyclic helper portion of the catalog expression profile",
        "catalog_source::compile_catalog_source",
        "Whole cold structure and catalog policy precede native compiler hooks",
        "closed-profile source-to-session vertical proof",
        "not complete\nindependent language/VM acceptance",
        "pending sibling cursor stack, not a wide node frontier",
        "reverse DFS and early effect rejection",
        "structural bound, type certificate, native admission or execution authority",
        "this walk adds no hidden node/depth ceilings or execution fuel",
        "Computation::children()",
        "structural metadata, not native payload admission or execution authority",
        "source_call::fixed_named_operands",
        "private source metadata decoding, not schema or execution authority",
        "flow_typing::infer_host_flow_type",
        "mixed Host/Call Bind/Choose flow",
        "Whole cold structure precedes native work",
        "Native admission owns hidden graph safety",
        "opaque leaf flow typing, not complete native graph compilation",
        "No canonical reparse occurs inside host type admission",
        "### Shared Mixed Host Group Typing",
        "flow_typing::infer_host_group_flow_type",
        "selected declaration pair admission",
        "One original schema row on every member path",
        "before prefix clones or semantic type queries",
        "Type success does not widen executable source profiles",
        "flat mixed group typing, not nested native graph compilation",
        "### Shared Flat Native Group Observations",
        "One member observation representation across native and computed groups",
        "Private native graph bounds remain explicit adapter policy",
        "### Shared Borrowed Native Graph Inspection",
        "native_graph::inspect_native_graph",
        "Declaration-order DFS with one sibling cursor per open group",
        "Physical visit before View; arity before Child; inline Leaf checks",
        "not whole-cold type admission",
        "Physical nesting does not",
        "consumes no borrowed graph and publishes no partial summary",
        "### Shared Closed Native Member Admission",
        "native_group::admit_native_group_members",
        "member-slice admission, not graph typing",
        "All member names precede any native pair admission",
        "fixed bounded borrowed name table",
        "Complete native graph and payload bounds remain separate gates",
        "Native name/admission errors retain member index and phase without payload",
        "### Shared Fresh Native Export Assembly",
        "native_group_exports::observe_native_group_exports",
        "All cold names before operation",
        "Mandatory once-only whole-signature native admission",
        "No cached member view or grant is accepted",
        "Owned observation prefixes release without partial output",
        "Mutable export metadata is not current authority",
        "### Shared Fresh Closed Signature Comparison",
        "native_group_signature::compare_native_group_signatures",
        "Complete left then right",
        "Same name spelling is not native row identity",
        "Aliased slices do",
        "Heterogeneous native member representations remain adapter-owned",
        "Different signatures never form",
        "Side/member errors stay matchable without private formatting",
        "A true comparison is not future authority",
        "### Shared Fresh Closed Member Lookup",
        "native_group_lookup::lookup_native_group_member",
        "Invalid ceiling and query precede",
        "Complete member names precede selected native",
        "A matching prefix cannot hide an invalid or duplicate tail",
        "Missing members never query native operations",
        "One once-owned native admission on the original member",
        "Legacy external",
        "Borrowed selection is not future authority",
        "### Shared Language Group Shape Preflight",
        "One shape gate for native and language groups",
        "Each original label is borrowed",
        "Language shape accessors are infallible and non-native",
        "Existing diagnostics keep their phase and",
        "Source labels keep their stricter lexical grammar",
        "Shape success does not admit a native graph or effect",
        "flat native graph type observation, not recursive native graph",
        "cannot masquerade",
        "host_source::lower_host_source",
        "One Host root is not an opaque graph certificate",
        "Computed-argument calls keep their separate shared call path",
        "not complete generic native schema",
        "bound_projection_source::lower_bound_projection_source",
        "Missing or scalar bindings never query native exports",
        "Cold projection metadata and minimum output bounds precede every query",
        "Reference member frontend delegates bound source construction",
        "Field lowering retains its existing child-error-first path",
        "Reference field frontend delegates staged source construction",
        "closed-name-before-export diagnostics",
        "Pure/bounds checks precede actual export admission",
        "type observation still grants neither result acceptance nor dispatch authority",
        "Structured native reply to projected control is proven",
        "bound type-directed projection construction, not result acceptance",
        "helper_body::LoweredHelperBody::prepare",
        "body admission, not complete helper source compilation or execution authority",
        "Complete cold physical and lexical checks precede pure inference and callbacks",
        "Pure helpers require independently corroborated scalar returns",
        "Native validation runs once before cost measurement and registry insertion",
        "compares canonical validation's actual return type with the lowerer's reported",
        "helper_returns::HelperReturns",
        "normal-return composition, not complete helper source lowering or execution",
        "Complete cold inputs precede return-route analysis",
        "Every cold continuation copy is reserved before its factory",
        "Only return-route binders expose locals to continuations",
        "Each factory output must preserve exact physical node",
        "Native failures are never normal returns or recovery success",
        "source_cost::measure_source_cost",
        "Whole language and folded preflight precedes every native cost observer",
        "including optional none",
        "from that language root",
        "Depth checks precede node checks",
        "source cost measurement, not a type certificate, canonical text budget,\nexecution fuel or authority",
        "helper_expansion::reserve_helper_expansion",
        "Call roots and original operands are already charged",
        "Node limits precede shifted body depth and native operand observation",
        "Successful reservations survive downstream failure",
        "Source cost is not physical template shape or runtime fuel",
        "budget reservation, not cost measurement, a type certificate or execution\nauthority",
        "projection_source::lower_projection_source",
        "ProjectionSourceEnvironment",
        "Native result observations need no Clone/Debug/serde/Send bound",
        "before field export\nqueries",
        "construction/type observations, not result acceptance or effect\nauthority",
        "Reference field child-error precedence remains unchanged",
        "shared projection source, not a complete helper/result-capture compiler",
        "bounded pure scalar folds",
        "items, initial, then next",
        "integer literal from 0 through 64",
        "Empty and zero-limit folds still\ncompile and type-check next",
        "Collection exhaustion never returns a truncated result",
        "independent suspension and durable-restart proof",
        "bounded pure scalar loops",
        "initial, while, then next",
        "integer literal from 0 through 1024",
        "Zero iterations still compile\nand type-check both bodies",
        "source metadata, not generated IR nodes",
        "Loop exhaustion, fuel exhaustion and native failures are not\ncalculation fallback success",
        "1024 active bindings including the prefix",
        "Initializers see the\nparent scope; bodies see the new binding",
        "Unbound references remain explicit native aliases",
        "complete cold IR inference against the exact runtime prefix remains mandatory",
        "64 entries and 4096 aggregate UTF-8 bytes",
        "Literal list buffers move without speculative prefix copies",
        "effect branches in the reference compiler",
        "construction, not generic helper or host-result source lowering",
        "23 binary and 7 unary operators",
        "do not replace complete lexical cold type inference",
        "a second copy; folding does not refund source construction cost",
        "source construction, not a complete generic source compiler or type certificate",
        "original schema and AST argument names",
        "submitted names precede operand lowering",
        "original submitted and declaration positions",
        "atomic source-call bridge,\nnot full source lowering or type inference",
        "### Shared Native Source Call Completion",
        "source_call::LoweredSourceCall::finish_call",
        "SourceCallFinishLimits",
        "current whole-call limits",
        "once-only native operation mapping",
        "Mandatory once-only whole-call admission",
        "Schema borrowing does not freeze interior domain state or live authority",
        "native call completion, not complete generic\nsource compilation",
        "evaluate_effects_in_scope",
        "three explicit non-dispatching hooks",
        "schemas precede fuel and actual value queries",
        "restoration/acceptance protocol remains host-owned",
        "in-memory control/capture proofs, not independent source-to-effect durable pipelines",
        "### Shared Pending Reply Ownership",
        "live authority, borrowed reply view, type, then value validation",
        "exact original input and keeps the pending frame",
        "Native unwind records HostUncertain and releases the",
        "single-handle handoff, not durable or global replay authority",
        "borrowed observation checkpoint",
        "not a migration of persistent frames into the generic core",
        "read-only admission snapshot",
        "debug output contains scheduling metadata only",
        "Snapshots can become stale",
        "Cleanup panics are not swallowed",
        "payload-free terminal reason",
        "AdmissionEnd",
        "legacy `Finished { attempts }`",
        "Acceptance is not output delivery or execution completion",
        "not a\nrejection or automatic replay permission",
        "explicit pending-or-terminal ownership state",
        "before they enter the return slot",
        "Only explicit pre-publication pressure can rearm input",
        "pure policy preflight",
        "bounded exhaustion diagnostic",
        "Direct permanent host rejections remain verbatim",
        "must-use ownership diagnostics",
        "conditional thread ownership",
        "Attempts, the observed clock",
        "These tests cover\nadmission only",
        "### Shared Fuel Accounting",
        "### Shared Language Values",
        "host-neutral scalar data",
        "not conversion wrappers",
        "64 entries and 4096 combined UTF-8 bytes",
        "Plain-string decoding retains its legacy decode-then-validate boundary",
        "Source constructor node/depth costs remain HIR-owned",
        "not a host schema, suspension engine",
        "### Shared Scalar Operations",
        "closed scalar operation semantics",
        "already evaluated operands",
        "no input payload",
        "Short-circuiting and fuel charging remain evaluator-owned",
        "not full\nexpression-evaluator independence",
        "### Shared Scalar Control Decisions",
        "left-value short-circuit decision",
        "Deferred values are not validation certificates",
        "condition-first typed loop accounting",
        "move-only, non-default and non-serde",
        "not a second\ninterpreter",
        "### Shared Bounded Fold Traversal",
        "owned bounded fold traversal",
        "never truncate",
        "moves original text buffers in source order",
        "metadata-only Debug",
        "not complete expression-evaluator independence",
        "### Shared Bounded List Construction",
        "shared incremental list bounds",
        "check before allocating a copy",
        "logical bounds, not capacity or allocator guarantees",
        "not a lasting validation\ncertificate",
        "### Shared Borrowed Lexical Frames",
        "shared borrowed-name lexical bookkeeping",
        "frame-relative slots",
        "detaches the entire suffix before value destructors",
        "data view, not a redacted observation",
        "not an authority fence or saved execution frame",
        "Durable\ncaptures remain owned",
        "HIR preflight shares the same lexical guard",
        "not visited-node budgets",
        "Restored projection preflight uses the same guard",
        "does not widen legacy projection versions",
        "### Shared Ordered Scalar Projections",
        "opaque-key ordered scalar projection validation",
        "single-pass borrowed schema",
        "Payload-free projection errors",
        "operation-specific domains remain adapter-owned",
        "not a lasting projection certificate",
        "two unrelated projection schemas",
        "not a generic host-operation or suspension engine",
        "### Shared Typed Calculation Recovery",
        "typed closed calculation recovery class",
        "not inferred from diagnostic strings",
        "move-only, non-serde failure value",
        "Metadata-only failure Debug",
        "typed failures until the outer fault boundary",
        "does not implement fallback evaluation or host-effect recovery",
        "### Shared Structural Walk Accounting",
        "checked host-granted structural accounting",
        "depth is checked before node count",
        "readonly physical-frontier check, not a reservation",
        "Source weights and graph policy remain HIR-owned",
        "Effect and computation budgets stay separate",
        "not a type, authority or lasting graph certificate",
        "### Shared Named Host Signatures",
        "opaque-key native parameter metadata",
        "Required presence is not non-nullness",
        "borrowed named-shape preflight without domain\ncallbacks",
        "positions without submitted-key or domain payloads",
        "All 70 reference host signatures directly specialize the core metadata",
        "not a generic operation registry or effect evaluator",
        "### Shared Accepted Scalar Contracts",
        "### Shared Borrowed Argument Binding",
        "zero-allocation borrowed declaration-order view",
        "original parameter references and original input\nindices",
        "not native interior mutation or authority",
        "Source binding changes no saved-HIR order policy",
        "not a value evaluator or dispatch/suspension engine",
        "### Shared Native Operation Catalog",
        "host-owned operation keys, parameter domains, result\ndescriptors and required capability labels",
        "exact version before native key lookup",
        "not execution authority",
        "All 70 reference operations now resolve source names and metadata through this\ncatalog",
        "not generic typed HIR or a complete evaluator",
        "### Shared Host-Parameterized Control IR",
        "same control-node representation used by reference lowering and VM residuals",
        "borrowed child traversal includes cold branches in declaration order",
        "not type or execution authority",
        "generic IR data and reference-host execution proofs, not two complete native\nlanguage pipelines",
        "Rust enum-member `use` imports should target",
        "### Shared Native Argument Typing",
        "borrowed, unchecked expression facts",
        "purity, type, literal consistency, bounds, domain",
        "complete named shape before native domain methods",
        "same cold-aware IR bridge",
        "not checked IR or execution permission",
        "Dynamic type success is not actual value/domain acceptance",
        "### Shared Bounded Pure Type Inference",
        "real inference over the\nsame shared IR",
        "host-owned field, member and\ntype-join queries",
        "only common exports, never a branch union",
        "the entire pure physical tree are preflighted\nbefore native metadata cloning or queries",
        "all cold operands and zero-limit bodies",
        "corroborates pure residual types after the mandatory\ncanonical roundtrip",
        "typed preparation proofs, not complete source-to-effect language pipelines",
        "### Shared Bounded Atomic Call Inference",
        "real shared Call IR to native signatures",
        "One aggregate physical budget includes the call root and every argument tree",
        "before native\ncatalog comparisons, metadata cloning or type/domain queries",
        "Declaration-order checks preserve original input and parameter positions",
        "return the original borrowed result declaration",
        "corroborates residual Call types after the existing\ncanonical roundtrip",
        "not complete host-neutral effect-flow typing",
        "### Shared Call-Only Atomic Preparation",
        "pure Bind/Choose wrappers and one call on every path",
        "Three phases preserve the complete cold boundary",
        "every cold terminal schema and named shape are checked before type\nqueries or prefix cloning",
        "the exact same declaration\non every path, not merely equal result tags",
        "One guarded lexical type scope is reused",
        "the original borrowed result declaration, not an executable\nprepared request",
        "corroborates eligible prepared calls after the old canonical\nand prepared-operation gates",
        "not complete independent\nsource-to-effect or suspension pipelines",
        "### Shared Call-Result Dataflow Typing",
        "call result binding,\nfield projection and subsequent calls or pure scalar tails",
        "explicit declaration-to-query-type mapping",
        "not validate an actual host reply or create a receipt",
        "whole physical tree is checked before any native callback",
        "all cold call sites, not the selected execution path",
        "only common exports, never a union",
        "checks eligible all-call capture chains after canonical\nroundtrip and legacy source validation",
        "type observation, not an independent\nsource-to-effect or suspension engine",
        "### Shared Flat Named Group Typing",
        "### Shared Closed Group Export Observation",
        "group_exports::observe_group_exports",
        "group export observation, not full source lowering, flow typing or authority",
        "Complete cold physical and candidate-route checks precede native hooks",
        "Native schemas and opaque graphs remain adapter policy",
        "final leftmost observation",
        "no native Clone/Debug/serde/Send/PartialEq requirement",
        "original schema identity, exact fuel and scope cleanup",
        "explicit flat named group typing",
        "pure preparation ending in one uniform original operation\ndeclaration",
        "schema row identity for each member precedes prefix cloning and type queries",
        "original branch declaration matching and closed\nordered group metadata construction",
        "only the enclosing lexical prefix, never earlier member\nreceipts or sibling locals",
        "corroborates all-call groups after legacy structure and\ncanonical source gates",
        "group type metadata, not actual group replies or execution scheduling",
        "### Shared Received Host Results",
        "actual received-result\ntype and value validation",
        "result kind before native value validation",
        "no reply or schema buffer is copied",
        "TypeMismatch versus InvalidValue(original_error)",
        "revalidates bound raw results before projection or successor\nmaterialization",
        "static-call/received-value proofs, not complete\nindependent source-to-effect or suspension pipelines",
        "## Repository Extraction Readiness",
        "not an automatic version-triggered move",
        "Pinned dependency cutover does not close full runtime acceptance",
        "mandatory VM SQLite linkage",
        "explicit closed scalar-type alternatives",
        "borrowed type-before-bounds preflight",
        "not authority or a lasting value certificate",
        "All 70 reference operations retain their exact accepted-type matrix",
        "not a generic effect evaluator or\nautomatic GUI adapter",
        "host-granted fuel accounting",
        "validated saved\nremaining fuel",
        "fuel wire fields remain unchanged",
        "not a sandbox or callback preemption",
        "### Shared Scheduler Clock",
        "portable scheduler-clock arithmetic",
        "parameter preflight before expiry cleanup",
        "do not wait for a SQLite writer lock",
        "overflow-to-pinned-deadline clamp",
        "No absolute-time wire field or journal schema changes",
        "Current-time validation is distinct from future-time construction",
        "one-millisecond future lease",
        "Pressure observation never\nreaps execution deadlines",
        "A due execution deadline takes precedence",
        "Retry overflow remains `LSV2203`",
        "### Shared Retry Delay Arithmetic",
        "pure capped exponential delay arithmetic",
        "without allocation or exponent-sized loops",
        "does not weaken policy validation",
        "Admission attempts, delivery attempts and semantic retries remain distinct budgets",
        "restarting with zero default fuel between retries",
        "adds no policy or wire fields and is not evaluator independence",
        "OS integration is a deferred direction",
    ] {
        assert!(
            embedding.contains(invariant),
            "Leselang embedding architecture lacks boundary: {invariant}"
        );
    }
    for path in [
        "docs/leselang-language.md",
        "docs/leserpent-2-architecture.md",
        "docs/architecture-blueprint.md",
        "docs/architecture-evolution.md",
    ] {
        let source = fs::read_to_string(root.join(path)).expect("architecture page must exist");
        assert!(source.contains("(leselang-embedding.md)"), "{path}");
        assert!(!source.contains("the \"JavaScript\" of Leserpent automation only"));
    }
    let module = fs::read_to_string(root.join("docs/modules/leselang.md")).unwrap();
    assert!(module.contains("(../leselang-embedding.md)"));
}

#[test]
fn documentation_index_routes_to_each_small_domain_module() {
    let root = repository_root();
    let index = fs::read_to_string(root.join("docs/index.md")).expect("docs index must exist");

    for module in MODULES {
        assert!(
            index.contains(&format!("(modules/{module})")),
            "docs index must route to {module}"
        );

        let path = root.join("docs/modules").join(module);
        let source = fs::read_to_string(&path).expect("documentation module must exist");
        assert!(
            source.lines().count() <= 60,
            "module must stay compact: {module}"
        );
        assert!(
            source.contains("## Start"),
            "module needs a start path: {module}"
        );
        assert!(
            markdown_link_targets(&source).len() >= 5,
            "module needs useful routing: {module}"
        );
    }
}

#[test]
fn architecture_shelf_defines_one_protocolized_debugging_fabric() {
    let root = repository_root();
    let blueprint = fs::read_to_string(root.join("docs/architecture-blueprint.md"))
        .expect("canonical architecture blueprint must exist");
    let coordination = fs::read_to_string(root.join("docs/architecture-coordination.md"))
        .expect("architecture coordination contract must exist");
    let evolution = fs::read_to_string(root.join("docs/architecture-evolution.md"))
        .expect("architecture evolution contract must exist");
    let monorepo = fs::read_to_string(root.join("docs/monorepo-stack.md"))
        .expect("monorepo stack guide must exist");
    let bridge = fs::read_to_string(root.join("apps/leserpent/README.md"))
        .expect("Web compatibility bridge documentation must exist");

    for invariant in [
        "replayable, protocolized network debugging fabric",
        "## Four Planes",
        "### Evidence Plane",
        "### Authority Plane",
        "### Intent Plane",
        "### Presentation Plane",
        "### Advisory Sideplane",
        "one kernel/container boundary -> one Gewyvern service",
        "one leserpentd authority      -> many Gewyvern services",
        "one Leserpent client          -> many independent leserpentd authorities",
        "## The Advantage Zone",
        "## Scope Guardrails",
        "silvortex-bounded-io",
        "silvortex-identity",
        "gewyvern-install-contract",
    ] {
        assert!(
            blueprint.contains(invariant),
            "canonical blueprint lacks invariant: {invariant}"
        );
    }

    let (minor_line, _) = env!("CARGO_PKG_VERSION")
        .rsplit_once('.')
        .expect("workspace version must be semantic");
    let priorities_heading = format!("## Current {minor_line}.x Priorities");
    for invariant in [
        "## Compatibility Bridge Rule",
        priorities_heading.as_str(),
        "Horizon 2: Remove Boundary Debt",
        "A shared checkout does not imply shared\nauthority",
        "Managed persistence must not become a second authority",
    ] {
        assert!(
            coordination.contains(invariant)
                || evolution.contains(invariant)
                || monorepo.contains(invariant),
            "architecture shelf lacks invariant: {invariant}"
        );
    }

    assert!(bridge.contains("ASP.NET/TypeScript compatibility bridge"));
    assert!(bridge.contains("不再新增只存在于 managed runtime 的 control-plane 语义"));
    for stale in [
        "2.0 目标",
        "目标 2.0",
        "即时 gRPC",
        "最小 ASP.NET Core control-plane 骨架",
    ] {
        assert!(
            !bridge.contains(stale),
            "Web bridge documentation restored stale architecture: {stale}"
        );
    }
}

#[test]
fn root_product_navigation_exposes_leserpent_as_a_first_class_entry() {
    let root = repository_root();
    let gewyvern = fs::read_to_string(root.join("README.md")).expect("root README must exist");
    let leserpent =
        fs::read_to_string(root.join("LESERPENT.md")).expect("Leserpent product page must exist");
    let implementation = fs::read_to_string(root.join("apps/leserpent/README.md"))
        .expect("Leserpent implementation README must exist");

    assert!(gewyvern.contains("href=\"LESERPENT.md\""));
    assert!(gewyvern.contains("href=\"GEWYLANG.md\""));
    assert!(leserpent.contains("href=\"GEWYLANG.md\""));
    assert!(leserpent.contains("href=\"README.md\""));
    assert!(implementation.contains("(../../LESERPENT.md)"));
    let (minor_line, _) = env!("CARGO_PKG_VERSION")
        .rsplit_once('.')
        .expect("workspace version must be semantic");
    assert!(leserpent.contains(&format!("# Leserpent v{minor_line}.x")));
    for invariant in [
        "one or more leserpentd authorities",
        "One Leserpent client can manage multiple independent `leserpentd` authorities",
        "Credentials protect infrastructure authority",
        "does not require a remote connection before local Orchestra",
        "cargo dev package desktop",
        "cargo dev package control",
        "not Apple-notarized",
    ] {
        assert!(
            leserpent.contains(invariant),
            "Leserpent product page lacks invariant: {invariant}"
        );
    }
}

#[test]
fn tutorial_shelf_covers_cli_desktop_languages_and_remote_lifecycle() {
    let root = repository_root();
    let shelf =
        fs::read_to_string(root.join("docs/book/tutorials.md")).expect("tutorial shelf must exist");
    let contracts: &[(&str, &[&str])] = &[
        (
            "tutorial-first-run.md",
            &[
                "--list-protocols",
                "--list-entries quic",
                "--protocol postgres --entry query",
                "--scan-all",
            ],
        ),
        (
            "tutorial-leserpent-desktop.md",
            &[
                "Local Orchestra",
                "+ Add daemon",
                "Workspace Leselang",
                "--verify-desktop-tutorial",
            ],
        ),
        (
            "tutorial-gewylang-package.md",
            &["gewyc -- init", "gewy.pkg", "frontend", "use(...)"],
        ),
        (
            "tutorial-leselang-gui-automation.md",
            &[
                "--export-leselang",
                "--export-plan",
                "opens no socket",
                "ui.presentation",
                "Run live",
            ],
        ),
        (
            "tutorial-remote-deployment-lab.md",
            &[
                "vault:ssh:*",
                "bootstrap deploy",
                "bootstrap bind",
                "runtime provision",
                "runtime retire",
                "bootstrap retire",
            ],
        ),
    ];

    for (file, markers) in contracts {
        assert!(
            shelf.contains(&format!("({file})")),
            "tutorial shelf must route to {file}"
        );
        let source = fs::read_to_string(root.join("docs/book").join(file))
            .expect("tutorial page must exist");
        assert!(source.starts_with("# Tutorial:"), "invalid title in {file}");
        assert!(
            source.contains("## Prerequisites"),
            "tutorial must name prerequisites: {file}"
        );
        assert!(
            source.contains("## Completion Checkpoint"),
            "tutorial must name its observed finish: {file}"
        );
        assert!(
            !source.contains("](docs/"),
            "book tutorial must use local relative links: {file}"
        );
        for marker in *markers {
            assert!(
                source.contains(marker),
                "{file} lacks contract marker {marker}"
            );
        }
    }

    let root_usage = fs::read_to_string(root.join("src/main/ui_locale/catalog.rs"))
        .expect("Gewyvern usage catalog must exist");
    for option in ["--list-protocols", "--list-entries", "--scan-all"] {
        assert!(root_usage.contains(option), "Gewyvern CLI lacks {option}");
    }

    let gewyc_usage = fs::read_to_string(root.join("crates/gewyc/src/main.rs"))
        .expect("gewyc CLI source must exist");
    for command in ["gewyc init", "explain|frontend", "stages|envelope"] {
        assert!(gewyc_usage.contains(command), "gewyc CLI lacks {command}");
    }

    let leserpent_usage = fs::read_to_string(root.join("crates/leserpent-cli/src/lib.rs"))
        .expect("Leserpent CLI source must exist");
    for command in [
        "bootstrap deploy",
        "bootstrap inspect",
        "bootstrap bind",
        "bootstrap retire",
        "runtime provision",
        "runtime inspect",
        "runtime logs",
        "runtime retire",
        "--export-leselang",
        "--export-plan",
    ] {
        assert!(
            leserpent_usage.contains(command),
            "Leserpent CLI lacks tutorial command {command}"
        );
    }

    let remote = fs::read_to_string(root.join("docs/book/tutorial-remote-deployment-lab.md"))
        .expect("remote tutorial must exist");
    let runtime_retirement = remote
        .find("runtime retire \"$RUNTIME_ID\"")
        .expect("runtime retirement step must exist");
    let daemon_retirement = remote
        .find("bootstrap retire \"$BOOTSTRAP_ID\"")
        .expect("daemon retirement step must exist");
    assert!(
        runtime_retirement < daemon_retirement,
        "remote tutorial must retire the runtime before its daemon"
    );
    for forbidden in ["--password", "--private-key", "--sudo-password", "sshpass"] {
        assert!(
            !remote.contains(forbidden),
            "remote tutorial must not introduce raw secret input {forbidden}"
        );
    }
}

#[test]
fn current_navigation_uses_file_relative_links_without_a_repository_root_fallback() {
    let root = repository_root();
    let mut documents = [
        "README.md",
        "LESERPENT.md",
        "ROADMAP.md",
        "STATUS.md",
        "apps/README.md",
        "docs/index.md",
        "docs/monorepo-stack.md",
        "docs/development.md",
        "docs/field-validation.md",
        "docs/leselang-repository-handoff.md",
        "docs/documentation-system.md",
    ]
    .map(|path| root.join(path))
    .to_vec();
    documents.extend(
        MODULES
            .iter()
            .map(|name| root.join("docs/modules").join(name)),
    );

    let mut checked = 0;
    for document in documents {
        let source = fs::read_to_string(&document).unwrap();
        for target in markdown_link_targets(&source) {
            let target = target.trim_start_matches('<').trim_end_matches('>');
            if target.starts_with('#')
                || target.starts_with("https://")
                || target.starts_with("http://")
                || target.starts_with("mailto:")
            {
                continue;
            }
            let path = target.split('#').next().unwrap();
            assert!(
                !path.is_empty()
                    && Path::new(path).is_relative()
                    && document.parent().unwrap().join(path).exists(),
                "current navigation must resolve from {} without a repo-root fallback: {target}",
                document.strip_prefix(&root).unwrap().display()
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 100,
        "current navigation coverage must not be empty"
    );
}

#[test]
fn generated_protocol_chapters_match_this_checkout_from_another_directory() {
    let root = repository_root();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_sync_protocol_alias_docs"))
        .current_dir(root.join("docs"))
        .env("GEWY_SHARE_ROOT", root.join("docs"))
        .env("GEWY_PROTOCOL_REGISTRY_ROOT", root.join("docs/fixtures"))
        .arg("--check")
        .output()
        .expect("run the read-only documentation check");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn documentation_tree_has_no_dangling_local_links() {
    let root = repository_root();
    let history = root.join("docs/history");
    let mut documents = vec![
        root.join("README.md"),
        root.join("LESERPENT.md"),
        root.join("GEWYLANG.md"),
    ];
    collect_markdown(&root.join("docs"), &mut documents);

    let mut checked = 0usize;
    for document in documents {
        let source = fs::read_to_string(&document).expect("markdown document must be readable");
        for target in markdown_link_targets(&source) {
            let target = target.trim().trim_start_matches('<').trim_end_matches('>');
            if target.starts_with('#')
                || target.starts_with("http://")
                || target.starts_with("https://")
                || target.starts_with("mailto:")
            {
                continue;
            }

            let path = target.split('#').next().unwrap_or_default();
            if path.is_empty() {
                continue;
            }
            checked += 1;

            let relative = document.parent().unwrap_or(&root).join(path);
            assert!(
                Path::new(path).is_relative()
                    && (relative.exists()
                        || (document.starts_with(&history) && root.join(path).exists())),
                "broken local link in {}: {target}",
                document.strip_prefix(&root).unwrap_or(&document).display()
            );
        }
    }

    assert!(
        checked >= 2_500,
        "expected to validate the full documentation tree"
    );
}

#[test]
fn leserpent_next_major_has_one_architecture_and_one_delivery_roadmap() {
    let root = repository_root();
    let architecture = fs::read_to_string(root.join("docs/leserpent-2-architecture.md"))
        .expect("Leserpent 2.0 architecture must exist");
    let roadmap = fs::read_to_string(root.join("docs/leserpent-2-roadmap.md"))
        .expect("Leserpent 2.0 roadmap must exist");
    let project = fs::read_to_string(root.join("docs/modules/project.md"))
        .expect("project module must exist");
    let root_roadmap =
        fs::read_to_string(root.join("ROADMAP.md")).expect("root roadmap must exist");

    for invariant in [
        "Non-Negotiable Invariants",
        "GUI, CLI, and Leselang",
        "Leserpent is a reference host of Leselang",
        "Full VM independence is not yet implemented",
        "renderer-neutral UI semantics belong to an optional host profile",
        "Rust crate",
        "FFI boundary",
        "No GUI framework becomes compatible automatically",
        "developer-owned adapter",
        "generated binding",
        "UiAdapterManifest",
        "2.0 Scope Boundary",
        "The 2.0 scope is frozen",
        "released architecture",
        "without silently adding a new core\ncapability family",
        "Etragon advisory",
        "Windows native parity",
        "automatic GUI framework compatibility",
        "This closes the 2.0 reverse-bootstrap scope",
        "optional post-2.0 work",
        "mobile retains its minimum entry/lifecycle conformance contract",
        "synchronous source semantics",
        "CommandEnvelope",
        "EffectRequest",
        "UiDocument",
        "atomic replaceability",
    ] {
        assert!(
            architecture.contains(invariant),
            "2.0 architecture must preserve invariant: {invariant}"
        );
    }

    for gate in 1..=7 {
        assert!(
            roadmap.contains(&format!("## Gate {gate}:")),
            "2.0 roadmap must preserve delivery gate {gate}"
        );
    }
    let normalized_roadmap = roadmap.split_whitespace().collect::<Vec<_>>().join(" ");
    for freeze_rule in [
        "## 2.0 Scope Freeze",
        "The core 2.0 capability set is closed",
        "No new core capability family may enter",
        "Remaining minor versions are allowed to finish only the already-declared",
        "Accepted work after the freeze is closure work",
        "Rejected work is scope expansion",
        "moving Etragon into the release gate",
        "claiming Windows native parity",
        "making GUI frameworks automatically compatible",
        "WinRM is explicitly outside the 2.0 evidence gate",
        "physical device release parity is deferred",
        "full mobile device release parity beyond the declared entry/lifecycle contract",
        "Every capability inside this frozen scope is part of the MIT open-source free core",
        "Future commercial work is limited to newly introduced hosted service extensions",
    ] {
        assert!(
            normalized_roadmap.contains(freeze_rule),
            "2.0 roadmap must preserve scope-freeze rule: {freeze_rule}"
        );
    }

    for retired_gate in [
        "desktop and one mobile target pass release tests",
        "desktop and one mobile target pass the same semantic conformance suite",
        "WinRM is the remaining deferred evidence gate",
    ] {
        assert!(
            !architecture.contains(retired_gate) && !roadmap.contains(retired_gate),
            "2.0 documentation must not restore retired release gate: {retired_gate}"
        );
    }

    assert!(project.contains("(../leserpent-2-architecture.md)"));
    assert!(project.contains("(../leserpent-2-roadmap.md)"));
    assert!(root_roadmap.contains("(docs/leserpent-2-architecture.md)"));
    assert!(root_roadmap.contains("(docs/leserpent-2-roadmap.md)"));
}

#[test]
fn leselang_text_inspection_contract_preserves_unicode_fuel_and_durable_boundaries() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Bounded Text Inspection")
        .nth(1)
        .unwrap()
        .split("## Bounded String Collections")
        .next()
        .unwrap();
    let normalized = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for invariant in [
        "contains",
        "starts_with",
        "ends_with",
        "char_at",
        "exact and case-sensitive",
        "Unicode normalization",
        "zero-based Unicode scalar-value",
        "grapheme clusters",
        "u64::MAX",
        "present-empty",
        "left-to-right",
        "operators are eager",
        "shared fuel",
        "complete UTF-8 byte length",
        "materialization block",
        "4096-byte",
        "original host validators",
        "all-or-nothing",
        "v1-v5",
        "1 through 11",
        "journal schema 10",
        "Unknown operators",
        "without source/helper tables",
        "64 KiB",
        "rollback",
        "first-commit replay",
        "private frames",
        "not a new desktop scalar inspector",
    ] {
        assert!(
            normalized.contains(invariant),
            "missing text inspection boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::UiSetFormValue
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn leselang_collection_contract_has_compilable_examples_and_closed_resource_semantics() {
    let source =
        fs::read_to_string(repository_root().join("docs/leselang-control-flow.md")).unwrap();
    let section = source
        .split("## Bounded String Collections")
        .nth(1)
        .unwrap()
        .split("## Bounded Pure Loops")
        .next()
        .unwrap();
    let normalized = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for invariant in [
        "string_list",
        "source order",
        "64 entries",
        "4096 bytes",
        "LSV1403",
        "LSV1406",
        "before the first iteration",
        "0 through",
        "Unicode scalar boundaries",
        "present-empty",
        "hygienically",
        "items` first",
        "shared fuel",
        "mid-loop suspension",
        "not caught",
        "array is required",
        "untrusted length hint",
        "1 through 11",
        "v1-v5",
        "64 KiB",
        "first-commit replay",
        "original host validators",
        "not a live Avalonia",
        "private frames",
    ] {
        assert!(
            normalized.contains(invariant),
            "missing collection contract boundary: {invariant}"
        );
    }
    let example = section
        .split("```leselang\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let program = leserpent_hir::lower(&leselang_syntax::parse(example)).unwrap();
    assert_eq!(
        program.function.result_type,
        leserpent_hir::Type::Scalar(leserpent_hir::computation::ScalarType::StringList)
    );
    assert_eq!(program.function.required_capabilities, ["ui.presentation"]);
}

#[test]
fn catalog_group_compilation_documents_closed_full_source_entry_and_remaining_gaps() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split_once("### Catalog-Driven Flat Group Compilation")
        .unwrap()
        .1
        .split_once("### Shared Cursor Purity Inspection")
        .unwrap()
        .0;
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "complete **flat-group control expression**",
        "original selected catalog declaration",
        "Higher-ranked group metadata cannot borrow generated temporary IR",
        "Unbound references are rejected even in unselected arms",
        "without changing open native-alias source adapters",
        "member labels never introduce sibling locals",
        "All group headers",
        "inclusive member ceiling is 64",
        "one whole-expression output budget",
        "without unioning unrelated members",
        "not authority, a receipt",
        "Legacy call-only expression and acyclic helper-program entries remain group-rejecting",
        "portable durable recovery remain open",
        "not complete independent VM",
    ] {
        assert!(
            text.contains(boundary),
            "group compiler docs lost {boundary}"
        );
    }
    assert!(
        docs.contains(
            "without manually constructing an outer IR binding or supplying its group type"
        )
    );
}

#[test]
fn group_entry_program_docs_keep_entry_only_helpers_work_and_live_reentry_boundaries() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split_once("### Catalog-Driven Group Entry Programs")
        .unwrap()
        .1
        .split_once("### Catalog-Driven Group Helper Programs")
        .unwrap()
        .0;
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "compile_catalog_group_program",
        "**flat groups in the entry only**",
        "It is not a second helper compiler",
        "including unused helpers",
        "before native mapping or type queries",
        "Direct group members must still be registered native calls",
        "zero-parameter helper returning one call is rejected before native mapping",
        "without refunds",
        "the same expansion guard as an ordinary entry",
        "CatalogSourceError::Group",
        "exact remaining fuel 73",
        "Cancellation and live revocation prevent helper-tail",
        "not group-returning helper compilation",
        "does not promote embedding maturity",
    ] {
        assert!(
            text.contains(boundary),
            "group program docs lost {boundary}"
        );
    }
}

#[test]
fn group_helper_program_docs_distinguish_compilation_from_nested_runtime_acceptance() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split_once("### Catalog-Driven Group Helper Programs")
        .unwrap()
        .1
        .split_once("### Shared Cursor Purity Inspection")
        .unwrap()
        .0;
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "compile_catalog_group_helper_program",
        "explicit opt-in",
        "one shared helper compiler",
        "including unused helpers",
        "before native mapping or type queries",
        "complete cold declaration forest",
        "complete expanded output",
        "metadata cannot borrow temporary compiled IR",
        "prepare complete operands while their lexical scope is live",
        "preparation does not dispatch effects",
        "exact remaining fuel 73",
        "not nested suspension scheduling",
        "NestedSuspension",
        "does not promote embedding maturity",
    ] {
        assert!(text.contains(boundary), "group helper docs lost {boundary}");
    }
}

#[test]
fn bounded_return_frame_docs_keep_explicit_host_adaptation_and_legacy_runtime_boundaries() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split_once("### Shared Bounded Return Frames")
        .unwrap()
        .1
        .split_once("### Shared Borrowed Control Sessions")
        .unwrap()
        .0;
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "evaluate_stacked_effects_in_scope",
        "resume_accepted_stacked_effects",
        "ControlSession",
        "original nested-suspension rejection",
        "same synchronous effect walker",
        "original borrowed binding names/bodies",
        "0 through 64 pending-frame ceiling",
        "new and already pending frames share one quota",
        "complete pending body forest shares one physical budget",
        "not a fabricated native reply or result-domain cast",
        "same original fuel meter",
        "own provenance and current view",
        "aggregate capture bytes/work across all frames",
        "100 -> 89 -> 79 -> 69",
        "group-member scheduling, recursive helpers, portable durable recovery",
        "existing control sessions/product VMs are not silently widened",
    ] {
        assert!(text.contains(boundary), "return frame docs lost {boundary}");
    }
}

#[test]
fn nested_owned_session_docs_preserve_original_lifecycle_and_explicit_native_budget_boundaries() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split_once("### Shared Owned-Fuel Nested Control Sessions")
        .unwrap()
        .1
        .split_once("### Shared Recursive Native Control Source")
        .unwrap()
        .0;
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "StackedEffectSession",
        "StackedControlSession",
        "same private SessionCore lifecycle",
        "original `EffectSessionEnvironment`",
        "owns immutable limits and the original root meter",
        "replaced or refilled after construction",
        "Acceptance only marks Ready",
        "Waiting and terminal polls are inert",
        "before whole-stack cleanup",
        "HostUncertain",
        "100 -> 89 -> 79 -> 69",
        "explicit native work reservation",
        "submeter spends only those reserved units",
        "not a generic scheduler or automatic cost inference",
        "Legacy single-frame APIs/diagnostics remain unchanged",
        "no product VM migration",
        "embedding maturity promotion",
        "not nested group-member scheduling",
    ] {
        assert!(
            text.contains(boundary),
            "nested session docs lost {boundary}"
        );
    }
}

#[test]
fn group_reply_assembly_documents_native_authority_and_one_meter_reentry_boundaries() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split_once("### Shared Complete Group Reply Assembly")
        .unwrap()
        .1
        .split_once("### Shared Accepted Binding Re-entry")
        .unwrap()
        .0;
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "complete count",
        "exact original row identity",
        "before fuel or native admission",
        "Mandatory fresh whole-group admission",
        "Mixed executions of the same IR",
        "without native payload copying",
        "Unknown or policy-hidden names return no member",
        "only Completed transfers the original owned meter",
        "ReadyResults",
        "data, not authority",
        "original `EffectContinuation`",
        "77 of 100",
        "Both lifecycle roots are explicit",
        "not a universal group compiler",
        "portable durable recovery remain open",
    ] {
        assert!(text.contains(boundary), "group reply docs lost {boundary}");
    }
}

#[test]
fn scoped_native_group_preparation_docs_keep_complete_handoff_and_host_authority_explicit() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split_once("### Shared Complete Scoped Native Group Preparation")
        .unwrap()
        .1
        .split_once("### Shared Fresh Native Export Assembly")
        .unwrap()
        .0;
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "prepare_native_group_members",
        "admit_native_group_members",
        "Seq >=1, All >=2, <=64",
        "all cold native admissions before any preparation or fuel debit",
        "allocation-free admission-only API remains unchanged",
        "one original fuel meter",
        "One group-root unit and one unit per member",
        "still-live lexical ScopeFrame",
        "evaluate_call_arguments_in_scope",
        "complete move-only PreparedNativeGroup",
        "own or safely retain all actual operands after lexical cleanup",
        "publishes no partial batch",
        "never retries or refunds",
        "100 -> 81 -> 68",
        "explicit two-unit native invocation reservation",
        "local synchronous host proof",
        "No product VM path is migrated",
        "independent VM maturity is not promoted",
    ] {
        assert!(
            text.contains(boundary),
            "scoped preparation docs lost {boundary}"
        );
    }
}

#[test]
fn prepared_parallel_docs_keep_one_enclosing_meter_shared_lifecycle_and_explicit_cancellation_owners()
 {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split_once("### Shared Prepared-Operand Parallel Reply Sessions")
        .unwrap()
        .1
        .split_once("### Shared Complete Group Reply Assembly")
        .unwrap()
        .0;
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "PreparedParallelSession::start",
        "exact original flat-All IR",
        "all fresh native preparation admissions",
        "the enclosing original fuel meter",
        "one correlation root unit and one unit per member",
        "no second meter is created",
        "without partial publication",
        "not atomic external dispatch",
        "the same private ParallelReplyCore",
        "no fuel",
        "accepted-but-unpublished results",
        "HostUncertain",
        "100 -> 78 -> 62",
        "assemble_group_reply",
        "Cancellation delivery between those two owners remains explicit host orchestration",
        "Legacy ParallelSession signatures",
        "independent VM maturity promotion",
    ] {
        assert!(
            text.contains(boundary),
            "prepared barrier docs lost {boundary}"
        );
    }
}

#[test]
fn prepared_sequence_docs_distinguish_eager_correlation_fresh_publication_and_external_ownership() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split_once("### Shared Prepared-Operand Sequential Publication")
        .unwrap()
        .1
        .split_once("### Shared Prepared-Operand Parallel Reply Sessions")
        .unwrap()
        .0;
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "PreparedSequenceSession::start",
        "exact original flat-Seq IR",
        "all fresh native preparation admissions",
        "distinct native identity checks",
        "Correlation is eager, publication is sequential",
        "the enclosing original fuel meter",
        "no second meter",
        "fresh native publication hook",
        "one outstanding request",
        "Waiting/terminal polls run no hooks",
        "does not implicitly publish a successor",
        "same private SequenceReplyCore",
        "every retained future request/identity",
        "accepted rows are external ownership",
        "100 -> 78 -> 62",
        "assemble_group_reply",
        "fresh grant revocation",
        "Legacy SequenceSession signatures",
        "independent VM promotion",
    ] {
        assert!(
            text.contains(boundary),
            "prepared sequence docs lost {boundary}"
        );
    }
}

#[test]
fn native_parallel_barrier_contract_distinguishes_local_ownership_from_external_dispatch() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split("### Shared Parallel Reply Barrier")
        .nth(1)
        .unwrap()
        .split("### Shared Accepted Binding Re-entry")
        .next()
        .unwrap();
    let normalized = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "2 through 64",
        "same `SequenceEvaluationEnvironment`",
        "one owned meter",
        "no partial batch publication",
        "not atomic external dispatch",
        "ReadyResults",
        "Unknown, already accepted, early and terminal",
        "unchanged input",
        "complete ordered original-row/declaration/reply",
        "HostUncertain",
        "Cancelled",
        "a flat in-memory parallel reply lifecycle, not the complete independent VM",
        "portable durable recovery remain open",
    ] {
        assert!(
            normalized.contains(boundary),
            "missing parallel barrier boundary {boundary}"
        );
    }
}

#[test]
fn atomic_call_execution_docs_keep_uniform_ir_separate_from_source_profile_and_runtime_extraction()
{
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let section = docs
        .split("### Uniform Atomic Call Execution")
        .nth(1)
        .unwrap()
        .split("### Shared Native Source Call Bridge")
        .next()
        .unwrap();
    let text = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "prepare_atomic_call_in_scope",
        "same original schema row",
        "Physical admission precedes native catalog comparisons",
        "there is no prefix snapshot, continuation capture",
        "double call-root charge",
        "Values are all evaluated before native argument-domain callbacks",
        "infer_prepared_call_type",
        "Temporary locals unwind on failure",
        "no fuel refund, rollback or automatic retry",
        "non-preemptible",
        "100 -> 79 -> 74",
        "not a new source group-helper profile",
        "still require direct registered member calls",
        "complete independent VM/repository extraction",
    ] {
        assert!(
            text.contains(boundary),
            "atomic execution docs lost {boundary}"
        );
    }
}

#[test]
fn prepared_source_member_docs_preserve_explicit_policy_and_host_owned_execution_boundaries() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let text = docs
        .split("### Prepared Atomic Group-Helper Program")
        .nth(1)
        .unwrap()
        .split("### Shared Native Source Call Bridge")
        .next()
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for boundary in [
        "compile_catalog_prepared_group_helper_program",
        "legacy source, entry-only and group-helper entries",
        "including unused helpers",
        "before native compilation hooks",
        "without AST substitution",
        "same original schema row",
        "equal result tags are insufficient",
        "uniform prepared-call inference before branch mapping",
        "shared hygiene, recompilation, nonrefunding work/depth quotas",
        "no Clone/Debug/serde/Send requirements on native slots",
        "300 -> 260 -> 244",
        "Correlation is distinct from fresh publication authority",
        "not result-dependent Seq operands",
        "not rolled back",
        "non-preemptible",
        "does not promote product VM migration or independent VM/repository extraction",
    ] {
        assert!(
            text.contains(boundary),
            "prepared member docs lost {boundary}"
        );
    }
}

#[test]
fn complete_group_preparation_docs_separate_cold_admission_execution_and_native_authority() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let text = docs
        .split("### Complete Atomic Group Preparation")
        .nth(1)
        .unwrap()
        .split("### Shared Native Source Call Bridge")
        .next()
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for boundary in [
        "prepare_atomic_group_in_scope",
        "one aggregate physical IR budget",
        "every cold member subtree is shifted by one depth",
        "All member physical gates precede all native catalog selection",
        "one uniform original schema row per member",
        "Different members may use different original operations",
        "All once-ordered native member admissions precede fuel, projection or value cloning",
        "not reusable dispatch grants",
        "no argument replay, prefix copying, helper-local capture",
        "charged once",
        "no native Clone/Debug/serde/Send requirement",
        "without partial output, retries, refunds or rollback",
        "193 physical nodes at depth 2",
        "400 -> 143",
        "300 -> 260 -> 244",
        "Legacy single-call preparation and legacy direct-member host costs remain unchanged",
        "trusted and non-preemptible",
        "does not add result-dependent Seq operands, durable recovery, product VM migration or complete independent VM/repository extraction",
    ] {
        assert!(
            text.contains(boundary),
            "whole preparation docs lost {boundary}"
        );
    }
}

#[test]
fn headless_gui_host_docs_keep_second_schema_proof_distinct_from_real_framework_or_vm_support() {
    let docs = fs::read_to_string(repository_root().join("docs/leselang-embedding.md")).unwrap();
    let text = docs
        .split("### Headless GUI Host Vertical")
        .nth(1)
        .unwrap()
        .split("### Shared Native Source Call Bridge")
        .next()
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for boundary in [
        "prepared_gui_host.rs",
        "headless GUI protocol model, not an Avalonia/native-window adapter",
        "string acknowledgement",
        "boolean acknowledgement",
        "prepare_atomic_group_in_scope",
        "without a second evaluator or product operation DTO",
        "1000 -> 948 -> 925",
        "current widget generation and capability leases",
        "preserve the original rejected input buffer",
        "not rolled back",
        "non-preemptible",
        "not product VM migration, durable recovery or complete independent VM/repository extraction",
    ] {
        assert!(text.contains(boundary), "GUI host docs lost {boundary}");
    }
}

fn collect_markdown(directory: &Path, output: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).expect("documentation directory must be readable") {
        let path = entry.expect("documentation entry must be readable").path();
        if path.is_dir() {
            collect_markdown(&path, output);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            output.push(path);
        }
    }
}

#[test]
fn shared_capture_docs_distinguish_owned_data_from_validated_durable_execution() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let core = upstream::runtime_baseline_document();
    let section = core
        .split("## Owned Capture Data")
        .nth(1)
        .unwrap()
        .split("## Typed Calculation Recovery")
        .next()
        .unwrap();
    for boundary in [
        "CapturedBindings<Body, Result, Group>",
        "not a validated continuation or recovery protocol",
        "Derived traits and thread ownership remain conditional",
        "`locals` and `body`",
        "without conversion wrappers or parallel DTOs",
        "not product-free execution or host-neutral",
    ] {
        assert!(
            section.contains(boundary),
            "capture core docs lost {boundary}"
        );
    }
    let embedding = std::fs::read_to_string(root.join("docs/leselang-embedding.md")).unwrap();
    let section = embedding
        .split("### Shared Owned Capture Data")
        .nth(1)
        .unwrap()
        .split("### Remaining Product Boundaries")
        .next()
        .unwrap();
    for boundary in [
        "exact five legacy capture types",
        "unchecked mutable data, not executable continuations",
        "live authority before re-entry",
        "effect-specific recovery semantics remain reference-owned",
        "not the independent VM acceptance gate",
    ] {
        assert!(
            section.contains(boundary),
            "capture embedding docs lost {boundary}"
        );
    }
}

#[test]
fn structural_capture_docs_keep_callback_order_native_ownership_and_authority_boundaries_explicit()
{
    for (path, text, header, end) in [
        (
            upstream::RUNTIME_BASELINE_PATH,
            upstream::runtime_baseline_document(),
            "## Borrowed Capture Validation",
            "## Typed Calculation Recovery",
        ),
        (
            "docs/leselang-embedding.md",
            include_str!("../docs/leselang-embedding.md"),
            "### Shared Structural Capture Validation",
            "### Remaining Product Boundaries",
        ),
    ] {
        let section = text
            .split(header)
            .nth(1)
            .unwrap()
            .split(end)
            .next()
            .unwrap();
        for boundary in [
            "validate_captured_bindings()",
            "validate_projected_group()",
            "limits are not repaired",
            "inverted",
            "all scalar",
            "body",
            "once",
            "uniqueness",
            "duplicate detection at that row",
            "CaptureStructureError<External>",
            "native errors unchanged",
            "native formatters",
            "Clone/Debug/serde/Default/Send/Sync",
            "instant data check, not a lasting certificate or execution grant",
            "unwind",
            "original",
            "durable replay",
        ] {
            assert!(section.contains(boundary), "{path} lost {boundary}");
        }
    }
}

#[test]
fn captured_scope_docs_distinguish_temporary_entry_from_saved_authority_and_keep_cleanup_handoff_explicit()
 {
    for (path, source, header, end) in [
        (
            upstream::RUNTIME_BASELINE_PATH,
            upstream::runtime_baseline_document(),
            "## Captured Scope Entry",
            "## Typed Calculation Recovery",
        ),
        (
            "docs/leselang-embedding.md",
            include_str!("../docs/leselang-embedding.md"),
            "### Shared Captured Scope Entry",
            "### Remaining Product Boundaries",
        ),
    ] {
        let section = source
            .split(header)
            .nth(1)
            .unwrap()
            .split(end)
            .next()
            .unwrap();
        let normalized = section
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        for boundary in [
            "with_captured_scope()",
            "original stack",
            "before",
            "duplicate check",
            "once",
            "prefix",
            "original suffix boundary",
            "native errors",
            "cleanup finishes",
            "rather than leak",
            "native formatters",
            "native interior mutations",
            "saved execution frame",
            "execution grant",
            "authentic receipts",
            "durable",
            "Scalar names occupy slots without granting fields",
            "canonical type checker",
        ] {
            assert!(
                normalized.contains(&boundary.to_lowercase()),
                "{path} lost {boundary}"
            );
        }
    }
}

#[test]
fn shared_projection_access_docs_keep_preflight_native_policy_and_authority_boundaries_explicit() {
    let text = include_str!("../docs/leselang-embedding.md");
    let section = text
        .split("### Shared Projection Access Walk")
        .nth(1)
        .unwrap()
        .split("### Remaining Product Boundaries")
        .next()
        .unwrap();
    let normalized = section
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    for boundary in [
        "real vm's restored-field checks",
        "preflight includes cold branches",
        "before any native hook",
        "does not evaluate conditions or dispatch work",
        "temporary suffixes are restored",
        "outputs/errors stay local until suffix cleanup finishes",
        "no callback preemption or rollback",
        "field intersection",
        "canonical type checker remains required",
        "not a cached certificate or execution grant",
        "once-only successor replay remain unchanged",
        "not the complete independent vm",
    ] {
        assert!(
            normalized.contains(boundary),
            "projection access docs lost {boundary}"
        );
    }
}

#[test]
fn stateful_capture_docs_separate_original_context_accounting_cleanup_and_execution_authority() {
    let core = upstream::runtime_baseline_document();
    let embedding = include_str!("../docs/leselang-embedding.md");
    let section = embedding
        .split("### Shared Stateful Capture Re-entry")
        .nth(1)
        .unwrap()
        .split("### Remaining Product Boundaries")
        .next()
        .unwrap();
    for text in [core, section] {
        let normalized = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        for boundary in [
            "with_captured_scope_state()",
            "capturescopehooks",
            "unit state",
            "original fuel",
            "unsized",
            "uncalled once hooks",
            "remaining mutable hook captures",
            "callback-internal cleanup",
            "not a complete independent vm",
        ] {
            assert!(
                normalized.contains(boundary),
                "stateful capture docs lost {boundary}"
            );
        }
    }
    let normalized = section
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    for boundary in [
        "context clone/reset",
        "earlier successful charges are not refunded",
        "does not roll back native context mutations",
        "authentic receipts and durable authority before entry",
        "continues to reject saved result/group rows",
        "once-only terminal replay",
        "syntax, frozen wire, error codes and replay authority are unchanged",
    ] {
        assert!(normalized.contains(boundary));
    }
}

#[test]
fn saved_body_execution_docs_keep_admission_authority_and_durable_recovery_separate() {
    let text = include_str!("../docs/leselang-embedding.md")
        .split("### Shared Saved-Body Execution")
        .nth(1)
        .unwrap()
        .split("### Native Source Checkpoint")
        .next()
        .unwrap();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "resume_captured_effects_in_scope()",
        "real reference VM's atomic/group captures",
        "no longer supplies a body-evaluation callback",
        "original caller-owned Fuel",
        "preparation-before-duplicate debit precedence",
        "then body physical/scope and all cold effect checks",
        "there is no extra early pass",
        "before outputs/errors escape",
        "not admission or reply acceptance",
        "authentic replies and durable state",
        "borrowed accepted-session admission order is unchanged",
        "saved group/graph journal recovery",
        "not a complete independent durable VM",
    ] {
        assert!(
            text.to_ascii_lowercase()
                .contains(&boundary.to_ascii_lowercase()),
            "saved-body docs lost {boundary}"
        );
    }
}

#[test]
fn capture_snapshot_docs_keep_native_preparation_accounting_and_authority_explicit() {
    let embedding = include_str!("../docs/leselang-embedding.md");
    let section = embedding
        .split("### Shared Stateful Capture Snapshot")
        .nth(1)
        .unwrap()
        .split("### Remaining Product Boundaries")
        .next()
        .unwrap();
    for text in [upstream::runtime_baseline_document(), section] {
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for boundary in [
            "snapshot_captured_scope_state()",
            "CaptureSnapshotLimits",
            "CaptureSnapshotHooks",
            "before allocation or native hooks",
            "original lexical order",
            "each array preserves its original order",
            "Names are explicitly copied",
            "original mutable context and Fuel",
            "exact charge order",
            "Successful charges are not refunded",
            "outputs/errors stay local",
            "Callback-internal cleanup",
            "no dispatch, rollback or serialization",
            "authentic receipts and durable authority remain adapter-owned",
            "not a complete independent VM or repository extraction gate",
        ] {
            assert!(
                normalized.contains(boundary),
                "snapshot docs lost {boundary}"
            );
        }
    }
}

#[test]
fn owned_prefix_cleanup_docs_preserve_native_callback_and_terminal_authority_boundaries() {
    let embedding = include_str!("../docs/leselang-embedding.md");
    let section = embedding
        .split("### Shared Owned Prefix Cleanup")
        .nth(1)
        .unwrap()
        .split("### Remaining Product Boundaries")
        .next()
        .unwrap();
    for text in [upstream::runtime_baseline_document(), section] {
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for boundary in [
            "with_owned_scope_state()",
            "Keys remain borrowed and values are moved",
            "Outputs/errors stay local",
            "suffix and then prefix cleanup finish",
            "single/stacked accepted re-entry",
            "framework-owned cleanup before output/error handoff",
            "HostUncertain sealed",
            "not refunded or rolled back",
            "callback-internal cleanup",
            "not callback preemption",
            "wire/journal/replay rules are unchanged",
            "not a complete independent VM or repository extraction gate",
        ] {
            assert!(
                normalized.contains(boundary),
                "owned cleanup docs lost {boundary}"
            );
        }
    }
}

#[test]
fn native_source_checkpoint_docs_distinguish_portability_from_full_vm_extraction() {
    let embedding = include_str!("../docs/leselang-embedding.md");
    let section = embedding
        .split("### Native Source Checkpoint")
        .nth(1)
        .unwrap()
        .split("### Remaining Product Boundaries")
        .next()
        .unwrap();
    let normalized = section.split_whitespace().collect::<Vec<_>>().join(" ");
    for boundary in [
        "source exporter is retired",
        "cargo dev check leselang",
        "historical evidence",
        "pinned upstream source",
        "registered executable targets",
        "publish = false",
        "separate `consumer/` workspace",
        "exact SHA-256 and provenance",
        "not the complete independent VM or repository extraction gate",
        "wire/auth/GUI compatibility remain separate",
    ] {
        assert!(
            normalized.contains(boundary),
            "source checkpoint docs lost {boundary}"
        );
    }
    assert!(include_str!("../docs/development.md").contains("cargo dev check leselang"));
    assert!(include_str!("../docs/modules/leselang.md").contains("native source checkpoint"));
}

#[test]
fn committed_checkpoint_docs_keep_storage_proof_distinct_from_durable_execution_authority() {
    let embedding = include_str!("../docs/leselang-embedding.md");
    let section = embedding
        .split("### Shared Committed Checkpoint Recovery")
        .nth(1)
        .unwrap()
        .split("### Native Source Checkpoint")
        .next()
        .unwrap();
    for source in [section, upstream::runtime_baseline_document()] {
        let normalized = source.split_whitespace().collect::<Vec<_>>().join(" ");
        for boundary in [
            "without exposing partial maps",
            "duplicates across pending/completed partitions",
            "Refusal or comparison unwind closes the pass",
            "Sequence values are not global execution identities",
            "Failed commit discards staged maps",
            "successful commit followed by unwind is uncertain",
            "real reference SQLite loader",
            "original immediate transaction",
            "Two unrelated consumer-owned byte formats",
            "not a complete native durable evaluator",
            "mutable data, not authenticated receipts or execution grants",
            "same storage snapshot/transaction",
            "remain extraction blockers",
        ] {
            assert!(
                normalized.contains(boundary),
                "checkpoint recovery docs lost {boundary}"
            );
        }
    }
}

#[test]
fn shared_group_graph_docs_do_not_promote_structural_inspection_to_durable_authority() {
    let embedding = include_str!("../docs/leselang-embedding.md");
    let section = embedding
        .split("### Shared Flat Group Graph Inspection")
        .nth(1)
        .unwrap()
        .split("### Native Source Checkpoint")
        .next()
        .unwrap();
    for source in [section, upstream::runtime_baseline_document()] {
        let normalized = source.split_whitespace().collect::<Vec<_>>().join(" ");
        for boundary in [
            "validate_group_graph()",
            "original rows",
            "owner exclusion",
            "duplicate",
            "before result/error handoff",
            "watermark repair",
            "original immediate transaction",
            "transient structural observation",
            "execution grant",
            "cross-group ownership",
            "sequence reservations",
            "dispatch/terminal state",
            "same storage snapshot/transaction",
            "complete independent durable graph recovery remains open",
        ] {
            assert!(
                normalized
                    .to_ascii_lowercase()
                    .contains(&boundary.to_ascii_lowercase()),
                "group graph docs lost {boundary}"
            );
        }
    }
}

#[test]
fn native_vm_build_profiles_are_explicit_without_claiming_complete_extraction() {
    let document = include_str!("../docs/leselang-embedding.md");
    let section = document
        .split("### Native VM Build Profile")
        .nth(1)
        .unwrap()
        .split("### Shared Owned Capture Data")
        .next()
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for boundary in [
        "existing `StackedControlSession`, not a second evaluator",
        "no Leserpent command/domain/host contract",
        "two scalar-host profiles, not complete",
        "only the product-free native facade is compiled",
        "features = [\"leserpent-profile\"]",
        "Cargo features are additive",
        "not a capability or security boundary",
        "acceptance proof remains planned and absent",
        "independent repository owns this native VM facade and its consumer tests",
    ] {
        assert!(
            section.contains(boundary),
            "native profile docs lost {boundary}"
        );
    }
}

#[test]
fn leselang_repository_bootstrap_is_distinct_from_complete_runtime_acceptance() {
    let embedding = include_str!("../docs/leselang-embedding.md");
    assert!(embedding.contains("<a id=\"230-repository-extraction-target\"></a>"));
    let readiness = embedding
        .split("## Repository Extraction Readiness")
        .nth(1)
        .unwrap()
        .split("## Control Flow And The Future Shell")
        .next()
        .unwrap()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for boundary in [
        "current 2.3.0-and-later phase",
        "separates repository bootstrap from full runtime acceptance",
        &format!(
            "product dependency cutover pins the reviewed {} Git revision",
            upstream::NATIVE_VERSION
        ),
        "No replacement full-runtime release version or date is assigned",
        "Prioritize complete vertical proofs over more isolated helpers",
        "not increasing the number of public helpers as a progress proxy",
        "two unrelated hosts",
        "native VM operation/result ownership from Leserpent product DTOs",
        "host-neutral durable graph recovery",
        "wire/authority/GUI/CLI and journal migration parity",
        "complete_vm",
        "full_extraction_gate",
        "flags remain false",
        "host_embedding.rs",
        "must not be treated as passed evidence",
        "not a second progress table",
        "Pinned dependency cutover does not close full runtime acceptance",
    ] {
        assert!(
            readiness.contains(boundary),
            "extraction readiness lost {boundary}"
        );
    }
    assert!(!embedding.contains("2.3.0 is the desired extraction checkpoint"));
    assert!(!embedding.contains("If any acceptance proof remains missing at 2.3.0"));
    for source in [
        include_str!("../crates/leselang-runtime-core/README.md"),
        include_str!("../docs/leserpent-2-roadmap.md"),
    ] {
        assert!(source.contains("#repository-extraction-readiness"));
        let text = source.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            text.contains("repository bootstrap from full runtime acceptance")
                || text.contains("Repository bootstrap is separate from full runtime acceptance")
        );
        assert!(
            text.contains("replacement version or date")
                || text.contains("replacement version/date")
        );
    }
    let module = include_str!("../docs/modules/leselang.md")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(module.contains("2.3.0-and-later phase"));
    assert!(module.contains("public MIT-licensed"));
    assert!(module.contains("https://github.com/Team-silvortex/leselang"));
    assert!(module.contains(&format!(
        "product now pins its published {} Git revision",
        upstream::NATIVE_VERSION
    )));
    let handoff = include_str!("../docs/leselang-repository-handoff.md");
    for boundary in [
        "Git commits and pushes remain user-managed",
        "frozen acceptance snapshots",
        "one immutable source identity",
        "complete_vm",
        "full_extraction_gate",
    ] {
        assert!(
            handoff.contains(boundary),
            "repository handoff lost {boundary}"
        );
    }
}

#[test]
fn watermark_planning_docs_distinguish_requirements_from_allocation_and_commit_authority() {
    for source in [
        include_str!("../docs/leselang-embedding.md"),
        upstream::runtime_baseline_document(),
    ] {
        let text = source
            .split("Shared Sequence Watermark Planning")
            .nth(1)
            .unwrap()
            .split("Shared Inherited Continuation Context")
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for boundary in [
            "SequenceWatermarkRequirement::after_observation()",
            "explicit inclusive watermark ceiling",
            "not a valid identity or an allocation permission",
            "refusal precedes native metadata reads",
            "preserves existing gaps",
            "Equal/higher stored values require no write",
            "Public updates are mutable data",
            "allocation-free arithmetic",
            "signed-metadata read and conversion",
            "72 combinations",
            "all five journal tables and original pending frames/budgets intact",
            "cold tails and stale-worker allocation",
            "independent consumer",
            "prospective numeric planning",
            "Original allocation watermark proof",
            "same-snapshot commit-before-publish",
            "VM or extraction gate",
        ] {
            assert!(text.contains(boundary), "watermark docs lost {boundary}");
        }
    }
}

#[test]
fn inherited_context_docs_separate_agreement_from_authenticity_and_fuel_policy() {
    for source in [
        include_str!("../docs/leselang-embedding.md"),
        upstream::runtime_baseline_document(),
    ] {
        let text = source
            .split("Shared Inherited Continuation Context")
            .nth(1)
            .unwrap()
            .split("Shared Capture Extension")
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for boundary in [
            "validate_inherited_context()",
            "each hook at most once",
            "exact optional absolute deadline",
            "No allocation, payload copying",
            "owners release before result/error handoff",
            "Fuel is deliberately ignored",
            "atomic successor consumption and token order follow it",
            "Matching zero/maximum metadata is not valid-budget admission",
            "original fault codes or guard order",
            "Twenty-four real SQLite cases",
            "all five journal tables unchanged",
            "before imported watermark repair",
            "original pending frames/budgets",
            "independent consumer",
            "transient context agreement",
            "commit-before-publish",
            "VM or extraction gate",
        ] {
            assert!(text.contains(boundary), "context docs lost {boundary}");
        }
    }
}

#[test]
fn capture_extension_docs_keep_aliases_separate_from_binding_retention_or_authority() {
    for source in [
        include_str!("../docs/leselang-embedding.md"),
        upstream::runtime_baseline_document(),
    ] {
        let text = source
            .split("Shared Capture Extension")
            .nth(1)
            .unwrap()
            .split("Shared Capture Correspondence")
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for boundary in [
            "validate_capture_extension()",
            "ceiling 64",
            "without allocation or payload copies",
            "membership comparisons stop on the first match",
            "cannot replace original named bindings",
            "A current match never skips later native errors",
            "owner releases before result/error handoff",
            "schema succession, original authority/revision/deadlines/output limits",
            "saved-body typing still precede",
            "all five journal tables unchanged",
            "original pending frames and budgets",
            "independent consumer",
            "transient retention, not provenance",
            "commit-before-publish",
            "VM or extraction gate",
        ] {
            assert!(text.contains(boundary), "extension docs lost {boundary}");
        }
    }
}

#[test]
fn capture_correspondence_docs_preserve_native_policy_and_late_error_observation() {
    for source in [
        include_str!("../docs/leselang-embedding.md"),
        upstream::runtime_baseline_document(),
    ] {
        let text = source
            .split("Shared Capture Correspondence")
            .nth(1)
            .unwrap()
            .split("Shared Ordered Outcome Summaries")
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for boundary in [
            "validate_capture_correspondence()",
            "each ceiling 64",
            "without allocation",
            "complete capture-major original-row scans",
            "A true match does not skip later rows",
            "before result/error handoff",
            "missing-binding checks still precede correspondence",
            "projection versions and raw-result matching remain unchanged",
            "late errors after a successful earlier match",
            "leaving all stored records intact",
            "original pending frames and budgets",
            "independent consumer",
            "transient correspondence, not receipt authenticity",
            "commit-before-publish",
            "VM or extraction gate",
        ] {
            assert!(text.contains(boundary), "capture docs lost {boundary}");
        }
    }
}

#[test]
fn ordered_outcome_docs_keep_observations_separate_from_settlement_or_execution() {
    for source in [
        include_str!("../docs/leselang-embedding.md"),
        upstream::runtime_baseline_document(),
    ] {
        let text = source
            .split("Shared Ordered Outcome Summaries")
            .nth(1)
            .unwrap()
            .split("Shared Sequential Frontier Inspection")
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for boundary in [
            "OrderedOutcomeSummary",
            "ceiling 64",
            "Counts saturate rather than wrap",
            "no earlier stop exists",
            "parallel overflow is deferred",
            "declared observation order",
            "not proof of group completeness",
            "release before handoff",
            "closes the whole pass",
            "Early sequence stops still avoid observing later terminals",
            "admits later rows before final receipt comparison",
            "without modifying stored records or repairing the watermark",
            "unchanged in the independent consumer",
            "mutable observations, not authentic receipts, settlement or execution grants",
            "commit-before-publish",
            "not the complete VM or extraction gate",
        ] {
            assert!(text.contains(boundary), "outcome docs lost {boundary}");
        }
    }
}

#[test]
fn sequential_frontier_docs_keep_native_dispatch_and_recovery_authority_separate() {
    for source in [
        include_str!("../docs/leselang-embedding.md"),
        upstream::runtime_baseline_document(),
    ] {
        let text = source
            .split("Shared Sequential Frontier Inspection")
            .nth(1)
            .unwrap()
            .split("Shared Successor Chain Inspection")
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for boundary in [
            "inspect_sequential_frontier()",
            "ceiling 64",
            "contiguous prefix",
            "before prefix decoding or blocked-dispatch observation",
            "active frontier, excluded from the blocked suffix",
            "both hooks still run",
            "attempt/retry query",
            "stored records remain unchanged",
            "original values and budgets",
            "independent consumer",
            "before result/error handoff",
            "transient inspection, not a dispatch lease, receipt or execution grant",
            "commit-before-publish",
            "not the complete VM or extraction gate",
        ] {
            assert!(text.contains(boundary), "frontier docs lost {boundary}");
        }
    }
}

#[test]
fn successor_chain_docs_distinguish_ordered_inspection_from_native_recovery_authority() {
    for source in [
        include_str!("../docs/leselang-embedding.md"),
        upstream::runtime_baseline_document(),
    ] {
        let text = source
            .split("Shared Successor Chain Inspection")
            .nth(1)
            .unwrap()
            .split("Shared Recovery Fences")
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        for boundary in [
            "inspect_successor_chain()",
            "original adjacent rows in declaration order",
            "ceiling 64",
            "precede every native hook",
            "before result/error handoff",
            "unpublished-next-frame cleanup",
            "bounded parent-result decode precedes next-request observation",
            "Frozen SQLite fault-order tests",
            "final row's terminal is not decoded",
            "transient inspection, not a receipt, graph certificate or execution grant",
            "commit-before-publish",
            "No saved body execution",
            "not the complete VM or extraction gate",
        ] {
            assert!(text.contains(boundary), "chain docs lost {boundary}");
        }
    }
}

#[test]
fn recovery_fence_docs_keep_original_watermark_and_native_receipt_authority_separate() {
    let section = include_str!("../docs/leselang-embedding.md")
        .split("### Shared Recovery Fences")
        .nth(1)
        .unwrap()
        .split("### Native Source Checkpoint")
        .next()
        .unwrap();
    for source in [section, upstream::runtime_baseline_document()] {
        let source = source
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        for boundary in [
            "sequencereservations",
            "refusal closes the pass",
            "original allocation watermark",
            "expected record presence",
            "owner-namespace exclusion",
            "imported high identities",
            "complete-member/state/receipt consistency",
            "before result/error handoff",
            "original immediate transaction",
            "frozen state/decode fault precedence",
            "transient structural observations",
            "not authentic receipts or execution grants",
            "settlement",
            "storage atomicity",
            "no source or saved body is executed during recovery",
            "complete independent durable graph recovery remains open",
        ] {
            assert!(source.contains(boundary), "recovery docs lost {boundary}");
        }
    }
}

#[test]
fn receipt_correspondence_docs_distinguish_data_merge_from_execution_or_authenticity() {
    for source in [
        include_str!("../docs/leselang-embedding.md"),
        upstream::runtime_baseline_document(),
    ] {
        let text = source.split_whitespace().collect::<Vec<_>>().join(" ");
        for boundary in [
            "reference native receipt hook",
            "bounded data-only remerge of original branch terminals",
            "declared field order/names/values",
            "cancellation/failure metadata",
            "sequential early stops and parallel output faults",
            "same native merge policy as commit",
            "blocks watermark repair, dispatch mutation and snapshot handoff",
            "original terminal values and budgets",
            "State/decode/terminal admission precedes this once-only hook",
            "never runs DSL or a saved body",
            "same-snapshot correspondence, not receipt authenticity",
            "attacker rewriting all records",
            "Bound expressions retain their separate native checks",
            "no generic comparison, signature or complete independent durable VM",
        ] {
            assert!(text.contains(boundary), "receipt docs lost {boundary}");
        }
    }
}

fn markdown_link_targets(source: &str) -> Vec<&str> {
    let mut targets = Vec::new();
    let mut remaining = source;
    while let Some(start) = remaining.find("](") {
        remaining = &remaining[start + 2..];
        let Some(end) = remaining.find(')') else {
            break;
        };
        let raw = remaining[..end].trim();
        let target = raw.split_whitespace().next().unwrap_or_default();
        if !target.is_empty() {
            targets.push(target);
        }
        remaining = &remaining[end + 1..];
    }
    targets
}
