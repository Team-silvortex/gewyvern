use super::{
    AGGREGATE, ATTRIBUTION, CLASSES, CONTINUITY, COVERAGE, FRAME_LIMIT, GROUPS, LIFETIME,
    READ_WINDOW, ROLLING, SPANS, report_hash,
};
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
fn lifetime_histograms_locate_retired_maxima_and_overlap_independent_client_bounds() {
    let proof = LIFETIME.get();
    let mut report = ROLLING.get()["observations"]["report"].clone();
    let mixed = &proof["added"]["rolling"]["/cases"]["rolling-lifetime"];
    report["cases"]["rolling-lifetime"] = mixed.clone();
    for build in [proof, READ_WINDOW.get(), SPANS.get()] {
        report["product"] = build["product"].clone();
        assert_eq!(
            report_hash(report.clone()),
            build["checks"]["summary_sha256"]["rolling"]
        );
    }
    let classes = CLASSES.get();
    report["cases"]["rolling-classes"] =
        classes["added"]["rolling"]["/cases"]["rolling-classes"].clone();
    for build in [
        classes,
        super::FIELD_LINES.get(),
        super::STAGE_COST.get(),
        super::STATUS_LINE.get(),
        super::CONTENT_LENGTH.get(),
    ] {
        report["product"] = build["product"].clone();
        assert_eq!(
            report_hash(report.clone()),
            build["checks"]["summary_sha256"]["rolling"]
        );
    }
    assert_eq!(mixed["client_replies"], 112);
    assert_eq!(mixed["first_transaction_index"], 104);
    assert_eq!(mixed["idle_samples"], 111);
    assert_eq!(mixed["exit"], 0);
    let runs = proof["observations"]["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 2);
    for run in runs {
        assert_eq!(run["completed_requests"], 112);
        assert_eq!(run["methods"].as_object().unwrap().len(), 7);
        for method in ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"] {
            assert_eq!(run["methods"][method], 16);
        }
        let bounds = &run["client_bounds_ns"];
        for metric in ["headers", "total"] {
            let dist = &run[metric];
            assert_eq!(dist["samples"], 112);
            let slow = &dist["slowest"];
            assert!(slow.get("socket_cookie").is_none());
            assert_eq!(slow["socket_transaction_index"], 5);
            assert_eq!(slow["method"], "DELETE");
            assert_eq!(slow["status"], 503);
            let maximum = slow["duration_ns"].as_u64().unwrap();
            let interval = |v: &Value| (v[0].as_u64().unwrap(), v[1].as_u64().unwrap());
            let (lo, hi) = interval(&bounds["slowest"]);
            assert!((lo..=hi).contains(&maximum));
            for p in ["p50", "p95", "p99"] {
                let (a, b) = interval(&dist[format!("{p}_range_ns")]);
                let (low, high) = interval(&bounds[p]);
                assert!(
                    a <= b && b <= maximum && low <= high && low <= b && a <= high,
                    "{metric}/{p}"
                );
            }
        }
    }
}

