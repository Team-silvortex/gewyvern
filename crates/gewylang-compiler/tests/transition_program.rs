use gewylang_compiler::{
    TransitionProfile, compile_transition_bindings as rows, compile_transition_program as program,
};

const PROFILE: TransitionProfile<'static> = TransitionProfile {
    summary: "report",
    finish: "stop",
    cause: Some("show"),
    max_value: u16::MAX as u64,
};

fn lamp() -> String {
    include_str!("fixtures/lamp.gewy")
        .replace(
            "events :SWITCH, :tick",
            "events :SWITCH, :tick, :stop, :report",
        )
        .replace(":color,", ":color.default,")
}

fn error(source: &str, expected: &str, line: usize) {
    let err = program(source, "lamp", PROFILE).unwrap_err().to_string();
    assert!(
        err.contains(expected) && err.contains(&format!("at {line}:")),
        "{err}"
    );
}

#[test]
fn typed_dispatch_binds_host_facts_and_lowers_each_bank_in_declaration_order() {
    let source = lamp().replace("facts :enabled", "facts :enabled, :signal.host")
        + "|> on :SWITCH, :command, show: :red\n\
           |> on :tick, 2, 65535, :orphan, :gap, :blue, next: :off\n\
           |> on :stop, :missing, :cause.green, next: :off\n\
           |> on :report, 0, :state.off, tally: :finished\n";
    let rust = program(&source, "lamp", PROFILE).unwrap();
    assert_eq!(rust, program(&source, "lamp", PROFILE).unwrap());
    for token in [
        "type BoundCause = Color",
        "BoundGuard::State(BoundState::Off)",
        "BoundGuard::Unless(BoundState::Off)",
        "BoundGuard::Fact(Fact::Enabled)",
        "BoundGuard::Fact(Fact::Signal(Signal::Blue))",
        "BoundGuard::Orphan",
        "BoundGuard::Missing",
        "BoundGuard::Gap",
        "BoundGuard::Cause(BoundCause::Green)",
        "BoundInput::Command",
        "Observation(Some(2..=65535))",
        "Observation(Some(0))",
    ] {
        assert!(rust.contains(token), "{token}");
    }
    let count = rust.find("action.r#count.increment(self)").unwrap();
    let extra = rust.find("action.r#extra.increment(self)").unwrap();
    let tally = rust.find("action.r#tally.increment(self)").unwrap();
    assert!(count < extra && extra < tally);
    for token in [
        "bound_rules",
        "state.off",
        "cause.green",
        "serde_json",
        "Vec<",
        "TransitionTable",
    ] {
        assert!(!rust.contains(token), "{token}");
    }
}

#[test]
fn invalid_selectors_point_to_source_before_emitting_rust() {
    for (rule, reason) in [
        ("tick, :vendor.z, next: :off", "unknown transition guard"),
        ("tick, :command, :gap, next: :on", "command boundaries"),
        ("tick, 0, :command, next: :on", "command boundaries"),
        ("tick, 0, :missing, next: :on", "missing value"),
        ("tick, 0, 65536, next: :on", "out of range"),
        ("tick, :cause.green, next: :on", "declared cause"),
        ("stop, :cause.unknown, next: :on", "declared cause"),
        ("report, next: :on", "summary only reads"),
        ("report, :unless.on, tally: :finished", "summary only reads"),
        (
            "report, :state.off, :gap, tally: :finished",
            "summary only reads",
        ),
        ("report, :command, count: :ticks", "summary only reads"),
    ] {
        let source = format!("{}|> on :{rule}", lamp());
        // The older API deliberately leaves host roles to its own row consumer.
        rows(&source, "lamp").unwrap();
        error(&source, reason, 11);
    }
    let host = lamp().replace("facts :enabled", "facts :signal.host");
    error(&host.replace(":enabled,", ":bad__id,"), "snake_case", 9);
}

