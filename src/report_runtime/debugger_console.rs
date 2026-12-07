use super::debug_session::{debugger_posture_reason, debugger_posture_state};
use super::debug_targets::{rank, ranked_targets, scan_target_protocol_entry};
use super::*;

pub(super) fn render_debugger_console_outputs(
    cli: &Cli,
    outputs: &[(String, ExportBundle)],
) -> String {
    let analyses = collect_analyses(outputs);
    if cli.json {
        debugger_console_json(outputs, &analyses)
    } else {
        debugger_console_text(cli, outputs, &analyses)
    }
}

pub(super) fn debugger_console_json(
    outputs: &[(String, ExportBundle)],
    analyses: &[AnalysisSnapshot],
) -> String {
    let indexed = ranked_targets(outputs, analyses);
    let attention_count = indexed
        .iter()
        .filter(|(_, analysis)| rank(analysis) <= 1)
        .count();
    let mut json = String::with_capacity(512 + indexed.len() * 512);
    let _ = write!(
        json,
        "{{\"surface\":\"local_debugger_console\",\"target_count\":{},\"attention_count\":{},\"recommended_focus\":",
        indexed.len(),
        attention_count
    );
    match indexed.first() {
        Some((name, analysis)) => append_target_json(&mut json, name, analysis),
        None => json.push_str("null"),
    }
    json.push_str(",\"commands\":{");
    json.push_str("\"rerun_scan\":");
    append_json_string(
        &mut json,
        "cargo run -- --scan-all --debugger-console --json",
    );
    json.push_str(",\"focus_debug_session\":");
    match indexed.first() {
        Some((name, _)) => append_json_string(&mut json, &target_debug_session_command(name)),
        None => json.push_str("null"),
    }
    json.push('}');
    json.push_str(",\"targets\":[");
    for (index, (name, analysis)) in indexed.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        append_target_json(&mut json, name, analysis);
    }
    json.push_str("]}");
    json
}

fn debugger_console_text(
    cli: &Cli,
    outputs: &[(String, ExportBundle)],
    analyses: &[AnalysisSnapshot],
) -> String {
    let indexed = ranked_targets(outputs, analyses);
    let attention_count = indexed
        .iter()
        .filter(|(_, analysis)| rank(analysis) <= 1)
        .count();
    let Some(&(name, focus)) = indexed.first() else {
        return "No targets to inspect. No health assessment is available.\nNext: gewyvern --list-protocols".into();
    };
    let mut text = format!(
        "Targets: {} | Priority attention: {attention_count}",
        indexed.len()
    );
    text.push_str(if cli.socket_target.is_some() {
        "\nInput: socket facts"
    } else {
        "\nInput: demo facts (not live traffic)"
    });
    if indexed
        .iter()
        .all(|(_, a)| debugger_posture_state(a) == "healthy")
    {
        text.push_str("\nNo issue indicated by the observed evidence.");
    }
    let _ = write!(
        text,
        "\nFocus: {} [{}]\nWhy: {}",
        console_label(name),
        debugger_posture_state(focus).replace('_', " "),
        debugger_posture_reason(focus)
    );
    if let Some(missing) = focus.missing_transitions.first() {
        let _ = write!(text, "\nMissing transition: {}", console_label(missing));
    }
    if let Some(command) = focused_command(cli, name) {
        let _ = write!(text, "\nNext:\n  {command}");
    } else {
        text.push_str(
            "\nNext: Keep your input options; replace --debugger-console with --debug-session.",
        );
    }
    if indexed.len() > 1 {
        text.push_str("\n\nOther targets (in priority order):");
        for (name, analysis) in &indexed[1..] {
            let _ = write!(
                text,
                "\n  {} [{}]",
                console_label(name),
                debugger_posture_state(analysis).replace('_', " ")
            );
        }
    }
    text
}

// Keep identifiers on one terminal line; the JSON view retains the full value.
fn console_label(value: &str) -> String {
    let mut label = String::new();
    for c in value.chars() {
        if c == ' ' || c.is_ascii_graphic() {
            label.push(c);
        } else {
            label.extend(c.escape_default());
        }
        if label.len() > 46 {
            label.truncate(43);
            label.push_str("...");
            break;
        }
    }
    label
}

fn focused_command(cli: &Cli, name: &str) -> Option<String> {
    // A short standalone command must not silently replace real inputs with demo facts.
    if cli.socket_target.is_some()
        || cli.pid.is_some()
        || cli.protocol_set_path.is_some()
        || cli.external_engine_bin.is_some()
        || cli.ingest_mode != IngestMode::LocalAdvisory
        || (cli.dsl_path.is_some() && cli.protocol.is_none())
    {
        return None;
    }
    let command = match name {
        "tcp_demo" => "gewyvern --demo tcp --debug-session".into(),
        "udp_demo" => "gewyvern --demo udp --debug-session".into(),
        _ => {
            let (protocol, entry) = scan_target_protocol_entry(name)?;
            for token in [protocol, entry] {
                if !token.starts_with(|c: char| c.is_ascii_alphanumeric())
                    || !token
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                {
                    return None;
                }
            }
            format!("gewyvern --protocol {protocol} --entry {entry} --debug-session")
        }
    };
    (command.len() <= 78).then_some(command)
}

fn append_target_json(json: &mut String, name: &str, analysis: &AnalysisSnapshot) {
    json.push('{');
    json.push_str("\"name\":");
    append_json_string(json, name);
    let _ = write!(json, ",\"rank\":{}", rank(analysis));
    json.push_str(",\"status\":");
    append_json_string(json, analysis.target_status.label());
    json.push_str(",\"evidence_posture\":");
    append_json_string(json, &analysis.evidence_posture);
    json.push_str(",\"automation_outcome\":");
    append_json_string(json, &analysis.automation_outcome);
    json.push_str(",\"primary_module_family\":");
    append_json_string(json, &analysis.primary_module_family);
    json.push_str(",\"primary_failure_stage\":");
    append_json_string(json, &analysis.primary_failure_stage);
    json.push_str(",\"primary_failure_mode\":");
    append_json_string(json, &analysis.primary_failure_mode);
    json.push_str(",\"primary_failure_detail\":");
    append_json_string(json, &analysis.primary_failure_detail);
    json.push_str(",\"operator_guidance_action\":");
    append_json_string(json, &analysis.operator_guidance_action);
    json.push_str(",\"operator_guidance_summary\":");
    append_json_string(json, &analysis.operator_guidance_summary);
    json.push_str(",\"debug_session_command\":");
    append_json_string(json, &target_debug_session_command(name));
    json.push_str(",\"first_missing_transition\":");
    match analysis.missing_transitions.first() {
        Some(value) => append_json_string(json, value),
        None => json.push_str("null"),
    }
    json.push('}');
}

fn target_debug_session_command(name: &str) -> String {
    if let Some((protocol, entry)) = scan_target_protocol_entry(name) {
        let mut command = String::with_capacity(62 + protocol.len() + entry.len());
        command.push_str("cargo run -- --protocol ");
        command.push_str(protocol);
        command.push_str(" --entry ");
        command.push_str(entry);
        command.push_str(" --debug-session --json");
        command
    } else {
        "cargo run -- --debug-session --json".into()
    }
}
