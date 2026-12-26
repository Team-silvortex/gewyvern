//! Compile a host's closed vocabulary, not a schema provided by a report.

// One declaration for the public frame, its dispatch id and the exact fields
// it consumes. Decode bounded fields even when the tag arrives last. A field
// left over after binding belongs to a different variant and is never ignored.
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
        #[serde(tag = "type", rename_all = "snake_case", try_from = "crate::export::observations::Object<Fields>")]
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

        impl TryFrom<crate::export::observations::Object<Fields>> for $frame {
            type Error = &'static str;
            fn try_from(input: crate::export::observations::Object<Fields>) -> Result<Self, Self::Error> {
                let mut fields = input.0;
                let frame = match fields.stage {
                    $($stage::$tag => Self::$tag {
                        $($key: $crate::evidence::machine::events!(@take fields.$key $(, $mode)?)),*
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
macro_rules! policy {
    ($load:ident, $template:literal, $cause:ty) => {
        include!(concat!(env!("OUT_DIR"), "/", $template, ".rs"));
        pub(super) type Policy =
            $crate::evidence::machine::Policy<Stage, BoundState, $cause, Fact, Decision>;

        pub(super) fn $load() -> Result<&'static Policy, $crate::evidence::framed::InputError> {
            static POLICY: std::sync::LazyLock<Result<Policy, &'static str>> =
                std::sync::LazyLock::new(|| {
                    let mut policy = Policy::new(Stage::Summary);
                    for rule in bound_rules() {
                        policy.insert(Stage::Finish, rule, |action| action.next.is_some())?;
                    }
                    Ok(policy)
                });
            POLICY
                .as_ref()
                .map_err(|_| $crate::evidence::framed::InputError::InvalidReport)
        }

        #[cfg(test)]
        $crate::evidence::machine::tests::source_policy!($load, $template);
    };
}

pub(in crate::evidence) use {events, policy};
