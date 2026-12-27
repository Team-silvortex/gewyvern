//! Product-side build adapter shared by each host build and the developer preflight.
//! Not part of the runtime or the standalone language compiler.
#[path = "catalog.rs"]
mod catalog;

use gewylang_compiler::{TransitionProfile, compile_transition_program};
use std::{collections::BTreeSet, fs, path::Path};

pub struct Policy {
    pub reader: &'static str,
    pub path: &'static str,
    pub template: &'static str,
    cause: Option<&'static str>,
}

macro_rules! register {
    (readers { $($name:ident $cli:tt;)+ }
     policies { $($reader:ident $rules:ident ($template:expr) [$($cause:ident)?];)* }) => {
        pub static READERS: &[&str] = &[$(stringify!($name)),+];
        pub static POLICIES: &[Policy] = &[$(Policy {
            reader: stringify!($reader),
            path: concat!("src/evidence/", stringify!($reader), "/", stringify!($rules), ".gewy"),
            template: $template,
            cause: register!(@cause $($cause)?),
        }),*];
    };
    (@cause) => { None };
    (@cause $event:ident) => { Some(stringify!($event)) };
}
catalog::readers!(register);

// Check names before opening a file: a_b/c and a/b_c must not silently
// target the same output, even on a case-insensitive filesystem.
fn unique<'a>(kind: &str, names: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for name in names {
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(format!("duplicate evidence {kind} `{name}`"));
        }
    }
    Ok(())
}

pub fn validate() -> Result<(), String> {
    unique("reader", READERS.iter().copied())?;
    unique("template", POLICIES.iter().map(|p| p.template))?;
    Ok(())
}

pub fn select(name: &str) -> Result<&'static Policy, String> {
    validate()?;
    POLICIES
        .iter()
        .find(|p| p.reader == name)
        .ok_or_else(|| format!("unknown evidence reader `{name}`"))
}

impl Policy {
    pub fn compile(&self, root: &Path) -> Result<String, String> {
        let source = fs::read_to_string(root.join(self.path))
            .map_err(|err| format!("{}: {err}", self.path))?;
        let profile = TransitionProfile {
            summary: "summary",
            finish: "finish",
            cause: self.cause,
            max_value: u16::MAX.into(),
        };
        compile_transition_program(&source, self.template, profile)
            .map_err(|err| format!("{}: {err}", self.path))
    }
}

#[cfg(test)]
mod tests {
    use super::{Policy, catalog, unique};

    #[test]
    fn rejects_case_insensitive_reader_collisions() {
        assert!(
            unique("reader", ["dns", "DNS"])
                .unwrap_err()
                .contains("duplicate evidence reader")
        );
    }

    #[test]
    fn rejects_colliding_output_names_for_distinct_readers() {
        catalog::readers! { @rows register;
            one_two("A") => three;
            one("B") => two_three;
        }
        assert_eq!(READERS, ["one_two", "one"]);
        let err = unique("template", POLICIES.iter().map(|p| p.template)).unwrap_err();
        assert!(err.contains("one_two_three"), "{err}");
    }
}
