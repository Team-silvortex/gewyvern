use super::{Deserialize, Deserializer, Serialize, interim, values};
use crate::evidence::tcp::present;

const MAX_BODY: u32 = 16 * 1024 * 1024;

pub(super) fn method(name: &str) -> bool {
    matches!(
        name,
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    )
}

fn upload_codes<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u16>>, D::Error> {
    values::<_, _, 8>(d).map(Some)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Progress {
    framing: String,
    phase: String,
    observed_bytes: u32,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    remaining_bytes: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    chunk_remaining_bytes: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    method: Option<String>,
    #[serde(
        default,
        deserialize_with = "upload_codes",
        skip_serializing_if = "Option::is_none"
    )]
    pub(super) interim_statuses: Option<Vec<u16>>,
}

impl Progress {
    fn valid(&self, eof: bool) -> bool {
        if self.observed_bytes > MAX_BODY {
            return false;
        }
        let room = MAX_BODY - self.observed_bytes;
        match (
            self.framing.as_str(),
            self.phase.as_str(),
            self.remaining_bytes,
            self.chunk_remaining_bytes,
        ) {
            ("content_length", "data", Some(left), None)
            | ("chunked", "data", None, Some(left)) => !eof && (1..=room).contains(&left),
            ("chunked", "chunk_size" | "chunk_delimiter" | "trailers", None, None) => !eof,
            ("close_delimited", "awaiting_fin", None, None) => eof,
            _ => false,
        }
    }

    pub(super) fn response(body: Option<&Self>, outcome: &str) -> bool {
        let eof = matches!(outcome, "awaiting_eof" | "reset_before_eof");
        let Some(body) = body else {
            return !eof;
        };
        (eof || matches!(outcome, "partial_response" | "partial_request"))
            && body.method.is_none()
            && body.interim_statuses.is_none()
            && body.valid(eof)
    }

    pub(super) fn valid_upload(&self) -> bool {
        self.method.as_deref().is_some_and(method)
            && self
                .interim_statuses
                .as_ref()
                .is_some_and(|s| s.iter().copied().all(interim))
            && self.valid(false)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpenState {
    #[serde(deserialize_with = "values::<_, _, 2>")]
    phases: Vec<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    quiet_ns: Option<u64>,
}

impl OpenState {
    pub(super) fn valid(&self, outcome: &str, pending: usize, body: bool, upload: bool) -> bool {
        let response = if body {
            "response_body"
        } else {
            "response_headers"
        };
        let request = if upload { "upload" } else { "request_headers" };
        match outcome {
            "framed" => self.phases == ["idle"],
            "awaiting_final" => self.phases == ["awaiting_final"],
            "partial_response" => self.phases == [response],
            "partial_request" => {
                (!body && pending == 0 && self.phases == [request])
                    || (!body && pending != 0 && self.phases == ["awaiting_final", request])
                    || self.phases == [response, request]
            }
            "awaiting_eof" => {
                self.phases == ["awaiting_eof"] || self.phases == ["awaiting_eof", request]
            }
            _ => false,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FrameLimit {
    per_direction: u8,
    request: bool,
    response: bool,
}

impl FrameLimit {
    pub(super) fn valid(&self, requests: usize, responses: usize) -> bool {
        self.per_direction == 8
            && (self.request || self.response)
            && (!self.request || requests == 8)
            && (!self.response || responses == 8)
    }
}

// Keep only the relative, per-direction discontinuity evidence. No TCP
// sequence numbers or imported estimates of the cause.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SequenceContext {
    #[serde(
        default,
        deserialize_with = "super::named",
        skip_serializing_if = "Option::is_none"
    )]
    client: Option<Delta>,
    #[serde(
        default,
        deserialize_with = "super::named",
        skip_serializing_if = "Option::is_none"
    )]
    server: Option<Delta>,
}

impl SequenceContext {
    pub(super) fn observed(&self) -> bool {
        self.client.is_some() || self.server.is_some()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Delta {
    delta_from_expected: i32,
    payload_octets: u16,
    tcp_flags: u8,
    previous_close_flags: u8,
}
