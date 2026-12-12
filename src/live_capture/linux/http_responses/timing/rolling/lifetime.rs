//! Aggregate only after both directions have been validated. Never merge
//! percentiles or treat an evicted transaction as an index in the current row.
use super::*;

const METRICS: [&str; 7] = [
    "request_headers_ns",
    "request_body_ns",
    "final_ttfb_ns",
    "response_headers_ns",
    "response_body_ns",
    "reuse_idle_ns",
    "total_ns",
];
const IDLE: usize = 5;
const TOTAL: usize = 6;
const BINS: usize = 128;

// Inverse of account() in http_timing.bpf.c. Bins are half-open; the
// exact observed maximum closes the last bin, including any overflow.
fn lower(i: usize) -> u64 {
    let shift = (i / 4).saturating_sub(1);
    ((i - shift * 4) as u64) << (6 + shift)
}

fn bin(ns: u64) -> usize {
    let shift = ns.checked_ilog2().unwrap_or(0).saturating_sub(8);
    (4 * shift as usize + (ns >> (6 + shift)) as usize).min(BINS - 1)
}

#[repr(C)]
#[derive(Default)]
pub(super) struct History {
    // Contiguous u32[128] in the map. Nested arrays also implement Default.
    bins: [[u32; 32]; 4],
    index: u32,
    method: u16,
    status: u16,
    maximum: u64,
}
const _: () = assert!(size_of::<History>() == 528);

impl History {
    #[cfg(test)]
    pub(super) fn example(count: u32, maximum: u64) -> Self {
        let mut h = Self {
            method: 1,
            status: 204,
            maximum,
            ..Self::default()
        };
        let i = bin(maximum);
        h.bins[i / 32][i % 32] = count;
        h
    }

    fn count(&self) -> u64 {
        self.bins.iter().flatten().map(|&n| u64::from(n)).sum()
    }

    fn valid(&self, retired: u32, method: Option<usize>) -> bool {
        let Some(top) = self.bins.iter().flatten().rev().position(|&n| n != 0) else {
            return self.method == 0 && self.status == 0 && self.maximum == 0 && self.index == 0;
        };
        self.index < retired
            && (200..=599).contains(&self.status)
            && method_name(self.method.into()).is_ok()
            && method.is_none_or(|i| self.method == 1 << i)
            && bin(self.maximum) == BINS - 1 - top
    }
}

pub(super) fn valid(retired: u32, methods: &[History; 7], metrics: &[History; 7]) -> bool {
    let n = u64::from(retired);
    // Totals are independently populated in the two direction maps. Reject
    // a mismatched snapshot even when the transaction counts happen to agree.
    metrics[TOTAL]
        .bins
        .iter()
        .flatten()
        .enumerate()
        .all(|(i, &count)| {
            u64::from(count)
                == methods
                    .iter()
                    .map(|h| u64::from(h.bins[i / 32][i % 32]))
                    .sum::<u64>()
        })
        && methods
            .iter()
            .enumerate()
            .all(|(i, h)| h.valid(retired, Some(i)))
        && metrics.iter().enumerate().all(|(i, h)| {
            h.valid(retired, None)
                && if i == IDLE {
                    h.count() <= n.saturating_sub(1)
                } else {
                    h.count() == n
                }
        })
}

#[derive(Clone, Copy, serde::Serialize)]
struct Peak {
    duration_ns: u64,
    #[serde(serialize_with = "as_string")]
    socket_cookie: u64,
    socket_transaction_index: u64,
    method: &'static str,
    status: u32,
}

fn as_string<S: serde::Serializer>(value: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(value)
}

struct Distribution {
    bins: [u64; BINS],
    slowest: Option<Peak>,
}

impl Default for Distribution {
    fn default() -> Self {
        Self {
            bins: [0; BINS],
            slowest: None,
        }
    }
}

impl Distribution {
    fn consider(&mut self, candidate: Peak) {
        let key = |p: Peak| {
            (
                std::cmp::Reverse(p.duration_ns),
                p.socket_cookie,
                p.socket_transaction_index,
            )
        };
        if self.slowest.is_none_or(|old| key(candidate) < key(old)) {
            self.slowest = Some(candidate);
        }
    }

    fn merge(&mut self, cookie: u64, history: &History) {
        let Ok(method) = method_name(history.method.into()) else {
            return;
        };
        for (count, &n) in self.bins.iter_mut().zip(history.bins.iter().flatten()) {
            *count += u64::from(n);
        }
        self.consider(Peak {
            duration_ns: history.maximum,
            socket_cookie: cookie,
            socket_transaction_index: history.index.into(),
            method,
            status: history.status.into(),
        });
    }

    fn add(&mut self, peak: Peak) {
        self.bins[bin(peak.duration_ns)] += 1;
        self.consider(peak);
    }

    fn range(&self, mut rank: u64, samples: u64) -> Option<[u64; 2]> {
        let max = self.slowest?.duration_ns;
        if rank == samples {
            return Some([max, max]);
        }
        for (i, &count) in self.bins.iter().enumerate() {
            if rank <= count {
                let upper = if i == BINS - 1 {
                    max
                } else {
                    max.min(lower(i + 1) - 1)
                };
                return Some([lower(i), upper]);
            }
            rank -= count;
        }
        None
    }

