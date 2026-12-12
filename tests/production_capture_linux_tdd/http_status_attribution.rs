//! Check the CLI against raw transactions and a second, client-only tail selection.
use super::*;

pub(super) struct Case {
    pub method: &'static str,
    pub status: u16,
    pub upload_ms: u64,
    pub wait_ms: u64,
    pub response_ms: u64,
}

pub(super) fn case(i: usize) -> Case {
    let lane = (i + i / REQUESTS) % 4;
    let (method, status) = [("POST", 200), ("GET", 201), ("GET", 503), ("POST", 500)][lane];
    // Two separated outliers in each 32-request cohort. The last lane
    // splits time three ways so the largest phase is NOT a majority.
    let [upload_ms, wait_ms, response_ms] = match i / 4 {
        11 => [[130, 0, 0], [0, 170, 0], [0, 0, 226], [105, 80, 87]][lane],
        21 => [[52, 0, 0], [0, 75, 0], [0, 0, 102], [46, 38, 35]][lane],
        _ => [0; 3],
    };
    Case {
        method,
        status,
        upload_ms,
        wait_ms,
        response_ms,
    }
}

pub(super) fn expected(requests: &[(u64, usize, &Value)], total: &Value) -> Value {
    if requests.is_empty() {
        return Value::Null;
    }
    let slow = &total["slowest"];
    let slow_cookie = slow["socket_cookie"]
        .as_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    let mut result =
        json!({"observed":{}, "inference":{"rule":"strict_majority_of_observed_time"}});
    for name in ["slowest", "p95_tail"] {
        let mut samples = 0;
        let mut sums = [0u64; 5];
        for &(cookie, index, tx) in requests {
            let selected = if name == "slowest" {
                cookie == slow_cookie && slow["transaction_index"] == index
            } else {
                duration(tx, "total_ns").unwrap() >= total["p95_ns"].as_u64().unwrap()
            };
            if selected {
                samples += 1;
                for (sum, field) in sums.iter_mut().zip(METRICS) {
                    *sum += tx[field].as_u64().unwrap();
                }
            }
        }
        let ns: u64 = sums.iter().sum();
        let mut phases = json!({});
        let mut majority = None;
        for (field, sum) in METRICS.into_iter().zip(sums) {
            phases[field] = json!(sum);
            if sum > ns - sum {
                majority = Some(field);
            }
        }
        result["observed"][name] = json!({"samples":samples,"sum_total_ns":ns,"phase_sums":phases});
        result["inference"][format!("{name}_phase")] = json!(majority);
    }
    result
}

type Sample<'a> = (usize, &'a Value);

fn bound(samples: &[Sample<'_>], key: &str, edge: usize) -> u64 {
    samples
        .iter()
        .map(|(_, bounds)| bounds[key][edge].as_u64().unwrap())
        .sum()
}

fn verify(path: &str, attr: &Value, name: &str, sorted: &[Sample<'_>], count: usize) -> Value {
    let (selected, rest) = sorted.split_at(count);
    let cutoff = selected.last().unwrap().1["total_ns"][0].as_u64().unwrap();
    assert!(
        rest.iter()
            .all(|(_, sample)| sample["total_ns"][1].as_u64().unwrap() < cutoff),
        "{path}/{name}: overlapping client intervals cannot prove membership"
    );
    let observed = &attr["observed"][name];
    assert_eq!(observed["samples"], count);
    let range = |key: &str| [bound(selected, key, 0), bound(selected, key, 1)];
    let [min, max] = range("total_ns");
    assert!((min..=max).contains(&observed["sum_total_ns"].as_u64().unwrap()));
    let mut bounds = json!({"total_ns":[min,max]});
    let mut majority = None;
    for field in &METRICS[..5] {
        let [low, high] = range(field);
        let measured = observed["phase_sums"][field].as_u64().unwrap();
        assert!((low..=high).contains(&measured), "{path}/{name}/{field}");
        bounds[field] = json!([low, high]);
        if 2 * low > max {
            majority = Some(*field);
        } else {
            assert!(
                2 * high <= min,
                "{path}/{name}/{field}: client bounds inconclusive"
            );
        }
    }
    assert_eq!(
        attr["inference"][format!("{name}_phase")],
        json!(majority),
        "{path}/{name}"
    );
    bounds
}

pub(super) fn compare(summary: &Value, clients: &[Value]) -> Value {
    let mut groups = BTreeMap::<String, Vec<_>>::new();
    for (socket, client) in clients.iter().enumerate() {
        for index in 0..REQUESTS {
            let i = socket * REQUESTS + index;
            let status = client["client_statuses"][index].as_u64().unwrap();
            for path in paths(case(i).method, status) {
                groups
                    .entry(path)
                    .or_default()
                    .push((i, &client["bounds"][index]));
            }
        }
    }
    assert_eq!(groups.len(), 17);
    let mut reports = json!({});
    for (path, mut samples) in groups {
        samples.sort_unstable_by_key(|(_, bounds)| {
            std::cmp::Reverse(bounds["total_ns"][0].as_u64().unwrap())
        });
        let group = summary.pointer(&path).unwrap();
        assert_eq!(group["completed_requests"], samples.len());
        let slow = &group["metrics"]["total_ns"]["slowest"];
        let i = samples[0].0;
        assert_eq!(slow["socket_index"], i / REQUESTS);
        assert_eq!(slow["transaction_index"], i % REQUESTS);
        let attr = &group["phase_attribution"];
        let single = verify(&path, attr, "slowest", &samples, 1);
        let tail = verify(&path, attr, "p95_tail", &samples, samples.len() / 20 + 1);
        if path.is_empty() || path.contains("/by_method/") && path.contains("/by_status_class/") {
            reports[if path.is_empty() { "/" } else { &path }] = json!({
                "completed_requests": samples.len(), "slowest": slow, "phase_attribution": attr,
                "client_bounds_ns":{"slowest":single, "p95_tail":tail}
            });
        }
    }
    reports
}
