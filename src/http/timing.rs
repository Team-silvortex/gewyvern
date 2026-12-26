//! Post-capture statistics for the bounded HTTP/1.1 transaction report.
use serde_json::{Value, json};
use std::collections::BTreeMap;

const PHASES: [&str; 5] = [
    "request_headers_ns",
    "request_body_ns",
    "final_ttfb_ns",
    "response_headers_ns",
    "response_body_ns",
];

pub(crate) struct Request<'a> {
    cookie: u64,
    index: usize,
    saved: Option<(usize, u32)>,
    method: &'a str,
    status: u64,
    phases: [u64; PHASES.len()],
    idle: Option<u64>,
    total: u64,
}

impl<'a> Request<'a> {
    fn completed(cookie: u64, index: usize, tx: &'a Value) -> Option<Self> {
        let method = tx["method"].as_str()?;
        let status = tx["status"].as_u64().filter(|s| (200..=599).contains(s))?;
        let mut phases = [0; PHASES.len()];
        for (slot, name) in phases.iter_mut().zip(PHASES) {
            *slot = tx[name].as_u64()?;
        }
        Self::new(
            cookie,
            index,
            method,
            status,
            phases,
            tx["reuse_idle_ns"].as_u64(),
        )
    }

    pub(crate) fn new(
        cookie: u64,
        index: usize,
        method: &'a str,
        status: u64,
        phases: [u64; PHASES.len()],
        idle: Option<u64>,
    ) -> Option<Self> {
        Some(Self {
            cookie,
            index,
            saved: None,
            method,
            status,
            phases,
            idle,
            total: phases.into_iter().try_fold(0u64, u64::checked_add)?,
        })
    }

    pub(crate) fn in_report(mut self, connection_index: usize, offset: u32) -> Self {
        self.saved = Some((connection_index, offset));
        self
    }
}

fn descending_rank(count: usize, percentile: usize) -> usize {
    count - (count * percentile).div_ceil(100)
}

