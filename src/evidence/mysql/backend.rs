use super::{BackendCounts, Counts, Links, Phase};
use serde::{Deserialize, Deserializer, Serialize};

// A missing length is not a NULL row. Require the field even though the
// observer intentionally uses JSON null to represent a SQL NULL.
fn length<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    Option::<u32>::deserialize(d)
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum BackendEvent {
    GreetingV10 {},
    AuthOk {},
    CommandOk {},
    Row {
        #[serde(deserialize_with = "length")]
        value_bytes: Option<u32>,
    },
    ResultEnd {},
    Error {
        phase: String,
        errno: u16,
        sqlstate_bucket: String,
    },
}

pub(super) fn scan(
    events: &[BackendEvent],
    counts: &mut Counts,
    backend: &mut BackendCounts,
) -> Result<Links, usize> {
    use BackendEvent::*;
    let mut links = Links::default();
    let mut rows = false;
    for (i, event) in events.iter().enumerate() {
        match event {
            GreetingV10 {} if i == 0 => {}
            AuthOk {} if i == 1 => backend.auth_ok += 1,
            Error {
                phase,
                errno,
                sqlstate_bucket,
            } => {
                let phase = match phase.as_str() {
                    "authentication" if i == 1 && events.len() == 2 => Phase::Authentication,
                    "command" if i >= 2 => Phase::Command,
                    _ => return Err(i),
                };
                links.error(i, phase, None, *errno, sqlstate_bucket, counts)?;
                backend.authentication_errors += usize::from(phase == Phase::Authentication);
                rows = false;
            }
            CommandOk {} if i >= 2 && !rows => {
                counts.command_ok += 1;
                links.success(i, counts);
            }
            Row { value_bytes } if i >= 2 => {
                // The longest supported prefix is 0xfd + three length bytes.
                match value_bytes {
                    None => backend.null_rows += 1,
                    Some(0) => backend.empty_rows += 1,
                    Some(n) if *n <= 2 * 1024 * 1024 - 4 => {}
                    _ => return Err(i),
                }
                counts.rows += 1;
                rows = true;
            }
            ResultEnd {} if i >= 2 => {
                counts.result_sets += 1;
                links.success(i, counts);
                rows = false;
            }
            _ => return Err(i),
        }
    }
    // The map renderer withholds the entire list on a partial exchange.
    if rows || events.len() == 1 {
        return Err(events.len() - 1);
    }
    Ok(links)
}
