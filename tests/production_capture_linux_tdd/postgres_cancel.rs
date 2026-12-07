use super::*;

pub(super) fn client(port: u16, pw: &str, case: &str) {
    let (timeout, cause, other) = match case {
        "cancel_timeout" => ("100ms", "statement timeout", "user request"),
        "cancel_requested" => ("5s", "user request", "statement timeout"),
        _ => unreachable!(),
    };
    let sql = format!(
        r#"SET application_name = 'private_cancel_fixture';
CREATE TEMP TABLE private_cancel_rows (v int);
BEGIN;
INSERT INTO private_cancel_rows VALUES (42);
SAVEPOINT before_sleep;
SET LOCAL statement_timeout = '{timeout}';
SELECT pg_sleep(8);
\echo canceled :SQLSTATE
SELECT 1;
\echo failed :SQLSTATE
ROLLBACK TO before_sleep;
INSERT INTO private_cancel_rows VALUES (3);
COMMIT;
SELECT sum(v) FROM private_cancel_rows;
DO $$ BEGIN RAISE NOTICE USING ERRCODE='57014', MESSAGE='private_cancel_notice'; END $$;
DO $$ BEGIN RAISE EXCEPTION USING ERRCODE='57015', MESSAGE='private_cancel_decoy_57014'; END $$;
\echo neighbor :SQLSTATE
SELECT 'private_cancel_row_57014';
"#
    );
    let out = query(port, pw, &sql);
    assert!(out.status.success());
    assert_eq!(
        out.stdout,
        b"canceled 57014\nfailed 25P02\n45\nneighbor 57015\nprivate_cancel_row_57014\n"
    );
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains(&format!("57014: canceling statement due to {cause}")));
    assert!(!stderr.contains(&format!("canceling statement due to {other}")));
    assert!(stderr.contains("private_cancel_notice"));
    assert!(stderr.contains("private_cancel_decoy_57014"));
}

pub(super) fn request(port: u16, pw: &str, worker: &mut Process) {
    // The scalar subquery selects at most one target in this private cluster.
    // Wait for the sleep itself, not just the worker's connection or a timer.
    let sql = "SELECT pg_cancel_backend((SELECT pid FROM pg_stat_activity
        WHERE application_name='private_cancel_fixture' AND usename=current_user
        AND datname=current_database() AND state='active' AND wait_event='PgSleep'));";
    until(|| {
        assert!(
            worker.0.try_wait().unwrap().is_none(),
            "fixture session ended before cancel"
        );
        let out = query(port, pw, sql);
        assert!(out.status.success() && out.stderr.is_empty());
        match out.stdout.as_slice() {
            b"\n" => false,
            b"t\n" => true,
            _ => panic!("unexpected cancel acknowledgement"),
        }
    });
}
