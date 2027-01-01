#[path = "main/binding_demo.rs"]
mod binding_demo;
#[path = "main/capture_cli.rs"]
mod capture_cli;
#[path = "main/capture_runtime.rs"]
mod capture_runtime;
#[path = "main/certificate_state_cli.rs"]
mod certificate_state_cli;
#[path = "main/cli.rs"]
mod cli;
#[path = "main/cli_validation.rs"]
mod cli_validation;
mod data_api;
mod diagnosis_runtime;
#[path = "main/diagnostics_mode.rs"]
mod diagnostics_mode;
#[path = "main/evidence_cli/mod.rs"]
mod evidence_cli;
mod external_analysis;
mod gewyvern_install;
#[path = "main/helpers.rs"]
mod helpers;
#[path = "main/history_catalog_delta.rs"]
mod history_catalog_delta;
#[path = "main/history_view.rs"]
mod history_view;
#[path = "main/http_status_cli.rs"]
mod http_status_cli;
#[path = "main/output_collection.rs"]
mod output_collection;
#[path = "main/preflight.rs"]
mod preflight;
#[path = "main/render_dispatch.rs"]
mod render_dispatch;
mod render_utils;
mod report_runtime;
#[path = "main/runtime_config.rs"]
mod runtime_config;
#[path = "main/runtime_events.rs"]
mod runtime_events;
#[path = "main/runtime_logging.rs"]
mod runtime_logging;
mod serve_runtime;
#[path = "main/socket_resilience.rs"]
mod socket_resilience;
#[path = "main/startup.rs"]
mod startup;
#[cfg(test)]
#[path = "main/tests.rs"]
mod tests;
#[path = "main/ui_locale.rs"]
mod ui_locale;

#[cfg(test)]
use gewyvern::protocol_profiles::protocol_dsl_path;
use gewyvern::socket_input::{
    bind_unix_socket_listener, collect_tcp_socket_facts_on_listener,
    collect_unix_socket_facts_on_listener, remove_unix_socket_file,
    run_tcp_socket_session_on_listener, run_tcp_socket_session_on_listener_with_binding,
    run_unix_socket_session_on_listener, run_unix_socket_session_on_listener_with_binding,
};
use std::env;
use std::time::{Duration, SystemTime};

use crate::diagnosis_runtime::*;
use crate::report_runtime::{
    findings_json, findings_json_with_analysis, findings_text, http_transactions_json,
    http_transactions_text, render_debug_session_outputs, render_debugger_console_outputs,
    render_report_outputs, render_scan_outputs, scan_analysis_json_array, summary_json,
    summary_json_with_analysis, summary_line, summary_line_with_analysis,
    training_example_json_array, training_example_json_with_analysis,
};
#[cfg(test)]
use crate::report_runtime::{
    scan_report_html, scan_report_html_with_analyses, scan_report_json,
    scan_report_json_with_analyses, scan_report_text, scan_report_text_with_analyses,
    single_target_report_html_with_analysis, single_target_report_json_with_analysis,
    training_example_json,
};
use crate::runtime_events::EVENT_SCAN_TARGET_RESOLVE_FAILED;
use crate::runtime_logging::log_error_event;
use crate::startup::{BootstrapOutcome, bootstrap_cli};
use gewyvern::machine_error::{ErrorCategory, MachineError};

#[cfg(test)]
pub(crate) use self::binding_demo::run_binding_demo;
pub(crate) use self::binding_demo::try_run_binding_demo;
pub(crate) use self::diagnostics_mode::render_diagnostics_mode;
pub(crate) use self::output_collection::collect_cli_outputs;
pub(crate) use self::preflight::handle_cli_preflight;
pub(crate) use self::render_dispatch::render_cli_outputs;
#[cfg(test)]
pub(crate) use self::report_runtime::collect_analyses;
pub(crate) use self::ui_locale::UiLocale;

fn main() {
    let locale = UiLocale::detect();
    let args = env::args().skip(1).collect::<Vec<_>>();
    let json_errors = args.iter().any(|argument| argument == "--json")
        || (args.first().is_some_and(|arg| arg == "evidence")
            && (args
                .get(1)
                .is_some_and(|arg| arg == evidence_cli::REVIEW_STDIO)
                || args.iter().any(|arg| arg == "--review-json")));
    match run_main(args, locale) {
        Ok(0) => {}
        Ok(exit_code) => std::process::exit(exit_code),
        Err(error) => {
            if json_errors {
                match error.to_json() {
                    Ok(payload) => eprintln!("{payload}"),
                    Err(serialization_error) => eprintln!(
                        "gewyvern: {} [{}]; failed to encode machine error: {}",
                        error.message, error.code, serialization_error
                    ),
                }
            } else {
                eprintln!("gewyvern: {} [{}]", error.message, error.code);
            }
            std::process::exit(i32::from(error.exit_code));
        }
    }
}

