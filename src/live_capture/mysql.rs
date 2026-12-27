//! SQLSTATE bucket order is part of the MySQL observer's map ABI.
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
pub(crate) mod memory;

#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
use gewyvern_evidence_mysql::SQLSTATES;

#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
pub(crate) fn event(item: u32) -> Option<serde_json::Value> {
    use serde_json::json;
    let kind = item >> 24;
    let detail = item & 0xffffff;
    Some(match (kind, detail) {
        (1, 0) => json!({"type":"greeting_v10"}),
        (2, 0) => json!({"type":"auth_ok"}),
        (3, 0) => json!({"type":"command_ok"}),
        (4 | 5, n) if n & 65535 != 0 => {
            let bucket = SQLSTATES.get((n >> 16) as usize)?;
            json!({"type":"error","phase":if kind==4 {"authentication"}else{"command"},"errno":n&65535,"sqlstate_bucket":bucket})
        }
        (6, n) if n < 2 * 1024 * 1024 => json!({"type":"row","value_bytes":n}),
        (7, 0) => json!({"type":"row","value_bytes":null}),
        (8, 0) => json!({"type":"result_end"}),
        _ => return None,
    })
}
