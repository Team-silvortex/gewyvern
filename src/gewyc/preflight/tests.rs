use super::*;
use crate::gewyc::render_catalog;

mod generate;
mod repair;

const EXAMPLE: &str = include_str!("../../../docs/examples/coap-get.preflight.json");
const OFFSETS: &str = "udp_packet_meta_fragment.sample_payload_offsets";

fn coap() -> Value {
    serde_json::from_str(EXAMPLE).unwrap()
}

fn generated(draft: &Value) -> String {
    render_generated_source(&draft.to_string(), None, RenderFormat::Text)
        .unwrap_or_else(|err| panic!("generation failed: {err}; draft: {draft}"))
}

fn check(draft: &Value) -> Value {
    let raw = render_preflight(&draft.to_string(), RenderFormat::Json).unwrap();
    let doc: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(doc["surface_id"], "gewyc.preflight");
    assert_eq!(doc["schema_hint"]["schema_version"], 1);
    let result = &doc["payload"];
    let issues = result["findings"].as_array().unwrap();
    assert_eq!(result["finding_count"], issues.len());
    assert_eq!(result["valid"], issues.is_empty());
    for issue in issues {
        assert!(issue["path"].as_str().unwrap().starts_with('/'));
        assert!(!issue["suggestion"].as_str().unwrap().is_empty());
    }
    result.clone()
}

fn issue<'a>(result: &'a Value, code: &str) -> &'a Value {
    result["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == code)
        .unwrap_or_else(|| panic!("expected {code}: {result}"))
}

#[test]
fn repairs_are_actionable_and_omitting_key_is_not_an_empty_key() {
    let mut draft = coap();
    let valid = check(&draft);
    assert_eq!(valid["valid"], true, "{valid}");
    draft["steps"][1]["args"] = json!(["coap_message_id", "not_a_field"]);
    draft["parameters"][OFFSETS] = json!("0..64");
    draft["observations"].as_array_mut().unwrap().pop();
    let result = check(&draft);
    let key = issue(&result, "transaction_key");
    assert_eq!(key["path"], "/steps/1");
    assert_eq!(
        key["details"]["missing"],
        json!(["coap_token", "local_port"])
    );
    assert_eq!(key["details"]["unsupported"], json!(["not_a_field"]));
    draft["steps"][1]["args"] = key["details"]["required"].clone();
    draft["parameters"][OFFSETS] =
        issue(&result, "missing_samples")["details"]["suggested_offsets"].clone();
    let missing = &issue(&result, "transaction_phases")["details"]["missing_predicates"];
    draft["observations"].as_array_mut().unwrap().push(json!({
        "pred": missing[0], "mod":"client","phase":"receive","stage":"datagram_observed"
    }));
    assert_eq!(check(&draft), valid);
    draft["steps"].as_array_mut().unwrap().remove(1);
    assert_eq!(check(&draft), valid);
    draft["steps"][1] = json!({"step":"key"});
    assert_eq!(issue(&check(&draft), "step_constraint")["path"], "/steps/1");
}

#[test]
fn catalog_transactions_preflight_with_their_own_keys_and_sampling() {
    let doc: Value = serde_json::from_str(
        &render_catalog(Some("transactions"), None, RenderFormat::Json).unwrap(),
    )
    .unwrap();
    let operations = doc["payload"]["sections"]["transactions"]
        .as_object()
        .unwrap();
    assert_eq!(operations.len(), 17);
    for (name, spec) in operations {
        let mut draft = coap();
        draft["operation"] = json!(name);
        draft["parameters"][OFFSETS] = json!(format!("0..{}", spec["sample_prefix_bytes"]));
        draft["steps"][0]["args"][0] = spec["retry"][0].clone();
        draft["steps"][1]["args"] = spec["key"]["required"].clone();
        for (i, direction) in ["local_to_remote", "remote_to_local"].iter().enumerate() {
            draft["observations"][i]["pred"] =
                json!(format!("udp_message_observed:{direction}:{name}"));
        }
        if spec["timing"] == false {
            issue(&check(&draft), "unsupported_timing");
            draft["steps"].as_array_mut().unwrap().pop();
        }
        let result = check(&draft);
        assert_eq!(result["valid"], true, "{name}: {result}");
        assert!(generated(&draft).contains(&format!("|> operation :{name}\n")));
        draft["observations"][0]["dedupe"] = json!(true);
        assert_eq!(
            issue(&check(&draft), "transaction_dedupe")["path"],
            "/observations/0/dedupe"
        );
    }
}

