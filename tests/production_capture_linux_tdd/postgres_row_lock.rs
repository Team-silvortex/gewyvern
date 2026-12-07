use super::*;

// The holder and readiness probe stay outside the observed client's cgroup.
pub(super) fn hold(port: u16, pw: &str) -> Process {
    let setup = query(
        port,
        pw,
        "\\set ON_ERROR_STOP on\nCREATE TABLE private_lock(id int PRIMARY KEY);\nINSERT INTO private_lock VALUES (1), (2);\n",
    );
    assert!(
        setup.status.success(),
        "could not prepare the private lock fixture"
    );
    let mut holder = Process(
        psql(port, pw)
            .env("PGAPPNAME", "gewy-lock-holder")
            .args(["-v", "ON_ERROR_STOP=1"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    holder.0.stdin.as_mut().unwrap().write_all(
        b"SET idle_in_transaction_session_timeout='30s';\nBEGIN;\nSELECT id FROM private_lock WHERE id=1 FOR UPDATE;\n"
    ).unwrap();
    until(|| {
        assert!(
            holder.0.try_wait().unwrap().is_none(),
            "row lock holder exited"
        );
        let probe = query(
            port,
            pw,
            "SELECT EXISTS (SELECT FROM pg_stat_activity a JOIN pg_locks l USING (pid) WHERE a.application_name='gewy-lock-holder' AND a.state='idle in transaction' AND l.relation='private_lock'::regclass AND l.mode='RowShareLock' AND l.granted);\n",
        );
        probe.status.success() && probe.stdout == b"t\n"
    });
    holder
}

pub(super) fn client(port: u16, pw: &str) {
    let out = query(
        port,
        pw,
        r#"SET lock_timeout='150ms';
BEGIN;
SAVEPOINT retry;
SELECT id FROM private_lock WHERE id=1 FOR UPDATE NOWAIT;
\echo :SQLSTATE
SELECT 7;
\echo :SQLSTATE
ROLLBACK TO retry;
SELECT id FROM private_lock WHERE id=1 FOR UPDATE;
\echo :SQLSTATE
ROLLBACK TO retry;
SELECT id FROM private_lock WHERE id=2 FOR UPDATE NOWAIT;
\echo :SQLSTATE
COMMIT;
DO $$ BEGIN RAISE NOTICE USING ERRCODE = '55P03', MESSAGE = 'private_lock_notice'; END $$;
SELECT 'private_lock_row_55P03_55P04';
"#,
    );
    assert!(out.status.success());
    assert_eq!(
        out.stdout,
        b"55P03\n25P02\n55P03\n2\n00000\nprivate_lock_row_55P03_55P04\n"
    );
    let stderr = String::from_utf8(out.stderr).unwrap();
    for expected in [
        "could not obtain lock",
        "due to lock timeout",
        "private_lock_notice",
    ] {
        assert!(
            stderr.contains(expected),
            "missing independent psql observation: {expected}"
        );
    }
}
