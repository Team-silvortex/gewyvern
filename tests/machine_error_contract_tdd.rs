use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

use gewyvern::project_status::{StatusCatalog, StatusCatalogLoadError};

#[path = "machine_error_contract_tdd/amqp_evidence.rs"]
mod amqp_evidence;
#[path = "machine_error_contract_tdd/dns_comparison.rs"]
mod dns_comparison;
#[path = "machine_error_contract_tdd/evidence_cli.rs"]
mod evidence_cli;
#[path = "machine_error_contract_tdd/grpc_evidence.rs"]
mod grpc_evidence;
#[path = "machine_error_contract_tdd/http2_evidence.rs"]
mod http2_evidence;
#[path = "machine_error_contract_tdd/http_evidence.rs"]
mod http_evidence;
#[path = "machine_error_contract_tdd/kafka_batch_ack.rs"]
mod kafka_batch_ack;
#[path = "machine_error_contract_tdd/kafka_evidence.rs"]
mod kafka_evidence;
#[path = "machine_error_contract_tdd/memcached_evidence.rs"]
mod memcached_evidence;
#[path = "machine_error_contract_tdd/mqtt_evidence.rs"]
mod mqtt_evidence;
#[path = "machine_error_contract_tdd/mysql_evidence.rs"]
mod mysql_evidence;
#[path = "machine_error_contract_tdd/nats_evidence.rs"]
mod nats_evidence;
#[path = "machine_error_contract_tdd/otlp_evidence.rs"]
mod otlp_evidence;
#[path = "machine_error_contract_tdd/postgres_evidence.rs"]
mod postgres_evidence;
#[path = "machine_error_contract_tdd/redis_evidence.rs"]
mod redis_evidence;
include!("machine_error_contract_tdd/review.rs");
#[path = "machine_error_contract_tdd/smtp_evidence.rs"]
mod smtp_evidence;

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(label: &str) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock must be after the Unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "gewyvern-machine-error-{label}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("sandbox root must be created");
        Self { root }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn runtime_roots(&self) -> [PathBuf; 4] {
        [
            self.path("config"),
            self.path("data"),
            self.path("state"),
            self.path("cache"),
        ]
    }

    fn gewyvern_command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_gewyvern"));
        for key in [
            "GEWY_CONFIG_FILE",
            "GEWY_CERTIFICATE_ROOT",
            "GEWY_TRUST_ROOT",
            "GEWY_AUTHORITY_ROOT",
            "GEWY_IDENTITY_ROOT",
            "GEWY_CERTIFICATE_STATE_ROOT",
            "GEWY_PROTOCOL_REGISTRY_ROOT",
            "GEWY_SHARE_ROOT",
        ] {
            command.env_remove(key);
        }
        command
            .env("LC_ALL", "C")
            .env("LC_MESSAGES", "C")
            .env("LANG", "C")
            .env("HOME", self.path("home"))
            .env("USERPROFILE", self.path("home"))
            .env("GEWY_CONFIG_HOME", self.path("config"))
            .env("GEWY_DATA_HOME", self.path("data"))
            .env("GEWY_STATE_HOME", self.path("state"))
            .env("GEWY_CACHE_HOME", self.path("cache"));
        command
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn assert_machine_error(
    output: &Output,
    expected_code: &str,
    expected_category: &str,
    expected_retryable: bool,
    expected_exit_code: i64,
) {
    assert!(!output.status.success(), "command unexpectedly succeeded");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let payload: serde_json::Value = serde_json::from_str(stderr.trim())
        .unwrap_or_else(|error| panic!("stderr must be one JSON document: {error}\n{stderr}"));
    assert_eq!(payload["schema_version"], 1);
    assert_eq!(payload["ok"], false);
    assert_eq!(payload["error"]["code"], expected_code);
    assert_eq!(payload["error"]["category"], expected_category);
    assert_eq!(payload["error"]["retryable"], expected_retryable);
    assert_eq!(payload["error"]["exit_code"], expected_exit_code);
    assert!(
        payload["error"]["message"]
            .as_str()
            .is_some_and(|value| !value.is_empty())
    );
}

fn assert_runtime_roots_absent(sandbox: &Sandbox) {
    for root in sandbox.runtime_roots() {
        assert!(
            !root.exists(),
            "preflight-only command unexpectedly created '{}'",
            root.display()
        );
    }
}