    fn report(&self) -> Value {
        let samples = self.bins.iter().sum::<u64>();
        let percentile = |p: u64| self.range((samples * p).div_ceil(100), samples);
        json!({"samples":samples,"p50_range_ns":percentile(50),"p95_range_ns":percentile(95),
            "p99_range_ns":percentile(99),"slowest":self.slowest})
    }
}

#[derive(Default)]
pub(super) struct Lifetime {
    metrics: [Distribution; METRICS.len()],
    methods: [Distribution; METHODS.len()],
}

impl Lifetime {
    pub(super) fn merge(
        &mut self,
        cookie: u64,
        retired: u32,
        methods: &[History; 7],
        metrics: &[History; 7],
        retained: &[Transaction],
    ) {
        for (dist, history) in self
            .metrics
            .iter_mut()
            .zip(metrics)
            .chain(self.methods.iter_mut().zip(methods))
        {
            dist.merge(cookie, history);
        }
        for (i, tx) in retained.iter().enumerate() {
            let (Some(status), Some(ttfb), Some(headers), Some(body)) = (
                tx.status,
                tx.final_ttfb_ns,
                tx.response_headers_ns,
                tx.response_body_ns,
            ) else {
                continue;
            };
            let durations = [
                tx.request_headers_ns,
                tx.request_body_ns,
                ttfb,
                headers,
                body,
            ];
            // Validated monotonic timestamps telescope to response end minus request start.
            let peak = Peak {
                duration_ns: durations.iter().sum(),
                socket_cookie: cookie,
                socket_transaction_index: u64::from(retired) + i as u64,
                method: tx.method,
                status,
            };
            for (dist, duration_ns) in self.metrics.iter_mut().zip(durations) {
                dist.add(Peak {
                    duration_ns,
                    ..peak
                });
            }
            if let Some(duration_ns) = tx.reuse_idle_ns {
                self.metrics[IDLE].add(Peak {
                    duration_ns,
                    ..peak
                });
            }
            self.metrics[TOTAL].add(peak);
            if let Some(index) = METHODS.iter().position(|&m| m == tx.method) {
                self.methods[index].add(peak);
            }
        }
    }

    pub(super) fn report(&self) -> Value {
        let mut metrics = json!({});
        let mut by_method = json!({});
        for (name, dist) in METRICS.iter().zip(&self.metrics) {
            metrics[*name] = dist.report();
        }
        for (method, dist) in METHODS.iter().zip(&self.methods) {
            if dist.slowest.is_some() {
                let total = dist.report();
                by_method[*method] =
                    json!({"completed_requests":total["samples"],"total_ns":total});
            }
        }
        json!({"percentile_method":"nearest_rank_histogram_inclusive_bounds",
            "completed_requests":metrics["total_ns"]["samples"],"metrics":metrics,"by_method":by_method})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_includes_zero_every_boundary_and_the_open_top_bin() {
        for i in 0..BINS {
            assert_eq!(bin(lower(i)), i);
            if i != 0 {
                assert_eq!(bin(lower(i) - 1), i - 1);
            }
        }
        assert_eq!(bin(u64::MAX), BINS - 1);
        let mut dist = Distribution::default();
        assert!(dist.report()["p50_range_ns"].is_null());
        let mut durations = vec![0, 0, 1, 63, 64, 255, 256, 511, 512, 1024, u64::MAX];
        durations.extend((0..BINS).flat_map(|i| [lower(i), lower(i) + 1]));
        for &ns in &durations {
            dist.add(Peak {
                duration_ns: ns,
                socket_cookie: 1,
                socket_transaction_index: 0,
                method: "GET",
                status: 200,
            });
        }
        durations.sort_unstable();
        for (i, &ns) in durations.iter().enumerate() {
            let [lo, hi] = dist.range(i as u64 + 1, durations.len() as u64).unwrap();
            assert!((lo..=hi).contains(&ns));
        }
    }

    #[test]
    fn counts_widen_and_equal_maxima_choose_numeric_cookie_then_socket_index() {
        let mut dist = Distribution::default();
        for (cookie, index) in [(10, 0), (2, 3), (2, 1)] {
            let mut history = History::example(u32::MAX, 0);
            history.index = index;
            dist.merge(cookie, &history);
        }
        let report = dist.report();
        assert_eq!(report["samples"], 3 * u64::from(u32::MAX));
        assert_eq!(report["p99_range_ns"], json!([0, 0]));
        assert_eq!(report["slowest"]["socket_cookie"], "2");
        assert_eq!(report["slowest"]["socket_transaction_index"], 1);
    }

    #[test]
    fn invalid_histories_are_never_merged_into_other_connections() {
        let mut lifetime = Lifetime::default();
        let (s, c) = super::super::tests::rings();
        render(&mut lifetime, 1, Some(s), Some(c), None);
        let expected = lifetime.report();
        for bad in 0..4 {
            let (mut s, mut c) = super::super::tests::rings();
            match bad {
                0 => s.history[TOTAL] = History::example(10, 4096),
                1 => c.history[0].method = 2,
                2 => s.history[IDLE].index = 10,
                _ => s.history[0] = History::example(9, 200),
            }
            let (row, partial) = render(&mut lifetime, 2, Some(s), Some(c), None);
            assert!(partial);
            assert_eq!(row["outcome"], "invalid_map_record");
            assert_eq!(lifetime.report(), expected);
        }
    }
}
