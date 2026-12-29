#[cfg(test)]
mod tests;
mod views;
use self::views::TargetView;

use gewyvern::export::ExportBundle;
use gewyvern::ledger::FactEnvelope;
use gewyvern::machine_error::{ErrorCategory, MachineError};
use gewyvern::protocol_profiles::protocol_target_name_for_template_id;
use gewyvern::runtime::RuntimeExportContext;
use silvortex_bounded_io::{append_bounded_private_file, atomic_write_bounded_private_parts};
use std::borrow::Cow;
use std::net::TcpListener;
use std::path::Path;
use std::time::Duration;

use crate::data_api::{
    ApiRenderedTarget, ApiService, ApiState, PublishedCapture, persist_latest_snapshot,
    start_api_service, start_api_service_with_admin_token,
    update_api_snapshot_for_scan_with_protocol_surfaces,
    update_api_snapshot_for_single_with_protocol_surface,
};
use crate::diagnosis_runtime::{
    external_capability_summary, external_sidecar_consumption_mode, external_sidecar_presence,
    external_sidecar_trust_level,
};
use crate::report_runtime::{
    collect_analyses, collect_protocol_surfaces, protocol_surface_for_target,
    scan_report_html_with_analyses_and_surfaces, scan_report_json_with_analyses_and_surfaces,
    scan_report_text_with_analyses_and_surfaces,
    single_target_report_html_with_analysis_and_surface,
    single_target_report_json_with_analysis_and_surface,
};
use crate::runtime_events::{
    EVENT_API_SERVICE_START, EVENT_APPEND_FAILED, EVENT_SNAPSHOT_PERSIST_FAILED,
    EVENT_SOCKET_LISTENER_BIND_FAILED, EVENT_SOCKET_LISTENER_CLEANUP_FAILED,
    EVENT_SOCKET_SESSION_COLLECT_FAILED, EVENT_SOCKET_SESSION_IDLE_TIMEOUT,
    EVENT_SOCKET_SESSION_RUN_FAILED, EVENT_SOCKET_STALE_CLEANUP_FAILED, EVENT_TCP_SERVICE_START,
    EVENT_UNIX_SERVICE_START, EVENT_WRITE_FAILED,
};
use crate::runtime_logging::{log_error_event, log_info_event, log_warn_event};
use crate::socket_resilience::{
    SocketLoopHealth, apply_socket_failure_backoff, log_socket_loop_recovered,
    log_socket_session_failure,
};

use super::{
    Cli, ReportFormat, ScanTarget, SocketTarget, UiLocale, analysis_snapshot,
    analysis_snapshot_json, annotate_export_trust, findings_json_with_analysis, findings_text,
    run_binding_session, scan_analysis_json_array, summary_json_with_analysis,
    summary_line_with_analysis, training_example_json_array, training_example_json_with_analysis,
};

pub(crate) const SOCKET_SESSION_TARGET_NAME: &str = "socket_session";
const MAX_RENDERED_OUTPUT_BYTES: u64 = 64 * 1024 * 1024;
const OUTPUT_APPEND_LOCK_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) fn serve_socket_sessions(
    cli: &Cli,
    socket_target: &SocketTarget,
    scan_targets: &[ScanTarget],
) -> Result<(), MachineError> {
    let api_service = start_runtime_api(cli)?;
    match socket_target {
        SocketTarget::Unix(path) => {
            serve_unix_socket_sessions(cli, path, scan_targets, api_service)
        }
        SocketTarget::Tcp(addr) => serve_tcp_socket_sessions(cli, addr, scan_targets, api_service),
    }
}

