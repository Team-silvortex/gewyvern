//! Compile a host's closed vocabulary, not a schema provided by a report.

// One declaration for the public frame, its dispatch id and the exact fields
// it consumes. Decode bounded fields even when the tag arrives last. A field
// left over after binding belongs to a different variant and is never ignored.
#[macro_export]
macro_rules! events {
    (
        $(#[$attr:meta])*
        pub enum $frame:ident => $stage:ident {
            $($tag:ident { $($(#[$meta:meta])* $key:ident : $ty:ty $(= $mode:ident)?),* $(,)? }),+ $(,)?
        }
        internal { $($internal:ident),* $(,)? }
        fields { $($field:ident : $input:ty => $decoder:literal),+ $(,)? }
    ) => {
        $(#[$attr])*
        #[derive(Debug, serde::Serialize, serde::Deserialize)]
        #[serde(tag = "type", rename_all = "snake_case", try_from = "gewyvern_evidence::observations::Object<Fields>")]
        pub enum $frame {
            $($tag { $($(#[$meta])* $key: $ty),* }),+
        }

        impl $frame {
            pub(super) fn stage(&self) -> $stage {
                match self { $(Self::$tag { .. } => $stage::$tag,)+ }
            }
        }

        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            #[serde(rename = "type")]
            stage: $stage,
            $(#[serde(default, deserialize_with = $decoder)]
            $field: Option<$input>,)+
        }

        impl TryFrom<$crate::observations::Object<Fields>> for $frame {
            type Error = &'static str;
            fn try_from(input: $crate::observations::Object<Fields>) -> Result<Self, Self::Error> {
                let mut fields = input.0;
                let frame = match fields.stage {
                    $($stage::$tag => Self::$tag {
                        $($key: $crate::events!(@take fields.$key $(, $mode)?)),*
                    },)+
                    $($stage::$internal => return Err("internal event"),)*
                };
                if $(fields.$field.is_some())||+ {
                    return Err("unexpected event field");
                }
                Ok(frame)
            }
        }
    };
    (@take $field:expr) => { $field.take().ok_or("missing event field")? };
    (@take $field:expr, optional) => { $field.take() };
    (@take $field:expr, non_null) => { $field.take().flatten().ok_or("expected non-null event field")? };
}

// The declarations supply the strict Decision record and typed dispatch keys.
#[macro_export]
macro_rules! policy {
    (wire; $($routes:tt)*) => {
        $crate::policy!($($routes)*);

        impl Policy {
            #[inline]
            pub(super) fn command(&self, stage: Stage) -> Decision {
                self.lookup(stage, BoundInput::Command, |_| false)
                    .unwrap_or_default()
            }

            #[inline]
            fn numeric(&self, stage: Stage, code: u16) -> Option<Decision> {
                self.lookup(stage, BoundInput::Observation(Some(code.into())), |_| false)
            }

            #[inline]
            pub(super) fn raw(&self, stage: Stage, code: Option<u16>) -> Decision {
                code.and_then(|v| self.numeric(stage, v)).unwrap_or_default()
            }
        }
    };
    (fn $($routes:tt)*) => {
        include!(concat!(env!("OUT_DIR"), "/", env!("EVIDENCE_TEMPLATE"), ".rs"));

        #[cfg(test)]
        super::oracle::source_policy!();

        pub(super) fn compiled() -> &'static Policy {
            &Policy {
                #[cfg(test)]
                reference: None,
            }
        }

        pub(super) struct Policy {
            #[cfg(test)]
            reference: Option<gewylang_ir::TransitionTable<BoundGuard, Decision>>,
        }

        impl Policy {
            #[inline]
            fn lookup(
                &self,
                event: Stage,
                input: BoundInput,
                test: impl FnMut(BoundGuard) -> bool,
            ) -> Option<Decision> {
                #[cfg(test)]
                if let Some(table) = &self.reference {
                    return match input {
                        BoundInput::Command => table.command(event.into()),
                        BoundInput::Observation(value) => {
                            table.select(event.into(), value, test).copied()
                        }
                    };
                }
                bound_select(event, input, test)
            }

            $crate::policy!(@bind
                fn summary(&self, state: BoundState, value: Option<u64>)
                    => (Stage::Summary, value, Some(state)) { _ => false }
                fn $($routes)*
            );
        }
    };
    // Bind each observation once. Only guards reached in rule order read
    // host facts. A fallback is for a miss, not a matched default decision.
    (@bind $(
        fn $method:ident(&$this:ident $(, $arg:ident: $ty:ty)* $(,)?)
            => ($stage:expr, $value:expr, $state:expr $(, $cause:expr, $gap:expr)?)
            $(or $fallback:ident)? { $($key:pat => $read:expr),+ $(,)? }
    )+) => {$(
        #[inline]
        pub(super) fn $method(&$this, $($arg: $ty),*) -> Decision {
            let (value, state) = ($value, $state);
            let (cause, gap) = $crate::policy!(@context $($cause, $gap)?);
            let select = |stage| $this.lookup(stage, BoundInput::Observation(value), |g| {
                g.matches(value, state, cause, gap, |fact| match fact { $($key => $read,)+ })
            });
            select($stage)$(.or_else(|| select(Stage::$fallback)))?.unwrap_or_default()
        }
    )+};
    (@context) => { (BoundCause::default(), false) };
    (@context $cause:expr, $gap:expr) => { ($cause, $gap) };
}
