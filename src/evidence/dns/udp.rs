use super::{
    BTreeMap, GapExample, GapReason, Gaps, Group, MAX_EXAMPLES, MAX_UDP_BYTES, Messages, Pair,
    Serialize,
};
use crate::evidence::CaptureView;
use crate::export::capture_window::Window;
use crate::ledger::{FactEnvelope, FactKind, PacketDir, system_time_to_millis};
use crate::live_capture::CaptureState;

#[derive(Debug, Serialize)]
pub struct Udp {
    #[serde(flatten)]
    pub capture: CaptureView,
    pub window_facts: usize,
    pub window_rejected: usize,
    pub window_exceeds_retained: bool,
    pub analysis_degraded: bool,
    pub first_ms: Option<u64>,
    pub last_ms: Option<u64>,
    pub outside_client_scope: usize,
    pub unsupported_messages: usize,
    pub unsupported_fact_ids: Vec<String>,
    pub messages: Messages,
    pub noerror_zero_answers: usize,
    pub gaps: Gaps,
    pub gap_examples: Vec<GapExample<String>>,
    pub reversed_pairs: usize,
    pub matched_pairs: usize,
    pub pairs_with_aggregate_time: usize,
    pub elapsed_ms: Option<Elapsed>,
    pub examples: Vec<UdpPair>,
}

impl Udp {
    pub(super) fn has_gaps(&self) -> bool {
        self.capture.state != CaptureState::Stopped
            || self.capture.incomplete
            || self.window_rejected != 0
            || self.unsupported_messages != 0
            || self.reversed_pairs != 0
            || self.gaps.any()
    }
}

#[derive(Debug, Serialize)]
pub struct UdpPair {
    #[serde(flatten)]
    pub dns: Pair,
    pub query_fact_id: String,
    pub response_fact_id: String,
    pub query_from_aggregate: bool,
    pub response_from_aggregate: bool,
    pub elapsed_ms: u64,
    pub header_answers: u16,
}

#[derive(Debug, Serialize)]
pub struct Elapsed {
    pub p50: u64,
    pub p95: u64,
    pub p99: u64,
}

#[derive(PartialEq, Eq)]
struct Question {
    name: Vec<u8>,
    ty: u16,
    class: u16,
}

// RFC 1035 section 4.1.2. Keep label lengths so that a dot inside a label
// cannot become a separator. Never export the name or a hash of it.
fn question(bytes: &[u8]) -> Option<Question> {
    let mut pos = 12;
    loop {
        let len = *bytes.get(pos)?;
        if len > 63 {
            return None;
        }
        pos += 1 + usize::from(len);
        if len == 0 {
            break;
        }
    }
    let tail = bytes.get(pos..pos + 4)?;
    Some(Question {
        name: bytes[12..pos].to_ascii_lowercase(),
        ty: u16::from_be_bytes([tail[0], tail[1]]),
        class: u16::from_be_bytes([tail[2], tail[3]]),
    })
}

struct Message {
    id: u64,
    timestamp: u64,
    from_aggregate: bool,
    question: Option<Question>,
    rcode: u8,
    tc: bool,
    answers: u16,
}

impl Udp {
    fn observe(
        &mut self,
        fact: &FactEnvelope,
        bytes: &[u8],
        response: bool,
        from_aggregate: bool,
    ) -> Message {
        let tc = bytes.get(2).is_some_and(|b| b & 2 != 0);
        let rcode = bytes.get(3).copied().unwrap_or_default() & 15;
        let answers = bytes
            .get(6..8)
            .map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
        let question = if bytes.len() >= 12
            && bytes[2] & 0xf8 == if response { 0x80 } else { 0 }
            && bytes[4..6] == [0, 1]
        {
            self.messages.observe(response, tc, rcode);
            self.noerror_zero_answers += usize::from(response && rcode == 0 && answers == 0 && !tc);
            question(bytes)
        } else {
            None
        };
        if question.is_none() {
            self.unsupported_messages += 1;
            if self.unsupported_fact_ids.len() < MAX_EXAMPLES {
                self.unsupported_fact_ids.push(fact.id.0.to_string());
            }
        }
        Message {
            id: fact.id.0,
            timestamp: system_time_to_millis(fact.ts),
            from_aggregate,
            question,
            rcode,
            tc,
            answers,
        }
    }

