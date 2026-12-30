use super::*;

const EXAMPLE: &str = include_str!("../../../../docs/examples/dns-overlap.lese");

fn fixture(source: &str) -> Request {
    let side = json!({"status": "accounted", "capture":{
        "received":"9007199254740993","retained":"9007199254740993","ring_dropped":0,
        "userspace_dropped":"0","decode_rejected":"0","fact_count":2,
        "first_ms":1,"last_ms":2,"before_cutoff":null
    }});
    serde_json::from_value(json!({"schema_version":1,"source":source,
        "assessment":"overlapping_facts", "left":side, "right":side}))
    .unwrap()
}

#[test]
fn sample_branches_on_the_assessment_before_reading_either_count() {
    let mut request = fixture(EXAMPLE);
    let report = request.check().unwrap();
    assert_eq!(report["status"], "passed", "{report}");
    assert_eq!(report["reads"], 3);
    request.right.capture.as_mut().unwrap().fact_count = Some(1);
    assert_eq!(request.check().unwrap()["status"], "rejected");
    request.right.capture = None;
    assert_eq!(request.check().unwrap()["status"], "read_failed");
    request.assessment = "gaps".into();
    let report = request.check().unwrap();
    assert_eq!(report["status"], "rejected");
    assert_eq!(report["reads"], 1);
}

#[test]
fn an_invalid_escape_points_to_the_escape_not_the_string_opener() {
    // CRLF is one line break and the supplementary character is one column.
    let rule = "fn main() = \"draft\r\n\u{7532}\u{20bb7}\\q\"";
    assert_eq!(
        fixture(rule).check().unwrap(),
        json!({"status":"compile_error", "line":2, "column":3})
    );
}

#[test]
fn integer_reads_preserve_precision_and_missing_is_not_false() {
    for (source, expected) in [
        (
            r#"fn main() = bind(n: evidence.retained(side: "left"), body: eq(left: n, right: 9007199254740993))"#,
            "passed",
        ),
        (
            r#"fn main() = evidence.before_cutoff(side: "left")"#,
            "read_failed",
        ),
        (
            r#"fn main() = evidence.before_cutoff(side: "other")"#,
            "read_failed",
        ),
        ("fn main() = true", "no_reads"),
        ("fn main() = evidence.assessment()", "not_boolean"),
        ("fn main() = gui.click()", "compile_error"),
        ("fn main() = evidence.path()", "compile_error"),
        ("fn main() = evidence.status()", "compile_error"),
    ] {
        let report = fixture(source).check().unwrap();
        assert_eq!(report["status"], expected, "{source}: {report}");
        assert!(!report.to_string().contains(source));
    }
}

#[test]
fn rejects_other_schemas_oversized_rules_and_unknown_fields() {
    let mut request = fixture(EXAMPLE);
    request.schema_version = 2;
    assert!(request.check().is_none());
    request.schema_version = 1;
    request.source = " ".repeat(16_385);
    assert!(request.check().is_none());
    assert!(serde_json::from_value::<Side>(json!({"status":"missing","path":"private"})).is_err());
    let doc = catalog();
    assert_eq!(doc["profile"], "lese.operations");
    let ops = doc["operations"].as_array().unwrap();
    assert_eq!(ops.len(), 11);
    assert!(ops.iter().all(|op| op["capability"] == READ));
}
