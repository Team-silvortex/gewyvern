use super::{Frame, RpcFrameKind};
use crate::ir::http_request;
use serde::de::{Deserializer, Error, MapAccess, Visitor};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OtlpSignal {
    Traces,
    Metrics,
    Logs,
}

impl OtlpSignal {
    pub(crate) fn request(packet: &crate::ledger::PacketMetaFact) -> Option<Self> {
        [
            ("/v1/traces", Self::Traces),
            ("/v1/metrics", Self::Metrics),
            ("/v1/logs", Self::Logs),
        ]
        .into_iter()
        .find_map(|(path, signal)| {
            http_request::matches(&packet.payload_bytes, "POST", path).then_some(signal)
        })
    }
}

#[derive(serde::Deserialize)]
struct Response {
    #[serde(rename = "partialSuccess", deserialize_with = "rejected_signal")]
    signal: Option<OtlpSignal>,
}

// A map-only visitor rejects positional arrays and duplicate counters without
// looking for field names inside a diagnostic message.
fn rejected_signal<'de, D: Deserializer<'de>>(de: D) -> Result<Option<OtlpSignal>, D::Error> {
    struct Partial;
    impl<'de> Visitor<'de> for Partial {
        type Value = Option<OtlpSignal>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an OTLP partialSuccess object")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut counter = None;
            let mut message = false;
            while let Some(key) = map.next_key::<String>()? {
                let path = match key.as_str() {
                    "errorMessage" if !message => {
                        map.next_value::<String>()?;
                        message = true;
                        continue;
                    }
                    "rejectedSpans" => OtlpSignal::Traces,
                    "rejectedDataPoints" => OtlpSignal::Metrics,
                    "rejectedLogRecords" => OtlpSignal::Logs,
                    _ => return Err(A::Error::custom("unexpected partialSuccess field")),
                };
                if counter.is_some() {
                    return Err(A::Error::custom("ambiguous OTLP counter"));
                }
                counter = Some((path, map.next_value::<Count>()?));
            }
            Ok(counter.and_then(|(path, n)| n.positive().then_some(path)))
        }
    }
    de.deserialize_map(Partial)
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Count {
    Text(String),
    Numeric(i64),
}

impl Count {
    fn positive(&self) -> bool {
        match self {
            Self::Text(s) => {
                s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<i64>().is_ok_and(|n| n > 0)
            }
            Self::Numeric(n) => *n > 0,
        }
    }
}

pub(super) fn parse(bytes: &[u8], kind: RpcFrameKind) -> Option<Frame> {
    let end = bytes.windows(2).position(|w| w == b"\r\n")?;
    let line = std::str::from_utf8(&bytes[..end]).ok()?;
    let mut fields = line.splitn(3, ' ');
    if !matches!(fields.next()?, "HTTP/1.0" | "HTTP/1.1") {
        return None;
    }
    let code = fields.next()?;
    if code.len() != 3
        || !code.bytes().all(|b| b.is_ascii_digit())
        || !fields.next()?.bytes().all(|b| (32..=126).contains(&b))
    {
        return None;
    }
    if kind == RpcFrameKind::OtlpError {
        return matches!(code.as_bytes()[0], b'4' | b'5').then(Frame::default);
    }
    if code != "200" {
        return None;
    }
    let body = http_request::json_body(&bytes[end + 2..])?;
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let response: Response = serde_json::from_slice(body).ok()?;
    // Warnings with zero rejections are not evidence of dropped telemetry.
    Some(Frame {
        signal: Some(response.signal?),
        ..Frame::default()
    })
}
