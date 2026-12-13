use super::Section;
use gewylang_contract::{
    BranchPlan, Completion, FollowRule, MAX_GEWYLANG_FUNCTION_EXPANSION_DEPTH,
    MAX_GEWYLANG_INCLUDE_DEPTH, TransactionPlan,
};
use gewylang_syntax::{pipeline_rule_field, pipeline_value_kind_text};
use serde_json::json;

pub(super) fn steps() -> Section {
    let mut entries = Section::new();
    let mut step = |name: &str, spec| {
        entries.insert(name.to_owned(), spec);
    };
    step("template", json!({"head":true,"count":1,"args":["atom"]}));
    step(
        "window",
        json!({"profile":"default_5s","alternative_required_keywords":{"duration_ms":"u64","lateness_ms":"u64"}}),
    );
    step(
        "include",
        json!({"args":["path"],"max_depth":MAX_GEWYLANG_INCLUDE_DEPTH,"cycles":false}),
    );
    step(
        "use",
        json!({"args":["function","arguments..."],"max_depth":MAX_GEWYLANG_FUNCTION_EXPANSION_DEPTH,"cycles":false,"positional_before_named":true}),
    );
    step("fragment", json!({"args":["atom"],"see":"fragments"}));
    step(
        "param",
        json!({"args":["fragment.key","value"],"requires":["fragment"],"see":"parameters"}),
    );
    step(
        "evidence",
        json!({"args":["fact_kind","tier"],"tiers":["core_requirement","optional_enhancement"]}),
    );
    step(
        "operation",
        json!({"args":["atom"],"completion_one_of":["sequence","transaction","branch"],"max_policies":1}),
    );
    step("program_model", json!({"args":["atom"]}));
    step(
        "reason",
        json!({"args":["profile"],"profiles":["handshake_l1","udp_datagram_l1"],"overridden_by":["observe","reason_rule"]}),
    );
    step(
        "reason_model",
        json!({"args":["atom"],"used_with_any":["observe","reason_rule"]}),
    );
    for name in ["observe", "program_rule", "reason_rule"] {
        let fields = ["pred", "stage", "event", "narr", "dedupe", "mod", "phase"]
            .iter()
            .filter_map(|&arg| {
                let (canonical, kind) = pipeline_rule_field(name, arg)?;
                Some(
                    json!({"name":arg,"canonical":canonical,"type":pipeline_value_kind_text(kind),
                    "required":!matches!(arg,"mod"|"phase")}),
                )
            })
            .collect::<Vec<_>>();
        step(
            name,
            json!({"fields":fields,"phase_requires":"mod","named_only":name=="observe"}),
        );
    }
    let socket_sequences = crate::program::IMAP_SEQUENCES
        .iter()
        .map(|&(name, kinds)| (name, kinds.iter().map(|k| k.label()).collect::<Vec<_>>()))
        .collect::<std::collections::BTreeMap<_, _>>();
    step(
        "sequence",
        json!({
            "scopes":["flow","socket"],"min_phases":2,"max_phases":Completion::MAX_PHASES,
            "distinct_phases":true,"single_module":true,"emitters_per_phase":1,
            "socket_signals":["packet_observed","datagram_observed"],
            "required_socket_messages":socket_sequences,
        }),
    );
    step(
        "transaction",
        json!({
            "see":"transactions","predicate":"udp_message_observed","signal":"datagram_observed",
            "directions":["local_to_remote","remote_to_local"],"dedupe":false,
            "single_module":true,"distinct_phases":true,"capacity":gewylang_ir::MAX_KEYS,
            "overflow":["stop","drain_known"],"default_overflow":"stop",
        }),
    );
    step(
        "key",
        json!({
            "after":"transaction","max_declarations":1,"min_fields":1,
            "max_fields":TransactionPlan::MAX_KEY_FIELDS,"distinct":true,"ordered":false,
            "must_include_required":true,"see":"transactions",
        }),
    );
    step(
        "timing",
        json!({"requires_one_of":["sequence","transaction","branch"],
        "max_declarations":1,"required_keywords":{"timeout_ms":"u64"},
        "min_ms":1,"max_ms":"window.duration_ms","transaction_support":"transactions"}),
    );
    step(
        "reply",
        json!({"after":"transaction","args":["request","reply","action"],
        "max_pairs":TransactionPlan::MAX_REPLY_RULES,"if_present":"cover_all_pairs_once",
        "optional_keywords":{"timeout_ms":"u64"},"min_ms":1,"max_ms":"timing.timeout_ms","see":"transactions"}),
    );
    step(
        "follow",
        json!({"after":"reply","requires":["timing"],"max_declarations":1,
        "args":["request","reply","next_request","field"],"see":"transactions",
        "optional_keywords":{"timeout_ms":"u64","max_rounds":"u64"},
        "min_ms":1,"max_ms":"window.duration_ms","rounds":[2,FollowRule::MAX_ROUNDS]}),
    );
    step(
        "assert",
        json!({
            "after":"follow","scope":"complete_chains","combine":"all","verdicts":["pass","fail","unknown"],
            "terminal":{"max_declarations":1,"min_names":1,"max_names":TransactionPlan::MAX_REPLY_RULES,"final_replies_only":true},
            "path":{"combine":"any","max_declarations":TransactionPlan::MAX_REPLY_RULES,
                "min_replies":2,"max_replies":FollowRule::MAX_ROUNDS+1,"prefix":"follow.reply","last":"allowed_final_reply",
                "more_than_two_requires_same_request":true},
            "latency":{"max_declarations":1,"min_keywords":1,"max_ms":"window.duration_ms","min_ms":1,"inclusive":true,
                "keywords":{"total_ms":"end_to_end","wait_ms":"sum_of_gaps","gap_ms":"longest_gap"}},
        }),
    );
    step(
        "branch",
        json!({"scopes":["flow","socket"],"max_states":Completion::MAX_PHASES,
        "excluded_operations":socket_sequences.keys().collect::<Vec<_>>(),
        "min_paths":2,"one_path_with_any":["repeat","compare","partition"],"max_paths":BranchPlan::MAX_TERMINALS,
        "single_module":true,"emitters_per_phase":1,"shared_prefixes":true,"rejoin":false}),
    );
    step(
        "when",
        json!({"after":"branch","args":["terminal","phase..."],"distinct_phases":true,"leaf_as_prefix":false}),
    );
    step(
        "optional",
        json!({"after":"branch","args":["phase"],"leaf":false}),
    );
    step(
        "repeat",
        json!({"after":"branch","args":["phase..."],"required_keywords":{"min":"u64","max":"u64"},
        "min_lower_bound":0,"max_lower_bound":1,"min_le_max":true,"max_states":Completion::MAX_PHASES,
        "dedupe_if_max_gt_one":false,"contiguous":true,"overlap":false}),
    );
    let fields = json!({"local_port":"port","remote_port":"port","packet_len":"length","coap_message_id":"typed_coap_only"});
    step(
        "partition",
        json!({"after":"branch","scope":"socket","fields":fields,"dedupe":false,
        "min_fields":1,"max_fields":BranchPlan::MAX_KEY_FIELDS,"shared_required_start":true}),
    );
    step(
        "bind",
        json!({"after":"branch","args":["phase","field","register"],"fields":fields,
        "dedupe":false,"max_bindings":BranchPlan::MAX_BINDINGS,"required_phase":true,"must_compare":true}),
    );
    step(
        "compare",
        json!({"after":"branch","args":["phase","field","operator","register"],"fields":fields,
        "dedupe":false,"operators":["eq","ne","lt","le","gt","ge"],"requires_earlier_binding":true,"same_field_kind":true}),
    );
    entries
}
