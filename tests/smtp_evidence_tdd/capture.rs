use super::*;

fn saved(outcome: &str, events: Value) -> Value {
    let mut doc = fixture(sample!("backend"));
    doc["connections"].as_array_mut().unwrap().truncate(1);
    doc["incomplete"] = json!(outcome != "framed");
    doc["connections"][0]["outcome"] = json!(outcome);
    doc["connections"][0]["events"] = events;
    doc
}

#[test]
fn linux_campaign_event_columns_replay_only_the_archived_observations() {
    // The campaign is not a saved observer report. Only the outcome, event
    // columns and incomplete bit are real; the wrapper is synthetic.
    let campaign = fixture(include_str!(
        "../../docs/fixtures/gewyvern_smtp_cli_linux_x86_64_20261207.json"
    ));
    assert_eq!(
        campaign["event_columns"],
        json!(["phase", "smtp_code", "result"])
    );
    assert!(diagnose(&campaign.to_string()).is_err());
    let cases = campaign["cases"].as_object().unwrap();
    assert_eq!(cases.len(), 8);
    for (name, case) in cases {
        let obs = &case["observed"];
        let events: Vec<_> = obs["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| json!({"phase":e[0],"smtp_code":e[1],"result":e[2]}))
            .collect();
        let mut input = saved(obs["outcome"].as_str().unwrap(), json!(events));
        input["incomplete"] = obs["incomplete"].clone();
        let r = read(&input.to_string());
        let gaps = matches!(
            name.as_str(),
            "early" | "no-dot" | "no-final" | "over-limit"
        );
        assert_eq!(
            r.assessment,
            if gaps {
                Assessment::Gaps
            } else {
                Assessment::Observed
            },
            "{name}"
        );
        assert!(r.exchange_summary.is_none());
        assert_eq!(case["peer"] == "Mailpit", name == "accepted");
        assert_eq!(r.totals.accepted, usize::from(name == "accepted"));
        assert_eq!(r.totals.awaiting_body_end, usize::from(name == "no-dot"));
        assert_eq!(
            r.totals.awaiting_final_reply,
            usize::from(name == "no-final")
        );
        assert_eq!(
            r.totals.final_permanent_failures,
            usize::from(name == "post-perm")
        );
        assert_eq!(
            r.totals.final_temporary_failures,
            usize::from(name == "post-temp")
        );
        assert_eq!(
            r.totals.data_permanent_failures,
            usize::from(name == "pre-denied")
        );
    }
}

#[test]
fn capture_preserves_previous_final_without_inventing_another_envelope() {
    let r = read(sample!("backend-gaps"));
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1]);
    assert_eq!(
        (
            r.totals.ready_for_body,
            r.totals.accepted,
            r.totals.awaiting_final_reply
        ),
        (2, 1, 1)
    );
    let mut input = saved("framed", json!([]));
    input["exchange_summary"] = json!({"accepted":12345,"recipient":"private"});
    input["totals"] = json!({"accepted":12345});
    let r = read(&input.to_string());
    assert_eq!(r.assessment, Assessment::NoObservations);
    let text = serde_json::to_string(&r).unwrap();
    for key in [
        "private",
        "socket_cookie",
        r#""97001""#,
        "recipient",
        "12345",
        "exchange_summary",
        "local_port",
    ] {
        assert!(!text.contains(key), "{key}");
    }
    input["counters"]["missing_cookie"] = json!(1);
    assert_eq!(
        diagnose(&input.to_string()).unwrap_err(),
        InputError::InconsistentCoverage
    );
    input["incomplete"] = json!(true);
    let r = read(&input.to_string());
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.counters.unwrap().missing_cookie, 1);
    assert!(r.gap_connection_indexes.is_empty());
}

#[test]
fn code_result_order_and_terminal_shapes_must_agree() {
    let input = fixture(sample!("backend"));
    let line = &input["connections"][0]["events"];
    let ready = &line[0];
    let accepted = &line[1];
    let denied = &line[2];
    let closed = json!({"phase":"data_command","smtp_code":421,"result":"temporary_failure"});
    let pair = json!([ready, accepted]);
    for (outcome, events) in [
        ("framed", json!([ready])),
        ("framed", json!([accepted])),
        ("framed", json!([ready, ready, accepted])),
        ("framed", json!([ready, denied])),
        ("framed", json!([closed, denied])),
        (
            "framed",
            json!([{"phase":"data_command","smtp_code":250,"result":"accepted"}]),
        ),
        (
            "framed",
            json!([ready,{"phase":"end_of_data","smtp_code":251,"result":"accepted"}]),
        ),
        (
            "framed",
            json!([ready,{"phase":"end_of_data","smtp_code":451,"result":"permanent_failure"}]),
        ),
        (
            "framed",
            json!([{"phase":{"data_command":null},"smtp_code":354,"result":"ready_for_body"}]),
        ),
        ("awaiting_body_end", json!([])),
        ("awaiting_final_reply", pair.clone()),
        ("awaiting_command_reply", json!([ready])),
        ("awaiting_command_reply", json!([closed])),
        ("ambiguous_turn", pair.clone()),
        ("limit_reached", pair.clone()),
        ("private", json!([])),
    ] {
        assert!(
            diagnose(&saved(outcome, events.clone()).to_string()).is_err(),
            "{outcome}: {events}"
        );
    }
    let r = read(&saved("awaiting_command_reply", pair).to_string());
    assert_eq!((r.assessment, r.totals.accepted), (Assessment::Gaps, 1));
    let r = read(&saved("framed", json!([closed])).to_string());
    assert_eq!(
        (r.assessment, r.totals.data_temporary_failures),
        (Assessment::Observed, 1)
    );
}

#[test]
fn capacity_accounts_for_hidden_greeting_mail_rcpt_and_both_directions() {
    let input = fixture(sample!("backend"));
    let lines = &input["connections"][0]["events"];
    let events = [lines[0].clone(), lines[1].clone()]
        .into_iter()
        .cycle()
        .take(10)
        .collect::<Vec<_>>();
    assert!(diagnose(&saved("framed", json!(events)).to_string()).is_err());
    let mut full = saved("framed", json!(vec![&lines[2]; 19]));
    assert_eq!(read(&full.to_string()).totals.data_permanent_failures, 19);
    full["connections"][0]["events"] = json!(vec![&lines[2]; 20]);
    assert!(diagnose(&full.to_string()).is_err());
    for (paired, one_sided, valid) in [
        (64, 0, true),
        (0, 128, true),
        (1, 126, true),
        (1, 127, false),
        (65, 0, false),
        (0, 129, false),
    ] {
        let mut doc = saved("framed", json!([]));
        let rows = (0..paired + one_sided)
            .map(|i| {
                json!({
                    "socket_cookie":(i+1).to_string(),"local_port":25,
                    "outcome":if i<paired {"framed"} else {"missing_direction"},"events":[]
                })
            })
            .collect::<Vec<_>>();
        doc["incomplete"] = json!(one_sided > 0);
        doc["connections"] = json!(rows);
        assert_eq!(
            diagnose(&doc.to_string()).is_ok(),
            valid,
            "{paired}/{one_sided}"
        );
    }
}
