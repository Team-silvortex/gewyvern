//! Portable completion policies, independent of packet formats and key types.
use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
mod assertions;
pub use assertions::{ChainAssertions, LatencyBudget};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplyAction {
    Complete,
    Consume,
}

impl ReplyAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Consume => "consume",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplyRule {
    pub action: ReplyAction,
    pub timeout_ms: Option<u64>,
}

/// A resolved pair can precede another request carrying the same host marker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FollowRule {
    pub request: String,
    pub reply: String,
    pub next_request: String,
    pub field: String,
    pub timeout_ms: Option<u64>,
    pub max_rounds: Option<u64>,
    pub assertions: Option<alloc::boxed::Box<ChainAssertions>>,
}

impl FollowRule {
    // Leave capacity for the first edge demonstrating a bound violation.
    pub const MAX_ROUNDS: u64 = 64;

    pub fn validate_limits(
        timeout_ms: Option<u64>,
        max_rounds: Option<u64>,
    ) -> Result<(), &'static str> {
        if timeout_ms.is_some_and(|ms| !(1..=i64::MAX as u64).contains(&ms)) {
            return Err("follow timeout_ms must be a positive signed 64-bit duration");
        }
        if max_rounds.is_some_and(|n| !(2..=Self::MAX_ROUNDS).contains(&n)) {
            return Err("follow max_rounds must be in 2..64 including the first request");
        }
        Ok(())
    }
}

/// The key names and reply rules, never observed values, are part of the program identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransactionPlan {
    pub policy: TransactionPolicy,
    key: Vec<String>,
    replies: BTreeMap<(String, String), ReplyRule>,
    follow: Option<FollowRule>,
}

impl TransactionPlan {
    pub const MAX_KEY_FIELDS: usize = 4;
    pub const MAX_REPLY_RULES: usize = 16;

    pub fn replies(&self) -> impl ExactSizeIterator<Item = (&str, &str, ReplyRule)> {
        self.replies
            .iter()
            .map(|((request, reply), rule)| (request.as_str(), reply.as_str(), *rule))
    }

