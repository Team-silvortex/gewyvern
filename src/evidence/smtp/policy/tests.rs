use super::{Flow, Issue, Policy, SOURCE, Stage, Transaction, Wire, compiled};
use crate::{Outcome, TRACE, capture, exchange, framed};

const PARTIAL: &str =
    include_str!("../../../../docs/fixtures/smtp-evidence-partial-synthetic.json");
const RECOVERY: &str =
    include_str!("../../../../docs/fixtures/smtp-evidence-recovery-synthetic.json");
const CAPTURE: &str =
    include_str!("../../../../docs/fixtures/smtp-evidence-backend-synthetic.json");

fn changed(original: &str, new: &str) -> Policy {
    assert_eq!(SOURCE.matches(original).count(), 1, "{original}");
    Policy::compile(&SOURCE.replace(original, new)).unwrap()
}

#[test]
fn raw_turns_do_not_invent_missing_codes_or_transaction_context() {
    for policy in [compiled(), &Policy::compile(SOURCE).unwrap()] {
        assert!(policy.reply(199).is_none());
        assert!(policy.reply(200) == Some(Wire::Ordinary));
        assert!(policy.command(Stage::Data).wire == Wire::Barrier);
        assert!(policy.raw(Stage::Data, Some(354)).wire == Wire::Body);
        assert!(policy.raw(Stage::Data, None).next.is_none());

        let orphan = |stage, code| policy.step(stage, code, None, false, Flow::Keep).issue;
        assert_eq!(orphan(Stage::Data, Some(354)), Some(Issue::MissingMail));
        assert_eq!(orphan(Stage::Mail, None), None);
        assert_eq!(orphan(Stage::Mail, Some(0)), Some(Issue::UnexpectedReply));
    }
}

#[test]
fn finish_cause_and_observed_gap_are_independent_of_the_pre_transition_state() {
    for policy in [compiled(), &Policy::compile(SOURCE).unwrap()] {
        let mut tx = Transaction::default();
        let finish = |cause| {
            policy
                .step(Stage::Finish, None, Some(&tx), false, cause)
                .next
        };
        assert_eq!(finish(Flow::Reset), Some(Outcome::Reset));
        assert_eq!(finish(Flow::Close), Some(Outcome::Aborted));
        assert_eq!(finish(Flow::Keep), None);

        tx.outcome = Outcome::AwaitingBodyEnd;
        tx.data_code = Some(354);
        let end = |gap| {
            policy
                .step(Stage::EndOfData, Some(450), Some(&tx), gap, Flow::Keep)
                .next
        };
        assert_eq!(end(false), Some(Outcome::FinalTemporaryFailure));
        assert_eq!(end(true), Some(Outcome::Ambiguous));
        assert_eq!(tx.outcome, Outcome::AwaitingBodyEnd);
    }
}

#[test]
fn recipient_rules_are_not_duplicated_by_the_host() {
    let policy = changed(":rcpt, 250, 251,", ":rcpt, 250,");
    let trace = || framed::trace_rows(PARTIAL, TRACE).unwrap();
    let report = exchange::diagnose(trace(), &policy).unwrap();
    let summary = report.exchange_summary.unwrap();
    assert_eq!((summary.rcpt_accepted, summary.rcpt_unknown), (0, 1));
    assert_eq!(summary.transactions[0].outcome, Outcome::Ambiguous);
    assert_eq!(report.totals.accepted, 0);
    assert_eq!(
        exchange::diagnose(trace(), compiled())
            .unwrap()
            .totals
            .accepted,
        1
    );
}

#[test]
fn final_transition_affects_both_sources_but_does_not_rewrite_capture_labels() {
    let policy = changed(
        ":end_of_data, 250, next: :accepted",
        ":end_of_data, 250, next: :final_temporary_failure",
    );
    let rows = framed::trace_rows(PARTIAL, TRACE).unwrap();
    let report = exchange::diagnose(rows, &policy).unwrap();
    assert_eq!(report.totals.final_temporary_failures, 1);
    assert_eq!(report.exchange_summary.unwrap().submitted_recipients, 0);
    assert!(capture::diagnose(CAPTURE, &policy).is_err());
    let relabelled = CAPTURE.replace("\"accepted\"", "\"temporary_failure\"");
    let captured = capture::diagnose(&relabelled, &policy).unwrap();
    assert_eq!(captured.totals.final_temporary_failures, 2);
    assert!(captured.exchange_summary.is_none());
}

#[test]
fn recovery_depends_on_the_declared_terminal_state_set() {
    let policy = changed(
        ":summary, :state.final_temporary_failure, flow: :recoverable",
        ":summary, :state.final_temporary_failure, flow: :keep",
    );
    let rows = framed::trace_rows(RECOVERY, TRACE).unwrap();
    let summary = exchange::diagnose(rows, &policy)
        .unwrap()
        .exchange_summary
        .unwrap();
    assert_eq!(summary.transactions[2].outcome, Outcome::Accepted);
    assert_eq!(summary.recovered, 0);
    assert_eq!(
        summary.transactions[2].recovered_after_transaction_index,
        None
    );
}

