use super::*;

// Replay only the operations emitted by preflight, independently of the
// compiler's working copy. A failed guard rejects the whole patch.
fn replay(original: &Value, patch: &Value) -> Option<Value> {
    let mut document = original.clone();
    let (guard, edits) = patch.as_array()?.split_first()?;
    if guard != &json!({"op":"test","path":"","value":original}) {
        return None;
    }
    for edit in edits {
        let path = edit["path"].as_str()?;
        let value = edit.get("value")?.clone();
        match edit["op"].as_str()? {
            "replace" => *document.pointer_mut(path)? = value,
            "add" => {
                let (parent, key) = path.rsplit_once('/')?;
                let container = document.pointer_mut(parent)?;
                if key == "-" {
                    container.as_array_mut()?.push(value);
                } else {
                    let field = key.replace("~1", "/").replace("~0", "~");
                    assert!(container.as_object_mut()?.insert(field, value).is_none());
                }
            }
            _ => return None,
        }
    }
    Some(document)
}

fn proposal(draft: &Value) -> Value {
    let output = render_preflight_with_patch(&draft.to_string()).unwrap();
    let mut doc: Value = serde_json::from_str(&output).unwrap();
    let mut payload = doc["payload"].take();
    let repair = payload.as_object_mut().unwrap().remove("repair").unwrap();
    assert_eq!(
        payload,
        check(draft),
        "findings must still describe the original"
    );
    repair
}

#[test]
fn reviewed_sample_repair_recovers_the_catalog_plan_without_changing_the_draft() {
    let catalog: Value = serde_json::from_str(
        &render_catalog(Some("transactions"), Some("coap_get"), RenderFormat::Json).unwrap(),
    )
    .unwrap();
    let spec = &catalog["payload"]["sections"]["transactions"]["coap_get"];
    let reference = coap();
    let mut draft = reference.clone();
    draft["parameters"][OFFSETS] = json!("0..64");

    let repair = proposal(&draft);
    assert_eq!(repair["status"], "complete");
    let reviewed = replay(&draft, &repair["patch"]).unwrap();
    assert_eq!(
        reviewed["parameters"][OFFSETS],
        format!("0..{}", spec["sample_prefix_bytes"])
    );
    let report = check(&reviewed);
    assert_eq!(report["valid"], true);
    assert_eq!(report["effective_key"], spec["key"]["required"]);
    assert_eq!(generated(&reviewed), generated(&reference));

    assert_eq!(draft["parameters"][OFFSETS], "0..64");
    let error = render_generated_source(&draft.to_string(), None, RenderFormat::Text).unwrap_err();
    assert!(error.contains("missing_samples"), "{error}");
}

#[test]
fn guarded_patch_keeps_optional_keys_and_rejects_stale_or_replayed_edits() {
    let mut draft = coap();
    draft["steps"][1]["args"] = json!(["remote_port", "invalid", "local_port"]);
    draft["parameters"][OFFSETS] = json!("0..64");
    draft["observations"][0]["dedupe"] = json!(true);
    let result = proposal(&draft);
    assert_eq!(result["status"], "complete");
    assert_eq!(result["remaining"], json!([]));
    let patch = &result["patch"];
    let repaired = replay(&draft, patch).unwrap();
    assert_eq!(
        repaired["steps"][1]["args"],
        json!(["remote_port", "local_port", "coap_message_id", "coap_token"])
    );
    assert_eq!(repaired["observations"][0]["dedupe"], false);
    assert_eq!(repaired["parameters"][OFFSETS], "0..128");
    assert_eq!(check(&repaired)["valid"], true);
    assert_eq!(
        proposal(&repaired),
        json!({"status":"not_needed","patch":[],"remaining":[]})
    );
    assert!(replay(&repaired, patch).is_none());
    draft["window_ms"] = json!(500);
    assert!(replay(&draft, patch).is_none());
}

#[test]
fn partial_patch_never_invents_a_phase_or_relaxes_a_deadline() {
    let mut draft = coap();
    draft["observations"].as_array_mut().unwrap().pop();
    draft["window_ms"] = json!(20);
    draft.as_object_mut().unwrap().remove("parameters");
    let before = check(&draft);
    let result = proposal(&draft);
    assert_eq!(result["status"], "partial");
    let repaired = replay(&draft, &result["patch"]).unwrap();
    assert_eq!(repaired["parameters"][OFFSETS], "0..128");
    assert_eq!(repaired["window_ms"], 20);
    assert_eq!(repaired["observations"], draft["observations"]);
    let remaining = result["remaining"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| &before["findings"][n.as_u64().unwrap() as usize])
        .collect::<Vec<_>>();
    assert_eq!(check(&repaired)["findings"], json!(remaining));
    assert_eq!(remaining.len(), 2);
    assert_eq!(proposal(&repaired)["status"], "manual");
    assert!(render_generated_source(&repaired.to_string(), None, RenderFormat::Json).is_err());
}