pub(crate) fn start_runtime_api(cli: &Cli) -> Result<Option<ApiService>, MachineError> {
    let api_service = if let Some(addr) = cli.api_socket.as_deref() {
        log_info_event(
            "api",
            EVENT_API_SERVICE_START,
            &[("socket", addr.to_string())],
            "starting api service",
        );
        let service = match cli.api_admin_token.as_deref() {
            Some(token) => {
                start_api_service_with_admin_token(addr, cli.allow_remote_api, Some(token))
            }
            None => start_api_service(addr, cli.allow_remote_api),
        }
        .map_err(|message| {
            MachineError::new(
                "api_service_start_failed",
                ErrorCategory::Environment,
                message,
                true,
                1,
            )
        })?;
        Some(service)
    } else {
        None
    };
    Ok(api_service)
}

fn log_socket_service_failure(event: &str, transport: &str, endpoint: &str, error: &str) {
    log_error_event(
        "serve",
        event,
        &[
            ("transport", transport.to_string()),
            ("endpoint", endpoint.to_string()),
            ("error", error.to_string()),
        ],
        "socket service failure",
    );
}

fn log_socket_idle_timeout(transport: &str, endpoint: &str, idle_polls: usize, error: &str) {
    log_info_event(
        "serve",
        EVENT_SOCKET_SESSION_IDLE_TIMEOUT,
        &[
            ("transport", transport.to_string()),
            ("endpoint", endpoint.to_string()),
            ("idle_polls", idle_polls.to_string()),
            ("error", error.to_string()),
        ],
        "socket service idle; waiting for the next client",
    );
}

fn serve_unix_socket_sessions(
    cli: &Cli,
    path: &str,
    scan_targets: &[ScanTarget],
    api_service: Option<ApiService>,
) -> Result<(), MachineError> {
    let locale = UiLocale::detect();
    let api_state = api_service.as_ref().map(ApiService::state);
    log_info_event(
        "serve",
        EVENT_UNIX_SERVICE_START,
        &[
            ("socket", path.to_string()),
            ("max_sessions", max_sessions_label(cli)),
        ],
        "starting unix socket service",
    );
    #[cfg(target_family = "unix")]
    {
        super::remove_unix_socket_file(path).map_err(|err| {
            let detail = format!("{err:?}");
            log_socket_service_failure(EVENT_SOCKET_STALE_CLEANUP_FAILED, "unix", path, &detail);
            MachineError::new(
                "socket_stale_cleanup_failed",
                ErrorCategory::Io,
                locale.msgf("socket_service_failed", &detail, None),
                true,
                1,
            )
        })?;
        let listener = super::bind_unix_socket_listener(path).map_err(|err| {
            let detail = format!("{err:?}");
            log_socket_service_failure(EVENT_SOCKET_LISTENER_BIND_FAILED, "unix", path, &detail);
            MachineError::new(
                "socket_listener_bind_failed",
                ErrorCategory::Environment,
                locale.msgf("socket_service_failed", &detail, None),
                true,
                1,
            )
        })?;
        let max_sessions = cli.max_sessions.unwrap_or(usize::MAX);
        let mut handled_sessions = 0usize;
        let mut loop_health = SocketLoopHealth::default();
        while handled_sessions < max_sessions {
            if cli.scan_all {
                let facts = match super::collect_unix_socket_facts_on_listener(&listener) {
                    Ok(facts) => facts,
                    Err(err) => {
                        if err.is_accept_timeout() {
                            let idle_polls = loop_health.record_idle_timeout();
                            if idle_polls == 1 || idle_polls % 12 == 0 {
                                log_socket_idle_timeout(
                                    "unix",
                                    path,
                                    idle_polls,
                                    &format!("{err:?}"),
                                );
                            }
                            continue;
                        }
                        handled_sessions += 1;
                        let report = loop_health.record_failure();
                        log_socket_session_failure(
                            EVENT_SOCKET_SESSION_COLLECT_FAILED,
                            "unix",
                            path,
                            &format!("{err:?}"),
                            report,
                        );
                        apply_socket_failure_backoff(report);
                        eprintln!(
                            "{}",
                            locale.msgf("socket_service_failed", &format!("{err:?}"), None)
                        );
                        continue;
                    }
                };
                if let Some(recovered) = loop_health.record_success() {
                    log_socket_loop_recovered("unix", path, recovered);
                }
                handled_sessions += 1;
                emit_socket_batch(cli, scan_targets, &facts, api_state)?;
                continue;
            }

            let export = match if let Some(binding) = cli.dsl_binding()? {
                super::run_unix_socket_session_on_listener_with_binding(&listener, binding)
            } else {
                super::run_unix_socket_session_on_listener(&listener, cli.template_mode.template())
            } {
                Ok(export) => export,
                Err(err) => {
                    if err.is_accept_timeout() {
                        let idle_polls = loop_health.record_idle_timeout();
                        if idle_polls == 1 || idle_polls % 12 == 0 {
                            log_socket_idle_timeout("unix", path, idle_polls, &format!("{err:?}"));
                        }
                        continue;
                    }
                    handled_sessions += 1;
                    let report = loop_health.record_failure();
                    log_socket_session_failure(
                        EVENT_SOCKET_SESSION_RUN_FAILED,
                        "unix",
                        path,
                        &format!("{err:?}"),
                        report,
                    );
                    apply_socket_failure_backoff(report);
                    eprintln!(
                        "{}",
                        locale.msgf("socket_service_failed", &format!("{err:?}"), None)
                    );
                    continue;
                }
            };
            if let Some(recovered) = loop_health.record_success() {
                log_socket_loop_recovered("unix", path, recovered);
            }
            handled_sessions += 1;
            let export = annotate_export_trust(export, cli);
            let target_name = single_runtime_target_name(&export);
            emit_rendered(cli, &target_name, &export, true, api_state)?;
        }

        super::remove_unix_socket_file(path).map_err(|err| {
            let detail = format!("{err:?}");
            log_socket_service_failure(EVENT_SOCKET_LISTENER_CLEANUP_FAILED, "unix", path, &detail);
            MachineError::new(
                "socket_listener_cleanup_failed",
                ErrorCategory::Io,
                locale.msgf("socket_service_failed", &detail, None),
                true,
                1,
            )
        })?;
        Ok(())
    }

    #[cfg(not(target_family = "unix"))]
    {
        let _ = (path, scan_targets, api_state);
        Err(MachineError::new(
            "unix_socket_unsupported",
            ErrorCategory::Environment,
            locale.msg("unix_only"),
            false,
            1,
        ))
    }
}

