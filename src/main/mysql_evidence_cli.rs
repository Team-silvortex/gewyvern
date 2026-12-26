use super::{Assessment, MachineError, emit, input, read_file, report_args};
use gewyvern::evidence::mysql::{
    Command, InputError, MAX_REPORT_BYTES, Outcome, Report, Status, diagnose,
};

pub(super) const HELP: &str = "gewyvern evidence mysql --report REPORT.json [--json]
  Read one capture-mysql v1 backend report or a separate, ordered
  mysql_classic_exchange_trace v1 file of content-free command/reply tags.
  Only traces link prepared statements, multiple results and status flags.
  ERR has no transaction status. Later replies do not prove a rollback.
  No capture, database connection, runtime configuration or state writes.
  Exit 0: observed, including errors; 3: gaps or no observations; 2: input error.";

pub(super) fn run(args: &[String]) -> Result<i32, MachineError> {
    let Some((path, json)) = report_args(args, "evidence_mysql_options_invalid", HELP)? else {
        return Ok(0);
    };
    let raw = read_file(
        path,
        MAX_REPORT_BYTES,
        "MySQL report",
        "evidence_mysql_read_failed",
    )?;
    let report = diagnose(&raw).map_err(|err| {
        let message = match err {
            InputError::TooLarge => format!("MySQL report exceeds {MAX_REPORT_BYTES} bytes"),
            InputError::InvalidReport => "expected a capture-mysql v1 report or a mysql_classic_exchange_trace v1 tag sequence".into(),
            InputError::InvalidConnection(i) => format!("inconsistent MySQL observations at connections[{i}]"),
            InputError::InvalidEvent(i, j) => format!("inconsistent MySQL event or response order at connections[{i}].events[{j}]"),
            InputError::InconsistentCoverage => "inconsistent MySQL coverage: check incomplete, counters and connection outcomes".into(),
        };
        input("evidence_mysql_report_invalid", message)
    })?;
    emit(
        &report,
        &report.assessment,
        json,
        "evidence_mysql_encode_failed",
        render,
    )
}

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
    let priority = |c: &Command| match c.outcome {
        Outcome::Pending => 0,
        Outcome::Error => 1,
        _ if c.parts.len() > 1 => 2,
        _ => 3,
    };
    for (i, cmd) in (0..=3)
        .flat_map(|rank| commands.clone().filter(move |(_, c)| priority(c) == rank))
        .take(8)
    {
        command(i, cmd);
    }
}

fn render(report: &Report) {
    let label = match report.assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps => "gaps; check coverage, missing preparations and open replies",
        Assessment::NoObservations => "no events observed",
    };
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
    if let Some(c) = &report.counters
        && report.incomplete == Some(true)
    {
        println!(
            "  TCP: {} unanchored, {} missing cookie, {} admission failures, {} invalid packets",
            c.unanchored_payload_packets, c.missing_cookie, c.admission_failures, c.invalid_packets
        );
    }
    for &i in report
        .gap_connection_indexes
        .iter()
        .filter(|&&i| {
            report.observations[i]
                .exchange
                .as_ref()
                .is_none_or(|t| !t.unmatched_statement_indexes.is_empty())
        })
        .take(4)
    {
        let row = &report.observations[i];
        if let Some(trace) = &row.exchange {
            for j in trace.unmatched_statement_indexes.iter().take(3) {
                println!("  connections[{i}].events[{j}]: no matching preparation (gap)");
            }
        } else {
            println!("  connections[{i}]: {} (gap)", row.outcome);
        }
    }
    println!(
        "  ERR has no transaction status. Later replies do not prove COMMIT, ROLLBACK or retry. Use --json for all indexes."
    );
}
