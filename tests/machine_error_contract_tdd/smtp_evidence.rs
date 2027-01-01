use super::*;
use gewyvern::evidence::smtp::diagnose;
use serde_json::{Value, json};

const COMPLETED: &str = "--client-completed";
const ACCEPTED: &str = "--client-accepted-messages";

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
    invoke_with_args(sandbox, if machine { &["--json"] } else { &[] })
}

fn invoke_with_args(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox
        .gewyvern_command()
        .env("GEWY_CONFIG_FILE", sandbox.path("invalid-private"))
        .args(["evidence", "smtp", "--report"])
        .arg(sandbox.path("private-report"))
        .args(args)
        .output()
        .unwrap()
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
        assert_eq!(doc, json!(diagnose(sample).unwrap()));
        assert!(doc.get("completion_check").is_none());
        assert!(doc.get("message_acceptance_check").is_none());
        assert_eq!(doc["schema_version"], 1);
        assert_eq!(doc["totals"]["accepted"], accepted);
        let text = String::from_utf8(plain.stdout).unwrap();
        assert!(!text.contains("Client comparison:"));
        assert!(!text.contains("Acceptance comparison:"));
        assert!(text.contains(expected), "{text}");
        assert!(text.contains("Acceptance is not mailbox delivery"));
        if sample == sample!("gaps") {
            assert!(
                text.contains("final=250 at events[9]; not counted as acceptance"),
                "{text}"
            );
            assert!(!text.contains("final=250 at events[7]; not counted"));
        }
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

fn acceptance_check(client: u64, observed: u64, relation: &str) -> Value {
    json!({
        "client_accepted_messages": client,
        "observed_accepted_messages": observed,
        "relation": relation,
        "absolute_difference": client.abs_diff(observed),
    })
}

#[test]
fn terminal_data_attempts_and_confirmed_messages_are_not_envelope_replies() {
    let sandbox = Sandbox::new("smtp-terminal");
    let [two_recipients, invalid_rcpt] = [250, 252].map(|code| {
        let mut trace: Value = serde_json::from_str(sample!("partial")).unwrap();
        // The next RCPT already has a 251. An unknown decision invalidates the final 250.
        trace["connections"][0]["events"][6]["smtp_code"] = json!(code);
        trace.to_string()
    });
    let stop_at_reply = |index: usize, code: u16| {
        let mut trace: Value = serde_json::from_str(sample!("gaps")).unwrap();
        trace["connections"].as_array_mut().unwrap().truncate(1);
        let events = trace["connections"][0]["events"].as_array_mut().unwrap();
        events.truncate(index + 1);
        events[index]["smtp_code"] = json!(code);
        trace.to_string()
    };
    let mut counter_gap: Value = serde_json::from_str(sample!("backend")).unwrap();
    let mut twice = counter_gap.clone();
    // Replace the second connection's post-dot 451 with another confirmed 250.
    twice["connections"][1]["events"][1] = twice["connections"][0]["events"][1].clone();
    counter_gap["incomplete"] = json!(true);
    counter_gap["counters"]["admission_failures"] = json!(2);

    for (raw, completed, accepted, exit) in [
        (sample!("partial"), 1_u64, 1_u64, 0),
        (two_recipients.as_str(), 1, 1, 0),
        (invalid_rcpt.as_str(), 0, 0, 3),
        (stop_at_reply(1, 550).as_str(), 0, 0, 0), // MAIL refused
        (stop_at_reply(3, 450).as_str(), 0, 0, 0), // RCPT refused
        (stop_at_reply(5, 451).as_str(), 1, 0, 0), // DATA refused
        (stop_at_reply(5, 354).as_str(), 0, 0, 3), // no dot or final
        // DATA 554, post-dot 451, then post-dot 250.
        (sample!("recovery"), 3, 1, 0),
        // Disconnects, ambiguous replies and a 250 after all RCPTs failed add nothing.
        (sample!("gaps"), 1, 1, 3),
        // One DATA refusal, two final refusals, one acceptance.
        (sample!("backend"), 4, 1, 0),
        (twice.to_string().as_str(), 4, 2, 0),
        (counter_gap.to_string().as_str(), 4, 1, 3),
        (sample!("backend-gaps"), 1, 1, 3),
    ] {
        fs::write(sandbox.path("private-report"), raw).unwrap();
        let done = completed.to_string();
        let messages = accepted.to_string();
        let out = invoke_with_args(&sandbox, &[COMPLETED, &done, ACCEPTED, &messages, "--json"]);
        let mut expected = json!(diagnose(raw).unwrap());
        assert_eq!(
            expected["assessment"],
            if exit == 0 { "observed" } else { "gaps" }
        );
        assert_eq!(expected["totals"]["accepted"], accepted);
        if raw == two_recipients {
            assert_eq!(expected["exchange_summary"]["submitted_recipients"], 2);
        }
        expected["message_acceptance_check"] = acceptance_check(accepted, accepted, "equal");
        evidence_cli::assert_compared_json(&out, expected, completed, completed, "equal", exit);
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn closing_421_does_not_confirm_a_provisional_post_dot_250() {
    let sandbox = Sandbox::new("smtp-provisional-close");
    let mut trace: Value = serde_json::from_str(sample!("recovery")).unwrap();
    let events = trace["connections"][0]["events"].as_array_mut().unwrap();
    // Dot, MAIL, RCPT, DATA have only two unanchored replies. The 250 could
    // belong to MAIL; only the earlier DATA refusal at event 7 is certain.
    events.truncate(22);
    events[20]["smtp_code"] = json!(250);
    events[21]["smtp_code"] = json!(421);
    fs::write(sandbox.path("private-report"), trace.to_string()).unwrap();
    let out = invoke_with_args(&sandbox, &[COMPLETED, "1", ACCEPTED, "0", "--json"]);
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["totals"]["accepted"], 0);
    assert_eq!(doc["exchange_summary"]["submitted_recipients"], 0);
    assert_eq!(doc["completion_check"]["observed_completed"], 1);
    assert_eq!(
        doc["message_acceptance_check"],
        acceptance_check(0, 0, "equal")
    );
}

#[test]
fn missing_rcpt_reply_does_not_erase_an_explicit_post_dot_refusal() {
    let sandbox = Sandbox::new("smtp-linked-refusal");
    let mut trace = json!({"kind":"smtp_exchange_trace","schema_version":1,"connections":[
        {"pipelining":true,"events":[
            {"type":"mail"},{"type":"rcpt","recipient_index":1},
            {"type":"rcpt","recipient_index":2},{"type":"data"},
            {"type":"reply","smtp_code":250,"reply_to":0},
            {"type":"reply","smtp_code":250,"reply_to":1},
            {"type":"reply","smtp_code":354,"reply_to":3},
            {"type":"end_of_data"},{"type":"reply","smtp_code":451,"reply_to":7}
        ]}
    ]});
    // A refusal does not depend on recipient eligibility. A 250 still does.
    for (code, temporary, permanent) in [(451, 1, 0), (550, 0, 1), (250, 0, 0)] {
        trace["connections"][0]["events"][8]["smtp_code"] = json!(code);
        fs::write(sandbox.path("private-report"), trace.to_string()).unwrap();
        let completed = temporary + permanent;
        let out = invoke_with_args(
            &sandbox,
            &[COMPLETED, &completed.to_string(), ACCEPTED, "0", "--json"],
        );
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["exchange_summary"]["rcpt_unknown"], 1);
        assert_eq!(
            doc["observations"][0]["events"][8]["command_event_index"],
            7
        );
        assert_eq!(doc["totals"]["final_temporary_failures"], temporary);
        assert_eq!(doc["totals"]["final_permanent_failures"], permanent);
        assert_eq!(doc["totals"]["accepted"], 0);
        assert_eq!(doc["completion_check"]["observed_completed"], completed);
        assert_eq!(
            doc["message_acceptance_check"],
            acceptance_check(0, 0, "equal")
        );
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn either_client_disagreement_marks_gaps_without_rewriting_the_evidence() {
    let sandbox = Sandbox::new("smtp-comparisons");
    let path = sandbox.path("private-report");
    // All three inputs have one confirmed message, but different terminal counts.
    let recovery = sample!("recovery");
    let capture = sample!("backend");
    let gaps = sample!("backend-gaps");
    let equal = |n: u64| Some((n, "equal"));
    let client_higher = |n: u64| Some((n, "client_higher"));
    let observed_higher = |n: u64| Some((n, "observed_higher"));
    for (raw, attempts, completion, acceptance, exit) in [
        (recovery, 3, equal(3), None, 0),
        (capture, 4, None, equal(1), 0),
        (capture, 4, observed_higher(1), None, 3),
        (recovery, 3, None, client_higher(3), 3),
        (recovery, 3, client_higher(5), equal(1), 3),
        (capture, 4, equal(4), observed_higher(0), 3),
        (gaps, 1, observed_higher(0), client_higher(3), 3),
    ] {
        fs::write(&path, raw).unwrap();
        let mut expected = json!(diagnose(raw).unwrap());
        if exit == 3 {
            expected["assessment"] = json!("gaps");
        }
        if let Some((client, relation)) = acceptance {
            expected["message_acceptance_check"] = acceptance_check(client, 1, relation);
        }
        let messages = acceptance.map(|(n, _)| n.to_string());
        let done = completion.map(|(n, _)| n.to_string());
        let mut args = Vec::new();
        if let Some(n) = messages.as_deref() {
            args.extend([ACCEPTED, n]);
        }
        if let Some(n) = done.as_deref() {
            args.extend([COMPLETED, n]);
        }
        let plain = invoke_with_args(&sandbox, &args);
        assert_eq!(plain.status.code(), Some(exit), "{plain:?}");
        assert!(plain.stderr.is_empty());
        let text = String::from_utf8(plain.stdout).unwrap();
        for (label, count, observed) in [
            ("Client comparison:", done.as_deref(), attempts),
            ("Acceptance comparison:", messages.as_deref(), 1),
        ] {
            if let Some(n) = count {
                let prefix = format!("{label} {n} client vs {observed} ");
                assert!(text.contains(&prefix), "{prefix}: {text}");
            } else {
                assert!(!text.contains(label), "{text}");
            }
        }
        assert!(text.contains("Acceptance is not mailbox delivery"));
        if raw == gaps {
            assert!(text.contains("connections[0]: awaiting_final_reply"));
        }
        args.push("--json");
        let out = invoke_with_args(&sandbox, &args);
        if let Some((client, relation)) = completion {
            evidence_cli::assert_compared_json(&out, expected, client, attempts, relation, exit);
        } else {
            assert_eq!(out.status.code(), Some(exit), "{out:?}");
            assert!(out.stderr.is_empty());
            assert_eq!(
                serde_json::from_slice::<Value>(&out.stdout).unwrap(),
                expected
            );
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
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
