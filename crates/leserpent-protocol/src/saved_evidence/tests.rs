use super::*;
use serde_json::{Value, json};

mod bindings;
mod clock_replay;
mod collector_replay;
mod sessions;
mod timeline;

const A: &str = include_str!("../../../../docs/examples/dns-saved-a.json");
const B: &str = include_str!("../../../../docs/examples/dns-saved-b.json");

fn sample() -> Value {
    serde_json::from_str(B).unwrap()
}

pub(super) fn args() -> Vec<String> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/examples/");
    vec![
        "east/dns".into(),
        format!("{root}dns-saved-a.json"),
        "west/dns".into(),
        format!("{root}dns-saved-b.json"),
    ]
}

pub(super) fn bound_args() -> Vec<String> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/examples/");
    let mut inputs = args();
    inputs[0].push_str("@7");
    inputs[2].push_str("@11");
    inputs.extend([
        "--bindings".into(),
        format!("{root}dns-binding-a.json"),
        format!("{root}dns-binding-b.json"),
    ]);
    inputs
}

#[test]
fn distinct_authorities_can_share_local_ids_and_only_fact_spans_are_compared() {
    let mut inputs = args();
    let result = compare(&inputs).unwrap();
    assert_eq!(result.assessment, Assessment::OverlappingFacts);
    assert_eq!(result.left.runtime, result.right.runtime);
    let left = result.left.capture.unwrap();
    let right = result.right.capture.unwrap();
    assert_eq!(left.run_id, right.run_id);
    assert_ne!(left.scope_sha256, right.scope_sha256);
    assert_eq!(left.facts.unwrap().last_ms, Some(1797163200135));
    inputs[3] = inputs[1].clone();
    assert_eq!(
        compare(&inputs).unwrap().assessment,
        Assessment::Indistinguishable
    );
    inputs[2] = inputs[0].clone();
    assert_eq!(
        compare(&inputs).unwrap().assessment,
        Assessment::SameRuntime
    );
    inputs[2] = "not/an/alias".into();
    assert!(compare(&inputs).is_err());
}

#[test]
fn cutoff_is_inclusive_and_an_absent_side_never_hides_good_evidence() {
    let mut inputs = args();
    inputs.extend(["--since-ms".into(), "1797163200135".into()]);
    assert_eq!(
        compare(&inputs).unwrap().assessment,
        Assessment::OverlappingFacts
    );
    inputs[5] = "1797163200136".into();
    let stale = compare(&inputs).unwrap();
    assert_eq!(stale.assessment, Assessment::Gaps);
    assert_eq!(stale.left.capture.unwrap().before_cutoff, Some(true));
    assert_eq!(stale.right.capture.unwrap().before_cutoff, Some(false));
    inputs[1] = "-".into();
    let result = compare(&inputs).unwrap();
    assert_eq!(result.assessment, Assessment::Gaps);
    assert_eq!(result.left.status, Status::Missing);
    assert_eq!(result.right.status, Status::Accounted);
    assert!(result.right.capture.is_some());
}

#[test]
fn only_allowlisted_fields_leave_the_reader_and_status_has_no_fact_times() {
    let mut doc = sample();
    doc["facts"][0]["kind"] = json!({"text":"PRIVATE-PAYLOAD"});
    doc["facts"].as_array_mut().unwrap().reverse();
    doc["private"] = json!("PRIVATE-METADATA");
    let capture = project(&doc.to_string(), None).unwrap();
    assert_eq!(
        capture.facts.as_ref().unwrap().first_ms,
        Some(1797163200116)
    );
    let output = serde_json::to_string(&capture).unwrap();
    assert!(
        !output.contains("PRIVATE") && !output.contains("cgroup") && !output.contains("demo-west")
    );
    let status = project(&doc["capture"].to_string(), Some(1)).unwrap();
    assert!(status.facts.is_none() && status.before_cutoff.is_none());
    doc["facts"] = json!([]);
    assert_eq!(
        project(&doc.to_string(), None)
            .unwrap()
            .facts
            .unwrap()
            .first_ms,
        None
    );
    assert!(
        project(
            &A.replace("\"capture\":", "\"capture\":null,\"capture\":"),
            None
        )
        .is_none()
    );
    assert!(project(&A.replace("1801-825000", "/private/path"), None).is_none());
}

#[test]
fn recorded_loss_requires_incomplete_and_exact_decimal_accounting() {
    let mut doc = sample();
    doc["capture"]["kernel"]["matched"] = json!("18446744073709551615");
    doc["capture"]["kernel"]["ring_dropped"] = json!("18446744073709551613");
    assert!(project(&doc.to_string(), None).is_none());
    doc["capture"]["incomplete"] = json!(true);
    let report = project(&doc.to_string(), None).unwrap();
    assert!(report.incomplete && report.final_accounted);
    assert_eq!(report.kernel.matched, u64::MAX);
    for bad in [json!("18446744073709551614"), json!("02"), json!(2)] {
        doc["capture"]["kernel"]["ring_dropped"] = bad;
        assert!(project(&doc.to_string(), None).is_none());
    }
}

#[test]
fn partial_running_malformed_and_disjoint_sources_remain_distinct() {
    let folder = std::env::temp_dir().join(format!("saved-observations-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("private-input.json");
    let mut inputs = args();
    inputs[3] = path.to_str().unwrap().into();
    let check = |doc: &Value, status, assessment| {
        std::fs::write(&path, doc.to_string()).unwrap();
        let result = compare(&inputs).unwrap();
        assert_eq!(result.assessment, assessment);
        assert_eq!(result.left.status, Status::Accounted);
        assert_eq!(result.right.status, status);
        assert!(
            !serde_json::to_string(&result)
                .unwrap()
                .contains("private-input")
        );
    };
    let mut doc = sample();
    check(&doc["capture"], Status::Accounted, Assessment::UnknownSpan);
    doc["facts"] = json!([{"ts_ms": 42}]);
    check(&doc, Status::Accounted, Assessment::SeparateSpans);
    doc["capture"]["kernel"]["matched"] = json!("3");
    check(&doc, Status::Invalid, Assessment::Gaps);
    doc["capture"]["kernel"]["ring_dropped"] = json!("1");
    doc["capture"]["incomplete"] = json!(true);
    check(&doc, Status::Incomplete, Assessment::Gaps);
    doc["capture"]["state"] = json!("failed");
    check(&doc, Status::Failed, Assessment::Gaps);
    doc["facts"] = json!([{"ts_ms": 42}, {"ts_ms": 43}, {"ts_ms": 44}]);
    check(&doc, Status::Invalid, Assessment::Gaps);
    doc["capture"]["final_accounted"] = json!(false);
    check(&doc, Status::Failed, Assessment::Gaps);
    doc["capture"]["state"] = json!("running");
    check(&doc, Status::Invalid, Assessment::Gaps);
    let mut running = sample();
    running["capture"]["state"] = json!("running");
    running["capture"]["final_accounted"] = json!(false);
    check(&running, Status::Unconfirmed, Assessment::Gaps);
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(FILE_LIMIT + 1).unwrap();
    drop(file);
    assert_eq!(compare(&inputs).unwrap().right.status, Status::Unreadable);
    std::fs::remove_dir_all(folder).unwrap();
}
