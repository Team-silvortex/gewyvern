use serde_json::{Value, json};
use silvortex_bounded_io::process::{OutputLimits, run_command_output};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

const FILE: &str = "private-summary.json";

struct Local(PathBuf);

impl Local {
    fn new(label: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
        fs::create_dir_all(root).unwrap();
        let dir = root.join(format!("review-cli-{}-{label}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let local = Self(dir);
        // Neither entry point may discover a reader in Cargo's output directory.
        fs::hard_link(env!("CARGO_BIN_EXE_leserpent"), local.binary()).unwrap();
        local
    }

    fn binary(&self) -> PathBuf {
        self.0
            .join(format!("leserpent{}", std::env::consts::EXE_SUFFIX))
    }

    fn run(&self, args: &[&str], json: bool) -> Output {
        let mut command = Command::new(self.binary());
        command
            .env_clear()
            .current_dir(&self.0)
            .stdin(Stdio::null());
        if json {
            command.arg("--json");
        }
        let out = run_command_output(
            command.arg("evidence").args(args),
            None,
            Duration::from_secs(10),
            OutputLimits::new(8192, 4096),
            "offline review",
        )
        .unwrap();
        for bytes in [&out.stdout, &out.stderr] {
            let text = String::from_utf8_lossy(bytes);
            for marker in ["private-", "review-cli-", "18446744073709551616", "937511"] {
                assert!(!text.contains(marker), "disclosed {marker}");
            }
        }
        out
    }

    fn saved(&self, bytes: &[u8]) -> Output {
        let file = self.0.join(FILE);
        fs::write(&file, bytes).unwrap();
        let out = self.run(&["review", FILE], true);
        assert_eq!(fs::read(file).unwrap(), bytes);
        out
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn observed() -> Value {
    json!({
        "schema_version": 1, "kind": "protocol_review", "protocol": "kafka",
        "assessment": "observed", "evidence": "observed",
        "completion": {"client": 4, "observed": 4},
        "secondary": {"unit": "acknowledged_batches", "client": 1, "observed": 1},
        "coverage": {"source": "connections", "connections": 1, "gap_connections": 0,
                     "incomplete": null, "comparable": true}
    })
}

fn dns() -> Value {
    json!({
        "schema_version": 1, "kind": "protocol_review", "protocol": "dns",
        "assessment": "observed", "evidence": "observed",
        "completion": {"client": 1, "observed": 1}, "secondary": null,
        "coverage": {"source": "dns", "tcp_candidates": 2, "tcp_incomplete": false,
            "udp": {"matched_pairs": 1, "query_only": 0, "response_only": 0,
                    "ambiguous_id": 0, "question_mismatch": 0, "incomplete": false,
                    "same_metadata": null, "client_timeouts": 0, "client_retransmissions": null}}
    })
}

fn assert_saved(out: Output, expected: &Value, exit: i32) {
    assert_eq!(out.status.code(), Some(exit), "{out:?}");
    assert!(out.stderr.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        json!({"schema_version": 1, "origin": "saved", "review": expected})
    );
}

fn rejected(out: Output) -> String {
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty() && !out.stderr.is_empty());
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn saved_results_preserve_counts_nulls_and_the_verdict_before_differences() {
    let local = Local::new("saved");
    let mut mismatch = observed();
    mismatch["secondary"]["client"] = json!(u64::MAX);
    mismatch["assessment"] = json!("gaps");
    let mut empty = observed();
    empty["assessment"] = json!("no_observations");
    empty["evidence"] = json!("no_observations");
    empty["coverage"]["connections"] = json!(0);
    empty["completion"] = json!({"client": 0, "observed": 0});
    empty["secondary"] = Value::Null;
    let mut restart = dns();
    restart["coverage"]["udp"]["same_metadata"] = json!(false);
    restart["assessment"] = json!("gaps");
    restart["evidence"] = json!("gaps");
    for (doc, code) in [
        (observed(), 0),
        (mismatch, 3),
        (empty, 3),
        (dns(), 0),
        (restart, 3),
    ] {
        assert_saved(local.saved(&serde_json::to_vec(&doc).unwrap()), &doc, code);
    }
    let human = local.run(&["review", FILE], false);
    assert_eq!(human.status.code(), Some(3));
    assert!(human.stderr.is_empty());
    let text = String::from_utf8(human.stdout).unwrap();
    assert_eq!(
        text.lines().next(),
        Some("dns (saved summary, not recomputed): gaps")
    );
    assert!(text.contains("not recomputed") && text.contains("context only"));
    assert!(text.contains("retry not established"));
}

#[test]
fn saved_summaries_distinguish_impossible_observations_from_client_disagreement() {
    let local = Local::new("subset");
    for (protocol, unit, subset) in [
        ("smtp", "accepted_messages", true),
        ("otlp", "rejected_exports", true),
        ("kafka", "acknowledged_batches", false),
        ("amqp", "settled_deliveries", false),
        ("nats", "received_replies", false),
    ] {
        let mut doc = observed();
        doc["protocol"] = json!(protocol);
        doc["completion"] = json!({"client": 1, "observed": 1});
        doc["secondary"] = json!({"unit": unit, "client": 2, "observed": 2});
        let out = local.saved(&serde_json::to_vec(&doc).unwrap());
        if subset {
            rejected(out);
        } else {
            assert_saved(out, &doc, 0);
        }
        doc["secondary"]["observed"] = json!(1);
        doc["assessment"] = json!("gaps");
        assert_saved(local.saved(&serde_json::to_vec(&doc).unwrap()), &doc, 3);
        let human = local.run(&["review", FILE], false);
        assert_eq!(human.status.code(), Some(3));
        let text = String::from_utf8(human.stdout).unwrap();
        assert!(text.lines().next().unwrap().ends_with(": counts differ"));
        assert!(text.contains("Before count differences: observations found"));
    }
}

#[test]
fn only_one_bounded_utf8_summary_is_accepted() {
    let local = Local::new("size");
    let doc = observed();
    let mut bytes = serde_json::to_vec(&doc).unwrap();
    bytes.resize(4096, b' ');
    assert_saved(local.saved(&bytes), &doc, 0);
    bytes.push(b' ');
    rejected(local.saved(&bytes));
    for bad in [b"".as_slice(), b"private-text", b"private-\xff", b"[]"] {
        rejected(local.saved(bad));
    }
    rejected(local.saved(format!("{doc} {doc}").as_bytes()));
    let duplicate = format!(
        r#"{{"protocol":"private-duplicate",{}"#,
        &doc.to_string()[1..]
    );
    rejected(local.saved(duplicate.as_bytes()));
    rejected(local.run(&["review", "private-missing"], true));
    #[cfg(unix)]
    {
        fs::write(local.0.join(FILE), doc.to_string()).unwrap();
        std::os::unix::fs::symlink(FILE, local.0.join("private-link")).unwrap();
        rejected(local.run(&["review", "private-link"], true));
    }
}

#[test]
fn saved_summaries_reject_unknown_fields_and_inconsistent_claims() {
    let local = Local::new("invalid");
    for (key, bad) in [
        ("/schema_version", json!(2)),
        ("/kind", json!("private-kind")),
        ("/protocol", json!("private-protocol")),
        ("/assessment", json!("private-verdict")),
        ("/evidence", json!("gaps")),
        ("/completion/client", json!(5)),
        ("/completion/observed", json!(-1)),
        ("/secondary/unit", json!("received_replies")),
        ("/secondary/client", json!(2)),
        ("/coverage/source", json!("private-source")),
        ("/coverage/gap_connections", json!(1)),
        ("/coverage/incomplete", json!(true)),
        ("/coverage/comparable", json!(false)),
    ] {
        let mut doc = observed();
        *doc.pointer_mut(key).unwrap() = bad;
        rejected(local.saved(&serde_json::to_vec(&doc).unwrap()));
    }
    for path in ["", "/coverage", "/completion", "/secondary"] {
        let mut doc = observed();
        doc.pointer_mut(path).unwrap()["private-field"] = json!("private-content");
        rejected(local.saved(&serde_json::to_vec(&doc).unwrap()));
    }
    let mut missing = observed();
    missing.as_object_mut().unwrap().remove("secondary");
    rejected(local.saved(&serde_json::to_vec(&missing).unwrap()));
    let mut excessive = observed();
    excessive["assessment"] = json!("gaps");
    excessive["evidence"] = json!("gaps");
    excessive["coverage"]["gap_connections"] = json!(2);
    rejected(local.saved(&serde_json::to_vec(&excessive).unwrap()));
    for (key, bad) in [
        ("/protocol", json!("http")),
        ("/coverage/udp", Value::Null),
        ("/coverage/udp/matched_pairs", json!(3)),
        ("/coverage/udp/same_metadata", json!(false)),
        ("/coverage/udp/ambiguous_id", json!(1)),
        ("/coverage/tcp_incomplete", Value::Null),
    ] {
        let mut doc = dns();
        *doc.pointer_mut(key).unwrap() = bad;
        rejected(local.saved(&serde_json::to_vec(&doc).unwrap()));
    }
}

#[test]
fn invalid_requests_fail_before_reader_lookup_and_never_repeat_arguments() {
    let local = Local::new("arguments");
    let invalid = |args: &[&str]| {
        let error = rejected(local.run(args, true));
        assert!(error.contains("Invalid protocol review input"), "{args:?}");
    };
    for args in [
        &["review"][..],
        &["review", FILE, "--client-completed", "937511"],
        &["review", "--private-file"],
        &["diagnose", "private-protocol", "--report", FILE],
        &["diagnose", "http", "--report", FILE, "--report", FILE],
        &[
            "diagnose",
            "http",
            "--report",
            FILE,
            "--private-flag",
            "937511",
        ],
        &[
            "diagnose",
            "http",
            "--report",
            FILE,
            "--client-timeouts",
            "0",
        ],
        &["diagnose", "dns", "--report", FILE],
        &["diagnose", "dns", "--tcp", FILE, "--status", FILE],
        &["diagnose", "dns", "--status", FILE],
        &["diagnose", "kafka", "--report", FILE, "--client-completed"],
    ] {
        invalid(args);
    }
    for flag in [
        "--client-completed",
        "--client-timeouts",
        "--client-retransmissions",
    ] {
        invalid(&["diagnose", "dns", "--tcp", FILE, flag, "0"]);
        invalid(&["diagnose", "dns", "--udp", FILE, flag, "0", flag, "0"]);
    }
    for (protocol, flag) in [
        ("otlp", "--client-rejected-exports"),
        ("kafka", "--client-acknowledged-batches"),
        ("amqp", "--client-settled-deliveries"),
        ("nats", "--client-received-replies"),
        ("smtp", "--client-accepted-messages"),
    ] {
        invalid(&["diagnose", "http", "--report", FILE, flag, "0"]);
        invalid(&["diagnose", protocol, "--report", FILE, flag, "0", flag, "0"]);
        invalid(&[
            "diagnose",
            protocol,
            "--report",
            FILE,
            flag,
            "18446744073709551616",
        ]);
        let error = rejected(local.run(&["diagnose", protocol, "--report", FILE, flag, "0"], true));
        assert!(error.contains("configuration error"), "{protocol}");
    }
    for bad in [
        "",
        "01",
        "-1",
        "+1",
        "1.0",
        " 1",
        "private-count",
        "18446744073709551616",
    ] {
        invalid(&[
            "diagnose",
            "http",
            "--report",
            FILE,
            "--client-completed",
            bad,
        ]);
    }
}
