//! One explicit application call for a live, owner-bound product session.
//! Planning is not authorization to use an authority or replay an effect.
use crate::call_evaluation::{CallEvaluationLimits, evaluate_call_arguments_in_scope};
use crate::ir::Computation;
use crate::pure_evaluation::{PureEvaluationEnvironment, PureEvaluationLimits};
use crate::source_call::{SourceCallError, SourceCallHost, SourceCallLimits, lower_source_call};
use crate::{SESSION_CALLS, SessionOperation};
use leselang_runtime_core::{
    Fuel, NamedParameter, OperationCatalog, OperationCatalogLimits, OperationSchema,
    ScalarArgumentDomain, ScalarType, ScalarTypeSet, ScalarValue, ScopeFrame,
};
use leselang_syntax::{Expression, parse};

pub const SOURCE_LIMIT: usize = 1024;
pub const VERSION: u32 = 1;
pub(crate) const READ: &str = "session.plan_read";
pub(crate) const REQUEST: &str = "session.plan_request";

pub(crate) enum Input {
    Row,
    Command,
}
type Parameter = NamedParameter<&'static str, Input>;
pub(crate) const NONE: &[Parameter] = &[];
pub(crate) const ROW: &[Parameter] = &[Parameter::required("row", Input::Row)];
pub(crate) const COMMAND: &[Parameter] = &[Parameter::required("command_id", Input::Command)];
pub(crate) type Schema =
    OperationSchema<'static, &'static str, &'static str, Input, SessionOperation, &'static str>;

macro_rules! operations {
    ($($variant:ident => ($id:literal, $name:literal, $input:ident, $grant:ident)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum SessionOperation { $($variant),+ }

        impl SessionOperation {
            pub fn id(self) -> &'static str { match self { $(Self::$variant => $id),+ } }
        }

        static SESSION_CALLS: &[session_call::Schema] = &[
            $(leselang_runtime_core::OperationSchema {
                key: $name,
                parameters: session_call::$input,
                result: SessionOperation::$variant,
                required_capability: session_call::$grant,
            }),+
        ];
    }
}
pub(crate) use operations;

impl ScalarArgumentDomain for Input {
    fn scalar_types(&self) -> ScalarTypeSet {
        ScalarTypeSet::only(ScalarType::String)
    }

    fn accepts_literal(&self, value: &ScalarValue) -> bool {
        let ScalarValue::String(value) = value else {
            return false;
        };
        match self {
            Self::Row => {
                value.len() == 33
                    && value.starts_with('r')
                    && value[1..]
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            }
            Self::Command => {
                (1..=128).contains(&value.len())
                    && value.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':')
                    })
            }
        }
    }
}

pub struct Signature {
    pub operation: SessionOperation,
    pub name: &'static str,
    pub parameter: Option<&'static str>,
    pub requires_human_confirmation: bool,
}

pub fn signatures() -> impl ExactSizeIterator<Item = Signature> {
    SESSION_CALLS.iter().map(|schema| Signature {
        operation: schema.result,
        name: schema.key,
        parameter: schema.parameters.first().map(|p| p.name),
        requires_human_confirmation: schema.required_capability == REQUEST,
    })
}

#[derive(Debug, Eq, PartialEq)]
pub struct Plan {
    pub operation: SessionOperation,
    pub value: String,
}

// The one-shot profile has neither variables nor access to preceding results.
struct NoBindings;
impl PureEvaluationEnvironment<(), ()> for NoBindings {
    type Result = ();
    type Error = ();
    fn field(&self, _: &(), _: &()) -> Result<ScalarValue, ()> {
        Err(())
    }
    fn member(&self, _: &(), _: &str, _: &()) -> Result<(), ()> {
        Err(())
    }
}

