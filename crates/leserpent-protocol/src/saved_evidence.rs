//! Offline, read-only projection. Never treat a saved file as proof of liveness.
use gewyvern_capture_contract::{CaptureSnapshot, CaptureState, KernelCounters};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Deserializer, Serialize, de};
use silvortex_bounded_io::read_bounded_utf8_regular_file;
use std::{fmt, path::Path};

mod lese;
pub use lese::LeseCheck;

pub const USAGE: &str = "leserpent [--json] evidence compare AUTHORITY/RUNTIME FILE|- AUTHORITY/RUNTIME FILE|- [--since-ms UNIX_MS] [--lese-check RULE.lese]";
const FILE_LIMIT: u64 = 16 * 1024 * 1024;
const MAX_TIMESTAMP: u64 = 253_402_300_799_999;

#[derive(Serialize, Debug)]
pub struct Comparison {
    pub schema_version: u8,
    pub since_ms: Option<u64>,
    pub assessment: Assessment,
    pub left: Source,
    pub right: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lese_check: Option<LeseCheck>,
}

#[derive(Serialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Assessment {
    Gaps,
    SameRuntime,
    Indistinguishable,
    UnknownSpan,
    SeparateSpans,
    OverlappingFacts,
}

#[derive(Serialize, Debug)]
pub struct Source {
    pub authority: String,
    pub runtime: String,
    pub status: Status,
    pub capture: Option<Observation>,
}

#[derive(Serialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Missing,
    Unreadable,
    Invalid,
    Failed,
    Incomplete,
    Unconfirmed,
    Accounted,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Observation {
    pub run_id: String,
    pub scope_sha256: String,
    pub udp_port: u16,
    pub state: CaptureState,
    pub kernel: KernelCounters,
    pub received: String,
    pub retained: String,
    pub userspace_dropped: String,
    pub decode_rejected: String,
    pub final_accounted: bool,
    pub incomplete: bool,
    pub facts: Option<FactSpan>,
    pub before_cutoff: Option<bool>,
}

#[derive(Default, Serialize, Debug, PartialEq, Eq)]
pub struct FactSpan {
    pub count: u32,
    pub first_ms: Option<u64>,
    pub last_ms: Option<u64>,
}

// Stream timestamps only. Do not deserialize packet bodies into a JSON tree.
impl<'de> Deserialize<'de> for FactSpan {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Stamp {
            ts_ms: u64,
        }
        struct SpanVisitor;
        impl<'de> de::Visitor<'de> for SpanVisitor {
            type Value = FactSpan;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a bounded array of timestamped observations")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<FactSpan, A::Error> {
                let mut span = FactSpan::default();
                while let Some(Stamp { ts_ms }) = seq.next_element()? {
                    if span.count >= 65_536 || ts_ms > MAX_TIMESTAMP {
                        return Err(de::Error::custom("invalid observation span"));
                    }
                    span.count += 1;
                    span.first_ms = Some(span.first_ms.map_or(ts_ms, |t| t.min(ts_ms)));
                    span.last_ms = Some(span.last_ms.map_or(ts_ms, |t| t.max(ts_ms)));
                }
                Ok(span)
            }
        }
        deserializer.deserialize_seq(SpanVisitor)
    }
}

