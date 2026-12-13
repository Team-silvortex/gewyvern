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
fn partition_changes_analysis_not_live_udp_attachment_or_sampling() {
    use gewyvern::live_capture::{CaptureOptions, session_config};
    use gewyvern::runtime::{RuntimeSession, SessionConfig};

    let source = include_str!("../../docs/examples/coap-message-id.gewy");
    let keyed = source.replace(
        "branch :socket",
        "branch :socket\n  |> partition :remote_port, :coap_message_id",
    );
    let prepare = |src: &str| {
        let config = SessionConfig::for_binding(compile_str(src).unwrap()).unwrap();
        let config = session_config(
            config,
            &CaptureOptions {
                cgroup: "/sys/fs/cgroup/test".into(),
                udp_port: 5683,
                ring_bytes: 8192,
                max_facts: 128,
            },
        )
        .unwrap();
        let model = config.template.program_model.clone().unwrap();
        let bundle = RuntimeSession::start(config).unwrap().into_export_bundle();
        (model, bundle)
    };
    let (before, base) = prepare(source);
    let (after, split) = prepare(&keyed);
    assert_ne!(before.completion, after.completion);
    assert_eq!(base.attach_plan, split.attach_plan);
    assert_eq!(base.fragment_params, split.fragment_params);
    assert_eq!(base.evidence_overrides, split.evidence_overrides);
    assert_eq!(base.attach_report, split.attach_report);
    assert!(
        base.attach_plan
            .fragments
            .iter()
            .any(|f| !f.maps.is_empty())
    );
    let typed = format!(
        "fn keys(id: atom) =\n  |> partition $id, :remote_port\n\n{}",
        keyed.replace(
            "partition :remote_port, :coap_message_id",
            "use :keys, :coap_message_id"
        )
    );
    assert_eq!(prepare(&typed).0.completion, after.completion);
    for invalid in [
        typed.replace("id: atom", "id: phase"),
        keyed.replace("partition :remote_port", "partition :unavailable"),
        keyed.replace("partition :remote_port", "partition :coap_message_id"),
        keyed.replace("branch :socket", "branch :flow"),
        keyed.replace("dedupe: false", "dedupe: true"),
        keyed.replace(
            "branch :socket",
            "branch :socket\n  |> partition :packet_len",
        ),
    ] {
        assert!(compile_str(&invalid).is_err(), "{invalid}");
    }
}

#[test]
fn field_guards_validate_typed_parameters_dominance_and_host_field_kinds() {
    let src = include_str!("../../docs/examples/coap-message-id.gewy");
    let binding = "bind :send_request, :coap_message_id, :mid";
    let test = "compare :receive_response, :coap_message_id, :eq, :mid";
    let label = |s: &str| {
        compile_str(s)
            .unwrap()
            .template
            .program_model
            .unwrap()
            .completion
            .unwrap()
            .to_string()
    };
    let expected = label(src);
    assert_eq!(
        expected,
        "branch:socket:@mid=send_request,coap_message_id:!receive_response=coap_message_id,eq,mid:same_id=send_request,receive_response"
    );
    let typed = format!(
        "fn check(source: phase, target: phase, field: atom, variable: atom) =\n  |> bind $source, $field, $variable\n  |> compare $target, $field, :eq, $variable\n\n{}",
        src.replace(
            binding,
            "use :check, :send_request, :receive_response, :coap_message_id, :mid"
        )
        .replace(&format!("  |> {test}\n"), "")
    );
    assert_eq!(label(&typed), expected);
    assert!(compile_str(&typed.replace("target: phase", "target: bool")).is_err());
    assert!(compile_str(&typed.replace("field: atom", "field: phase")).is_err());
    for invalid in [
        src.replace(binding, "bind :send_request, :mid"),
        src.replace(test, "compare :receive_response, :coap_message_id, :mid"),
        src.replace(binding, &format!("{binding}\n  |> {binding}")),
        src.replace(test, &format!("{test}\n  |> {test}")),
        src.replace("  |> branch :socket\n", ""),
        src.replace(":eq, :mid", ":bad, :mid"),
        src.replace(":eq, :mid", ":eq, :other"),
        src.replace(":coap_message_id,", ":payload_bytes,"),
        src.replacen(":coap_message_id,", ":packet_len,", 1),
        src.replace("bind :send_request", "bind :receive_response"),
        src.replace(binding, &format!("optional :send_request\n  |> {binding}")),
        src.replace(
            "branch :socket",
            "branch :socket\n  |> repeat :send_request, min: 0, max: 2",
        ),
        src.replace("dedupe: false", "dedupe: true"),
        src.replace("remote_to_local:coap_get", "remote_to_local:sip_4xx"),
    ] {
        let error = compile_str(&invalid).unwrap_err();
        assert!(error.line().is_some(), "{error:?}");
    }
}

