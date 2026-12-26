use super::*;

fn full(events: Vec<Value>) -> String {
    assert_eq!(events.len(), 256);
    let mut doc = trace(events, true);
    doc["connections"] = json!(vec![&doc["connections"][0]; 64]);
    doc.to_string()
}

fn recipient_window() -> String {
    let mut events = vec![command("mail")];
    events.extend((0..125).map(rcpt));
    events.extend([command("data"), reply(250)]);
    events.extend((0..125).map(|i| reply([250, 450, 550][i % 3])));
    events.extend([reply(354), command("end_of_data"), reply(250)]);
    full(events)
}

fn recovery_window() -> String {
    full(
        (0..32)
            .flat_map(|i| submitted(if i % 2 == 0 { 451 } else { 250 }))
            .collect(),
    )
}

#[test]
fn full_recipient_window_keeps_all_links_local_and_exact() {
    let r = read(&recipient_window());
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(r.totals.accepted, 64);
    let s = r.exchange_summary.unwrap();
    assert_eq!(
        (
            s.transactions.len(),
            s.partially_accepted,
            s.submitted_recipients
        ),
        (64, 64, 42 * 64)
    );
    assert_eq!(
        (s.rcpt_temporary_failures, s.rcpt_permanent_failures),
        (42 * 64, 41 * 64)
    );
    for (i, tx) in s.transactions.iter().enumerate() {
        assert_eq!(tx.connection_index, i);
        assert_eq!(tx.recipients.len(), 125);
        for (pos, rcpt) in tx.recipients.iter().enumerate() {
            assert_eq!(rcpt.command_event_index, pos + 1);
            assert_eq!(rcpt.reply_event_index, Some(128 + pos));
            assert_eq!(rcpt.submitted, pos % 3 == 0);
        }
    }
}

#[test]
fn full_recovery_window_does_not_carry_a_transaction_to_the_next_connection() {
    let r = read(&recovery_window());
    assert_eq!(r.assessment, Assessment::Observed);
    assert_eq!(
        (
            r.totals.ready_for_body,
            r.totals.accepted,
            r.totals.final_temporary_failures
        ),
        (2048, 1024, 1024)
    );
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.recovered, s.submitted_recipients), (1024, 1024));
    for (i, tx) in s.transactions.iter().enumerate() {
        assert_eq!(tx.connection_index, i / 32);
        assert_eq!(
            tx.recovered_after_transaction_index,
            (i % 2 == 1).then(|| i - 1)
        );
    }
}

#[test]
#[ignore = "local in-memory measurement, not a CI threshold"]
fn saved_window_profile() {
    for (name, text) in [
        ("partial", sample!("partial").to_owned()),
        ("recipients", recipient_window()),
        ("recovery", recovery_window()),
    ] {
        let read = || {
            drop(std::hint::black_box(
                diagnose(std::hint::black_box(&text)).unwrap(),
            ))
        };
        read();
        let mut times = [0; 21];
        for t in &mut times {
            let start = std::time::Instant::now();
            read();
            *t = start.elapsed().as_nanos();
        }
        times.sort_unstable();
        println!("{name} bytes={} median_ns={}", text.len(), times[10]);
    }
}
