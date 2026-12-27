use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output};

#[path = "saved_evidence/bindings.rs"]
mod bindings;

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_leserpent"))
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .env_remove("LESERPENT_IPC_TOKEN")
        .env_remove("LESERPENT_REMOTE_TOKEN")
        .env("LESERPENT_REMOTE", "invalid-not-used")
        .args(["--json", "evidence", "compare"])
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn saved_files_need_no_authority_and_partial_results_remain_machine_readable() {
    let left = "docs/examples/dns-saved-a.json";
    let right = "docs/examples/dns-saved-b.json";
    let compare = |b: &str| run(&["east/dns", left, "west/dns", b]);
    let full = compare(right);
    assert!(full.status.success() && full.stderr.is_empty());
    let doc: Value = serde_json::from_slice(&full.stdout).unwrap();
    assert_eq!(doc["assessment"], "overlapping_facts");
    assert_eq!(doc["timeline"]["overlap_ms"], 19);
    assert_eq!(doc["timeline"]["aligned"], "unknown_clock");
    assert!(doc["timeline"]["clock_b_minus_a_ms"].is_null());
    for missing in ["-", "no-such-private-file.json"] {
        let gap = compare(missing);
        assert_eq!(gap.status.code(), Some(3));
        assert!(gap.stderr.is_empty());
        let partial: Value = serde_json::from_slice(&gap.stdout).unwrap();
        assert_eq!(partial["assessment"], "gaps");
        assert_eq!(partial["left"], doc["left"]);
        assert_eq!(partial["right"]["status"], "missing");
        assert_eq!(partial["timeline"]["right_gap"], "no_capture");
        assert_eq!(partial["timeline"]["reported"], "unavailable");
        assert!(!partial.to_string().contains("private-file"));
    }
    let rejected = run(&["east/dns", left, "west/dns", right, "--since-ms", "-1"]);
    assert_eq!(rejected.status.code(), Some(2));
    assert!(rejected.stdout.is_empty());
}

#[test]
fn unreadable_lese_rule_does_not_hide_the_comparison_or_pass_the_check() {
    let out = run(&[
        "east/dns",
        "docs/examples/dns-saved-a.json",
        "west/dns",
        "docs/examples/dns-saved-b.json",
        "--lese-check",
        "missing-private-rule.lese",
    ]);
    assert_eq!(out.status.code(), Some(2));
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["assessment"], "overlapping_facts");
    assert_eq!(doc["lese_check"]["status"], "unreadable");
    assert!(!doc.to_string().contains("private-rule"));
    assert!(out.stderr.is_empty());
}

#[test]
#[ignore = "requires the locked apps/leserpent-lese build beside leserpent"]
fn independent_lese_vm_can_narrow_but_not_override_saved_evidence() {
    let rule = "docs/examples/dns-overlap.lese";
    let compare = |right: &str, script: &str, tail: &[&str], code: i32| {
        let mut args = vec![
            "east/dns",
            "docs/examples/dns-saved-a.json",
            "west/dns",
            right,
            "--lese-check",
            script,
        ];
        args.extend_from_slice(tail);
        let out = run(&args);
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        assert!(out.stderr.is_empty());
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let right = "docs/examples/dns-saved-b.json";
    let complete = compare(right, rule, &[], 0);
    assert_eq!(complete["lese_check"]["status"], "passed");
    assert_eq!(complete["lese_check"]["reads"], 3);
    for gap in [
        compare(right, rule, &["--since-ms", "1797163200136"], 3),
        compare("-", rule, &[], 3),
    ] {
        assert_eq!(gap["lese_check"]["status"], "rejected");
        assert_eq!(gap["lese_check"]["reads"], 1);
        assert_eq!(gap["assessment"], "gaps");
    }
    let dir = std::env::temp_dir().join(format!("lese-rule-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("private-rule.lese");
    let file = path.to_str().unwrap();
    std::fs::write(&path, r#"fn main() = bind(s: evidence.status(side: "right"), body: eq(left: s, right: "missing"))"#).unwrap();
    let partial = compare("-", file, &[], 3);
    assert_eq!(partial["lese_check"]["status"], "passed");
    assert_eq!(partial["assessment"], "gaps");
    let denied = compare(right, file, &[], 3);
    assert_eq!(denied["lese_check"]["status"], "rejected");
    assert_eq!(denied["assessment"], "overlapping_facts");
    assert_eq!(denied["left"], complete["left"]);
    std::fs::write(&path, "fn main() = private_unknown()").unwrap();
    let error = compare(right, file, &[], 2);
    assert_eq!(error["lese_check"]["status"], "compile_error");
    assert!(!error.to_string().contains("private"));
    assert_eq!(error["right"], complete["right"]);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn archived_linux_dns_status_is_not_mistaken_for_a_window_or_delivery() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../docs/fixtures/gewyvern_product_dns_linux_x86_64_20261113.json"
    ))
    .unwrap();
    let folder = std::env::temp_dir().join(format!("leserpent-dns-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let a = folder.join("udp.json");
    let b = folder.join("error.json");
    let mut runs = 0;
    for row in fixture["runs"].as_array().unwrap() {
        let pair = row["packages"].as_array().unwrap();
        for (path, source) in [(&a, &pair[0]), (&b, &pair[1])] {
            std::fs::write(path, source["capture"].to_string()).unwrap();
        }
        let out = run(&[
            "east/dns",
            a.to_str().unwrap(),
            "west/dns",
            b.to_str().unwrap(),
        ]);
        assert_eq!(out.status.code(), Some(3));
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["assessment"], "unknown_span");
        for gap in ["left_gap", "right_gap"] {
            assert_eq!(result["timeline"][gap], "status_only");
        }
        assert_eq!(result["timeline"]["causality"], "not_established");
        assert!(result["timeline"]["separation_ms"].is_null());
        for (name, source) in [("left", &pair[0]), ("right", &pair[1])] {
            let side = &result[name];
            assert_eq!(side["status"], "accounted");
            assert!(side["capture"]["facts"].is_null());
            for field in [
                "run_id",
                "kernel",
                "received",
                "retained",
                "final_accounted",
                "incomplete",
            ] {
                assert_eq!(side["capture"][field], source["capture"][field]);
            }
        }
        assert!(!result.to_string().contains("/sys/"));
        runs += 1;
    }
    assert_eq!(runs, 6);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn human_output_keeps_raw_spans_separate_from_clock_and_delivery_inferences() {
    let out = Command::new(env!("CARGO_BIN_EXE_leserpent"))
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .env_clear()
        .args([
            "evidence",
            "compare",
            "east/dns",
            "docs/examples/dns-saved-a.json",
            "west/dns",
            "docs/examples/dns-saved-b.json",
        ])
        .output()
        .unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Recorded spans: overlap (19 ms)"));
    assert!(text.contains("clock offset unknown"));
    assert!(text.contains("do not prove continuous coverage, delivery or causality"));
}