    fn pair(&mut self, message_id: u16, group: Group<Message>) -> Option<UdpPair> {
        let mut explain = |reason| {
            group.explain(&mut self.gap_examples, reason, message_id, None, |m| {
                m.id.to_string()
            });
            None
        };
        let (q, r) = match self.gaps.classify(&group) {
            Ok(pair) => pair,
            Err(reason) => return explain(reason),
        };
        let (a, b) = (q.question.as_ref()?, r.question.as_ref()?);
        if a != b {
            self.gaps.question_mismatch += 1;
            return explain(GapReason::QuestionMismatch);
        }
        if (q.timestamp, q.id) >= (r.timestamp, r.id) {
            self.reversed_pairs += 1;
            return explain(GapReason::ReversedPair);
        }
        self.pairs_with_aggregate_time += usize::from(q.from_aggregate || r.from_aggregate);
        Some(UdpPair {
            dns: Pair {
                message_id,
                question_type: a.ty,
                question_class: a.class,
                header_rcode: r.rcode,
                tc: r.tc,
            },
            query_fact_id: q.id.to_string(),
            response_fact_id: r.id.to_string(),
            query_from_aggregate: q.from_aggregate,
            response_from_aggregate: r.from_aggregate,
            elapsed_ms: r.timestamp - q.timestamp,
            header_answers: r.answers,
        })
    }
}

pub(super) fn read(text: &str) -> Option<Udp> {
    if text.len() as u64 > MAX_UDP_BYTES {
        return None;
    }
    let window = Window::decode(text)?;
    let c = window.capture;
    if c.udp_port != 53 {
        return None;
    }
    let mut out = Udp {
        window_facts: window.facts.len(),
        window_rejected: window.rejected_facts.len(),
        analysis_degraded: window.debug_summary.degraded,
        window_exceeds_retained: (window.facts.len() + window.rejected_facts.len()) as u64
            > c.retained,
        capture: CaptureView::project(c)?,
        first_ms: None,
        last_ms: None,
        outside_client_scope: 0,
        unsupported_messages: 0,
        unsupported_fact_ids: Vec::new(),
        messages: Messages::default(),
        noerror_zero_answers: 0,
        gaps: Gaps::default(),
        gap_examples: Vec::new(),
        reversed_pairs: 0,
        matched_pairs: 0,
        pairs_with_aggregate_time: 0,
        elapsed_ms: None,
        examples: Vec::new(),
    };
    let mut groups = BTreeMap::<_, Group<Message>>::new();
    for fact in window.facts {
        let FactKind::PacketMeta(p) = &fact.kind else {
            return None;
        };
        let ts = system_time_to_millis(fact.ts);
        out.first_ms = Some(out.first_ms.map_or(ts, |t| t.min(ts)));
        out.last_ms = Some(out.last_ms.map_or(ts, |t| t.max(ts)));
        if p.remote_port != Some(53) || p.local_port == Some(53) {
            out.outside_client_scope += 1;
            continue;
        }
        let bytes: Vec<_> = p.payload_bytes.values().copied().collect();
        let msg = out.observe(
            &fact,
            &bytes,
            p.dir == PacketDir::Ingress,
            p.udp_offload.is_some(),
        );
        if let Some(id) = p.payload_prefix2 {
            let key = (
                fact.session.0,
                p.netns,
                p.sk_cookie?,
                p.l3_proto,
                p.local_port?,
                id,
            );
            groups
                .entry(key)
                .or_default()
                .add(p.dir == PacketDir::Ingress, msg);
        }
    }
    let mut pairs: Vec<_> = groups
        .into_iter()
        .filter_map(|(key, group)| out.pair(key.5, group))
        .collect();
    out.matched_pairs = pairs.len();
    if !pairs.is_empty() {
        pairs.sort_by_key(|pair| std::cmp::Reverse(pair.elapsed_ms));
        let rank = |p: usize| pairs[pairs.len() - (p * pairs.len()).div_ceil(100)].elapsed_ms;
        out.elapsed_ms = Some(Elapsed {
            p50: rank(50),
            p95: rank(95),
            p99: rank(99),
        });
        out.examples = pairs.into_iter().take(MAX_EXAMPLES).collect();
    }
    Some(out)
}
