use super::*;
use crate::dsl::{compile_str, parse_flow_predicate};
use crate::ir::FlowPredicate;
use std::collections::BTreeSet;

fn query(section: Option<&str>, name: Option<&str>) -> Value {
    let output = render_catalog(section, name, RenderFormat::Json).unwrap();
    let mut doc: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(doc["surface_id"], "gewyc.catalog");
    assert_eq!(doc["schema_hint"]["schema_version"], 1);
    doc["payload"].take()
}

#[test]
fn index_and_focused_queries_are_exact_projections_of_the_same_catalog() {
    let index = query(None, None);
    let all = query(Some("all"), None);
    assert_eq!(all["language"], "gewylang");
    assert_eq!(all["syntax_version"], GEWYLANG_SYNTAX_VERSION);
    assert_eq!(all["compiler_version"], env!("CARGO_PKG_VERSION"));
    assert!(index.get("sections").is_none());
    for &(name, _) in SECTIONS {
        let whole = query(Some(name), None);
        assert_eq!(whole["sections"][name], all["sections"][name]);
        let names = index["index"][name].as_array().unwrap();
        assert_eq!(
            names.len(),
            whole["sections"][name].as_object().unwrap().len()
        );
        for id in names {
            let id = id.as_str().unwrap();
            let single = query(Some(name), Some(id));
            assert_eq!(single["sections"].as_object().unwrap().len(), 1);
            assert_eq!(single["sections"][name].as_object().unwrap().len(), 1);
            assert_eq!(single["sections"][name][id], all["sections"][name][id]);
        }
    }
    let steps = gewylang_syntax::pipeline_available_steps_message()
        .strip_prefix("Available pipeline steps: ")
        .unwrap()
        .trim_end_matches('.')
        .split(", ")
        .collect::<BTreeSet<_>>();
    assert_eq!(
        steps,
        all["sections"]["constraints"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect()
    );
}

#[test]
fn predicate_requirements_preserve_kind_specific_facts_and_sampling() {
    let all = query(Some("predicates"), None);
    let predicates = &all["sections"]["predicates"];
    let rpc = &predicates["rpc_frame_observed"]["requirements_by_kind"];
    assert_eq!(rpc["grpc_request"]["fact_kinds"], json!(["packet_meta"]));
    assert_eq!(
        rpc["http3_send_request"]["fact_kinds"],
        json!(["quic_meta"])
    );
    assert_eq!(
        predicates["any"]["requirements"],
        json!({"derive_from":"children"})
    );
    assert_eq!(
        predicates["packet_observed"]["requirements"]["offsets_from"],
        "qualifiers"
    );
    let udp = &predicates["udp_message_observed"]["requirements_by_kind"];
    for (name, spec) in transactions() {
        assert_eq!(
            udp[&name]["sample_prefix_bytes"], spec["sample_prefix_bytes"],
            "{name}"
        );
    }
}

#[test]
fn fragment_parameters_and_rule_types_resolve_in_their_own_namespaces() {
    let params = parameters();
    let mut referenced = BTreeSet::new();
    for (fragment, spec) in fragments() {
        for id in spec["parameters"].as_array().unwrap() {
            let id = id.as_str().unwrap();
            let param = &params[id];
            assert_eq!(param["fragment"], fragment);
            assert!(
                param["accepted_types"]
                    .as_array()
                    .unwrap()
                    .contains(&param["declared_type"])
            );
            referenced.insert(id.to_owned());
        }
    }
    assert_eq!(referenced, params.keys().cloned().collect());
    let offsets = &params["udp_packet_meta_fragment.sample_payload_offsets"];
    assert_eq!(offsets["accepted_types"], json!(["string", "u64"]));
    assert_eq!(offsets["forms"]["max_prefix"], 512);

    let types = types();
    assert!(!types.contains_key("string"));
    let steps = constraints::steps();
    for rule in ["observe", "program_rule", "reason_rule"] {
        let mut required = BTreeSet::new();
        for field in steps[rule]["fields"].as_array().unwrap() {
            assert!(types.contains_key(field["type"].as_str().unwrap()));
            if field["required"] == true {
                required.insert(field["name"].as_str().unwrap());
            }
        }
        assert_eq!(required.contains("stage"), rule != "reason_rule");
        assert_eq!(required.contains("event"), rule != "program_rule");
    }
}

#[test]
fn advertised_predicate_examples_and_kinds_parse_in_this_host() {
    let families = predicates::families();
    let check = |s: &str| {
        parse_flow_predicate(s).unwrap_or_else(|e| panic!("{s}: {e:?}"));
    };
    for (name, entry) in &families {
        check(entry["example"].as_str().unwrap());
        if let Some(kinds) = entry["kinds"].as_array() {
            let pattern = entry["syntax"]
                .as_str()
                .unwrap()
                .replace("{port}", "8080")
                .replace("{path}", "/demo")
                .replace("{direction}", "local_to_remote");
            assert!(pattern.contains("{kind}"), "{name}");
            for kind in kinds {
                check(&pattern.replace("{kind}", kind.as_str().unwrap()));
            }
        }
    }
    for (name, port) in ports() {
        let input = format!("packet_observed:tcp:remote:{name}");
        assert_eq!(
            parse_flow_predicate(&input).unwrap(),
            parse_flow_predicate(&format!("packet_observed:tcp:remote:{port}")).unwrap()
        );
    }
    for method in FlowPredicate::HTTP_METHODS {
        check(&format!("http_request_observed:remote:http:{method}:/demo"));
    }
}

#[test]
fn transaction_entries_can_drive_real_compilation_including_negative_controls() {
    let catalog = transactions();
    assert_eq!(catalog.len(), 17);
    for (name, spec) in catalog {
        let key = &spec["key"];
        let required = key["required"].as_array().unwrap();
        let optional = key["optional"].as_array().unwrap();
        let args = |fields: &[Value]| {
            fields
                .iter()
                .map(|f| format!(":{}", f.as_str().unwrap()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let retries = spec["retry"].as_array().unwrap();
        let retry = retries[0].as_str().unwrap();
        let bytes = &spec["sample_prefix_bytes"];
        let fields = args(required);
        let mut program = format!(
            r#"template :demo
|> window :default_5s
|> fragment :udp_packet_meta_fragment
|> operation :{name}
|> transaction :{retry}
|> key {fields}
|> reason_model :demo_reason
|> observe pred: "udp_message_observed:local_to_remote:{name}", stage: :datagram_observed, event: :udp_datagram_seen, narr: :udp_datagram_sent, dedupe: false, mod: :client, phase: :send_request
|> observe pred: "udp_message_observed:remote_to_local:{name}", stage: :datagram_observed, event: :udp_datagram_seen, narr: :udp_datagram_received, dedupe: false, mod: :client, phase: :receive_response
|> param :udp_packet_meta_fragment.sample_payload_offsets, "0..{bytes}"
"#
        );
        let timed = format!("{program}|> timing timeout_ms: 100\n");
        assert_eq!(
            compile_str(&timed).is_ok(),
            spec["timing"].as_bool().unwrap(),
            "{name}"
        );
        if spec["timing"] == true {
            program = timed;
        }
        for pair in spec["replies"].as_array().unwrap() {
            program.push_str(&format!(
                "|> reply :{}, :{}, :{}\n",
                pair["request"].as_str().unwrap(),
                pair["reply"].as_str().unwrap(),
                pair["actions"][0].as_str().unwrap()
            ));
        }
        if let Some(follow) = spec["follow"].as_object() {
            let parts = ["request", "reply", "next_request", "field"]
                .map(|n| format!(":{}", follow[n].as_str().unwrap()));
            program.push_str(&format!(
                "|> follow {}\n|> assert :latency, gap_ms: 10\n",
                parts.join(", ")
            ));
        }
        compile_str(&program).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let deduped = program.replacen("dedupe: false", "dedupe: true", 1);
        assert!(compile_str(&deduped).is_err(), "{name}: dedupe");
        for candidate in ["ambiguous", "coalesce"] {
            let changed = program.replace(
                &format!("transaction :{retry}"),
                &format!("transaction :{candidate}"),
            );
            assert_eq!(
                compile_str(&changed).is_ok(),
                retries.iter().any(|r| r == candidate),
                "{name}: {candidate}"
            );
        }
        let with_remote = program.replace(
            &format!("key {fields}"),
            &format!("key {fields}, :remote_port"),
        );
        assert_eq!(
            compile_str(&with_remote).is_ok(),
            !optional.is_empty(),
            "{name}"
        );
        let missing = if required.len() == 1 {
            ":remote_port".into()
        } else {
            args(&required[1..])
        };
        assert!(
            compile_str(&program.replace(&format!("key {fields}"), &format!("key {missing}")))
                .is_err(),
            "{name}"
        );
    }
}
