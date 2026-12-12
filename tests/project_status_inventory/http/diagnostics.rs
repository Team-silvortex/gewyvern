use super::{AGGREGATE, ATTRIBUTION, CONTINUITY, GROUPS, report_hash};
use serde_json::{Value, json};

fn check_metric_bounds(field: &str, metric: &Value) {
    let slowest = &metric["slowest"];
    assert!(slowest.get("socket_cookie").is_none());
    let mut previous = 0;
    for key in ["p50_ns", "p95_ns", "p99_ns", "duration_ns"] {
        let (ns, bounds) = if key == "duration_ns" {
            (&slowest[key], &slowest["client_bounds_ns"])
        } else {
            (&metric[key], &metric["client_bounds_ns"][key])
        };
        let ns = ns.as_u64().unwrap();
        let min = bounds[0].as_u64().unwrap();
        let max = bounds[1].as_u64().unwrap();
        assert!(previous <= ns && (min..=max).contains(&ns), "{field}/{key}");
        previous = ns;
    }
}

#[test]
fn http_continuity_reconciles_header_ranges_client_retransmits_and_cli_counts() {
    let proof = CONTINUITY.get();
    let runs = &proof["observations"];
    for (name, count, withheld) in [
        ("before", 24, 8),
        ("before_body_control", 1, 8),
        ("body_only", 24, 8),
        ("body_only_header_control", 1, 16),
        ("after", 24, 0),
        ("after_body_control", 2, 0),
        ("after_header_control", 2, 0),
    ] {
        let run = &runs[name];
        let trace = &run["trace"];
        assert_eq!(trace["rounds"], count);
        assert_eq!(run["client_requests"], 512 * count);
        assert_eq!(run["counted_requests"], 512 * count - withheld);
        let mut rounds = vec![json!({"completed":512,"exit":0,"faults":[]}); count];
        for anomaly in trace["anomalies"].as_array().unwrap() {
            let round = &mut rounds[anomaly["round"].as_u64().unwrap() as usize - 1];
            let socket = &anomaly["socket_index"];
            assert_eq!(anomaly["direction"], "client");
            let segment = &anomaly["trace"][0];
            assert_eq!(segment["kind"], "repeated_range");
            assert_eq!(segment["previous_close_flags"], 0);
            let length = if segment["whole_body"] == true {
                18
            } else {
                99
            };
            assert_eq!(segment["payload_octets"], length);
            assert_eq!(segment["delta_from_expected"], -length);
            if anomaly["cli"].is_null() {
                assert_eq!(anomaly["repeats"], 1);
                if round.get("repeats").is_none() {
                    round["repeats"] = json!([]);
                }
                round["repeats"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"socket_index":socket,"count":1}));
            } else {
                assert_eq!(anomaly["cli"]["delta_from_expected"], -length);
                round["exit"] = json!(3);
                round["completed"] = json!(round["completed"].as_u64().unwrap() - 8);
                round["faults"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"socket_index":socket,"context":{"client":anomaly["cli"]}}));
            }
            if name.starts_with("after") {
                assert_eq!(anomaly["total_retrans"], anomaly["repeats"]);
                assert_eq!(anomaly["repeats"], 1);
            }
        }
        assert_eq!(
            report_hash(Value::Array(rounds)),
            run["rounds_sha256"],
            "{name}"
        );
        if name.starts_with("after") {
            assert_eq!(run["cli_sha256"], proof["product"]["cli_sha256"]);
            assert_eq!(report_hash(trace.clone()), run["trace_sha256"]);
            let timing = &run["first_repeat_timing"];
            assert_eq!(timing["txs"], 8);
            assert_eq!(timing["retrans"], timing["repeats"]);
            for key in ["body", "wait"] {
                let bounds = &timing[format!("{key}_bounds_ns")];
                let range = bounds[0].as_u64().unwrap()..=bounds[1].as_u64().unwrap();
                assert!(range.contains(&timing[format!("{key}_ns")].as_u64().unwrap()));
            }
        }
    }
}

