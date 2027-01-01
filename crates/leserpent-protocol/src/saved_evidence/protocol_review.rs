//! One-shot local review shared by the CLI and desktop. A portable summary
//! never authorizes opening another file or running the protocol reader.
pub use gewyvern_evidence::Assessment;
use gewyvern_evidence::review::{COMPARISON_UNAVAILABLE, MAX_BYTES, secondary_flag};
pub use gewyvern_evidence::review::{Coverage, PROTOCOLS, Review};
use serde::Serialize;
use silvortex_bounded_io::{
    process::{OutputLimits, run_command_output},
    read_bounded_utf8_regular_file,
};
use std::{env, path::Path, process::Command, time::Duration};

pub const USAGE: &str = "leserpent [--json] evidence review SUMMARY.json
  Open a saved gewyvern evidence --review-json result without recomputing.
  leserpent [--json] evidence diagnose PROTOCOL --report REPORT.json [--client-completed N]
  leserpent [--json] evidence diagnose dns [--udp EXPORT.json [--status STATUS.json]] [--tcp REPORT.json]
  Use the companion gewyvern reader and its protocol-specific --client-* counts.
  Offline only. Exit 0: observed, 3: gaps or no observations, 2: unavailable or invalid input.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Saved,
    Recomputed,
}

#[derive(Debug, Serialize)]
pub struct Readback {
    pub schema_version: u8,
    pub origin: Origin,
    pub review: Review,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    ReaderUnavailable,
    ComparisonUnavailable,
    InvalidInput,
    ReadFailed,
}

pub fn read(args: &[String]) -> Result<Readback, Error> {
    let (origin, review) = match args {
        [verb, path] if verb == "review" && valid_path(path) => {
            let raw = read_bounded_utf8_regular_file(Path::new(path), MAX_BYTES as u64)
                .map_err(|_| Error::ReadFailed)?;
            (
                Origin::Saved,
                Review::decode(raw.as_bytes()).ok_or(Error::InvalidInput)?,
            )
        }
        [verb, request @ ..] if verb == "diagnose" => (Origin::Recomputed, diagnose(request)?),
        _ => return Err(Error::InvalidInput),
    };
    Ok(Readback {
        schema_version: 1,
        origin,
        review,
    })
}

fn valid_path(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('-') && !path.contains('\0')
}

#[derive(Default)]
struct Request<'a> {
    protocol: &'a str,
    report: bool,
    udp: bool,
    status: bool,
    tcp: bool,
    completed: Option<u64>,
    secondary: Option<u64>,
    timeouts: Option<u64>,
    retransmissions: Option<u64>,
}

impl<'a> Request<'a> {
    fn parse(args: &'a [String]) -> Option<Self> {
        let (protocol, options) = args.split_first()?;
        let (pairs, remainder) = options.as_chunks::<2>();
        if !PROTOCOLS.contains(&protocol.as_str()) || !remainder.is_empty() {
            return None;
        }
        let mut r = Self {
            protocol,
            ..Self::default()
        };
        let dns = protocol == "dns";
        for [flag, value] in pairs {
            let (flag, value) = (flag.as_str(), value.as_str());
            let path = match flag {
                "--report" if !dns => Some(&mut r.report),
                "--udp" if dns => Some(&mut r.udp),
                "--tcp" if dns => Some(&mut r.tcp),
                "--status" if dns => Some(&mut r.status),
                _ => None,
            };
            if let Some(slot) = path {
                if *slot || !valid_path(value) {
                    return None;
                }
                *slot = true;
                continue;
            }
            let slot = match flag {
                "--client-completed" => &mut r.completed,
                "--client-retransmissions" if dns => &mut r.retransmissions,
                "--client-timeouts" if dns => &mut r.timeouts,
                _ if Some(flag) == secondary_flag(protocol) => &mut r.secondary,
                _ => return None,
            };
            if slot.is_some()
                || value.len() > 20
                || (value.len() > 1 && value.starts_with('0'))
                || !value.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            *slot = Some(value.parse().ok()?);
        }
        (r.report
            || r.udp
            || (r.tcp
                && !r.status
                && r.completed.is_none()
                && r.timeouts.is_none()
                && r.retransmissions.is_none()))
        .then_some(r)
    }

    fn matches(&self, result: &Review) -> bool {
        if result.protocol != self.protocol
            || self.completed != result.completion.map(|c| c.client)
            || self.secondary != result.secondary.as_ref().map(|s| s.client)
        {
            return false;
        }
        match &result.coverage {
            Coverage::Connections { .. } => self.report,
            Coverage::Dns {
                udp,
                tcp_candidates,
                ..
            } => {
                self.udp == udp.is_some()
                    && self.tcp == tcp_candidates.is_some()
                    && self.status == udp.as_ref().is_some_and(|u| u.same_metadata.is_some())
                    && self.timeouts == udp.as_ref().and_then(|u| u.client_timeouts)
                    && self.retransmissions == udp.as_ref().and_then(|u| u.client_retransmissions)
            }
        }
    }
}

