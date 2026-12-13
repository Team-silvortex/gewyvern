use super::*;

const SOURCE: &str = r#"fn stage_pair(signal: stage, evidence: key_event, once: bool = false) =
  |> observe pred: :process_bound, stage: $signal, event: $evidence, narr: :process_bound, dedupe: $once, mod: :app, phase: :bind

template :events
|> window :default_5s
|> fragment :sock_lineage_fragment
|> operation :custom
|> use :stage_pair, :process_bound, :process_identified
"#;

#[test]
fn observe_is_equivalent_to_explicit_rules_and_preserves_typed_arguments() {
    let separate = SOURCE.replace(
        "observe pred: :process_bound, stage: $signal, event: $evidence,",
        "program_rule pred: :process_bound, stage: $signal, narr: :process_bound, dedupe: $once, mod: :app, phase: :bind\n  |> reason_rule pred: :process_bound, event: $evidence,",
    );
    let binding = compile_str(SOURCE).unwrap();
    assert_eq!(binding, compile_str(&separate).unwrap());
    let full = SOURCE
        .replace("pred:", "predicate:")
        .replace("event:", "key_event:")
        .replace("narr:", "narrative:")
        .replace("mod:", "module:");
    assert_eq!(binding, compile_str(&full).unwrap());
    for (old, new) in [
        ("signal: stage", "signal: key_event"),
        ("evidence: key_event", "evidence: stage"),
    ] {
        let err = compile_str(&SOURCE.replace(old, new)).unwrap_err();
        assert!(
            matches!(err.root(), DslError::InvalidValue(message) if message.contains("declares kind") && message.contains("used like")),
            "{err:?}"
        );
    }
}

#[test]
fn branch_expansion_checks_scope_names_paths_and_rules() {
    let source = include_str!("../../protocols/sip/denied/main.gewy");
    let first = "when :client_error, :resolve_peer, :receive_4xx";
    let second = "when :server_error, :resolve_peer, :receive_5xx";
    let completion = |s: &str| {
        compile_str(s)
            .unwrap()
            .template
            .program_model
            .unwrap()
            .completion
            .unwrap()
            .to_string()
    };
    let label = completion(source);
    assert_eq!(
        label,
        "branch:flow:?resolve_peer:client_error=resolve_peer,receive_4xx:global_failure=resolve_peer,receive_6xx:server_error=resolve_peer,receive_5xx"
    );
    let swapped = source
        .replace(first, "SWAP")
        .replace(second, first)
        .replace("SWAP", second);
    assert_eq!(completion(&swapped), label);
    let parameterized = format!(
        "fn case(outcome: atom, stage_name: phase) =\n  |> when $outcome, :resolve_peer, $stage_name\n\n{}",
        source.replace(first, "use :case, :client_error, :receive_4xx")
    );
    assert_eq!(completion(&parameterized), label);
    assert!(compile_str(&parameterized.replace("stage_name: phase", "stage_name: bool")).is_err());

    for invalid in [
        source.replace("  |> branch :flow\n", ""),
        source.replace("branch :flow", "branch :flow, :extra"),
        source.replace("branch :flow", "branch :socket"),
        source.replace(
            "branch :flow",
            "branch :flow\n  |> sequence :flow, :bind, :resolve_peer",
        ),
        source.replace("branch :flow", "branch :flow\n  |> timing timeout_ms: 500"),
        source.replace(first, "when :client_error, :resolve_peer, :missing"),
        source.replace(first, "when :client_error, :resolve_peer, :resolve_peer"),
        source.replace(first, "when :client_error, :resolve_peer"),
        source.replace(
            first,
            "when :client_error, :bind, :resolve_peer, :receive_4xx",
        ),
        source.replace(first, "when :client_error, :resolve_peer, :receive_5xx"),
        source.replace(":client_error", ":server_error"),
        source.replace("optional :resolve_peer", "optional :receive_4xx"),
        source.replace("optional :resolve_peer", "optional :unused"),
        source.replace(
            "optional :resolve_peer",
            "optional :resolve_peer\n  |> optional :resolve_peer",
        ),
    ] {
        let err = compile_str(&invalid).unwrap_err();
        assert!(err.line().is_some(), "{err:?}");
    }
}