#[test]
fn http_attribution_matches_client_bounds_without_forcing_a_majority() {
    let proof = ATTRIBUTION.get();
    let attempts = &proof["observations"];
    let partial = &attempts["prior_attempt"];
    assert_eq!(partial["exit"], 3);
    assert_eq!(partial["counted"], 504);
    assert_eq!(partial["discarded"][0]["outcome"], "sequence_discontinuity");
    assert_eq!(partial["discarded"][0]["transactions"], 0);
    let runs = attempts["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 2);
    for run in runs {
        let report = &run["report"];
        assert_eq!(run["sha256"], report_hash(report.clone()));
        for (path, phase) in [
            ("/", None),
            (
                "/by_method/POST/by_status_class/2xx",
                Some("request_body_ns"),
            ),
            ("/by_method/GET/by_status_class/2xx", Some("final_ttfb_ns")),
            (
                "/by_method/GET/by_status_class/5xx",
                Some("response_body_ns"),
            ),
            ("/by_method/POST/by_status_class/5xx", None),
        ] {
            let group = &report[path];
            let attr = &group["phase_attribution"];
            let count = if path == "/" { 128 } else { 32 };
            assert_eq!(group["completed_requests"], count);
            assert!(group["slowest"].get("socket_cookie").is_none());
            assert_eq!(
                group["slowest"]["duration_ns"],
                attr["observed"]["slowest"]["sum_total_ns"]
            );
            for (name, samples) in [("slowest", 1), ("p95_tail", count / 20 + 1)] {
                let observed = &attr["observed"][name];
                let bounds = &group["client_bounds_ns"][name];
                let min = bounds["total_ns"][0].as_u64().unwrap();
                let max = bounds["total_ns"][1].as_u64().unwrap();
                assert_eq!(observed["samples"], samples);
                assert_eq!(
                    attr["inference"][format!("{name}_phase")],
                    serde_json::json!(phase)
                );
                let mut sum = 0;
                for (field, ns) in observed["phase_sums"].as_object().unwrap() {
                    let low = bounds[field][0].as_u64().unwrap();
                    let high = bounds[field][1].as_u64().unwrap();
                    let duration = ns.as_u64().unwrap();
                    assert!((low..=high).contains(&duration));
                    if Some(field.as_str()) == phase {
                        assert!(2 * low > max);
                    } else {
                        assert!(2 * high <= min);
                    }
                    sum += duration;
                }
                assert_eq!(observed["sum_total_ns"], sum);
                assert!((min..=max).contains(&sum));
            }
        }
    }
}

#[test]
fn http_caddy_groups_preserve_original_slots_and_independent_percentiles() {
    let proof = GROUPS.get();
    let runs = proof["observations"]["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 2);
    for run in runs {
        let groups = &run["report"];
        assert_eq!(run["sha256"], report_hash(groups.clone()));
        assert_eq!(groups.as_object().unwrap().len(), 21);
        for (path, metric) in groups.as_object().unwrap() {
            check_metric_bounds(path, metric);
        }
        for (root, method, scale) in [
            ("", "POST", 2),
            ("/by_method/GET", "GET", 1),
            ("/by_method/POST", "POST", 1),
        ] {
            let all = &groups[if root.is_empty() { "/" } else { root }];
            assert_eq!(all["samples"], scale * 256);
            let failures = &groups[format!("{root}/by_status_class/5xx")];
            assert_eq!(all["slowest"], failures["slowest"]);
            for (class, primary, secondary) in [("2xx", 200, 203), ("5xx", 503, 500)] {
                let broad = &groups[format!("{root}/by_status_class/{class}")];
                let common = &groups[format!("{root}/by_status/{primary}")];
                let rare = &groups[format!("{root}/by_status/{secondary}")];
                assert_eq!(broad["samples"], scale * 128);
                assert_eq!(common["samples"], scale * 100);
                assert_eq!(rare["samples"], scale * 28);
                assert_eq!(rare["p99_ns"], rare["slowest"]["duration_ns"]);
                assert_eq!(broad["slowest"], common["slowest"]);
                assert_ne!(broad["p99_ns"], common["p99_ns"]);
                let (socket, index, secondary_index) = match (method, class) {
                    ("GET", "2xx") => (15, 5, 4),
                    ("POST", "2xx") => (22, 7, 5),
                    ("GET", "5xx") => (29, 5, 6),
                    ("POST", "5xx") => (36, 7, 7),
                    _ => unreachable!(),
                };
                for (metric, status, socket, slot) in [
                    (common, primary, socket, index),
                    (rare, secondary, 56, secondary_index),
                ] {
                    let slow = &metric["slowest"];
                    assert_eq!(slow["method"], method);
                    assert_eq!(slow["status"], status);
                    assert_eq!(slow["socket_index"], socket);
                    assert_eq!(slow["transaction_index"], slot);
                }
            }
        }
    }
}

#[test]
fn http_caddy_percentiles_and_slowest_requests_match_client_bounds() {
    let proof = AGGREGATE.get();
    let runs = proof["observations"]["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 2);
    for run in runs {
        let report = &run["report"];
        assert_eq!(run["sha256"], report_hash(report.clone()));
        assert_eq!(report["percentile_method"], "nearest_rank");
        assert_eq!(report["completed_requests"], 128);
        assert_eq!(report["pending_requests"], 0);
        assert_eq!(report["unfinished_uploads"], 0);
        let metrics = &report["metrics"];
        for field in [
            "request_headers_ns",
            "request_body_ns",
            "final_ttfb_ns",
            "response_headers_ns",
            "response_body_ns",
            "total_ns",
            "reuse_idle_ns",
        ] {
            let metric = &metrics[field];
            let expected = if field == "reuse_idle_ns" { 112 } else { 128 };
            assert_eq!(metric["samples"], expected);
            assert_eq!(metric["slowest"]["method"], "POST");
            check_metric_bounds(field, metric);
        }
        for field in ["total_ns", "final_ttfb_ns"] {
            let slowest = &metrics[field]["slowest"];
            assert_eq!(slowest["socket_index"], 8);
            assert_eq!(slowest["transaction_index"], 5);
            assert_eq!(slowest["status"], 503);
        }
        let idle = &metrics["reuse_idle_ns"]["slowest"];
        assert_eq!(idle["socket_index"], 14);
        assert_eq!(idle["transaction_index"], 4);
        assert!(
            idle["duration_ns"].as_u64().unwrap()
                > metrics["total_ns"]["slowest"]["duration_ns"]
                    .as_u64()
                    .unwrap()
        );
    }
}
