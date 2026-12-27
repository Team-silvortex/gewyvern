use super::{Value, json, run};

#[path = "harness/planner.rs"]
mod planner;

fn timeline() -> Value {
    json!({
        "reported":"a_before_b", "overlap_ms":null, "separation_ms":5249,
        "left_gap":null, "right_gap":null,
        "clock_b_minus_a_ms":{"min":7537,"max":8572,"direction":"b_ahead","read_elapsed_ms":530},
        "aligned":"overlap", "causality":"not_established"
    })
}

fn input() -> Value {
    json!({
        "schema_version":1, "card":"timeline", "visit_id":"0123456789abcdef0123456789abcdef",
        "proposal":{"action":"observe","target":"timeline"}, "value":timeline().to_string()
    })
}

#[test]
fn a_review_is_a_named_readback_not_a_boolean_rule() {
    let catalog = run("--harness-catalog", &Value::Null).unwrap();
    let mut request = input();
    assert_eq!(catalog["cards"][0]["proposal"], request["proposal"]);
    assert_eq!(catalog["cards"][0]["card"], request["card"]);
    assert_eq!(catalog["limits"]["effects"], 2);
    assert_eq!(
        catalog["planner"],
        json!({
            "card":"harness-card-v1", "preflight":"harness-preflight-v1",
            "execute":"harness-execute-v1", "source_bytes":768, "approval_required":true
        })
    );
    for view in [
        timeline(),
        json!({"reported":"unavailable","overlap_ms":null,"separation_ms":null,
            "left_gap":null,"right_gap":"no_capture","clock_b_minus_a_ms":null,
            "aligned":"unavailable","causality":"not_established"}),
    ] {
        request["value"] = view.to_string().into();
        let reply = run("harness-v1", &request).unwrap();
        assert_eq!(reply["readback"], request["value"]);
        assert_eq!(reply["visit_id"], request["visit_id"]);
        assert_eq!(reply["card"], request["card"]);
        assert_eq!(reply["action"], "observe");
        assert_eq!(reply["schema_version"], 1);
        assert_eq!(reply["observations"], 1);
        assert_eq!(reply["effects"], 2);
        assert!(reply["fuel_remaining"].as_u64().unwrap() < 10_000);
        assert_eq!(reply.as_object().unwrap().len(), 8);
    }
}

#[test]
fn plans_cannot_supply_code_change_card_or_grant_themselves_another_read() {
    for (field, bad) in [
        ("schema_version", json!(2)),
        ("visit_id", json!("other")),
        ("card", json!("other")),
        ("proposal", json!({"action":"observe","target":"refresh"})),
        ("proposal", json!({"action":"click","target":"timeline"})),
        (
            "proposal",
            json!({"action":"observe","target":"timeline","effects":3}),
        ),
        ("proposal", json!(["observe", "timeline"])),
        ("source", json!("fn main() = true")),
        ("path", json!("runtime")),
        ("value", json!("x".repeat(1025))),
        ("value", json!("{}")),
    ] {
        let mut bad_request = input();
        bad_request[field] = bad;
        assert!(
            run("harness-v1", &bad_request).is_none(),
            "{field}: {bad_request}"
        );
    }
    for (key, bad) in [
        ("causality", "established"),
        ("runtime", "not an anonymous measurement"),
        ("reported", "unknown_clock"),
        ("aligned", "unsupported"),
    ] {
        let mut view = timeline();
        view[key] = json!(bad);
        let mut bad_request = input();
        bad_request["value"] = view.to_string().into();
        assert!(run("harness-v1", &bad_request).is_none(), "{key}");
    }
}

#[test]
fn gaps_may_withhold_alignment_but_cannot_invent_missing_spans() {
    let mut request = input();
    let mut view = timeline();
    view["aligned"] = json!("unavailable");
    view["clock_b_minus_a_ms"] = Value::Null;
    for gap in ["incomplete", "before_cutoff", "failed"] {
        view["right_gap"] = json!(gap);
        request["value"] = view.to_string().into();
        assert!(run("harness-v1", &request).is_some(), "{gap}");
    }
    for gap in ["no_capture", "empty_window", "status_only"] {
        view["right_gap"] = json!(gap);
        request["value"] = view.to_string().into();
        assert!(run("harness-v1", &request).is_none(), "{gap}");
    }
}

#[test]
fn duplicate_proposal_fields_cannot_be_hidden_by_object_normalization() {
    for (k, duplicate) in [
        ("action", "click"),
        ("target", "other"),
        ("card", "other"),
        ("visit_id", "old"),
        ("value", "another"),
    ] {
        let needle = format!(r#""{k}":"#);
        let wire = input()
            .to_string()
            .replace(&needle, &format!(r#"{needle}"{duplicate}",{needle}"#));
        assert!(super::submit("harness-v1", Some(&wire)).is_none(), "{k}");
    }
}

#[test]
fn each_recorded_client_view_round_trips_without_inventing_a_clock() {
    let records: Value = serde_json::from_str(include_str!(
        "../../../../project/status/evidence/leserpent_collector_timeline_20261227.json"
    ))
    .unwrap();
    let mut counts = [0, 0];
    for group in [
        &records,
        &records["render_probe"],
        &records["harness_probe"],
    ] {
        for trial in group["trials"].as_array().unwrap() {
            for case in trial["cases"].as_array().unwrap() {
                for client in ["cli", "hub"] {
                    let mut view = json!({"causality": records["method"]["causality"]});
                    for field in [
                        "reported",
                        "overlap_ms",
                        "separation_ms",
                        "left_gap",
                        "right_gap",
                        "aligned",
                    ] {
                        view[field] = case[field].clone();
                    }
                    let read = &case[client];
                    view["clock_b_minus_a_ms"] = if read.is_null() {
                        Value::Null
                    } else {
                        json!({"min":read["band"][0], "max":read["band"][1],
                            "direction":read["direction"], "read_elapsed_ms":read["elapsed_ms"]})
                    };
                    counts[usize::from(!read.is_null())] += 1;
                    let mut visit = input();
                    visit["visit_id"] = format!("{:032x}", counts.iter().sum::<usize>()).into();
                    visit["value"] = view.to_string().into();
                    let receipt = run("harness-v1", &visit)
                        .unwrap_or_else(|| panic!("{} {client}", case["case"]));
                    assert_eq!(receipt["visit_id"], visit["visit_id"]);
                    assert_eq!(receipt["readback"], visit["value"]);
                    planner::check_recorded_rows(&view);
                    if let Some(recorded) = case.get("receipt") {
                        for field in ["card", "action", "effects", "observations"] {
                            assert_eq!(receipt[field], recorded[field], "{client} {field}");
                        }
                    }
                }
            }
        }
    }
    assert_eq!(counts, [98, 56]);
}
