use super::*;

#[test]
fn prepared_handles_are_connection_local_and_reset_is_not_close() {
    let r = diagnose(PREPARED).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    assert!(r.scope_sha256.is_none() && r.counters.is_none() && r.incomplete.is_none());
    assert!(r.observations[0].events.is_none());
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.completed_prepares, s.linked_executes), (2, 3));
    assert_eq!((s.commands, s.open_commands), (10, 0));
    assert_eq!(s.by_request[&Request::StmtSendLongData], 2);
    let cmds = &r.observations[0].exchange.as_ref().unwrap().commands;
    let info = cmds[0].preparation.as_ref().unwrap();
    assert_eq!((info.ok_index, info.parameters, info.columns), (1, 1, 1));
    assert_eq!(cmds[0].end_index, Some(5));
    for j in [1, 3, 6, 9] {
        assert_eq!(cmds[j].outcome, Outcome::NoResponseExpected);
        assert_eq!(cmds[j].end_index, None);
        assert!(cmds[j].parts.is_empty());
    }
    assert_eq!(cmds[2].request, Request::StmtReset);
    assert_eq!(cmds[2].end_index, Some(8));
    for c in &cmds[1..7] {
        assert_eq!(c.prepare_index, Some(0));
    }
    for c in &cmds[8..] {
        assert_eq!(c.prepare_index, Some(19));
    }
    let p = &cmds[4].parts[0];
    assert_eq!(
        (p.format, p.columns, p.rows),
        (Some(Format::Binary), Some(1), 1)
    );
    assert_eq!((p.metadata_end_index, p.end_index), (Some(13), Some(15)));
    assert_eq!(p.terminator, Some(Terminator::Eof));
    assert!(p.status.unwrap().in_trans && p.status.unwrap().autocommit);
}

#[test]
fn failed_prepare_close_and_a_second_socket_never_supply_an_identity() {
    let mut input = trace(
        true,
        json!([
            {"type":"stmt_prepare"},{"type":"error","errno":1064,"sqlstate_bucket":"42000"},
            {"type":"stmt_execute","statement_id":7},{"type":"error","errno":1243,"sqlstate_bucket":"other"},
            {"type":"stmt_prepare"},{"type":"prepare_ok","statement_id":7,"parameters":0,"columns":0},
            {"type":"stmt_execute","statement_id":7},{"type":"ok","status_flags":2}
        ]),
    );
    input["connections"].as_array_mut().unwrap().push(json!({
        "deprecate_eof":true,"events":[
            {"type":"stmt_execute","statement_id":7},{"type":"ok","status_flags":1},
            {"type":"stmt_close","statement_id":7}
        ]
    }));
    let r = read(&input);
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.linked_executes, s.unmatched_statement_requests), (1, 3));
    assert_eq!((s.entered_transaction, s.left_transaction), (0, 0));
    assert_eq!(r.assessment, Assessment::Gaps);
    assert_eq!(r.gap_connection_indexes, [0, 1]);
    let first = r.observations[0].exchange.as_ref().unwrap();
    assert_eq!(first.unmatched_statement_indexes, [2]);
    assert_eq!(first.commands[1].prepare_index, None);
    assert_eq!(first.commands[1].outcome, Outcome::Error);
    assert_eq!(first.commands[3].prepare_index, Some(4));
    let other = r.observations[1].exchange.as_ref().unwrap();
    assert_eq!(other.unmatched_statement_indexes, [0, 2]);
    assert_eq!(other.commands[0].outcome, Outcome::Completed);
    let closed = diagnose(PENDING).unwrap();
    let x = closed.observations[2].exchange.as_ref().unwrap();
    assert_eq!(x.unmatched_statement_indexes, [3]);
    assert_eq!(x.commands[2].prepare_index, None);
    assert_eq!(x.commands[2].end_index, Some(4));
    assert_eq!(x.commands[3].end_index, Some(6));
}

#[test]
fn trailing_ok_empty_set_and_metadata_end_are_three_different_boundaries() {
    let r = diagnose(MULTIPLE).unwrap();
    let s = r.exchange_summary.unwrap();
    assert_eq!((s.multi_part_commands, s.multi_result_set_commands), (3, 2));
    assert_eq!(
        (r.totals.result_sets, r.totals.command_ok, r.totals.rows),
        (5, 2, 4)
    );
    assert_eq!(
        (s.status_samples, s.in_trans_samples, s.autocommit_samples),
        (7, 1, 5)
    );
    let x = r.observations[0].exchange.as_ref().unwrap();
    let cmd = &x.commands[1];
    assert_eq!(
        (cmd.request_index, cmd.end_index, cmd.parts.len()),
        (3, Some(13), 3)
    );
    let p = &cmd.parts;
    assert_eq!(p[0].rows, 2);
    assert_eq!(p[1].columns, Some(2));
    assert_eq!(p[1].rows, 0);
    assert_eq!(p[2].format, None);
    for (j, part) in p.iter().enumerate() {
        assert_eq!(part.status.unwrap().more_results, j < 2);
        assert!(part.metadata_end_index.is_none());
        assert_eq!(part.terminator, Some(Terminator::Ok));
    }
    assert_eq!(x.commands[3].parts[0].format, None);
    assert_eq!(x.commands[3].parts[1].format, Some(Format::Text));
    let classic = &r.observations[1].exchange.as_ref().unwrap().commands[0];
    assert_eq!(classic.parts.len(), 2);
    assert_eq!(classic.parts[0].metadata_end_index, Some(3));
    assert_eq!(classic.parts[0].status.unwrap().event_index, 4);
    assert_eq!(classic.parts[0].terminator, Some(Terminator::Eof));
    assert_eq!(classic.parts[1].status.unwrap().event_index, 9);
}

