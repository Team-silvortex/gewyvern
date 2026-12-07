use super::*;

#[derive(Clone, Copy)]
pub(super) enum Trial {
    ListenerCommit,
    ListenerRollback,
    SwitchCommit,
    SwitchRollback,
}

impl Trial {
    pub(super) fn for_case(case: &str) -> Option<Self> {
        Some(match case {
            "notify_listener_commit" => Self::ListenerCommit,
            "notify_listener_rollback" => Self::ListenerRollback,
            "notify_switch_commit" => Self::SwitchCommit,
            "notify_switch_rollback" => Self::SwitchRollback,
            _ => return None,
        })
    }

    fn transaction_end(self) -> &'static str {
        match self {
            Self::ListenerCommit | Self::SwitchCommit => "COMMIT",
            Self::ListenerRollback | Self::SwitchRollback => "ROLLBACK",
        }
    }

    fn channels_after_switch(self) -> Option<&'static str> {
        match self {
            Self::SwitchCommit => Some("private_pg_control,private_pg_new"),
            Self::SwitchRollback => Some("private_pg_control,private_pg_old"),
            _ => None,
        }
    }

    fn deliveries(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::SwitchCommit => &[
                ("private_pg_new", "new_1"),
                ("private_pg_new", "new_2"),
                ("private_pg_control", "sentinel"),
            ],
            Self::SwitchRollback => &[
                ("private_pg_old", "old_1"),
                ("private_pg_control", "sentinel"),
            ],
            _ => &[
                ("private_pg_remote", "private_pg_first"),
                ("private_pg_remote", "private_pg_second"),
            ],
        }
    }

    pub(super) fn events(self) -> Value {
        let i = json!({"type":"ready", "state":"I"});
        let t = json!({"type":"ready", "state":"T"});
        let d = json!({"type":"data_row"});
        let mut events = vec![i.clone(), i.clone()];
        if self.channels_after_switch().is_some() {
            // Second initial LISTEN, BEGIN/UNLISTEN/LISTEN/end, then membership query.
            events.extend([
                i.clone(),
                t.clone(),
                t.clone(),
                t.clone(),
                i.clone(),
                d.clone(),
                i.clone(),
            ]);
        }
        events.extend([t.clone(), d.clone(), t.clone(), d.clone(), t]);
        events.extend(std::iter::repeat_n(
            json!({"type":"notification_response"}),
            self.deliveries().len(),
        ));
        events.extend([i.clone(), d, i]);
        Value::Array(events)
    }
}

// Run outside the capture cgroup. The listener cannot finish its transaction
// until the publisher's psql has exited and the parent releases the worker.
pub(super) fn publish(port: u16, pw: &str, worker: &mut Process, trial: Trial) {
    until(|| {
        assert!(
            worker.0.try_wait().unwrap().is_none(),
            "listener exited before publishing"
        );
        let probe = query(
            port,
            pw,
            "SELECT EXISTS (SELECT FROM pg_stat_activity
            WHERE application_name='gewy-deferred-listener' AND state='idle in transaction'
            AND query='SELECT pg_backend_pid();');\n",
        );
        assert!(probe.status.success(), "could not check listener state");
        probe.stdout == b"t\n"
    });
    let statements = if trial.channels_after_switch().is_some() {
        "BEGIN;
NOTIFY private_pg_old, 'old_1';
NOTIFY private_pg_new, 'new_1';
NOTIFY private_pg_new, 'new_2';
NOTIFY private_pg_control, 'sentinel';
COMMIT;"
    } else {
        "BEGIN;
NOTIFY private_pg_remote, 'private_pg_first';
NOTIFY private_pg_remote, 'private_pg_second';
COMMIT;
BEGIN;
NOTIFY private_pg_remote, 'private_pg_aborted';
ROLLBACK;"
    };
    let out = query(
        port,
        pw,
        &format!("\\set ON_ERROR_STOP on\nSELECT pg_backend_pid();\n{statements}\n"),
    );
    assert!(out.status.success(), "publisher did not finish");
    let pid: u32 = std::str::from_utf8(&out.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    writeln!(worker.0.stdin.take().unwrap(), "{pid}").unwrap();
}

pub(super) fn listen(port: u16, pw: &str, trial: Trial) {
    let mut listener = Process(
        psql(port, pw)
            .env("PGAPPNAME", "gewy-deferred-listener")
            .args(["-v", "ON_ERROR_STOP=1"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut input = listener.0.stdin.take().unwrap();
    let end = if trial.channels_after_switch().is_some() {
        writeln!(
            input,
            "LISTEN private_pg_control;
LISTEN private_pg_old;
BEGIN;
UNLISTEN private_pg_old;
LISTEN private_pg_new;
{};
SELECT string_agg(c, ',' ORDER BY c) FROM pg_listening_channels() AS channels(c);",
            trial.transaction_end()
        )
        .unwrap();
        "COMMIT"
    } else {
        writeln!(input, "LISTEN private_pg_remote;").unwrap();
        trial.transaction_end()
    };
    input
        .write_all(b"BEGIN;\nSELECT pg_backend_pid();\n")
        .unwrap();
    let mut gate = String::new();
    std::io::stdin().read_line(&mut gate).unwrap();
    let sender: u32 = gate
        .trim()
        .parse()
        .expect("publisher did not release listener");
    writeln!(
        input,
        "SELECT 'private_pg_still_open';\n\\echo before_end\n{end};\nSELECT 'private_pg_tail';"
    )
    .unwrap();
    drop(input);
    assert!(wait(&mut listener, 5).success(), "listener did not finish");
    let mut output = String::new();
    listener
        .0
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut output)
        .unwrap();
    let mut lines = output.lines();
    if let Some(channels) = trial.channels_after_switch() {
        assert_eq!(lines.next(), Some(channels));
    }
    let receiver: u32 = lines.next().unwrap().parse().unwrap();
    assert!(sender > 0 && receiver > 0 && receiver != sender);
    assert_eq!(lines.next(), Some("private_pg_still_open"));
    assert_eq!(lines.next(), Some("before_end"));
    for (channel, payload) in trial.deliveries() {
        let expected = format!(
            "Asynchronous notification \"{channel}\" with payload \"{payload}\" received from server process with PID {sender}."
        );
        assert_eq!(lines.next(), Some(expected.as_str()));
    }
    assert_eq!(lines.next(), Some("private_pg_tail"));
    assert_eq!(lines.next(), None);
}
