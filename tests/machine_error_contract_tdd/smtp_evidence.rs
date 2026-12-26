use super::*;
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../docs/fixtures/smtp-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

fn invoke(sandbox: &Sandbox, machine: bool) -> Output {
    let mut cmd = sandbox.gewyvern_command();
    cmd.env("GEWY_CONFIG_FILE", sandbox.path("invalid-private"))
        .args(["evidence", "smtp", "--report"])
        .arg(sandbox.path("private-report"));
    if machine {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn help_and_invalid_options_do_not_start_the_runtime() {
    evidence_cli::assert_report_options("smtp");
}

#[test]
fn saved_data_turns_never_invent_a_recipient() {
    let sandbox = Sandbox::new("smtp-saved");
    fs::write(sandbox.path("private-report"), sample!("backend")).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["kind"], "smtp_evidence");
    assert_eq!(doc["source_kind"], "smtp_data_turns");
    let t = &doc["totals"];
    assert_eq!(t["ready_for_body"], 3);
    assert_eq!(t["accepted"], 1);
    assert_eq!(t["data_permanent_failures"], 1);
    assert_eq!(t["final_temporary_failures"], 1);
    assert_eq!(t["final_permanent_failures"], 1);
    assert!(doc.get("exchange_summary").is_none());
    for forbidden in [
        "socket_cookie",
        "local_port",
        "private",
        "recipient",
        "sender",
    ] {
        assert!(!String::from_utf8_lossy(&out.stdout).contains(forbidden));
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn partial_envelope_is_not_a_full_or_final_acceptance() {
    let sandbox = Sandbox::new("smtp-rcpt");
    let trace = json!({"kind":"smtp_exchange_trace","schema_version":1,"connections":[
        {"pipelining":true,"events":[
            {"type":"mail"},{"type":"rcpt","recipient_index":4},{"type":"rcpt","recipient_index":1},
            {"type":"rcpt","recipient_index":7},{"type":"data"},
            {"type":"reply","smtp_code":250},{"type":"reply","smtp_code":450},
            {"type":"reply","smtp_code":251},{"type":"reply","smtp_code":550},
            {"type":"reply","smtp_code":354},{"type":"end_of_data"},{"type":"reply","smtp_code":250}
        ]}
    ]});
    fs::write(sandbox.path("private-report"), trace.to_string()).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let s = &doc["exchange_summary"];
    assert_eq!(s["partially_accepted"], 1);
    assert_eq!(s["submitted_recipients"], 1);
    assert_eq!(s["transactions"][0]["outcome"], "accepted");
    assert_eq!(s["transactions"][0]["recipients"][1]["recipient_index"], 1);
    assert_eq!(
        s["transactions"][0]["recipients"][1]["reply_event_index"],
        7
    );
    assert_eq!(s["transactions"][0]["final_reply_event_index"], 11);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn fixtures_keep_status_output_and_reverse_links_in_sync() {
    let sandbox = Sandbox::new("smtp-text");
    for (sample, exit, accepted, expected) in [
        (sample!("backend"), 0, 1, "DATA-only capture"),
        (
            sample!("partial"),
            0,
            1,
            "RCPT[1] events[2] Accepted code=251 at events[7] submitted=true",
        ),
        (
            sample!("recovery"),
            0,
            1,
            "final=250 at events[25] after transaction[1]",
        ),
        (
            sample!("gaps"),
            3,
            1,
            "events[6]: missing post-dot confirmation",
        ),
        (
            sample!("backend-gaps"),
            3,
            1,
            "connections[0]: awaiting_final_reply",
        ),
        (
            r#"{"kind":"smtp_exchange_trace","schema_version":1,"connections":[]}"#,
            3,
            0,
            "no observations",
        ),
        (
            r#"{"kind":"smtp_exchange_trace","schema_version":1,"connections":[{"events":[{"type":"mail"},{"type":"reply","smtp_code":550}]}]}"#,
            0,
            0,
            "MAIL refused: 4xx=0, 5xx=1",
        ),
    ] {
        fs::write(sandbox.path("private-report"), sample).unwrap();
        let machine = invoke(&sandbox, true);
        let plain = invoke(&sandbox, false);
        for out in [&machine, &plain] {
            assert_eq!(out.status.code(), Some(exit), "{out:?}");
            assert!(out.stderr.is_empty());
            assert!(!String::from_utf8_lossy(&out.stdout).contains("private"));
        }
        let doc: Value = serde_json::from_slice(&machine.stdout).unwrap();
        assert_eq!(doc["schema_version"], 1);
        assert_eq!(doc["totals"]["accepted"], accepted);
        let text = String::from_utf8(plain.stdout).unwrap();
        assert!(text.contains(expected), "{text}");
        assert!(text.contains("Acceptance is not mailbox delivery"));
        if sample == sample!("partial") {
            let row = &doc["observations"][0]["events"];
            assert_eq!(row[7]["recipient_position"], 1);
            assert_eq!(row[7]["command_event_index"], 2);
            assert_eq!(row[2]["reply_event_index"], 7);
            assert_eq!(row[11]["transaction_index"], 0);
        }
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn invalid_input_never_prints_the_path_or_raw_mail_fields() {
    let sandbox = Sandbox::new("smtp-invalid");
    let path = sandbox.path("private-report");
    let check = |code, category| {
        let machine = invoke(&sandbox, true);
        let plain = invoke(&sandbox, false);
        for out in [&machine, &plain] {
            assert_eq!(out.status.code(), Some(2));
            assert!(out.stdout.is_empty());
            assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
        }
        assert_machine_error(&machine, code, category, false, 2);
        String::from_utf8(machine.stderr).unwrap()
    };
    let io = || check("evidence_smtp_read_failed", "io");
    let invalid = || check("evidence_smtp_report_invalid", "input");
    io();
    fs::write(&path, [0xff]).unwrap();
    io();
    fs::File::create(&path)
        .unwrap()
        .set_len(gewyvern::evidence::smtp::MAX_REPORT_BYTES + 1)
        .unwrap();
    io();
    for (i, key) in [
        (0, "sender"),
        (1, "address"),
        (4, "body"),
        (5, "text"),
        (10, "headers"),
    ] {
        let mut doc: Value = serde_json::from_str(sample!("partial")).unwrap();
        doc["connections"][0]["events"][i][key] = json!("private-content");
        fs::write(&path, doc.to_string()).unwrap();
        invalid();
    }
    let mut doc: Value = serde_json::from_str(sample!("backend")).unwrap();
    doc["connections"][0]["events"][1]["result"] = json!("private-content");
    fs::write(&path, doc.to_string()).unwrap();
    assert!(invalid().contains("connections[0].events[1]"));
    #[cfg(unix)]
    {
        let real = sandbox.path("real");
        fs::write(&real, sample!("partial")).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&real, &path).unwrap();
        io();
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn the_guide_is_an_executable_example() {
    let example = include_str!("../../docs/smtp-evidence.md")
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    let sandbox = Sandbox::new("smtp-doc");
    fs::write(sandbox.path("private-report"), example).unwrap();
    let out = invoke(&sandbox, true);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let tx = &doc["exchange_summary"]["transactions"][0];
    assert_eq!(tx["recipients"][1]["submitted"], true);
    assert_eq!(tx["recipients"][1]["reply_event_index"], 7);
    assert_eq!(tx["final_reply_event_index"], 11);
    assert_eq!(
        doc["observations"][0]["events"][11]["command_event_index"],
        10
    );
    assert_runtime_roots_absent(&sandbox);
}
