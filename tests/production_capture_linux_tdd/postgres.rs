use super::http_status::{start_observer, until};
use super::*;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, chown};
#[path = "postgres_cancel.rs"]
mod cancel;
#[path = "postgres_deferred_notify.rs"]
mod deferred_notify;
#[path = "postgres_notify.rs"]
mod notify;
#[path = "postgres_row_lock.rs"]
mod row_lock;

fn bin(tool: &str) -> PathBuf {
    let version = std::env::var("GEWY_PG_MAJOR").unwrap_or_else(|_| "16".into());
    assert!(["16", "18"].contains(&version.as_str()));
    Path::new("/usr/lib/postgresql")
        .join(version)
        .join("bin")
        .join(tool)
}
fn unprivileged(tool: &str) -> Command {
    let mut cmd = Command::new("/usr/bin/setpriv");
    cmd.args([
        "--reuid=65534",
        "--regid=65534",
        "--clear-groups",
        "--no-new-privs",
    ])
    .arg(bin(tool))
    .env_clear()
    .env("LC_ALL", "C");
    cmd
}
struct ClusterDir(PathBuf);
impl Drop for ClusterDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cluster(out: &Path, port: u16, password: &str) -> (ClusterDir, Process) {
    let path = PathBuf::from(format!(
        "/tmp/gewy-pg-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
    let dir = ClusterDir(path);
    chown(&dir.0, Some(65534), Some(65534)).unwrap();
    let data = dir.0.join("data");
    let pw = dir.0.join("init-password");
    writeln!(
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&pw)
            .unwrap(),
        "{password}"
    )
    .unwrap();
    chown(&pw, Some(65534), Some(65534)).unwrap();
    let mut init = Process(
        unprivileged("initdb")
            .current_dir(&dir.0)
            .arg("-D")
            .arg(&data)
            .arg("--pwfile")
            .arg(&pw)
            .args([
                "-U",
                "gewy_test",
                "--auth-host=scram-sha-256",
                "--auth-local=reject",
                "--no-sync",
                "--no-locale",
                "-E",
                "UTF8",
            ])
            .stdin(Stdio::null())
            .stdout(fs::File::create(out.join("init.log")).unwrap())
            .spawn()
            .unwrap(),
    );
    assert!(wait(&mut init, 30).success());
    fs::remove_file(pw).unwrap();
    let mut pg = Process(
        unprivileged("postgres")
            .current_dir(&dir.0)
            .arg("-D")
            .arg(&data)
            .args(["-h", "127.0.0.1", "-p", &port.to_string(), "-k"])
            .arg(&dir.0)
            .args(["-c", "ssl=off"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(fs::File::create(out.join("postgres.log")).unwrap())
            .spawn()
            .unwrap(),
    );
    until(|| {
        assert!(
            pg.0.try_wait().unwrap().is_none(),
            "temporary PostgreSQL exited"
        );
        fs::read_to_string(data.join("postmaster.pid"))
            .is_ok_and(|s| s.lines().last().map(str::trim) == Some("ready"))
    });
    (dir, pg)
}

fn psql(port: u16, pw: &str) -> Command {
    let mut cmd = unprivileged("psql");
    cmd.current_dir("/tmp")
        .env("PGPASSWORD", pw)
        .env("PGSSLMODE", "disable")
        .env("PGGSSENCMODE", "disable")
        .env("PGCONNECT_TIMEOUT", "3")
        .args([
            "-XqAtw",
            "-h",
            "127.0.0.1",
            "-p",
            &port.to_string(),
            "-U",
            "gewy_test",
            "-d",
            "postgres",
            "-v",
            "VERBOSITY=verbose",
        ]);
    cmd
}
fn query(port: u16, pw: &str, sql: &str) -> std::process::Output {
    let mut child = psql(port, pw)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(sql.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}
fn denied(port: u16) {
    let out = query(port, "not-the-fixture-password", "");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("password authentication failed"));
}
const DECOY: &str = "E28P01Z25P02";
#[test]
#[ignore = "internal scoped psql worker"]
fn client() {
    let cg = PathBuf::from(std::env::var_os("GEWY_PG_SCOPE").unwrap());
    assert_eq!(cg.parent(), Some(Path::new("/sys/fs/cgroup")));
    assert!(
        cg.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("gewyvern-production-test-pg-")
    );
    fs::write(cg.join("cgroup.procs"), std::process::id().to_string()).unwrap();
    let port = std::env::var("GEWY_PG_PORT").unwrap().parse().unwrap();
    let pw = std::env::var("GEWY_PG_PASSWORD").unwrap();
    let case = std::env::var("GEWY_PG_CASE").unwrap();
    if let Some(trial) = deferred_notify::Trial::for_case(&case) {
        return deferred_notify::listen(port, &pw, trial);
    }
    match case.as_str() {
        "denied" => denied(port),
        "row_lock" => row_lock::client(port, &pw),
        "cancel_timeout" | "cancel_requested" => cancel::client(port, &pw, &case),
        "notify" => notify::client(port, &pw),
        "integrity" => {
            let sql = r#"CREATE TEMP TABLE private_guard(id int PRIMARY KEY, parent int REFERENCES private_guard(id) DEFERRABLE INITIALLY IMMEDIATE, n int NOT NULL CHECK (n > 0));
INSERT INTO private_guard VALUES (1, NULL, 1);
BEGIN;
INSERT INTO private_guard VALUES (1, NULL, 1);
\echo :SQLSTATE
ROLLBACK;
INSERT INTO private_guard VALUES (2, 99, 1);
\echo :SQLSTATE
INSERT INTO private_guard VALUES (2, NULL, NULL);
\echo :SQLSTATE
INSERT INTO private_guard VALUES (2, NULL, -1);
\echo :SQLSTATE
BEGIN;
SET CONSTRAINTS ALL DEFERRED;
INSERT INTO private_guard VALUES (3, 99, 1);
\echo :SQLSTATE
COMMIT;
\echo :SQLSTATE
DO $$ BEGIN RAISE EXCEPTION USING ERRCODE = '23504', MESSAGE = 'private_decoy_23505'; END $$;
\echo :SQLSTATE
DO $$ BEGIN RAISE NOTICE USING ERRCODE = '23505', MESSAGE = 'private_notice_23502'; END $$;
SELECT 'private_row_23514', count(*) FROM private_guard;
"#;
            let out = query(port, &pw, sql);
            assert!(out.status.success(), "psql did not complete the script");
            assert_eq!(
                out.stdout,
                b"23505\n23503\n23502\n23514\n00000\n23503\n23504\nprivate_row_23514|1\n"
            );
            let stderr = String::from_utf8(out.stderr).unwrap();
            for expected in [
                "private_guard",
                "private_decoy_23505",
                "private_notice_23502",
            ] {
                assert!(
                    stderr.contains(expected),
                    "missing client evidence: {expected}"
                );
            }
        }
        "transaction" => {
            let sql = format!(
                "BEGIN;\nSELECT repeat('{DECOY}',8192);\nSELECT 1/0;\nSELECT 7;\nROLLBACK;\nSELECT 45;\nSELECT '28P01'::integer;\n"
            );
            let out = query(port, &pw, &sql);
            let err = String::from_utf8(out.stderr).unwrap();
            assert!(out.status.success(), "{err}");
            assert_eq!(
                out.stdout,
                format!("{}\n45\n", DECOY.repeat(8192)).as_bytes()
            );
            for code in ["22012", "25P02", "22P02"] {
                assert!(err.contains(code), "{err}");
            }
        }
        "overflow" => {
            let out = query(port, &pw, "SELECT generate_series(1,33);\n");
            assert!(out.status.success());
            assert_eq!(
                String::from_utf8(out.stdout).unwrap(),
                (1..=33).map(|n| format!("{n}\n")).collect::<String>()
            );
        }
        "copy" => {
            let out = query(port, &pw, "COPY (SELECT 1) TO STDOUT;\n");
            assert!(out.status.success());
            assert_eq!(out.stdout, b"1\n");
        }
        _ => panic!("unknown case"),
    }
}

fn check(case: &str, r: &Value) {
    let rows = r["connections"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{r}");
    let row = &rows[0];
    let ready = |s: &str| json!({"type":"ready","state":s});
    let err = |phase: &str, code: &str| json!({"type":"error_response","phase":phase,"sqlstate_bucket":code});
    let d = json!({"type":"data_row"});
    let after = "after_first_ready";
    let (outcome, events) = match case {
        "cancel_timeout" | "cancel_requested" => (
            "framed",
            json!([
                ready("I"),
                ready("I"),
                ready("I"),
                ready("T"),
                ready("T"),
                ready("T"),
                ready("T"),
                err(after, "57014"),
                ready("E"),
                err(after, "25P02"),
                ready("E"),
                ready("T"),
                ready("T"),
                ready("I"),
                d,
                ready("I"),
                ready("I"),
                err(after, "other"),
                ready("I"),
                d,
                ready("I")
            ]),
        ),
        "notify" => {
            let a = json!({"type":"notification_response"});
            (
                "framed",
                json!([
                    ready("I"),
                    ready("I"),
                    ready("T"),
                    ready("T"),
                    ready("T"),
                    ready("T"),
                    a,
                    a,
                    ready("I"),
                    ready("T"),
                    ready("T"),
                    ready("I"),
                    a,
                    ready("I"),
                    ready("I"),
                    ready("I"),
                    d,
                    ready("I")
                ]),
            )
        }
        "row_lock" => (
            "framed",
            json!([
                ready("I"),
                ready("I"),
                ready("T"),
                ready("T"),
                err(after, "55P03"),
                ready("E"),
                err(after, "25P02"),
                ready("E"),
                ready("T"),
                err(after, "55P03"),
                ready("E"),
                ready("T"),
                d,
                ready("T"),
                ready("I"),
                ready("I"),
                d,
                ready("I")
            ]),
        ),
        "integrity" => (
            "framed",
            json!([
                ready("I"),
                ready("I"),
                ready("I"),
                ready("T"),
                err(after, "23505"),
                ready("E"),
                ready("I"),
                err(after, "23503"),
                ready("I"),
                err(after, "23502"),
                ready("I"),
                err(after, "23514"),
                ready("I"),
                ready("T"),
                ready("T"),
                ready("T"),
                err(after, "23503"),
                ready("I"),
                err(after, "other"),
                ready("I"),
                ready("I"),
                d,
                ready("I")
            ]),
        ),
        "transaction" => (
            "framed",
            json!([
                ready("I"),
                ready("T"),
                d,
                ready("T"),
                err(after, "22012"),
                ready("E"),
                err(after, "25P02"),
                ready("E"),
                ready("I"),
                d,
                ready("I"),
                err(after, "other"),
                ready("I")
            ]),
        ),
        "denied" => ("framed", json!([err("before_first_ready", "28P01")])),
        "overflow" => ("limit_reached", json!([])),
        "copy" => ("unsupported_type", json!([])),
        _ => (
            "framed",
            deferred_notify::Trial::for_case(case)
                .expect("unrecognized capture case")
                .events(),
        ),
    };
    assert_eq!(row["outcome"], outcome, "{r}");
    assert_eq!(row["events"], events);
    assert_eq!(r["incomplete"], outcome != "framed");
    assert!(
        r["counters"]
            .as_object()
            .unwrap()
            .values()
            .all(|v| v.as_u64() == Some(0))
    );
}

#[test]
#[ignore = "Linux root/BPF, installed PostgreSQL; GEWY_PG_OUT=fresh-directory"]
fn production_cli_postgres() {
    let out = PathBuf::from(std::env::var_os("GEWY_PG_OUT").unwrap());
    fs::create_dir(&out).unwrap();
    let port = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let password = fs::read_to_string("/proc/sys/kernel/random/uuid").unwrap();
    let (dir, mut pg) = cluster(&out, port, password.trim());
    let scope = Scope(PathBuf::from(format!(
        "/sys/fs/cgroup/gewyvern-production-test-pg-{}",
        std::process::id()
    )));
    fs::create_dir(&scope.0).unwrap();
    for case in [
        "transaction",
        "integrity",
        "row_lock",
        "cancel_timeout",
        "cancel_requested",
        "notify",
        "notify_listener_commit",
        "notify_listener_rollback",
        "notify_switch_commit",
        "notify_switch_rollback",
        "denied",
        "overflow",
        "copy",
    ] {
        let dst = out.join(case);
        fs::create_dir(&dst).unwrap();
        let holder = (case == "row_lock").then(|| row_lock::hold(port, password.trim()));
        let mut capture = start_observer("capture-postgres", &dst, &scope, port);
        denied(port); // same-target control outside the client cgroup
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "postgres::client", "--ignored", "--nocapture"])
            .env("GEWY_PG_PORT", port.to_string())
            .env("GEWY_PG_SCOPE", &scope.0)
            .env("GEWY_PG_PASSWORD", password.trim())
            .env("GEWY_PG_CASE", case);
        let trial = deferred_notify::Trial::for_case(case);
        if trial.is_some() {
            cmd.stdin(Stdio::piped());
        }
        let mut worker = Process(cmd.spawn().unwrap());
        if case == "cancel_requested" {
            cancel::request(port, password.trim(), &mut worker);
        }
        if let Some(trial) = trial {
            deferred_notify::publish(port, password.trim(), &mut worker, trial);
        }
        assert!(wait(&mut worker, 10).success());
        if let Some(mut holder) = holder {
            drop(holder.0.stdin.take());
            assert!(wait(&mut holder, 5).success());
        }
        signal(&capture, libc::SIGTERM);
        let status = wait(&mut capture, 10);
        detached(&scope);
        let r: Value = serde_json::from_slice(&fs::read(dst.join("report.json")).unwrap()).unwrap();
        if matches!(case, "cancel_timeout" | "cancel_requested") {
            let text = r.to_string();
            for private in [
                "private_cancel",
                "57015",
                "pg_sleep",
                "statement timeout",
                "user request",
                password.trim(),
            ] {
                assert!(
                    !text.contains(private),
                    "private cancellation field in report"
                );
            }
        }
        if case == "notify" || trial.is_some() {
            let text = r.to_string();
            for private in ["private_pg_", "old_1", "new_1", "new_2", "sentinel"] {
                assert!(
                    !text.contains(private),
                    "private notification field in report"
                );
            }
        }
        if case == "row_lock" {
            let report = r.to_string();
            for private in [
                "private_lock",
                "55P04",
                "lock timeout",
                "FOR UPDATE",
                password.trim(),
            ] {
                assert!(!report.contains(private), "private field in lock report");
            }
        }
        if case == "integrity" {
            for private in [
                "private_guard",
                "private_decoy",
                "private_notice",
                "private_row",
                "23504",
            ] {
                assert!(
                    !r.to_string().contains(private),
                    "unexpected field content in report"
                );
            }
        }
        check(case, &r);
        assert_eq!(
            status.code(),
            Some(if matches!(case, "overflow" | "copy") {
                3
            } else {
                0
            })
        );
    }
    signal(&pg, libc::SIGINT);
    assert!(wait(&mut pg, 10).success());
    let path = dir.0.clone();
    drop(dir);
    assert!(!path.exists());
}
