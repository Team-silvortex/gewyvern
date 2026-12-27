//! Immutable, single-card scalar bindings for the standalone VM.
use leselang_vm::{
    embedding::{
        Host, HostBuilder, HostFailure, ScalarType as Type, ScalarValue as Scalar, parameter,
    },
    native::{
        core::StringListValue,
        syntax::{Expression, parse},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::Cell;

pub(crate) const READ: &str = "gui.read";
const LIST: &str = "gui.list";
const FIND: &str = "gui.find";
pub(crate) const OBSERVE: &str = "gui.observe";
const CONTROLS: [&str; 5] = [
    "topology_phase",
    "snapshot_revision",
    "runtime_count",
    "visible_runtime_count",
    "refresh",
];
// Match RemoteTopologyClient.MaxRuntimes and HubWindow.MaxVisibleRuntimesPerDaemon.
const MAX_RUNTIMES: u32 = 4096;
const MAX_VISIBLE: u32 = 6;

fn field(control: &str) -> &'static str {
    if control == "refresh" {
        "enabled"
    } else {
        "value"
    }
}

pub fn catalog() -> Option<Value> {
    let catalog = host(None)?.catalog_description("leserpent.hub");
    let description: Value = serde_json::from_str(&catalog.to_json().ok()?).ok()?;
    let fields: serde_json::Map<_, _> = CONTROLS
        .into_iter()
        .map(|id| (id.to_string(), json!(field(id))))
        .collect();
    Some(json!({"schema_version":1, "controls": CONTROLS, "fields": fields, "catalog":description}))
}

fn refused() -> HostFailure {
    HostFailure::Failed("unavailable Hub field".into())
}

fn host(view: Option<&Request>) -> Option<Host<'_>> {
    let mut builder = HostBuilder::new();
    builder
        .register(LIST, vec![], Type::StringList, READ, |_, fuel| {
            fuel.charge(CONTROLS.len() as u64).map_err(|_| refused())?;
            Ok(Scalar::StringList(StringListValue(
                CONTROLS.iter().map(|s| s.to_string()).collect(),
            )))
        })
        .ok()?;
    scalar_controls(builder, CONTROLS, move |id| {
        let view = view?;
        let value = match id {
            "topology_phase" => Some(view.phase.clone()),
            "snapshot_revision" => view.snapshot_revision.map(|n| n.to_string()),
            "runtime_count" => view.runtime_count.map(|n| n.to_string()),
            "visible_runtime_count" => Some(view.visible_runtime_count.to_string()),
            "refresh" => Some(view.refresh_enabled.to_string()),
            _ => return None,
        };
        Some(value.unwrap_or_else(|| "unknown".into()))
    })
}

pub(crate) fn scalar_controls<'a, const N: usize>(
    mut builder: HostBuilder<'a>,
    controls: [&'static str; N],
    read: impl Fn(&str) -> Option<String> + 'a,
) -> Option<Host<'a>> {
    // Slots are local to one check. Never accept an index not resolved by that check.
    let resolved = std::rc::Rc::new(Cell::new([false; N]));
    let found = resolved.clone();
    builder
        .register(
            FIND,
            vec![parameter("name", Type::String)],
            Type::Integer,
            READ,
            move |args, fuel| {
                fuel.charge(1).map_err(|_| refused())?;
                let Some(Scalar::String(name)) = args.get("name") else {
                    return Err(refused());
                };
                let slot = controls
                    .iter()
                    .position(|id| *id == name)
                    .ok_or_else(refused)?;
                let mut slots = found.get();
                slots[slot] = true;
                found.set(slots);
                Ok(Scalar::Integer(slot as u64))
            },
        )
        .ok()?;
    builder
        .register(
            OBSERVE,
            vec![
                parameter("target", Type::Integer),
                parameter("field", Type::String),
            ],
            Type::String,
            READ,
            move |args, fuel| {
                fuel.charge(1).map_err(|_| refused())?;
                let (Some(Scalar::Integer(slot)), Some(Scalar::String(key))) =
                    (args.get("target"), args.get("field"))
                else {
                    return Err(refused());
                };
                let slot = usize::try_from(*slot).map_err(|_| refused())?;
                let id = *controls.get(slot).ok_or_else(refused)?;
                if !resolved.get()[slot] || key != field(id) {
                    return Err(refused());
                }
                read(id).map(Scalar::String).ok_or_else(refused)
            },
        )
        .ok()?;
    Some(builder.build())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    schema_version: u8,
    source: String,
    phase: String,
    snapshot_revision: Option<u64>,
    runtime_count: Option<u32>,
    visible_runtime_count: u32,
    refresh_enabled: bool,
}

impl Request {
    fn valid(&self) -> bool {
        let snapshot = self.snapshot_revision.is_some();
        self.schema_version == 1
            && self.source.len() <= 16 * 1024
            && !self.source.contains('\0')
            && snapshot == self.runtime_count.is_some()
            && self.runtime_count.unwrap_or(0) <= MAX_RUNTIMES
            && self.visible_runtime_count <= MAX_VISIBLE
            && self.visible_runtime_count <= self.runtime_count.unwrap_or(0)
            && match self.phase.as_str() {
                "live" | "retained" | "cached" => snapshot,
                "awaiting" | "unavailable" => !snapshot,
                "loading" => true,
                _ => false,
            }
    }

    pub fn check(&self) -> Option<Value> {
        if !self.valid() {
            return None;
        }
        // Reject hidden writes too, without matching strings or comments.
        let syntax = parse(&self.source);
        if !syntax.diagnostics.is_empty() {
            return Some(json!({"status":"compile_error"}));
        }
        if syntax
            .function
            .iter()
            .chain(&syntax.helpers)
            .any(|f| forbidden(&f.body))
        {
            return Some(json!({"status":"denied"}));
        }
        Some(
            match crate::evaluation::evaluate(host(Some(self))?, &self.source, READ, |op| {
                op == OBSERVE
            }) {
                Ok(check) => json!({"status":check.status, "effects":check.effects,
                "observations":check.observations, "fuel_remaining":check.fuel_remaining}),
                Err(e) => json!({"status":e.status}),
            },
        )
    }
}

fn forbidden(expr: &Expression) -> bool {
    let Expression::Call {
        callee, arguments, ..
    } = expr
    else {
        return false;
    };
    (callee.starts_with("gui.") && !matches!(callee.as_str(), LIST | FIND | OBSERVE))
        || arguments.iter().any(|arg| forbidden(&arg.value))
}