#[test]
fn bounded_repeats_are_typed_and_checked_after_expansion() {
    let source = include_str!("../../docs/examples/websocket-rounds.gewy");
    let binding = compile_str(source).unwrap();
    let label = binding
        .template
        .program_model
        .unwrap()
        .completion
        .unwrap()
        .to_string();
    assert_eq!(
        label,
        "branch:socket:~2-3=send_text_frame,receive_text_frame:inbound_binary=send_text_frame,receive_text_frame,receive_binary_frame:outbound_binary=send_text_frame,receive_text_frame,send_binary_frame"
    );
    let body = "repeat :send_text_frame, :receive_text_frame, min: $lower, max: $upper";
    for invalid in [
        source.replace("lower: u64", "lower: bool"),
        source.replace("2, 3", "4, 3"),
        source.replace("2, 3", "0, 0"),
        source.replace("2, 3", "1, 32"),
        source.replace("2, 3", "1, 18446744073709551615"),
        source.replace(", max: $upper", ""),
        source.replace(", max: $upper", ", min: $upper"),
        source.replace("min: $lower", "unknown: $lower"),
        source.replace(
            body,
            "repeat :receive_text_frame, :send_text_frame, min: $lower, max: $upper",
        ),
        source.replace(
            body,
            "repeat :receive_binary_frame, min: $lower, max: $upper",
        ),
        source.replace(body, "repeat :absent, min: $lower, max: $upper"),
        source.replace(
            "branch :socket",
            "branch :socket\n|> optional :send_text_frame",
        ),
        source.replace(
            "branch :socket",
            "branch :socket\n|> repeat :receive_text_frame, min: 0, max: 2",
        ),
        source.replace(
            "branch :socket",
            "repeat :send_text_frame, min: 1, max: 2\n|> branch :socket",
        ),
        source.replacen("dedupe: false", "dedupe: true", 1),
        source.replace(
            ":outbound_binary, :send_text_frame, :receive_text_frame",
            ":outbound_binary, :send_text_frame",
        ),
    ] {
        let err = compile_str(&invalid).unwrap_err();
        assert!(err.line().is_some(), "{err:?}");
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
    let model = compile_str(source).unwrap().template.program_model.unwrap();
    assert_eq!(model.timeout_ms, Some(1000));
    assert_eq!(
        completion(&source.replace("  |> timing timeout_ms: 1000\n", "")),
        label
    );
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
        source.replace("timeout_ms: 1000", "timeout_ms: 5001"),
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
        src.replace("|> transaction :coalesce, overflow: :drain_known\n  |> key :local_port, :coap_message_id, :coap_token", ""),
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
fn transaction_replies_are_typed_canonical_and_checked_against_the_operation() {
    let src = include_str!("../../protocols/radius/access/main.gewy");
    let accept = "reply :access_request, :access_accept, :complete";
    let reject = "reply :access_request, :access_reject, :consume";
    let typed = format!(
        "fn route(request: atom, response: atom, result: atom) =\n  |> reply $request, $response, $result\n\n{}",
        src.replace(
            &format!("{accept}\n  |> {reject}"),
            &format!("{reject}\n  |> use :route, :access_request, :access_accept, :complete")
        )
    );
    let original = compile_str(src).unwrap();
    assert_eq!(original, compile_str(&typed).unwrap());
    assert_eq!(
        original
            .template
            .program_model
            .unwrap()
            .completion
            .unwrap()
            .to_string(),
        "transaction:ambiguous:+local_port,radius_identifier:>access_request,access_accept,complete:>access_request,access_challenge,consume:>access_request,access_reject,consume:~access_request,access_challenge,access_request,radius_state,timeout_ms=3000,max_rounds=4"
    );
    let other = include_str!("../../protocols/coap/get/main.gewy");
    for invalid in [
        typed.replace("result: atom", "result: phase"),
        src.replace(accept, "reply :access_request, :access_accept"),
        src.replace(":complete", ":guess"),
        src.replace(reject, "reply :access_request, :access_reject, :complete"),
        src.replace(reject, "reply :as_request, :error, :consume"),
        src.replace(reject, "reply :access_request, :access_accept, :consume"),
        src.replace(&format!("  |> {reject}\n"), ""),
        src.replace(accept, &format!("{accept}\n  |> {accept}")),
        src.replace("transaction :ambiguous", accept),
        other.replace("timing timeout_ms: 1000", accept),
    ] {
        let err = compile_str(&invalid).unwrap_err();
        assert!(err.line().is_some(), "{err:?}");
    }
}

#[test]
fn transaction_follow_requires_typed_declared_pairs_and_a_host_marker() {
    let raw = include_str!("../../protocols/radius/access/main.gewy")
        .replace(", timeout_ms: 3000, max_rounds: 4", "");
    let src = raw.as_str();
    let rule = "follow :access_request, :access_challenge, :access_request, :radius_state";
    let typed = format!(
        "fn next(field: atom) =\n  |> follow :access_request, :access_challenge, :access_request, $field\n\n{}",
        src.replace(rule, "use :next, :radius_state")
    );
    assert_eq!(compile_str(src).unwrap(), compile_str(&typed).unwrap());
    for invalid in [
        typed.replace("field: atom", "field: u64"),
        src.replace("  |> timing timeout_ms: 1000\n", ""),
        src.replace(rule, &format!("{rule}\n  |> {rule}")),
        src.replace(
            rule,
            "follow :access_request, :access_challenge, :different, :radius_state",
        ),
        src.replace(
            rule,
            "follow :access_request, :access_accept, :access_request, :radius_state",
        ),
        src.replace(
            rule,
            "follow :access_request, :access_challenge, :access_request",
        ),
        src.replace(":radius_state", ":radius_identifier"),
        include_str!("../../protocols/kerberos/as/main.gewy").replace(
            "  |> reason_model",
            "  |> follow :as_request, :as_reply, :tgs_request, :radius_state\n  |> reason_model",
        ),
    ] {
        let err = compile_str(&invalid).unwrap_err();
        assert!(err.line().is_some(), "{err:?}");
    }
}

#[test]
fn transaction_follow_limits_are_independent_typed_and_canonical() {
    let src = include_str!("../../protocols/radius/access/main.gewy");
    let rule = "follow :access_request, :access_challenge, :access_request, :radius_state";
    let limits = ", timeout_ms: 3000, max_rounds: 4";
    let typed = format!(
        "fn chain(ms: u64, n: u64) =\n  |> {rule}, max_rounds: $n, timeout_ms: $ms\n\n{}",
        src.replace(&format!("{rule}{limits}"), "use :chain, 3000, 4")
    );
    assert_eq!(compile_str(src).unwrap(), compile_str(&typed).unwrap());
    assert!(compile_str(&typed.replace("n: u64", "n: atom")).is_err());
    for ok in [
        "",
        ", timeout_ms: 5000",
        ", max_rounds: 64",
        ", max_rounds: 2, timeout_ms: 1",
    ] {
        compile_str(&src.replace(limits, ok)).unwrap();
    }
    for bad in [
        ", max_rounds: 1",
        ", max_rounds: 65",
        ", timeout_ms: 0",
        ", timeout_ms: 5001",
        ", timeout_ms: 4, timeout_ms: 5",
        ", max_rounds: 3, max_rounds: 4",
        ", rounds: 3",
        ", 5",
        ", max_rounds: :three",
    ] {
        let err = compile_str(&src.replace(limits, bad)).unwrap_err();
        assert!(err.line().is_some(), "{bad}: {err:?}");
    }
}

#[test]
fn transaction_chain_assertions_are_typed_canonical_and_reachable() {
    let src = include_str!("../../docs/examples/radius-chain-assertions.gewy");
    let terminal = "assert :terminal, :access_accept, :access_reject";
    let path = "assert :path, :access_challenge, :access_reject";
    let latency = "assert :latency, total_ms: 90, wait_ms: 20, gap_ms: 10";
    let typed = format!(
        "fn check(name: atom, limit: u64) =\n  |> assert :terminal, :access_reject, $name\n  |> assert :latency, gap_ms: 10, total_ms: $limit, wait_ms: 20\n\n{}",
        src.replace(terminal, "use :check, :access_accept, 90")
            .replace(&format!("|> {latency}\n"), "")
    );
    let expected = compile_str(src).unwrap();
    assert_eq!(expected, compile_str(&typed).unwrap());
    assert!(compile_str(&typed.replace("limit: u64", "limit: atom")).is_err());
    assert!(compile_str(&typed.replace("name: atom", "name: u64")).is_err());
    for valid in ["gap_ms: 5000", "wait_ms: 5000", "total_ms: 5000"] {
        compile_str(&src.replace(latency, &format!("assert :latency, {valid}"))).unwrap();
    }
    for bad in [
        src.replace("|> follow", "|> assert :latency, total_ms: 1\n|> follow"),
        src.replace(terminal, "assert :terminal, :access_challenge"),
        src.replace(terminal, "assert :terminal, :access_accept, :access_accept"),
        src.replace(terminal, "assert :terminal, :access_accept"),
        src.replace(terminal, "assert :terminal, :unknown"),
        src.replace(
            terminal,
            &format!("{path}\n|> assert :terminal, :access_accept"),
        ),
        src.replace(path, "assert :path, :access_accept"),
        src.replace(path, "assert :path, :access_accept, :access_reject"),
        src.replace(path, "assert :path, :access_challenge, :access_challenge"),
        src.replace(path, &format!("{path}\n|> {path}")),
        src.replace(latency, "assert :latency, wait_ms: 5001"),
        src.replace(latency, "assert :latency, total_ms: 0"),
        src.replace(latency, "assert :latency, gap_ms: 1, gap_ms: 2"),
        src.replace(latency, "assert :latency, timeout_ms: 20"),
        src.replace(latency, "assert :latency"),
        src.replace(latency, &format!("{latency}\n|> {latency}")),
        src.replace(latency, "assert :unknown, :access_accept"),
    ] {
        let e = compile_str(&bad).unwrap_err();
        assert!(e.line().is_some(), "{bad}: {e:?}");
    }
}

#[test]
fn reply_thresholds_are_typed_and_cannot_extend_the_transaction_deadline() {
    let src = include_str!("../../protocols/radius/access/main.gewy");
    let accept = "reply :access_request, :access_accept, :complete";
    let timed = src.replace(accept, &format!("{accept}, timeout_ms: 50"));
    let typed = format!(
        "fn choose(limit: u64) =\n  |> {accept}, timeout_ms: $limit\n\n{}",
        src.replace(accept, "use :choose, 50")
    );
    let original = compile_str(&timed).unwrap();
    assert_eq!(original, compile_str(&typed).unwrap());
    let after = timed.replace("  |> timing timeout_ms: 1000\n", "").replace(
        "  |> reason_model",
        "  |> timing timeout_ms: 1000\n  |> reason_model",
    );
    assert_eq!(original, compile_str(&after).unwrap());
    let model = original.template.program_model.unwrap();
    assert_eq!(model.timeout_ms, Some(1000));
    assert!(
        model
            .completion
            .unwrap()
            .to_string()
            .contains(":>access_request,access_accept,complete,50:")
    );
    for invalid in [
        typed.replace("limit: u64", "limit: atom"),
        timed.replace("timeout_ms: 50", "timeout_ms: 0"),
        timed.replace("timeout_ms: 50", "timeout_ms: 1001"),
        timed.replace("timeout_ms: 50", "timeout_ms: 40, timeout_ms: 50"),
        timed.replace("timeout_ms: 50", "unknown: 50"),
        timed.replace("  |> timing timeout_ms: 1000\n", ""),
    ] {
        let err = compile_str(&invalid).unwrap_err();
        assert!(err.line().is_some(), "{err:?}");
    }
}

#[test]
fn transaction_keys_are_canonical_typed_and_require_the_host_minimum() {
    let src = include_str!("../../protocols/coap/get/main.gewy");
    let key = "key :local_port, :coap_message_id, :coap_token";
    let tx = "transaction :coalesce, overflow: :drain_known";
    let typed = format!(
        "fn group(id: atom, opaque: atom) =\n  |> key $opaque, $id, :local_port\n\n{}",
        src.replace(key, "use :group, :coap_message_id, :coap_token")
    );
    let binding = compile_str(src).unwrap();
    assert_eq!(binding, compile_str(&typed).unwrap());
    assert_eq!(
        binding
            .template
            .program_model
            .unwrap()
            .completion
            .unwrap()
            .to_string(),
        "transaction:coalesce:drain_known:+coap_message_id,coap_token,local_port"
    );
    for invalid in [
        typed.replace("opaque: atom", "opaque: phase"),
        src.replace(key, "key()"),
        src.replace(key, "key :local_port, :coap_message_id"),
        src.replace(key, "key :local_port, :coap_token"),
        src.replace(key, "key :coap_message_id, :coap_token"),
        src.replace(key, &format!("{key}, :local_port")),
        src.replace(key, &format!("{key}, :remote_port, :packet_len")),
        src.replace(key, &format!("{key}, :packet_len")),
        src.replace(key, &format!("{key}, :radius_identifier")),
        src.replace(key, &format!("{key}, :payload_byte0")),
        src.replace(key, &format!("{key}, :{}", "x".repeat(129))),
        src.replace(key, &format!("{key}\n  |> {key}")),
        src.replace(&format!("{tx}\n  |> {key}"), &format!("{key}\n  |> {tx}")),
        src.replace(tx, "sequence :flow, :send_request, :receive_response"),
        src.replace(tx, "branch :socket"),
        include_str!("../../protocols/sip/invite/main.gewy").replace(", :sip_call_id", ""),
        include_str!("../../protocols/radius/access/main.gewy").replace(", :radius_identifier", ""),
    ] {
        let err = compile_str(&invalid).unwrap_err();
        assert!(err.line().is_some(), "{err:?}");
    }
}

#[test]
fn transaction_overflow_is_an_optional_typed_keyword_with_a_canonical_default() {
    let src = include_str!("../../protocols/coap/get/main.gewy")
        .replace("  |> key :local_port, :coap_message_id, :coap_token\n", "");
    let step = "transaction :coalesce, overflow: :drain_known";
    let step_line = src.lines().position(|line| line.contains(step)).unwrap() + 1;
    let label = |source: &str| {
        compile_str(source)
            .unwrap()
            .template
            .program_model
            .unwrap()
            .completion
            .unwrap()
            .to_string()
    };
    for retry in ["coalesce", "ambiguous"] {
        let base = format!("transaction :{retry}");
        let default = src.replace(step, &base);
        let explicit = src.replace(step, &format!("{base}, overflow: :stop"));
        assert_eq!(label(&default), format!("transaction:{retry}"));
        assert_eq!(label(&default), label(&explicit));
        let parameterized = format!(
            "fn correlate(retry: atom, mode: atom) =\n  |> transaction $retry, overflow: $mode\n\n{}",
            src.replace(step, &format!("use :correlate, :{retry}, :drain_known"))
        );
        assert_eq!(
            label(&parameterized),
            format!("transaction:{retry}:drain_known")
        );
        assert!(compile_str(&parameterized.replace("mode: atom", "mode: phase")).is_err());
    }
    for bad in [
        "transaction :coalesce, overflow: :evict",
        "transaction :coalesce, overflow: :stop, overflow: :drain_known",
        "transaction :coalesce, overflow: :stop, other: :drain_known",
        "transaction :coalesce, :drain_known",
        "transaction overflow: :drain_known",
    ] {
        let err = compile_str(&src.replace(step, bad)).unwrap_err();
        assert_eq!(err.line(), Some(step_line), "{bad}: {err:?}");
    }
}

#[test]
fn completion_declarations_are_checked_after_expansion() {
    let coap = include_str!("../../protocols/coap/get/main.gewy");
    let tftp = include_str!("../../protocols/tftp/read/main.gewy");
    let declaration = "transaction :coalesce, overflow: :drain_known\n  |> key :local_port, :coap_message_id, :coap_token";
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
        (
            tftp.replace(":ambiguous", ":coalesce, overflow: :drain_known"),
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
