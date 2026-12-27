use gewylang_compiler::{compile_transition_bindings as generate, compile_transitions};
use gewylang_syntax::SyntaxError;

const PROFILE: &str = include_str!("fixtures/lamp.gewy");

fn bind(source: &str) -> Result<Vec<String>, SyntaxError> {
    compile_transitions(source, "lamp", Vec::new(), |events, row| {
        events.push(row.event.to_owned());
        Ok(())
    })
}

fn rejected(source: &str, line: usize) {
    let error = generate(source, "lamp").unwrap_err();
    assert_eq!(error, bind(source).unwrap_err());
    assert!(
        error.to_string().contains(&format!("at {line}:")),
        "{error}"
    );
}

#[test]
fn deterministic_types_and_prebound_rows_follow_their_respective_sources() {
    assert_eq!(bind(PROFILE).unwrap(), ["SWITCH", "tick"]);
    let rust = generate(PROFILE, "lamp").unwrap();
    let redirected = PROFILE.replace("count: :switches", "count: :ticks");
    assert_eq!(generate(PROFILE, "lamp").unwrap(), rust);
    let changed = generate(&redirected, "lamp").unwrap();
    let types = |s: &str| s.find("fn bound_rules").unwrap();
    assert_eq!(&rust[..types(&rust)], &changed[..types(&changed)]);
    assert_ne!(changed, rust);
    for token in [
        "enum Stage",
        "rename = \"SWITCH\"",
        "enum Mode",
        "enum Color",
        "struct Decision",
        "Option<Mode>",
        "struct Totals",
        "enum Count",
        "enum Tally",
        "struct Sessions",
    ] {
        assert!(rust.contains(token), "{token}");
    }
    assert_eq!(rust.matches("+= 1").count(), 3);
    assert!(!rust.contains("Duration =>"));
    let pos = ["switches", "duration", "size", "groups", "ticks"]
        .map(|field| rust.find(&format!("#{field}:")).unwrap());
    assert!(pos.windows(2).all(|p| p[0] < p[1]));
    assert!(generate(PROFILE, "other").is_err());
    assert!(generate("template :lamp\n|> on :tick, next: :on", "lamp").is_err());
}

#[test]
fn generated_types_cannot_shadow_the_stage_conversion_trait() {
    let source = PROFILE.replace(":color,", ":from,");
    let rust = generate(&source, "lamp").unwrap();
    assert!(rust.contains("enum From"));
    assert!(rust.contains("impl ::core::convert::From<Stage> for u8"));
}

#[test]
fn omitted_facts_mean_no_local_facts_not_an_open_vocabulary() {
    let source = PROFILE.replace("|> facts :enabled\n", "");
    rejected(&source, 8);
    assert!(generate(&source.replace(":enabled, ", ""), "lamp").is_ok());
    let unbound = "template :lamp\n|> on :tick, :custom, next: :on";
    assert_eq!(bind(unbound).unwrap(), ["tick"]);
}

#[test]
fn typed_slots_reject_cross_bank_and_host_only_writes_before_emission() {
    for (from, to) in [
        ("count: :switches", "count: :finished"),
        ("count: :switches", "typo: :switches"),
        ("count: :switches", "count: :duration"),
        ("count: :switches", "count: :size"),
        ("count: :switches", "count: :groups"),
        ("on :SWITCH", "on :switch"),
        ("next: :on", "next: :unknown"),
        ("show: :green", "show: :off"),
        (":state.off", ":state.reset"),
        (":enabled, next", ":available, next"),
    ] {
        assert!(PROFILE.contains(from));
        rejected(&PROFILE.replace(from, to), 9);
    }
    for to in [
        "extra: :finished",
        "extra: :duration",
        "extra: :size",
        "extra: :groups",
    ] {
        rejected(&PROFILE.replace("extra: :ticks", to), 10);
    }
    rejected(&PROFILE.replace(":unless.off", ":unless.dormant"), 10);
    rejected(&PROFILE.replace("tally: :finished", "tally: :ticks"), 10);
}

