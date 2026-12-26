//! Only saved observations from the earlier Linux campaign are projected.
//! Socket identities and scope are synthetic; no raw report is reconstructed.
use super::*;

fn expanded(case: &Value) -> Value {
    if let Some(repeats) = case["repeats"].as_u64() {
        let mut events = case["initial_events"].as_array().unwrap().clone();
        events.extend(std::iter::repeat_n(
            case["repeated_event"].clone(),
            repeats as usize,
        ));
        Value::Array(events)
    } else {
        case["events"].clone()
    }
}

#[test]
fn all_three_archived_trials_have_consistent_coverage_and_ordered_events() {
    let source = include_str!("../../docs/fixtures/gewyvern_mysql_cli_linux_x86_64_20261127.json");
    assert!(diagnose(source).is_err());
    let archive = fixture(source);
    let trials = archive["trials"].as_object().unwrap();
    let cases = archive["scenarios"].as_object().unwrap();
    assert_eq!((trials.len(), cases.len()), (3, 11));
    for trial in trials.values() {
        for (name, case) in cases {
            let mut v = fixture(BACKEND);
            let incomplete = case["exit_code_checked_by_test"] == 3;
            v["incomplete"] = json!(incomplete);
            v["counters"] = trial[name]["counters"].clone();
            v["connections"]
                .as_array_mut()
                .unwrap()
                .truncate(case["connections"].as_u64().unwrap() as usize);
            if case["connections"] == 1 {
                let row = &mut v["connections"][0];
                row["server_payload_segments"] = trial[name]["server_payload_segments"].clone();
                row["outcome"] = case["outcome"].clone();
                row["events"] = expanded(case);
            }
            let r = read(&v);
            assert_eq!(
                r.assessment,
                if incomplete {
                    Assessment::Gaps
                } else {
                    Assessment::Observed
                }
            );
            assert_eq!(r.incomplete, Some(incomplete));
            assert_eq!(json!(r.totals.events), case["event_count"]);
            assert!(r.exchange_summary.is_none());
            let b = r.totals.backend.unwrap();
            match name.as_str() {
                "mixed" => {
                    assert_eq!((r.totals.rows, b.null_rows, b.empty_rows), (6, 1, 1));
                    assert_eq!(b.authentication_errors, 0);
                    assert_eq!(r.totals.errors_with_later_success, 3);
                    for e in &r.observations[0].links.errors {
                        assert_eq!(e.next_success_index, Some(16));
                        assert_eq!((e.previous_status, e.next_status), (None, None));
                    }
                }
                "denied" => assert_eq!(b.authentication_errors, 1),
                "control-split" => assert_eq!(
                    r.observations[0].links.errors[0].next_success_index,
                    Some(3)
                ),
                "limit32" => assert_eq!(r.totals.command_ok, 30),
                "preexisting" => {
                    assert_eq!(r.connections, 0);
                    assert_eq!(r.counters.unwrap().unanchored_payload_packets, 2);
                }
                _ => {
                    assert_eq!(r.gap_connection_indexes, [0]);
                    assert_eq!(r.totals.events, 0);
                }
            }
        }
    }
}
