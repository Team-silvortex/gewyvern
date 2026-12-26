use serde_json::Value;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Service {
    root: PathBuf,
    child: Option<Child>,
}

impl Drop for Service {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

enum Destination {
    File,
    Stdout,
}

const SINGLE: &[&str] = &["--protocol", "dns", "--entry", "udp"];
const BATCH: &[&str] = &["--scan-all"];

// Each entry sends that many facts from the fixture; zero sends a rejected line.
fn run(flags: &[&str], destination: Destination, sessions: &[usize]) -> Vec<Value> {
    // Keep the path short enough for sockaddr_un on macOS as well as Linux.
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = PathBuf::from(format!("/tmp/gw-serve-{}-{nonce}-{id}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let mut service = Service { root, child: None };
    let root = &service.root;
    let socket = root.join("facts.sock");
    let out = root.join("events.jsonl");
    let stdout = root.join("stdout.jsonl");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_gewyvern"));
    cmd.env_clear()
        .env("HOME", root)
        .env("LANG", "C")
        .args(flags)
        .args(["--serve", "--json", "--max-sessions"])
        .arg(sessions.len().to_string())
        .arg("--unix-socket")
        .arg(&socket)
        .stdout(fs::File::create(&stdout).unwrap())
        .stderr(Stdio::piped());
    for key in ["STATE", "CONFIG", "CACHE", "DATA"] {
        cmd.env(format!("GEWY_{key}_HOME"), root.join(key));
    }
    if matches!(destination, Destination::File) {
        fs::File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&out)
            .unwrap()
            .write_all(b"{\"prior\":true}\n")
            .unwrap();
        cmd.arg("--out").arg(&out);
    }
    if flags.contains(&"--scan-all") {
        let spec = root.join("targets");
        fs::write(&spec, "dns:udp\nhttp:request\n").unwrap();
        cmd.arg("--protocol-set").arg(&spec);
    }
    service.child = Some(cmd.spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(30);
    let child = service.child.as_mut().unwrap();
    let input: Value = serde_json::from_str(include_str!(
        "../../docs/fixtures/dns-evidence-udp-synthetic.json"
    ))
    .unwrap();
    let facts = input["facts"].as_array().unwrap();
    for &count in sessions {
        let mut stream = loop {
            match UnixStream::connect(&socket) {
                Ok(stream) => break stream,
                Err(error) => {
                    assert!(
                        child.try_wait().unwrap().is_none() && Instant::now() < deadline,
                        "{error}"
                    );
                    thread::sleep(Duration::from_millis(10));
                }
            }
        };
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        if count == 0 {
            writeln!(stream, "invalid").unwrap();
        } else {
            for (index, fact) in facts[..count].iter().enumerate() {
                let line = fact.to_string();
                if index == 0 && count == 2 {
                    // The reader must wait across a split record, not treat
                    // a temporary lack of bytes after accept as an error.
                    stream.write_all(&line.as_bytes()[..1]).unwrap();
                    thread::sleep(Duration::from_millis(80));
                    writeln!(stream, "{}", &line[1..]).unwrap();
                } else {
                    writeln!(stream, "{line}").unwrap();
                }
            }
        }
    }
    while child.try_wait().unwrap().is_none() {
        assert!(
            Instant::now() < deadline,
            "service did not stop at its session limit"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let output = service.child.take().unwrap().wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!socket.exists());
    let body = if matches!(destination, Destination::File) {
        assert_eq!(fs::metadata(stdout).unwrap().len(), 0);
        fs::read_to_string(out).unwrap()
    } else {
        fs::read_to_string(stdout).unwrap()
    };
    let prior = usize::from(matches!(destination, Destination::File));
    let accepted = sessions.iter().filter(|n| **n != 0).count();
    assert_eq!(
        body.lines().count(),
        accepted + prior,
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    body.lines()
        .map(|line| {
            serde_json::from_str(line).expect("every line must be a report, not a blank trailer")
        })
        .collect()
}

#[test]
fn service_keeps_prior_bytes_and_both_exports_after_the_session_limit() {
    let lines = run(SINGLE, Destination::File, &[2, 1]);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["prior"], true);
    assert_eq!(lines[1]["facts"].as_array().unwrap().len(), 2);
    assert_eq!(lines[2]["facts"].as_array().unwrap().len(), 1);
}

#[test]
fn service_stdout_has_no_extra_scan_after_the_session_limit() {
    let lines = run(BATCH, Destination::Stdout, &[2, 1]);
    assert_eq!(lines.len(), 2);
    for line in &lines {
        assert_eq!(line["target_count"], 2);
        assert_eq!(line["targets"][0]["target"], "scan:dns:udp");
        assert_eq!(line["targets"][1]["target"], "scan:http:request");
    }
}

#[test]
fn rejected_service_session_does_not_replace_previous_reports() {
    assert_eq!(
        run(BATCH, Destination::File, &[0]),
        [serde_json::json!({"prior":true})]
    );
}

#[test]
fn final_rejection_does_not_publish_an_empty_scan_summary() {
    let lines = run(
        &["--scan-all", "--summary-only"],
        Destination::File,
        &[2, 0],
    );
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["prior"], true);
    assert_eq!(lines[1]["target_count"], 2);
}
