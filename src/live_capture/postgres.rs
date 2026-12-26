//! Content-free PostgreSQL v3 backend metadata shared by the saved reader
//! and the native map renderer. Position corresponds to the observer's bit.
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
pub(crate) mod memory;

pub(crate) const SQLSTATES: [&str; 10] = [
    "other", "28P01", "22012", "25P02", "23502", "23503", "23505", "23514", "55P03", "57014",
];

#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
pub(crate) fn event(n: u32) -> Option<serde_json::Value> {
    use serde_json::json;
    Some(match n {
        1 => json!({"type":"data_row"}),
        2..=4 => json!({"type":"ready","state":(["I","T","E"][(n-2) as usize])}),
        5 => json!({"type":"notification_response"}),
        n if matches!(n >> 16, 1 | 2) => {
            let bucket = match n & 0xffff {
                0 => 0,
                mask if mask.is_power_of_two() => mask.trailing_zeros() as usize + 1,
                _ => return None,
            };
            json!({"type":"error_response","phase":if n >> 16 == 1 {"before_first_ready"} else {"after_first_ready"},
            "sqlstate_bucket":SQLSTATES.get(bucket)?})
        }
        _ => return None,
    })
}
