use super::{Value, json, run, timeline};

const ID: &str = "11223344556677889900aabbccddeeff";
const VISIT: &str = "abcdef9876543210abcdef9876543210";
const SPANS: &str = r#"fn main() = bind(row: gui.find(name: "timeline.recorded"), body: gui.observe(target: row, field: "value"))"#;

fn card(view: &Value) -> Value {
    json!({"schema_version":1,"request_id":ID,"value":view.to_string()})
}

fn plan(view: &Value, source: &str) -> Value {
    let mut v = card(view);
    v["proposal"] = json!({"request_id":ID,"source":source}).to_string().into();
    v
}

fn execute(mut check: Value, target: &str) -> Option<Value> {
    check["target"] = target.into();
    check["visit_id"] = VISIT.into();
    run("harness-execute-v1", &check)
}

pub(super) fn check_recorded_rows(view: &Value) {
    let mut expected = Vec::new();
    if let Some(ms) = view["overlap_ms"]
        .as_u64()
        .or_else(|| view["separation_ms"].as_u64())
    {
        let reported = view["reported"].as_str().unwrap();
        expected.push(("timeline.recorded", format!("{reported}:{ms}")));
    }
    if !view["clock_b_minus_a_ms"].is_null() {
        expected.push(("timeline.clock", String::new()));
    }
    for (field, target) in [
        ("left_gap", "timeline.gap_a"),
        ("right_gap", "timeline.gap_b"),
    ] {
        if let Some(gap) = view[field].as_str() {
            expected.push((target, gap.to_owned()));
        }
    }
    let offered = run("harness-card-v1", &card(view)).unwrap();
    assert!(!expected.is_empty());
    assert_eq!(
        offered["controls"],
        json!(expected.iter().map(|pair| pair.0).collect::<Vec<_>>())
    );
    for (target, value) in expected {
        let source = SPANS.replace("timeline.recorded", target);
        let proposal = plan(view, &source);
        let preflight = run("harness-preflight-v1", &proposal).unwrap();
        assert_eq!(preflight["status"], "ready");
        assert_eq!(preflight["target"], target);
        let receipt = execute(proposal, target).unwrap();
        assert_eq!(receipt["source"], source);
        assert_eq!(receipt["target"], target);
        if target == "timeline.clock" {
            assert_eq!(
                serde_json::from_str::<Value>(receipt["readback"].as_str().unwrap()).unwrap(),
                view["clock_b_minus_a_ms"]
            );
        } else {
            assert_eq!(receipt["readback"], value);
        }
    }
}

#[test]
fn recorded_openai_program_reads_the_row_not_a_sample_answer() {
    // Fresh correlation IDs for this offline replay, never the original provider envelope.
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../project/status/evidence/leserpent_timeline_planner_20261227.json"
    ))
    .unwrap();
    let mut view = sample["cli_replay_timeline"].clone();
    let mut offered = run("harness-card-v1", &card(&view)).unwrap();
    let expected = &sample["observed"];
    assert_eq!(
        offered.as_object_mut().unwrap().remove("request_id"),
        Some(json!(ID))
    );
    assert_eq!(offered, sample["reviewed_card_without_request_id"]);
    assert_eq!(view["overlap_ms"], expected["overlap_ms"]);
    assert_eq!(view["aligned"], expected["clock"]);
    assert_eq!(view["causality"], expected["causality"]);
    let source = sample["preview"]["source"].as_str().unwrap();
    let target = sample["preview"]["target"].as_str().unwrap();
    for ms in [19, 0, 703] {
        view["overlap_ms"] = json!(ms);
        let request = plan(&view, source);
        let check = run("harness-preflight-v1", &request).unwrap();
        assert_eq!(check["status"], "ready");
        assert_eq!(check["source"], source);
        assert_eq!(check["target"], target);
        let receipt = execute(request, target).unwrap();
        assert_eq!(receipt["source"], source);
        assert_eq!(receipt["readback"], format!("overlap:{ms}"));
        assert_eq!(receipt["observations"], 1);
        assert_eq!(receipt["effects"], 2);
    }
}

