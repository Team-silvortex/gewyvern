//! Compare a small, explicit set of redundant claims. No histogram,
//! per-method breakdown, socket identifier or narrative is read back.
use super::{Report, named};
use crate::evidence::Assessment;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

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
    #[serde(deserialize_with = "named")]
    metrics: Option<Metrics>,
    #[serde(deserialize_with = "named")]
    rolling_window: Option<Rolling>,
    #[serde(deserialize_with = "named")]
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
}

#[derive(Deserialize)]
struct Metrics {
    #[serde(default, deserialize_with = "named")]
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
                    connections_without_samples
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
