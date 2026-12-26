use super::*;

fn help(sandbox: &Sandbox, args: &[&str]) -> String {
    let out = sandbox.gewyvern_command().args(args).output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{args:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn catalog_matches_dispatch_root_help_and_unknown_command_guidance() {
    let sandbox = Sandbox::new("evidence-readers");
    let catalog = help(&sandbox, &["evidence", "--help"]);
    assert_eq!(catalog, help(&sandbox, &["evidence", "-h"]));
    assert!(help(&sandbox, &["--help"]).contains(catalog.trim_end()));

    let names = [
        "dns",
        "http",
        "http2",
        "grpc",
        "otlp",
        "redis",
        "postgres",
        "mysql",
        "memcached",
        "mqtt",
        "kafka",
        "amqp",
        "nats",
        "smtp",
    ];
    let mut sections = Vec::new();
    for name in names {
        let section = help(&sandbox, &["evidence", name, "--help"]);
        assert!(section.starts_with(&format!("gewyvern evidence {name} ")));
        assert_eq!(section, help(&sandbox, &["evidence", name, "-h"]));
        sections.push(section);
    }
    assert_eq!(catalog, sections.join("\n"));
    for args in [
        &["evidence", "--json"][..],
        &["evidence", "other", "--json"],
        &["evidence", "--help", "--json"],
    ] {
        let out = sandbox.gewyvern_command().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert_machine_error(&out, "evidence_options_invalid", "input", false, 2);
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(stderr.contains(
            "dns, http, http2, grpc, otlp, redis, postgres, mysql, memcached, mqtt, kafka, amqp, nats or smtp;"
        ));
    }
    assert_runtime_roots_absent(&sandbox);
}

pub(super) fn assert_report_options(name: &str) {
    let sandbox = Sandbox::new(&format!("{name}-options"));
    let usage = help(&sandbox, &["evidence", name, "--help"]);
    assert!(usage.starts_with(&format!("gewyvern evidence {name} --report")));
    for tail in [
        &[][..],
        &["--help"],
        &["--report"],
        &["--report", ""],
        &["--report", "--tcp"],
        &["--report", "--json"],
        &["--report", "--status"],
        &["--report", "private", "--json"],
        &["--report", "private", "--report", "another"],
        &["--report", "private", "--report", "private"],
        &["--report", "private", "extra"],
        &["--tcp", "private"],
        &["--capture-cgroup", "private"],
    ] {
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", name, "--json"])
            .args(tail)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{name}: {tail:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(
            &out,
            &format!("evidence_{name}_options_invalid"),
            "input",
            false,
            2,
        );
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
        let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["error"]["message"], usage.trim_end());
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn malformed_events_keep_the_original_connection_and_event_indexes() {
    use serde_json::{Value, json};

    let sandbox = Sandbox::new("evidence-event-origin");
    let report = sandbox.path("private-report");
    for (name, sample, field, bad) in [
        ("amqp", "channels", "/channel", json!(0)),
        ("kafka", "produce", "/acks", json!(4)),
        ("nats", "fanout", "/order", json!(0)),
        ("nats", "backend", "/header_bytes", json!(0)),
        ("smtp", "backend", "/smtp_code", json!(354)),
        ("memcached", "backend", "/result", json!("private-value")),
        ("mqtt", "duplex", "/frame/qos", json!(3)),
        ("http2", "connection", "/frame/stream_id", json!(0)),
        ("grpc", "partial", "/frame/data_octets", json!(0)),
    ] {
        let fixture = format!(
            "{}/docs/fixtures/{name}-evidence-{sample}-synthetic.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let mut doc: Value = serde_json::from_slice(&fs::read(fixture).unwrap()).unwrap();
        let first = doc["connections"][0].clone();
        let mut second = first.clone();
        if second.get("socket_cookie").is_some() {
            second["socket_cookie"] = json!("999001");
        }
        *second["events"][1].pointer_mut(field).unwrap() = bad;
        doc["connections"] = json!([first, second]);
        fs::write(&report, doc.to_string()).unwrap();
        let out = sandbox
            .gewyvern_command()
            .args(["evidence", name, "--json", "--report"])
            .arg(&report)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{name}/{sample}: {out:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(
            &out,
            &format!("evidence_{name}_report_invalid"),
            "input",
            false,
            2,
        );
        let error: Value = serde_json::from_slice(&out.stderr).unwrap();
        let message = error["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("connections[1]") && message.contains("events[1]"),
            "{name}/{sample}: {message}"
        );
        assert!(!message.contains("private"));
    }
    assert_runtime_roots_absent(&sandbox);
}
