use super::super::index::{Index, Mode};
use super::{Bindings, Declaration, pascal};

fn tuple(parts: impl Iterator<Item = String>) -> String {
    format!("({},)", parts.collect::<Vec<_>>().join(", "))
}

impl Index<'_> {
    fn layout(&self) -> (String, String, String) {
        let args = self
            .inputs
            .iter()
            .map(|(k, t)| format!("r#{k}: {t}"))
            .collect::<Vec<_>>()
            .join(", ");
        let Some(scope) = &self.scope else {
            return (
                args,
                tuple(self.inputs.iter().map(|(_, t)| t.clone())),
                tuple(self.inputs.iter().map(|(k, _)| format!("r#{k}"))),
            );
        };
        let ty = tuple(self.columns.iter().map(|(t, optional)| {
            if *optional {
                format!("::core::option::Option<{t}>")
            } else {
                t.clone()
            }
        }));
        let mut projection = String::from("match __scope {\n");
        for (variant, row) in &self.arms {
            let values = tuple(
                row.iter()
                    .zip(&self.columns)
                    .map(|(&k, (_, optional))| match k {
                        "none" => "None".into(),
                        _ if *optional => format!("Some(r#{k})"),
                        _ => format!("r#{k}"),
                    }),
            );
            projection.push_str(&format!(
                "            {scope}::{} => {values},\n",
                pascal(variant)
            ));
        }
        projection.push_str("        }");
        (format!("__scope: {scope}, {args}"), ty, projection)
    }
}

impl Bindings<'_> {
    pub(super) fn emit_indexes(&self, out: &mut String) {
        if self.indexes.is_empty() {
            return;
        }
        out.push_str(
            "extern crate alloc as __index_alloc;\nuse __index_alloc::collections as __keys;\n",
        );
        let mut fields = String::new();
        let mut methods = String::new();
        for index in &self.indexes {
            let name = index.name;
            let ty = pascal(name);
            let (args, key_type, key) = if index.mode == Mode::Unique {
                (String::new(), index.inputs[0].1.clone(), String::new())
            } else {
                index.layout()
            };
            out.push_str(&format!("type {ty} = {key_type};\n"));
            let field = match index.mode {
                Mode::Unique => {
                    methods.push_str(&format!(
"    #[inline]
    pub(super) fn bind_{name}<__Row>(&mut self, key: &{ty}, rows: &mut __index_alloc::vec::Vec<__Row>, row: __Row) -> usize {{
        let index = rows.len();
        rows.push(row);
        self.r#{name}.entry(::core::clone::Clone::clone(key)).and_modify(|v| *v = None).or_insert(Some(index));
        index
    }}
    #[inline]
    pub(super) fn lookup_{name}(&self, key: &{ty}) -> ::core::option::Option<::core::option::Option<usize>> {{
        self.r#{name}.get(key).copied()
    }}
"));
                    format!("BTreeMap<{ty}, ::core::option::Option<usize>>")
                }
                Mode::Claim => {
                    methods.push_str(&format!(
                        "    #[inline]
    pub(super) fn claim_{name}(&mut self, {args}) -> bool {{
        self.r#{name}.insert({key})
    }}
"
                    ));
                    format!("BTreeSet<{ty}>")
                }
                Mode::Slot | Mode::Resettable => {
                    methods.push_str(&format!(
                        "    #[inline]
    pub(super) fn slot_{name}(&mut self, {args}) -> BoundSlot<'_, {ty}> {{
        BoundSlot(self.r#{name}.entry({key}))
    }}
"
                    ));
                    if index.mode == Mode::Resettable {
                        methods.push_str(&format!(
                            "    #[inline]
    pub(super) fn drain_{name}(&mut self) -> impl ::core::iter::Iterator<Item = usize> + use<> {{
        ::core::mem::take(&mut self.r#{name}).into_values()
    }}
"
                        ));
                    }
                    format!("BTreeMap<{ty}, usize>")
                }
            };
            fields.push_str(&format!("    r#{name}: __keys::{field},\n"));
        }
        out.push_str(&format!("#[derive(Default)]\npub(super) struct BoundIndexes {{\n{fields}}}\nimpl BoundIndexes {{\n"));
        out.push_str(&methods);
        out.push_str("}\n");
        if self.indexes.iter().any(Index::slot)
            && let Some(binding) = self.kind("binding")
        {
            binding.slot(out);
        }
    }
}

impl Declaration<'_> {
    fn slot(&self, out: &mut String) {
        let (arg, check) = if self.accepts("taint") {
            (
                ", taint: impl ::core::ops::FnOnce(&mut T)",
                "
        if decision.bind == Binding::Taint {
            taint(rows.get_mut(self.index()?)?);
        } else if decision.bind != Binding::Replace { return None; }",
            )
        } else {
            (
                "",
                "
        if decision.bind != Binding::Replace { return None; }",
            )
        };
        out.push_str(&format!(
"pub(super) struct BoundSlot<'a, K>(__keys::btree_map::Entry<'a, K, usize>);
impl<K: ::core::cmp::Ord> BoundSlot<'_, K> {{
    #[inline]
    pub(super) fn index(&self) -> ::core::option::Option<usize> {{
        match &self.0 {{
            __keys::btree_map::Entry::Occupied(e) => Some(*e.get()),
            __keys::btree_map::Entry::Vacant(_) => None,
        }}
    }}
    #[inline]
    pub(super) fn begin<T>(self, decision: Decision, rows: &mut __index_alloc::vec::Vec<T>, make: impl ::core::ops::FnOnce() -> T{arg}) -> ::core::option::Option<usize> {{{check}
        let index = rows.len();
        rows.push(make());
        self.0.insert_entry(index);
        Some(index)
    }}
"));
        if self.accepts("release") {
            out.push_str(
                "    #[inline]
    pub(super) fn resolve(self, index: usize, decision: Decision) -> bool {
        match self.0 {
            __keys::btree_map::Entry::Occupied(e) if *e.get() == index => {
                match decision.bind {
                    Binding::Keep => true,
                    Binding::Release => { e.remove(); true }
                    _ => false,
                }
            }
            _ => false,
        }
    }
",
            );
        }
        out.push_str("}\n");
    }
}
