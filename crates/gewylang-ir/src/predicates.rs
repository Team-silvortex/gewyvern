use serde::Serialize;
use sha2::{Digest, Sha256};

/// This encoding is independent of the v1 binding/analysis wire and report fingerprints.
pub const PREDICATE_FINGERPRINT_VERSION: u32 = 1;

/// The host supplies typed, JSON-serializable predicates, not display strings.
/// Arrays preserve rule, matcher and compound-child order.
#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct RulePredicates<P> {
    pub program: Option<Vec<P>>,
    pub reason: Option<ReasonPredicates<P>>,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ReasonPredicates<P> {
    Builtin(String),
    Declarative(Vec<P>),
}

#[derive(Debug, Serialize)]
pub struct PredicateSnapshot {
    pub encoding_version: u32,
    pub predicate_fingerprint: String,
    pub predicates: serde_json::Value,
}

impl<P: Serialize> RulePredicates<P> {
    /// Object keys are sorted recursively; no whitespace or trailing newline is hashed.
    pub fn fingerprint(&self) -> Result<String, serde_json::Error> {
        Ok(self.snapshot()?.predicate_fingerprint)
    }

    /// Return the exact structured input to the fingerprint alongside its digest.
    pub fn snapshot(&self) -> Result<PredicateSnapshot, serde_json::Error> {
        let mut value = serde_json::to_value(self)?;
        value.sort_all_objects();
        let mut hash = Sha256::new();
        hash.update(format!(
            "gewylang/predicates/v{PREDICATE_FINGERPRINT_VERSION}\0"
        ));
        hash.update(serde_json::to_vec(&value)?);
        let hex = crate::fingerprint::digest_hex(&hash.finalize());
        Ok(PredicateSnapshot {
            encoding_version: PREDICATE_FINGERPRINT_VERSION,
            predicate_fingerprint: format!(
                "sha256:predicate-v{PREDICATE_FINGERPRINT_VERSION}:{hex}"
            ),
            predicates: value,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compact_sorted_json_matches_the_domain_separated_golden_digest() {
        let set = RulePredicates {
            program: Some(vec![
                json!({"kind":"sample", "args":{"value":64,"mask":255}}),
            ]),
            reason: None,
        };
        assert_eq!(
            set.fingerprint().unwrap(),
            "sha256:predicate-v1:72465dce4b0bcff3506170ee992066f26c9bf1bf6e38f4b303e9c3ac8ef080e9"
        );
    }

    #[test]
    fn model_absence_builtin_identity_and_list_order_are_distinct() {
        let fp = |program: Option<Vec<u8>>, reason| {
            RulePredicates { program, reason }.fingerprint().unwrap()
        };
        assert_ne!(fp(None, None), fp(Some(vec![]), None));
        assert_ne!(
            fp(None, Some(ReasonPredicates::Declarative(vec![]))),
            fp(None, None)
        );
        assert_ne!(
            fp(None, Some(ReasonPredicates::Builtin("one".into()))),
            fp(None, Some(ReasonPredicates::Builtin("two".into())))
        );
        assert_ne!(fp(Some(vec![1, 2]), None), fp(Some(vec![2, 1]), None));
    }
}