fn serve_tcp_socket_sessions(
    cli: &Cli,
    addr: &str,
    scan_targets: &[ScanTarget],
    api_service: Option<ApiService>,
) -> Result<(), MachineError> {
    let locale = UiLocale::detect();
    let api_state = api_service.as_ref().map(ApiService::state);
    log_info_event(
        "serve",
        EVENT_TCP_SERVICE_START,
        &[
            ("socket", addr.to_string()),
            ("max_sessions", max_sessions_label(cli)),
        ],
        "starting tcp socket service",
    );
    let listener = TcpListener::bind(addr).map_err(|err| {
        log_socket_service_failure(
            EVENT_SOCKET_LISTENER_BIND_FAILED,
            "tcp",
            addr,
            &err.to_string(),
        );
        MachineError::new(
            "socket_listener_bind_failed",
            ErrorCategory::Environment,
            locale.msgf("socket_service_failed", &err.to_string(), None),
            true,
            1,
        )
    })?;
    let max_sessions = cli.max_sessions.unwrap_or(usize::MAX);
    let mut handled_sessions = 0usize;
    let mut loop_health = SocketLoopHealth::default();
    while handled_sessions < max_sessions {
        if cli.scan_all {
            let facts = match super::collect_tcp_socket_facts_on_listener(&listener) {
                Ok(facts) => facts,
                Err(err) => {
                    if err.is_accept_timeout() {
                        let idle_polls = loop_health.record_idle_timeout();
                        if idle_polls == 1 || idle_polls % 12 == 0 {
                            log_socket_idle_timeout("tcp", addr, idle_polls, &format!("{err:?}"));
                        }
                        continue;
                    }
                    handled_sessions += 1;
                    let report = loop_health.record_failure();
                    log_socket_session_failure(
                        EVENT_SOCKET_SESSION_COLLECT_FAILED,
                        "tcp",
                        addr,
                        &format!("{err:?}"),
                        report,
                    );
                    apply_socket_failure_backoff(report);
                    eprintln!(
                        "{}",
                        locale.msgf("socket_service_failed", &format!("{err:?}"), None)
                    );
                    continue;
                }
            };
            if let Some(recovered) = loop_health.record_success() {
                log_socket_loop_recovered("tcp", addr, recovered);
            }
            handled_sessions += 1;
            emit_socket_batch(cli, scan_targets, &facts, api_state)?;
            continue;
        }

        let export = match if let Some(binding) = cli.dsl_binding()? {
            super::run_tcp_socket_session_on_listener_with_binding(&listener, binding)
        } else {
            super::run_tcp_socket_session_on_listener(&listener, cli.template_mode.template())
        } {
            Ok(export) => export,
            Err(err) => {
                if err.is_accept_timeout() {
                    let idle_polls = loop_health.record_idle_timeout();
                    if idle_polls == 1 || idle_polls % 12 == 0 {
                        log_socket_idle_timeout("tcp", addr, idle_polls, &format!("{err:?}"));
                    }
                    continue;
                }
                handled_sessions += 1;
                let report = loop_health.record_failure();
                log_socket_session_failure(
                    EVENT_SOCKET_SESSION_RUN_FAILED,
                    "tcp",
                    addr,
                    &format!("{err:?}"),
                    report,
                );
                apply_socket_failure_backoff(report);
                eprintln!(
                    "{}",
                    locale.msgf("socket_service_failed", &format!("{err:?}"), None)
                );
                continue;
            }
        };
        if let Some(recovered) = loop_health.record_success() {
            log_socket_loop_recovered("tcp", addr, recovered);
        }
        handled_sessions += 1;
        let export = annotate_export_trust(export, cli);
        let target_name = single_runtime_target_name(&export);
        emit_rendered(cli, &target_name, &export, true, api_state)?;
    }
    Ok(())
}