    pub fn validate_timing(&self, timeout_ms: Option<u64>) -> Result<(), &'static str> {
        if self.follow.is_some() && timeout_ms.is_none() {
            return Err("follow requires transaction timing");
        }
        if self
            .replies
            .values()
            .filter_map(|rule| rule.timeout_ms)
            .any(|ms| timeout_ms.is_none_or(|limit| ms > limit))
        {
            return Err("reply timeout_ms requires timing with an equal or larger timeout_ms");
        }
        Ok(())
    }

    pub fn follow(&self) -> Option<&FollowRule> {
        self.follow.as_ref()
    }

    pub fn set_follow(
        &mut self,
        request: &str,
        reply: &str,
        next: &str,
        field: &str,
    ) -> Result<(), &'static str> {
        self.set_follow_with_limits(request, reply, next, field, None, None)
    }

    pub fn set_follow_with_limits(
        &mut self,
        request: &str,
        reply: &str,
        next: &str,
        field: &str,
        timeout_ms: Option<u64>,
        max_rounds: Option<u64>,
    ) -> Result<(), &'static str> {
        FollowRule::validate_limits(timeout_ms, max_rounds)?;
        if self.follow.is_some() {
            return Err("only one follow rule per transaction");
        }
        if !super::valid_component_name(field) {
            return Err("invalid follow marker name");
        }
        if !self.replies().any(|(a, b, _)| (a, b) == (request, reply))
            || !self.replies().any(|(a, _, _)| a == next)
        {
            return Err("follow requires a declared reply pair and successor request");
        }
        self.follow = Some(FollowRule {
            request: request.into(),
            reply: reply.into(),
            next_request: next.into(),
            field: field.into(),
            timeout_ms,
            max_rounds,
            assertions: None,
        });
        Ok(())
    }

    pub fn add_reply(
        &mut self,
        request: &str,
        reply: &str,
        action: &str,
    ) -> Result<(), &'static str> {
        self.add_reply_with_timeout(request, reply, action, None)
    }

    pub fn add_reply_with_timeout(
        &mut self,
        request: &str,
        reply: &str,
        action: &str,
        timeout_ms: Option<u64>,
    ) -> Result<(), &'static str> {
        if self.follow.is_some() {
            return Err("reply rules must precede follow");
        }
        if timeout_ms.is_some_and(|ms| ms == 0 || ms > i64::MAX as u64) {
            return Err("reply timeout_ms must be a positive signed 64-bit duration");
        }
        if self.replies.len() >= Self::MAX_REPLY_RULES {
            return Err("transaction permits at most 16 reply rules");
        }
        if !super::valid_component_name(request) || !super::valid_component_name(reply) {
            return Err("invalid transaction request or reply name");
        }
        let action = match action {
            "complete" => ReplyAction::Complete,
            "consume" => ReplyAction::Consume,
            _ => return Err("reply action must be complete or consume"),
        };
        let key = (request.to_owned(), reply.to_owned());
        if self.replies.contains_key(&key) {
            return Err("duplicate transaction reply pair");
        }
        self.replies.insert(key, ReplyRule { action, timeout_ms });
        Ok(())
    }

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
                    replies: BTreeMap::new(),
                    follow: None,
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
            let mut parts = args.split(':').peekable();
            let Self::Transaction(mut plan) = Self::parse(step, &[parts.next()?]).ok()? else {
                return None;
            };
            if parts.next_if_eq(&"drain_known").is_some() {
                plan.policy.overflow = OverflowPolicy::DrainKnown;
            }
            if let Some(key) = parts.next_if(|s| s.starts_with('+')) {
                let key = key.strip_prefix('+')?;
                let fields: Vec<_> = key
                    .split(',')
                    .take(TransactionPlan::MAX_KEY_FIELDS + 1)
                    .collect();
                if !fields.windows(2).all(|pair| pair[0] < pair[1]) {
                    return None;
                }
                plan.set_key(&fields).ok()?;
            }
            let mut previous = None;
            for part in parts {
                if let Some(assertion) = part.strip_prefix('!') {
                    plan.assertion_label(assertion).ok()?;
                    continue;
                }
                if let Some(rule) = part.strip_prefix('~') {
                    let mut fields = rule.split(',').peekable();
                    let (request, reply, next, field) = (
                        fields.next()?,
                        fields.next()?,
                        fields.next()?,
                        fields.next()?,
                    );
                    let mut limit = |name: &str| -> Option<Option<u64>> {
                        let Some(item) = fields.next_if(|s| s.starts_with(name)) else {
                            return Some(None);
                        };
                        let value = item.strip_prefix(name)?;
                        if value.starts_with('0') || !value.bytes().all(|b| b.is_ascii_digit()) {
                            return None;
                        }
                        Some(Some(value.parse().ok()?))
                    };
                    plan.set_follow_with_limits(
                        request,
                        reply,
                        next,
                        field,
                        limit("timeout_ms=")?,
                        limit("max_rounds=")?,
                    )
                    .ok()?;
                    if fields.next().is_some() {
                        return None;
                    }
                    continue;
                }
                let (request, rest) = part.strip_prefix('>')?.split_once(',')?;
                let (reply, action) = rest.split_once(',')?;
                let pair = (request, reply);
                if previous.is_some_and(|prev| prev >= pair) {
                    return None;
                }
                let (action, timeout) = match action.split_once(',') {
                    Some((action, value)) => {
                        if value.starts_with('0') || !value.bytes().all(|b| b.is_ascii_digit()) {
                            return None;
                        }
                        (action, Some(value.parse().ok()?))
                    }
                    None => (action, None),
                };
                plan.add_reply_with_timeout(request, reply, action, timeout)
                    .ok()?;
                previous = Some(pair);
            }
            let checked = plan.follow().is_some_and(|rule| rule.assertions.is_some());
            let policy = Self::Transaction(plan);
            if checked && alloc::format!("{policy}") != label {
                return None;
            }
            return Some(policy);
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
                for (request, reply, rule) in plan.replies() {
                    write!(f, ":>{request},{reply},{}", rule.action.label())?;
                    if let Some(ms) = rule.timeout_ms {
                        write!(f, ",{ms}")?;
                    }
                }
                if let Some(rule) = plan.follow() {
                    write!(
                        f,
                        ":~{},{},{},{}",
                        rule.request, rule.reply, rule.next_request, rule.field
                    )?;
                    if let Some(ms) = rule.timeout_ms {
                        write!(f, ",timeout_ms={ms}")?;
                    }
                    if let Some(n) = rule.max_rounds {
                        write!(f, ",max_rounds={n}")?;
                    }
                    if let Some(assertions) = &rule.assertions {
                        write!(f, "{assertions}")?;
                    }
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
