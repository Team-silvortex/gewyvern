//! Resolve named phases from typed predicates, without parsing display strings.
//! This is a borrowed view of an existing program, not a new wire format.
use alloc::string::String;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationRole {
    Send,
    Receive,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ObservationRule<'a> {
    pub module: Option<&'a str>,
    pub phase: Option<&'a str>,
    /// None for unrelated signals: they still participate in name collisions.
    pub role: Option<ObservationRole>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationPhases<'a> {
    Send(&'a str),
    Receive(&'a str),
    Exchange { send: &'a str, receive: &'a str },
}

/// Resolve each declared phase to exactly one emitting rule in the same
/// module. Host predicates stay opaque; the caller can check their types.
pub fn validate_sequence<'a, R>(
    phases: &[String],
    rules: impl Iterator<Item = (Option<&'a str>, Option<&'a str>, R)> + Clone,
    mut check: impl FnMut(usize, R) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    if !(2..=gewylang_contract::Completion::MAX_PHASES).contains(&phases.len()) {
        return Err("sequence requires 2..64 phases");
    }
    let mut module = None;
    for (index, phase) in phases.iter().enumerate() {
        if phases[..index].contains(phase) {
            return Err("duplicate sequence phase");
        }
        let mut matches = rules
            .clone()
            .filter(|(_, name, _)| *name == Some(phase.as_str()));
        let (scope, _, rule) = matches
            .next()
            .ok_or("sequence phase has no emitting program rule")?;
        let name = scope
            .filter(|s| !s.is_empty())
            .ok_or("sequence phase requires a named module")?;
        if matches.next().is_some() || module.replace(name).is_some_and(|prev| prev != name) {
            return Err("sequence requires unique phases in one module");
        }
        check(index, rule)?;
    }
    Ok(())
}

/// Supply every emitting rule in one program. Stages carry only phase names,
/// so even another module must not reuse one of the selected names.
pub fn observation_phases<'a>(
    rules: impl Iterator<Item = ObservationRule<'a>> + Clone,
) -> Option<ObservationPhases<'a>> {
    let mut send = None;
    let mut receive = None;
    for rule in rules.clone() {
        let slot = match rule.role {
            Some(ObservationRole::Send) => &mut send,
            Some(ObservationRole::Receive) => &mut receive,
            None => continue,
        };
        let module = rule.module.filter(|s| !s.is_empty())?;
        let phase = rule.phase.filter(|s| !s.is_empty())?;
        if slot.replace((module, phase)).is_some() {
            return None;
        }
    }
    let unique = |phase| {
        rules
            .clone()
            .filter(|r| r.phase == Some(phase))
            .take(2)
            .count()
            == 1
    };
    match (send, receive) {
        (Some((_, name)), None) if unique(name) => Some(ObservationPhases::Send(name)),
        (None, Some((_, name))) if unique(name) => Some(ObservationPhases::Receive(name)),
        (Some((a, send)), Some((b, receive))) if a == b && unique(send) && unique(receive) => {
            Some(ObservationPhases::Exchange { send, receive })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_roles_independently_of_names_and_declaration_order() {
        let send = ObservationRule {
            module: Some("m"),
            phase: Some("alpha"),
            role: Some(ObservationRole::Send),
        };
        let receive = ObservationRule {
            phase: Some("beta"),
            role: Some(ObservationRole::Receive),
            ..send
        };
        assert_eq!(
            observation_phases([receive, send].into_iter()),
            Some(ObservationPhases::Exchange {
                send: "alpha",
                receive: "beta"
            })
        );
        assert_eq!(
            observation_phases([receive].into_iter()),
            Some(ObservationPhases::Receive("beta"))
        );
        assert_eq!(
            observation_phases([send].into_iter()),
            Some(ObservationPhases::Send("alpha"))
        );
        for conflict in [
            send,
            ObservationRule {
                phase: Some("alpha"),
                ..receive
            },
            ObservationRule {
                module: Some("other"),
                ..receive
            },
            ObservationRule {
                phase: None,
                ..receive
            },
            ObservationRule {
                module: None,
                ..receive
            },
            ObservationRule { role: None, ..send },
        ] {
            assert_eq!(observation_phases([send, conflict].into_iter()), None);
        }
    }
}
