//! Exercise the packaged helper entry, not a second parser in the test.
use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const ID: &str = "0123456789abcdef0123456789abcdef";

fn host(args: &[&str], input: &[u8]) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_leserpentd"))
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    process.stdin.take().unwrap().write_all(input).unwrap();
    process.wait_with_output().unwrap()
}

fn visit(source: &str) -> Value {
    let request = json!({"schema_version":1, "request_id":ID, "source": source});
    let out = host(&["product-plan-v1"], request.to_string().as_bytes());
    assert!(out.status.success() && out.stderr.is_empty());
    let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(plan["request_id"], ID);
    assert_eq!(plan["schema_version"], 1);
    plan
}

#[test]
fn product_session_catalog_plans_exactly_one_visit_without_dispatch() {
    let out = host(&["--product-catalog"], &[]);
    assert!(out.status.success() && out.stderr.is_empty());
    let catalog: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(catalog["profile"], "product");
    assert_eq!(catalog["limits"]["calls"], 1);
    let calls = catalog["operations"].as_array().unwrap();
    // Deliberately independent of the derived catalog: swapped actions or
    // an accidentally removed human boundary must fail here too.
    let expected = [
        ("health", "authority.health", None, false),
        (
            "orchestra-plan-catalog",
            "orchestra.plan_catalog",
            Some("row"),
            false,
        ),
        ("orchestra-history", "orchestra.history", Some("row"), false),
        (
            "runtime-unregistration-receipt",
            "runtime.unregistration_receipt",
            Some("command_id"),
            false,
        ),
        (
            "leselang-export",
            "leselang.export_refresh",
            Some("row"),
            false,
        ),
        ("orchestra-run", "orchestra.request_run", None, true),
        ("orchestra-cancel", "orchestra.request_cancel", None, true),
        ("orchestra-retry", "orchestra.request_retry", None, true),
        ("orchestra-delete", "orchestra.request_delete", None, true),
        ("runtime-register", "runtime.request_register", None, true),
        (
            "runtime-unregister",
            "runtime.request_unregister",
            Some("row"),
            true,
        ),
        (
            "rust-web-console",
            "orchestra.request_session",
            Some("row"),
            true,
        ),
        (
            "reverse-daemon-bootstrap",
            "lifecycle.request_bootstrap",
            None,
            true,
        ),
        (
            "gewyvern-provision",
            "lifecycle.request_provision",
            None,
            true,
        ),
        (
            "gewyvern-retire",
            "lifecycle.request_retire_runtime",
            None,
            true,
        ),
        (
            "daemon-retire",
            "lifecycle.request_retire_daemon",
            None,
            true,
        ),
        (
            "runtime-registration-update",
            "runtime.request_registration_update",
            Some("row"),
            true,
        ),
    ];
    assert_eq!(calls.len(), expected.len());
    for (id, name, input, human) in expected {
        let call = calls.iter().find(|row| row["id"] == id).unwrap();
        assert_eq!(call["name"], name);
        assert_eq!(call["requires_human_confirmation"], human);
        let (args, value) = match input {
            None => {
                assert_eq!(call["parameters"], json!([]));
                (String::new(), String::new())
            }
            Some(key) => {
                assert_eq!(
                    call["parameters"],
                    json!([{"name":key,"type":"string","required":true}])
                );
                let value = match key {
                    "row" => format!("r{ID}"),
                    "command_id" => "sample".to_owned(),
                    _ => panic!("unexpected parameter {key}"),
                };
                (format!(r#"{key}: "{value}""#), value)
            }
        };
        let plan = visit(&format!("fn main() = {name}({args})"));
        assert_eq!(
            plan,
            json!({"schema_version": 1, "request_id": ID, "status":"planned",
            "action":id, "value":value})
        );
    }
}

#[test]
fn product_session_rejects_malformed_envelopes_without_echoing_input() {
    for invalid in [
        format!(r#"[1,"{ID}","sensitive"]"#),
        format!(r#"{{"schema_version":1,"request_id":"{ID}","source":"","source":"sensitive"}}"#),
        format!(
            r#"{{"schema_version":1,"request_id":"{ID}","source":"sensitive","start_only":true}}"#
        ),
        format!(r#"{{"schema_version":2,"request_id":"{ID}","source":"sensitive"}}"#),
        format!(
            r#"{{"schema_version":1,"request_id":"{}","source":"sensitive"}}"#,
            ID.to_uppercase()
        ),
        format!(r#"{{"schema_version":1,"request_id":"{ID}","source":"sensitive"}} {{}}"#),
        " ".repeat(8193),
    ] {
        let out = host(&["product-plan-v1"], invalid.as_bytes());
        assert!(!out.status.success() && out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("sensitive"));
    }
    for command in ["--product-catalog", "product-plan-v1"] {
        let out = host(&[command, "--help"], &[]);
        assert!(!out.status.success() && out.stdout.is_empty());
    }
    for source in [
        "fn main() = hub.close()",
        "fn main() = orchestra.request_delete(confirmed: true)",
        "fn main() = runtime.request_unregister(confirmed: true)",
        "fn main() = orchestra.request_session()",
        r#"fn main() = orchestra.plan_catalog(row: "sensitive")"#,
        "fn main() = authority.health() trailing",
    ] {
        let denied = visit(source);
        assert!(matches!(
            denied["status"].as_str(),
            Some("compile_error" | "denied" | "invalid_argument")
        ));
        assert_eq!(denied["action"], "");
        assert_eq!(denied["value"], "");
    }
}
