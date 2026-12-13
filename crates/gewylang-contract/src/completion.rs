//! Portable completion policies, independent of packet formats and key types.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetryPolicy {
    Coalesce,
    Ambiguous,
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
    Transaction(RetryPolicy),
    Branch(super::BranchPlan),
}

impl Completion {
    pub const MAX_PHASES: usize = 64;

    /// The error index is relative to the arguments, not the step name.
    pub fn parse(step: &str, args: &[impl AsRef<str>]) -> Result<Self, (usize, &'static str)> {
        let first = args.first().map(AsRef::as_ref);
        match step {
            "transaction" => match (first, args.len()) {
                (Some("coalesce"), 1) => Ok(Self::Transaction(RetryPolicy::Coalesce)),
                (Some("ambiguous"), 1) => Ok(Self::Transaction(RetryPolicy::Ambiguous)),
                _ => Err((
                    0,
                    "transaction requires exactly one retry policy: coalesce or ambiguous",
                )),
            },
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
        let args: Vec<_> = args.split(':').take(Self::MAX_PHASES + 2).collect();
        Self::parse(step, &args).ok()
    }
}

impl std::fmt::Display for Completion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Branch(plan) => std::fmt::Display::fmt(plan, f),
            Self::Transaction(RetryPolicy::Ambiguous) => f.write_str("transaction:ambiguous"),
            Self::Transaction(RetryPolicy::Coalesce) => f.write_str("transaction:coalesce"),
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