fn distribution(samples: &mut [(u64, &Request<'_>)]) -> Value {
    // Put the largest value first, breaking ties by numeric cookie and FIFO slot.
    samples.sort_unstable_by_key(|(ns, r)| (std::cmp::Reverse(*ns), r.cookie, r.index));
    let count = samples.len();
    let rank = |p| samples.get(descending_rank(count, p)).map(|s| s.0);
    let slowest = samples.first().map(|(ns, r)| {
        let mut location = json!({
            "duration_ns":ns, "transaction_index":r.index,
            "method":r.method, "status":r.status
        });
        // Preserve the live tie break, but do not disclose socket identifiers
        // when a saved report can be addressed by its connection array.
        if let Some((connection, offset)) = r.saved {
            location["connection_index"] = json!(connection);
            location["socket_transaction_index"] = json!(u64::from(offset) + r.index as u64);
        } else {
            location["socket_cookie"] = json!(r.cookie.to_string());
        }
        location
    });
    json!({"samples":count, "p50_ns":rank(50), "p95_ns":rank(95), "p99_ns":rank(99), "slowest":slowest})
}

fn phase_totals(samples: &[(u64, &Request<'_>)]) -> Option<(Value, Option<&'static str>)> {
    let mut sums = [0u64; PHASES.len()];
    let mut total = 0u64;
    for &(ns, request) in samples {
        total = total.checked_add(ns)?;
        for (sum, duration) in sums.iter_mut().zip(request.phases) {
            *sum = sum.checked_add(duration)?;
        }
    }
    let mut observed = json!({"samples": samples.len(), "sum_total_ns": total, "phase_sums": {}});
    let mut dominant = None;
    for (name, ns) in PHASES.into_iter().zip(sums) {
        observed["phase_sums"][name] = json!(ns);
        if ns > total / 2 {
            dominant = Some(name);
        }
    }
    Some((observed, dominant))
}

// Use the same descending total order and tie break as total_ns.slowest.
// Select whole transactions at or above P95, including every threshold tie.
fn phase_attribution(sorted: &[(u64, &Request<'_>)]) -> Option<Value> {
    let threshold = sorted.get(descending_rank(sorted.len(), 95))?.0;
    let end = sorted.partition_point(|(ns, _)| *ns >= threshold);
    let (slowest, slowest_phase) = phase_totals(&sorted[..1])?;
    let (tail, tail_phase) = phase_totals(&sorted[..end])?;
    Some(json!({
        "observed": {"slowest": slowest, "p95_tail": tail},
        "inference": {"rule": "strict_majority_of_observed_time",
            "slowest_phase": slowest_phase, "p95_tail_phase": tail_phase}
    }))
}

fn cohort(requests: &[&Request<'_>]) -> Value {
    let mut samples = Vec::with_capacity(requests.len());
    let mut metrics = json!({});
    for (i, name) in PHASES.into_iter().enumerate() {
        samples.clear();
        samples.extend(requests.iter().map(|&r| (r.phases[i], r)));
        metrics[name] = distribution(&mut samples);
    }
    samples.clear();
    samples.extend(requests.iter().map(|&r| (r.total, r)));
    metrics["total_ns"] = distribution(&mut samples);
    let attribution = phase_attribution(&samples);
    samples.clear();
    samples.extend(requests.iter().filter_map(|&r| Some((r.idle?, r))));
    metrics["reuse_idle_ns"] = distribution(&mut samples);
    let mut result = json!({"completed_requests":requests.len()});
    result["metrics"] = metrics;
    result["phase_attribution"] = attribution.unwrap_or(Value::Null);
    result
}

// Rank each population's raw samples, never percentiles of subgroups.
fn breakdown(requests: &[&Request<'_>]) -> Value {
    let mut by_status = BTreeMap::<_, Vec<_>>::new();
    let mut by_class = BTreeMap::<_, Vec<_>>::new();
    for &r in requests {
        by_status.entry(r.status).or_default().push(r);
        by_class.entry(r.status / 100).or_default().push(r);
    }
    let mut result = cohort(requests);
    result["by_status"] = json!({});
    result["by_status_class"] = json!({});
    for (status, group) in by_status {
        result["by_status"][status.to_string()] = cohort(&group);
    }
    for (class, group) in by_class {
        result["by_status_class"][format!("{class}xx")] = cohort(&group);
    }
    result
}

fn summarize_requests(completed: &[Request<'_>]) -> Value {
    let mut methods = BTreeMap::<_, Vec<_>>::new();
    for request in completed {
        methods.entry(request.method).or_default().push(request);
    }
    let mut summary = breakdown(&completed.iter().collect::<Vec<_>>());
    summary["percentile_method"] = json!("nearest_rank");
    summary["by_method"] = json!({});
    for (method, group) in methods {
        summary["by_method"][method] = breakdown(&group);
    }
    summary
}

#[derive(Default)]
pub(crate) struct Samples<'a> {
    pub completed: Vec<Request<'a>>,
    pub pending: usize,
    pub uploads: usize,
    pub sampled_connections: usize,
}

impl Samples<'_> {
    pub(crate) fn summary(
        &self,
        rows: &[Value],
        rolling: bool,
        incomplete: &Value,
        counts: &Value,
    ) -> Value {
        // Rejected flows may have no row at all. Counters are not request counts.
        let counters: BTreeMap<_, _> = counts
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(name, count)| Some((name, count.as_u64().filter(|&n| n > 0)?)))
            .collect();
        let mut outcomes = BTreeMap::<_, usize>::new();
        for row in rows {
            let outcome = row["outcome"].as_str().unwrap_or("unknown");
            *outcomes.entry(outcome).or_default() += 1;
        }
        let mut summary = summarize_requests(&self.completed);
        if rolling {
            let retired: u64 = rows
                .iter()
                .filter_map(|row| row["first_transaction_index"].as_u64())
                .filter(|n| u32::try_from(*n).is_ok())
                .sum();
            summary["rolling_window"] = json!({
                "sample_scope":"retained_transactions",
                "retired_completed_requests":retired,
                "observed_completed_requests":retired + self.completed.len() as u64
            });
        }
        summary["coverage"] = json!({
            "incomplete": incomplete,
            "reported_connections": rows.len(),
            "connections_with_samples": self.sampled_connections,
            "connections_without_samples": rows.len() - self.sampled_connections,
            "by_outcome": outcomes,
            "nonzero_counters": counters
        });
        summary["pending_requests"] = json!(self.pending);
        summary["unfinished_uploads"] = json!(self.uploads);
        summary
    }
}

/// Enrich a freshly captured HTTP/1.1 timing report. For untrusted saved
/// files use [`crate::evidence::http::diagnose`] instead.
pub fn summarize(report: &Value) -> Value {
    let rows = report["connections"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let mut samples = Samples::default();
    for row in rows {
        let Some(cookie) = row["socket_cookie"].as_str().and_then(|v| v.parse().ok()) else {
            continue;
        };
        let before = samples.completed.len();
        samples.uploads += usize::from(row.get("upload_progress").is_some());
        for (index, tx) in row["transactions"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if let Some(request) = Request::completed(cookie, index, tx) {
                samples.completed.push(request);
            } else {
                samples.pending += 1;
            }
        }
        // A verified prefix still contributes even if the tail is unfinished.
        samples.sampled_connections += usize::from(samples.completed.len() != before);
    }
    samples.summary(
        rows,
        report["timing_window"]["mode"] == "rolling",
        &report["incomplete"],
        &report["counters"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(wait: u64) -> Value {
        json!({"method":"GET","status":503,"request_headers_ns":2,"request_body_ns":0,
            "final_ttfb_ns":wait,"response_headers_ns":3,"response_body_ns":0,"reuse_idle_ns":null})
    }

    fn summarize_rows(rows: &Value) -> Value {
        summarize(&json!({"connections":rows, "incomplete":false, "counters":{}}))
    }

    #[test]
    fn rolling_counts_retired_pairs_without_inventing_samples_or_changing_locators() {
        let mut report = json!({"connections":[
            {"socket_cookie":"7","first_transaction_index":249,"transactions":[tx(3), tx(90), {"status":null}]},
            {"socket_cookie":"8","first_transaction_index":0,"transactions":[tx(2)]},
            {"socket_cookie":"9","outcome":"conflicting","transactions":[]}
        ], "counters":{}, "incomplete":true});
        assert!(summarize(&report).get("rolling_window").is_none());
        report["timing_window"] = json!({"mode":"rolling","frames_per_direction":8});
        let summary = summarize(&report);
        assert_eq!(
            summary["rolling_window"],
            json!({"sample_scope":"retained_transactions",
            "retired_completed_requests":249, "observed_completed_requests":252})
        );
        assert_eq!(summary["completed_requests"], 3);
        assert_eq!(summary["pending_requests"], 1);
        let wait = &summary["metrics"]["final_ttfb_ns"];
        assert_eq!(wait["samples"], 3);
        assert_eq!(wait["p50_ns"], 3);
        assert_eq!(wait["slowest"]["transaction_index"], 1);
    }

    #[test]
    fn withheld_socket_is_not_pending_or_an_estimate_of_missing_requests() {
        let mut rows: Vec<_> = (1..=63)
            .map(|cookie| {
                json!({"socket_cookie":cookie.to_string(), "outcome":"framed",
                "transactions":vec![tx(7); 8]})
            })
            .collect();
        rows.push(
            json!({"socket_cookie":"64", "outcome":"sequence_discontinuity",
            "transactions":[]}),
        );
        let summary = summarize(&json!({"connections":rows,"incomplete":true,
            "counters":{"admission_failures":0}}));
        assert_eq!(summary["completed_requests"], 504);
        assert_eq!(summary["pending_requests"], 0);
        assert_eq!(summary["metrics"]["total_ns"]["samples"], 504);
        assert_eq!(
            summary["coverage"],
            json!({
                "incomplete":true, "reported_connections":64,
                "connections_with_samples":63, "connections_without_samples":1,
                "by_outcome":{"framed":63,"sequence_discontinuity":1}, "nonzero_counters":{}
            })
        );
    }

    #[test]
    fn counter_only_loss_keeps_the_verified_latency_population() {
        let rows = json!([{"socket_cookie":"1","outcome":"framed","transactions":[tx(9)]}]);
        let mut clean = summarize_rows(&rows);
        let mut partial = summarize(&json!({"connections":rows,"incomplete":true,
            "counters":{"admission_failures":2,"unanchored_payload_packets":5,"missing_cookie":0}}));
        assert_eq!(
            partial["coverage"],
            json!({
                "incomplete":true,"reported_connections":1,
                "connections_with_samples":1,"connections_without_samples":0,
                "by_outcome":{"framed":1},
                "nonzero_counters":{"admission_failures":2,"unanchored_payload_packets":5}
            })
        );
        assert_eq!(clean["coverage"]["incomplete"], false);
        clean["coverage"].take();
        partial["coverage"].take();
        assert_eq!(partial, clean);
    }

    #[test]
    fn incomplete_rows_with_a_verified_prefix_still_supply_samples() {
        let mut pending = tx(4);
        pending["status"] = Value::Null;
        let summary = summarize(&json!({"incomplete":true, "counters":{}, "connections":[
            {"socket_cookie":"1","outcome":"awaiting_final","transactions":[tx(1), pending]},
            {"socket_cookie":"2","outcome":"awaiting_final","transactions":[pending]},
            {"socket_cookie":"3","outcome":"partial_request","transactions":[], "upload_progress":{}}
        ]}));
        assert_eq!(summary["coverage"]["connections_with_samples"], 1);
        assert_eq!(summary["coverage"]["connections_without_samples"], 2);
        assert_eq!(summary["coverage"]["by_outcome"]["awaiting_final"], 2);
        assert_eq!(summary["completed_requests"], 1);
        assert_eq!(summary["pending_requests"], 2);
        assert_eq!(summary["unfinished_uploads"], 1);
    }

    #[test]
    fn ranks_are_per_request_with_true_zeroes_and_independent_idle_samples() {
        let mut rows = Vec::new();
        for i in 0..25 {
            let mut requests: Vec<_> = (1..=4).map(|j| tx(i * 4 + j)).collect();
            requests[1]["reuse_idle_ns"] = json!(1_000_000);
            rows.push(json!({"socket_cookie":(i+1).to_string(),"transactions":requests}));
        }
        let summary = summarize_rows(&Value::Array(rows));
        let metrics = &summary["metrics"];
        assert_eq!(
            metrics["total_ns"],
            json!({"samples":100,"p50_ns":55,"p95_ns":100,"p99_ns":104,
            "slowest":{"duration_ns":105,"socket_cookie":"25","transaction_index":3,"method":"GET","status":503}})
        );
        assert_eq!(metrics["reuse_idle_ns"]["samples"], 25);
        assert_eq!(metrics["request_body_ns"]["p99_ns"], 0);
    }

    #[test]
    fn verified_prefix_survives_and_equal_maxima_use_numeric_cookie_then_index() {
        let mut pending = tx(500);
        pending["status"] = Value::Null;
        let summary = summarize_rows(&json!([
            {"socket_cookie":"10","transactions":[tx(7)]},
            {"socket_cookie":"2","transactions":[tx(7),tx(7),pending],"upload_progress":{}}
        ]));
        assert_eq!(summary["completed_requests"], 3);
        assert_eq!(summary["pending_requests"], 1);
        assert_eq!(summary["unfinished_uploads"], 1);
        let slowest = &summary["metrics"]["total_ns"]["slowest"];
        assert_eq!(slowest["socket_cookie"], "2");
        assert_eq!(slowest["transaction_index"], 0);
    }

    #[test]
    fn groups_rank_original_requests_and_retain_their_connection_slots() {
        let make = |method: &str, status: u16, wait: u64| {
            let mut request = tx(wait);
            request["method"] = json!(method);
            request["status"] = json!(status);
            request
        };
        let mut pending = tx(10_000);
        pending["status"] = Value::Null;
        let summary = summarize_rows(&json!([
            {"socket_cookie":"9","transactions":[
                make("GET", 200, 1),make("POST", 503, 90),make("GET", 203, 70),
                make("POST", 200, 2),make("GET", 503, 80),make("GET", 200, 3),pending
            ],"upload_progress":{"method":"PUT"}},
            {"socket_cookie":"3","transactions":[make("POST", 500, 100),make("GET", 200, 4)]}
        ]));
        assert_eq!(summary["completed_requests"], 8);
        assert_eq!(summary["pending_requests"], 1);
        assert_eq!(summary["unfinished_uploads"], 1);
        assert_eq!(summary["by_method"].as_object().unwrap().len(), 2);
        assert_eq!(summary["by_status"].as_object().unwrap().len(), 4);
        assert_eq!(
            summary["by_status_class"]["2xx"]["metrics"]["final_ttfb_ns"]["p50_ns"],
            3
        );
        assert_eq!(summary["by_status_class"]["5xx"]["completed_requests"], 3);
        let get = &summary["by_method"]["GET"];
        assert_eq!(get["completed_requests"], 5);
        assert_eq!(get["by_status"]["200"]["completed_requests"], 3);
        assert!(get["by_status"].get("500").is_none());
        assert_eq!(
            get["by_status_class"]["2xx"]["metrics"]["final_ttfb_ns"]["p50_ns"],
            3
        );
        let exact = &get["by_status"]["503"];
        assert_eq!(exact, &get["by_status_class"]["5xx"]);
        assert_eq!(exact["metrics"]["reuse_idle_ns"]["samples"], 0);
        assert_eq!(
            exact["metrics"]["total_ns"]["slowest"],
            json!({
                "socket_cookie":"9","transaction_index":4,"method":"GET","status":503,"duration_ns":85
            })
        );
        assert_eq!(
            summary["by_status"]["503"]["metrics"]["total_ns"]["slowest"]["transaction_index"],
            1
        );
        assert_eq!(
            summary["by_method"]["POST"]["by_status_class"]["5xx"]["metrics"]["total_ns"]["p95_ns"],
            105
        );
    }

    #[test]
    fn tail_uses_whole_transactions_including_ties_not_the_single_slowest_or_idle() {
        let mut rows = Vec::new();
        for i in 0..20 {
            let mut request = tx(match i {
                0 => 0,
                1 | 2 => 90,
                _ => 1,
            });
            if i == 0 {
                request["request_body_ns"] = json!(120);
            }
            request["method"] = json!("POST");
            rows.push(
                json!({"socket_cookie": (i+1).to_string(), "transactions": [tx(0), request]}),
            );
            rows[i]["transactions"][1]["reuse_idle_ns"] = json!(10_000);
        }
        let summary = summarize_rows(&Value::Array(rows));
        let post = &summary["by_method"]["POST"]["by_status_class"]["5xx"];
        assert_eq!(post["metrics"]["total_ns"]["p95_ns"], 95);
        let attribution = &post["phase_attribution"];
        assert_eq!(attribution["observed"]["slowest"]["sum_total_ns"], 125);
        assert_eq!(
            attribution["observed"]["p95_tail"],
            json!({
                "samples":3, "sum_total_ns":315,
                "phase_sums":{"request_headers_ns":6,"request_body_ns":120,"final_ttfb_ns":180,
                    "response_headers_ns":9,"response_body_ns":0}
            })
        );
        assert_eq!(attribution["inference"]["slowest_phase"], "request_body_ns");
        assert_eq!(attribution["inference"]["p95_tail_phase"], "final_ttfb_ns");
    }

    #[test]
    fn no_inferred_majority_for_zero_or_half_and_ties_use_the_reported_socket() {
        let mut first = tx(5);
        let mut second = tx(0);
        second["response_body_ns"] = json!(5);
        for total in [10, 0] {
            if total == 0 {
                for phase in PHASES {
                    first[phase] = json!(0);
                    second[phase] = json!(0);
                }
            }
            let summary = summarize_rows(&json!([
                {"socket_cookie":"10","transactions":[first]},
                {"socket_cookie":"2","transactions":[second]}
            ]));
            let attr = &summary["phase_attribution"];
            assert_eq!(
                attr["observed"]["slowest"]["phase_sums"]["final_ttfb_ns"],
                0
            );
            assert_eq!(attr["observed"]["slowest"]["sum_total_ns"], total);
            assert_eq!(attr["observed"]["p95_tail"]["samples"], 2);
            assert_eq!(attr["inference"]["slowest_phase"], Value::Null);
            assert_eq!(attr["inference"]["p95_tail_phase"], Value::Null);
        }
        let huge = tx(u64::MAX - 5);
        let summary = summarize_rows(&json!([{"socket_cookie":"1","transactions":[huge,huge]}]));
        assert_eq!(summary["completed_requests"], 2);
        assert!(summary["phase_attribution"].is_null());
    }

    #[test]
    fn empty_or_incomplete_is_not_zero_latency() {
        for rows in [
            json!([]),
            json!([{"socket_cookie":"5","transactions":[{},tx(u64::MAX)]}]),
        ] {
            let summary = summarize_rows(&rows);
            assert_eq!(summary.get("phase_attribution"), Some(&Value::Null));
            for key in ["by_status", "by_method", "by_status_class"] {
                assert_eq!(summary[key], json!({}));
            }
            for metric in summary["metrics"].as_object().unwrap().values() {
                assert_eq!(
                    metric,
                    &json!({"samples":0,"p50_ns":null,"p95_ns":null,"p99_ns":null,"slowest":null})
                );
            }
        }
    }
}
