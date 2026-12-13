use super::*;

#[test]
fn source_and_report_describe_one_reproducible_template() {
    let source = generated(&coap());
    let report: Value =
        serde_json::from_str(&render_generated_source(EXAMPLE, None, RenderFormat::Json).unwrap())
            .unwrap();
    assert_eq!(report["surface_id"], "gewyc.generate");
    assert_eq!(report["schema_hint"]["schema_version"], 1);
    let payload = &report["payload"];
    assert_eq!(payload["source"], source);
    assert_eq!(payload["template_id"], "coap_get_path");
    assert_eq!(payload["roundtrip"]["binding_equal"], true);
    let compiled = dsl::compile_str(&source).unwrap();
    let binding = crate::gewyc::binding_report(&compiled);
    let expected = crate::gewyc::render_binding_report(&binding, RenderFormat::Json);
    let expected: Value = serde_json::from_str(&expected).unwrap();
    assert_eq!(
        payload["roundtrip"]["binding_fingerprint"],
        expected["payload"]["fingerprint"]
    );
    assert!(source.starts_with("fn coap_get_rules() =\n"));
    assert!(source.contains("|> transaction :coalesce, overflow: :drain_known\n  |> key :local_port, :coap_message_id, :coap_token\n  |> timing timeout_ms: 30\n"));
    assert!(source.contains("template :coap_get_path\n|> window(duration_ms: 5000, lateness_ms: 200)\n|> use :coap_get_rules\n"));
    assert!(
        source.ends_with("|> param :udp_packet_meta_fragment.sample_payload_offsets, \"0..128\"\n")
    );
    let renamed = render_generated_source(EXAMPLE, Some("demo"), RenderFormat::Text).unwrap();
    assert_eq!(
        renamed,
        source
            .replace("coap_get_path", "demo")
            .replace("coap_get_rules", "demo_rules")
    );
}

#[test]
fn literal_text_stays_in_one_observation_and_defaults_remain_explicit() {
    let mut draft = json!({
        "window_ms": 2500, "fragments":["sock_lineage_fragment"],
        "observations":[{"pred":"process_bound","event":"process_identified",
            "narr":"示例 \"quoted\" \\ text,\n|> include :other # comment"}]
    });
    let source = generated(&draft);
    assert!(source.starts_with("fn draft_rules() =\n"));
    assert!(source.contains("|> operation :unknown\n"));
    assert!(source.contains("window(duration_ms: 2500, lateness_ms: 200)"));
    assert!(source.lines().any(|line| line == r#"  |> observe pred: :process_bound, stage: :none, event: :process_identified, narr: "static:示例 \"quoted\" \\ text,\n|> include :other # comment", dedupe: false"#));
    draft["observations"][0]["narr"] = json!("$name");
    let err = render_generated_source(&draft.to_string(), None, RenderFormat::Json).unwrap_err();
    assert!(err.contains("GEWYC-PARSE-STRING-INTERPOLATION"), "{err}");
}

#[test]
fn typed_parameters_are_stable_across_json_reordering_and_numeric_offsets() {
    let mut draft = json!({
        "fragments":["udp_packet_meta_fragment","sock_lineage_fragment"],
        "parameters":{"udp_packet_meta_fragment.sample_payload_offsets":"0013",
            "sock_lineage_fragment.capture_comm":true},
        "observations":[{"pred":"datagram_observed:udp","stage":"datagram_observed"}]
    });
    let source = generated(&draft);
    assert!(
        source.contains(
            "|> fragment :udp_packet_meta_fragment\n  |> fragment :sock_lineage_fragment"
        )
    );
    assert!(source.ends_with("|> param :sock_lineage_fragment.capture_comm, true\n|> param :udp_packet_meta_fragment.sample_payload_offsets, 13\n"));
    draft["parameters"][OFFSETS] = json!(13);
    assert_eq!(source, generated(&draft));
}

#[test]
fn refuses_invalid_names_unreviewed_repairs_and_compilable_semantic_drift() {
    for id in [
        "",
        "Bad",
        ":demo",
        "a__b",
        "x\n|> use :other",
        &"a".repeat(129),
    ] {
        assert!(render_generated_source(EXAMPLE, Some(id), RenderFormat::Text).is_err());
    }
    let partial = EXAMPLE.replace("0..128", "0..64");
    let err = render_generated_source(&partial, None, RenderFormat::Json).unwrap_err();
    assert!(
        err.contains("missing_samples") && err.contains("preflight"),
        "{err}"
    );
    let (_, binding) = parse_draft(EXAMPLE).unwrap().analyze("coap_get_path", None);
    let changed = generated(&coap()).replace("timeout_ms: 30", "timeout_ms: 29");
    assert!(dsl::compile_str(&changed).is_ok());
    let err = super::super::generate::verify(&changed, &binding).unwrap_err();
    assert!(err.contains("changed the draft binding"));
}
