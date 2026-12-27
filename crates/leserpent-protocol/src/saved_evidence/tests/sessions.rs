use super::{A, B, Value, json};
use crate::saved_evidence::{
    Assessment, Status, compare,
    session::{SessionComparison, SessionStatus},
};

pub(super) fn input() -> Value {
    let select = |id: &str, index: u8, text: &str| {
        let observation = super::super::project(text, None).unwrap();
        json!({
            "runtime_id":id,
            "expected_revision":index,
            "response":{
                "cursor":{"authority":format!("daemon-{:032x}", 3),
                    "runtime_id":id,"revision":index,"read_id":format!("{index:032x}")},
                "publication":{"generation":"a".repeat(32),"observation":observation}
            }
        })
    };
    json!({"left":select("a",1,A),"right":select("b",2,B),"same_session":true})
}

pub(super) fn evaluate(value: Value) -> super::super::Comparison {
    serde_json::from_value::<SessionComparison>(value)
        .unwrap()
        .compare()
        .unwrap()
}

#[test]
fn observed_projection_and_cutoff_use_the_saved_reader_without_transferring_raw_inputs() {
    let mut observed = input();
    let mut args = super::args();
    for since in [None, Some(1797163200136u64)] {
        observed["since_ms"] = json!(since);
        if let Some(ms) = since {
            args.extend(["--since-ms".into(), ms.to_string()]);
        }
        let live = evaluate(observed.clone());
        let offline = compare(&args).unwrap();
        assert_eq!(live.assessment, offline.assessment);
        assert_eq!(live.left.capture, offline.left.capture);
        assert_eq!(live.right.capture, offline.right.capture);
        assert!(
            serde_json::to_value(offline).unwrap()["left"]
                .get("session")
                .is_none()
        );
        let report = serde_json::to_string(&live).unwrap();
        for excluded in ["read_id", "export_sha256", "/sys/fs/", "ts_ms"] {
            assert!(!report.contains(excluded));
        }
    }
}

#[test]
fn malformed_projection_or_unrequested_pairing_cannot_upgrade_a_gap() {
    let base = input();
    let expected = evaluate(base.clone());
    for (path, value) in [
        ("/cursor/revision", json!(1)),
        ("/cursor/runtime_id", json!("other")),
        ("/cursor/read_id", json!("short")),
        ("/publication", Value::Null),
        ("/publication/generation", json!("A".repeat(32))),
        ("/publication/observation/run_id", json!("invalid/label")),
        ("/publication/observation/kernel/matched", json!("3")),
        ("/publication/observation/received", json!("02")),
        (
            "/publication/observation/scope_sha256",
            json!("not-a-digest"),
        ),
        ("/publication/observation/facts/count", json!(3)),
        ("/publication/observation/facts/last_ms", json!(1)),
        ("/publication/observation/facts/first_ms", Value::Null),
        ("/publication/observation/before_cutoff", json!(false)),
    ] {
        let mut changed = base.clone();
        *changed["right"]["response"].pointer_mut(path).unwrap() = value;
        let result = evaluate(changed);
        assert_eq!(result.assessment, Assessment::Gaps, "{path}");
        assert_eq!(result.left.capture, expected.left.capture);
        assert_eq!(result.right.status, Status::Invalid);
        assert!(result.right.binding.is_none() && result.right.capture.is_none());
    }
    let mut crossed = base;
    crossed["right"]["response"]["cursor"]["authority"] = json!(format!("daemon-{:032x}", 7));
    let gap = evaluate(crossed.clone());
    assert_eq!(gap.right.session, Some(SessionStatus::SessionChanged));
    assert!(gap.right.capture.is_none());
    assert_eq!(gap.assessment, Assessment::Gaps);
    crossed["same_session"] = json!(false);
    assert_eq!(evaluate(crossed).assessment, Assessment::OverlappingFacts);
}

#[test]
fn a_real_observation_can_still_be_incomplete_or_running() {
    for (state, finalized, incomplete, status) in [
        ("running", false, false, Status::Unconfirmed),
        ("stopped", true, true, Status::Incomplete),
        ("failed", false, true, Status::Failed),
    ] {
        let mut comparison = input();
        let side = &mut comparison["left"]["response"]["publication"]["observation"];
        side["state"] = json!(state);
        side["final_accounted"] = json!(finalized);
        side["incomplete"] = json!(incomplete);
        let result = evaluate(comparison);
        assert_eq!(result.left.status, status);
        assert_eq!(result.left.session, Some(SessionStatus::Observed));
        assert_eq!(result.assessment, Assessment::Gaps);
    }
}
