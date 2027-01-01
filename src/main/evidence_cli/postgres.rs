use gewyvern::evidence::postgres::{Cycle, Ready, Report};

pub(super) const HELP: &str =
    "gewyvern evidence postgres --report REPORT.json [--client-completed N] [--json | --review-json]
  Read one capture-postgres v1 backend report or a separate, ordered
  postgres_v3_exchange_trace v1 file of content-free frontend/backend tags.
  Only exchange traces can associate Parse, Bind, Execute, Sync and replies.
  ReadyForQuery(E) is ready but still in a failed transaction.
  --client-completed N: ordered trace only. Count cycles closed by Ready,
  including errors. Not startup, statements or commits. A difference is not a loss count.
  No capture, database connection, runtime configuration or state writes.
  Exit 0: observed, including errors; 3: gaps or no observations; 2: input error.";

pub(super) const EXPECTED: &str =
    "expected a capture-postgres v1 report or a postgres_v3_exchange_trace v1 tag sequence";
pub(super) const EVENT_ERROR: &str = "inconsistent PostgreSQL message or response order";

fn ready(value: Option<Ready>) -> String {
    value.map_or_else(
        || "unobserved".into(),
        |r| format!("Ready({:?})@{}", r.state, r.event_index),
    )
}

fn cycle(i: usize, j: usize, group: &Cycle) {
    let sync = group
        .sync_index
        .map_or_else(String::new, |s| format!(", Sync@{s}"));
    let error = match (group.error_index, group.error_stage) {
        (Some(index), Some(stage)) => format!(", error@{index} during {stage:?} (by reply order)"),
        _ => String::new(),
    };
    let path = group
        .operations
        .iter()
        .take(8)
        .map(|op| format!("{:?}:{:?}", op.request, op.disposition))
        .collect::<Vec<_>>()
        .join(" ");
    let more = if group.operations.len() > 8 {
        " ..."
    } else {
        ""
    };
    println!(
        "  connections[{i}].cycles[{j}] {:?}: {} -> {}{sync}{error}; {path}{more}",
        group.status,
        ready(group.previous_ready),
        ready(group.ready)
    );
}

fn examples(report: &Report) {
    let rows = report.observations.iter().enumerate();
    let errors = rows
        .clone()
        .flat_map(|(i, row)| row.links.errors.iter().map(move |e| (i, e)));
    for (i, e) in errors.take(8) {
        let context = if e.previous_ready.is_none() {
            "before first Ready; no query association".into()
        } else {
            format!("{} -> {}", ready(e.previous_ready), ready(e.next_ready))
        };
        println!(
            "  connections[{i}].events[{}]: {} {context}",
            e.event_index, e.sqlstate_bucket
        );
    }
    let spans = rows
        .clone()
        .flat_map(|(i, row)| row.links.failed_intervals.iter().map(move |s| (i, s)));
    for (i, span) in spans.take(6) {
        println!(
            "  connections[{i}]: failed state from Ready(E)@{}, last E@{}; exit: {}",
            span.first_failed_ready_index,
            span.last_failed_ready_index,
            ready(span.left_at)
        );
    }
    // Bound terminal output by examples rather than the first few sockets.
    let groups = rows.flat_map(|(i, row)| {
        row.cycles
            .iter()
            .flatten()
            .enumerate()
            .map(move |(j, g)| (i, j, g))
    });
    let selected = super::preview::varied(groups, [8; 3], |(_, _, group)| {
        let level = match (group.ready, group.error_index) {
            (None, _) => 0,
            (_, Some(_)) => 1,
            _ => 2,
        };
        (level, group.status)
    });
    for (i, j, group) in selected.take(8) {
        cycle(i, j, group);
    }
}

pub(super) fn render(report: &Report) {
    let label = super::verdict(&report.assessment, "no events observed", "gaps");
    let t = &report.totals;
    println!("PostgreSQL v3 evidence: {label}");
    println!(
        "  Connections: {}; events: {}; DataRow: {}; notifications: {}",
        report.connections, t.events, t.data_rows, t.notifications
    );
    println!(
        "  Errors: {} ({} before first Ready); SQLSTATE buckets: {:?}",
        t.errors, t.before_first_ready_errors, t.errors_by_sqlstate
    );
    println!(
        "  Ready states: {:?}; transitions: {:?}",
        t.ready_by_state, t.transitions
    );
    println!(
        "  Failed-state intervals: {}; observed exits: {}. Ready(E) is still a failed transaction.",
        t.failed_intervals, t.left_failed_state
    );
    if let Some(summary) = &report.exchange_summary {
        println!(
            "  Ordered exchange trace: {} cycles, {} open; Sync with Ready: {}/{}; portal suspensions: {}",
            summary.cycles,
            summary.open_cycles,
            summary.syncs_with_ready,
            summary.syncs,
            summary.portal_suspensions
        );
        if let Some(check) = &report.completion_check {
            super::comparison(check, "cycles closed by ReadyForQuery, including errors");
        }
        if summary.open_cycles != 0 {
            println!(
                "  Open cycles have no matching Ready yet. This does not establish a timeout or a capture fault."
            );
        }
        println!(
            "  Extended errors: {} with Sync and Ready, {} missing Sync, {} awaiting Ready; inferred skipped: {}",
            summary.errors_with_sync_and_ready,
            summary.errors_without_sync,
            summary.errors_awaiting_ready,
            summary.inferred_skipped
        );
    } else {
        println!("  Backend only: frontend operations and Sync are not observed.");
        let tails = report.gap_connection_indexes.iter().filter_map(|&i| {
            report.observations[i]
                .unclosed_backend_event()
                .map(|(j, event)| (i, j, event))
        });
        for (i, j, event) in tails.take(4) {
            println!("  connections[{i}].events[{j}] {event:?}: no subsequent Ready observed.");
        }
    }
    examples(report);
    super::preview::framed_gaps(report);
    println!(
        "  State changes do not identify COMMIT or ROLLBACK. Use --json for all events and indexes."
    );
}
