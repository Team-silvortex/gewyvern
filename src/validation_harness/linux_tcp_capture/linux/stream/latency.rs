use std::time::Duration;

use serde_json::{Value, json};

use super::ValidationError;
use super::metrics::{Latency, StallLatency};

pub(super) struct StreamLatency {
    all: Latency,
    recovery: Option<Recovery>,
}

struct Recovery {
    resume_ns: u64,
    queued: StallLatency,
    fresh: Latency,
    last_queued_ns: u64,
    first_fresh_ns: Option<u64>,
}

impl StreamLatency {
    pub(super) fn new() -> Self {
        Self {
            all: Latency::new(),
            recovery: None,
        }
    }

    pub(super) fn resume_at(&mut self, resume_ns: u64) {
        self.recovery = Some(Recovery {
            resume_ns,
            queued: StallLatency::new(),
            fresh: Latency::new(),
            last_queued_ns: 0,
            first_fresh_ns: None,
        });
    }

    pub(super) fn record(
        &mut self,
        captured: u64,
        completed: u64,
    ) -> Result<Duration, ValidationError> {
        let age = Duration::from_nanos(
            completed
                .checked_sub(captured)
                .ok_or_else(|| ValidationError::new("stream completion precedes capture"))?,
        );
        if let Some(r) = &mut self.recovery {
            let since = completed.checked_sub(r.resume_ns).ok_or_else(|| {
                ValidationError::new("stream completion precedes consumer resume")
            })?;
            // The first batch after a pause can contain both cohorts. The
            // kernel clock, not the order of delivery, determines membership.
            if captured < r.resume_ns {
                r.queued.record(age);
                r.last_queued_ns = since;
            } else {
                r.fresh.record(age);
                r.first_fresh_ns.get_or_insert(since);
            }
        }
        self.all.record(age);
        Ok(age)
    }

    pub(super) fn count(&self) -> u64 {
        self.all.count()
    }

    pub(super) fn resume_counts(&self) -> Option<(u64, u64)> {
        self.recovery
            .as_ref()
            .map(|r| (r.queued.count(), r.fresh.count()))
    }

    pub(super) fn report(&self) -> Result<Value, ValidationError> {
        let mut result = self.all.report();
        if let Some(r) = &self.recovery {
            if r.queued.count() == 0
                || r.fresh.count() == 0
                || r.queued.count() + r.fresh.count() != self.count()
            {
                return Err(ValidationError::new(
                    "missing or inconsistent pause recovery samples",
                ));
            }
            result["recovery"] = json!({
                "before_resume":r.queued.report(),
                "at_or_after_resume":r.fresh.report(),
                "resume_to_last_queued_completion_us":r.last_queued_ns.div_ceil(1000),
                "resume_to_first_fresh_completion_us":r.first_fresh_ns.map(|t| t.div_ceil(1000)),
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mixed_batch_keeps_the_pause_out_of_fresh_latency() {
        let mut latency = StreamLatency::new();
        assert_eq!(latency.resume_counts(), None);
        assert!(latency.report().unwrap().get("recovery").is_none());
        let resume = 2_000_000_000;
        latency.resume_at(resume);
        assert!(latency.record(1, resume - 1).is_err());
        assert!(latency.record(resume + 1, resume).is_err());
        latency.record(1, resume + 8_000).unwrap();
        assert!(
            latency.report().is_err(),
            "backlog alone does not prove recovery"
        );
        latency.record(resume, resume + 8_000).unwrap();
        latency.record(resume - 1, resume + 12_000).unwrap();
        assert_eq!(latency.resume_counts(), Some((2, 1)));
        let report = latency.report().unwrap();
        assert_eq!(report["requests"], 3);
        assert!(report["p99_us_upper_bound"].is_null());
        let split = &report["recovery"];
        assert_eq!(split["before_resume"]["requests"], 2);
        assert_eq!(split["before_resume"]["p99_us_upper_bound"], 2_001_000);
        assert_eq!(split["at_or_after_resume"]["requests"], 1);
        assert_eq!(split["at_or_after_resume"]["p99_us_upper_bound"], 8);
        assert_eq!(split["resume_to_last_queued_completion_us"], 12);
        assert_eq!(split["resume_to_first_fresh_completion_us"], 8);
    }
}
