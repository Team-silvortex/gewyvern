use super::*;
use gewyvern::evidence::kafka::diagnose;
use serde_json::{Value, json};

const PRODUCE: &str = include_str!("../../docs/fixtures/kafka-evidence-produce-synthetic.json");
const RETRY: &str = include_str!("../../docs/fixtures/kafka-evidence-retry-synthetic.json");
const GAPS: &str = include_str!("../../docs/fixtures/kafka-evidence-gaps-synthetic.json");
const ACKS: &str = "--client-acknowledged-batches";

fn check(sandbox: &Sandbox, input: &str, args: &[&str]) -> Output {
    let path = sandbox.path("private-report");
    fs::write(&path, input).unwrap();
    let out = sandbox
        .gewyvern_command()
        .args(["evidence", "kafka", "--report"])
        .arg(&path)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), input);
    assert!(out.stderr.is_empty(), "{out:?}");
    out
}

#[test]
fn a_logical_batch_is_acknowledged_once_even_if_two_attempts_got_positive_replies() {
    let sandbox = Sandbox::new("kafka-batch-acks");
    for (input, client, observed, relation, exit) in [
        (PRODUCE, 5, 5, "equal", 0),
        (RETRY, 1, 1, "equal", 0),
        (RETRY, 2, 1, "client_higher", 3),
        (RETRY, 0, 1, "observed_higher", 3),
        (RETRY, u64::MAX, 1, "client_higher", 3),
        // One matched partition in an incomplete response. A later ack
        // with a broken retry reference cannot establish a second batch.
        (GAPS, 1, 1, "equal", 3),
    ] {
        let out = check(&sandbox, input, &["--json", ACKS, &client.to_string()]);
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        let mut expected = json!(diagnose(input).unwrap());
        assert!(expected.get("batch_ack_check").is_none());
        assert_eq!(
            expected["exchange_summary"]["acknowledged_batches"],
            observed
        );
        if client != observed {
            expected["assessment"] = json!("gaps");
        }
        expected["batch_ack_check"] = json!({
            "client_acknowledged_batches": client,
            "observed_acknowledged_batches": observed,
            "absolute_difference": client.abs_diff(observed),
            "relation": relation,
        });
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
            expected
        );
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn equal_totals_leave_missing_extra_and_unlinked_partitions_locatable() {
    let sandbox = Sandbox::new("kafka-batch-gap-positions");
    let out = check(&sandbox, GAPS, &[ACKS, "1", "--client-completed", "2"]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stdout).unwrap();
    for part in [
        "connections[0].events[2].partitions[2]: unexpected partition",
        "topic[1] partition 0: missing from response",
        "unlinked retry (changed record count)",
        "client timeout without reply",
        "Client timeout: events[6]",
        "request[3] connections[1].events[0] id=31 acks=1 (leader): pending",
        "response order gap",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("Capture incomplete"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn repeated_timeouts_cannot_hide_a_late_unresolved_request_or_duplicate_a_reply() {
    let sandbox = Sandbox::new("kafka-bounded-timeout-examples");
    let mut input: Value = serde_json::from_str(GAPS).unwrap();
    let original = input["connections"][0].clone();
    input["connections"]
        .as_array_mut()
        .unwrap()
        .splice(0..0, vec![original; 6]);
    let out = check(
        &sandbox,
        &input.to_string(),
        &["--client-completed", "8", ACKS, "7"],
    );
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("connections[7].events[0] id=31 acks=1 (leader): pending"),
        "{text}"
    );
    assert!(
        text.contains("connections[7].events[2]: response order gap"),
        "{text}"
    );
    assert!(text.contains("Client timeout: events[6]"), "{text}");
    assert_eq!(
        text.matches("equal counts do not establish a one-to-one match")
            .count(),
        2
    );
    assert!(text.matches("  request[").count() <= 9);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn agreement_in_either_unit_cannot_hide_an_independent_mismatch() {
    let sandbox = Sandbox::new("kafka-two-counts");
    for (input, requests, batches, request_match, batch_match, exit) in [
        (PRODUCE, "3", "5", "equal", "equal", 0),
        (RETRY, "4", "1", "equal", "equal", 0),
        (RETRY, "3", "1", "observed_higher", "equal", 3),
        (RETRY, "4", "2", "equal", "client_higher", 3),
        (RETRY, "5", "0", "client_higher", "observed_higher", 3),
        (GAPS, "2", "1", "equal", "equal", 3),
    ] {
        let out = check(
            &sandbox,
            input,
            &[ACKS, batches, "--json", "--client-completed", requests],
        );
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["completion_check"]["relation"], request_match);
        assert_eq!(doc["batch_ack_check"]["relation"], batch_match);
        assert_eq!(
            doc["assessment"],
            if exit == 0 { "observed" } else { "gaps" }
        );
        let original = json!(diagnose(input).unwrap());
        for field in [
            "gap_connection_indexes",
            "observations",
            "exchange_summary",
            "totals",
        ] {
            assert_eq!(doc[field], original[field]);
        }
    }
    let text = check(&sandbox, RETRY, &["--client-completed", "4", ACKS, "2"]);
    assert_eq!(text.status.code(), Some(3));
    let text = String::from_utf8(text.stdout).unwrap();
    for phrase in [
        "Client comparison: 4 client vs 4",
        "Batch comparison: 2 client vs 1",
        "not a loss count",
    ] {
        assert!(text.contains(phrase), "{phrase}: {text}");
    }
    assert_runtime_roots_absent(&sandbox);
}