#[test]
fn roles_and_generated_names_are_checked_only_for_the_typed_entry_point() {
    let source = lamp();
    for p in [
        TransitionProfile {
            summary: "stop",
            ..PROFILE
        },
        TransitionProfile {
            finish: "absent",
            ..PROFILE
        },
        TransitionProfile {
            cause: Some("count"),
            ..PROFILE
        },
        TransitionProfile {
            cause: Some("next"),
            ..PROFILE
        },
        TransitionProfile {
            cause: Some("unknown"),
            ..PROFILE
        },
    ] {
        assert!(program(&source, "lamp", p).is_err());
    }
    assert!(program(&source.replace("color.default", "color"), "lamp", PROFILE).is_err());
    for name in ["bound_guard", "bound_cause", "bound_input"] {
        let collision = source.replace("mode.default", name);
        rows(&collision, "lamp").unwrap();
        error(&collision, "duplicate binding", 3);
    }
    let no_roles = TransitionProfile {
        cause: None,
        ..PROFILE
    };
    let plain = source
        .replace("|> facts :enabled\n", "")
        .replace(":enabled, ", "");
    let rust = program(&plain, "lamp", no_roles).unwrap();
    assert!(rust.contains("TransitionGuard<BoundState, BoundCause, ()>"));
    assert!(rust.contains("type BoundCause = ();"));
    assert!(
        program(
            &(plain + "|> on :stop, :cause.red, next: :off"),
            "lamp",
            no_roles
        )
        .is_err()
    );
}

#[test]
fn shadowing_respects_commands_guard_subsets_and_holes_between_ranges() {
    let commands = lamp() + "|> on :tick, next: :on\n|> on :tick, :command, next: :off\n";
    program(&commands, "lamp", PROFILE).unwrap();
    error(
        &(commands + "|> on :tick, :command, next: :on"),
        "duplicate command",
        13,
    );
    let source = lamp()
        + "|> on :stop, 3, 4, :gap, next: :off\n\
                         |> on :stop, 1, 2, :gap, next: :off\n\
                         |> on :stop, 1, 4, :enabled, :gap, next: :on";
    error(&source, "shadowed", 13);
    program(&source.replace("1, 2,", "1,"), "lamp", PROFILE).unwrap();
    program(
        &source.replace(":enabled, :gap,", ":enabled,"),
        "lamp",
        PROFILE,
    )
    .unwrap();
}

#[test]
fn full_width_numbers_do_not_cover_absence_or_wrap_at_the_upper_bound() {
    let wide = TransitionProfile {
        max_value: u64::MAX,
        ..PROFILE
    };
    let source = format!("{}|> on :stop, 0, {}, next: :off\n", lamp(), u64::MAX);
    let rust = program(&format!("{source}|> on :stop, next: :on"), "lamp", wide).unwrap();
    assert!(rust.contains("Observation(Some(0..=18446744073709551615))"));
    let covered = format!("{source}|> on :stop, {}, next: :on", u64::MAX);
    assert!(
        program(&covered, "lamp", wide)
            .unwrap_err()
            .to_string()
            .contains("shadowed")
    );
}

fn indexed(header: &str) -> String {
    lamp().replacen("|> on", &format!("{header}\n|> on"), 1)
}

const OWNERS: &str = "|> binding :keep, :replace, :taint, :release
|> index :owners.resettable, :left.host.side, :right.host.side, :unit.u16, :zone.u8
    |> by :show.red, :left, :unit, :zone
    |> by :show.green, :right, :unit, :none";

#[test]
fn local_scopes_project_into_one_typed_key_in_both_apis() {
    let source = indexed(OWNERS);
    let code = program(&source, "lamp", PROFILE).unwrap();
    let legacy = rows(&source, "lamp").unwrap();
    for rust in [&code, &legacy] {
        for token in [
            "slot_owners(",
            "drain_owners(",
            "Color::Red => (r#left, r#unit, Some(r#zone)",
            "Color::Green => (r#right, r#unit, None",
            "type Owners = (Side, u16, ::core::option::Option<u8>",
            "Binding::Taint",
            "Binding::Release",
        ] {
            assert!(rust.contains(token), "{token}");
        }
    }
    assert!(!legacy.contains("gewylang_ir"));
    for rust in [
        rows(&lamp(), "lamp").unwrap(),
        program(&lamp(), "lamp", PROFILE).unwrap(),
    ] {
        assert!(
            !rust.contains("BoundIndexes")
                && !rust.contains("BoundSlot")
                && !rust.contains("__index_alloc")
        );
    }
    let simple = program(
        &indexed(
            "|> index :aliases.unique, :name.host\n|> index :seen.claim, :lane.u64, :seq.usize",
        ),
        "lamp",
        PROFILE,
    )
    .unwrap();
    assert!(simple.contains("bind_aliases") && simple.contains("lookup_aliases"));
    assert!(simple.contains("claim_seen") && !simple.contains("BoundSlot"));
}

