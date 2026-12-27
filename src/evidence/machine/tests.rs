//! Cross-check the actual generated Rust types, not just the emitter's text.
use gewylang_ir::TransitionGuard as Guard;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{from_value, json, to_string, to_value};

pub(crate) fn bank<B, D>(source: &str, key: &str, apply: impl Fn(&mut B, D) -> D)
where
    B: Default + Serialize,
    D: DeserializeOwned + Copy + Eq,
{
    let rows = gewylang_syntax::parse_str(source).unwrap().body;
    let start = rows
        .iter()
        .position(|r| r.name == "counters" && r.args[0][1..].split('.').any(|k| k == key))
        .unwrap();
    let fields = rows[start].args[2..].iter().chain(
        rows[start + 1..]
            .iter()
            .take_while(|r| r.name == "members")
            .flat_map(|r| &r.args),
    );
    let blank = to_value(B::default()).unwrap();
    let serialized = to_string(&B::default()).unwrap();
    let mut remaining = serialized.as_str();
    let mut seen = 0;
    for field in fields {
        let field = field.strip_prefix(':').unwrap();
        let (name, writable) = field
            .split_once('.')
            .map_or((field, true), |(n, _)| (n, false));
        let label = format!("\"{name}\":");
        remaining = remaining
            .split_once(&label)
            .unwrap_or_else(|| panic!("missing or reordered {key}.{name}"))
            .1;
        let action = from_value::<D>(json!({ (key): name }));
        assert_eq!(action.is_ok(), writable, "{key}.{name}");
        if let Ok(action) = action {
            let mut totals = B::default();
            let mut expected = blank.clone();
            assert_eq!(expected[name], 0);
            expected[name] = json!(1);
            assert!(apply(&mut totals, action) == action);
            assert_eq!(to_value(totals).unwrap(), expected, "{key}.{name}");
        }
        seen += 1;
    }
    assert_eq!(seen, blank.as_object().unwrap().len());
    let mut empty = B::default();
    apply(&mut empty, from_value(json!({})).unwrap());
    assert_eq!(to_value(empty).unwrap(), blank);
    assert!(from_value::<D>(json!({(key): "__Unset"})).is_err());
}

type Selection<S, C, F> = Option<Vec<Guard<S, C, F>>>;

// Reference binder for the 2.9.3 string selectors. Kept independent of code generation.
pub(crate) fn reference<S: DeserializeOwned, C: DeserializeOwned, F: DeserializeOwned>(
    summary: bool,
    finish: bool,
    changes_state: bool,
    value: &Option<std::ops::RangeInclusive<u64>>,
    keys: &[&str],
) -> Result<Selection<S, C, F>, &'static str> {
    use gewyvern_evidence::machine::name;
    if summary
        && (keys.len() > 1 || keys.iter().any(|key| !key.starts_with("state.")) || changes_state)
    {
        return Err("a summary only reads state and an optional number");
    }
    if keys == ["command"] && value.is_none() {
        return Ok(None);
    }
    if value
        .as_ref()
        .is_some_and(|r| *r.end() > u64::from(u16::MAX))
    {
        return Err("numeric selector out of range");
    }
    let mut guards = Vec::with_capacity(keys.len());
    for &key in keys {
        guards.push(match key {
            "command" => return Err("command boundaries cannot be conditional"),
            "orphan" => Guard::Orphan,
            "missing" if value.is_none() => Guard::Missing,
            "missing" => return Err("missing value cannot match a numeric selector"),
            "gap" => Guard::Gap,
            _ => match key.split_once('.') {
                Some(("state", s)) => Guard::State(name(s)?),
                Some(("unless", s)) => Guard::Unless(name(s)?),
                Some(("cause", c)) if finish => Guard::Cause(name(c)?),
                Some(("cause", _)) => return Err("a cause requires the finish event"),
                Some(_) => return Err("unknown transition guard qualifier"),
                None => Guard::Fact(name(key)?),
            },
        });
    }
    Ok(Some(guards))
}

