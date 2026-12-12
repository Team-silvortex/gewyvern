//! Serial Caddy responses on one connection, then a distinct socket in the same capture.
use super::*;

const PREFIX: &[u16] = &[200, 404, 200, 404, 200, 404, 200, 503];
const FRESH: Sequence = ("fresh", &[504]);

pub(super) fn sequences(mode: &str) -> &'static [Sequence] {
    match mode {
        "frame-limit-8" => &[("reuse", PREFIX), FRESH],
        "frame-limit-9" => &[
            ("reuse", &[200, 404, 200, 404, 200, 404, 200, 503, 408]),
            FRESH,
        ],
        "frame-limit-10" => &[
            ("reuse", &[200, 404, 200, 404, 200, 404, 200, 503, 408, 413]),
            FRESH,
        ],
        _ => &[],
    }
}

pub(super) fn compare(
    mode: &str,
    exit: i32,
    report: &Value,
    summary: &Value,
    clients: &[Value],
) -> Value {
    let scenarios = sequences(mode);
    let over = scenarios[0].1.len() > PREFIX.len();
    let rows = report["connections"].as_array().unwrap();
    assert_eq!(clients.len(), 2);
    assert_eq!(rows.len(), 2);
    assert_ne!(clients[0]["socket_cookie"], clients[1]["socket_cookie"]);
    assert_eq!(exit, if over { 3 } else { 0 });
    assert_eq!(report["incomplete"], over);
    assert_eq!(summary["coverage"]["nonzero_counters"], json!({}));
    assert_eq!(summary["coverage"]["connections_with_samples"], 2);
    assert_eq!(summary["pending_requests"], 0);
    assert_eq!(summary["unfinished_uploads"], 0);
    assert_eq!(summary["completed_requests"], 9);
    assert_eq!(summary["metrics"]["total_ns"]["samples"], 9);
    assert_eq!(summary["by_status"]["503"]["completed_requests"], 1);
    assert_eq!(summary["by_status"]["504"]["completed_requests"], 1);
    for excluded in ["408", "413"] {
        assert!(summary["by_status"].get(excluded).is_none());
    }
    let mut cases = json!({});
    for (client, &(name, replies)) in clients.iter().zip(scenarios) {
        assert_eq!(client["name"], name);
        assert_eq!(client["client_statuses"], json!(replies));
        let row = rows
            .iter()
            .find(|r| r["socket_cookie"] == client["socket_cookie"])
            .unwrap();
        assert_eq!(row["local_port"], client["local_port"]);
        let expected = if name == "reuse" { PREFIX } else { FRESH.1 };
        let transactions = row["transactions"].as_array().unwrap();
        assert_eq!(transactions.len(), expected.len());
        for (tx, &code) in transactions.iter().zip(expected) {
            assert_eq!(tx["method"], "POST");
            assert_eq!(tx["status"], code);
            assert!(tx["final_ttfb_ns"].is_u64());
        }
        if name == "reuse" && over {
            assert_eq!(row["outcome"], "limit_reached");
            assert_eq!(
                row["frame_limit"],
                json!({"per_direction":8,"request":true,"response":true})
            );
        } else {
            assert_eq!(row["outcome"], "framed");
            assert!(row.get("frame_limit").is_none());
        }
        let status = expected.last().unwrap().to_string();
        let slowest = &summary["by_status"][status]["metrics"]["total_ns"]["slowest"];
        assert_eq!(slowest["socket_cookie"], client["socket_cookie"]);
        assert_eq!(slowest["transaction_index"], expected.len() - 1);
        cases[name] = json!({"client_statuses":client["client_statuses"],
            "timed_statuses":transactions.iter().map(|tx| &tx["status"]).collect::<Vec<_>>(),
            "outcome":row["outcome"], "last_status_slot":slowest["transaction_index"]});
        if let Some(limit) = row.get("frame_limit") {
            cases[name]["frame_limit"] = limit.clone();
        }
    }
    json!({"exit":exit, "cases":cases, "coverage":summary["coverage"],
        "completed_requests":summary["completed_requests"],"pending_requests":summary["pending_requests"]})
}
