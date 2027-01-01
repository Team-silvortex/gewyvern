use serde_json::{Value, json};
use silvortex_bounded_io::process::{OutputLimits, run_command_output};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

const SUMMARY: &str = "private saved review.json";

struct Helper(PathBuf);

impl Helper {
    fn new(label: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
        fs::create_dir_all(root).unwrap();
        let dir = root.join(format!("review-helper-{}-{label}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let helper = Self(dir);
        // Use an isolated executable location, even if Cargo also built gewyvern.
        fs::hard_link(env!("CARGO_BIN_EXE_leserpentd"), helper.binary()).unwrap();
        helper
    }

    fn binary(&self) -> PathBuf {
        self.0
            .join(format!("leserpentd{}", std::env::consts::EXE_SUFFIX))
    }

    fn invoke(&self, input: Option<&[u8]>, extra: &[&str]) -> Output {
        let out = run_command_output(
            Command::new(self.binary())
                .env_clear()
                .current_dir(&self.0)
                .env("LESERPENT_DATABASE", "private-unused.sqlite")
                .stdin(Stdio::null())
                .arg("review-protocol-v1")
                .args(extra),
            input,
            Duration::from_secs(10),
            OutputLimits::new(8192, 4096),
            "one-shot protocol review",
        )
        .unwrap();
        assert!(!self.0.join("private-unused.sqlite").exists());
        for bytes in [&out.stdout, &out.stderr] {
            let text = String::from_utf8_lossy(bytes);
            for marker in ["private", "review-helper-", "937511"] {
                assert!(!text.contains(marker), "disclosed {marker}");
            }
        }
        out
    }

    fn reply(&self, bytes: &[u8]) -> Value {
        let out = self.invoke(Some(bytes), &[]);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert!(out.stderr.is_empty());
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn one_local_request_returns_the_saved_summary_without_starting_a_service() {
    let helper = Helper::new("read");
    let path = helper.0.join(SUMMARY);
    let mut doc = json!({
        "schema_version": 1, "kind": "protocol_review", "protocol": "redis",
        "assessment": "observed", "evidence": "observed", "completion": null, "secondary": null,
        "coverage": {"source": "connections", "connections": 2, "gap_connections": 0,
                     "incomplete": false, "comparable": true}
    });
    let mut request = serde_json::to_vec(&["review", SUMMARY]).unwrap();
    request.resize(16_384, b' ');
    for compared in [false, true] {
        if compared {
            // Equal totals do not repair the missing serial associations.
            doc["completion"] = json!({"client": 8, "observed": 8});
            doc["assessment"] = json!("gaps");
            doc["evidence"] = json!("gaps");
        }
        let bytes = serde_json::to_vec(&doc).unwrap();
        fs::write(&path, &bytes).unwrap();
        assert_eq!(
            helper.reply(&request),
            json!({"schema_version": 1, "origin": "saved", "review": doc})
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    // The same valid request plus one more whitespace byte is a framing error.
    request.push(b' ');
    assert_framing_error(helper.invoke(Some(&request), &[]));
}

#[test]
fn well_formed_requests_return_only_a_typed_rejection() {
    let helper = Helper::new("errors");
    fs::write(
        helper.0.join(SUMMARY),
        br#"{"private-data":"private-body"}"#,
    )
    .unwrap();
    for (args, reason) in [
        (json!(["review", SUMMARY]), "invalid_input"),
        (json!(["review", "private-missing.json"]), "read_failed"),
        (json!(["review", SUMMARY, "--json"]), "invalid_input"),
        (json!(["review", "private-\u{0}name"]), "invalid_input"),
        (json!(["private-operation", SUMMARY]), "invalid_input"),
        (
            json!([
                "diagnose",
                "dns",
                "--tcp",
                SUMMARY,
                "--client-timeouts",
                "937511"
            ]),
            "invalid_input",
        ),
        (
            json!([
                "diagnose",
                "http",
                "--report",
                SUMMARY,
                "--client-received-replies",
                "0"
            ]),
            "invalid_input",
        ),
        (
            json!([
                "diagnose",
                "dns",
                "--udp",
                SUMMARY,
                "--client-timeouts",
                "0"
            ]),
            "reader_unavailable",
        ),
    ] {
        assert_eq!(
            helper.reply(&serde_json::to_vec(&args).unwrap()),
            json!({"schema_version": 1, "error": reason}),
            "{args}"
        );
    }
}

fn assert_framing_error(out: Output) {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty() && !out.stderr.is_empty());
}

#[test]
fn stdio_accepts_only_one_string_array_and_no_command_line_payload() {
    let helper = Helper::new("framing");
    for invalid in [
        b"".as_slice(),
        b"private-\xff",
        br#"{"review":"private-path"}"#,
        br#"["review",937511]"#,
        br#"["review","private-path"] ["review","private-other"]"#,
        br#"["review","private-truncated"#,
    ] {
        assert_framing_error(helper.invoke(Some(invalid), &[]));
    }
    assert_framing_error(helper.invoke(None, &["review", SUMMARY]));
}
