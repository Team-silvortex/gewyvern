use super::{
    BTreeMap, GapExample, Gaps, Group, MAX_EXAMPLES, MAX_TCP_BYTES, Messages, Pair, Serialize,
};
use gewyvern_evidence::observations::{bounded, object};
use gewyvern_evidence::scope_id;
use gewyvern_evidence::tcp::{BIDIRECTIONAL, Counters, Input, MAP_CAPACITY, Sockets};
use serde::Deserialize;

#[derive(Debug, Serialize)]
pub struct Tcp {
    pub scope_sha256: String,
    pub remote_tcp_port: u16,
    pub incomplete: bool,
    pub counters: Counters,
    pub connections: usize,
    pub query_outcomes: BTreeMap<String, usize>,
    pub response_outcomes: BTreeMap<String, usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub direction_gaps: Vec<DirectionGap>,
    pub messages: Messages,
    pub gaps: Gaps,
    pub gap_examples: Vec<GapExample<usize>>,
    pub candidate_pairs: usize,
    pub examples: Vec<TcpPair>,
}

/// Only rows with an incomplete direction. A global counter cannot localize a gap.
#[derive(Debug, Serialize)]
pub struct DirectionGap {
    pub connection_index: usize,
    pub queries: String,
    pub responses: String,
}

impl Tcp {
    pub(super) fn has_gaps(&self) -> bool {
        self.incomplete || self.gaps.any()
    }
}

#[derive(Debug, Serialize)]
pub struct TcpPair {
    #[serde(flatten)]
    pub dns: Pair,
    pub connection_index: usize,
    pub query_index: usize,
    pub response_index: usize,
    pub query_bytes: u16,
    pub response_bytes: u16,
}

#[derive(Deserialize)]
struct Connection {
    socket_cookie: String,
    local_port: u16,
    #[serde(deserialize_with = "object")]
    queries: Direction,
    #[serde(deserialize_with = "object")]
    responses: Direction,
}

#[derive(Deserialize)]
struct Direction {
    outcome: String,
    #[serde(deserialize_with = "bounded::<_, _, 24>")]
    frames: Vec<Frame>,
}

#[derive(Deserialize)]
struct Frame {
    message_id: u16,
    message_bytes: u16,
    question_type: u16,
    question_class: u16,
    tc: bool,
    header_rcode: u8,
}

impl Direction {
    fn valid(&self) -> bool {
        match self.outcome.as_str() {
            "framed" => self
                .frames
                .iter()
                .all(|f| f.message_bytes >= 17 && f.header_rcode < 16),
            "not_observed"
            | "partial_frame"
            | "conflicting"
            | "sequence_discontinuity"
            | "malformed_frame"
            | "unsupported_type"
            | "limit_reached"
            | "segment_budget_exhausted"
            | "read_failure"
            | "invalid_map_record" => self.frames.is_empty(),
            _ => false,
        }
    }
}

impl Tcp {
    fn connection(&mut self, connection_index: usize, row: Connection) -> Option<()> {
        if !row.queries.valid()
            || !row.responses.valid()
            || (row.queries.outcome == "not_observed" && row.responses.outcome == "not_observed")
        {
            return None;
        }
        if row.queries.outcome != "framed" || row.responses.outcome != "framed" {
            self.incomplete = true;
            self.direction_gaps.push(DirectionGap {
                connection_index,
                queries: row.queries.outcome.clone(),
                responses: row.responses.outcome.clone(),
            });
        }
        *self.query_outcomes.entry(row.queries.outcome).or_default() += 1;
        *self
            .response_outcomes
            .entry(row.responses.outcome)
            .or_default() += 1;
        let mut groups = BTreeMap::<_, Group<_, usize>>::new();
        for (response, frames) in [(false, row.queries.frames), (true, row.responses.frames)] {
            for (i, frame) in frames.into_iter().enumerate() {
                self.messages
                    .observe(response, frame.tc, frame.header_rcode);
                groups
                    .entry(frame.message_id)
                    .or_default()
                    .add(response, (i, frame), i);
            }
        }
        for (message_id, group) in groups {
            let mut explain = |reason| {
                group.explain(
                    &mut self.gap_examples,
                    reason,
                    message_id,
                    Some(connection_index),
                    |(index, _)| *index,
                    std::convert::identity,
                );
            };
            let ((qi, q), (ri, r)) = match self.gaps.classify(&group) {
                Ok(pair) => pair,
                Err(reason) => {
                    explain(reason);
                    continue;
                }
            };
            let mismatch =
                (q.question_type, q.question_class) != (r.question_type, r.question_class);
            if let Some(reason) = self.gaps.compare(mismatch, false) {
                explain(reason);
                continue;
            }
            // There is no name or cross-direction clock in this format.
            self.candidate_pairs += 1;
            if self.examples.len() < MAX_EXAMPLES {
                self.examples.push(TcpPair {
                    connection_index,
                    query_index: *qi,
                    response_index: *ri,
                    query_bytes: q.message_bytes,
                    response_bytes: r.message_bytes,
                    dns: Pair {
                        message_id,
                        question_type: q.question_type,
                        question_class: q.question_class,
                        header_rcode: r.header_rcode,
                        tc: r.tc,
                    },
                });
            }
        }
        Some(())
    }
}

pub(super) fn read(text: &str) -> Option<Tcp> {
    if text.len() as u64 > MAX_TCP_BYTES {
        return None;
    }
    let input = Input::<Connection>::decode(text)?;
    if input.kind != "dns_tcp_frames" || input.scope != BIDIRECTIONAL {
        return None;
    }
    let mut out = Tcp {
        scope_sha256: scope_id(&input.cgroup)?,
        remote_tcp_port: input.remote_tcp_port,
        incomplete: input.counters != Counters::default(),
        counters: input.counters,
        connections: input.connections.len(),
        query_outcomes: BTreeMap::new(),
        response_outcomes: BTreeMap::new(),
        direction_gaps: Vec::new(),
        messages: Messages::default(),
        gaps: Gaps::default(),
        gap_examples: Vec::new(),
        candidate_pairs: 0,
        examples: Vec::new(),
    };
    let mut sockets = Sockets::default();
    for (i, row) in input.connections.into_iter().enumerate() {
        sockets.register(&row.socket_cookie, row.local_port)?;
        out.connection(i, row)?;
    }
    for outcomes in [&out.query_outcomes, &out.response_outcomes] {
        if out.connections - outcomes.get("not_observed").copied().unwrap_or(0) > MAP_CAPACITY {
            return None;
        }
    }
    (out.incomplete == input.incomplete).then_some(out)
}
