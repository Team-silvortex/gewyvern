use ring::digest::{Context, SHA256};
use serde_json::{Value, json};
use std::{fs, io::Read, path::Path};

// CLI, exact libtest case, output variable, representative real-peer report and wire kind.
const CASES: [(&str, &str, &str, &str, &str); 10] = [
    (
        "capture-http-status",
        "http_status::caddy::production_cli_caddy",
        "GEWY_HTTP_CADDY_OUT",
        "complete/report.json",
        "http11_first_response_status",
    ),
    (
        "capture-http2",
        "http2::production_cli_http2",
        "GEWY_H2_OUT",
        "report.json",
        "http2_server_frames",
    ),
    (
        "capture-redis-resp",
        "redis_resp::production_cli_redis_resp",
        "GEWY_REDIS_RESP_OUT",
        "pipeline/report.json",
        "redis_resp2_reply_frames",
    ),
    (
        "capture-postgres",
        "postgres::production_cli_postgres",
        "GEWY_PG_OUT",
        "transaction/report.json",
        "postgres_v3_backend_events",
    ),
    (
        "capture-memcached",
        "memcached::production_cli_memcached",
        "GEWY_MC_OUT",
        "mixed/report.json",
        "memcached_binary_replies",
    ),
    (
        "capture-mysql",
        "mysql::production_cli_mysql",
        "GEWY_MY_OUT",
        "mixed/report.json",
        "mysql_classic_single_column",
    ),
    (
        "capture-mqtt",
        "mqtt::production_cli_mqtt",
        "GEWY_MQ_OUT",
        "resume/report.json",
        "mqtt311_broker_frames",
    ),
    (
        "capture-nats",
        "nats::production_cli_nats",
        "GEWY_NATS_OUT",
        "broker/report.json",
        "nats_core_messages",
    ),
    (
        "capture-dns-tcp",
        "dns_fallback::production_cli_dns_fallback",
        "GEWY_DNS_FALLBACK_OUT",
        "fallback/report.json",
        "dns_tcp_frames",
    ),
    (
        "capture-smtp",
        "smtp::production_cli_smtp",
        "GEWY_SMTP_OUT",
        "accepted/report.json",
        "smtp_data_turns",
    ),
];

