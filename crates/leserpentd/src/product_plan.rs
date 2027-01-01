//! Local, single-visit proposal compiler. No daemon, connections or grants.
use std::io::{self, Read};

use leserpent_hir::session_call::{SOURCE_LIMIT, VERSION, plan, signatures};
use serde::Deserialize;
use serde_json::{Value, json};

const FRAME_LIMIT: u64 = 8192;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema_version: u32,
    request_id: String,
    source: String,
}

fn catalog() -> Value {
    let operations = signatures()
        .map(|signature| {
            let parameters = signature
                .parameter
                .into_iter()
                .map(|name| json!({ "name": name, "type": "string", "required": true }))
                .collect::<Vec<_>>();
            json!({
                "id": signature.operation.id(),
                "name": signature.name,
                "parameters": parameters,
                "requires_human_confirmation": signature.requires_human_confirmation,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "schema_version": VERSION, "profile": "product",
        "limits": { "source_bytes": SOURCE_LIMIT, "frame_bytes": FRAME_LIMIT, "calls": 1,
            "rows": 128, "command_id_bytes": 128 },
        "row": "opaque reference from the immediately preceding product view, not a runtime ID",
        "execution": "proposal only; a visible owner and an explicit human decision are required for requests",
        "operations": operations,
    })
}

fn read_plan(input: &[u8]) -> Option<Value> {
    if input.len() as u64 > FRAME_LIMIT || !input.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let request = serde_json::from_slice::<Request>(input).ok()?;
    if request.schema_version != VERSION
        || request.request_id.len() != 32
        || !request
            .request_id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    let (status, action, value) = match plan(&request.source) {
        Ok(plan) => ("planned", plan.operation.id(), plan.value),
        Err(status) => (status, "", String::new()),
    };
    Some(json!({
        "schema_version": VERSION, "request_id": request.request_id,
        "status": status, "action": action, "value": value,
    }))
}

pub(super) fn run(operation: &str) -> Result<(), String> {
    let report = if operation == "--product-catalog" {
        catalog()
    } else {
        let mut input = Vec::new();
        io::stdin()
            .lock()
            .take(FRAME_LIMIT + 1)
            .read_to_end(&mut input)
            .map_err(|_| "cannot read product proposal")?;
        read_plan(&input).ok_or("invalid product proposal")?
    };
    serde_json::to_writer(io::stdout().lock(), &report)
        .map_err(|_| "cannot write product proposal".into())
}
