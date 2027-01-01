use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::Value;

/// One visible window, not a new client per sample. The pipe carries only
/// triggers and reports. Saved comparisons use no daemon credentials.
pub(super) struct PairWindow {
    child: Child,
    reports: Receiver<String>,
}

impl PairWindow {
    pub(super) fn open(command: &mut Command) -> Self {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = child.stdout.take().unwrap();
        let (send, reports) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Some(report) = line.strip_prefix("pair:")
                    && send.send(report.to_owned()).is_err()
                {
                    break;
                }
            }
        });
        let window = Self { child, reports };
        assert_eq!(window.receive(), "ready");
        window
    }

    fn receive(&self) -> String {
        self.reports
            .recv_timeout(Duration::from_secs(40))
            .expect("pair window closed or timed out")
    }

    fn send(&mut self, action: u8) {
        self.child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(&[action])
            .unwrap();
    }

    fn trigger(&mut self, action: u8) -> Value {
        self.send(action);
        let line = self.receive();
        for private in [
            "read_id",
            "visit_id",
            "readback",
            "request_id",
            "fn main(",
            "offline-only-test-credential",
            "api.openai.com",
            "export_sha256",
            "/sys/fs",
            "127.0.0.1",
            "only-synthetic-target-may-see",
        ] {
            assert!(
                !line.contains(private),
                "Unexpected private field in Hub report"
            );
        }
        let mut report: Value = serde_json::from_str(&line).unwrap();
        if matches!(action, b'w' | b'c' | b'n' | b'b') {
            assert_eq!(report.as_object().unwrap().len(), 6);
            assert_eq!(report["schema_version"], 1);
            for field in [
                "unchanged_sources",
                "still_supported",
                "checked_now",
                "pending",
                "no_longer_checkable",
            ] {
                let values = report[field].as_array().unwrap();
                let allowed: &[&str] = if field == "unchanged_sources" {
                    &["A", "B"]
                } else {
                    &[
                        "timeline.recorded",
                        "timeline.clock",
                        "timeline.gap_a",
                        "timeline.gap_b",
                    ]
                };
                assert!(
                    values
                        .iter()
                        .all(|v| allowed.contains(&v.as_str().unwrap()))
                );
            }
            return report;
        }
        // Rust omits these optional members; the desktop serializer emits null.
        if report["lese_check"].is_null() {
            report.as_object_mut().unwrap().remove("lese_check");
        }
        for side in ["left", "right"] {
            for key in ["binding", "session"] {
                if report[side][key].is_null() {
                    report[side].as_object_mut().unwrap().remove(key);
                }
            }
        }
        report
    }

    pub(super) fn read(&mut self) -> Value {
        self.trigger(b'r')
    }

    pub(super) fn read_reviewed(&mut self) -> Value {
        self.trigger(b'v')
    }

    pub(super) fn work(&mut self) -> Value {
        self.trigger(b'w')
    }

    pub(super) fn continue_checks(&mut self) -> Value {
        self.trigger(b'c')
    }

    pub(super) fn hand_back(&mut self) -> Value {
        self.trigger(b'b')
    }

    pub(super) fn checkpoint(&mut self, action: u8, expected: &str) {
        self.send(action);
        assert_eq!(self.receive(), expected);
    }

    pub(super) fn remember_both(&mut self, other: &mut Self) -> (String, String) {
        // Submit both clicks before reading either outcome. Do not assume
        // which window actually acquired the writer lock first.
        self.send(b's');
        other.send(b's');
        (self.receive(), other.receive())
    }

    pub(super) fn continue_restored(&mut self) -> Value {
        self.trigger(b'n')
    }

    pub(super) fn read_without_evaluator(&mut self) -> Value {
        self.trigger(b'u')
    }

    pub(super) fn read_proposed(&mut self, target: &str) -> Value {
        let mut result = self.trigger(b'p');
        let visit = result
            .as_object_mut()
            .unwrap()
            .remove("planner_probe")
            .unwrap();
        assert_eq!(visit.as_object().unwrap().len(), 7);
        assert_eq!(visit["target"], target);
        assert_eq!(visit["status"], "verified");
        assert_eq!(visit["observations"], 1);
        assert_eq!(visit["effects"], 2);
        result
    }

    pub(super) fn kill_and_wait(mut self) {
        use std::os::unix::process::ExitStatusExt;

        const SIGKILL: i32 = 9;
        assert!(
            self.child.try_wait().unwrap().is_none(),
            "window exited before kill"
        );
        self.child.kill().unwrap();
        assert_eq!(self.child.wait().unwrap().signal(), Some(SIGKILL));
    }

    pub(super) fn quit(mut self, conflict: bool) {
        if conflict {
            self.checkpoint(b'C', "vetoed");
        } else {
            self.checkpoint(b'Q', "quit");
        }
        self.wait_for_exit();
    }

    pub(super) fn close(mut self) {
        self.child.stdin.take().unwrap().write_all(b"q").unwrap();
        self.wait_for_exit();
    }

    fn wait_for_exit(mut self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while self.child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "pair window did not exit");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for PairWindow {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