fn sha256(mut reader: impl Read) -> String {
    let mut digest = Context::new(&SHA256);
    let mut buffer = [0; 32 * 1024];
    loop {
        let n = reader.read(&mut buffer).unwrap();
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in digest.finish().as_ref() {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

fn real_peer_report(kind: &str, reader: impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    const MAX: u64 = 1024 * 1024;
    reader
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX {
        return Err("oversized real-peer report".into());
    }
    let report: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if report["schema_version"] != 1 || report["kind"] != kind {
        return Err(format!("expected a {kind} v1 report"));
    }
    if report["incomplete"] != false || report["connections"].as_array().is_none_or(Vec::is_empty) {
        return Err("expected a complete real-peer report with observed connections".into());
    }
    Ok(sha256(bytes.as_slice()))
}

#[cfg(target_os = "linux")]
#[test]
fn campaign_cases_are_registered_as_ignored_linux_tests() {
    use std::process::Command;
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--list", "--ignored"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let list = String::from_utf8(output.stdout).unwrap();
    for (_, case, _, _, _) in CASES {
        assert!(
            list.lines().any(|l| l == format!("{case}: test")),
            "missing exact ignored test: {case}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "real Linux peers; root/BPF and pinned local images; GEWY_TCP_CAMPAIGN_OUT=fresh-directory"]
fn real_peers() {
    use std::{os::unix::fs::DirBuilderExt, path::PathBuf, process::Command};
    assert_eq!(
        unsafe { libc::geteuid() },
        0,
        "requires an authorized Linux lab; do not run cargo as root"
    );
    campaign_cases_are_registered_as_ignored_linux_tests();
    let root =
        PathBuf::from(std::env::var_os("GEWY_TCP_CAMPAIGN_OUT").expect("fresh evidence path"));
    assert!(root.is_absolute());
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&root)
        .expect("evidence directory must be new");
    let harness = std::env::current_exe().unwrap();
    let cli_digest = || sha256(fs::File::open(env!("CARGO_BIN_EXE_gewyvern")).unwrap());
    let cli_before = cli_digest();
    let identity = fs::read("/etc/machine-id").unwrap();
    let id = std::str::from_utf8(&identity).unwrap().trim();
    assert!(
        id.len() == 32
            && id.bytes().all(|c| c.is_ascii_hexdigit())
            && id.bytes().any(|c| c != b'0')
    );
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap();
    let mut peers = Vec::new();
    for (cli, case, env, report, kind) in CASES {
        let dir = root.join(cli);
        let log = fs::File::create(root.join(format!("{cli}.log"))).unwrap();
        eprintln!("checking {cli} against its real peer");
        let status = Command::new(&harness)
            .args(["--ignored", "--exact", case, "--nocapture"])
            .env(env, &dir)
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "{case} failed; inspect {cli}.log in the private evidence directory"
        );
        let file =
            fs::File::open(dir.join(report)).unwrap_or_else(|e| panic!("{cli}/{report}: {e}"));
        let hash = real_peer_report(kind, file).unwrap_or_else(|e| panic!("{cli}/{report}: {e}"));
        peers.push(json!({"cli":cli,"passed_test":case,"real_peer_report":format!("{cli}/{report}"),"report_sha256":hash}));
    }
    assert_eq!(cli_before, cli_digest(), "CLI changed during the suite");
    let summary = json!({
        "schema_version": 1, "scope": "single-host-plaintext-ipv4-loopback",
        "host_fingerprint": format!("sha256:{}", sha256(identity.as_slice())),
        "kernel": kernel.trim(), "arch": std::env::consts::ARCH,
        "cli_sha256":cli_before, "test_binary_sha256":sha256(fs::File::open(harness).unwrap()),
        "peers":peers
    });
    fs::write(
        root.join("summary.tmp"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
    fs::rename(root.join("summary.tmp"), root.join("summary.json")).unwrap();
}

#[test]
fn plan_matches_scored_cli_surfaces() {
    use std::collections::BTreeSet;
    let catalog: Value = serde_json::from_reader(
        fs::File::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("project/status/catalog.json"))
            .unwrap(),
    )
    .unwrap();
    let cell = catalog["cells"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["feature"] == "scoped-tcp-observers")
        .unwrap();
    let surfaces: BTreeSet<_> = cell["contract"]["surfaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    assert_eq!(
        CASES.map(|c| c.0).into_iter().collect::<BTreeSet<_>>(),
        surfaces
    );
    assert_eq!(
        CASES
            .map(|c| c.1)
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len(),
        CASES.len()
    );
    assert_eq!(
        CASES
            .map(|c| c.2)
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len(),
        CASES.len()
    );
}

#[test]
fn incomplete_empty_or_oversized_reports_are_not_evidence() {
    let preflight = fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/fixtures/gewyvern_http2_cloud_preflight_20261207.json"),
    )
    .unwrap();
    let control: Value = serde_json::from_slice(&preflight).unwrap();
    assert_eq!(control["userspace_control"]["node_exit_code"], 0);
    assert_eq!(control["product_capture"]["status"], "not_started");
    assert!(real_peer_report("http2_server_frames", preflight.as_slice()).is_err());
    let kind = CASES[0].4;
    assert!(real_peer_report(kind, &[][..]).is_err());
    assert!(real_peer_report(kind, std::io::repeat(b' ')).is_err());
    for bad in [
        json!({}),
        json!({"schema_version":1,"kind":kind,"incomplete":false,"connections":[]}),
        json!({"schema_version":1,"kind":kind,"incomplete":true,"connections":[{}]}),
        json!({"schema_version":1,"kind":CASES[1].4,"incomplete":false,"connections":[{}]}),
        json!({"schema_version":2,"kind":kind,"incomplete":false,"connections":[{}]}),
    ] {
        assert!(real_peer_report(kind, bad.to_string().as_bytes()).is_err());
    }
    let report =
        json!({"schema_version":1,"kind":kind,"incomplete":false,"connections":[{}]}).to_string();
    assert_eq!(
        real_peer_report(kind, report.as_bytes()).unwrap(),
        sha256(report.as_bytes())
    );
}
