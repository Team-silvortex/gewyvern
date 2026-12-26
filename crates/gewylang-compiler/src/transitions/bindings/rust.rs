//! Emit only validated names and fixed syntax. No report data enters this path.
use super::{Bindings, Declaration, Transition};

pub(super) fn pascal(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let mut word = part.to_ascii_lowercase();
            word[..1].make_ascii_uppercase();
            word
        })
        .collect()
}

impl Bindings<'_> {
    pub(in crate::transitions) fn emit(&self, rows: &[Transition<'_>]) -> String {
        let mut out = String::new();
        let mut fields = String::new();
        for d in &self.0 {
            if d.kind == "states" {
                out.push_str(&format!("pub(super) type BoundState = {};\n", d.ty));
            }
            if d.kind == "counters" {
                d.counters(&mut out, &d.output_type());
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
        out.push_str(&format!("}}
impl ::core::convert::From<Stage> for u8 {{
    fn from(stage: Stage) -> Self {{ stage as u8 }}
}}
impl Decision {{
    pub(super) fn project(self, state: &mut BoundState) {{
        if let Some(next) = self.next {{ *state = next; }}
    }}
}}
pub(super) type BoundRule = (Stage, ::core::option::Option<::core::ops::RangeInclusive<u64>>, &'static [&'static str], Decision);
pub(super) fn bound_rules() -> [BoundRule; {}] {{
    [\n",rows.len()));
        let output_count: usize = self.0.iter().map(|d| d.keys.len()).sum();
        for row in rows {
            let event = pascal(row.event);
            let bounds = row.value.as_ref().map_or_else(
                || "None".to_owned(),
                |r| format!("Some({}..={})", r.start(), r.end()),
            );
            out.push_str(&format!(
                "        (Stage::{event}, {bounds}, &{:?}, Decision {{ ",
                row.guards
            ));
            for d in &self.0 {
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
        out.push_str("    ]\n}\n");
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

    fn counters(&self, out: &mut String, slot: &str) {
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
        out.push_str(&format!(
            "}}
#[derive(Clone, Copy, Default, PartialEq, Eq, ::serde::Deserialize)]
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
