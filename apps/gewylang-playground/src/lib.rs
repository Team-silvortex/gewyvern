//! Browser-only, in-memory replay of a single GewyLang source file.
use gewyvern::demo::tcp_packet_facts;
use gewyvern::dsl::compile_str;
use gewyvern::gewyc::{CompilerFinding, RenderFormat, render_binding, render_predicate_diff};
use gewyvern::ledger::{FactEnvelope, FactId, FactKind, PacketDir};
use gewyvern::runtime::{RuntimeExportContext, RuntimeSession, SessionConfig};
use serde_json::{Value, json};
use std::time::{Duration, SystemTime};

#[cfg(target_arch = "wasm32")]
mod browser;

const MAX_SOURCE: usize = 16 * 1024;
const RESULT: &str = include_str!("../../../protocols/cassandra/result/main.gewy");

#[derive(Clone, Copy)]
pub enum Scenario {
    RouteOnly,
    Error,
    Result,
}

fn replay_input(scenario: Scenario) -> Option<Vec<FactEnvelope>> {
    let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_710_000_000);
    let opcode = match scenario {
        Scenario::RouteOnly => return Some(tcp_packet_facts(base, 443)),
        Scenario::Error => 0x00,
        Scenario::Result => 0x08,
    };
    // Use the same connection in both reply scenarios; only the opcode changes.
    let mut facts = tcp_packet_facts(base, 9042);
    let mut reply = facts
        .iter()
        .find(|fact| matches!(fact.kind, FactKind::PacketMeta(_)))?
        .clone();
    reply.id = FactId(4);
    reply.ts = base + Duration::from_millis(35);
    if let FactKind::PacketMeta(packet) = &mut reply.kind {
        packet.dir = PacketDir::Ingress;
        packet.remote_port = Some(9042);
        packet.local_port = Some(42310);
        packet.payload_byte4 = Some(opcode);
        packet.tcp_flags = 0x18;
        packet.seq = None;
        packet.ack = None;
    }
    facts.push(reply);
    Some(facts)
}

pub fn evaluate(source: &str, scenario: Scenario) -> Value {
    if source.len() > MAX_SOURCE {
        return json!({"error": "The playground accepts at most 16 KiB of source."});
    }
    let binding = match compile_str(source) {
        Ok(binding) => binding,
        Err(err) => {
            let issue = CompilerFinding::from(&err);
            return json!({"error": issue.message, "code": issue.code, "line": issue.line, "column": issue.column});
        }
    };
    let compiler = render_binding(&binding, RenderFormat::Text);
    // The binding fingerprint covers the summary, not individual predicates.
    let Ok(reference) = compile_str(RESULT) else {
        return json!({"error": "Cannot compile the bundled RESULT reference."});
    };
    let Ok(diff) = render_predicate_diff(&reference, &binding, RenderFormat::Text) else {
        return json!({"error": "Cannot compare rule predicates."});
    };
    let mut session = match SessionConfig::for_binding(binding).and_then(RuntimeSession::start) {
        Ok(session) => session,
        Err(err) => return json!({"error": err.to_string(), "code": err.code()}),
    };
    let mut end = SystemTime::UNIX_EPOCH;
    let Some(facts) = replay_input(scenario) else {
        return json!({"error": "Bundled TCP demo is missing its packet metadata."});
    };
    for fact in facts {
        end = end.max(fact.ts);
        session.ingest(fact);
    }
    session.freeze(end);
    let export = session.into_export_bundle_with_context(&RuntimeExportContext::default());
    let stages: Vec<_> = export.program_flows.iter().flat_map(|flow| &flow.stages)
        .map(|stage| json!({"fact": stage.at.0, "phase": stage.phase.as_deref().unwrap_or(stage.kind.id())}))
        .collect();
    let missing: Vec<_> = export
        .program_findings
        .iter()
        .map(|finding| {
            finding
                .phase_transition
                .as_deref()
                .or(finding.phase.as_deref())
                .unwrap_or(&finding.summary)
        })
        .collect();
    let rejected: Vec<_> = export
        .rejected_facts
        .iter()
        .map(|fact| json!({"fact": fact.id.0, "reason": fact.reason.label()}))
        .collect();
    json!({
        "compiler": compiler,
        "diff": diff,
        "template": export.template_id,
        "facts": export.facts.len(),
        "stages": stages,
        "missing": missing,
        "rejected": rejected,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ERROR: &str = include_str!("../../../protocols/cassandra/error/main.gewy");

    #[test]
    fn real_programs_distinguish_no_reply_matching_and_unrelated_replies() {
        for (program, phase, matched, other) in [
            (ERROR, "receive_error", Scenario::Error, Scenario::Result),
            (RESULT, "receive_result", Scenario::Result, Scenario::Error),
        ] {
            let baseline = evaluate(program, Scenario::RouteOnly);
            assert_eq!(
                baseline["missing"],
                json!([format!("resolve_cluster->{phase}")])
            );
            assert_eq!(
                baseline["stages"],
                json!([{"fact": 3, "phase": "resolve_cluster"}])
            );
            assert_eq!(evaluate(program, other)["missing"], baseline["missing"]);
            let hit = evaluate(program, matched);
            assert_eq!(hit["missing"], json!([]), "{hit}");
            assert_eq!(hit["stages"][1], json!({"fact": 4, "phase": phase}));
            assert_eq!(hit["compiler"], baseline["compiler"]);
        }
    }

    #[test]
    fn editing_the_predicate_changes_execution_without_changing_the_template() {
        let changed = ERROR.replace("0xff:0x00", "0xff:0x08");
        let output = evaluate(&changed, Scenario::Result);
        assert_eq!(output["template"], "cassandra_error_path");
        assert_eq!(output["stages"][1]["phase"], "receive_error");
        let original = evaluate(ERROR, Scenario::Result);
        assert!(
            original["diff"]
                .as_str()
                .unwrap()
                .contains("modified /program/2/args/byte_matches/0/value")
        );
        assert!(
            output["diff"]
                .as_str()
                .unwrap()
                .ends_with("identical predicates")
        );
        assert!(!original["missing"].as_array().unwrap().is_empty());
    }

    #[test]
    fn invalid_inputs_have_no_stale_replay() {
        let invalid = evaluate(&ERROR.replace("true", "not_a_bool"), Scenario::RouteOnly);
        assert!(
            invalid["error"].is_string() && invalid["line"].is_number(),
            "{invalid}"
        );
        assert!(invalid.get("stages").is_none());
        assert!(evaluate(&"x".repeat(MAX_SOURCE + 1), Scenario::Error)["error"].is_string());
    }
}
