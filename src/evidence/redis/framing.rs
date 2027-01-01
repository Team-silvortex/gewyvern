use super::{Connection, MAX_REPLIES, Observed, Reply};

// scoped_stream.inc.c uses the IPv4 total length and checks both header
// lengths. A bulk body costs wire bytes but step() skips it in one go.
const MAX_PAYLOAD: u64 = u16::MAX as u64 - 20 - 20;
const STEPS_PER_SEGMENT: u64 = 512;

fn minimum_cost(reply: Reply) -> (u64, u64) {
    let digits = |n: u32| u64::from(n.checked_ilog10().unwrap_or(0)) + 1;
    let bytes = match reply {
        Reply::Error | Reply::SimpleString => 3,
        Reply::Integer => 4,
        Reply::NullBulk | Reply::NullArray => 5,
        Reply::BulkString { bytes } => {
            let overhead = digits(bytes) + 5;
            return (
                overhead + u64::from(bytes),
                overhead + u64::from(bytes != 0),
            );
        }
        Reply::Array {
            elements,
            error_frames,
        } => {
            // Each direct slot and each known error leaf needs at least
            // three bytes. Nested headers and non-error content may cost more.
            digits(elements) + 3 + 3 * u64::from(elements.max(error_frames.unwrap_or(0)))
        }
    };
    (bytes, bytes)
}

// Place each completion as early as its minimum costs and the batch cap
// permit. A segment full of completions can still take the next frame's
// prefix, but at least the last LF (one byte, one step) must carry over.
fn placement(costs: &[(u64, u64)], batch: usize, defer: Option<usize>) -> (u64, usize) {
    let (mut segment, mut bytes, mut steps) = (1, 0, 0);
    let (mut completed, mut peak) = (0, 0);
    for (i, &(b, s)) in costs.iter().enumerate() {
        bytes += b;
        steps += s;
        let advance = ((bytes - 1) / MAX_PAYLOAD)
            .max((steps - 1) / STEPS_PER_SEGMENT)
            .max(u64::from(completed == batch))
            + u64::from(defer == Some(i));
        if advance > 0 {
            segment += advance;
            bytes = bytes.saturating_sub(advance * MAX_PAYLOAD).max(1);
            steps = steps.saturating_sub(advance * STEPS_PER_SEGMENT).max(1);
            completed = 0;
        }
        completed += 1;
        peak = peak.max(completed);
    }
    (segment, peak)
}

fn possible(frames: &[Observed], segments: u32, batch: u32) -> bool {
    if frames.is_empty() {
        return segments == 0 && batch == 0;
    }
    let (segments, batch) = (u64::from(segments), batch as usize);
    if batch == 0 || batch > frames.len() || frames.len().div_ceil(batch) as u64 > segments {
        return false;
    }
    let mut buffer = [(0, 0); MAX_REPLIES];
    let costs = &mut buffer[..frames.len()];
    for (cost, &(_, frame)) in costs.iter_mut().zip(frames) {
        *cost = minimum_cost(frame);
    }
    let (needed, peak) = placement(costs, batch, None);
    if needed > segments {
        return false;
    }
    if peak == batch {
        return true;
    }
    // The reported peak must occur, not just be an upper bound. Delaying
    // the first completion of a possible batch to the next segment gives
    // its followers maximum room. Never iterate over the claimed segments.
    (0..=frames.len() - batch).any(|start| {
        let (needed, peak) = placement(costs, batch, Some(start));
        needed <= segments && peak == batch
    })
}

impl Connection {
    pub(super) fn valid_frames(&self, timed: bool) -> bool {
        if self.outcome == "missing_server_anchor" {
            return timed
                && self.replies.is_empty()
                && self.server_payload_segments.is_none()
                && self.max_replies_per_segment.is_none();
        }
        let (Some(segments), Some(batch)) =
            (self.server_payload_segments, self.max_replies_per_segment)
        else {
            return false;
        };
        if batch > MAX_REPLIES as u32 || (segments == 0 && batch != 0) {
            return false;
        }
        match self.outcome.as_str() {
            "framed" => possible(&self.replies, segments, batch),
            // The producer withholds the entire socket on a framing fault,
            // even when segment counters describe earlier completed frames.
            "partial_frame"
            | "malformed_frame"
            | "unsupported_type"
            | "limit_reached"
            | "segment_budget_exhausted"
            | "array_depth_exceeded"
            | "read_failure" => segments != 0 && self.replies.is_empty(),
            "conflicting" | "sequence_discontinuity" | "invalid_map_record" => {
                self.replies.is_empty()
            }
            _ => false,
        }
    }
}