#[test]
fn unknown_names_and_shadowed_rows_fail_binding_instead_of_falling_back() {
    Policy::compile(SOURCE).unwrap();
    for rule in [
        ":summary, :state.aborted, count: :unknown",
        ":summary, :state.aborted, count: :resets",
        ":summary, :state.aborted, result: :unknown",
        ":summary, :state.aborted, next: :accepted",
        ":summary, :no_recipients, count: :accepted",
        ":summary, :command, count: :accepted",
        ":summary, :state.aborted, :state.incomplete, count: :accepted",
        ":noop, 500, tally: :transactions",
        ":noop, 500, tally: :partially_accepted",
        ":noop, 500, tally: :accepted",
        ":unknown, next: :accepted",
        ":rcpt, :unknown_fact, recipient: :accepted",
        ":mail, next: :unknown",
        ":data, wire: :unknown",
        ":reply, 1, typo: :unknown",
        ":mail, 250, next: :ambiguous",
        ":data, 354, :missing, flow: :track",
        ":reply, 65536, wire: :close",
        ":mail, :command, :gap, wire: :barrier",
        ":data, :command, wire: :barrier",
        ":rcpt, :cause.close, recipient: :unknown",
        ":mail, :state.no_such_state, next: :accepted",
    ] {
        let source = format!("{SOURCE}\n|> on {rule}");
        assert!(Policy::compile(&source).is_err(), "{rule}");
    }
}

#[test]
fn live_bindings_and_internal_events_are_not_accepted_as_evidence() {
    for tag in ["summary", "finish", "command"] {
        assert!(
            framed::trace_rows::<crate::input::Trace>(
                &PARTIAL.replace("\"mail\"", &format!("\"{tag}\"")),
                TRACE
            )
            .is_err()
        );
    }
}

#[test]
fn starting_an_envelope_is_a_program_decision() {
    let policy = changed(
        "next: :incomplete, wire: :anchor, flow: :begin",
        "next: :incomplete, wire: :anchor, flow: :keep",
    );
    let rows = framed::trace_rows(PARTIAL, TRACE).unwrap();
    let report = exchange::diagnose(rows, &policy).unwrap();
    assert!(report.exchange_summary.unwrap().transactions.is_empty());
    assert_eq!(report.totals.accepted, 0);
}

#[test]
fn terminator_is_the_same_boundary_in_both_projections() {
    let policy = changed("wire: :terminator", "wire: :ordinary");
    let rows = framed::trace_rows(PARTIAL, TRACE).unwrap();
    let report = exchange::diagnose(rows, &policy).unwrap();
    assert_eq!(report.totals.accepted, 0);
    assert!(report.gap_connection_indexes.contains(&0));
    assert!(capture::diagnose(CAPTURE, &policy).is_err());
}

#[test]
fn only_a_declared_anchor_can_repair_an_out_of_turn_group() {
    let trace = r#"{"schema_version":1,"kind":"smtp_exchange_trace","connections":[{"events":[
        {"type":"noop"},{"type":"mail"},{"type":"reply","smtp_code":250,"reply_to":1},
        {"type":"rcpt","recipient_index":2},{"type":"reply","smtp_code":250},
        {"type":"data"},{"type":"reply","smtp_code":354},
        {"type":"end_of_data"},{"type":"reply","smtp_code":250}
    ]}]}"#;
    let policy = changed(
        "wire: :anchor, flow: :begin",
        "wire: :ordinary, flow: :begin",
    );
    let accepted = |policy| {
        exchange::diagnose(framed::trace_rows(trace, TRACE).unwrap(), policy)
            .unwrap()
            .totals
            .accepted
    };
    assert_eq!(accepted(compiled()), 1);
    assert_eq!(accepted(&policy), 0);
}