#[test]
fn names_modes_and_aliases_fail_closed_at_the_declaration() {
    for (from, to, line) in [
        ("events :SWITCH", "events :SWITCH, :switch", 2),
        ("events :SWITCH", "events :Switch", 2),
        ("events :SWITCH", "events :two-words", 2),
        ("events :SWITCH", "events :bad__word", 2),
        ("events :SWITCH", "events :name_1", 2),
        ("events :SWITCH", "events :self", 2),
        ("events :SWITCH", "events \"event\"", 2),
        ("mode.default", "stage", 3),
        ("mode.default", "bound_state", 3),
        ("mode.default", "bound_rule", 3),
        ("facts :enabled", "facts :orphan", 4),
        ("facts :enabled", "facts :mode.host", 4),
        ("facts :enabled", "facts :color.host", 5),
        ("groups.host", "totals.host", 7),
        ("groups.host", "sessions.host", 8),
        ("groups.host", "count.host", 7),
        ("groups.host", "decision.host", 7),
        (":sessions, :finished", ":sessions, :finished.total", 8),
        ("mode.default", "decision", 3),
        ("mode.default", "mode.host", 3),
        ("mode.default", "mode.unknown", 3),
        ("facts :enabled", "facts :native.host, :enabled", 4),
        ("effect :show", "effect :next", 5),
        ("effect :show", "effect :show.unknown", 5),
        ("effect :show", "effect :count", 6),
        (":count.extra", ":count.count", 6),
        (":count.extra", ":count.a.b.c.d", 6),
        (":count.extra", ":mode.extra", 6),
        (":duration.total", ":duration.unknown", 6),
        (":size.bytes", ":switches.host", 7),
        (":ticks\n", ":ticks.path.other\n", 7),
        ("counters :tally", "counters :extra", 8),
    ] {
        assert!(PROFILE.contains(from));
        rejected(&PROFILE.replace(from, to), line);
    }
    rejected(&format!("{PROFILE}|> members :late"), 11);
    rejected(&PROFILE.replace("events :SWITCH", "members :SWITCH"), 2);
}

#[test]
fn declaration_limits_do_not_consume_rule_capacity() {
    let events = (1..=64)
        .map(|n| format!(":e{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    let header = format!("template :lamp\n|> events {events}\n|> states :mode, :on\n");
    let rules = "|> on :e1, next: :on\n".repeat(128);
    assert_eq!(bind(&format!("{header}{rules}")).unwrap().len(), 128);
    rejected(&format!("{header}|> members :on\n{rules}"), 4);
    rejected(
        &format!(
            "template :lamp\n|> events {events}\n|> members :e65\n|> states :mode, :on\n{rules}"
        ),
        3,
    );
    let outputs = (1..=14)
        .map(|n| format!("|> effect :p{n}, :e{n}, :ok\n"))
        .collect::<String>();
    assert!(generate(&format!("{header}{outputs}{rules}"), "lamp").is_ok());
    rejected(&format!("{header}{outputs}|> facts :ready\n{rules}"), 18);
    assert!(generate(&format!("{header}{rules}{rules}"), "lamp").is_err());
}

#[test]
fn host_types_are_named_not_inline_code_and_require_a_typed_binder() {
    let host = PROFILE
        .replace("facts :enabled", "facts :custom.host")
        .replace(
            "effect :show, :color, :red, :green",
            "effect :show, :color.host",
        );
    assert!(generate(&host, "lamp").is_ok());
    assert!(bind(&host).is_ok());
    rejected(&host.replace("color.host", "color.host, :blue"), 5);
    rejected(
        &host.replace("color.host", "color.host\n|> members :blue"),
        6,
    );
    rejected(&host.replace("color.host", "color.host.foo"), 5);
    let rejected = compile_transitions(&host, "lamp", (), |_, _| Err("unknown host color"));
    assert!(
        rejected
            .unwrap_err()
            .to_string()
            .contains("unknown host color at 9:")
    );
}

#[test]
fn numeric_counter_segments_preserve_wire_names_without_aliasing_variants() {
    let source = PROFILE
        .replace("switches", "status_200_ok")
        .replace("groups.host", "code_42_map.host");
    let rust = generate(&source, "lamp").unwrap();
    assert!(rust.contains("pub r#status_200_ok: usize"));
    assert!(rust.contains("rename = \"status_200_ok\""));
    assert!(rust.contains("pub r#code_42_map: Code42Map"));
    assert_eq!(bind(&source).unwrap(), ["SWITCH", "tick"]);
    rejected(&source.replace(":ticks\n", ":status200_ok\n"), 7);
    rejected(&source.replace("status_200_ok", "status_2xx"), 6);
    rejected(&source.replace("status_200_ok", "status__200"), 6);
    rejected(&source.replace(":green", ":green_1"), 5);
}
