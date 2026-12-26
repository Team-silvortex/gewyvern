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

fn fits(frames: &[Observed], segments: u64, carried: u64) -> bool {
    let (mut bytes, mut steps) = (carried, carried);
    for &(_, frame) in frames {
        let (b, s) = minimum_cost(frame);
        bytes += b;
        steps += s;
    }
    bytes <= segments * MAX_PAYLOAD && steps <= segments * STEPS_PER_SEGMENT
}

fn possible(frames: &[Observed], segments: u32, batch: u32) -> bool {
    if frames.is_empty() {
        return segments == 0 && batch == 0;
    }
    let segments = u64::from(segments);
    if batch == 0 || frames.len() as u64 > segments * u64::from(batch) || !fits(frames, segments, 0)
    {
        return false;
    }
    // Only the first completion in a segment can carry over from earlier
    // payloads. Even then, its final LF must fit beside the following frames.
    frames
        .windows(batch as usize)
        .any(|run| fits(&run[1..], 1, 1))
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
