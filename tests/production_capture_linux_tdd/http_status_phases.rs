//! Independent checks on durations, not a reconstruction from parser timestamps.
use super::*;

pub(in super::super) fn check(tx: &Value, client: &Value, i: usize, serial: bool) {
    let name = client["name"].as_str().unwrap();
    let total = client["elapsed_ns"].as_u64().unwrap();
    let mut sum = 0;
    let mut expected = json!({"method":tx["method"], "status":tx["status"],
        "interim_statuses":tx["interim_statuses"]});
    for field in [
        "reuse_idle_ns",
        "request_headers_ns",
        "request_body_ns",
        "final_ttfb_ns",
        "response_headers_ns",
        "response_body_ns",
    ] {
        let measured = match field {
            "reuse_idle_ns" => serial && i > 0,
            "request_headers_ns" | "request_body_ns" => true,
            _ => !tx["status"].is_null(),
        };
        expected[field] = if measured {
            let ns = tx[field]
                .as_u64()
                .unwrap_or_else(|| panic!("{name}/{i}: missing {field}"));
            sum += ns;
            json!(ns)
        } else {
            Value::Null
        };
    }
    assert_eq!(tx, &expected, "{name}/{i}");
    assert!(
        sum <= total,
        "{name}/{i}: phases exceed client elapsed time"
    );
    if matches!(
        tx["method"].as_str(),
        Some("GET" | "HEAD" | "OPTIONS" | "DELETE")
    ) {
        assert_eq!(tx["request_body_ns"], 0);
    }
    if !tx["status"].is_null()
        && (tx["method"] == "HEAD" || tx["status"] == 204 || tx["status"] == 304)
    {
        assert_eq!(tx["response_body_ns"], 0);
    }
    let paused = match (name, i) {
        ("split-patch", 0) => "request_headers_ns",
        ("upload-resume", 0) => "request_body_ns",
        ("header-retry", 0) => "response_headers_ns",
        ("body-retry", 1) | ("empty-body", 0) => "response_body_ns",
        _ => "",
    };
    if !paused.is_empty() {
        assert!(
            tx[paused].as_u64().unwrap() >= 80_000_000,
            "{name}/{paused}"
        );
    }
    if i == 1
        && let Some(bounds) = client["phase_bounds_ns"].as_object()
    {
        for (field, range) in bounds {
            let min = range[0].as_u64().unwrap();
            let max = range[1].as_u64().unwrap();
            let ns = tx[field].as_u64().unwrap();
            assert!(
                (min..=max).contains(&ns),
                "{name}/{field}: {ns} outside {min}..={max}"
            );
        }
    }
}
