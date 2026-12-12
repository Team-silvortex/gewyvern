use std::sync::OnceLock;

use serde_json::Value;

use super::{read_json, report_hash};

mod diagnostics;
mod framing;
mod load;
mod progress;

// A proof is immutable. Share it between checks and clone only the report being
// reconstructed, not the full capture or its client observations.
struct Proof {
    stage: &'static str,
    data: OnceLock<Value>,
}

impl Proof {
    const fn new(stage: &'static str) -> Self {
        Self {
            stage,
            data: OnceLock::new(),
        }
    }

    fn get(&self) -> &Value {
        self.data.get_or_init(|| {
            read_json(&format!(
                "docs/fixtures/gewyvern_http_{}_linux_x86_64_20261212.json",
                self.stage
            ))
        })
    }
}

static STATUS_CI108: Proof = Proof::new("status_ci108");
static SEQUENCE: Proof = Proof::new("sequence");
static CHUNKED: Proof = Proof::new("chunked");
static TIMING: Proof = Proof::new("timing");
static EOF: Proof = Proof::new("eof");
static METHODS: Proof = Proof::new("methods");
static PENDING: Proof = Proof::new("pending");
static BODY: Proof = Proof::new("body");
static UPLOAD: Proof = Proof::new("upload");
static REUSE: Proof = Proof::new("reuse");
static PHASES: Proof = Proof::new("phases");
static AGGREGATE: Proof = Proof::new("aggregate");
static GROUPS: Proof = Proof::new("groups");
static ATTRIBUTION: Proof = Proof::new("attribution");
static CONTINUITY: Proof = Proof::new("continuity");
static COVERAGE: Proof = Proof::new("coverage");
static FRAME_LIMIT: Proof = Proof::new("frame_limit");
static ROLLING: Proof = Proof::new("rolling");
static LIFETIME: Proof = Proof::new("lifetime");
static READ_WINDOW: Proof = Proof::new("read_window");
static SPANS: Proof = Proof::new("spans");
static CLASSES: Proof = Proof::new("classes");
static FIELD_LINES: Proof = Proof::new("field_lines");
static STAGE_COST: Proof = Proof::new("stage_cost");
static STATUS_LINE: Proof = Proof::new("status_line");
static CONTENT_LENGTH: Proof = Proof::new("content_length");

// Apply the same ordered additions to the sequence, timing and EOF baselines.
fn check_extensions(mode: &str, mut report: Value) {
    for proof in [
        &BODY,
        &UPLOAD,
        &REUSE,
        &PHASES,
        &AGGREGATE,
        &GROUPS,
        &ATTRIBUTION,
        &CONTINUITY,
        &COVERAGE,
        &FRAME_LIMIT,
        &ROLLING,
        &LIFETIME,
        &READ_WINDOW,
        &SPANS,
        &CLASSES,
        &FIELD_LINES,
        &STAGE_COST,
        &STATUS_LINE,
        &CONTENT_LENGTH,
    ] {
        let evidence = proof.get();
        for (pointer, members) in evidence["added"][mode].as_object().unwrap() {
            let object = report
                .pointer_mut(pointer)
                .unwrap()
                .as_object_mut()
                .unwrap();
            for (key, value) in members.as_object().unwrap() {
                assert!(
                    object.insert(key.clone(), value.clone()).is_none(),
                    "{}/{mode}: overwrote {pointer}/{key}",
                    proof.stage
                );
            }
        }
        // The same new cases ran on both CLIs. Check the previous build
        // before changing the identifier, without storing a second report.
        if mode == "timing" && proof.stage == "content_length" {
            assert_eq!(
                report_hash(report.clone()),
                evidence["checks"]["baseline_timing_sha256"]
            );
        }
        report["product"] = evidence["product"].clone();
        assert_eq!(
            report_hash(report.clone()),
            evidence["checks"]["summary_sha256"][mode],
            "{}/{mode}",
            proof.stage
        );
    }
}