#[test]
fn single_pass_events_reject_cross_variant_fields_and_keep_tag_order_irrelevant() {
    use crate::Frame;
    use serde_json::{from_str, json, to_value};
    let names = [
        "mail",
        "rcpt",
        "data",
        "end_of_data",
        "rset",
        "noop",
        "quit",
        "reply",
        "disconnect",
        "finish",
        "summary",
    ];
    for name in names {
        for mask in 0..8 {
            let mut frame = json!({"type": name});
            for (bit, key) in ["recipient_index", "smtp_code", "reply_to"]
                .iter()
                .enumerate()
            {
                if mask & (1 << bit) != 0 {
                    frame[key] = json!(1);
                }
            }
            let valid = match name {
                "reply" => mask == 2 || mask == 6,
                "rcpt" => mask == 1,
                "finish" | "summary" => false,
                _ => mask == 0,
            };
            let decoded = from_str::<Frame>(&frame.to_string());
            assert_eq!(decoded.is_ok(), valid, "{frame}");
            if let Ok(decoded) = decoded {
                assert_eq!(to_value(decoded).unwrap(), frame);
            }
        }
    }
    for raw in [
        r#"{"type":"reply","smtp_code":250,"reply_to":null}"#,
        r#"{"type":"rcpt","recipient_index":null}"#,
        r#"{"type":"data","recipient_index":null}"#,
        r#"{"type":0}"#,
        r#"{"type":{"mail":null}}"#,
        r#"["mail"]"#,
    ] {
        assert!(from_str::<Frame>(raw).is_err(), "{raw}");
    }
    assert!(matches!(
        from_str::<Frame>(r#"{"smtp_code":250,"reply_to":0,"type":"reply"}"#).unwrap(),
        Frame::Reply {
            smtp_code: 250,
            reply_to: Some(0)
        }
    ));
}

#[test]
fn changing_the_projection_and_tally_only_redirects_the_named_counters() {
    let source = SOURCE
        .replace("count: :accepted", "count: :final_permanent_failures")
        .replace("tally: :rcpt_accepted", "tally: :rcpt_blocked");
    let policy = Policy::compile(&source).unwrap();
    let report = exchange::diagnose(framed::trace_rows(PARTIAL, TRACE).unwrap(), &policy).unwrap();
    assert_eq!(report.totals.accepted, 0);
    assert_eq!(report.totals.final_permanent_failures, 1);
    let summary = report.exchange_summary.unwrap();
    assert_eq!((summary.rcpt_accepted, summary.rcpt_blocked), (0, 1));
    assert_eq!(summary.transactions[0].outcome, Outcome::Accepted);
    assert_eq!(summary.submitted_recipients, 1);

    let captured = capture::diagnose(CAPTURE, &policy).unwrap();
    assert_eq!(captured.totals.accepted, 0);
    assert_eq!(captured.totals.final_permanent_failures, 2);
    assert!(captured.exchange_summary.is_none());
}

#[test]
fn generated_counters_are_one_to_one_and_ordered() {
    use crate::oracle::bank;
    bank(SOURCE, "count", super::Counts::apply);
    bank(SOURCE, "tally", super::ExchangeSummary::apply);
}

#[test]
fn each_connection_settles_its_own_envelopes_once_with_absolute_indexes() {
    use serde_json::{Value, json};
    let mut trace: Value = serde_json::from_str(PARTIAL).unwrap();
    let accepted = trace["connections"][0].clone();
    let rejected = json!({"events":[{"type":"mail"},{"type":"reply","smtp_code":550}]});
    let mut retry = rejected.clone();
    retry["pipelining"] = true.into();
    retry["events"]
        .as_array_mut()
        .unwrap()
        .extend(accepted["events"].as_array().unwrap().iter().cloned());
    trace["connections"] = json!([rejected, accepted, {"events":[]}, retry]);
    let policy = changed(
        ":summary, :state.accepted, flow: :submitted",
        ":summary, :state.accepted, flow: :submitted, tally: :resets",
    );
    for (rules, projected) in [(compiled(), 0), (&policy, 2)] {
        let rows = framed::trace_rows(&trace.to_string(), TRACE).unwrap();
        let report = exchange::diagnose(rows, rules).unwrap();
        let s = report.exchange_summary.unwrap();
        assert_eq!(
            (
                report.totals.accepted,
                s.submitted_recipients,
                s.partially_accepted
            ),
            (2, 2, 2)
        );
        assert_eq!(
            (s.recovered, s.resets, s.transactions.len()),
            (1, projected, 4)
        );
        assert_eq!(s.transactions[1].recovered_after_transaction_index, None);
        assert_eq!(s.transactions[3].recovered_after_transaction_index, Some(2));
    }
}

#[test]
fn replacing_an_envelope_is_not_the_end_of_the_input() {
    let policy = changed(
        ":cause.begin, issue: :incomplete_envelope",
        ":cause.begin, next: :aborted",
    );
    let text = r#"{"schema_version":1,"kind":"smtp_exchange_trace","connections":[{"events":[
        {"type":"mail"},{"type":"reply","smtp_code":250},
        {"type":"mail"},{"type":"reply","smtp_code":250}
    ]}]}"#;
    for (rules, old) in [
        (compiled(), Outcome::Incomplete),
        (&policy, Outcome::Aborted),
    ] {
        let rows = framed::trace_rows(text, TRACE).unwrap();
        let report = exchange::diagnose(rows, rules).unwrap();
        let s = report.exchange_summary.unwrap();
        assert_eq!(s.transactions.len(), 2);
        assert_eq!(s.transactions[0].outcome, old);
        assert_eq!(s.transactions[1].outcome, Outcome::Incomplete);
    }
}
