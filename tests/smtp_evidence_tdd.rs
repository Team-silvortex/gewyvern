use gewyvern::evidence::Assessment;
use gewyvern::evidence::smtp::{
    Event, Frame, InputError, Issue, Links, MAX_REPORT_BYTES, Outcome, RecipientOutcome, Report,
    diagnose,
};
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/fixtures/smtp-evidence-",
            $name,
            "-synthetic.json"
        ))
    };
}

#[path = "smtp_evidence_tdd/capture.rs"]
mod capture;
#[path = "smtp_evidence_tdd/envelopes.rs"]
mod envelopes;
#[path = "smtp_evidence_tdd/limits.rs"]
mod limits;
#[path = "smtp_evidence_tdd/turns.rs"]
mod turns;
#[path = "smtp_evidence_tdd/windows.rs"]
mod windows;

fn fixture(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

fn command(name: &str) -> Value {
    json!({"type":name})
}
fn rcpt(id: u32) -> Value {
    json!({"type":"rcpt", "recipient_index":id})
}
fn reply(code: u16) -> Value {
    json!({"type":"reply", "smtp_code":code})
}
fn anchored(code: u16, to: usize) -> Value {
    json!({"type":"reply", "smtp_code":code, "reply_to":to})
}
fn trace(row: Vec<Value>, pipeline: bool) -> Value {
    json!({"schema_version":1,"kind":"smtp_exchange_trace","connections":[{"pipelining":pipeline,"events":row}]})
}
fn envelope() -> Vec<Value> {
    vec![command("mail"), reply(250), rcpt(1), reply(250)]
}
fn ready() -> Vec<Value> {
    let mut events = envelope();
    events.extend([command("data"), reply(354)]);
    events
}
fn submitted(code: u16) -> Vec<Value> {
    let mut events = ready();
    events.extend([command("end_of_data"), reply(code)]);
    events
}
fn run(events: Vec<Value>, pipeline: bool) -> Report {
    read(&trace(events, pipeline).to_string())
}

fn links(event: &Event) -> &Links {
    let Event::Exchange { links, .. } = event else {
        panic!("not a trace")
    };
    links
}

fn read(text: &str) -> Report {
    let report = diagnose(text).unwrap();
    let Some(s) = report.exchange_summary.as_ref() else {
        return report;
    };
    let mut submitted = 0;
    let mut accepted = 0;
    for (ci, row) in report.observations.iter().enumerate() {
        for (i, event) in row.events.iter().enumerate() {
            let Event::Exchange {
                event_index,
                frame,
                links: l,
            } = event
            else {
                panic!()
            };
            assert_eq!(*event_index, i);
            if let Some(j) = l.command_event_index {
                assert!(i > j && matches!(frame, Frame::Reply { .. }));
                let cmd = links(&row.events[j]);
                assert_eq!(cmd.reply_event_index, Some(i));
                assert_eq!(cmd.transaction_index, l.transaction_index);
                assert_eq!(cmd.recipient_position, l.recipient_position);
            }
            if let Some(j) = l.reply_event_index {
                assert_eq!(links(&row.events[j]).command_event_index, Some(i));
            }
            if let Some(j) = l.transaction_index {
                let tx = &s.transactions[j];
                assert_eq!(tx.connection_index, ci);
                if let Some(k) = l.recipient_position {
                    let r = &tx.recipients[k];
                    assert!(r.command_event_index == i || r.reply_event_index == Some(i));
                }
            }
        }
    }
    for (index, tx) in s.transactions.iter().enumerate() {
        let row = &report.observations[tx.connection_index].events;
        assert_eq!(
            links(&row[tx.mail_event_index]).transaction_index,
            Some(index)
        );
        if tx.outcome == Outcome::Accepted {
            accepted += 1;
            assert_eq!(
                (tx.mail_code, tx.data_code, tx.final_code),
                (Some(250), Some(354), Some(250))
            );
            assert!(tx.data_reply_event_index.unwrap() < tx.end_of_data_event_index.unwrap());
            assert!(tx.end_of_data_event_index.unwrap() < tx.final_reply_event_index.unwrap());
            assert!(tx.recipients.iter().any(|r| r.submitted));
        }
        for (pos, r) in tx.recipients.iter().enumerate() {
            assert_eq!(
                links(&row[r.command_event_index]).recipient_position,
                Some(pos)
            );
            assert_eq!(
                r.submitted,
                tx.outcome == Outcome::Accepted && r.outcome == RecipientOutcome::Accepted
            );
            submitted += usize::from(r.submitted);
        }
    }
    assert_eq!(accepted, report.totals.accepted);
    assert_eq!(submitted, s.submitted_recipients);
    report
}