/// Bind the original named call against the product catalog. Even a correct
/// call can only propose a visit; no identity, permit or connection is minted.
pub fn plan(source: &str) -> Result<Plan, &'static str> {
    if source.len() > SOURCE_LIMIT {
        return Err("invalid_argument");
    }
    let tree = parse(source);
    if !tree.diagnostics.is_empty() {
        return Err("compile_error");
    }
    let main = tree.function.ok_or("compile_error")?;
    if main.name != "main" || !main.parameters.is_empty() || !tree.helpers.is_empty() {
        return Err("denied");
    }
    let catalog = OperationCatalog::new(
        VERSION,
        SESSION_CALLS,
        OperationCatalogLimits {
            max_operations: SESSION_CALLS.len(),
            max_parameters_per_operation: 1,
        },
    )
    .map_err(|_| "execution_error")?;
    let host = SourceCallHost {
        catalog: &catalog,
        version: VERSION,
        granted: &[READ, REQUEST],
    };
    let call = lower_source_call(
        &main.body,
        &host,
        SourceCallLimits {
            max_source_nodes: 2,
            max_source_depth: 1,
            max_lowered_nodes: 2,
            max_lowered_depth: 1,
            max_arguments: 1,
        },
        |arg| {
            let Expression::String { value, .. } = &arg.value else {
                return Err(());
            };
            let literal = Computation::<(), (), (), ()>::Literal {
                value: ScalarValue::String(value.clone()),
            };
            Ok((literal, Some(ScalarType::String)))
        },
    )
    .map_err(|error| match error {
        SourceCallError::Catalog(_) | SourceCallError::NotCall => "denied",
        _ => "invalid_argument",
    })?;
    let schema = call.schema();
    let arguments = call.into_arguments();
    let mut vars = Vec::new();
    let prepared = evaluate_call_arguments_in_scope(
        &arguments,
        schema,
        &mut ScopeFrame::new(&mut vars),
        &NoBindings,
        &mut Fuel::new(8),
        CallEvaluationLimits {
            pure: PureEvaluationLimits {
                max_nodes: 2,
                max_depth: 1,
                max_bindings: 0,
            },
            max_arguments: 1,
        },
    )
    .map_err(|_| "execution_error")?;
    let (schema, mut args) = prepared.into_parts();
    let value = match args.pop().map(|arg| arg.value) {
        Some(ScalarValue::String(value)) => value,
        None if schema.parameters.is_empty() => String::new(),
        _ => return Err("invalid_argument"),
    };
    Ok(Plan {
        operation: schema.result,
        value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: &str = "r0123456789abcdef0123456789abcdef";

    #[test]
    fn session_call_catalog_binds_each_named_literal_once() {
        let mut names = std::collections::BTreeSet::new();
        let mut ids = std::collections::BTreeSet::new();
        for signature in signatures() {
            assert!(names.insert(signature.name));
            assert!(ids.insert(signature.operation.id()));
            let (args, value) = match signature.parameter {
                Some("row") => (format!(r#"row: "{ROW}""#), ROW),
                Some("command_id") => (r#"command_id: "sample-3""#.into(), "sample-3"),
                None => (String::new(), ""),
                other => panic!("unknown product argument {other:?}"),
            };
            let program = format!("fn main() = {}({args})", signature.name);
            assert_eq!(
                plan(&program),
                Ok(Plan {
                    operation: signature.operation,
                    value: value.into()
                }),
                "{program}"
            );
            assert_eq!(
                signature.requires_human_confirmation,
                signature.name.contains(".request_")
            );
        }
        assert_eq!(ids.len(), 17);
    }

    #[test]
    fn session_call_denies_ambient_authority_and_compositions() {
        for source in [
            "fn main() = hub.close()",
            "fn main() = runtime.list()",
            "fn main() = authority.health(extra: false)",
            "fn main() = orchestra.history()",
            "fn main() = orchestra.history(row: 1)",
            r#"fn main() = orchestra.history(row: "raw-id")"#,
            r#"fn main() = orchestra.history(row: "rAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")"#,
            r#"fn main() = orchestra.history(row: "r00000000000000000000000000000000", row: "r00000000000000000000000000000000")"#,
            r#"fn main() = runtime.unregistration_receipt(command_id: "../sample")"#,
            r#"fn main() = runtime.unregistration_receipt(command_id: "")"#,
            "fn main() = orchestra.request_retry(confirmed: true)",
            r#"fn main() = lifecycle.request_provision(host: "example")"#,
            r#"fn main() = lifecycle.request_retire_daemon(confirmed: true)"#,
            r#"fn main() = runtime.request_register(endpoint: "raw")"#,
            r#"fn main() = runtime.request_registration_update(row: "direct")"#,
            r#"fn main() = runtime.request_unregister(row: "runtime-1")"#,
            r#"fn main() = runtime.request_unregister(row: "r00000000000000000000000000000000", confirmed: true)"#,
            r#"fn main() = orchestra.request_session(row: "r00000000000000000000000000000000", pipeline_kind: "other")"#,
            "fn main() = orchestra.request_run(plan: authority.health())",
            "fn main() = orchestra.history(row: authority.health())",
            "fn main() = if(condition: true, then: authority.health(), else: orchestra.request_delete())",
            "fn unused() = orchestra.request_delete()\nfn main() = authority.health()",
            "fn helper() = authority.health()",
            "fn main(arg) = authority.health()",
        ] {
            assert!(plan(source).is_err(), "unexpected plan: {source}");
        }
        assert_eq!(plan(&"x".repeat(SOURCE_LIMIT + 1)), Err("invalid_argument"));
    }
}
