use super::*;

#[test]
fn independent_trace_accepts_only_named_metadata_and_typed_references() {
    let input = fixture(sample!("partial"));
    for (path, value) in [
        ("/schema_version", json!(2)),
        ("/kind", json!("smtp_data_turns")),
        ("/connections/0", json!([true, []])),
        ("/connections/0/pipelining", Value::Null),
        (
            "/connections/0/events/0",
            json!({"type":"mail","sender":"private"}),
        ),
        (
            "/connections/0/events/1",
            json!({"type":"rcpt","recipient_index":1,"address":"private"}),
        ),
        ("/connections/0/events/1/recipient_index", json!(-1)),
        ("/connections/0/events/1/recipient_index", json!("private")),
        ("/connections/0/events/2", json!(["rcpt", 1])),
        (
            "/connections/0/events/4",
            json!({"type":"data","body":"private"}),
        ),
        (
            "/connections/0/events/5",
            json!({"type":"reply","smtp_code":250,"text":"private"}),
        ),
        (
            "/connections/0/events/5",
            json!({"type":"reply","smtp_code":250,"reply_to":null}),
        ),
        ("/connections/0/events/5", anchored(250, 256)),
        ("/connections/0/events/5", reply(199)),
        ("/connections/0/events/5", reply(600)),
        ("/connections/0/events/6", command("bdat")),
    ] {
        let mut doc = input.clone();
        *doc.pointer_mut(path).unwrap() = value;
        assert!(diagnose(&doc.to_string()).is_err(), "{path}: {doc}");
    }
    for text in [
        r#"{"schema_version":1,"kind":"smtp_exchange_trace","connections":[],"summary":{}}"#,
        r#"{"schema_version":1,"kind":"smtp_exchange_trace","connections":[{"events":[],"events":[]}]}"#,
        r#"{"schema_version":1,"kind":"smtp_exchange_trace","connections":[{"events":[{"type":"mail","type":"mail"}]}]}"#,
        r#"{"schema_version":1,"kind":"smtp_exchange_trace","connections":[{"events":[{"type":"reply","smtp_code":250,"smtp_code":250}]}]}"#,
    ] {
        assert!(diagnose(text).is_err());
    }
}

#[test]
fn backend_rejects_wrong_scope_duplicate_sockets_and_unexported_metadata() {
    let input = fixture(sample!("backend"));
    for (path, value) in [
        ("/scope", json!("ipv4_loopback_client_ingress")),
        ("/cgroup", json!("relative")),
        ("/remote_tcp_port", json!(0)),
        ("/connections/1/local_port", json!(0)),
        ("/connections/1/socket_cookie", json!("97001")),
        ("/connections/1/socket_cookie", json!("097002")),
        ("/connections/1/socket_cookie", json!("0")),
        ("/connections/1/outcome", json!("awaiting_final_reply")),
        (
            "/connections/1/events/0",
            json!({"phase":"data_command","smtp_code":354,"result":"ready_for_body","address":"private"}),
        ),
        (
            "/connections/1/events/0",
            json!(["data_command", 354, "ready_for_body"]),
        ),
        ("/incomplete", json!(true)),
    ] {
        let mut doc = input.clone();
        *doc.pointer_mut(path).unwrap() = value;
        assert!(diagnose(&doc.to_string()).is_err(), "{path}");
    }
}

#[test]
fn empty_or_control_only_is_not_submission_evidence_and_limits_are_inclusive() {
    let mut doc = trace(
        vec![command("noop"), reply(250), command("quit"), reply(221)],
        false,
    );
    assert_eq!(
        read(&doc.to_string()).assessment,
        Assessment::NoObservations
    );
    doc["connections"] = json!([]);
    assert_eq!(
        read(&doc.to_string()).assessment,
        Assessment::NoObservations
    );
    let mut text = doc.to_string();
    text.push_str(&" ".repeat(MAX_REPORT_BYTES as usize - text.len()));
    assert_eq!(read(&text).assessment, Assessment::NoObservations);
    text.push(' ');
    assert_eq!(diagnose(&text).unwrap_err(), InputError::TooLarge);
    doc["connections"] = json!(vec![json!({"events":[]}); 65]);
    assert!(diagnose(&doc.to_string()).is_err());
    assert!(diagnose(&trace(vec![command("noop"); 257], true).to_string()).is_err());
}
