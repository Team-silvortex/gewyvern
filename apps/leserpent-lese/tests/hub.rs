use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

#[path = "hub/harness.rs"]
mod harness;

const RULE: &str = include_str!("../../../docs/examples/hub-live.lese");

fn run(command: &str, input: &Value) -> Option<Value> {
    submit(
        command,
        (!input.is_null()).then(|| input.to_string()).as_deref(),
    )
}

fn submit(command: &str, input: Option<&str>) -> Option<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_leserpent-lese"))
        .arg(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(input) = input {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.stderr.is_empty());
    if !output.status.success() {
        assert!(output.stdout.is_empty());
        return None;
    }
    Some(serde_json::from_slice(&output.stdout).unwrap())
}

fn input(source: &str) -> Value {
    json!({"schema_version":1, "source":source, "phase":"live", "snapshot_revision":9007199254740993_u64,
        "runtime_count":9, "visible_runtime_count":6, "refresh_enabled":true})
}

#[test]
fn published_example_observes_only_a_live_card_with_refresh_enabled() {
    let mut request = input(RULE);
    let report = run("hub-check-v1", &request).expect("registered Hub rule was not served");
    assert_eq!(report["status"], "passed", "{report}");
    assert_eq!(report["observations"], 2);
    assert_eq!(report["effects"], 4);
    request["refresh_enabled"] = false.into();
    assert_eq!(run("hub-check-v1", &request).unwrap()["status"], "rejected");
    for phase in ["retained", "cached", "loading"] {
        request["phase"] = phase.into();
        let result = run("hub-check-v1", &request).unwrap();
        assert_eq!(result["status"], "rejected");
        assert_eq!(result["observations"], 1);
    }
}

fn equals(control: &str, expected: &str) -> String {
    format!(
        r#"fn main() =
        bind(target: gui.find(name: "{control}"),
          body: bind(state: gui.observe(target: target, field: "value"),
            body: eq(left: state, right: "{expected}")))"#
    )
}

#[test]
fn catalog_is_discoverable_but_only_advertises_card_reads() {
    let response = run("--hub-catalog", &Value::Null).unwrap();
    let catalog = &response["catalog"];
    assert_eq!(catalog["profile"], "leserpent.hub");
    assert_eq!(catalog["native_types"], json!([]));
    assert_eq!(response["fields"]["refresh"], "enabled");
    assert_eq!(response["fields"]["runtime_count"], "value");
    assert_eq!(
        response["controls"],
        json!([
            "topology_phase",
            "snapshot_revision",
            "runtime_count",
            "visible_runtime_count",
            "refresh"
        ])
    );
    let operations = catalog["operations"].as_array().unwrap();
    assert!(
        operations
            .iter()
            .all(|op| op["required_capability"] == "gui.read")
    );
    assert_eq!(
        operations
            .iter()
            .map(|op| op["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["gui.list", "gui.find", "gui.observe"]
    );
}

#[test]
fn exact_revision_and_counts_distinguish_empty_missing_and_filtered_cards() {
    for (id, expected) in [
        ("snapshot_revision", "9007199254740993"),
        ("runtime_count", "9"),
        ("visible_runtime_count", "6"),
    ] {
        let result = run("hub-check-v1", &input(&equals(id, expected))).unwrap();
        assert_eq!(result["status"], "passed", "{id}: {result}");
        assert_eq!(result["observations"], 1);
    }
    let mut request = input(&equals("runtime_count", "unknown"));
    request["snapshot_revision"] = Value::Null;
    request["runtime_count"] = Value::Null;
    request["visible_runtime_count"] = 0.into();
    for phase in ["awaiting", "loading", "unavailable"] {
        request["phase"] = phase.into();
        assert_eq!(run("hub-check-v1", &request).unwrap()["status"], "passed");
    }
    request["phase"] = "live".into();
    assert!(run("hub-check-v1", &request).is_none());
    request["snapshot_revision"] = 1.into();
    request["runtime_count"] = 0.into();
    assert_eq!(run("hub-check-v1", &request).unwrap()["status"], "rejected");
}

#[test]
fn a_rule_needs_a_real_observation_and_cannot_request_writes_or_another_profile() {
    for (source, expected) in [
        ("fn main() = true", "no_reads"),
        ("fn main() = gui.list()", "not_boolean"),
        ("fn main() = bind(ids: gui.list(), body: true)", "no_reads"),
        ("fn main() = evidence.assessment()", "compile_error"),
        ("fn main() = gui.set_text()", "denied"),
        (
            "fn main() = choose(when: true, then: true, otherwise: gui.click())",
            "denied",
        ),
        (&equals("other_card", "live"), "read_failed"),
        (&equals("refresh", "true"), "read_failed"),
        (
            r#"fn main() = bind(row: gui.observe(target: 1, field: "value"), body: true)"#,
            "read_failed",
        ),
        (
            r#"fn main() = bind(row: gui.find(name: "runtime_count"), body: true)"#,
            "no_reads",
        ),
        (&equals("topology_phase", "gui.click()"), "rejected"),
    ] {
        let report = run("hub-check-v1", &input(source)).unwrap();
        assert_eq!(report["status"], expected, "{source}: {report}");
        if expected != "rejected" {
            assert_eq!(report, json!({"status":expected}));
        }
    }
}

#[test]
fn invalid_or_oversized_observations_are_not_rules() {
    for (key, invalid) in [
        ("schema_version", json!(2)),
        ("endpoint", json!("not a card field")),
        ("phase", json!("unavailable")),
        ("phase", json!("unrecognized")),
        ("snapshot_revision", Value::Null),
        ("runtime_count", json!(5)),
        ("visible_runtime_count", json!(7)),
        ("runtime_count", json!(4097)),
        ("source", json!("x".repeat(16385))),
        ("source", json!("a\0b")),
    ] {
        let mut request = input(RULE);
        request[key] = invalid;
        assert!(run("hub-check-v1", &request).is_none(), "{key}");
    }
    assert!(run("hub-check-v1", &json!([1, RULE, "live", 1, 9, 6, true])).is_none());
}