pub(crate) fn single_runtime_target_name(export: &ExportBundle) -> String {
    protocol_target_name_for_template_id(&export.template_id)
        .unwrap_or_else(|| SOCKET_SESSION_TARGET_NAME.to_string())
}

fn max_sessions_label(cli: &Cli) -> String {
    cli.max_sessions
        .map(|value| value.to_string())
        .unwrap_or_else(|| "unbounded".to_string())
}

pub(crate) fn emit_rendered(
    cli: &Cli,
    name: &str,
    export: &ExportBundle,
    append: bool,
    api_state: Option<&ApiState>,
) -> Result<(), MachineError> {
    emit_rendered_with_checkpoint(
        cli,
        || name,
        export,
        append,
        api_state,
        CaptureCommit::default(),
        |_| {},
    )
}

#[derive(Default)]
pub(crate) struct CaptureCommit<'a> {
    pub checkpoint: Option<&'a dyn Fn() -> Result<(), MachineError>>,
    pub clock: Option<gewyvern::live_capture::CaptureClock>,
    pub catalog: Option<&'a std::sync::Arc<crate::data_api::CaptureCatalog>>,
}

pub(crate) fn raw_bundle_only(cli: &Cli, publishes_api: bool) -> bool {
    !publishes_api && cli.json && !cli.summary_only && !cli.findings && cli.report_format.is_none()
}