#[test]
fn unique_dependencies_are_added_once_and_ambiguous_ones_are_not_chosen() {
    let draft = json!({"observations":[{"pred":"process_bound"},{"pred":"process_bound"},{"pred":"route_resolved"}]});
    let result = proposal(&draft);
    let fixed = replay(&draft, &result["patch"]).unwrap();
    assert_eq!(
        fixed["fragments"],
        json!(["sock_lineage_fragment", "route_meta_fragment"])
    );
    assert_eq!(check(&fixed)["valid"], true);
    let ambiguous = json!({"observations":[{"pred":"packet_observed:tcp"}]});
    assert_eq!(
        proposal(&ambiguous),
        json!({"status":"manual","patch":[],"remaining":[0]})
    );
    let tcp = json!({"fragments":["tcp_packet_meta_fragment"],"observations":[{"pred":"packet_observed:tcp"}]});
    let fixed = replay(&tcp, &proposal(&tcp)["patch"]).unwrap();
    assert_eq!(
        fixed["fragments"],
        json!(["tcp_packet_meta_fragment", "tcp_state_fragment"])
    );
}

#[test]
fn preserve_sparse_samples_and_do_not_replace_invalid_user_values() {
    let mut draft = json!({
        "fragments":["udp_packet_meta_fragment"],
        "parameters":{(OFFSETS):900,"udp_packet_meta_fragment.min_len":42},
        "observations":[{"pred":"datagram_observed:udp:byte_at:400:255:1"}]
    });
    let fixed = replay(&draft, &proposal(&draft)["patch"]).unwrap();
    assert_eq!(fixed["parameters"][OFFSETS], "0,1,4,5,9,10,13,400,900");
    assert_eq!(fixed["parameters"]["udp_packet_meta_fragment.min_len"], 42);
    assert_eq!(check(&fixed)["valid"], true);
    draft["parameters"].as_object_mut().unwrap().remove(OFFSETS);
    let fixed = replay(&draft, &proposal(&draft)["patch"]).unwrap();
    assert_eq!(fixed["parameters"][OFFSETS], "0,1,4,5,9,10,13,400");
    draft["parameters"][OFFSETS] = json!("0..513");
    assert_eq!(proposal(&draft)["patch"], json!([]));
    draft["parameters"][OFFSETS] = json!(false);
    assert_eq!(proposal(&draft)["patch"], json!([]));
}

#[test]
fn retry_change_keeps_overflow_and_a_newly_exposed_failure_blocks_the_patch() {
    let mut draft: Value =
        serde_json::from_str(&EXAMPLE.replace("coap_get", "radius_access")).unwrap();
    draft["parameters"][OFFSETS] = json!("0..512");
    draft["steps"][1]["args"] = json!(["local_port", "radius_identifier"]);
    let fixed = replay(&draft, &proposal(&draft)["patch"]).unwrap();
    assert_eq!(fixed["steps"][0]["args"], json!(["ambiguous"]));
    assert_eq!(fixed["steps"][0]["options"], draft["steps"][0]["options"]);
    // The invalid retry masks an incomplete reply table on the first pass.
    draft["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({"step":"reply","args":["access_request","access_accept","complete"]}));
    let repair = proposal(&draft);
    assert_eq!(repair["status"], "manual");
    assert_eq!(repair["patch"], json!([]));
}

#[test]
fn repairing_never_bypasses_the_input_limit_or_duplicate_checks() {
    let mut draft = coap();
    draft["steps"][1]["args"] = json!(["local_port"]);
    draft["observations"][0]["narr"] = json!("");
    let remaining = MAX_PREFLIGHT_BYTES - draft.to_string().len();
    draft["observations"][0]["narr"] = json!("x".repeat(remaining));
    assert_eq!(draft.to_string().len(), MAX_PREFLIGHT_BYTES);
    assert_eq!(proposal(&draft)["status"], "manual");
    assert!(render_preflight_with_patch(r#"{"parameters":{"x":1,"x":2}}"#).is_err());
}