#[test]
fn discovery_has_no_answer_and_compilation_does_not_observe() {
    let mut view = timeline();
    let catalog = run("harness-card-v1", &card(&view)).unwrap();
    assert_eq!(
        catalog,
        json!({"schema_version":1,"card":"timeline","request_id":ID,
        "controls":["timeline.recorded","timeline.clock"],"grant":"gui.read","field":"value",
        "effects":2,"observations":1,"source_bytes":768,"retries":0})
    );
    view["separation_ms"] = json!(7191);
    assert_eq!(run("harness-card-v1", &card(&view)).unwrap(), catalog);
    let mut budgets = Vec::new();
    for source in [
        SPANS,
        &SPANS
            .replace("gui.observe", "bind(observed: gui.observe")
            .replace("))", "), body: observed))"),
    ] {
        let request = plan(&view, source);
        let preview = run("harness-preflight-v1", &request).unwrap();
        assert_eq!(
            preview,
            json!({"schema_version":1,"request_id":ID,"status":"ready",
            "target":"timeline.recorded","source":source})
        );
        assert!(run("harness-execute-v1", &request).is_none());
        let receipt = execute(request, "timeline.recorded").unwrap();
        assert_eq!(receipt["readback"], "a_before_b:7191");
        assert_eq!(receipt["source"], source);
        assert_eq!(receipt["request_id"], ID);
        assert_eq!(receipt["visit_id"], VISIT);
        assert_eq!(receipt["effects"], 2);
        assert_eq!(receipt["observations"], 1);
        budgets.push(receipt["fuel_remaining"].clone());
    }
    assert_ne!(
        budgets[0], budgets[1],
        "a fixed substitute is not the proposal"
    );
}

#[test]
fn rows_are_offered_and_read_only_while_present() {
    let mut view = timeline();
    let clock = SPANS.replace("timeline.recorded", "timeline.clock");
    let request = plan(&view, &clock);
    let receipt = execute(request.clone(), "timeline.clock").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(receipt["readback"].as_str().unwrap()).unwrap(),
        view["clock_b_minus_a_ms"]
    );
    assert!(execute(request.clone(), "timeline.recorded").is_none());
    view["clock_b_minus_a_ms"] = Value::Null;
    view["aligned"] = "unknown_clock".into();
    let denied = plan(&view, &clock);
    assert_eq!(
        run("harness-preflight-v1", &denied).unwrap()["status"],
        "unavailable"
    );
    assert!(execute(denied, "timeline.clock").is_none());
    view["left_gap"] = "incomplete".into();
    view["right_gap"] = "before_cutoff".into();
    view["aligned"] = "unavailable".into();
    assert_eq!(
        run("harness-card-v1", &card(&view)).unwrap()["controls"],
        json!(["timeline.recorded", "timeline.gap_a", "timeline.gap_b"])
    );
    for (target, value) in [
        ("timeline.gap_a", "incomplete"),
        ("timeline.gap_b", "before_cutoff"),
    ] {
        let request = plan(&view, &SPANS.replace("timeline.recorded", target));
        assert_eq!(execute(request, target).unwrap()["readback"], value);
    }
    let mut replay = request;
    replay["visit_id"] = ID.into();
    replay["target"] = "timeline.clock".into();
    assert!(run("harness-execute-v1", &replay).is_none());
}

#[test]
fn neither_entry_permits_declines_writes_fixed_answers_or_extra_reads() {
    let view = timeline();
    let read = r#"gui.observe(target: row, field: "value")"#;
    for source in [
        "".into(),
        "fn main() = true".into(),
        SPANS.replace("gui.observe", "gui.click"),
        SPANS.replace("target: row", "target: 0"),
        SPANS.replace("value", "enabled"),
        SPANS.replace("timeline.recorded", "timeline.gap_b"),
        SPANS.replace(read, r#""fixed""#),
        SPANS.replace(read, &format!(r#"bind(x: {read}, body: "guess")"#)),
        SPANS.replace(read, &format!("bind(x: {read}, body: {read})")),
        SPANS.replace(
            read,
            &format!("choose(condition: true, yes: {read}, no: gui.click(target: row))"),
        ),
        format!("fn extra() = true\n{SPANS}"),
        format!("{SPANS}\n# hidden"),
        format!("{SPANS}{}", " ".repeat(769)),
        format!("```lese\n{SPANS}\n```"),
    ] {
        let request = plan(&view, &source);
        let result = run("harness-preflight-v1", &request).unwrap();
        assert_ne!(result["status"], "ready", "{source}");
        if source.is_empty() {
            assert_eq!(result["status"], "abstained");
        }
        assert!(result["source"].is_null() && result["target"].is_null());
        assert!(execute(request, "timeline.recorded").is_none(), "{source}");
    }
}

#[test]
fn model_messages_are_named_strictly_bound_and_not_credentials_or_receipts() {
    for raw in [
        json!({"request_id":VISIT,"source":SPANS}).to_string(),
        json!({"request_id":ID,"source":SPANS,"effects":2}).to_string(),
        json!({"request_id":ID,"source":SPANS,"readback":"forged"}).to_string(),
        json!([ID, SPANS]).to_string(),
        json!({"request_id":ID,"source":SPANS})
            .to_string()
            .replacen('{', r#"{"source":"ignored","#, 1),
    ] {
        let mut input = card(&timeline());
        input["proposal"] = raw.into();
        let response = run("harness-preflight-v1", &input).unwrap();
        assert!(matches!(
            response["status"].as_str(),
            Some("stale" | "invalid")
        ));
        assert!(execute(input, "timeline.recorded").is_none());
    }
    let mut context = card(&timeline());
    context["model"] = "untrusted".into();
    assert!(run("harness-card-v1", &context).is_none());
}