#[test]
fn timing_requires_a_single_valid_in_window_threshold_and_completion() {
    let src = include_str!("../../protocols/coap/get/main.gewy");
    for invalid in [
        src.replace("timeout_ms: 1000", "timeout_ms: 0"),
        src.replace("timeout_ms: 1000", "timeout_ms: 5001"),
        src.replace("timeout_ms: 1000", "1000"),
        src.replace("timeout_ms: 1000", "timeout_ms: 1000, other: 20"),
        src.replace(
            "timeout_ms: 1000",
            "timeout_ms: 10\n  |> timing timeout_ms: 10",
        ),
        src.replace("|> transaction :coalesce", ""),
    ] {
        let err = compile_str(&invalid).unwrap_err();
        assert!(err.line().is_some(), "{err:?}");
    }
    let parameterized = format!(
        "fn budget(limit: u64) =\n  |> timing timeout_ms: $limit\n\n{}",
        src.replace("timing timeout_ms: 1000", "use :budget, 5000")
    );
    let model = compile_str(&parameterized)
        .unwrap()
        .template
        .program_model
        .unwrap();
    assert_eq!(model.timeout_ms, Some(5000));
    assert!(compile_str(&parameterized.replace("limit: u64", "limit: phase")).is_err());
}

#[test]
fn completion_declarations_are_checked_after_expansion() {
    let coap = include_str!("../../protocols/coap/get/main.gewy");
    let tftp = include_str!("../../protocols/tftp/read/main.gewy");
    let declaration = "transaction :coalesce";
    for (invalid, cause) in [
        (
            coap.replace(declaration, "transaction :guess"),
            "retry policy",
        ),
        (
            coap.replace(declaration, "transaction :coalesce, :ambiguous"),
            "retry policy",
        ),
        (
            coap.replace(declaration, "sequence :flow, :send_request, :send_request"),
            "duplicate sequence",
        ),
        (
            coap.replace(declaration, "sequence :flow, :send_request, :other"),
            "no emitting",
        ),
        (
            coap.replace(declaration, "sequence :flow, :send_request"),
            "2..64",
        ),
        (
            coap.replace(
                declaration,
                "transaction :coalesce\n  |> transaction :ambiguous",
            ),
            "only one",
        ),
        (
            coap.replace("dedupe: false", "dedupe: true"),
            "non-deduplicating",
        ),
        (
            tftp.replace(":ambiguous", ":coalesce"),
            "reliable echoed key",
        ),
    ] {
        let err = compile_str(&invalid).unwrap_err();
        assert!(err.line().is_some());
        assert!(
            matches!(err.root(), DslError::InvalidValue(message) if message.contains(cause)),
            "{err:?}"
        );
    }
    let macro_source = format!(
        "fn ordered(first: phase, last: phase) =\n  |> sequence :flow, $first, $last\n\n{}",
        coap.replace(
            declaration,
            "use :ordered, :send_request, :receive_response"
        )
    );
    let model = compile_str(&macro_source)
        .unwrap()
        .template
        .program_model
        .unwrap();
    assert_eq!(
        model.completion.unwrap().to_string(),
        "sequence:flow:send_request:receive_response"
    );
    assert!(compile_str(&macro_source.replace("first: phase", "first: bool")).is_err());
}

#[test]
fn single_rule_does_not_silently_discard_the_other_signal() {
    for (step, wrong) in [("program_rule", "event"), ("reason_rule", "stage")] {
        let source = format!(
            "template :events\n|> {step} pred: :process_bound, stage: :process_bound, event: :process_identified, narr: :process_bound, dedupe: false"
        );
        let err = compile_str(&source).unwrap_err();
        assert_eq!(err.line(), Some(2));
        assert!(
            matches!(err.root(), DslError::InvalidValue(message) if message.contains(&format!("unknown field '{wrong}'"))),
            "{err:?}"
        );
    }
}

#[test]
fn observe_rejects_missing_duplicate_and_invalid_fields_at_the_call() {
    let rule = "|> observe pred: :process_bound, stage: :process_bound, event: :process_identified, narr: :process_bound, dedupe: false";
    for (old, new, expected) in [
        (", stage: :process_bound", "", "stage"),
        (", event: :process_identified", "", "key_event"),
        ("event: ", "key_event: :none, event: ", "duplicate"),
        ("pred: ", "", "keyword"),
        ("false", "false, phase: :bind", "requires module"),
        ("false", "false, extra: :field", "unknown field"),
    ] {
        let err =
            compile_str(&format!("template :events\n{}\n", rule.replace(old, new))).unwrap_err();
        assert_eq!(err.line(), Some(2));
        assert!(format!("{:?}", err.root()).contains(expected), "{err:?}");
    }
    for field in ["stage", "event", "pred", "dedupe"] {
        let at = rule.find(&format!("{field}: ")).unwrap() + field.len() + 2;
        let end = at + rule[at..].find(',').unwrap_or(rule.len() - at);
        let mut invalid = rule.to_owned();
        invalid.replace_range(at..end, ":unknown_value");
        let err = compile_str(&format!("template :events\n{invalid}\n")).unwrap_err();
        assert_eq!(
            (err.line(), err.column()),
            (Some(2), Some(at + 1)),
            "{err:?}"
        );
    }
}
