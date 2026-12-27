//! Emit only validated names and fixed syntax. No report data enters this path.
use super::{Bindings, Declaration, Guard};
use crate::transitions::BoundRow;
mod indexes;

pub(super) fn pascal(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let mut word = part.to_ascii_lowercase();
            word[..1].make_ascii_uppercase();
            word
        })
        .collect()
}

impl Guard<'_> {
    fn predicate(&self) -> String {
        let arg = match self {
            Self::State(v) => format!("State(BoundState::{})", pascal(v)),
            Self::Unless(v) => format!("Unless(BoundState::{})", pascal(v)),
            Self::Cause(v) => format!("Cause(BoundCause::{})", pascal(v)),
            Self::Fact(v) => format!("Fact(Fact::{})", pascal(v)),
            Self::HostFact(ty, v) => {
                let ty = pascal(ty);
                format!("Fact(Fact::{ty}({ty}::{}))", pascal(v))
            }
            Self::Gap => "Gap".into(),
            Self::Orphan => "Orphan".into(),
            Self::Missing => "Missing".into(),
        };
        format!("test(BoundGuard::{arg})")
    }
}

impl Bindings<'_> {
    pub(in crate::transitions) fn emit(&self, rows: &[BoundRow<'_>]) -> String {
        let mut out = String::new();
        self.emit_indexes(&mut out);
        let typed = self.profile.is_some();
        if typed {
            let cause = self.cause().map_or("()", |d| d.ty.as_str());
            let fact = self.kind("facts").map_or("()", |d| d.ty.as_str());
            out.push_str(&format!(
                "pub(super) type BoundCause = {cause};
pub(super) type BoundGuard = ::gewylang_ir::TransitionGuard<BoundState, BoundCause, {fact}>;
"
            ));
        }
        let mut fields = String::new();
        for d in &self.declarations {
            if d.kind == "states" {
                out.push_str(&format!("pub(super) type BoundState = {};\n", d.ty));
            }
            if d.kind == "counters" {
                d.counters(&mut out, &d.output_type(), typed);
            } else if d.mode != "host" {
                d.enumeration(&mut out);
            }
            let mut field = d.output_type();
            if d.optional() {
                field = format!("::core::option::Option<{field}>");
            }
            for key in &d.keys {
                fields.push_str(&format!("    pub r#{key}: {field},\n"));
            }
        }
        out.push_str(
            "#[derive(Clone, Copy, Default, PartialEq, Eq, ::serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Decision {
",
        );
        out.push_str(&fields);
        let (result, projected) = if typed {
            (" -> bool", "        self.next.is_some()\n")
        } else {
            ("", "")
        };
        out.push_str(&format!(
            "}}
impl ::core::convert::From<Stage> for u8 {{
    fn from(stage: Stage) -> Self {{ stage as u8 }}
}}
impl Decision {{
    pub(super) fn project(self, state: &mut BoundState){result} {{
        if let Some(next) = self.next {{ *state = next; }}
{projected}    }}
}}
"
        ));
        if typed {
            out.push_str("pub(super) type BoundInput = ::gewylang_ir::TransitionInput;
#[inline]
pub(super) fn bound_select(event: Stage, input: BoundInput, test: impl ::core::ops::FnMut(BoundGuard) -> bool) -> ::core::option::Option<Decision> {
");
            out.push_str(if rows.iter().any(|(_, g)| !g.is_empty()) {
                "    let mut test = test;\n"
            } else {
                "    let _ = test;\n"
            });
            out.push_str("    match (event, input) {\n");
        } else {
            out.push_str(&format!("pub(super) type BoundRule = (Stage, ::core::option::Option<::core::ops::RangeInclusive<u64>>, &'static [&'static str], Decision);\npub(super) fn bound_rules() -> [BoundRule; {}] {{\n    [\n", rows.len()));
        }
        let output_count: usize = self.declarations.iter().map(|d| d.keys.len()).sum();
        for (row, guards) in rows {
            let event = pascal(row.event);
            if typed {
                let pattern = match &row.value {
                    None if row.is_command() => "Command".to_owned(),
                    None => "Observation(_)".to_owned(),
                    Some(r) if r.start() == r.end() => format!("Observation(Some({}))", r.start()),
                    Some(r) => format!("Observation(Some({}..={}))", r.start(), r.end()),
                };
                out.push_str(&format!("        (Stage::{event}, BoundInput::{pattern})"));
                for (i, guard) in guards.iter().enumerate() {
                    out.push_str(if i == 0 { " if " } else { " && " });
                    out.push_str(&guard.predicate());
                }
                out.push_str(" => Some(Decision { ");
            } else {
                let bounds = row.value.as_ref().map_or_else(
                    || "None".to_owned(),
                    |r| format!("Some({}..={})", r.start(), r.end()),
                );
                out.push_str(&format!(
                    "        (Stage::{event}, {bounds}, &{:?}, Decision {{ ",
                    row.guards
                ));
            }
            for d in &self.declarations {
                for key in &d.keys {
                    if let Some(value) = row.outputs.get(key) {
                        let mut variant = format!("{}::{}", d.output_type(), pascal(value));
                        if d.optional() {
                            variant = format!("Some({variant})");
                        }
                        out.push_str(&format!("r#{key}: {variant}, "));
                    }
                }
            }
            if row.outputs.len() < output_count {
                out.push_str("..Decision::default()");
            }
            out.push_str(" }),\n");
        }
        out.push_str(if typed {
            "        _ => None,\n    }\n}\n"
        } else {
            "    ]\n}\n"
        });
        out
    }
}

impl Declaration<'_> {
    fn optional(&self) -> bool {
        self.kind == "states" || self.kind == "effect" && self.mode.is_empty()
    }

    fn output_type(&self) -> String {
        if self.kind == "counters" {
            pascal(self.keys[0])
        } else {
            self.ty.clone()
        }
    }

    fn enumeration(&self, out: &mut String) {
        let ty = &self.ty;
        out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq, ::serde::Deserialize)]\n");
        if self.kind == "events" {
            out.push_str("#[repr(u8)]\n#[serde(field_identifier)]\n");
        } else if self.mode == "tag" {
            out.push_str("#[serde(field_identifier)]\n");
        } else if self.kind != "facts" {
            out.push_str("#[derive(::serde::Serialize)]\n");
        }
        if self.mode == "default" {
            out.push_str("#[derive(Default)]\n");
        }
        out.push_str(&format!("pub enum {ty} {{\n"));
        for (i, &(name, storage)) in self.members.iter().enumerate() {
            if storage == "host" {
                let variant = pascal(name);
                out.push_str(&format!("    #[serde(untagged)] {variant}({variant}),\n"));
                continue;
            }
            if self.mode == "default" && i == 0 {
                out.push_str("    #[default]\n");
            }
            out.push_str(&format!(
                "    #[serde(rename = {name:?})] {},\n",
                pascal(name)
            ));
        }
        out.push_str("}\n");
    }

    fn counters(&self, out: &mut String, slot: &str, typed: bool) {
        let bank = &self.ty;
        let mut variants = String::new();
        let mut arms = String::new();
        out.push_str(&format!(
            "#[derive(Debug, Default, ::serde::Serialize)]\npub struct {bank} {{\n"
        ));
        for &(name, storage) in &self.members {
            let variant = pascal(name);
            let ty = match storage {
                "bytes" => "u64",
                "host" => &variant,
                _ => "usize",
            };
            out.push_str(&format!("    pub r#{name}: {ty},\n"));
            if storage.is_empty() {
                variants.push_str(&format!("    #[serde(rename = {name:?})] {variant},\n"));
                arms.push_str(&format!(
                    "            Self::{variant} => bank.r#{name} += 1,\n"
                ));
            }
        }
        out.push_str("}\n");
        if typed {
            out.push_str(&format!("impl {bank} {{\n    #[inline]\n    pub(super) fn apply(&mut self, action: Decision) -> Decision {{\n"));
            for key in &self.keys {
                out.push_str(&format!("        action.r#{key}.increment(self);\n"));
            }
            out.push_str("        action\n    }\n}\n");
        }
        out.push_str(&format!(
            "#[derive(Clone, Copy, Default, PartialEq, Eq, ::serde::Deserialize)]
pub(super) enum {slot} {{
    #[default] #[serde(skip)] __Unset,
{variants}}}
impl {slot} {{
    #[inline]
    pub(super) fn increment(self, bank: &mut {bank}) {{
        match self {{
            Self::__Unset => {{}},
{arms}        }}
    }}
}}
"
        ));
    }
}