#[test]
fn evidence_respects_original_indices_params_and_transitive_dependencies() {
    let mut draft = json!({
        "observations":[{"pred":"bad"}, {"pred":"process_bound"}, {"pred":"packet_observed:tcp"}],
        "fragments":["tcp_packet_meta_fragment"],
        "parameters":{"tcp_packet_meta_fragment.sample_payload_offsets":"0..513",
            "sock_lineage_fragment.capture_comm":42, "bad/foo~bar":true}
    });
    let result = check(&draft);
    assert_eq!(
        issue(&result, "invalid_predicate")["path"],
        "/observations/0/pred"
    );
    assert_eq!(
        issue(&result, "unknown_parameter")["path"],
        "/parameters/bad~1foo~0bar"
    );
    issue(&result, "parameter_type");
    issue(&result, "parameter_fragment");
    issue(&result, "invalid_offsets");
    let facts = result["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == "missing_fact")
        .collect::<Vec<_>>();
    assert_eq!(facts.len(), 2);
    assert_eq!(
        facts[0]["details"]["producers"],
        json!(["tcp_state_fragment"])
    );
    assert_eq!(facts[1]["path"], "/observations/1");
    draft["observations"].as_array_mut().unwrap().remove(0);
    draft["parameters"] = json!({});
    for f in facts {
        draft["fragments"]
            .as_array_mut()
            .unwrap()
            .push(f["details"]["producers"][0].clone());
    }
    assert_eq!(check(&draft)["valid"], true);
    draft["fragments"]
        .as_array_mut()
        .unwrap()
        .push(json!("udp_packet_meta_fragment"));
    issue(&check(&draft), "fragment_conflict");
}

#[test]
fn ordered_and_branched_paths_share_the_real_completion_checks() {
    let mut draft = coap();
    draft["steps"] = json!([{"step":"sequence","args":["socket","send","receive"]}]);
    assert_eq!(check(&draft)["valid"], true);
    assert!(generated(&draft).contains("|> sequence :socket, :send, :receive"));
    draft["observations"][1]["phase"] = json!("other");
    let problem = check(&draft);
    assert_eq!(
        issue(&problem, "completion_constraint")["details"]["missing_phases"],
        json!(["receive"])
    );
    draft["observations"][1]["phase"] = json!("receive");
    draft["steps"] = json!([
        {"step":"branch","args":["socket"]},
        {"step":"when","args":["ok","send","receive"]},
        {"step":"repeat","args":["send"],"options":{"min":1,"max":2}}
    ]);
    let branch = check(&draft);
    assert_eq!(branch["valid"], true, "{branch}");
    assert!(
        generated(&draft)
            .contains("|> when :ok, :send, :receive\n  |> repeat :send, max: 2, min: 1")
    );
    draft["observations"][0]["dedupe"] = json!(true);
    issue(&check(&draft), "completion_constraint");
    draft["steps"][2]["options"]["max"] = json!(0);
    assert_eq!(issue(&check(&draft), "step_constraint")["path"], "/steps/2");
}

#[test]
fn chain_assertions_require_timed_follow_and_bounded_budgets() {
    let mut draft: Value =
        serde_json::from_str(&EXAMPLE.replace("coap_get", "radius_access")).unwrap();
    draft["parameters"][OFFSETS] = json!("0..512");
    draft["steps"] = json!([
        {"step":"transaction","args":["ambiguous"]},
        {"step":"timing","options":{"timeout_ms":100}},
        {"step":"reply","args":["access_request","access_accept","complete"]},
        {"step":"reply","args":["access_request","access_reject","consume"]},
        {"step":"reply","args":["access_request","access_challenge","consume"]},
        {"step":"follow","args":["access_request","access_challenge","access_request","radius_state"]},
        {"step":"assert","args":["latency"],"options":{"total_ms":101}}
    ]);
    let result = check(&draft);
    assert_eq!(result["valid"], true, "{result}");
    assert!(generated(&draft).contains("|> assert :latency, total_ms: 101"));
    draft["window_ms"] = json!(100);
    issue(&check(&draft), "chain_window");
    draft["window_ms"] = json!(99);
    issue(&check(&draft), "timeout_window");
    draft["steps"].as_array_mut().unwrap().remove(5);
    assert_eq!(issue(&check(&draft), "step_constraint")["path"], "/steps/5");
}

#[test]
fn draft_is_bounded_and_never_interprets_source_or_includes() {
    issue(&check(&json!({})), "missing_observation");
    for input in [
        "",
        "[]",
        r#"{"parameters":{"x":1,"x":2}}"#,
        r#"{"steps":[{"step":"timing","options":{"timeout_ms":10,"timeout_ms":20}}]}"#,
        r#"{"observations":[{"predicate":"typo"}]}"#,
        r#"{"include":"other.gewy"}"#,
    ] {
        assert!(render_preflight(input, RenderFormat::Json).is_err());
    }
    assert!(render_preflight(&" ".repeat(MAX_PREFLIGHT_BYTES + 1), RenderFormat::Json).is_err());
    let mut draft = coap();
    draft["steps"][0] = json!({"step":"include","args":["something"]});
    draft["steps"][1] = json!({"step":"key","args":["field\n|> use :foo"]});
    draft["observations"][0]["pred"] = json!(format!(
        "{}process_bound{}",
        "all(".repeat(13),
        ")".repeat(13)
    ));
    let result = check(&draft);
    issue(&result, "predicate_limit");
    assert_eq!(
        result["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["code"] == "invalid_step")
            .count(),
        2
    );
}