#[test]
fn each_possible_capture_stop_requires_the_exact_remaining_reply() {
    use Awaiting::*;
    use gewyvern::evidence::mysql::diagnose_with_client_completed;
    for (fixture_text, socket, complete_at) in [
        (PREPARED, 0, &[5, 6, 8, 9, 15, 17, 18, 20, 22, 23][..]),
        (MULTIPLE, 0, &[2, 13, 14, 20][..]),
        (MULTIPLE, 1, &[9][..]),
        (RECOVERY, 0, &[1, 3, 5, 14, 16, 17, 19, 21, 23][..]),
        (RECOVERY, 1, &[1, 4, 6][..]),
    ] {
        let mut v = fixture(fixture_text);
        v["connections"] = json!([v["connections"][socket]]);
        let events = v["connections"][0]["events"].take();
        let events = events.as_array().unwrap();
        let mut replies = 0;
        for (i, event) in events.iter().enumerate() {
            v["connections"][0]["events"] = json!(&events[..=i]);
            if complete_at.contains(&i)
                && event["type"] != "stmt_close"
                && event["type"] != "stmt_send_long_data"
            {
                replies += 1;
            }
            let r = diagnose_with_client_completed(&v.to_string(), replies).unwrap();
            assert_eq!(
                r.completion_check.as_ref().unwrap().observed_completed,
                replies,
                "{i}"
            );
            let cmd = r.observations[0]
                .exchange
                .as_ref()
                .unwrap()
                .commands
                .last()
                .unwrap();
            if complete_at.contains(&i) {
                assert_eq!(r.assessment, Assessment::Observed, "{i}");
                assert!(cmd.awaiting.is_none());
                assert_eq!(cmd.end_index.unwrap_or(cmd.request_index), i);
            } else {
                assert_eq!(r.assessment, Assessment::Gaps, "{i}");
                assert_eq!(cmd.outcome, Outcome::Pending);
                assert!(cmd.end_index.is_none());
                assert!(cmd.awaiting.is_some());
                assert_eq!(r.exchange_summary.as_ref().unwrap().open_commands, 1);
                if fixture_text == PREPARED && i < 5 {
                    let expected = [Reply, ParameterDef, ParameterEnd, ColumnDef, MetadataEnd];
                    assert_eq!(cmd.awaiting, Some(expected[i]));
                    assert_eq!(r.exchange_summary.as_ref().unwrap().completed_prepares, 0);
                }
            }
        }
    }
    let r = diagnose(PENDING).unwrap();
    assert_eq!(r.gap_connection_indexes, [0, 1, 2, 3]);
    for (i, stage) in [(0, NextResult), (1, MetadataEnd), (3, RowOrEnd)] {
        let cmd = &r.observations[i].exchange.as_ref().unwrap().commands[0];
        assert_eq!(cmd.awaiting, Some(stage));
    }
}

#[test]
fn contradictory_tags_cannot_slide_onto_an_adjacent_result_or_handle() {
    for (text, i, event) in [
        (PREPARED, 1, json!({"type":"ok","status_flags":2})),
        (PREPARED, 2, json!({"type":"column_def"})),
        (PREPARED, 3, json!({"type":"eof","status_flags":2})),
        (
            PREPARED,
            6,
            json!({"type":"stmt_send_long_data","statement_id":71564801,"parameter":1}),
        ),
        (PREPARED, 7, json!({"type":"ok","status_flags":2})),
        (PREPARED, 8, json!({"type":"ok","status_flags":10})),
        (PREPARED, 8, json!({"type":"result_start","columns":1})),
        (PREPARED, 13, json!({"type":"binary_row"})),
        (PREPARED, 14, json!({"type":"text_row"})),
        (PREPARED, 15, json!({"type":"ok","status_flags":3})),
        (PREPARED, 18, json!({"type":"stmt_close","statement_id":66})),
        (PREPARED, 19, json!({"type":"ok","status_flags":0})),
        (MULTIPLE, 4, json!({"type":"result_start","columns":0})),
        (MULTIPLE, 6, json!({"type":"metadata_end"})),
        (MULTIPLE, 8, json!({"type":"eof","status_flags":11})),
        (MULTIPLE, 9, json!({"type":"query"})),
        (MULTIPLE, 12, json!({"type":"ok","status_flags":2})),
        (MULTIPLE, 19, json!({"type":"binary_row"})),
        (RECOVERY, 2, json!({"type":"ok","status_flags":2})),
        (
            RECOVERY,
            14,
            json!({"type":"stmt_execute","statement_id":71564801}),
        ),
    ] {
        let mut v = fixture(text);
        v["connections"][0]["events"][i] = event;
        reject(&v);
    }
}
