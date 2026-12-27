use super::*;
use leserpent_adapters::capture_read_point;
use leserpent_domain::{InMemoryControlPlane, RuntimeId, bootstrap::DaemonId};
use leserpent_protocol::saved_evidence::ReadRecord;
use serde_json::json;

const A: &str = "docs/examples/dns-saved-a.json";
const B: &str = "docs/examples/dns-saved-b.json";
const A_RECORD: &str = "docs/examples/dns-binding-a.json";
const B_RECORD: &str = "docs/examples/dns-binding-b.json";

fn check(inputs: &[&str], code: i32) -> Value {
    let out = run(inputs);
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    assert!(out.stderr.is_empty());
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn saved_binding_replay_pins_each_revision_and_never_upgrades_gaps() {
    let mut inputs = [
        "east/dns@7",
        A,
        "west/dns@11",
        B,
        "--bindings",
        A_RECORD,
        B_RECORD,
    ];
    let full = check(&inputs, 0);
    assert_eq!(full["assessment"], "overlapping_facts");
    assert_eq!(full["left"]["binding"]["status"], "consistent");
    assert_eq!(full["right"]["binding"]["expected_revision"], "11");
    assert_eq!(full["right"]["binding"]["generation"], "2".repeat(32));
    assert!(!full.to_string().contains("export_sha256"));
    for (field, value, reason) in [
        (2, "west/dns@12", "revision_mismatch"),
        (2, "east/dns@11", "source_mismatch"),
        (2, "west/other@11", "source_mismatch"),
        (3, A, "export_mismatch"),
        (3, "-", "export_required"),
        (6, A_RECORD, "source_mismatch"),
        (6, "-", "missing_record"),
        (6, "private-record-does-not-exist", "missing_record"),
        (6, B, "invalid_record"),
    ] {
        let mut changed = inputs;
        changed[field] = value;
        let gap = check(&changed, 3);
        assert_eq!(gap["assessment"], "gaps");
        assert_eq!(gap["left"], full["left"]);
        assert_eq!(gap["right"]["binding"]["status"], reason);
        assert!(gap["right"]["capture"].is_null());
        assert!(!gap.to_string().contains("private-record"));
    }
    inputs[5] = "-";
    let left_missing = check(&inputs, 3);
    assert_eq!(left_missing["right"], full["right"]);
    assert_eq!(left_missing["left"]["binding"]["status"], "missing_record");
}

#[test]
#[ignore = "requires the locked apps/leserpent-lese build beside leserpent"]
fn a_true_rule_cannot_restore_a_mismatched_observation() {
    let dir = std::env::temp_dir().join(format!("lese-bound-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("rule.lese");
    std::fs::write(
        &path,
        r#"fn main() = bind(s: evidence.status(side: "right"), body: eq(left: s, right: "invalid"))"#,
    )
    .unwrap();
    let result = check(
        &[
            "east/dns@7",
            A,
            "west/dns@12",
            B,
            "--lese-check",
            path.to_str().unwrap(),
            "--bindings",
            A_RECORD,
            B_RECORD,
            "--since-ms",
            "1797163200135",
        ],
        3,
    );
    assert_eq!(result["lese_check"]["status"], "passed");
    assert_eq!(result["assessment"], "gaps");
    assert_eq!(result["right"]["binding"]["status"], "revision_mismatch");
    assert!(result["right"]["capture"].is_null());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn replay_adapter_points_separated_by_a_reregistration_or_republication() {
    let dir = std::env::temp_dir().join(format!("capture-record-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("source.json");
    let authority = DaemonId::new("east").unwrap();
    let id = RuntimeId::new("dns").unwrap();
    let mut control = InMemoryControlPlane::default();
    let runtime = control.register_runtime(id.clone(), "PRIVATE", "https://private.invalid");
    let export: Value =
        serde_json::from_str(include_str!("../../../../docs/examples/dns-saved-a.json")).unwrap();
    let sample: Value =
        serde_json::from_str(include_str!("../../../../docs/examples/dns-binding-a.json")).unwrap();
    let binding = &sample["before"]["capture_binding"];
    let point = |runtime, stamp: &Value| {
        let health = json!({
            "ok":true, "kind":"single", "has_snapshot":true, "updated_unix_ms":10,
            "capture":export["capture"], "capture_binding":stamp
        });
        let meta = json!({
            "kind":"single", "updated_unix_ms":10, "target_count":1, "has_export_json":true,
            "capture_binding":stamp
        });
        capture_read_point(
            &authority,
            runtime,
            health.to_string().as_bytes(),
            meta.to_string().as_bytes(),
        )
        .unwrap()
    };
    let before = point(&runtime, binding);
    let replay = |after, code, status| {
        let bytes = serde_json::to_string(&ReadRecord::new(before.clone(), after)).unwrap();
        for forbidden in ["PRIVATE", "private.invalid", "cgroup", "matched"] {
            assert!(!bytes.contains(forbidden));
        }
        std::fs::write(&path, &bytes).unwrap();
        let result = check(
            &[
                "east/dns@1",
                A,
                "west/dns@11",
                B,
                "--bindings",
                path.to_str().unwrap(),
                B_RECORD,
            ],
            code,
        );
        assert_eq!(result["left"]["binding"]["status"], status);
        assert_eq!(result["right"]["status"], "accounted");
    };
    replay(point(&runtime, binding), 0, "consistent");
    let mut changed = binding.clone();
    changed["generation"] = json!("3".repeat(32));
    replay(point(&runtime, &changed), 3, "generation_mismatch");
    let replaced = control.register_runtime(id, "replacement", "https://other.invalid");
    replay(point(&replaced, binding), 3, "revision_mismatch");
    std::fs::remove_dir_all(&dir).unwrap();
}
