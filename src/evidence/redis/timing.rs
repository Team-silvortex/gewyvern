use super::{
    BTreeMap, Connection, Deserialize, Deserializer, MAP_CAPACITY, Policy, Reply, ReplyView,
    Report, Serialize, State, present,
};
use gewyvern_evidence::framed::ordered::Prefix;
use gewyvern_evidence::observations::bounded;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sample {
    reply_index: usize,
    pub command: String,
    pub elapsed_ns: u64,
}

fn samples<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<Sample>>, D::Error> {
    bounded::<_, _, 8>(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedTiming {
    status: String,
    #[serde(default, with = "present")]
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
}

// A measured exchange must end before the next begins. Multiple replies
// in one segment cannot establish isolation, even with plausible timestamps.
fn serial(policy: &Policy, row: &Connection, samples: &[Sample]) -> Option<()> {
    if samples.is_empty()
        || samples.len() != row.replies.len()
        || row.max_replies_per_segment != Some(1)
    {
        return None;
    }
    let mut end = 0u64;
    let mut prefix = Prefix::default();
    for (s, &reply) in samples.iter().zip(&row.replies) {
        let skipped = prefix.through(&row.replies, s.reply_index)?;
        if !skipped.is_empty() || !policy.accepts(&s.command, reply) {
            return None;
        }
        end = end.checked_add(1)?.checked_add(s.elapsed_ns)?;
    }
    Some(())
}

impl Timings {
    // Keep optional timing validation out of the reply projection loop.
    #[inline(never)]
    pub(super) fn validate(
        &mut self,
        policy: &Policy,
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
        let event = input.reason.as_deref().unwrap_or(&input.status);
        let state = policy.timing(event, row, loss)?;
        match (input.status.as_str(), input.samples, input.reason, state) {
            ("measured", Some(samples), None, State::Measured) => {
                serial(policy, row, &samples)?;
                result.samples = samples;
                result.timing = Some(Timing::Measured);
                self.measured_connections += 1;
            }
            (
                "unavailable",
                None,
                Some(reason),
                State::KnownClient
                | State::MissingClient
                | State::UncertainClient
                | State::Unavailable,
            ) => {
                result.missing_client = state == State::MissingClient;
                self.uncertain_client |= state == State::UncertainClient;
                self.unavailable.push(index);
                *self.reasons.entry(reason.clone()).or_default() += 1;
                result.timing = Some(Timing::Unavailable { reason });
            }
            _ => return None,
        }
        self.known_client_rows += usize::from(matches!(
            state,
            State::Measured | State::KnownClient | State::UncertainClient
        ));
        Some(result)
    }

    pub(super) fn valid_coverage(&self, definite_gap: bool, incomplete: bool) -> bool {
        // The same uncertain_stream reason covers both an egress fault
        // (incomplete) and a correlation mismatch (no capture fault).
        self.server_rows <= MAP_CAPACITY
            && self.known_client_rows <= MAP_CAPACITY
            && (incomplete == definite_gap || (incomplete && self.uncertain_client))
    }

    pub(super) fn summary(self, report: &Report) -> TimingSummary {
        // Borrow only committed associations. Clone a command only when
        // materializing a group's slowest witness, not for every sample.
        let mut measured = Vec::new();
        for (i, row) in report.observations.iter().enumerate() {
            for reply in &row.replies {
                if let Some(request) = &reply.request {
                    measured.push((i, reply, request));
                }
            }
        }
        measured
            .sort_unstable_by_key(|(i, r, a)| (std::cmp::Reverse(a.elapsed_ns), *i, r.reply_index));
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for &item in &measured {
            groups
                .entry(item.2.command.as_str())
                .or_default()
                .push(item);
        }
        TimingSummary {
            measured_connections: self.measured_connections,
            unavailable_connection_indexes: self.unavailable,
            unavailable_by_reason: self.reasons,
            uncorrelated_replies: report.replies.top_level - measured.len(),
            percentile_method: "nearest_rank",
            elapsed_ns: distribution(&measured),
            by_command: groups
                .into_iter()
                .map(|(k, items)| (k.to_owned(), distribution(&items)))
                .collect(),
        }
    }
}

// Groups preserve the descending order of the whole sample population.
fn distribution(rows: &[(usize, &ReplyView, &Association)]) -> Distribution {
    let n = rows.len();
    let rank = |p: usize| {
        rows.get(n - (p * n).div_ceil(100))
            .map(|(_, _, a)| a.elapsed_ns)
    };
    Distribution {
        samples: n,
        error_replies: rows
            .iter()
            .filter(|(_, r, _)| r.reply == Reply::Error)
            .count(),
        p50_ns: rank(50),
        p95_ns: rank(95),
        p99_ns: rank(99),
        slowest: rows.first().map(|&(connection_index, r, request)| Located {
            connection_index,
            reply_index: r.reply_index,
            error_reply: r.reply == Reply::Error,
            request: request.clone(),
        }),
    }
}
