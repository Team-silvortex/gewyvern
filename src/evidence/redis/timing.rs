use super::{
    BTreeMap, Connection, Deserialize, Deserializer, MAP_CAPACITY, Reply, Serialize, present,
};
use crate::export::observations::bounded;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sample {
    reply_index: usize,
    command: String,
    elapsed_ns: u64,
}

fn samples<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<Sample>>, D::Error> {
    bounded::<_, _, 8>(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedTiming {
    status: String,
    #[serde(default, deserialize_with = "present")]
    reason: Option<String>,
    #[serde(default, deserialize_with = "samples")]
    samples: Option<Vec<Sample>>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Timing {
    Measured,
    Unavailable { reason: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct Association {
    pub command: String,
    pub elapsed_ns: u64,
}

#[derive(Debug, Serialize)]
pub struct TimingSummary {
    pub measured_connections: usize,
    pub unavailable_connection_indexes: Vec<usize>,
    pub unavailable_by_reason: BTreeMap<String, usize>,
    pub uncorrelated_replies: usize,
    pub percentile_method: &'static str,
    pub elapsed_ns: Distribution,
    pub by_command: BTreeMap<String, Distribution>,
}

#[derive(Debug, Serialize)]
pub struct Distribution {
    pub samples: usize,
    pub error_replies: usize,
    pub p50_ns: Option<u64>,
    pub p95_ns: Option<u64>,
    pub p99_ns: Option<u64>,
    pub slowest: Option<Located>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Located {
    pub connection_index: usize,
    pub reply_index: usize,
    pub error_reply: bool,
    #[serde(flatten)]
    pub request: Association,
}

#[derive(Default)]
pub(super) struct Coverage {
    pub samples: Vec<Sample>,
    pub timing: Option<Timing>,
    pub missing_client: bool,
}

#[derive(Default)]
pub(super) struct Timings {
    server_rows: usize,
    known_client_rows: usize,
    uncertain_client: bool,
    measured_connections: usize,
    unavailable: Vec<usize>,
    reasons: BTreeMap<String, usize>,
    measured: Vec<Located>,
}

fn valid_samples(row: &Connection, samples: &[Sample]) -> bool {
    // A measured exchange must end before the next request starts. Two
    // replies finishing in one payload cannot establish serial isolation.
    if samples.is_empty()
        || samples.len() != row.replies.len()
        || row.max_replies_per_segment != Some(1)
    {
        return false;
    }
    let mut earliest_end = 0u64;
    for (i, (s, reply)) in samples.iter().zip(&row.replies).enumerate() {
        if s.reply_index != i || !reply.accepts(&s.command) {
            return false;
        }
        let Some(end) = earliest_end
            .checked_add(1)
            .and_then(|t| t.checked_add(s.elapsed_ns))
        else {
            return false;
        };
        earliest_end = end;
    }
    true
}

fn valid_reason(row: &Connection, reason: &str, loss: bool) -> bool {
    // Global loss overwrites even row-specific reasons in the producer.
    if loss {
        return reason == "capture_loss";
    }
    match row.outcome.as_str() {
        "missing_server_anchor" => reason == "missing_anchor",
        "framed" => match reason {
            "missing_anchor"
            | "uncertain_stream"
            | "request_not_isolated"
            | "unsupported_command"
            | "sample_limit" => true,
            "unmatched_frames" => row.replies.len() <= 8,
            "overlap_or_order" | "unexpected_reply" => (1..=8).contains(&row.replies.len()),
            _ => false,
        },
        _ => reason == "uncertain_stream",
    }
}

impl Timings {
    pub(super) fn validate(
        &mut self,
        index: usize,
        row: &mut Connection,
        timed: bool,
        loss: bool,
    ) -> Option<Coverage> {
        let mut result = Coverage::default();
        self.server_rows += usize::from(row.outcome != "missing_server_anchor");
        if !timed {
            return row.timing.is_none().then_some(result);
        }
        let input = row.timing.take()?;
        match (input.status.as_str(), input.samples, input.reason) {
            ("measured", Some(samples), None)
                if !loss && row.outcome == "framed" && valid_samples(row, &samples) =>
            {
                result.samples = samples;
                result.timing = Some(Timing::Measured);
                self.measured_connections += 1;
                self.known_client_rows += 1;
            }
            ("unavailable", None, Some(reason)) if valid_reason(row, &reason, loss) => {
                result.missing_client = row.outcome == "framed" && reason == "missing_anchor";
                self.uncertain_client |= row.outcome == "framed" && reason == "uncertain_stream";
                // A withheld server stream may mask a missing client anchor.
                // A global loss masks all timing reasons, not the server rows.
                if row.outcome == "missing_server_anchor"
                    || (row.outcome == "framed" && !loss && !result.missing_client)
                {
                    self.known_client_rows += 1;
                }
                self.unavailable.push(index);
                *self.reasons.entry(reason.clone()).or_default() += 1;
                result.timing = Some(Timing::Unavailable { reason });
            }
            _ => return None,
        }
        Some(result)
    }

    pub(super) fn valid_coverage(&self, definite_gap: bool, incomplete: bool) -> bool {
        // The same uncertain_stream reason covers both an egress fault
        // (incomplete) and a correlation mismatch (no capture fault).
        self.server_rows <= MAP_CAPACITY
            && self.known_client_rows <= MAP_CAPACITY
            && (incomplete == definite_gap || (incomplete && self.uncertain_client))
    }

    pub(super) fn record(
        &mut self,
        connection_index: usize,
        reply_index: usize,
        reply: Reply,
        sample: &Sample,
    ) -> Association {
        let request = Association {
            command: sample.command.clone(),
            elapsed_ns: sample.elapsed_ns,
        };
        self.measured.push(Located {
            connection_index,
            reply_index,
            error_reply: reply == Reply::Error,
            request: request.clone(),
        });
        request
    }

    pub(super) fn summary(mut self, replies: usize) -> TimingSummary {
        self.measured.sort_unstable_by_key(|s| {
            (
                std::cmp::Reverse(s.request.elapsed_ns),
                s.connection_index,
                s.reply_index,
            )
        });
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for item in &self.measured {
            groups
                .entry(item.request.command.as_str())
                .or_default()
                .push(item);
        }
        TimingSummary {
            measured_connections: self.measured_connections,
            unavailable_connection_indexes: self.unavailable,
            unavailable_by_reason: self.reasons,
            uncorrelated_replies: replies - self.measured.len(),
            percentile_method: "nearest_rank",
            elapsed_ns: distribution(&self.measured.iter().collect::<Vec<_>>()),
            by_command: groups
                .into_iter()
                .map(|(k, items)| (k.to_owned(), distribution(&items)))
                .collect(),
        }
    }
}

// Groups preserve the descending order of the whole sample population.
fn distribution(rows: &[&Located]) -> Distribution {
    let n = rows.len();
    let rank = |p: usize| {
        rows.get(n - (p * n).div_ceil(100))
            .map(|s| s.request.elapsed_ns)
    };
    Distribution {
        samples: n,
        error_replies: rows.iter().filter(|s| s.error_reply).count(),
        p50_ns: rank(50),
        p95_ns: rank(95),
        p99_ns: rank(99),
        slowest: rows.first().copied().cloned(),
    }
}