#[test]
fn lifetime_status_evidence_preserves_errors_outside_the_retained_window() {
    let proof = CLASSES.get();
    let case = &proof["added"]["rolling"]["/cases"]["rolling-classes"];
    assert_eq!(case["exit"], 0);
    assert_eq!(case["client_replies"], 416);
    assert_eq!(case["first_transaction_index"], 408);
    assert_eq!(case["retained_200"], 8);
    assert_eq!(case["by_status"].as_object().unwrap().len(), 8);
    for code in [200, 201, 302, 307, 404, 413, 503, 504] {
        let n = if code == 200 { 59 } else { 51 };
        assert_eq!(
            case["by_status"][code.to_string()],
            json!({"completed_requests":n})
        );
    }
    let runs = proof["observations"]["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 2);
    for run in runs {
        for (i, (method, code)) in [("GET", 200), ("HEAD", 302), ("POST", 404), ("PUT", 503)]
            .into_iter()
            .enumerate()
        {
            let class = format!("{}xx", i + 2);
            let dist = &run[&class];
            assert_eq!(dist["samples"], if i == 0 { 110 } else { 102 });
            let peak = &dist["slowest"];
            assert_eq!(case["retired_peak_indices"][&class], i);
            assert_eq!(peak["socket_transaction_index"], i);
            assert_eq!(peak["method"], method);
            assert_eq!(peak["status"], code);
            assert!(peak.get("socket_cookie").is_none());
            let max = peak["duration_ns"].as_u64().unwrap();
            let mut prev = (0, 0);
            for field in ["p50", "p95", "p99", "slowest"] {
                let bounds = |v: &Value| (v[0].as_u64().unwrap(), v[1].as_u64().unwrap());
                let (lo, hi) = bounds(&dist["client_bounds_ns"][field]);
                let (a, b) = if field == "slowest" {
                    (max, max)
                } else {
                    bounds(&dist[format!("{field}_range_ns")])
                };
                assert!(prev.0 <= a && prev.1 <= b && a <= b && lo <= hi && lo <= b && a <= hi);
                prev = (a, b);
            }
        }
    }
}

#[test]
fn rolling_retains_a_suffix_but_does_not_evict_unanswered_requests() {
    let proof = ROLLING.get();
    let report = &proof["observations"]["report"];
    assert_eq!(report["product"], proof["product"]);
    assert_eq!(
        report_hash(report.clone()),
        proof["checks"]["summary_sha256"]["rolling"]
    );
    let caddy = &report["cases"]["rolling-caddy"];
    assert_eq!(caddy["exit"], 0);
    assert_eq!(caddy["timed_samples"], 33);
    assert_eq!(caddy["idle_samples"], 31);
    assert_eq!(
        caddy["window"],
        json!({"sample_scope":"retained_transactions",
        "retired_completed_requests":252, "observed_completed_requests":285})
    );
    let pattern = [200, 404, 503, 200, 408, 413, 404];
    for (name, count) in [
        ("exact", 8),
        ("one-over", 9),
        ("two-over", 10),
        ("many-wraps", 257),
    ] {
        let row = &caddy["cases"][name];
        assert_eq!(row["client_replies"], count);
        assert_eq!(row["first_transaction_index"], count - 8);
        assert_eq!(
            row["statuses"],
            json!(
                (count - 8..count)
                    .map(|i| pattern[i % pattern.len()])
                    .collect::<Vec<_>>()
            )
        );
    }
    assert_eq!(caddy["cases"]["fresh"]["statuses"], json!([504]));

    let wire = &report["cases"]["timing-rolling"];
    assert_eq!(wire["exit"], 3);
    assert_eq!(wire["zero_counters"], true);
    let cases = &wire["cases"];
    assert_eq!(cases["interim-pipeline"]["first_transaction_index"], 4);
    assert_eq!(
        cases["interim-pipeline"]["transactions"][3],
        json!(["HEAD", [103], 200])
    );
    assert_eq!(cases["rolling-eof"]["outcome"], "close_delimited");
    assert_eq!(
        cases["rolling-upload"]["upload_progress"],
        json!({"framing":"content_length",
        "interim_statuses":[100],"method":"POST","observed_bytes":2,"phase":"data","remaining_bytes":2})
    );
    for name in ["request-limit", "interim-limit"] {
        assert_eq!(cases[name]["first_transaction_index"], 0);
        assert_eq!(cases[name]["outcome"], "limit_reached");
        assert_eq!(
            cases[name]["frame_limit"],
            json!({"per_direction":8,"request":name=="request-limit","response":true})
        );
    }
    assert_eq!(
        cases["interim-limit"]["transactions"],
        json!([["GET", vec![103; 8], null]])
    );
}

#[test]
fn socket_frame_limit_keeps_the_verified_prefix_and_a_fresh_socket() {
    let proof = FRAME_LIMIT.get();
    let mut capacity = COVERAGE.get()["observations"]["report"].clone();
    capacity["product"] = proof["product"].clone();
    assert_eq!(
        report_hash(capacity),
        proof["checks"]["summary_sha256"]["coverage"]
    );
    let added = &proof["added"]["timing"];
    let both = json!({"per_direction":8,"request":true,"response":true});
    assert_eq!(
        added["/cases/timing-errors/cases/request-limit"]["frame_limit"],
        both
    );
    assert_eq!(
        added["/cases/timing-errors/cases/interim-limit"]["frame_limit"],
        json!({"per_direction":8,"request":false,"response":true})
    );

    let statuses = [200, 404, 200, 404, 200, 404, 200, 503, 408, 413];
    for count in 8..=10 {
        let run = &added["/cases"][format!("frame-limit-{count}")];
        let reuse = &run["cases"]["reuse"];
        let fresh = &run["cases"]["fresh"];
        assert_eq!(reuse["client_statuses"], json!(&statuses[..count]));
        assert_eq!(reuse["timed_statuses"], json!(&statuses[..8]));
        assert_eq!(reuse["last_status_slot"], 7);
        if count == 8 {
            assert_eq!(reuse["outcome"], "framed");
            assert!(reuse.get("frame_limit").is_none());
        } else {
            assert_eq!(reuse["outcome"], "limit_reached");
            assert_eq!(reuse["frame_limit"], both);
        }
        assert_eq!(fresh["client_statuses"], json!([504]));
        assert_eq!(fresh["timed_statuses"], json!([504]));
        assert_eq!(fresh["last_status_slot"], 0);
        assert_eq!(fresh["outcome"], "framed");
        assert_eq!(run["completed_requests"], 9);
        assert_eq!(run["pending_requests"], 0);
        assert_eq!(run["exit"], if count == 8 { 0 } else { 3 });
        assert_eq!(run["coverage"]["incomplete"], count > 8);
        assert_eq!(run["coverage"]["nonzero_counters"], json!({}));
        assert_eq!(run["coverage"]["connections_with_samples"], 2);
    }
}

#[test]
fn coverage_separates_missing_connections_from_early_responses_and_pending_requests() {
    let proof = COVERAGE.get();
    let mut report = proof["observations"]["report"].clone();
    report["product"] = proof["product"].clone();
    assert_eq!(
        report_hash(report.clone()),
        proof["checks"]["summary_sha256"]["coverage"]
    );
    let cases = &report["cases"];
    for (mode, sockets, replies, samples, exit) in [
        ("full", 64, 65, 65, 0),
        ("over", 65, 68, 65, 3),
        ("fresh", 2, 5, 5, 0),
    ] {
        let run = &cases[format!("timing-coverage-{mode}")];
        assert_eq!(run["client_connections"], sockets);
        assert_eq!(run["client_completions"], replies);
        assert_eq!(run["completed_requests"], samples);
        assert_eq!(run["pending_requests"], 0);
        assert_eq!(run["exit"], exit);
        let coverage = &run["coverage"];
        assert_eq!(coverage["incomplete"], mode == "over");
        assert_eq!(coverage["reported_connections"], sockets.min(64));
        assert_eq!(coverage["connections_with_samples"], sockets.min(64));
        assert_eq!(coverage["connections_without_samples"], 0);
        assert_eq!(run["status_counts"]["404"], 1);
        assert_eq!(
            run["status_counts"]["503"],
            if mode == "fresh" { 3 } else { 0 }
        );
        let counters = &coverage["nonzero_counters"];
        if mode == "over" {
            for counter in ["admission_failures", "unanchored_payload_packets"] {
                assert!(counters[counter].as_u64().unwrap() > 0);
            }
        } else {
            assert_eq!(counters, &json!({}));
        }
    }
    let early = &cases["timing-coverage-early"];
    assert_eq!(early["client_statuses"], json!([404, 200]));
    assert_eq!(early["exit"], 3);
    assert_eq!(early["pending_signal"], "early_final_headers");
    assert_eq!(early["sampled_status"], 404);
    assert_eq!(early["upload"]["observed_bytes"], 0);
    assert_eq!(early["upload"]["remaining_bytes"], 18);
    assert_eq!(
        early["coverage"]["by_outcome"],
        json!({"unmatched_response":1})
    );
    assert_eq!(early["coverage"]["connections_with_samples"], 1);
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
