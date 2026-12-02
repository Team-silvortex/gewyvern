use crate::{IrChangeKind, MAX_IR_DIFF_CHANGES, RulePredicates};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Serialize)]
pub struct PredicateChange {
    /// JSON Pointer relative to the predicates object in a snapshot.
    pub pointer: String,
    pub kind: IrChangeKind,
}

#[derive(Debug, Serialize)]
pub struct PredicateDiff {
    pub before_fingerprint: String,
    pub after_fingerprint: String,
    pub changes: Vec<PredicateChange>,
    pub truncated: bool,
}

/// Compare ordered lowered operands, not whole-program behavior or report metadata.
pub fn diff_rule_predicates<P: Serialize>(
    before: &RulePredicates<P>,
    after: &RulePredicates<P>,
) -> Result<PredicateDiff, serde_json::Error> {
    let before = before.snapshot()?;
    let after = after.snapshot()?;
    let mut changes = Vec::new();
    let complete = before.predicate_fingerprint == after.predicate_fingerprint
        || walk(
            Some(&before.predicates),
            Some(&after.predicates),
            "",
            &mut changes,
        );
    Ok(PredicateDiff {
        before_fingerprint: before.predicate_fingerprint,
        after_fingerprint: after.predicate_fingerprint,
        changes,
        truncated: !complete,
    })
}

fn child(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

// An added or removed subtree is reported once, at its root.
fn walk(
    before: Option<&Value>,
    after: Option<&Value>,
    path: &str,
    out: &mut Vec<PredicateChange>,
) -> bool {
    let kind = match (before, after) {
        (Some(Value::Object(a)), Some(Value::Object(b))) => {
            return a
                .iter()
                .all(|(k, v)| walk(Some(v), b.get(k), &child(path, k), out))
                && b.iter()
                    .filter(|(k, _)| !a.contains_key(*k))
                    .all(|(k, v)| walk(None, Some(v), &child(path, k), out));
        }
        (Some(Value::Array(a)), Some(Value::Array(b))) => {
            return (0..a.len().max(b.len()))
                .all(|i| walk(a.get(i), b.get(i), &format!("{path}/{i}"), out));
        }
        (None, Some(_)) => IrChangeKind::Added,
        (Some(_), None) => IrChangeKind::Removed,
        // JSON distinguishes the encoded signs of float zero even though Number equality does not.
        (Some(Value::Number(a)), Some(Value::Number(b)))
            if a.is_f64()
                && a == b
                && a.as_f64().map(f64::to_bits) != b.as_f64().map(f64::to_bits) =>
        {
            IrChangeKind::Modified
        }
        _ if before == after => return true,
        _ => IrChangeKind::Modified,
    };
    if out.len() == MAX_IR_DIFF_CHANGES {
        return false;
    }
    out.push(PredicateChange {
        pointer: path.to_owned(),
        kind,
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn program(rules: Vec<Value>) -> RulePredicates<Value> {
        RulePredicates {
            program: Some(rules),
            reason: None,
        }
    }

    #[test]
    fn distinguishes_missing_from_null_and_escapes_pointer_segments() {
        let before = program(vec![json!({"n":null,"~/":{"v":1}})]);
        let after = program(vec![
            json!({"~/":{"v":2},"z":null}),
            json!({"subtree":[1,2]}),
        ]);
        let diff = diff_rule_predicates(&before, &after).unwrap();
        assert_eq!(
            diff.changes
                .iter()
                .map(|c| (c.pointer.as_str(), c.kind))
                .collect::<Vec<_>>(),
            [
                ("/program/0/n", IrChangeKind::Removed),
                ("/program/0/~0~1/v", IrChangeKind::Modified),
                ("/program/0/z", IrChangeKind::Added),
                ("/program/1", IrChangeKind::Added),
            ]
        );
        assert!(!diff.truncated);
        assert_ne!(diff.before_fingerprint, diff.after_fingerprint);
    }

    #[test]
    fn only_marks_truncation_if_another_difference_exists() {
        for n in [MAX_IR_DIFF_CHANGES, MAX_IR_DIFF_CHANGES + 1] {
            let before = program(vec![json!(0); n]);
            let after = program(vec![json!(1); n]);
            let diff = diff_rule_predicates(&before, &after).unwrap();
            assert_eq!(diff.changes.len(), MAX_IR_DIFF_CHANGES);
            assert_eq!(diff.truncated, n > MAX_IR_DIFF_CHANGES);
        }
    }

    #[test]
    fn reports_signed_zero_when_its_canonical_encoding_changes() {
        let diff =
            diff_rule_predicates(&program(vec![json!(0.0)]), &program(vec![json!(-0.0)])).unwrap();
        assert_ne!(diff.before_fingerprint, diff.after_fingerprint);
        assert_eq!(diff.changes[0].pointer, "/program/0");
    }
}
