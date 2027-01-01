//! Shared read-only projection. Never treat a saved file as proof of liveness.
pub use gewyvern_capture_contract::CaptureSnapshot;
use gewyvern_capture_contract::saved::{MAX_FACTS, MAX_TIMESTAMP_MS, valid_id, valid_scope};
use gewyvern_capture_contract::{CaptureState, KernelCounters};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Deserializer, Serialize, de};
use silvortex_bounded_io::read_bounded_utf8_regular_file;
use std::{fmt, path::Path};

mod binding;
pub mod harness;
mod lese;
pub mod protocol_review;
pub mod session;
mod timeline;

use binding::Selector;
pub use binding::{BindingCheck, BindingReport, CaptureBinding, ReadPoint, ReadRecord};
pub use lese::LeseCheck;
pub use timeline::{ClockBounds, ClockDirection, Gap, Relation, Timeline};

pub const USAGE: &str = "leserpent [--json] evidence compare AUTHORITY/RUNTIME FILE|- AUTHORITY/RUNTIME FILE|- [--since-ms UNIX_MS] [--lese-check RULE.lese] [--lese-harness timeline]\n  With --bindings LEFT_RECORD|- RIGHT_RECORD|- use AUTHORITY/RUNTIME@REVISION for both sources.\n  The timeline compares recorded spans only; saved files cannot establish clock offset or causality. The read-only Harness verifies the displayed comparison, not capture health.";
const FILE_LIMIT: u64 = 16 * 1024 * 1024;

#[derive(Serialize, Debug)]
pub struct Comparison {
    pub schema_version: u8,
    pub since_ms: Option<u64>,
    pub assessment: Assessment,
    pub timeline: Timeline,
    pub left: Source,
    pub right: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lese_check: Option<LeseCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lese_harness: Option<harness::Report>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<BindingReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<session::SessionStatus>,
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

#[derive(Clone, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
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

#[derive(Clone, Default, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FactSpan {
    pub count: u32,
    pub first_ms: Option<u64>,
    pub last_ms: Option<u64>,
}

// Stream timestamps only. Do not deserialize packet bodies into a JSON tree.
fn read_span<'de, D: Deserializer<'de>>(deserializer: D) -> Result<FactSpan, D::Error> {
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
                if span.count as usize >= MAX_FACTS || ts_ms > MAX_TIMESTAMP_MS {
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

fn sha256(text: &str) -> String {
    digest(&SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Deserialize)]
struct Export {
    capture: CaptureSnapshot,
    #[serde(deserialize_with = "read_span")]
    facts: FactSpan,
}

fn project(text: &str, since: Option<u64>) -> Option<Observation> {
    let (s, facts) = match serde_json::from_str::<Export>(text) {
        Ok(export) => (export.capture, Some(export.facts)),
        Err(_) => (serde_json::from_str::<CaptureSnapshot>(text).ok()?, None),
    };
    project_capture(s, facts, since)
}

fn project_capture(
    s: CaptureSnapshot,
    facts: Option<FactSpan>,
    since: Option<u64>,
) -> Option<Observation> {
    if !s.valid_accounting()
        || !valid_id(&s.run_id)
        || !valid_scope(&s.cgroup)
        || facts
            .as_ref()
            .is_some_and(|f| !s.admits_saved_window(f.count as usize))
    {
        return None;
    }
    let before_cutoff = since
        .zip(facts.as_ref().and_then(|f| f.last_ms))
        .map(|(since, last)| last < since);
    Some(Observation {
        run_id: s.run_id,
        scope_sha256: sha256(&s.cgroup),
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

fn read_side(identity: Selector<'_>, path: &str, since: Option<u64>) -> Source {
    let mut side = Source {
        authority: identity.authority.into(),
        runtime: identity.runtime.into(),
        status: Status::Missing,
        capture: None,
        session: None,
        binding: identity.record.as_ref().map(|record| BindingReport {
            expected_revision: record.revision.to_owned(),
            check: BindingCheck::ExportRequired,
        }),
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
    if let (Some(expected), Some(capture), Some(report)) =
        (identity.record, &side.capture, &mut side.binding)
    {
        report.check = expected.check(&side.authority, &side.runtime, &text, capture);
        if !matches!(report.check, BindingCheck::Consistent { .. }) {
            side.capture = None;
        }
    }
    side.status = status(side.capture.as_ref());
    side
}

fn status(capture: Option<&Observation>) -> Status {
    match capture {
        None => Status::Invalid,
        Some(c) if c.state == CaptureState::Failed => Status::Failed,
        Some(c) if c.incomplete => Status::Incomplete,
        Some(c) if !c.final_accounted => Status::Unconfirmed,
        Some(_) => Status::Accounted,
    }
}

fn assess(a: &Source, b: &Source, reported: Relation) -> Assessment {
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
    match reported {
        Relation::Overlap => Assessment::OverlappingFacts,
        Relation::ABeforeB | Relation::BBeforeA => Assessment::SeparateSpans,
        _ => Assessment::UnknownSpan,
    }
}

pub fn parse_cutoff(value: &str) -> Option<u64> {
    value
        .parse::<u64>()
        .ok()
        .filter(|v| *v <= MAX_TIMESTAMP_MS && v.to_string() == value)
}

/// Local aliases provide display context only. Resolve neither targets nor credentials.
pub fn compare(args: &[String]) -> Result<Comparison, &'static str> {
    let [left_id, left_path, right_id, right_path, tail @ ..] = args else {
        return Err(USAGE);
    };
    let mut since_ms = None;
    let mut rule = None;
    let mut card = None;
    let mut bindings = None;
    let mut flags = tail.iter();
    while let Some(flag) = flags.next() {
        let value = flags.next().ok_or(USAGE)?;
        match flag.as_str() {
            "--since-ms" if since_ms.is_none() => {
                since_ms = Some(parse_cutoff(value).ok_or(USAGE)?);
            }
            "--lese-check" if rule.is_none() && !value.is_empty() => {
                rule = Some(value);
            }
            "--lese-harness" if card.is_none() => {
                card = Some(harness::Card::parse(value).ok_or(USAGE)?);
            }
            "--bindings" if bindings.is_none() => {
                bindings = Some((value.as_str(), flags.next().ok_or(USAGE)?.as_str()));
            }
            _ => return Err(USAGE),
        }
    }
    let left = Selector::parse(left_id, bindings.map(|p| p.0)).ok_or(USAGE)?;
    let right = Selector::parse(right_id, bindings.map(|p| p.1)).ok_or(USAGE)?;
    let left = read_side(left, left_path, since_ms);
    let right = read_side(right, right_path, since_ms);
    Ok(compare_sources(left, right, since_ms, rule.map(String::as_str), None).with_harness(card))
}

fn compare_sources(
    left: Source,
    right: Source,
    since_ms: Option<u64>,
    rule: Option<&str>,
    window: Option<timeline::ReadWindow>,
) -> Comparison {
    let timeline = Timeline::new(&left, &right, window);
    let mut report = Comparison {
        schema_version: 1,
        since_ms,
        assessment: assess(&left, &right, timeline.reported),
        timeline,
        left,
        right,
        lese_check: None,
        lese_harness: None,
    };
    report.lese_check = rule.map(|path| lese::check(&report, path));
    report
}

#[cfg(test)]
mod tests;
