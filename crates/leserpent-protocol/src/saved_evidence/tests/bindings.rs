use super::*;

#[test]
fn bound_selectors_use_registration_ids_not_legacy_display_aliases() {
    let daemon = format!("site:{}", "a".repeat(123));
    let runtime = format!("dns:{}", "b".repeat(124));
    let id = format!("{daemon}/{runtime}");
    assert!(Selector::parse(&id, None).is_none());
    let selected = format!("{id}@{}", u64::MAX);
    assert!(Selector::parse(&selected, Some("-")).is_some());
    for bad in [
        format!("x{selected}"),
        format!("{id}y@1"),
        "east/dns/extra@1".into(),
    ] {
        assert!(Selector::parse(&bad, Some("-")).is_none());
    }
}

#[test]
fn records_require_explicit_selection_and_do_not_change_the_unbound_schema() {
    let doc = serde_json::to_value(compare(&args()).unwrap()).unwrap();
    assert!(doc["left"].get("binding").is_none());
    let inputs = bound_args();
    let result = compare(&inputs).unwrap();
    assert_eq!(result.assessment, Assessment::OverlappingFacts);
    assert_eq!(
        result.left.capture.unwrap().run_id,
        result.right.capture.unwrap().run_id
    );
    for id in [
        "east/dns",
        "east/dns@",
        "east/dns@0",
        "east/dns@01",
        "east/dns@+7",
        "east/dns@18446744073709551616",
    ] {
        let mut bad = inputs.clone();
        bad[0] = id.into();
        assert!(compare(&bad).is_err(), "{id}");
    }
    for n in 4..=6 {
        assert!(compare(&inputs[..n]).is_err());
    }
    let mut duplicate = inputs.clone();
    duplicate.extend_from_slice(&inputs[4..]);
    assert!(compare(&duplicate).is_err());
    let mut implicit = args();
    implicit.extend_from_slice(&inputs[4..]);
    assert!(compare(&implicit).is_err());
}

#[test]
fn mismatched_or_incomplete_reads_drop_only_the_affected_projection() {
    use BindingCheck::*;
    let mut inputs = bound_args();
    let valid = compare(&inputs).unwrap();
    let normal = serde_json::to_value(&valid.left).unwrap();
    let dir = std::env::temp_dir().join(format!("saved-bindings-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let record = dir.join("private-input.json");
    let original = std::fs::read_to_string(&inputs[6]).unwrap();
    inputs[6] = record.to_str().unwrap().into();
    let check = |expected| {
        let result = compare(&inputs).unwrap();
        assert_eq!(result.assessment, Assessment::Gaps);
        assert_eq!(normal, serde_json::to_value(&result.left).unwrap());
        assert_eq!(result.right.status, Status::Invalid);
        assert_eq!(result.right.binding.as_ref().unwrap().check, expected);
        assert!(result.right.capture.is_none());
        let bytes = serde_json::to_string(&result).unwrap();
        for secret in ["private-input", "PRIVATE", "export_sha256", "demo-west"] {
            assert!(!bytes.contains(secret));
        }
    };
    check(MissingRecord);
    for half in ["before", "after"] {
        for (field, value, expected) in [
            ("authority", json!("PRIVATE"), SourceMismatch),
            ("runtime", json!("PRIVATE"), SourceMismatch),
            ("runtime_revision", json!("12"), RevisionMismatch),
            ("runtime_revision", json!("011"), InvalidRecord),
            ("runtime_revision", json!(11), InvalidRecord),
            ("extra", json!("PRIVATE"), InvalidRecord),
            ("capture_binding", Value::Null, InvalidRecord),
        ] {
            let mut doc: Value = serde_json::from_str(&original).unwrap();
            doc[half][field] = value;
            std::fs::write(&record, doc.to_string()).unwrap();
            check(expected);
        }
        for (field, value, expected) in [
            ("schema_version", json!(2), InvalidRecord),
            ("generation", json!("3".repeat(32)), GenerationMismatch),
            ("generation", json!("F".repeat(32)), InvalidRecord),
            ("generation", json!(""), InvalidRecord),
            ("run_id", json!("PRIVATE"), RunMismatch),
            ("run_id", json!("not/a/run"), InvalidRecord),
            ("export_sha256", json!("a".repeat(64)), ExportMismatch),
            ("export_sha256", json!("0".repeat(63)), InvalidRecord),
            ("updated_unix_ms", json!(1), InvalidRecord),
        ] {
            let mut doc: Value = serde_json::from_str(&original).unwrap();
            doc[half]["capture_binding"][field] = value;
            std::fs::write(&record, doc.to_string()).unwrap();
            check(expected);
        }
    }
    for doc in [
        original.replacen("\"schema_version\": 1", "\"schema_version\": 2", 1),
        original.replacen("\"before\":", "\"before\": {}, \"before\":", 1),
        original.replace("22222222222222222222222222222222", "2"),
        "{}".into(),
    ] {
        std::fs::write(&record, doc).unwrap();
        check(InvalidRecord);
    }
    std::fs::write(&record, " ".repeat(8193)).unwrap();
    check(UnreadableRecord);
    std::fs::write(&record, &original).unwrap();
    let export = dir.join("private-export.json");
    inputs[3] = export.to_str().unwrap().into();
    for (text, reason) in [
        (format!("{B}\n"), ExportMismatch),
        (sample()["capture"].to_string(), ExportRequired),
        (B.replace("1801-825000", "new-run"), RunMismatch),
    ] {
        std::fs::write(&export, text).unwrap();
        assert_eq!(
            compare(&inputs).unwrap().right.binding.unwrap().check,
            reason
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
