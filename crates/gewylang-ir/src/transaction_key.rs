//! Resolve field names once, then project exact, bounded keys per observation.
use alloc::{boxed::Box, vec::Vec};
use gewylang_contract::TransactionPlan;

pub struct TransactionKeyPlan<F>(Vec<F>);

pub enum KeyValue<'a> {
    Unsigned(u64),
    Opaque(&'a [u8]),
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum Part {
    Unsigned(u64),
    Opaque(Box<[u8]>),
}

/// Equality preserves type, component boundaries and leading zeroes. These
/// runtime-only values intentionally have no display, debug or wire encoding.
#[derive(Eq, Ord, PartialEq, PartialOrd)]
pub struct TransactionKey([Option<Part>; TransactionPlan::MAX_KEY_FIELDS]);

impl<F: Copy> TransactionKeyPlan<F> {
    /// The host lists fields available in both directions. An explicit key
    /// may refine the minimum, never omit part of it or add arbitrary bytes.
    pub fn bind(
        transaction: Option<&TransactionPlan>,
        required: &[(&str, F)],
        optional: &[(&str, F)],
    ) -> Result<Self, &'static str> {
        if !(1..=TransactionPlan::MAX_KEY_FIELDS).contains(&required.len()) {
            return Err("expected 1..4 required transaction key fields");
        }
        for (index, (name, _)) in required.iter().enumerate() {
            if required[..index].iter().any(|(other, _)| other == name) {
                return Err("duplicate required transaction key field");
            }
        }
        let names = transaction.map(TransactionPlan::key).unwrap_or_default();
        if names.is_empty() {
            let mut defaults = required.to_vec();
            defaults.sort_unstable_by_key(|&(name, _)| name);
            return Ok(Self(defaults.into_iter().map(|(_, field)| field).collect()));
        }
        let mut fields = Vec::with_capacity(names.len());
        for name in names {
            let (_, selector) = required
                .iter()
                .chain(optional)
                .find(|(n, _)| n == name)
                .ok_or("transaction key field is not available on both sides of this operation")?;
            fields.push(*selector);
        }
        if required
            .iter()
            .any(|(name, _)| !names.iter().any(|n| n == name))
        {
            return Err("transaction key omits required correlation evidence");
        }
        Ok(Self(fields))
    }

    /// Absence is not an empty byte string, nor is it a wildcard.
    pub fn project<'a>(
        &self,
        mut read: impl FnMut(F) -> Option<KeyValue<'a>>,
    ) -> Option<TransactionKey> {
        let mut parts = [const { None }; TransactionPlan::MAX_KEY_FIELDS];
        for (slot, &field) in parts.iter_mut().zip(&self.0) {
            *slot = Some(match read(field)? {
                KeyValue::Unsigned(n) => Part::Unsigned(n),
                KeyValue::Opaque(bytes) if bytes.len() <= 512 => Part::Opaque(bytes.into()),
                KeyValue::Opaque(_) => return None,
            });
        }
        Some(TransactionKey(parts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gewylang_contract::Completion;

    fn plan(fields: &[&str]) -> TransactionPlan {
        let Completion::Transaction(mut plan) =
            Completion::parse("transaction", &["ambiguous"]).unwrap()
        else {
            panic!("expected transaction")
        };
        plan.set_key(fields).unwrap();
        plan
    }

    #[test]
    fn keys_preserve_binary_boundaries_types_and_missing_values() {
        let required = [("right", 1), ("left", 0)];
        let explicit = plan(&["right", "left"]);
        let keys = TransactionKeyPlan::bind(Some(&explicit), &required, &[]).unwrap();
        let default = TransactionKeyPlan::bind(None, &required, &[]).unwrap();
        let pair = |left: &[u8], right: &[u8]| {
            keys.project(|field| Some(KeyValue::Opaque(if field == 0 { left } else { right })))
        };
        assert!(pair(b"ab", b"c") != pair(b"a", b"bc"));
        assert!(pair(b"", &[0]) != pair(&[0], b""));
        assert!(pair(&[0], &[0]) != keys.project(|_| Some(KeyValue::Unsigned(0))));
        assert!(
            pair(b"a", b"b")
                == default.project(|i| Some(KeyValue::Opaque(if i == 0 { b"a" } else { b"b" })))
        );
        assert!(pair(&[0; 512], b"").is_some());
        assert!(pair(&[0; 513], b"").is_none());
        assert!(
            keys.project(|i| (i == 0).then_some(KeyValue::Unsigned(0)))
                .is_none()
        );
    }

    #[test]
    fn extra_fields_can_refine_but_never_weaken_the_host_key() {
        let bind = |fields: &[&str]| {
            TransactionKeyPlan::bind(Some(&plan(fields)), &[("id", 0)], &[("channel", 1)])
        };
        assert!(bind(&["channel"]).is_err());
        assert!(bind(&["id", "other"]).is_err());
        let keys = bind(&["id", "channel"]).unwrap();
        let key = |channel| {
            keys.project(|i| Some(KeyValue::Unsigned(if i == 0 { 9 } else { channel })))
                .unwrap()
        };
        let mut tx = crate::Transactions::new(gewylang_contract::RetryPolicy::Ambiguous);
        assert_eq!(tx.request(key(3), 1, "a"), crate::Progress::Pending);
        assert_eq!(tx.request(key(4), 2, "b"), crate::Progress::Pending);
        assert_eq!(tx.reply(&key(4), 3, |_| true), Some("b"));
        assert_eq!(tx.reply(&key(3), 4, |_| true), Some("a"));
    }
}
