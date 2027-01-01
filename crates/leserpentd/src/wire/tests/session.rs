use std::fs;

use leserpent_domain::RuntimeId;
use leserpent_protocol::{
    AuthorityWriterFence, decode_request, decode_response, encode_request, encode_response,
};
use leserpent_runtime::ControlRuntime;
use serde_json::{Value, json};

use super::temp_database;

const ROW: &str = "runtime-green";
const REQUEST: &str = "native-session-0001";

fn wire(
    runtime: &mut ControlRuntime,
    request: &Value,
    fence: Option<&AuthorityWriterFence>,
) -> Value {
    let decoded = decode_request(&serde_json::to_vec(request).unwrap()).unwrap();
    let encoded: Value = serde_json::from_slice(&encode_request(&decoded).unwrap()).unwrap();
    assert_eq!(&encoded, request);
    let response = crate::wire::execute_authenticated(
        runtime,
        decoded,
        None,
        fence,
        crate::capture::Channel::Remote,
        None,
        None,
    );
    let bytes = encode_response(&response).unwrap();
    assert_eq!(decode_response(&bytes).unwrap(), response);
    let envelope: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(envelope["schema_version"], 1);
    envelope["response"].clone()
}

fn review(runtime: &mut ControlRuntime) -> Value {
    let read = json!({"schema_version":1, "request":{
        "kind":"orchestra_plan_catalog", "payload":{
            "principal":{"id":"desktop-user"}, "capabilities":["orchestra.write"], "runtime_id":ROW
        }
    }});
    let response = wire(runtime, &read, None);
    assert_eq!(response["kind"], "orchestra_plan_catalog");
    let catalog = &response["payload"];
    let plan = catalog["plans"]
        .as_array()
        .unwrap()
        .iter()
        .find(|plan| plan["plan_id"] == "session_preparation")
        .unwrap();
    assert_eq!(plan["approval_mode"], "operator_confirmation");
    json!({"schema_version":1, "request":{
        "kind":"orchestra_session_handoff", "payload":{
            "principal":{"id":"desktop-user"}, "capabilities":["orchestra.write"],
            "command_id":REQUEST, "runtime_id":ROW, "expected_revision":catalog["runtime_revision"],
            "expected_plan_revision":plan["revision"], "confirmed":true, "pipeline_kind":"diagnostic"
        }
    }})
}

fn history(runtime: &mut ControlRuntime, run: Option<&str>) -> Value {
    let request = json!({"schema_version":1, "request":{
        "kind":"orchestra_history", "payload":{
            "principal":{"id":"desktop-user"}, "capabilities":["orchestra.write"],
            "runtime_id":ROW, "run_id":run, "offset":0, "limit":64
        }
    }});
    let response = wire(runtime, &request, None);
    assert_eq!(response["kind"], "orchestra_history");
    response["payload"].clone()
}

fn seed(runtime: &mut ControlRuntime) {
    runtime
        .register_runtime(
            RuntimeId::new(ROW).unwrap(),
            "Green",
            "https://green.invalid",
        )
        .unwrap();
}