fn diagnose(args: &[String]) -> Result<Review, Error> {
    let request = Request::parse(args).ok_or(Error::InvalidInput)?;
    let bytes = serde_json::to_vec(args).map_err(|_| Error::InvalidInput)?;
    if bytes.len() > 16_384 {
        return Err(Error::InvalidInput);
    }
    let file = env::current_exe()
        .map_err(|_| Error::ReaderUnavailable)?
        .with_file_name(format!("gewyvern{}", env::consts::EXE_SUFFIX));
    if !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(Error::ReaderUnavailable);
    }
    // The sibling is selected by the installed layout, never PATH, the
    // working directory, an input record, or a model-supplied command.
    let output = run_command_output(
        Command::new(file)
            .args(["evidence", "review-stdio-v1"])
            .env_clear(),
        Some(&bytes),
        Duration::from_secs(10),
        OutputLimits::new(MAX_BYTES, 4096),
        "local protocol reader",
    )
    .map_err(|_| Error::ReadFailed)?;
    if output.status.code() == Some(2)
        && output.stdout.is_empty()
        && (request.completed.is_some() || request.secondary.is_some())
        && comparison_unavailable(&output.stderr)
    {
        return Err(Error::ComparisonUnavailable);
    }
    if !output.stderr.is_empty() {
        return Err(Error::ReadFailed);
    }
    Review::decode(&output.stdout)
        .filter(|r| output.status.code() == Some(r.exit_code()) && request.matches(r))
        .ok_or(Error::ReadFailed)
}

// Translate only the reader's machine code; never relay paths or free text.
fn comparison_unavailable(bytes: &[u8]) -> bool {
    #[derive(serde::Deserialize)]
    struct Response {
        schema_version: u8,
        ok: bool,
        error: Detail,
    }
    #[derive(serde::Deserialize)]
    struct Detail {
        code: String,
        exit_code: u8,
        category: String,
    }
    serde_json::from_slice::<Response>(bytes).is_ok_and(|r| {
        r.schema_version == 1
            && !r.ok
            && r.error.exit_code == 2
            && r.error.category == "input"
            && r.error.code == COMPARISON_UNAVAILABLE
    })
}

#[cfg(test)]
mod tests {
    use super::{Request, Review};
    use serde_json::json;

    // A valid reply to a different request must not satisfy this one.
    fn check_binding(doc: serde_json::Value, args: &[&str]) {
        let reply = Review::decode(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let args: Vec<_> = args.iter().map(|s| s.to_string()).collect();
        assert!(Request::parse(&args).unwrap().matches(&reply));
        for i in (3..args.len()).step_by(2) {
            let mut omitted = args.clone();
            omitted.drain(i..=i + 1);
            assert!(
                !Request::parse(&omitted).unwrap().matches(&reply),
                "{}",
                args[i]
            );
            if args[i].starts_with("--client-") {
                let mut changed = args.clone();
                changed[i + 1] = "19".into();
                assert!(
                    !Request::parse(&changed).unwrap().matches(&reply),
                    "{}",
                    args[i]
                );
            }
        }
    }

    #[test]
    fn optional_counts_are_bound_to_the_request_including_zero() {
        let reply = json!({
            "schema_version": 1, "kind": "protocol_review", "protocol": "kafka",
            "assessment": "gaps", "evidence": "observed",
            "completion": {"client": 4, "observed": 4},
            "secondary": {"unit": "acknowledged_batches", "client": 0, "observed": 1},
            "coverage": {"source": "connections", "connections": 1, "gap_connections": 0,
                         "incomplete": null, "comparable": true}
        });
        check_binding(
            reply.clone(),
            &[
                "kafka",
                "--report",
                "sample",
                "--client-completed",
                "4",
                "--client-acknowledged-batches",
                "0",
            ],
        );
        let other = [
            "nats",
            "--report",
            "sample",
            "--client-completed",
            "4",
            "--client-received-replies",
            "0",
        ]
        .map(String::from);
        let kafka = Review::decode(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert!(!Request::parse(&other).unwrap().matches(&kafka));
    }

    #[test]
    fn dns_sources_status_presence_and_context_must_match_even_on_gaps() {
        check_binding(
            json!({
                "schema_version": 1, "kind": "protocol_review", "protocol": "dns",
                "assessment": "gaps", "evidence": "gaps", "completion": null, "secondary": null,
                "coverage": {"source": "dns", "tcp_candidates": 0, "tcp_incomplete": false,
                    "udp": {"matched_pairs": 1, "query_only": 0, "response_only": 0,
                            "ambiguous_id": 0, "question_mismatch": 0, "incomplete": false,
                            "same_metadata": false, "client_timeouts": 0, "client_retransmissions": 3}}
            }),
            &[
                "dns",
                "--udp",
                "window",
                "--status",
                "restart",
                "--tcp",
                "frames",
                "--client-timeouts",
                "0",
                "--client-retransmissions",
                "3",
            ],
        );
    }
}
