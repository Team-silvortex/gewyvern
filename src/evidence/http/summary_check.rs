//! Compare a small, explicit set of redundant claims. No histogram,
//! per-method breakdown, socket identifier or narrative is read back.
use super::Report;
use gewyvern_evidence::Assessment;
use gewyvern_evidence::observations::named;
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Default, Serialize)]
pub struct SummaryCheck {
    pub checked_fields: Vec<&'static str>,
    pub differing_fields: Vec<&'static str>,
}

// A missing claim says nothing. An explicit null percentile claims that
// no sample was available, which is distinct from a zero-duration sample.
#[derive(Default)]
enum Claim<T = u64> {
    #[default]
    Absent,
    Supplied(Option<T>),
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Claim<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Option::deserialize(d).map(Self::Supplied)
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct SavedTiming {
    completed_requests: Claim,
    pending_requests: Claim,
    unfinished_uploads: Claim,
    #[serde(with = "named")]
    metrics: Option<Metrics>,
    #[serde(with = "named")]
    rolling_window: Option<Rolling>,
    #[serde(with = "named")]
    coverage: Option<Coverage>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Lifetime {
    completed_requests: Claim,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Rolling {
    retired_completed_requests: Claim,
    observed_completed_requests: Claim,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Coverage {
    incomplete: Claim<bool>,
    reported_connections: Claim,
    connections_with_samples: Claim,
    connections_without_samples: Claim,
    by_outcome: Claim<CoverageCounts>,
    nonzero_counters: Claim<CoverageCounts>,
}

// Keep unknown labels for exact comparison, never as report fields. Bound
// the decoded key before copying it into the claim.
struct CoverageKey(String);

impl<'de> Deserialize<'de> for CoverageKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Key;
        impl Visitor<'_> for Key {
            type Value = CoverageKey;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a coverage key of at most 64 bytes")
            }

            fn visit_str<E: de::Error>(self, key: &str) -> Result<CoverageKey, E> {
                if key.len() > 64 {
                    return Err(E::custom("coverage key too long"));
                }
                Ok(CoverageKey(key.to_owned()))
            }
        }
        d.deserialize_str(Key)
    }
}

#[derive(Default, Serialize)]
struct CoverageCounts(BTreeMap<String, u64>);

impl<'de> Deserialize<'de> for CoverageCounts {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Counts;
        impl<'de> Visitor<'de> for Counts {
            type Value = CoverageCounts;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object with at most 64 coverage counts")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<CoverageCounts, A::Error> {
                let mut counts = BTreeMap::new();
                while let Some(CoverageKey(key)) = map.next_key()? {
                    if counts.len() == 64 {
                        return Err(de::Error::custom("too many coverage counts"));
                    }
                    if counts.insert(key, map.next_value::<u64>()?).is_some() {
                        return Err(de::Error::custom("duplicate coverage key"));
                    }
                }
                Ok(CoverageCounts(counts))
            }
        }
        d.deserialize_map(Counts)
    }
}

#[derive(Deserialize)]
struct Metrics {
    #[serde(default, with = "named")]
    total_ns: Option<Total>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Total {
    samples: Claim,
    p50_ns: Claim,
    p95_ns: Claim,
    p99_ns: Claim,
}

impl SummaryCheck {
    fn compare<T: Serialize>(
        &mut self,
        name: &'static str,
        claim: Claim<T>,
        actual: Option<&Value>,
    ) {
        if let Claim::Supplied(value) = claim {
            self.checked_fields.push(name);
            if actual != Some(&json!(value)) {
                self.differing_fields.push(name);
            }
        }
    }

    pub(super) fn apply(
        report: &mut Report,
        saved: Option<SavedTiming>,
        lifetime: Option<Lifetime>,
    ) {
        let Some(summary) = &report.timing_summary else {
            return;
        };
        let mut check = Self::default();
        let rolling = &summary["rolling_window"];
        // Use one spelling for the Rust field, checked path and JSON key.
        macro_rules! fields {
            ($path:literal, $claims:ident, $actual:ident, $($name:ident),+ $(,)?) => {
                $(check.compare(concat!($path, ".", stringify!($name)),
                    $claims.$name, $actual.get(stringify!($name)));)+
            };
        }
        if let Some(s) = saved {
            fields!(
                "timing_summary",
                s,
                summary,
                completed_requests,
                pending_requests,
                unfinished_uploads
            );
            if let Some(t) = s.metrics.and_then(|m| m.total_ns) {
                let total = &summary["metrics"]["total_ns"];
                fields!(
                    "timing_summary.metrics.total_ns",
                    t,
                    total,
                    samples,
                    p50_ns,
                    p95_ns,
                    p99_ns
                );
            }
            if let Some(c) = s.coverage {
                let coverage = &summary["coverage"];
                fields!(
                    "timing_summary.coverage",
                    c,
                    coverage,
                    incomplete,
                    reported_connections,
                    connections_with_samples,
                    connections_without_samples,
                    by_outcome,
                    nonzero_counters
                );
            }
            if let Some(window) = s.rolling_window {
                fields!(
                    "timing_summary.rolling_window",
                    window,
                    rolling,
                    retired_completed_requests,
                    observed_completed_requests
                );
            }
        }
        if let Some(lifetime) = lifetime {
            check.compare(
                "lifetime_summary.completed_requests",
                lifetime.completed_requests,
                rolling.get("observed_completed_requests"),
            );
        }
        if !check.differing_fields.is_empty() {
            // Do not change the collector's incomplete bit: this is a
            // disagreement in a saved document, not proof of capture loss.
            report.assessment = Assessment::Gaps;
        }
        if !check.checked_fields.is_empty() {
            report.summary_check = Some(check);
        }
    }
}
