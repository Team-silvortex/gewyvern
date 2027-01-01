use super::*;
use gewyvern::evidence::smtp::{compare_accepted_messages, diagnose_with_client_completed};

fn reconcile(text: &str, completed: u64, accepted: u64) {
    let r = diagnose_with_client_completed(text, completed).unwrap();
    let both = compare_accepted_messages(r, accepted).unwrap();
    assert_eq!(both.report.completion_check.unwrap().absolute_difference, 0);
    assert_eq!(both.message_acceptance_check.absolute_difference, 0);
    assert!(both.report.incomplete.is_none());
}

#[test]
fn pipelined_data_results_wait_for_a_complete_group_or_independent_link() {
    let input = fixture(sample!("recovery"));
    let events = input["connections"][0]["events"].as_array().unwrap();
    for i in 0..events.len() {
        let mut row = events[..=i].to_vec();
        // The 554 is linked at 7. The post-dot 451 at 20 is provisional
        // until the next envelope's DATA reply completes that group at 23.
        let attempts = [7, 23, 25].iter().filter(|&&at| at <= i).count();
        reconcile(
            &trace(row.clone(), true).to_string(),
            attempts as u64,
            u64::from(i >= 25),
        );
        if (20..23).contains(&i) {
            row[20]["reply_to"] = json!(16);
            reconcile(&trace(row, true).to_string(), 2, 0);
        }
    }
}

#[test]
fn closing_reply_requires_a_complete_group_or_witness_before_confirming_the_dot() {
    let doc = fixture(sample!("recovery"));
    let events = doc["connections"][0]["events"].as_array().unwrap();
    // The group starts with the dot at 16, then MAIL, RCPT and DATA.
    for (last, witness, completed, accepted) in [
        (20, None, 1, 0),
        (20, Some(16), 2, 0),
        (21, None, 1, 0),
        (21, Some(17), 2, 1),
        (21, Some(18), 1, 0),
        (22, None, 1, 0),
        (23, None, 3, 1),
    ] {
        let mut row = events[..=last].to_vec();
        row[20] = reply(250);
        row[last] = match witness {
            Some(index) => anchored(421, index),
            None => reply(421),
        };
        reconcile(&trace(row, true).to_string(), completed, accepted);
    }
}

#[test]
fn full_windows_count_messages_not_recipient_slots_or_failed_attempts() {
    reconcile(&recipient_window(), 64, 64);
    reconcile(&recovery_window(), 2048, 1024);
}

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
