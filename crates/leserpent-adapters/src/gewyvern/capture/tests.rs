use super::*;
use leserpent_domain::{InMemoryControlPlane, RuntimeId};
use serde_json::{Value, json};

fn pair() -> (Value, Value) {
    let record: Value = serde_json::from_str(include_str!(
        "../../../../../docs/examples/dns-binding-a.json"
    ))
    .unwrap();
    let export: Value = serde_json::from_str(include_str!(
        "../../../../../docs/examples/dns-saved-a.json"
    ))
    .unwrap();
    let binding = &record["before"]["capture_binding"];
    (
        json!({"kind":"single", "ok":true, "has_snapshot":true, "updated_unix_ms":42,
            "capture_binding":binding, "capture":export["capture"]}),
        json!({"kind":"single", "target_count":1, "has_export_json":true,
            "updated_unix_ms":42, "capture_binding":binding}),
    )
}

fn check(health: &Value, meta: &Value) -> Result<bool, &'static str> {
    let h = serde_json::from_str(&health.to_string()).map_err(|_| "health")?;
    let m = serde_json::from_str(&meta.to_string()).map_err(|_| "meta")?;
    coherent_binding(&h, &m).map(|stamp| stamp.is_some())
}

#[test]
fn status_refresh_rejects_crossed_or_partial_publications_even_in_one_tick() {
    let (h, m) = pair();
    assert_eq!(check(&h, &m), Ok(true));
    for path in [
        "/capture_binding/generation",
        "/capture_binding/run_id",
        "/capture_binding/export_sha256",
    ] {
        let mut changed = m.clone();
        let len = changed.pointer(path).unwrap().as_str().unwrap().len();
        *changed.pointer_mut(path).unwrap() = json!("4".repeat(len));
        assert_eq!(check(&h, &changed), Err(MIXED));
    }
    for (key, value) in [
        ("has_export_json", json!(false)),
        ("kind", json!("scan")),
        ("target_count", json!(2)),
        ("updated_unix_ms", json!(43)),
        ("capture_binding", Value::Null),
    ] {
        let mut changed = m.clone();
        changed[key] = value;
        assert!(check(&h, &changed).is_err());
    }
    let mut inconsistent = h.clone();
    inconsistent["capture"]["run_id"] = json!("previous");
    assert_eq!(check(&inconsistent, &m), Err(MIXED));
    inconsistent["capture"] = Value::Null;
    assert_eq!(check(&inconsistent, &m), Err(MIXED));
    let mut previous = m.clone();
    previous.as_object_mut().unwrap().remove("capture_binding");
    assert_eq!(check(&h, &previous), Err(MIXED));
    let mut old_health = h;
    old_health
        .as_object_mut()
        .unwrap()
        .remove("capture_binding");
    assert_eq!(check(&old_health, &m), Err(MIXED));
    assert_eq!(check(&old_health, &previous), Ok(false));
    assert_eq!(check(&old_health, &json!({})), Ok(false));
}

#[test]
fn legacy_status_is_not_a_read_point_and_oversized_documents_are_rejected() {
    let (h, m) = pair();
    let runtime = InMemoryControlPlane::default().register_runtime(
        RuntimeId::new("dns").unwrap(),
        "runtime",
        "https://example.invalid",
    );
    let authority = DaemonId::new("east").unwrap();
    let project =
        |health: &[u8], meta: &[u8]| capture_read_point(&authority, &runtime, health, meta);
    let h = h.to_string();
    let m = m.to_string();
    assert!(project(h.as_bytes(), m.as_bytes()).is_ok());
    let legacy = br#"{"ok":true,"has_snapshot":true,"updated_unix_ms":42}"#;
    assert!(project(legacy, b"{}").is_err());
    let large = " ".repeat(MAX_HTTP_BODY_BYTES);
    assert!(project(format!("{h}{large}").as_bytes(), m.as_bytes()).is_err());
    assert!(project(h.as_bytes(), format!("{m}{large}").as_bytes()).is_err());
}

#[test]
fn clock_hints_do_not_participate_in_snapshot_identity() {
    let (mut h, m) = pair();
    for sample in [
        json!(null),
        json!(-1),
        json!(1.5),
        json!("42"),
        json!({"value":42}),
    ] {
        h["capture_clock_ms"] = sample;
        let health: HealthDocument = serde_json::from_value(h.clone()).unwrap();
        assert!(health.capture_clock_ms.is_none());
        assert_eq!(check(&h, &m), Ok(true));
    }
    h["capture_clock_ms"] = json!(1797163201000_u64);
    let health: HealthDocument = serde_json::from_value(h.clone()).unwrap();
    assert_eq!(health.capture_clock_ms, Some(1797163201000));
    assert_eq!(check(&h, &m), Ok(true));
    h["capture_binding"] = Value::Null;
    assert!(check(&h, &m).is_err());
}