fn valid_id(id: &str) -> bool {
    (1..=96).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn project(text: &str, since: Option<u64>) -> Option<Observation> {
    #[derive(Deserialize)]
    struct Export {
        capture: CaptureSnapshot,
        facts: FactSpan,
    }
    let (s, facts) = match serde_json::from_str::<Export>(text) {
        Ok(export) => (export.capture, Some(export.facts)),
        Err(_) => (serde_json::from_str::<CaptureSnapshot>(text).ok()?, None),
    };
    if !s.valid_accounting()
        || !valid_id(&s.run_id)
        || !s.cgroup.starts_with('/')
        || s.cgroup.len() > 4096
        || s.cgroup.chars().any(char::is_control)
        || facts
            .as_ref()
            .is_some_and(|f| u64::from(f.count) > s.retained)
    {
        return None;
    }
    let before_cutoff = since
        .zip(facts.as_ref().and_then(|f| f.last_ms))
        .map(|(since, last)| last < since);
    let scope_sha256 = digest(&SHA256, s.cgroup.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Some(Observation {
        run_id: s.run_id,
        scope_sha256,
        udp_port: s.udp_port,
        state: s.state,
        kernel: s.kernel,
        received: s.received.to_string(),
        retained: s.retained.to_string(),
        userspace_dropped: s.userspace_dropped.to_string(),
        decode_rejected: s.decode_rejected.to_string(),
        final_accounted: s.final_accounted,
        incomplete: s.incomplete,
        facts,
        before_cutoff,
    })
}

fn read_side(identity: (&str, &str), path: &str, since: Option<u64>) -> Source {
    let mut side = Source {
        authority: identity.0.into(),
        runtime: identity.1.into(),
        status: Status::Missing,
        capture: None,
    };
    if path == "-" {
        return side;
    }
    let text = match read_bounded_utf8_regular_file(Path::new(path), FILE_LIMIT) {
        Ok(text) => text,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                side.status = Status::Unreadable;
            }
            return side;
        }
    };
    side.capture = project(&text, since);
    side.status = match &side.capture {
        None => Status::Invalid,
        Some(c) if c.state == CaptureState::Failed => Status::Failed,
        Some(c) if c.incomplete => Status::Incomplete,
        Some(c) if !c.final_accounted => Status::Unconfirmed,
        Some(_) => Status::Accounted,
    };
    side
}

fn assess(a: &Source, b: &Source) -> Assessment {
    let (Some(left), Some(right)) = (&a.capture, &b.capture) else {
        return Assessment::Gaps;
    };
    if a.status != Status::Accounted
        || b.status != Status::Accounted
        || left.before_cutoff == Some(true)
        || right.before_cutoff == Some(true)
    {
        return Assessment::Gaps;
    }
    if a.authority == b.authority && a.runtime == b.runtime {
        return Assessment::SameRuntime;
    }
    if left == right {
        return Assessment::Indistinguishable;
    }
    let span = |c: &Observation| c.facts.as_ref().and_then(|f| f.first_ms.zip(f.last_ms));
    match (span(left), span(right)) {
        (Some((x, y)), Some((u, v))) if x <= v && u <= y => Assessment::OverlappingFacts,
        (Some(_), Some(_)) => Assessment::SeparateSpans,
        _ => Assessment::UnknownSpan,
    }
}

/// Local aliases provide display context only. Resolve neither targets nor credentials.
pub fn compare(args: &[String]) -> Result<Comparison, &'static str> {
    let [left_id, left_path, right_id, right_path, tail @ ..] = args else {
        return Err(USAGE);
    };
    let mut since_ms = None;
    let mut rule = None;
    for pair in tail.chunks(2) {
        match pair {
            [flag, value] if flag == "--since-ms" && since_ms.is_none() => {
                since_ms = Some(
                    value
                        .parse::<u64>()
                        .ok()
                        .filter(|v| *v <= MAX_TIMESTAMP && v.to_string() == *value)
                        .ok_or(USAGE)?,
                );
            }
            [flag, value] if flag == "--lese-check" && rule.is_none() && !value.is_empty() => {
                rule = Some(value);
            }
            _ => return Err(USAGE),
        }
    }
    fn identity(id: &str) -> Result<(&str, &str), &'static str> {
        id.split_once('/')
            .filter(|(a, r)| valid_id(a) && valid_id(r))
            .ok_or(USAGE)
    }
    let ids = (identity(left_id)?, identity(right_id)?);
    let left = read_side(ids.0, left_path, since_ms);
    let right = read_side(ids.1, right_path, since_ms);
    let mut report = Comparison {
        schema_version: 1,
        since_ms,
        assessment: assess(&left, &right),
        left,
        right,
        lese_check: None,
    };
    report.lese_check = rule.map(|path| lese::check(&report, path));
    Ok(report)
}

#[cfg(test)]
mod tests;