pub(crate) fn emit_rendered_with_checkpoint<N: AsRef<str>>(
    cli: &Cli,
    resolve_name: impl FnOnce() -> N,
    export: &ExportBundle,
    append: bool,
    api_state: Option<&ApiState>,
    capture_commit: CaptureCommit<'_>,
    on_persist_error: impl FnOnce(String),
) -> Result<(), MachineError> {
    // Analysis can call the configured sidecar. Only rendering is optional.
    let analysis = analysis_snapshot(export);
    // Raw bundles carry their own template ID. Do not scan the protocol
    // registry just to produce a display label that nobody will read.
    if raw_bundle_only(cli, api_state.is_some()) {
        write_rendered_output(cli, export.to_json(), append)?;
        return capture_commit.checkpoint.map_or(Ok(()), |commit| commit());
    }
    let dynamic_name;
    let (name, protocol_surface) = if let Some(run) = capture_commit.catalog {
        (
            run.target.as_deref().unwrap_or(SOCKET_SESSION_TARGET_NAME),
            run.surface.clone(),
        )
    } else {
        dynamic_name = resolve_name();
        let name = dynamic_name.as_ref();
        let surface = if api_state.is_some() || cli.report_format.is_some() {
            protocol_surface_for_target(name)
        } else {
            None
        };
        (name, surface)
    };
    let view = TargetView {
        name,
        export,
        analysis: &analysis,
        surface: protocol_surface.as_ref(),
    };
    let prepared = api_state.map(|state| (state, view.api_target()));
    let capture = prepared
        .as_ref()
        .zip(export.capture.as_ref())
        .map(|((_, target), status)| {
            PublishedCapture::prepare(
                status,
                &target.export_json,
                capture_commit.clock,
                capture_commit.catalog,
            )
        })
        .transpose()
        .map_err(|message| {
            MachineError::new(
                "api_capture_publication_failed",
                ErrorCategory::Environment,
                message,
                true,
                1,
            )
        })?;
    let rendered = view.output(cli, prepared.as_ref().map(|(_, target)| target));
    let pending = if let Some(commit) = capture_commit.checkpoint {
        // Do not announce or archive a successful capture before both writes succeed.
        write_rendered_output(cli, rendered, append)?;
        commit()?;
        None
    } else {
        Some(rendered.into_owned())
    };
    if let Some((state, target)) = prepared {
        // Keep this publication pinned even if a concurrent writer replaces latest.
        let snapshot = update_api_snapshot_for_single_with_protocol_surface(
            state,
            target,
            protocol_surface,
            capture,
        );
        // Do not duplicate the full protocol catalog/history on every tick.
        let persist = export
            .capture
            .as_ref()
            .is_none_or(|capture| capture.state != gewyvern::live_capture::CaptureState::Running);
        if let Err(err) = if persist {
            persist_latest_snapshot(&snapshot)
        } else {
            Ok(())
        } {
            log_warn_event(
                "api_snapshot",
                EVENT_SNAPSHOT_PERSIST_FAILED,
                &[("error", err.to_string())],
                "failed to persist latest api snapshot",
            );
            // The file publication below can fail independently of the API archive.
            on_persist_error(err);
        }
    }
    if let Some(rendered) = pending {
        write_rendered_output(cli, rendered, append)?;
    }
    Ok(())
}

fn emit_socket_batch(
    cli: &Cli,
    targets: &[ScanTarget],
    facts: &[FactEnvelope],
    api_state: Option<&ApiState>,
) -> Result<(), MachineError> {
    // Refresh between submissions, never between targets of the same batch.
    let context = RuntimeExportContext::discover();
    let mut outputs = Vec::with_capacity(targets.len());
    for target in targets {
        let export = run_binding_session(target.binding()?, facts, &context)?;
        outputs.push((target.label(), annotate_export_trust(export, cli)));
    }
    emit_scan_outputs(cli, &outputs, true, api_state)
}

