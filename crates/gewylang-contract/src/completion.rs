//! Portable completion policies, independent of packet formats and key types.
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetryPolicy {
    Coalesce,
    Ambiguous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OverflowPolicy {
    Stop,
    DrainKnown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransactionPolicy {
    pub retry: RetryPolicy,
    pub overflow: OverflowPolicy,
}

impl From<RetryPolicy> for TransactionPolicy {
    fn from(retry: RetryPolicy) -> Self {
        Self {
            retry,
            overflow: OverflowPolicy::Stop,
        }
    }
}

/// The key names, never observed values, are part of the program identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionPlan {
    pub policy: TransactionPolicy,
    key: Vec<String>,
}

impl TransactionPlan {
    pub const MAX_KEY_FIELDS: usize = 4;

    /// An omitted key uses the host's minimum correlation evidence.
    pub fn key(&self) -> &[String] {
        &self.key
    }

    pub fn set_key(&mut self, fields: &[impl AsRef<str>]) -> Result<(), &'static str> {
        if !self.key.is_empty() {
            return Err("duplicate transaction key");
        }
        if !(1..=Self::MAX_KEY_FIELDS).contains(&fields.len()) {
            return Err("transaction key requires 1..4 fields");
        }
        let mut names = Vec::with_capacity(fields.len());
        for field in fields {
            let field = field.as_ref();
            if !super::valid_component_name(field) {
                return Err("invalid transaction key field name");
            }
            names.push(field.to_owned());
        }
        names.sort_unstable();
        if names.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("duplicate transaction key field");
        }
        self.key = names;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SequenceScope {
    Flow,
    Socket,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Completion {
    Sequence {
        scope: SequenceScope,
        phases: Vec<String>,
    },
    Transaction(TransactionPlan),
    Branch(super::BranchPlan),
}

impl Completion {
    pub const MAX_PHASES: usize = 64;

    /// The error index is relative to the arguments, not the step name.
    pub fn parse(step: &str, args: &[impl AsRef<str>]) -> Result<Self, (usize, &'static str)> {
        let first = args.first().map(AsRef::as_ref);
        match step {
            "transaction" => {
                let retry = match first {
                    Some("coalesce") => RetryPolicy::Coalesce,
                    Some("ambiguous") => RetryPolicy::Ambiguous,
                    _ => {
                        return Err((
                            0,
                            "transaction requires a retry policy: coalesce or ambiguous",
                        ));
                    }
                };
                let overflow = match &args[1..] {
                    [] => OverflowPolicy::Stop,
                    [value] if value.as_ref() == "stop" => OverflowPolicy::Stop,
                    [value] if value.as_ref() == "drain_known" => OverflowPolicy::DrainKnown,
                    _ => return Err((1, "transaction overflow must be stop or drain_known")),
                };
                Ok(Self::Transaction(TransactionPlan {
                    policy: TransactionPolicy { retry, overflow },
                    key: Vec::new(),
                }))
            }
            "sequence" => {
                let scope = match first {
                    Some("flow") => SequenceScope::Flow,
                    Some("socket") => SequenceScope::Socket,
                    _ => return Err((0, "sequence requires flow or socket scope")),
                };
                if !(3..=Self::MAX_PHASES + 1).contains(&args.len()) {
                    return Err((0, "sequence requires 2..64 phases"));
                }
                let mut phases = Vec::with_capacity(args.len() - 1);
                for (i, arg) in args.iter().enumerate().skip(1) {
                    let name = arg.as_ref();
                    if name.is_empty()
                        || name.contains(':')
                        || name.chars().any(char::is_whitespace)
                    {
                        return Err((
                            i,
                            "sequence requires nonempty phase names without colons or whitespace",
                        ));
                    }
                    if phases.iter().any(|phase| phase == name) {
                        return Err((i, "duplicate sequence phase"));
                    }
                    phases.push(name.to_owned());
                }
                Ok(Self::Sequence { scope, phases })
            }
            _ => Err((0, "unknown completion policy")),
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        let (step, args) = label.split_once(':')?;
        if step == "branch" {
            return super::BranchPlan::from_label(args).map(Self::Branch);
        }
        if step == "transaction" {
            let (policy, key) = args
                .split_once(":+")
                .map_or((args, None), |(p, k)| (p, Some(k)));
            if policy.ends_with(":stop") {
                return None;
            }
            let parts: Vec<_> = policy.split(':').take(3).collect();
            let Self::Transaction(mut plan) = Self::parse(step, &parts).ok()? else {
                return None;
            };
            if let Some(key) = key {
                let fields: Vec<_> = key
                    .split(',')
                    .take(TransactionPlan::MAX_KEY_FIELDS + 1)
                    .collect();
                if !fields.windows(2).all(|pair| pair[0] < pair[1]) {
                    return None;
                }
                plan.set_key(&fields).ok()?;
            }
            return Some(Self::Transaction(plan));
        }
        let args: Vec<_> = args.split(':').take(Self::MAX_PHASES + 2).collect();
        Self::parse(step, &args).ok()
    }
}

impl fmt::Display for Completion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Branch(plan) => fmt::Display::fmt(plan, f),
            Self::Transaction(plan) => {
                f.write_str(match plan.policy.retry {
                    RetryPolicy::Ambiguous => "transaction:ambiguous",
                    RetryPolicy::Coalesce => "transaction:coalesce",
                })?;
                if plan.policy.overflow == OverflowPolicy::DrainKnown {
                    f.write_str(":drain_known")?;
                }
                if !plan.key.is_empty() {
                    write!(f, ":+{}", plan.key.join(","))?;
                }
                Ok(())
            }
            Self::Sequence { scope, phases } => {
                f.write_str(match scope {
                    SequenceScope::Flow => "sequence:flow",
                    SequenceScope::Socket => "sequence:socket",
                })?;
                for name in phases {
                    write!(f, ":{name}")?;
                }
                Ok(())
            }
        }
    }
}