fn run_main(args: Vec<String>, locale: UiLocale) -> Result<i32, MachineError> {
    if args.first().is_some_and(|arg| arg == "evidence") {
        return evidence_cli::run(&args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-http2") {
        return http_status_cli::run(http_status_cli::Mode::Http2, &args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-http-status") {
        return http_status_cli::run(http_status_cli::Mode::Http, &args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-redis-resp") {
        return http_status_cli::run(http_status_cli::Mode::Redis, &args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-postgres") {
        return http_status_cli::run(http_status_cli::Mode::Postgres, &args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-memcached") {
        return http_status_cli::run(http_status_cli::Mode::Memcached, &args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-mysql") {
        return http_status_cli::run(http_status_cli::Mode::Mysql, &args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-smtp") {
        return http_status_cli::run(http_status_cli::Mode::Smtp, &args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-dns-tcp") {
        return http_status_cli::run(http_status_cli::Mode::DnsTcp, &args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-nats") {
        return http_status_cli::run(http_status_cli::Mode::Nats, &args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "capture-mqtt") {
        return http_status_cli::run(http_status_cli::Mode::Mqtt, &args[1..]);
    }
    if args.first().map(String::as_str) == Some("gewyvern-install-v1") {
        if args.len() != 1 {
            return Err(invalid_native_command("gewyvern-install-v1"));
        }
        gewyvern_install::run_gewyvern_install_stdio()
            .map_err(|error| native_command_error("gewyvern_install_failed", error))?;
        return Ok(0);
    }
    if args.first().map(String::as_str) == Some("gewyvern-activate-v1") {
        if args.len() != 1 {
            return Err(invalid_native_command("gewyvern-activate-v1"));
        }
        gewyvern_install::run_gewyvern_activate_stdio()
            .map_err(|error| native_command_error("gewyvern_activate_failed", error))?;
        return Ok(0);
    }
    if args.first().map(String::as_str) == Some("gewyvern-retire-v1") {
        if args.len() != 1 {
            return Err(invalid_native_command("gewyvern-retire-v1"));
        }
        gewyvern_install::run_gewyvern_retire_stdio()
            .map_err(|error| native_command_error("gewyvern_retire_failed", error))?;
        return Ok(0);
    }
    if args.first().map(String::as_str) == Some("gewyvern-service-v1") {
        if args.len() != 1 {
            return Err(invalid_native_command("gewyvern-service-v1"));
        }
        return gewyvern_install::run_gewyvern_service();
    }
    if matches!(args.as_slice(), [flag] if flag == "--version" || flag == "-V") {
        println!("gewyvern {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }
    if matches!(args.as_slice(), [flag] if flag == "--help" || flag == "-h") {
        println!("{}", usage());
        println!("\n{}", capture_cli::HELP);
        println!("\n{}", http_status_cli::HELP);
        println!("\n{}", http_status_cli::REDIS_HELP);
        println!("\n{}", http_status_cli::PG_HELP);
        println!("\n{}", http_status_cli::MC_HELP);
        println!("\n{}", http_status_cli::MYSQL_HELP);
        println!("\n{}", http_status_cli::MQTT_HELP);
        println!("\n{}", http_status_cli::NATS_HELP);
        println!("\n{}", http_status_cli::DNS_TCP_HELP);
        println!();
        evidence_cli::print_help();
        println!("\n{}", http_status_cli::SMTP_HELP);
        println!("\n{}", http_status_cli::HTTP2_HELP);
        return Ok(0);
    }
    let cli = match bootstrap_cli(args)? {
        BootstrapOutcome::Ready(cli) => cli,
        BootstrapOutcome::Completed(exit_code) => return Ok(exit_code),
    };
    if handle_cli_preflight(&cli, locale)? {
        return Ok(0);
    }
    if cli.capture.cgroup.is_some() {
        return capture_runtime::run(&cli);
    }
    run_cli_main(&cli, locale)?;
    Ok(0)
}

fn invalid_native_command(command: &'static str) -> MachineError {
    MachineError::new(
        "native_command_invalid_arguments",
        ErrorCategory::Input,
        format!("{command} accepts no command-line arguments"),
        false,
        1,
    )
}

fn native_command_error(code: &'static str, error: impl std::fmt::Display) -> MachineError {
    MachineError::new(code, ErrorCategory::Runtime, error.to_string(), false, 1)
}

fn run_cli_main(cli: &Cli, locale: UiLocale) -> Result<(), MachineError> {
    let scan_targets = scan_targets_for_cli(cli).map_err(|err| {
        log_error_event(
            "runtime",
            EVENT_SCAN_TARGET_RESOLVE_FAILED,
            &[("error", err.clone())],
            "failed to resolve scan targets",
        );
        MachineError::new(
            "scan_target_resolve_failed",
            ErrorCategory::Input,
            err,
            false,
            2,
        )
    })?;

    if cli.serve
        && let Some(socket) = cli.socket_target.as_ref()
    {
        // The service already publishes each session. A final one-shot write
        // would replace its append log when --max-sessions is reached.
        return serve_runtime::serve_socket_sessions(cli, socket, &scan_targets);
    }

    let rendered = if cli.diagnostics {
        render_diagnostics_mode(cli, locale)?
    } else {
        let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_710_000_000);
        let outputs = collect_cli_outputs(cli, base, &scan_targets, locale)?;
        render_cli_outputs(cli, outputs)?
    };
    write_or_print(&rendered, cli.out_path.as_deref(), locale)
}

pub(crate) use self::cli::{Cli, IngestMode, ReportFormat, ScanTarget, SocketTarget};

pub(crate) use self::helpers::{
    annotate_export_trust, api_socket_addr_is_local, export_has_operation, filter_export_by_pid,
    ingest_mode_for_export, ingest_mode_note_for_export, list_entries_json, list_entries_text,
    list_protocols_json, list_protocols_text, pid_attribution_note_for_export,
    pid_attribution_status_for_export, route_fact, run_binding_session, run_session,
    scan_targets_for_cli, selected_scan_target_for_cli, socket_target_is_local, write_or_print,
};
fn usage() -> &'static str {
    UiLocale::detect().usage()
}
