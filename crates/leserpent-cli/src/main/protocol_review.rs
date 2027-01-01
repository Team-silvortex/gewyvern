use leserpent_cli::CliError;
use leserpent_protocol::saved_evidence::protocol_review::{
    Assessment, Coverage, Error, Origin, PROTOCOLS, USAGE, read,
};

pub(super) fn run(args: &[String], json: bool) -> Result<i32, CliError> {
    if matches!(args, [_, h] if h == "--help" || h == "-h") {
        println!("{USAGE}\n  Protocols: {}", PROTOCOLS.join(", "));
        return Ok(0);
    }
    let result = read(args).map_err(|err| match err {
        Error::ReaderUnavailable => CliError::Configuration(
            "install the matching gewyvern beside leserpent or use evidence review on a saved --review-json summary".into()),
        Error::ComparisonUnavailable => CliError::Usage(
            "this report cannot establish completed exchanges; omit the client counts or select a report with request associations".into()),
        Error::InvalidInput => CliError::Usage(format!("Invalid protocol review input.\n{USAGE}")),
        Error::ReadFailed => CliError::Protocol(
            "cannot verify this input; check the report type, client counts and local reader version".into()),
    })?;
    let r = &result.review;
    if json {
        let output = serde_json::to_string(&result)
            .map_err(|_| CliError::Protocol("cannot encode protocol review".into()))?;
        println!("{output}");
        return Ok(r.exit_code());
    }
    let origin = match result.origin {
        Origin::Saved => "saved summary, not recomputed",
        Origin::Recomputed => "recomputed from local files",
    };
    let verdict = |a| match a {
        Assessment::Observed => "observations found",
        Assessment::Gaps => "gaps",
        Assessment::NoObservations => "no observations",
    };
    let headline = if r.assessment != r.evidence {
        "counts differ"
    } else {
        verdict(r.assessment)
    };
    println!("{} ({origin}): {headline}", r.protocol);
    match &r.coverage {
        Coverage::Dns {
            udp,
            tcp_candidates,
            tcp_incomplete,
        } => {
            if let Some(u) = udp {
                println!(
                    "  UDP pairs: {}; query only: {}; reply only: {}; ambiguous IDs: {}; question mismatches: {}; incomplete: {}",
                    u.matched_pairs,
                    u.query_only,
                    u.response_only,
                    u.ambiguous_id,
                    u.question_mismatch,
                    u.incomplete
                );
                if let Some(same) = u.same_metadata {
                    println!("  UDP metadata matches: {same} (not a window identity check)");
                }
                for (label, n) in [
                    ("retransmissions", u.client_retransmissions),
                    ("timeouts", u.client_timeouts),
                ] {
                    if let Some(n) = n {
                        println!("  Client {label}: {n} (context only)");
                    }
                }
            }
            if let (Some(n), Some(incomplete)) = (tcp_candidates, tcp_incomplete) {
                println!("  TCP candidates: {n}; incomplete: {incomplete} (retry not established)");
            }
        }
        Coverage::Connections {
            connections,
            gap_connections,
            incomplete,
            comparable,
        } => {
            println!("  Connections: {connections}, with gaps: {gap_connections}");
            if let Some(incomplete) = incomplete {
                println!("  Capture incomplete: {incomplete}");
            }
            if !comparable {
                println!("  This input cannot establish completed exchanges.");
            }
        }
    }
    let counts = |label: &str, client: u64, observed: u64| {
        println!(
            "  {label}: client {client}, observed {observed}, difference {}",
            client.abs_diff(observed)
        );
    };
    if let Some(c) = r.completion {
        counts("Completed", c.client, c.observed);
    }
    if let Some(s) = &r.secondary {
        counts(&s.unit, s.client, s.observed);
    }
    if r.completion.is_some() || r.secondary.is_some() {
        println!(
            "  Before count differences: {}. Differences do not measure loss.",
            verdict(r.evidence)
        );
    }
    println!("  Observations are not proof of application success.");
    Ok(r.exit_code())
}
