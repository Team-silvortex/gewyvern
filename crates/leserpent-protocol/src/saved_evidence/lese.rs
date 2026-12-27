//! An explicitly selected rule runs in the separately pinned native evaluator.
//! Never search PATH or offer it the original files, credentials or a live host.
use super::{Comparison, Source};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use silvortex_bounded_io::{
    process::{OutputLimits, run_command_output},
    read_bounded_utf8_regular_file,
};
use std::{env, path::Path, process::Command, time::Duration};

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum LeseCheck {
    Passed {
        reads: u32,
        fuel_remaining: u64,
    },
    Rejected {
        reads: u32,
        fuel_remaining: u64,
    },
    CompileError {
        line: Option<u32>,
        column: Option<u32>,
    },
    NotBoolean,
    NoReads,
    ReadFailed,
    ExecutionError,
    Unreadable,
    Unavailable,
}

fn side(source: &Source) -> Value {
    let capture = source.capture.as_ref().map(|c| {
        let facts = c.facts.as_ref();
        json!({
            "received":c.received, "retained":c.retained,
            "ring_dropped":c.kernel.ring_dropped, "userspace_dropped":c.userspace_dropped,
            "decode_rejected":c.decode_rejected, "before_cutoff":c.before_cutoff,
            "fact_count":facts.map(|f| f.count),
            "first_ms":facts.and_then(|f| f.first_ms), "last_ms":facts.and_then(|f| f.last_ms)
        })
    });
    json!({"status":source.status, "capture":capture})
}

fn request(report: &Comparison, source: &str) -> Value {
    json!({"schema_version":1, "source":source, "assessment":report.assessment,
        "left":side(&report.left), "right":side(&report.right)})
}

pub(super) fn check(report: &Comparison, path: &str) -> LeseCheck {
    let Ok(source) = read_bounded_utf8_regular_file(Path::new(path), 16 * 1024) else {
        return LeseCheck::Unreadable;
    };
    if source.contains('\0') {
        return LeseCheck::Unreadable;
    }
    invoke("check-v1", request(report, &source), 1024)
        .map_or(LeseCheck::Unavailable, |output| decode(&output))
}

pub(super) fn invoke(operation: &'static str, request: Value, limit: usize) -> Option<Vec<u8>> {
    let exe = env::current_exe().ok()?;
    let helper = exe.with_file_name(format!("leserpent-lese{}", env::consts::EXE_SUFFIX));
    let payload = request.to_string();
    let output = run_command_output(
        Command::new(helper).arg(operation).env_clear(),
        Some(payload.as_bytes()),
        Duration::from_secs(3),
        OutputLimits::new(limit, 1024),
        "local Lese evaluator",
    )
    .ok()?;
    (output.status.success() && output.stderr.is_empty()).then_some(output.stdout)
}

fn decode(bytes: &[u8]) -> LeseCheck {
    use LeseCheck::*;
    match serde_json::from_slice(bytes) {
        Ok(
            Passed {
                reads,
                fuel_remaining,
            }
            | Rejected {
                reads,
                fuel_remaining,
            },
        ) if !(1..=64).contains(&reads) || fuel_remaining >= 10_000 => Unavailable,
        Ok(result) => result,
        Err(_) => Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_evaluator_gets_only_anonymous_measurements_and_the_rule() {
        let report = super::super::compare(&super::super::tests::bound_args()).unwrap();
        let value = request(&report, "fn main() = true");
        assert_eq!(value["left"]["capture"]["fact_count"], 2);
        assert_eq!(value["right"]["capture"]["retained"], "2");
        for name in [
            "authority",
            "binding",
            "generation",
            "revision",
            "export_sha256",
            "runtime",
            "run_id",
            "udp_port",
            "scope",
            "east",
            "west",
            "dns",
            "path",
        ] {
            assert!(!value.to_string().contains(name), "{name}");
        }
    }

    #[test]
    fn malformed_or_impossible_receipts_never_report_success() {
        for bytes in [
            r#"{"status":"passed"}"#,
            r#"{"status":"passed","reads":0,"fuel_remaining":9999}"#,
            r#"{"status":"passed","reads":1,"fuel_remaining":10000}"#,
            r#"{"status":"passed","reads":1,"fuel_remaining":9900,"extra":"value"}"#,
            r#"{"status":"passed","reads":1,"fuel_remaining":9900,"status":"rejected"}"#,
        ] {
            assert_eq!(decode(bytes.as_bytes()), LeseCheck::Unavailable);
        }
    }
}
