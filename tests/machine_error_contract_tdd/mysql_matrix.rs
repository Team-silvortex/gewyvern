//! A full batch per reply shape, crossing row format, EOF mode and all
//! combinations of transaction/autocommit bits before and after a result.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    TwoSets,
    OkThenSet,
    ErrorInRows,
    ErrorInsteadOfSet,
    TwoSetsThenOk,
    SetThenOk,
    MissingNext,
    MissingEnd,
}
use Shape::*;

struct Case {
    row: Value,
    request: usize,
    first_end: usize,
    flags: u16,
    after: u16,
    next: Option<usize>,
}

fn case(shape: Shape, bits: u16) -> Case {
    let binary = bits & 1 != 0;
    let modern = bits & 2 != 0;
    let flags = (bits >> 2) & 3;
    let after = bits >> 4;
    let row = if binary { "binary_row" } else { "text_row" };
    let marker = if modern { "ok" } else { "eof" };
    let mut e = Vec::new();
    if binary {
        e.push(json!({"type":"stmt_prepare"}));
        e.push(json!({"type":"prepare_ok","statement_id":7229185,"parameters":0,"columns":0}));
        e.push(json!({"type":"stmt_execute","statement_id":7229185}));
    } else {
        e.push(json!({"type":"query"}));
    }
    let request = e.len() - 1;
    let rows = |e: &mut Vec<Value>, n| {
        e.push(json!({"type":"result_start","columns":1}));
        e.push(json!({"type":"column_def"}));
        if !modern {
            e.push(json!({"type":"metadata_end"}));
        }
        e.extend(std::iter::repeat_n(json!({"type":row}), n));
    };
    if shape == OkThenSet {
        e.push(json!({"type":"ok","status_flags":flags | 8}));
    } else {
        rows(&mut e, usize::from(after));
        e.push(json!({"type":marker,"status_flags":flags | 8}));
    }
    let first_end = e.len() - 1;
    let err = json!({"type":"error","errno":1064,"sqlstate_bucket":"42000"});
    match shape {
        TwoSets | OkThenSet => {
            rows(&mut e, 0);
            e.push(json!({"type":marker,"status_flags":after}));
        }
        TwoSetsThenOk => {
            rows(&mut e, 2);
            e.push(json!({"type":marker,"status_flags":after | 8}));
            e.push(json!({"type":"ok","status_flags":after}));
        }
        SetThenOk => e.push(json!({"type":"ok","status_flags":after})),
        ErrorInRows => {
            rows(&mut e, 2);
            e.push(err);
        }
        ErrorInsteadOfSet => e.push(err),
        MissingNext => {}
        MissingEnd => rows(&mut e, 1),
    }
    let next = if matches!(shape, MissingNext | MissingEnd) {
        None
    } else {
        e.push(json!({"type":"query"}));
        e.push(json!({"type":"ok","status_flags":after}));
        Some(e.len() - 1)
    };
    Case {
        row: json!({"deprecate_eof":modern,"events":e}),
        request,
        first_end,
        flags,
        after,
        next,
    }
}

fn check_status(status: &Value, flags: u16) {
    assert_eq!(status["in_trans"], flags & 1 != 0);
    assert_eq!(status["autocommit"], flags & 2 != 0);
    assert_eq!(status["more_results"], flags & 8 != 0);
}

#[test]
fn every_reply_shape_preserves_command_ownership_and_independent_status_bits() {
    let sandbox = Sandbox::new("mysql-matrix");
    for shape in [
        TwoSets,
        OkThenSet,
        ErrorInRows,
        ErrorInsteadOfSet,
        TwoSetsThenOk,
        SetThenOk,
        MissingNext,
        MissingEnd,
    ] {
        let cases = (0..64).map(|bits| case(shape, bits)).collect::<Vec<_>>();
        let input = json!({
            "schema_version":1,"kind":"mysql_classic_exchange_trace",
            "connections":cases.iter().map(|c| &c.row).collect::<Vec<_>>()
        });
        fs::write(sandbox.path("private-report"), input.to_string()).unwrap();
        let out = report(&sandbox, true);
        let pending = matches!(shape, MissingNext | MissingEnd);
        assert_eq!(
            out.status.code(),
            Some(if pending { 3 } else { 0 }),
            "{shape:?}"
        );
        assert!(out.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&out.stdout).contains("7229185"));
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["connections"], 64);
        let s = &v["exchange_summary"];
        assert_eq!(s["linked_executes"], 32);
        assert_eq!(
            s["multi_result_set_commands"],
            if matches!(shape, TwoSets | TwoSetsThenOk) {
                64
            } else {
                0
            }
        );
        for (i, c) in cases.iter().enumerate() {
            let obs = &v["observations"][i];
            let commands = &obs["exchange"]["commands"];
            let cmd = &commands[usize::from(c.request != 0)];
            assert_eq!(cmd["request_index"], c.request);
            let parts = &cmd["parts"];
            assert_eq!(parts[0]["end_index"], c.first_end);
            check_status(&parts[0]["status"], c.flags | 8);
            let Some(next) = c.next else {
                assert_eq!(cmd["outcome"], "pending");
                assert_eq!(
                    cmd["awaiting"],
                    if shape == MissingNext {
                        "next_result"
                    } else {
                        "row_or_end"
                    }
                );
                assert!(cmd["end_index"].is_null());
                assert_eq!(v["gap_connection_indexes"][i], i);
                continue;
            };
            assert_eq!(cmd["end_index"], next - 2);
            let last = commands.as_array().unwrap().last().unwrap();
            assert_eq!(last["request_index"], next - 1);
            assert_eq!(last["end_index"], next);
            check_status(&obs["last_observed_status"], c.after);
            if matches!(shape, ErrorInRows | ErrorInsteadOfSet) {
                assert_eq!(cmd["outcome"], "error");
                assert!(parts[1]["status"].is_null());
                let err = &obs["errors"][0];
                assert_eq!(err["request_index"], c.request);
                assert_eq!(err["part_index"], 1);
                assert_eq!(err["previous_status"]["event_index"], c.first_end);
                assert_eq!(err["next_status"]["event_index"], next);
                assert_eq!(err["next_success_index"], next);
            } else {
                assert_eq!(cmd["outcome"], "completed");
                assert_eq!(
                    parts.as_array().unwrap().len(),
                    if shape == TwoSetsThenOk { 3 } else { 2 }
                );
                check_status(
                    &parts[1]["status"],
                    c.after | if shape == TwoSetsThenOk { 8 } else { 0 },
                );
            }
        }
    }
    assert_runtime_roots_absent(&sandbox);
}
