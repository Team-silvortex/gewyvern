//! Compare client completions with the subset admitted to a bounded capture.
use super::*;

const LIMIT: usize = 64;
const FULL: &str = "timing-coverage-full";
const OVER: &str = "timing-coverage-over";
const FRESH: &str = "timing-coverage-fresh";
const EARLY: &str = "timing-coverage-early";

pub(super) fn handles(mode: &str) -> bool {
    matches!(mode, FULL | OVER | FRESH | EARLY)
}

pub(super) fn clients(
    mode: &str,
    port: u16,
    dir: &Path,
    record: impl Fn(&str, &TcpStream, Vec<u16>) -> Value,
) -> Vec<Value> {
    let mut clients = Vec::new();
    let mut first = connect(port);
    if mode == EARLY {
        let prefix = read_response(&mut first, 404, false, dir).0;
        // Keep the entire second POST body back. A static response on a
        // closing connection need not wait for the upload to finish.
        let headers = format!(
            "POST /{PATH_MARKER}/200 HTTP/1.1\r\nHost: localhost\r\nX-Lab: {REQUEST_HEADER}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            REQUEST_BODY.len()
        );
        first.write_all(headers.as_bytes()).unwrap();
        let early = read_reply(&mut first, 200, false, dir).0;
        return vec![record("early", &first, vec![prefix, early])];
    }
    let mut statuses = vec![read_response(&mut first, 200, false, dir).0];
    if mode != FRESH {
        for _ in 1..LIMIT {
            let mut stream = connect(port);
            let code = read_response(&mut stream, 200, true, dir).0;
            clients.push(record("fill", &stream, vec![code]));
        }
    }
    if mode != FULL {
        // Several requests on one connection: packet counters cannot be used
        // as a substitute for either the connection count or request count.
        let mut stream = connect(port);
        let replies = (0..3)
            .map(|i| read_response(&mut stream, 503, i == 2, dir).0)
            .collect();
        clients.push(record("probe", &stream, replies));
    }
    statuses.push(read_response(&mut first, 404, true, dir).0);
    clients.push(record("reuse", &first, statuses));
    clients
}

pub(super) fn compare(
    mode: &str,
    exit: i32,
    report: &Value,
    summary: &Value,
    clients: &[Value],
) -> Value {
    let over = mode == OVER;
    let admitted = if mode == FRESH { 2 } else { LIMIT };
    let rows = report["connections"].as_array().unwrap();
    if mode == EARLY {
        assert_eq!(exit, 3);
        assert_eq!(clients.len(), 1);
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["socket_cookie"], clients[0]["socket_cookie"]);
        assert_eq!(row["local_port"], clients[0]["local_port"]);
        assert_eq!(clients[0]["client_statuses"], json!([404, 200]));
        assert_eq!(row["outcome"], "unmatched_response");
        assert_eq!(row["pending_signal"], "early_final_headers");
        assert_eq!(row["transactions"].as_array().unwrap().len(), 1);
        assert_eq!(row["transactions"][0]["status"], 404);
        let upload = &row["upload_progress"];
        assert_eq!(upload["method"], "POST");
        assert_eq!(upload["observed_bytes"], 0);
        assert_eq!(upload["remaining_bytes"], REQUEST_BODY.len());
        assert_eq!(summary["completed_requests"], 1);
        assert_eq!(summary["pending_requests"], 0);
        assert_eq!(summary["unfinished_uploads"], 1);
        assert_eq!(summary["coverage"]["connections_with_samples"], 1);
        assert_eq!(summary["coverage"]["incomplete"], true);
        assert_eq!(summary["coverage"]["nonzero_counters"], json!({}));
        assert!(summary["by_status"].get("200").is_none());
        return json!({"exit":exit, "client_statuses":clients[0]["client_statuses"],
            "sampled_status":row["transactions"][0]["status"],"pending_signal":row["pending_signal"],
            "upload":upload,"coverage":summary["coverage"]});
    }
    assert_eq!(clients.len(), admitted + usize::from(over));
    assert_eq!(rows.len(), admitted);
    assert_eq!(exit, if over { 3 } else { 0 });
    assert_eq!(report["incomplete"], over);
    let counters = &report["counters"];
    assert_eq!(counters["invalid_packets"], 0);
    assert_eq!(counters["missing_cookie"], 0);
    for name in ["admission_failures", "unanchored_payload_packets"] {
        assert_eq!(counters[name].as_u64().unwrap() > 0, over, "{name}");
    }

    let mut received = 0;
    let mut observed = 0;
    for client in clients {
        let statuses = client["client_statuses"].as_array().unwrap();
        received += statuses.len();
        let row = rows
            .iter()
            .find(|row| row["socket_cookie"] == client["socket_cookie"]);
        if over && client["name"] == "probe" {
            assert!(row.is_none());
            continue;
        }
        let row = row.unwrap();
        assert_eq!(row["outcome"], "framed");
        assert_eq!(row["local_port"], client["local_port"]);
        let transactions = row["transactions"].as_array().unwrap();
        assert_eq!(transactions.len(), statuses.len());
        for (tx, status) in transactions.iter().zip(statuses) {
            assert_eq!(tx["method"], "POST");
            assert_eq!(tx["status"], *status);
        }
        observed += transactions.len();
    }
    assert_eq!(received - observed, if over { 3 } else { 0 });
    assert_eq!(summary["completed_requests"], observed);
    assert_eq!(summary["metrics"]["total_ns"]["samples"], observed);
    assert_eq!(summary["pending_requests"], 0);
    assert_eq!(summary["unfinished_uploads"], 0);
    assert_eq!(summary["by_status"]["404"]["completed_requests"], 1);
    if mode == FRESH {
        assert_eq!(summary["by_status"]["503"]["completed_requests"], 3);
    } else {
        assert!(summary["by_status"].get("503").is_none());
    }
    let coverage = &summary["coverage"];
    assert_eq!(coverage["incomplete"], over);
    assert_eq!(coverage["connections_with_samples"], admitted);
    assert_eq!(coverage["connections_without_samples"], 0);
    assert_eq!(coverage["by_outcome"], json!({"framed":admitted}));
    json!({"exit":exit,"client_connections":clients.len(),"client_completions":received,
        "completed_requests":observed,"pending_requests":0,"coverage":coverage,
        "status_counts":{"200":summary["by_status"]["200"]["completed_requests"],
            "404":1,"503":if mode == FRESH {3} else {0}}})
}

#[test]
#[ignore = "Linux root/BPF, Caddy; new GEWY_HTTP_COVERAGE_OUT directory"]
fn production_http_coverage() {
    let out = PathBuf::from(std::env::var_os("GEWY_HTTP_COVERAGE_OUT").unwrap());
    assert!(out.is_absolute());
    fs::create_dir(&out).unwrap();
    let scope = isolate();
    let product = CaptureProduct::workspace();
    let mut cases = json!({});
    for mode in [FULL, OVER, FRESH, EARLY] {
        cases[mode] = run_case(&product, &scope, &out.join(mode), mode, Observation::Timing);
    }
    let proof = json!({"schema_version":1, "arch":std::env::consts::ARCH,
        "kernel":fs::read_to_string("/proc/sys/kernel/osrelease").unwrap().trim(),
        "caddy_version":command_version(Path::new(CADDY),"version"),
        "caddy_sha256":hash(&fs::read(CADDY).unwrap()),
        "product":{"version":product.checked_version(),"cli_sha256":hash(&fs::read(&product.cli).unwrap())},
        "cases":cases});
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&proof).unwrap(),
    )
    .unwrap();
}