fn writer(runtime: &mut ControlRuntime) -> AuthorityWriterFence {
    let claim = runtime
        .claim_authority_writer("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        .unwrap();
    AuthorityWriterFence {
        generation: claim.generation,
        writer_id: claim.writer_id,
    }
}

#[test]
fn session_handoff_requires_writer_approval_and_both_current_revisions() {
    let path = temp_database();
    let mut runtime = ControlRuntime::open(&path).unwrap();
    seed(&mut runtime);
    let fence = writer(&mut runtime);
    let request = review(&mut runtime);
    let queue = runtime.effect_queue_stats().unwrap();
    assert_eq!(
        wire(&mut runtime, &request, None)["payload"]["code"],
        "authority_writer_fence_required"
    );
    for (field, value, code) in [
        (
            "capabilities",
            json!(["runtime.read"]),
            "orchestra_unauthorized",
        ),
        ("confirmed", json!(false), "orchestra_confirmation_required"),
        ("runtime_id", json!("runtime-absent"), "runtime_not_found"),
        ("pipeline_kind", json!("other"), "invalid_orchestra_command"),
        (
            "expected_revision",
            json!(97),
            "orchestra_plan_revision_changed",
        ),
        (
            "expected_plan_revision",
            json!("stale"),
            "orchestra_plan_revision_changed",
        ),
    ] {
        let mut changed = request.clone();
        changed["request"]["payload"][field] = value;
        let rejected = wire(&mut runtime, &changed, Some(&fence));
        assert_eq!(rejected["kind"], "error", "{field}");
        assert_eq!(rejected["payload"]["code"], code, "{field}");
    }
    for (field, value) in [
        ("requested_by", json!("other")),
        ("plan_id", json!("session_preparation")),
        ("expected_revision", json!("1")),
    ] {
        let mut invalid = request.clone();
        invalid["request"]["payload"][field] = value;
        assert!(decode_request(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
    assert!(runtime.list_control_sessions().unwrap().is_empty());
    assert_eq!(history(&mut runtime, None)["runs"], json!([]));
    assert_eq!(runtime.effect_queue_stats().unwrap(), queue);
    drop(runtime);
    fs::remove_file(path).unwrap();
}

#[test]
fn session_handoff_matches_durable_history_and_replays_once_after_reopen() {
    let path = temp_database();
    let mut runtime = ControlRuntime::open(&path).unwrap();
    seed(&mut runtime);
    let fence = writer(&mut runtime);
    let request = review(&mut runtime);
    let expected = &request["request"]["payload"];
    let queue = runtime.effect_queue_stats().unwrap();
    let mut receipt = wire(&mut runtime, &request, Some(&fence));
    assert_eq!(receipt["kind"], "orchestra_session_receipt");
    drop(runtime);

    let mut runtime = ControlRuntime::open(&path).unwrap();
    let fence = writer(&mut runtime);
    let sessions = runtime.list_control_sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    let session = &sessions[0];
    assert_eq!(session.runtime_id.as_str(), ROW);
    assert_eq!(session.requested_by, "desktop-user");
    assert_eq!(session.pipeline_kind, "diagnostic");
    assert_eq!(session.status, "running");
    let runs = history(&mut runtime, None);
    assert_eq!(runs["runs"].as_array().unwrap().len(), 1);
    let run = &runs["runs"][0];
    assert_eq!(run["requestId"], REQUEST);
    assert_eq!(run["planId"], "session_preparation");
    assert_eq!(run["planRevision"], expected["expected_plan_revision"]);
    assert_eq!(run["approvedBy"], session.requested_by);
    assert_eq!(run["outcome"], "ok");
    let run_id = run["runId"].as_str().unwrap();
    let events = history(&mut runtime, Some(run_id));
    assert_eq!(events["events"].as_array().unwrap().len(), 1);
    assert_eq!(events["events"][0]["eventType"], "session_handoff");
    assert_eq!(events["events"][0]["runId"], run_id);
    assert_eq!(
        receipt,
        json!({"kind":"orchestra_session_receipt", "payload":{
            "command_id":REQUEST, "runtime_id":ROW, "runtime_revision":expected["expected_revision"],
            "plan_revision":run["planRevision"], "session_id":session.session_id, "run_id":run_id,
            "pipeline_kind":"diagnostic", "requested_by":"desktop-user", "status":"running",
            "outcome":"ok", "replayed":false
        }})
    );
    receipt["payload"]["replayed"] = json!(true);
    assert_eq!(wire(&mut runtime, &request, Some(&fence)), receipt);
    check_missing_history(&request, &session.session_id);

    let mut other = request.clone();
    other["request"]["payload"]["principal"]["id"] = json!("different-user");
    assert_eq!(
        wire(&mut runtime, &other, Some(&fence))["payload"]["code"],
        "orchestra_request_conflict"
    );

    // A new projection invalidates the old offer. Updating its revisions must
    // not relabel the original command as a new approval either.
    seed(&mut runtime);
    let fresh = review(&mut runtime);
    assert_ne!(fresh, request);
    assert_eq!(
        wire(&mut runtime, &request, Some(&fence))["payload"]["code"],
        "orchestra_plan_revision_changed"
    );
    assert_eq!(
        wire(&mut runtime, &fresh, Some(&fence))["payload"]["code"],
        "orchestra_request_conflict"
    );
    assert_eq!(runtime.list_control_sessions().unwrap(), sessions);
    assert_eq!(history(&mut runtime, None), runs);
    assert_eq!(history(&mut runtime, Some(run_id)), events);
    assert_eq!(runtime.effect_queue_stats().unwrap(), queue);
    drop(runtime);
    fs::remove_file(path).unwrap();
}

fn check_missing_history(request: &Value, session_id: &str) {
    // Model the boundary between the two durable writes in an independent DB.
    let path = temp_database();
    let mut runtime = ControlRuntime::open(&path).unwrap();
    seed(&mut runtime);
    let fence = writer(&mut runtime);
    let initial = runtime
        .create_control_session(
            REQUEST,
            session_id,
            &RuntimeId::new(ROW).unwrap(),
            "diagnostic",
            "desktop-user",
            Vec::new(),
        )
        .unwrap();
    assert_eq!(
        wire(&mut runtime, request, Some(&fence))["payload"]["code"],
        "orchestra_state_invalid"
    );
    assert_eq!(runtime.list_control_sessions().unwrap(), [initial.session]);
    assert_eq!(history(&mut runtime, None)["runs"], json!([]));
    drop(runtime);
    fs::remove_file(path).unwrap();
}

#[test]
fn session_handoff_and_single_unregister_isolate_same_name_rows_without_a_writer() {
    let path = temp_database();
    let mut runtime = ControlRuntime::open(&path).unwrap();
    seed(&mut runtime);
    let green = runtime
        .runtime_projection(&RuntimeId::new(ROW).unwrap())
        .unwrap()
        .clone();
    let blue = runtime
        .register_runtime(
            RuntimeId::new("runtime-blue").unwrap(),
            green.name.clone(),
            "https://blue.invalid",
        )
        .unwrap();
    assert_ne!(green.revision, blue.revision);
    let original = runtime.runtime_event_state();
    assert_eq!(original.1, [blue.clone(), green.clone()]);
    let queue = runtime.effect_queue_stats().unwrap();
    let handoff = review(&mut runtime);
    let unregister = json!({"schema_version":1, "request":{
        "kind":"runtime_unregister", "payload":{
            "principal":{"id":"desktop-user"}, "capabilities":["runtime.unregister"],
            "command_id":"remove-blue-0001", "confirmed":true,
            "targets":[{"runtime_id":blue.id,"expected_revision":blue.revision}]
        }
    }});
    let lookup = json!({"schema_version":1, "request":{
        "kind":"runtime_unregistration_receipt", "payload":{
            "principal":{"id":"desktop-user"}, "capabilities":["runtime.read"],
            "command_id":"remove-blue-0001"
        }
    }});

    // Swap the rows' real revisions, not just an out-of-range sentinel.
    let reject = |runtime: &mut ControlRuntime, request: &Value, field: &str, value, code: &str| {
        let mut request = request.clone();
        *request["request"]["payload"].pointer_mut(field).unwrap() = value;
        let response = wire(runtime, &request, None);
        assert_eq!(response["kind"], "error");
        assert_eq!(response["payload"]["code"], code);
        assert_eq!(runtime.runtime_event_state(), original);
    };
    reject(
        &mut runtime,
        &handoff,
        "/confirmed",
        json!(false),
        "orchestra_confirmation_required",
    );
    reject(
        &mut runtime,
        &handoff,
        "/expected_revision",
        json!(blue.revision),
        "orchestra_plan_revision_changed",
    );
    assert!(runtime.list_control_sessions().unwrap().is_empty());
    assert_eq!(history(&mut runtime, None)["runs"], json!([]));

    let created = wire(&mut runtime, &handoff, None);
    assert_eq!(created["kind"], "orchestra_session_receipt");
    let receipt = &created["payload"];
    assert_eq!(receipt["command_id"], REQUEST);
    assert_eq!(receipt["runtime_id"], ROW);
    assert_eq!(receipt["runtime_revision"], json!(green.revision));
    assert_eq!(receipt["requested_by"], "desktop-user");
    assert_eq!(receipt["pipeline_kind"], "diagnostic");
    assert_eq!(receipt["status"], "running");
    assert_eq!(receipt["outcome"], "ok");
    assert_eq!(receipt["replayed"], false);
    let sessions = runtime.list_control_sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].runtime_id.as_str(), ROW);
    assert_eq!(receipt["session_id"], sessions[0].session_id);
    let run_id = receipt["run_id"].as_str().unwrap();
    let runs = history(&mut runtime, None);
    let events = history(&mut runtime, Some(run_id));
    assert_eq!(runs["runs"][0]["runId"], run_id);
    assert_eq!(runs["runs"][0]["planRevision"], receipt["plan_revision"]);
    assert_eq!(events["events"][0]["runtimeId"], ROW);
    assert_eq!(runtime.runtime_event_state(), original);

    reject(
        &mut runtime,
        &unregister,
        "/confirmed",
        json!(false),
        "runtime_unregister_rejected",
    );
    reject(
        &mut runtime,
        &unregister,
        "/targets/0/expected_revision",
        json!(green.revision),
        "revision_conflict",
    );
    let missing = wire(&mut runtime, &lookup, None);
    assert_eq!(missing["kind"], "runtime_unregistration_receipt");
    assert_eq!(missing["payload"]["command_id"], "remove-blue-0001");
    assert_eq!(missing["payload"].get("receipt"), Some(&Value::Null));
    let removed = wire(&mut runtime, &unregister, None);
    assert_eq!(removed["kind"], "runtime_unregistered");
    let result = &removed["payload"];
    assert_eq!(result["command_id"], "remove-blue-0001");
    assert_eq!(
        result["removed"],
        unregister["request"]["payload"]["targets"]
    );
    assert_eq!(result["replayed"], false);
    assert_eq!(result["deleted_orchestra_runtime_count"], 0);
    assert_eq!(result["deleted_orchestra_run_count"], 0);
    assert_eq!(result["deleted_orchestra_event_count"], 0);
    assert!(result["operation_generation"].as_u64().unwrap() > 0);
    let survivor = runtime.runtime_event_state();
    assert_eq!(survivor.1, [green]);
    assert_eq!(runtime.list_control_sessions().unwrap(), sessions);
    assert_eq!(history(&mut runtime, None), runs);
    assert_eq!(history(&mut runtime, Some(run_id)), events);
    assert_eq!(runtime.effect_queue_stats().unwrap(), queue);
    drop(runtime);

    let mut runtime = ControlRuntime::open(&path).unwrap();
    let found = wire(&mut runtime, &lookup, None);
    assert_eq!(found["kind"], "runtime_unregistration_receipt");
    assert_eq!(found["payload"]["command_id"], result["command_id"]);
    let mut expected = result.clone();
    expected.as_object_mut().unwrap().remove("command_id");
    expected.as_object_mut().unwrap().remove("replayed");
    assert_eq!(found["payload"]["receipt"], expected);
    assert_eq!(runtime.runtime_event_state(), survivor);
    assert_eq!(runtime.list_control_sessions().unwrap(), sessions);
    assert_eq!(history(&mut runtime, None), runs);
    assert_eq!(history(&mut runtime, Some(run_id)), events);
    assert_eq!(runtime.effect_queue_stats().unwrap(), queue);
    drop(runtime);
    fs::remove_file(path).unwrap();
}
