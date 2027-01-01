use gewyvern::evidence::mysql::{Command, Outcome, Report, Status};

pub(super) const HELP: &str =
    "gewyvern evidence mysql --report REPORT.json [--client-completed N] [--json | --review-json]
  Read one capture-mysql v1 backend report or a separate, ordered
  mysql_classic_exchange_trace v1 file of content-free command/reply tags.
  Only traces link prepared statements, multiple results and status flags.
  ERR has no transaction status. Later replies do not prove a rollback.
  --client-completed N: ordered trace only. Count terminal command replies
  including ERR, not result parts, close or long data. A difference is not a loss count.
  No capture, database connection, runtime configuration or state writes.
  Exit 0: observed, including errors; 3: gaps or no observations; 2: input error.";

pub(super) const EXPECTED: &str =
    "expected a capture-mysql v1 report or a mysql_classic_exchange_trace v1 tag sequence";
pub(super) const EVENT_ERROR: &str = "inconsistent MySQL event or response order";

fn state(sample: Option<Status>) -> String {
    sample.map_or_else(
        || "unobserved".into(),
        |s| {
            format!(
                "@{} IN_TRANS={} AUTOCOMMIT={}",
                s.event_index, s.in_trans, s.autocommit
            )
        },
    )
}

fn command(i: usize, cmd: &Command) {
    let prep = cmd
        .prepare_index
        .map_or_else(String::new, |p| format!(" prepare@{p}"));
    let pending = cmd
        .awaiting
        .map_or_else(String::new, |p| format!(" awaiting {p:?}"));
    let parts = cmd
        .parts
        .iter()
        .enumerate()
        .filter(|(j, _)| cmd.parts.len() <= 5 || *j < 4 || j + 1 == cmd.parts.len())
        .map(|(j, p)| {
            let end = p
                .terminator
                .map_or_else(|| "open".into(), |t| format!("{t:?}"));
            let rows = p
                .format
                .map_or_else(String::new, |f| format!("{f:?}({})/", p.rows));
            let more = if p.status.is_some_and(|s| s.more_results) {
                "+more"
            } else {
                ""
            };
            let skipped = if j > 4 { " ..." } else { "" };
            format!("{skipped} @{}:{rows}{end}{more}", p.start_index)
        })
        .collect::<String>();
    println!(
        "  connections[{i}].events[{}] {:?}{prep}: {:?}{pending}{parts}",
        cmd.request_index, cmd.request, cmd.outcome
    );
}

fn examples(report: &Report) {
    let rows = report.observations.iter().enumerate();
    let errors = rows
        .clone()
        .flat_map(|(i, row)| row.links.errors.iter().map(move |e| (i, e)));
    for (i, e) in errors.take(8) {
        let success = e
            .next_success_index
            .map_or_else(|| "unobserved".into(), |n| format!("@{n}"));
        let flags = if let Some(pos) = e.position {
            format!(
                "; request@{} part[{}]; surrounding status: {} -> {}",
                pos.request_index,
                pos.part_index,
                state(e.previous_status),
                state(e.next_status)
            )
        } else {
            String::new()
        };
        println!(
            "  connections[{i}].events[{}] {:?} ERR {}/{}; later success: {success}{flags}",
            e.event_index, e.phase, e.errno, e.sqlstate_bucket
        );
    }
    let commands = rows
        .filter_map(|(i, row)| row.exchange.as_ref().map(|x| (i, x)))
        .flat_map(|(i, x)| x.commands.iter().map(move |c| (i, c)));
    // Keep open replies visible even after a long run of completed errors.
    let selected = super::preview::varied(commands, [8; 4], |(_, cmd)| {
        let level = match cmd.outcome {
            Outcome::Pending => 0,
            Outcome::Error => 1,
            _ if cmd.parts.len() > 1 => 2,
            _ => 3,
        };
        (level, (cmd.outcome, cmd.awaiting))
    });
    for (i, cmd) in selected.take(8) {
        command(i, cmd);
    }
}

pub(super) fn render(report: &Report) {
    let label = super::verdict(&report.assessment, "no events observed", "gaps");
    let t = &report.totals;
    println!("MySQL Classic evidence: {label}");
    println!(
        "  Connections: {}; events: {}; rows: {}; complete result sets: {}; standalone OKs: {}",
        report.connections, t.events, t.rows, t.result_sets, t.command_ok
    );
    let auth = t.backend.as_ref().map_or_else(String::new, |b| {
        format!(" ({} authentication)", b.authentication_errors)
    });
    println!(
        "  Errors: {}{auth}; SQLSTATE buckets: {:?}; with later success: {}",
        t.errors, t.errors_by_sqlstate, t.errors_with_later_success
    );
    if let Some(s) = &report.exchange_summary {
        println!(
            "  Ordered trace: {} commands, {} open; prepared: {}; linked executes: {}; unmatched statement requests: {}",
            s.commands,
            s.open_commands,
            s.completed_prepares,
            s.linked_executes,
            s.unmatched_statement_requests
        );
        if let Some(check) = &report.completion_check {
            super::comparison(check, "terminal MySQL command replies including ERR");
            let one_way = report
                .observations
                .iter()
                .filter_map(|row| row.exchange.as_ref())
                .flat_map(|x| &x.commands)
                .filter(|cmd| cmd.outcome == Outcome::NoResponseExpected)
                .count();
            if one_way != 0 {
                println!(
                    "  No reply expected: {one_way}. These commands are neither acknowledged nor pending."
                );
            }
        }
        if s.open_commands != 0 {
            println!(
                "  Open commands lack a terminal reply. An intermediate result is not a completion."
            );
        }
        println!(
            "  Multi-part commands: {}; with multiple complete sets: {}; errors after MORE_RESULTS: {}",
            s.multi_part_commands, s.multi_result_set_commands, s.errors_after_more
        );
        println!(
            "  Status samples: {}; IN_TRANS: {}; AUTOCOMMIT: {}; observed transaction entries/exits: {}/{}",
            s.status_samples,
            s.in_trans_samples,
            s.autocommit_samples,
            s.entered_transaction,
            s.left_transaction
        );
    } else if let Some(b) = &t.backend {
        println!(
            "  Backend only: {} NULL, {} empty. No request, prepared statement, multi-result or transaction status evidence.",
            b.null_rows, b.empty_rows
        );
    }
    examples(report);
    super::preview::framed_gaps(report);
    for (i, trace) in report
        .gap_connection_indexes
        .iter()
        .filter_map(|&i| {
            let trace = report.observations[i].exchange.as_ref()?;
            (!trace.unmatched_statement_indexes.is_empty()).then_some((i, trace))
        })
        .take(4)
    {
        for j in trace.unmatched_statement_indexes.iter().take(3) {
            println!("  connections[{i}].events[{j}]: no matching preparation (gap)");
        }
    }
    println!(
        "  ERR has no transaction status. Later replies do not prove COMMIT, ROLLBACK or retry. Use --json for all indexes."
    );
}