#[test]
fn help_is_side_effect_free_before_runtime_bootstrap() {
    let sandbox = Sandbox::new("help");
    let output = sandbox
        .gewyvern_command()
        .arg("--help")
        .output()
        .expect("gewyvern help must run");

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("usage:"));
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn dns_evidence_is_read_only_and_preserves_partial_observations() {
    let sandbox = Sandbox::new("dns-evidence");
    let udp = sandbox.path("udp-private-file.json");
    let tcp = sandbox.path("tcp-private-file.json");
    let bad_config = sandbox.path("bad.conf");
    fs::write(&bad_config, "not a config").unwrap();
    fs::write(
        &udp,
        include_bytes!("../docs/fixtures/dns-evidence-udp-synthetic.json"),
    )
    .unwrap();
    fs::write(
        &tcp,
        include_bytes!("../docs/fixtures/dns-evidence-tcp-synthetic.json"),
    )
    .unwrap();
    let check = || {
        sandbox
            .gewyvern_command()
            .env("GEWY_CONFIG_FILE", &bad_config)
            .args(["evidence", "dns", "--json", "--udp"])
            .arg(&udp)
            .arg("--tcp")
            .arg(&tcp)
            .output()
            .unwrap()
    };
    let ok = check();
    assert!(ok.status.success() && ok.stderr.is_empty(), "{ok:?}");
    let observed: serde_json::Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(observed["kind"], "dns_evidence");
    assert_eq!(observed["assessment"], "observed");
    assert_eq!(observed["udp"]["matched_pairs"], 1);
    assert_eq!(observed["tcp"]["candidate_pairs"], 2);
    assert_eq!(observed["tcp_retry"], "not_established");
    let mut input: serde_json::Value = serde_json::from_slice(&fs::read(&udp).unwrap()).unwrap();
    input["capture"]["incomplete"] = true.into();
    input["capture"]["kernel"]["unsupported"] = "1".into();
    fs::write(&udp, input.to_string()).unwrap();
    let partial = check();
    assert_eq!(partial.status.code(), Some(3));
    assert!(partial.stderr.is_empty());
    let gaps: serde_json::Value = serde_json::from_slice(&partial.stdout).unwrap();
    assert_eq!(gaps["assessment"], "gaps");
    assert_eq!(gaps["udp"]["matched_pairs"], 1);
    assert_eq!(gaps["tcp"], observed["tcp"]);
    fs::write(&udp, input["capture"].to_string()).unwrap();
    let status_only = check();
    assert!(status_only.stdout.is_empty());
    assert_machine_error(&status_only, "evidence_dns_udp_invalid", "input", false, 2);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn dns_status_mismatch_keeps_the_export_and_reports_an_evidence_gap() {
    let sandbox = Sandbox::new("dns-status");
    let udp = sandbox.path("export.json");
    let status = sandbox.path("status.json");
    let text = include_str!("../docs/fixtures/dns-evidence-udp-synthetic.json");
    fs::write(&udp, text).unwrap();
    let mut snapshot = serde_json::from_str::<serde_json::Value>(text).unwrap()["capture"].take();
    fs::write(&status, snapshot.to_string()).unwrap();
    let check = |flags: &[&str]| {
        sandbox
            .gewyvern_command()
            .args(["evidence", "dns", "--status"])
            .arg(&status)
            .arg("--udp")
            .arg(&udp)
            .args(flags)
            .output()
            .unwrap()
    };
    let matching = check(&[]);
    assert!(
        matching.status.success() && matching.stderr.is_empty(),
        "{matching:?}"
    );
    let human = String::from_utf8(matching.stdout).unwrap();
    for expected in [
        "Status metadata matches",
        "P99 23",
        "facts 1 -> 2",
        "truncated: 1",
        "do not prove",
    ] {
        assert!(human.contains(expected), "{human}");
    }
    assert!(!human.contains("synthetic-private-scope"));
    snapshot["run_id"] = "after-restart".into();
    fs::write(&status, snapshot.to_string()).unwrap();
    let different = check(&["--json"]);
    assert_eq!(different.status.code(), Some(3));
    assert!(different.stderr.is_empty());
    let report: serde_json::Value = serde_json::from_slice(&different.stdout).unwrap();
    assert_eq!(report["assessment"], "gaps");
    assert_eq!(report["udp"]["run_id"], "synthetic-1");
    assert_eq!(report["udp"]["matched_pairs"], 1);
    assert_eq!(report["status_check"]["status"]["run_id"], "after-restart");
    assert_eq!(
        report["status_check"]["differing_fields"],
        serde_json::json!(["run_id"])
    );
    assert_eq!(report["status_check"]["same_metadata"], false);
    let bad = sandbox
        .gewyvern_command()
        .args(["evidence", "dns", "--status"])
        .arg(&status)
        .arg("--json")
        .output()
        .unwrap();
    assert_machine_error(&bad, "evidence_dns_options_invalid", "input", false, 2);
    fs::write(&status, text).unwrap();
    assert_machine_error(
        &check(&["--json"]),
        "evidence_dns_status_invalid",
        "input",
        false,
        2,
    );
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn dns_evidence_rejects_invalid_sources_without_echoing_input() {
    let sandbox = Sandbox::new("dns-invalid");
    let file = sandbox.path("private-client-name");
    let check = |extra: &[&str]| {
        sandbox
            .gewyvern_command()
            .args(["evidence", "dns", "--json", "--tcp"])
            .arg(&file)
            .args(extra)
            .output()
            .unwrap()
    };
    for bad in [
        &["--tcp", "file"][..],
        &["--json"],
        &["--udp"],
        &["--unknown"],
    ] {
        assert_machine_error(
            &check(bad),
            "evidence_dns_options_invalid",
            "input",
            false,
            2,
        );
    }
    let unreadable = || {
        let result = check(&[]);
        assert!(result.stdout.is_empty());
        assert_machine_error(&result, "evidence_dns_read_failed", "io", false, 2);
        assert!(!String::from_utf8_lossy(&result.stderr).contains("private-client-name"));
    };
    unreadable();
    fs::write(&file, r#"{"kind":"private-raw-record"}"#).unwrap();
    let invalid = check(&[]);
    assert_machine_error(&invalid, "evidence_dns_tcp_invalid", "input", false, 2);
    assert!(!String::from_utf8_lossy(&invalid.stderr).contains("private-raw-record"));
    fs::File::create(&file)
        .unwrap()
        .set_len(gewyvern::evidence::dns::MAX_TCP_BYTES + 1)
        .unwrap();
    unreadable();
    #[cfg(unix)]
    {
        let target = sandbox.path("target");
        fs::write(
            &target,
            include_bytes!("../docs/fixtures/dns-evidence-tcp-synthetic.json"),
        )
        .unwrap();
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        unreadable();
    }
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn invalid_cli_is_machine_readable_and_does_not_prepare_runtime_roots() {
    let sandbox = Sandbox::new("invalid-cli");
    let output = sandbox
        .gewyvern_command()
        .args(["--json", "--definitely-invalid"])
        .output()
        .expect("invalid gewyvern command must run");

    assert_machine_error(&output, "cli_invalid", "input", false, 2);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn retired_runtime_inputs_fail_before_side_effects_and_recover_in_place() {
    let sandbox = Sandbox::new("legacy-config");
    let old_root = sandbox.path("home/.gewyvern");
    fs::create_dir_all(&old_root).unwrap();
    let old = old_root.join("gewyvern.toml");
    let original = "[runtime]\ningest_mode = \"remote\"\n";
    fs::write(&old, original).unwrap();
    let run = |explicit: bool| {
        let mut command = sandbox.gewyvern_command();
        if explicit {
            command.env("GEWY_CONFIG_FILE", &old);
        }
        command
            .args(["--list-protocols", "--json"])
            .output()
            .unwrap()
    };
    let invalid = |output: Output, hint: &str| {
        assert_eq!(output.status.code(), Some(2));
        assert_machine_error(
            &output,
            "runtime_config_load_failed",
            "configuration",
            false,
            2,
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains(hint));
        assert_runtime_roots_absent(&sandbox);
    };
    invalid(run(false), "GEWY_CONFIG_FILE");
    invalid(run(true), "schema_version = 1");
    assert_eq!(fs::read_to_string(&old).unwrap(), original);
    for (body, hint) in [
        ("[runtime]\ningest_mode = \"remote\"\n", "remote-advisory"),
        ("schema_version = 1\n", "duplicate key"),
        ("[runtime]\nserve = true\nserve = false\n", "duplicate key"),
        ("[runtime]\n[runtime]\n", "repeated section"),
        ("[]\n", "section header"),
    ] {
        fs::write(&old, format!("schema_version = 1\n{body}")).unwrap();
        invalid(run(true), hint);
    }
    fs::write(
        &old,
        "schema_version = 1\n[runtime]\ningest_mode = \"local-advisory\"\n",
    )
    .unwrap();
    assert!(run(true).status.success());
    assert!(!sandbox.path("config/gewyvern.toml").exists());
}

#[test]
fn retired_socket_flags_return_an_input_error_before_startup() {
    let sandbox = Sandbox::new("retired-flags");
    for old in [
        &["--allow-remote-socket"][..],
        &["--socket-trust", "unsafe-remote"],
    ] {
        let output = sandbox
            .gewyvern_command()
            .arg("--json")
            .args(old)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert_machine_error(&output, "cli_invalid", "input", false, 2);
        assert_runtime_roots_absent(&sandbox);
    }
}

#[test]
fn retired_assets_are_neither_discovered_nor_restored_on_restart() {
    let sandbox = Sandbox::new("retired-assets");
    let old = sandbox.path("home/.gewyvern");
    let assets = [
        (
            "protocols/only-old/gewy.pkg",
            "data/protocols/only-old/gewy.pkg",
            "entry=entry.gewy\nregister.protocol=only-old\nregister.entry=demo\nregister.default=true\n",
        ),
        (
            "protocols/only-old/entry.gewy",
            "data/protocols/only-old/entry.gewy",
            "fragment packet_meta {}",
        ),
        ("dsl/example.gewy", "data/dsl/example.gewy", "old DSL"),
        (
            "certificates/trust/example.pem",
            "config/certificates/trust/example.pem",
            "old trust fixture",
        ),
        (
            "certificates/authorities/example.pem",
            "config/certificates/authorities/example.pem",
            "old authority fixture",
        ),
        (
            "certificates/identities/example.pem",
            "config/certificates/identities/example.pem",
            "old identity fixture",
        ),
        (
            "state/certificates/revocation-records.tsv",
            "state/certificates/revocation-records.tsv",
            "old state fixture",
        ),
    ];
    for (name, _, contents) in assets {
        let path = old.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let list = |explicit: bool| {
        let mut cmd = sandbox.gewyvern_command();
        if explicit {
            cmd.env("GEWY_PROTOCOL_REGISTRY_ROOT", old.join("protocols"));
        }
        let output = cmd.args(["--list-protocols", "--json"]).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!rows.is_empty());
        rows.iter().any(|row| row["protocol"] == "only-old")
    };
    assert!(!list(false));
    assert!(list(true));
    for dir in [
        "config",
        "data",
        "cache",
        "state",
        "config/certificates/trust",
        "config/certificates/authorities",
        "config/certificates/identities",
        "state/certificates",
    ] {
        assert!(sandbox.path(dir).is_dir(), "{dir}");
    }
    let trust = sandbox.path("config/certificates/trust/example.pem");
    fs::write(&trust, "operator-selected").unwrap();
    assert!(!list(false));
    assert_eq!(fs::read_to_string(&trust).unwrap(), "operator-selected");
    fs::remove_file(trust).unwrap();
    let show = sandbox
        .gewyvern_command()
        .args(["certificate-state", "show", "--json"])
        .output()
        .unwrap();
    assert!(show.status.success(), "{show:?}");
    for (name, destination, contents) in assets {
        assert_eq!(fs::read_to_string(old.join(name)).unwrap(), contents);
        assert!(!sandbox.path(destination).exists(), "{destination}");
    }
}

#[test]
fn invalid_runtime_root_is_not_treated_as_a_prepared_directory() {
    let sandbox = Sandbox::new("invalid-root");
    let root = sandbox.path("data");
    fs::write(&root, "preserve").unwrap();
    let run = || {
        sandbox
            .gewyvern_command()
            .args(["--list-protocols", "--json"])
            .output()
            .unwrap()
    };
    let output = run();
    assert_machine_error(&output, "runtime_layout_prepare_failed", "io", true, 2);
    assert!(String::from_utf8_lossy(&output.stderr).contains("not a directory"));
    assert_eq!(fs::read_to_string(&root).unwrap(), "preserve");
    fs::remove_file(root).unwrap();
    assert!(run().status.success());
}

#[test]
fn invalid_certificate_command_is_rejected_before_runtime_layout_side_effects() {
    let sandbox = Sandbox::new("invalid-certificate-cli");
    let output = sandbox
        .gewyvern_command()
        .args(["certificate-state", "unknown", "--json"])
        .output()
        .expect("invalid certificate command must run");

    assert_machine_error(&output, "certificate_state_cli_invalid", "input", false, 2);
    assert_runtime_roots_absent(&sandbox);
}

#[test]
fn output_failure_is_one_machine_readable_error_document() {
    let sandbox = Sandbox::new("output-failure");
    let output_directory = sandbox.path("not-a-file");
    fs::create_dir_all(&output_directory).expect("output directory must exist");
    let output = sandbox
        .gewyvern_command()
        .args(["--list-protocols", "--json", "--out"])
        .arg(&output_directory)
        .output()
        .expect("gewyvern output failure must run");

    assert_machine_error(&output, "output_write_failed", "io", true, 1);
}

#[cfg(unix)]
#[test]
fn output_replaces_a_symlink_without_touching_its_target() {
    use std::os::unix::fs::symlink;

    let sandbox = Sandbox::new("output-symlink");
    let outside = sandbox.path("outside.json");
    let output_path = sandbox.path("protocols.json");
    fs::write(&outside, "outside\n").expect("outside file must be writable");
    symlink(&outside, &output_path).expect("output symlink must be created");

    let output = sandbox
        .gewyvern_command()
        .args(["--list-protocols", "--json", "--out"])
        .arg(&output_path)
        .output()
        .expect("gewyvern output command must run");

    assert!(output.status.success());
    assert_eq!(
        fs::read_to_string(&outside).expect("outside file must remain readable"),
        "outside\n"
    );
    assert!(
        !fs::symlink_metadata(&output_path)
            .expect("output must exist")
            .file_type()
            .is_symlink()
    );
    let document: serde_json::Value = serde_json::from_slice(
        &fs::read(&output_path).expect("output must contain the protocol catalog"),
    )
    .expect("output must remain valid JSON");
    let protocols = document
        .as_array()
        .expect("protocol catalog output must be an array");
    assert!(!protocols.is_empty());
    assert!(
        protocols
            .iter()
            .all(|protocol| protocol["protocol"].is_string())
    );
}

#[test]
fn service_listener_failure_returns_to_the_machine_error_boundary() {
    let sandbox = Sandbox::new("service-bind");
    let occupied = TcpListener::bind("127.0.0.1:0").expect("test listener must bind");
    let address = occupied
        .local_addr()
        .expect("test listener address must resolve")
        .to_string();
    let output = sandbox
        .gewyvern_command()
        .args([
            "--serve",
            "--tcp-socket",
            &address,
            "--max-sessions",
            "1",
            "--json",
        ])
        .output()
        .expect("service bind failure must run");

    assert_machine_error(
        &output,
        "socket_listener_bind_failed",
        "environment",
        true,
        1,
    );
}

#[test]
fn status_cli_reports_catalog_read_failure_with_the_shared_contract() {
    let sandbox = Sandbox::new("status-read");
    let output = Command::new(env!("CARGO_BIN_EXE_gewyvern_status"))
        .args(["validate", "--json", "--catalog"])
        .arg(sandbox.path("missing-status.json"))
        .output()
        .expect("status command must run");

    assert_machine_error(&output, "status_catalog_read_failed", "io", true, 1);
}

#[test]
fn typed_status_loader_distinguishes_retryable_io_from_invalid_content() {
    let sandbox = Sandbox::new("typed-status");
    let missing_path = sandbox.path("missing.json");
    let read_error = StatusCatalog::load_typed(&missing_path)
        .expect_err("missing status catalog must be rejected");
    assert!(matches!(&read_error, StatusCatalogLoadError::Read { .. }));
    assert_eq!(read_error.code(), "status_catalog_read_failed");
    assert_eq!(
        read_error.category(),
        gewyvern::machine_error::ErrorCategory::Io
    );
    assert!(read_error.retryable());

    let malformed_path = sandbox.path("malformed.json");
    fs::write(&malformed_path, "{not-json").expect("malformed catalog must be written");
    let decode_error = StatusCatalog::load_typed(&malformed_path)
        .expect_err("malformed status catalog must be rejected");
    assert!(matches!(
        &decode_error,
        StatusCatalogLoadError::Decode { .. }
    ));
    assert_eq!(decode_error.code(), "status_catalog_decode_failed");
    assert_eq!(
        decode_error.category(),
        gewyvern::machine_error::ErrorCategory::Configuration
    );
    assert!(!decode_error.retryable());
    let machine_error = gewyvern::machine_error::MachineError::from(decode_error);
    assert_eq!(machine_error.code, "status_catalog_decode_failed");
    assert_eq!(
        machine_error.category,
        gewyvern::machine_error::ErrorCategory::Configuration
    );
}

#[test]
fn typed_status_loader_rejects_oversized_catalogs_before_decoding() {
    let sandbox = Sandbox::new("typed-status-oversized");
    let oversized_path = sandbox.path("oversized.json");
    let oversized = fs::File::create(&oversized_path).expect("oversized catalog must be created");
    oversized
        .set_len(gewyvern::project_status::MAX_STATUS_CATALOG_BYTES + 1)
        .expect("oversized catalog length must be set");

    let error = StatusCatalog::load_typed(&oversized_path)
        .expect_err("oversized status catalog must be rejected");
    assert!(matches!(&error, StatusCatalogLoadError::Read { .. }));
    assert_eq!(error.code(), "status_catalog_read_failed");
}
