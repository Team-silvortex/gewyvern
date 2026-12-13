use leselang_vm::embedding::{
    HostBuilder, HostFailure, ScalarType as Type, ScalarValue as Scalar, parameter,
};
use serde::Deserialize;
use serde_json::{Value, json};

const READ: &str = "evidence.read";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    schema_version: u8,
    source: String,
    assessment: String,
    left: Side,
    right: Side,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Side {
    status: String,
    capture: Option<Capture>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capture {
    retained: String,
    received: String,
    ring_dropped: u64,
    userspace_dropped: String,
    decode_rejected: String,
    before_cutoff: Option<bool>,
    fact_count: Option<u64>,
    first_ms: Option<u64>,
    last_ms: Option<u64>,
}

// Discovery and registration use the same declarations. A missing measurement
// refuses that read; it never becomes a zero or a successful freshness check.
type Read = fn(&Side) -> Option<Scalar>;
const FIELDS: &[(&str, Type, Read)] = &[
    ("evidence.status", Type::String, |s| {
        Some(Scalar::String(s.status.clone()))
    }),
    ("evidence.retained", Type::Integer, |s| {
        number(&s.capture.as_ref()?.retained)
    }),
    ("evidence.received", Type::Integer, |s| {
        number(&s.capture.as_ref()?.received)
    }),
    ("evidence.ring_dropped", Type::Integer, |s| {
        Some(Scalar::Integer(s.capture.as_ref()?.ring_dropped))
    }),
    ("evidence.userspace_dropped", Type::Integer, |s| {
        number(&s.capture.as_ref()?.userspace_dropped)
    }),
    ("evidence.decode_rejected", Type::Integer, |s| {
        number(&s.capture.as_ref()?.decode_rejected)
    }),
    ("evidence.before_cutoff", Type::Boolean, |s| {
        s.capture.as_ref()?.before_cutoff.map(Scalar::Boolean)
    }),
    ("evidence.fact_count", Type::Integer, |s| {
        s.capture.as_ref()?.fact_count.map(Scalar::Integer)
    }),
    ("evidence.first_ms", Type::Integer, |s| {
        s.capture.as_ref()?.first_ms.map(Scalar::Integer)
    }),
    ("evidence.last_ms", Type::Integer, |s| {
        s.capture.as_ref()?.last_ms.map(Scalar::Integer)
    }),
];
const ASSESSMENT: &str = "evidence.assessment";

fn number(text: &str) -> Option<Scalar> {
    text.parse().ok().map(Scalar::Integer)
}

pub fn catalog() -> Value {
    let mut operations = vec![json!({
        "name": ASSESSMENT, "parameters": {}, "result": Type::String, "capability": READ
    })];
    operations.extend(FIELDS.iter().map(|(name, ty, _)| {
        json!({
            "name": name, "parameters": {"side": Type::String}, "result": ty, "capability": READ
        })
    }));
    json!({"schema_version": 1, "profile": "lese.operations", "operations": operations})
}

fn refused() -> HostFailure {
    HostFailure::Failed("measurement unavailable".into())
}

impl Request {
    pub fn check(&self) -> Option<Value> {
        if self.schema_version != 1 || self.source.len() > 16 * 1024 || self.source.contains('\0') {
            return None;
        }
        let mut builder = HostBuilder::new();
        builder
            .register(ASSESSMENT, vec![], Type::String, READ, |_, fuel| {
                fuel.charge(1).map_err(|_| refused())?;
                Ok(Scalar::String(self.assessment.clone()))
            })
            .ok()?;
        for &(name, ty, read) in FIELDS {
            builder
                .register(
                    name,
                    vec![parameter("side", Type::String)],
                    ty,
                    READ,
                    move |args, fuel| {
                        fuel.charge(1).map_err(|_| refused())?;
                        let side = match args.get("side") {
                            Some(Scalar::String(id)) if id == "left" => &self.left,
                            Some(Scalar::String(id)) if id == "right" => &self.right,
                            _ => return Err(refused()),
                        };
                        read(side).ok_or_else(refused)
                    },
                )
                .ok()?;
        }
        Some(
            match crate::evaluation::evaluate(builder.build(), &self.source, READ, |_| true) {
                Ok(check) => json!({"status":check.status, "reads":check.observations,
                "fuel_remaining":check.fuel_remaining}),
                Err(e) if e.status == "compile_error" => json!({"status":e.status,
                "line":e.location.map(|p| p.line), "column":e.location.map(|p| p.column)}),
                Err(e) => json!({"status": e.status}),
            },
        )
    }
}

#[cfg(test)]
mod tests;
