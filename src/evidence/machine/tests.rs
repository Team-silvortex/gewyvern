//! Cross-check the actual generated Rust types, not just the emitter's text.
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{from_value, json, to_string, to_value};

pub(in crate::evidence) fn bank<B, D>(source: &str, key: &str, apply: impl Fn(D, &mut B))
where
    B: Default + Serialize,
    D: DeserializeOwned,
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
            apply(action, &mut totals);
            assert_eq!(to_value(totals).unwrap(), expected, "{key}.{name}");
        }
        seen += 1;
    }
    assert_eq!(seen, blank.as_object().unwrap().len());
    let mut empty = B::default();
    apply(from_value(json!({})).unwrap(), &mut empty);
    assert_eq!(to_value(empty).unwrap(), blank);
    assert!(from_value::<D>(json!({(key): "__Unset"})).is_err());
}

// Keep the source compiler as a test oracle and for the rule-substitution
// tests. Production gets neither an interpreter nor a path to a policy file.
macro_rules! source_policy {
    ($load:ident, $template:literal) => {
        const SOURCE: &str = include_str!(concat!(stringify!($load), ".gewy"));

        impl Policy {
            fn compile(source: &str) -> Result<Self, gewylang_syntax::SyntaxError> {
                Self::compile_checked(source, |_, _, _, _| {})
            }

            fn compile_checked(
                source: &str,
                mut observe: impl FnMut(
                    Stage,
                    &Option<std::ops::RangeInclusive<u64>>,
                    &[&str],
                    Decision,
                ),
            ) -> Result<Self, gewylang_syntax::SyntaxError> {
                gewylang_compiler::compile_transitions(
                    source,
                    $template,
                    Self::new(Stage::Summary),
                    |policy, row| {
                        let event = $crate::evidence::machine::name::<Stage>(row.event)?;
                        let action: Decision = serde_json::to_value(row.outputs)
                            .and_then(serde_json::from_value)
                            .map_err(|_| "invalid transition output")?;
                        observe(event, &row.value, &row.guards, action);
                        let rule = (event, row.value, row.guards.as_slice(), action);
                        policy.insert(Stage::Finish, rule, |a| a.next.is_some())
                    },
                )
            }
        }

        #[test]
        fn generated_rules_match_typed_source() {
            let mut rows = bound_rules().into_iter();
            Policy::compile_checked(SOURCE, |event, range, keys, action| {
                let (stage, value, guards, result) = rows.next().expect("missing generated rule");
                assert_eq!(stage, event);
                assert_eq!(&value, range);
                assert_eq!(guards, keys);
                assert!(result == action, "wrong generated action for {event:?}");
            })
            .unwrap();
            assert!(rows.next().is_none());
        }
    };
}
pub(in crate::evidence) use source_policy;