fn emit_scan_outputs(
    cli: &Cli,
    outputs: &[(String, ExportBundle)],
    append: bool,
    api_state: Option<&ApiState>,
) -> Result<(), MachineError> {
    let analyses = collect_analyses(outputs);
    let protocol_surfaces = collect_protocol_surfaces(outputs);
    let format = cli.report_format.or(cli.json.then_some(ReportFormat::Json));
    let render = |format| match format {
        Some(ReportFormat::Html) => {
            scan_report_html_with_analyses_and_surfaces(outputs, &analyses, &protocol_surfaces)
        }
        Some(ReportFormat::Json) => {
            scan_report_json_with_analyses_and_surfaces(outputs, &analyses, &protocol_surfaces)
        }
        None => scan_report_text_with_analyses_and_surfaces(outputs, &analyses, &protocol_surfaces),
    };
    let Some(state) = api_state else {
        return write_rendered_output(cli, render(format), append);
    };

    let targets = outputs
        .iter()
        .zip(&analyses)
        .zip(&protocol_surfaces)
        .map(|(((name, export), analysis), surface)| {
            TargetView {
                name,
                export,
                analysis,
                surface: surface.as_ref(),
            }
            .api_target()
        })
        .collect();
    let text = render(None);
    let json = render(Some(ReportFormat::Json));
    let html = render(Some(ReportFormat::Html));
    let rendered = match format {
        Some(ReportFormat::Html) => &html,
        Some(ReportFormat::Json) => &json,
        None => &text,
    }
    .clone();
    let snapshot = update_api_snapshot_for_scan_with_protocol_surfaces(
        state,
        targets,
        protocol_surfaces,
        text,
        json.clone(),
        scan_analysis_json_array(outputs, &analyses),
        training_example_json_array(outputs, &analyses),
        json,
        html,
    );
    if let Err(err) = persist_latest_snapshot(&snapshot) {
        log_warn_event(
            "api_snapshot",
            EVENT_SNAPSHOT_PERSIST_FAILED,
            &[("error", err.to_string())],
            "failed to persist latest api snapshot",
        );
    }
    write_rendered_output(cli, rendered, append)
}

fn write_rendered_output<'a>(
    cli: &Cli,
    rendered: impl Into<Cow<'a, str>>,
    append: bool,
) -> Result<(), MachineError> {
    let rendered = rendered.into();
    let locale = UiLocale::detect();
    if let Some(path) = cli.out_path.as_deref() {
        if append {
            let output = match rendered {
                Cow::Owned(mut text) => {
                    text.reserve_exact(1);
                    text.push('\n');
                    text
                }
                Cow::Borrowed(text) => format!("{text}\n"),
            };
            append_bounded_private_file(
                Path::new(path),
                output.as_bytes(),
                MAX_RENDERED_OUTPUT_BYTES,
                OUTPUT_APPEND_LOCK_TIMEOUT,
            )
            .map_err(|error| {
                log_error_event(
                    "output",
                    EVENT_APPEND_FAILED,
                    &[("path", path.to_string()), ("error", error.to_string())],
                    "failed to append rendered output",
                );
                MachineError::new(
                    "output_append_failed",
                    ErrorCategory::Io,
                    locale.msgf("write_failed", path, Some(&error.to_string())),
                    true,
                    1,
                )
            })?;
        } else {
            atomic_write_bounded_private_parts(
                Path::new(path),
                &[rendered.as_bytes(), b"\n"],
                MAX_RENDERED_OUTPUT_BYTES,
            )
            .map_err(|error| {
                log_error_event(
                    "output",
                    EVENT_WRITE_FAILED,
                    &[("path", path.to_string()), ("error", error.to_string())],
                    "failed to write rendered output",
                );
                MachineError::new(
                    "output_write_failed",
                    ErrorCategory::Io,
                    locale.msgf("write_failed", path, Some(&error.to_string())),
                    true,
                    1,
                )
            })?;
        }
    } else {
        println!("{rendered}");
    }
    Ok(())
}
