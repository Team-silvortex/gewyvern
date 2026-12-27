//! One host-selected card and one explicit observation. The manual visit is
//! fixed; model-authored source enters only through the separate planner.
use crate::{evaluation, hub};
use leselang_vm::embedding::{HostBuilder, ScalarType, ScalarValue};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};

const TIMELINE: &str = "timeline";
const VISIT: &str = include_str!("harness/timeline.lese");
const EFFECTS: u32 = 2;
const VALUE_BYTES: usize = 1024;

pub mod planner;
mod timeline;

pub fn catalog() -> Value {
    json!({
        "schema_version":1, "profile":"leserpent.harness", "grant":hub::READ,
        "cards":[{"card":TIMELINE, "proposal":{"action":"observe","target":TIMELINE},
                  "readback":"timeline", "field":"value"}],
        "planner":{"card":"harness-card-v1","preflight":"harness-preflight-v1",
                   "execute":"harness-execute-v1","source_bytes":planner::SOURCE_BYTES,
                   "approval_required":true},
        "limits":{"effects":EFFECTS,"observations":1,"fuel":evaluation::FUEL,
                  "value_bytes":VALUE_BYTES, "retries":0}
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request<'a> {
    schema_version: u8,
    visit_id: String,
    card: String,
    #[serde(borrow)]
    proposal: &'a RawValue,
    value: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", deny_unknown_fields, rename_all = "snake_case")]
enum Proposal {
    Observe { target: String },
}

impl Request<'_> {
    pub fn visit(&self) -> Option<Value> {
        // Serde accepts positional arrays for tagged variants too. Parse the
        // original object, not a Value map which would collapse duplicate keys.
        let plan = self.proposal.get();
        if !plan.starts_with('{') {
            return None;
        }
        let Proposal::Observe { target } = serde_json::from_str(plan).ok()?;
        if self.schema_version != 1
            || !valid_id(&self.visit_id)
            || self.card != TIMELINE
            || target != self.card
            || self.value.len() > VALUE_BYTES
            || !timeline::valid(&self.value)
        {
            return None;
        }
        receipt(VISIT, TIMELINE, &self.visit_id, &self.value)
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn receipt(source: &str, control: &'static str, id: &str, value: &str) -> Option<Value> {
    // Only the selected scalar is registered. Its revision is part of the
    // actual read, not an answer supplied by the planner or added afterwards.
    let run = readback(source, control, &format!("{id}:{value}"))?;
    let ScalarValue::String(returned) = run.value else {
        return None;
    };
    let (visit, value) = returned.split_once(':')?;
    Some(json!({"schema_version":1,"visit_id":visit,"card":TIMELINE,
        "action":"observe","readback":value,"effects":run.effects,
        "observations":run.observations,"fuel_remaining":run.fuel_remaining}))
}

fn readback(source: &str, control: &'static str, expected: &str) -> Option<evaluation::Run> {
    let host = hub::scalar_controls(HostBuilder::new(), [control], |_| Some(expected.into()))?;
    let run = evaluation::execute(
        host,
        source,
        hub::READ,
        |op| op == hub::OBSERVE,
        ScalarType::String,
        EFFECTS,
    )
    .ok()?;
    // Only find and observe exist in this registration, and a slot must
    // have been resolved here. A constant return (even a correct one) alone fails.
    (run.effects == EFFECTS
        && run.observations == 1
        && matches!(&run.value, ScalarValue::String(value) if value == expected))
    .then_some(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inferred_answer_or_a_different_control_is_not_a_readback() {
        for source in [
            r#"fn main() = "guess""#.to_string(),
            r#"fn main() = gui.observe(target: 0, field: "value")"#.into(),
            VISIT.replace("timeline", "refresh"),
            VISIT.replace("value", "enabled"),
            VISIT.replace("body: readback", "body: true"),
            VISIT.replace("body: readback", r#"body: "stale""#),
            VISIT.replace("body: readback", r#"body: gui.find(name: "timeline")"#),
            VISIT.replace(
                "body: readback",
                r#"body: gui.observe(target: card, field: "value")"#,
            ),
            VISIT.replace("gui.observe", "gui.click"),
        ] {
            assert!(readback(&source, TIMELINE, "guess").is_none(), "{source}");
        }
    }
}