// Keep the source compiler as a test oracle and for the rule-substitution
// tests. Production gets neither an interpreter nor a path to a policy file.
macro_rules! source_policy {
    () => {
        const SOURCE: &str = include_str!(env!("EVIDENCE_SOURCE"));

        impl Policy {
            fn compile(source: &str) -> Result<Self, gewylang_syntax::SyntaxError> {
                Self::compile_checked(source, |_, _, _, _| {})
            }

            fn compile_checked(
                source: &str,
                mut observe: impl FnMut(
                    Stage,
                    &Option<std::ops::RangeInclusive<u64>>,
                    Option<&[BoundGuard]>,
                    Decision,
                ),
            ) -> Result<Self, gewylang_syntax::SyntaxError> {
                gewylang_compiler::compile_transitions(
                    source,
                    env!("EVIDENCE_TEMPLATE"),
                    gewylang_ir::TransitionTable::default(),
                    |policy, row| {
                        let event = gewyvern_evidence::machine::name::<Stage>(row.event)?;
                        let action: Decision = serde_json::to_value(row.outputs)
                            .and_then(serde_json::from_value)
                            .map_err(|_| "invalid transition output")?;
                        let guards = $crate::oracle::reference(
                            event == Stage::Summary,
                            event == Stage::Finish,
                            action.next.is_some(),
                            &row.value,
                            &row.guards,
                        )?;
                        observe(event, &row.value, guards.as_deref(), action);
                        match guards {
                            None => policy.insert_command(event.into(), action),
                            Some(g) => policy.insert(event.into(), row.value, g, action),
                        }
                    },
                )
                .map(|table| Self {
                    reference: Some(table),
                })
            }
        }

        #[test]
        fn generated_rules_match_typed_source() {
            let mut inputs = std::collections::BTreeMap::new();
            let reference = Policy::compile_checked(SOURCE, |event, range, keys, _| {
                let (_, values, guards) = inputs.entry(u8::from(event)).or_insert_with(|| {
                    (
                        event,
                        std::collections::BTreeSet::from([None, Some(0), Some(u16::MAX.into())]),
                        Vec::new(),
                    )
                });
                if let Some(range) = range {
                    for &n in [range.start(), range.end()] {
                        values.extend([
                            Some(n.saturating_sub(1)),
                            Some(n),
                            Some(n.saturating_add(1)),
                        ]);
                    }
                }
                for &guard in keys.unwrap_or_default() {
                    if !guards.contains(&guard) {
                        guards.push(guard);
                    }
                }
            })
            .unwrap();
            let generated = compiled();
            for (event, values, guards) in inputs.into_values() {
                let cmd = |p: &Policy| {
                    p.lookup(event, BoundInput::Command, |_| {
                        panic!("command used a guard")
                    })
                };
                assert!(cmd(generated) == cmd(&reference), "{event:?} command");
                // Independent truth assignments also cover unreachable state
                // combinations and catch changed short-circuit order.
                assert!(guards.len() <= 16, "split this test matrix for {event:?}");
                for value in values {
                    if let Some(n) = value {
                        let raw = reference.reference.as_ref().unwrap().raw(event.into(), n);
                        let selected =
                            generated.lookup(event, BoundInput::Observation(value), |_| false);
                        assert!(raw == selected, "{event:?} raw {n}");
                    }
                    for mask in 0..(1u32 << guards.len()) {
                        let observe = |p: &Policy| {
                            let mut calls = Vec::new();
                            let result = p.lookup(event, BoundInput::Observation(value), |g| {
                                calls.push(g);
                                let bit = guards.iter().position(|k| *k == g).unwrap();
                                mask & (1 << bit) != 0
                            });
                            (calls, result)
                        };
                        let (calls, result) = observe(generated);
                        let (expected, action) = observe(&reference);
                        assert_eq!(calls, expected, "{event:?} {value:?} {mask}");
                        assert!(result == action, "{event:?} {value:?} {mask}");
                    }
                }
            }
        }
    };
}
pub(crate) use source_policy;
