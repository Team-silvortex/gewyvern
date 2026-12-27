//! The model supplies untrusted source, never a grant, an observed value or a receipt.
use super::{EFFECTS, TIMELINE, VALUE_BYTES, hub, receipt, timeline, valid_id};
use leselang_vm::{
    embedding::{HostBuilder, ScalarType},
    native::syntax::{Expression, NamedArgument, TokenKind, parse},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) const SOURCE_BYTES: usize = 768;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    schema_version: u8,
    request_id: String,
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preflight {
    schema_version: u8,
    request_id: String,
    value: String,
    proposal: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Execution {
    schema_version: u8,
    request_id: String,
    value: String,
    proposal: String,
    target: String,
    visit_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    request_id: String,
    source: String,
}

fn view(schema: u8, id: &str, value: &str) -> Option<timeline::View> {
    if schema != 1 || !valid_id(id) || value.len() > VALUE_BYTES {
        return None;
    }
    timeline::parse(value)
}

impl Card {
    pub fn describe(&self) -> Option<Value> {
        let current = view(self.schema_version, &self.request_id, &self.value)?;
        let controls: Vec<_> = current.rows().collect();
        Some(
            json!({"schema_version":1,"request_id":self.request_id,"card":TIMELINE,
            "controls":controls,"field":"value","grant":hub::READ,"effects":EFFECTS,
            "observations":1,"source_bytes":SOURCE_BYTES,"retries":0}),
        )
    }
}

struct Admitted {
    source: String,
    target: &'static str,
}

fn admit(current: &timeline::View, id: &str, raw: &str) -> Result<Admitted, &'static str> {
    if raw.len() > 2048 || !raw.trim_ascii_start().starts_with('{') {
        return Err("invalid");
    }
    let reply: Reply = serde_json::from_str(raw).map_err(|_| "invalid")?;
    if reply.request_id != id {
        return Err("stale");
    }
    let source = reply.source;
    if source.is_empty() {
        return Err("abstained");
    }
    // Keep the preview literal and inspectable. No escapes, hidden text or comments.
    if source.len() > SOURCE_BYTES
        || !source
            .bytes()
            .all(|b| (b.is_ascii_graphic() && b != b'\\') || matches!(b, b' ' | b'\n'))
    {
        return Err("denied");
    }
    let syntax = parse(&source);
    if !syntax.diagnostics.is_empty() {
        return Err("syntax");
    }
    let main = syntax.function.as_ref().ok_or("syntax")?;
    if main.name != "main"
        || !main.parameters.is_empty()
        || !syntax.helpers.is_empty()
        || syntax.tokens.iter().any(|t| t.kind == TokenKind::Comment)
    {
        return Err("denied");
    }
    let name = single_read(&main.body).ok_or("denied")?;
    let target = current
        .rows()
        .find(|row| *row == name)
        .ok_or("unavailable")?;
    Ok(Admitted { source, target })
}

fn call<'a>(expr: &'a Expression, name: &str) -> Option<&'a [NamedArgument]> {
    match expr {
        Expression::Call {
            callee, arguments, ..
        } if callee == name => Some(arguments),
        _ => None,
    }
}

fn binding(expr: &Expression) -> Option<(&str, &Expression, &Expression)> {
    let [local, body] = call(expr, "bind")? else {
        return None;
    };
    let id = &local.name;
    (body.name == "body"
        && id != "body"
        && id.len() <= 24
        && id.as_bytes().first()?.is_ascii_lowercase()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
    .then_some((id, &local.value, &body.value))
}

// Only two data flows are admitted: find -> return observe, or
// find -> bind observe -> return that same local. Even dead branches are denied.
fn single_read(expr: &Expression) -> Option<&str> {
    let (handle, find, rest) = binding(expr)?;
    let [name] = call(find, "gui.find")? else {
        return None;
    };
    let Expression::String { value, .. } = &name.value else {
        return None;
    };
    if name.name != "name" {
        return None;
    }
    let observe = if let Some((result, action, tail)) = binding(rest) {
        if result == handle || !matches!(tail, Expression::Reference { name, .. } if name == result)
        {
            return None;
        }
        action
    } else {
        rest
    };
    let [a, b] = call(observe, "gui.observe")? else {
        return None;
    };
    let (target, field) = if a.name == "target" { (a, b) } else { (b, a) };
    (target.name == "target"
        && field.name == "field"
        && matches!(&target.value, Expression::Reference { name, .. } if name == handle)
        && matches!(&field.value, Expression::String { value, .. } if value == "value"))
    .then_some(value)
}

impl Preflight {
    pub fn check(&self) -> Option<Value> {
        let current = view(self.schema_version, &self.request_id, &self.value)?;
        let mut check = json!({"schema_version":1,"request_id":self.request_id,
            "status":"denied","source":null,"target":null});
        match admit(&current, &self.request_id, &self.proposal) {
            Err(reason) => check["status"] = reason.into(),
            Ok(plan) => {
                // Compile with no value behind the control and never start a session here.
                let host = hub::scalar_controls(HostBuilder::new(), [plan.target], |_| None)?;
                if host
                    .compile(&plan.source, &[hub::READ])
                    .is_ok_and(|p| p.result_type() == ScalarType::String)
                {
                    check["status"] = "ready".into();
                    check["source"] = plan.source.into();
                    check["target"] = plan.target.into();
                } else {
                    check["status"] = "syntax".into();
                }
            }
        }
        Some(check)
    }
}

impl Execution {
    pub fn execute(&self) -> Option<Value> {
        if !valid_id(&self.visit_id) || self.visit_id == self.request_id {
            return None;
        }
        let current = view(self.schema_version, &self.request_id, &self.value)?;
        let plan = admit(&current, &self.request_id, &self.proposal).ok()?;
        if plan.target != self.target {
            return None;
        }
        let value = current.row(plan.target)?;
        let mut result = receipt(&plan.source, plan.target, &self.visit_id, &value)?;
        result["request_id"] = json!(self.request_id);
        result["target"] = plan.target.into();
        result["source"] = plan.source.into();
        Some(result)
    }
}