#[test]
fn index_names_do_not_shadow_rust_traits_in_the_emitted_module() {
    let source = indexed(&OWNERS.replace("owners.resettable", "iterator.resettable"));
    for code in [
        rows(&source, "lamp").unwrap(),
        program(&source, "lamp", PROFILE).unwrap(),
    ] {
        assert!(code.contains("type Iterator = "));
        assert!(code.contains("drain_iterator(&mut self) -> impl ::core::iter::Iterator"));
    }
}

#[test]
fn malformed_layouts_fail_before_emission_or_visiting_any_rule() {
    for (from, to, why, line) in [
        (":keep, :replace", ":replace, :keep", "keep first", 9),
        (":taint", ":overwrite", "unknown binding", 9),
        (":replace, ", "", "replace", 9),
        (".resettable", ".other", "index mode", 10),
        (".host.side", ".host.self", "reserved", 10),
        (".host.side", ".host.mode", "conflicting", 10),
        (".host.side", ".host.some.path", "snake_case", 10),
        (":unit.u16", ":left.u16", "duplicate", 10),
        (":zone.u8", ":none.u8", "reserved", 10),
        (":unit.u16", ":unit.f32", "index type", 10),
        (":zone.u8", ":zone.u8, :extra.u8", "1..4", 10),
        (":show.red", ":count.switches", "scope effect", 11),
        (":left, :unit", ":left, :left", "repeated", 11),
        (
            ":left, :unit, :zone",
            ":none, :none, :none",
            "empty projection",
            11,
        ),
        (":show.green", ":show.red", "duplicate scope", 12),
        (":show.green", ":show.blue", "scope variant", 12),
        (":right, :unit", ":unit, :right", "incompatible", 12),
        (
            ":right, :unit",
            ":right, :unknown",
            "unknown projection",
            12,
        ),
        (":right, :unit, :none", ":right, :unit", "equal-width", 12),
        (":right, :unit, :none", ":left, :unit, :none", "unused", 11),
        (":unit, :zone", ":unit, :none", "empty key column", 11),
        (
            "    |> by :show.green, :right, :unit, :none",
            "",
            "incomplete",
            11,
        ),
    ] {
        let source = indexed(&OWNERS.replacen(from, to, 1));
        error(&source, why, line);
        assert!(rows(&source, "lamp").is_err());
        assert!(
            gewylang_compiler::compile_transitions(&source, "lamp", (), |_, _| panic!(
                "visited after {from} -> {to}"
            ))
            .is_err()
        );
    }
}

#[test]
fn index_declarations_obey_namespace_and_capacity_limits() {
    for (extra, why, line) in [
        ("|> index :x.slot, :k.u32", "preceding binding", 9),
        ("|> index :x.claim", "1..4", 9),
        ("|> index :x.unique, :k.u32, :id.u8", "one unique", 9),
        (
            "|> index :x.claim, :k.u32\n|> by :show.red, :k",
            "preceding slot",
            10,
        ),
        (
            "|> index :x.claim, :k.u32\n|> index :x.unique, :id.u8",
            "duplicate",
            10,
        ),
        (
            "|> effect :x, :bound_slot, :ok\n|> index :ids.claim, :k.u16",
            "duplicate",
            10,
        ),
        (
            "|> index :x.unique, :k.host\n|> effect :y, :k, :bad",
            "conflicting",
            10,
        ),
        ("|> by :show.red, :k", "preceding slot", 9),
    ] {
        error(&indexed(extra), why, line);
    }
    let declarations = (0..10)
        .map(|i| format!("|> index :seen{i}.claim, :key.u32\n"))
        .collect::<String>();
    program(&indexed(&declarations), "lamp", PROFILE).unwrap();
    error(
        &indexed(&(declarations + "|> index :extra.claim, :key.u32")),
        "at most 16",
        19,
    );
}
