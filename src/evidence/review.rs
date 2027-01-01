//! Bounded, portable projection of a saved-file diagnosis. Validating a copy
//! checks its structure and counts, never its origin or the underlying traffic.
use crate::observations::Object;
use crate::{Assessment, CompletionCheck, catalog};
use serde::de::IntoDeserializer;
use serde::{Deserialize, Deserializer, Serialize};

pub const MAX_BYTES: usize = 4096;
pub const COMPARISON_UNAVAILABLE: &str = "evidence_review_comparison_unavailable";

macro_rules! protocols {
    (readers { $($reader:ident ($($cli:tt)*);)+ } policies $policies:tt) => {
        pub const PROTOCOLS: &[&str] = &[$(stringify!($reader)),+];
        pub fn secondary_flag(protocol: &str) -> Option<&'static str> {
            match protocol {
                $(stringify!($reader) => protocols!(@flag $($cli)*),)+
                _ => None,
            }
        }
    };
    (@flag $label:literal, compare($error:ident), also($flag:literal, $check:ident)) => {Some($flag)};
    (@flag $label:literal, framed, compare($error:ident), also($flag:literal, $check:ident)) => {Some($flag)};
    (@flag $($rest:tt)*) => {None};
}
catalog::readers!(protocols);

fn unit(protocol: &str) -> Option<String> {
    Some(
        secondary_flag(protocol)?
            .strip_prefix("--client-")?
            .replace('-', "_"),
    )
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Counts {
    pub client: u64,
    pub observed: u64,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Secondary {
    pub unit: String,
    pub client: u64,
    pub observed: u64,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Udp {
    pub matched_pairs: u64,
    pub query_only: u64,
    pub response_only: u64,
    pub ambiguous_id: u64,
    pub question_mismatch: u64,
    pub incomplete: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    pub same_metadata: Option<bool>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub client_timeouts: Option<u64>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub client_retransmissions: Option<u64>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
pub enum Coverage {
    Dns {
        #[serde(deserialize_with = "nullable_object")]
        udp: Option<Udp>,
        #[serde(deserialize_with = "Option::deserialize")]
        tcp_candidates: Option<u64>,
        #[serde(deserialize_with = "Option::deserialize")]
        tcp_incomplete: Option<bool>,
    },
    Connections {
        connections: u64,
        gap_connections: u64,
        #[serde(deserialize_with = "Option::deserialize")]
        incomplete: Option<bool>,
        comparable: bool,
    },
}

fn nullable_object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Ok(Option::<Object<T>>::deserialize(d)?.map(|o| o.0))
}

// Unit variants also accept {"observed":null} by default. The interchange
// format uses a string, just like the desktop reader.
fn verdict<'de, D: Deserializer<'de>>(d: D) -> Result<Assessment, D::Error> {
    Assessment::deserialize(String::deserialize(d)?.into_deserializer())
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub schema_version: u8,
    pub kind: String,
    pub protocol: String,
    #[serde(deserialize_with = "verdict")]
    pub assessment: Assessment,
    /// Reader verdict before numerical differences, including any association
    /// gaps exposed by asking the reader for a comparable population.
    #[serde(deserialize_with = "verdict")]
    pub evidence: Assessment,
    #[serde(deserialize_with = "nullable_object")]
    pub completion: Option<Counts>,
    #[serde(deserialize_with = "nullable_object")]
    pub secondary: Option<Secondary>,
    #[serde(deserialize_with = "crate::observations::object")]
    pub coverage: Coverage,
}

impl Review {
    pub fn new(
        protocol: &str,
        assessment: Assessment,
        completion: Option<&CompletionCheck>,
        coverage: Coverage,
    ) -> Self {
        Self {
            schema_version: 1,
            kind: "protocol_review".into(),
            protocol: protocol.into(),
            assessment,
            evidence: completion.map_or(assessment, CompletionCheck::before_check),
            completion: completion.map(|check| Counts {
                client: check.client_completed,
                observed: check.observed_completed,
            }),
            secondary: None,
            coverage,
        }
    }

    pub fn with_secondary(mut self, client: u64, observed: u64, assessment: Assessment) -> Self {
        self.secondary = Some(Secondary {
            unit: unit(&self.protocol).unwrap_or_default(),
            client,
            observed,
        });
        self.assessment = assessment;
        self
    }

    pub fn exit_code(&self) -> i32 {
        if self.assessment == Assessment::Observed {
            0
        } else {
            3
        }
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let Object(review) = serde_json::from_slice::<Object<Self>>(bytes).ok()?;
        review.consistent().then_some(review)
    }

    pub fn consistent(&self) -> bool {
        if self.schema_version != 1
            || self.kind != "protocol_review"
            || !PROTOCOLS.contains(&self.protocol.as_str())
            || self
                .secondary
                .as_ref()
                .is_some_and(|s| unit(&self.protocol).as_ref() != Some(&s.unit))
        {
            return false;
        }
        // Only these secondary observations are subsets of completed outcomes.
        // Independent client counts may disagree with either observation.
        if matches!(self.protocol.as_str(), "smtp" | "otlp")
            && let (Some(completed), Some(secondary)) = (self.completion, &self.secondary)
            && secondary.observed > completed.observed
        {
            return false;
        }
        let mismatch = self.completion.is_some_and(|c| c.client != c.observed)
            || self
                .secondary
                .as_ref()
                .is_some_and(|s| s.client != s.observed);
        if self.assessment
            != if mismatch {
                Assessment::Gaps
            } else {
                self.evidence
            }
        {
            return false;
        }
        let gaps = self.evidence == Assessment::Gaps;
        match &self.coverage {
            Coverage::Dns {
                udp,
                tcp_candidates,
                tcp_incomplete,
            } => {
                let observed = udp.as_ref().is_some_and(|u| u.matched_pairs > 0)
                    || tcp_candidates.is_some_and(|n| n > 0);
                self.protocol == "dns"
                    && (udp.is_some() || tcp_candidates.is_some())
                    && tcp_candidates.is_some() == tcp_incomplete.is_some()
                    && self
                        .completion
                        .is_none_or(|c| udp.as_ref().is_some_and(|u| u.matched_pairs == c.observed))
                    && (gaps
                        || (self.evidence == Assessment::from_coverage(observed, false)
                            && *tcp_incomplete != Some(true)
                            && udp.as_ref().is_none_or(|u| {
                                !u.incomplete
                                    && u.same_metadata != Some(false)
                                    && u.query_only == 0
                                    && u.response_only == 0
                                    && u.ambiguous_id == 0
                                    && u.question_mismatch == 0
                            })))
            }
            Coverage::Connections {
                connections,
                gap_connections,
                incomplete,
                comparable,
            } => {
                let positive_count = self.completion.is_some_and(|c| c.observed != 0)
                    || self.secondary.as_ref().is_some_and(|c| c.observed != 0);
                self.protocol != "dns"
                    && gap_connections <= connections
                    && (*connections != 0
                        || (!positive_count && self.evidence != Assessment::Observed))
                    && (!positive_count || self.evidence != Assessment::NoObservations)
                    && (self.protocol != "smtp" || *comparable)
                    && (!matches!(self.protocol.as_str(), "http" | "redis") || incomplete.is_some())
                    && (*comparable || (self.completion.is_none() && self.secondary.is_none()))
                    && (gaps || (*gap_connections == 0 && *incomplete != Some(true)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary() -> serde_json::Value {
        serde_json::json!({
            "schema_version": 1, "kind": "protocol_review", "protocol": "http2",
            "assessment": "observed", "evidence": "observed",
            "completion": {"client": 1, "observed": 1}, "secondary": null,
            "coverage": {"source": "connections", "connections": 1, "gap_connections": 0,
                "incomplete": null, "comparable": true}
        })
    }

    #[test]
    fn reject_impossible_zero_connection_or_empty_evidence_claims() {
        let mut raw = summary();
        let valid = |v: &serde_json::Value| Review::decode(v.to_string().as_bytes()).is_some();
        assert!(valid(&raw));
        raw["coverage"]["connections"] = 0.into();
        assert!(!valid(&raw));
        raw["assessment"] = "no_observations".into();
        raw["evidence"] = "no_observations".into();
        assert!(!valid(&raw));
        raw["completion"]["observed"] = 0.into();
        raw["assessment"] = "gaps".into();
        assert!(valid(&raw), "client count differs from an empty window");
        raw["completion"]["client"] = 0.into();
        assert!(!valid(&raw));
        raw["assessment"] = "no_observations".into();
        assert!(valid(&raw));
    }

    #[test]
    fn only_observed_subsets_are_bounded_by_reported_completions() {
        let valid = |v: &serde_json::Value| Review::decode(v.to_string().as_bytes()).is_some();
        for protocol in ["smtp", "otlp", "kafka", "amqp", "nats"] {
            let mut raw = summary();
            raw["protocol"] = protocol.into();
            raw["secondary"] = serde_json::json!({
                "unit": unit(protocol).unwrap(), "client": 2, "observed": 2
            });
            if matches!(protocol, "kafka" | "amqp" | "nats") {
                assert!(valid(&raw), "{protocol}");
                continue;
            }
            assert!(!valid(&raw), "{protocol}: two observed out of one");
            raw["assessment"] = "gaps".into();
            raw["completion"]["client"] = 0.into();
            assert!(
                !valid(&raw),
                "{protocol}: gaps do not excuse impossible counts"
            );
            raw["secondary"]["observed"] = 1.into();
            assert!(valid(&raw), "{protocol}: client counts may differ");
            raw["completion"] = serde_json::Value::Null;
            assert!(valid(&raw), "{protocol}: secondary alone");
        }
    }

    #[test]
    fn exact_wire_shapes_including_nullable_fields_and_string_verdicts() {
        for (key, bad) in [
            ("assessment", serde_json::json!({"observed": null})),
            ("evidence", serde_json::json!({"observed": null})),
            (
                "coverage",
                serde_json::json!(["connections", 1, 0, null, true]),
            ),
            ("completion", serde_json::json!([1, 1])),
        ] {
            let mut raw = summary();
            raw[key] = bad;
            assert!(
                Review::decode(raw.to_string().as_bytes()).is_none(),
                "{key}"
            );
        }
        let mut raw = summary();
        raw["coverage"]
            .as_object_mut()
            .unwrap()
            .remove("incomplete");
        assert!(Review::decode(raw.to_string().as_bytes()).is_none());
    }
}
