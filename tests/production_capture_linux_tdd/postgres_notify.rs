use super::*;

pub(super) fn client(port: u16, pw: &str) {
    let long = "private_pg_payload_".repeat(320);
    let sql = format!(
        r#"\set ON_ERROR_STOP on
LISTEN private_pg_channel;
BEGIN;
NOTIFY private_pg_channel, '{long}';
NOTIFY private_pg_channel, '{long}';
NOTIFY private_pg_channel, 'private_pg_second';
\echo before_commit
COMMIT;
BEGIN;
NOTIFY private_pg_channel, 'private_pg_rolled_back';
ROLLBACK;
NOTIFY private_pg_channel;
UNLISTEN private_pg_channel;
NOTIFY private_pg_channel, 'private_pg_unsubscribed';
SELECT 'private_pg_tail';
"#
    );
    let out = query(port, pw, &sql);
    assert!(
        out.status.success(),
        "psql did not finish the notification sequence"
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<_> = stdout.lines().collect();
    let mut notices = lines.iter().enumerate().filter_map(|(i, line)| {
        line.strip_prefix("Asynchronous notification ")
            .map(|n| (i, n))
    });
    let before = lines.iter().position(|s| *s == "before_commit").unwrap();
    let tail = lines.iter().position(|s| *s == "private_pg_tail").unwrap();
    let mut sender = None;
    for payload in [Some(long.as_str()), Some("private_pg_second"), None] {
        let (i, notice) = notices.next().expect("missing notification at the client");
        assert!(before < i && i < tail);
        let (body, pid) = notice
            .rsplit_once(" received from server process with PID ")
            .unwrap();
        let pid: u32 = pid.strip_suffix('.').unwrap().parse().unwrap();
        assert!(pid > 0 && sender.is_none_or(|previous| previous == pid));
        sender = Some(pid);
        let expected = match payload {
            Some(p) => format!("\"private_pg_channel\" with payload \"{p}\""),
            None => "\"private_pg_channel\"".into(),
        };
        assert_eq!(body, expected);
    }
    assert!(
        notices.next().is_none(),
        "unexpected duplicate or suppressed notification"
    );
}
