use crate::Cli;
use gewyvern::machine_error::{ErrorCategory, MachineError};

#[cfg(any(target_os = "linux", test))]
#[path = "capture_runtime/pipeline.rs"]
mod pipeline;

#[cfg(not(target_os = "linux"))]
pub(crate) fn run(_: &Cli) -> Result<i32, MachineError> {
    Err(MachineError::new(
        "capture_platform_unsupported",
        ErrorCategory::Environment,
        "live kernel capture requires Linux",
        false,
        2,
    ))
}

#[cfg(target_os = "linux")]
pub(crate) fn run(cli: &Cli) -> Result<i32, MachineError> {
    linux::run(cli, cli.api_socket.is_some(), || {
        crate::serve_runtime::start_runtime_api(cli)
    })
}

pub(crate) fn run_with_api_factory(
    cli: &Cli,
    start_api: impl FnOnce() -> Result<Option<crate::data_api::ApiService>, MachineError>,
) -> Result<i32, MachineError> {
    #[cfg(target_os = "linux")]
    {
        // The installed service supplies an API even without --api-socket.
        linux::run(cli, true, start_api)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = start_api;
        run(cli)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use gewyvern::export::ExportBundle;
    use gewyvern::ledger::FactEnvelope;
    use gewyvern::live_capture::{CaptureError, CaptureSnapshot, CaptureState, Collector};
    use gewyvern::protocol_profiles::ProtocolCatalogSnapshot;
    use gewyvern::runtime::{RuntimeSession, SessionConfig};
    use std::path::Path;
    use std::ptr::NonNull;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use std::time::{Duration, Instant};

    // Opaque nullable callback: only pass it back to libbpf, never call it
    // from Rust (the va_list representation depends on the target ABI).
    type PrintCallback = Option<unsafe extern "C" fn()>;
    type SetPrint = unsafe extern "C" fn(PrintCallback) -> PrintCallback;

    struct JsonDiagnostics {
        library: NonNull<libc::c_void>,
        set_print: SetPrint,
        previous: PrintCallback,
    }

    impl JsonDiagnostics {
        fn enter() -> Result<Option<Self>, CaptureError> {
            // The standalone CLI owns libbpf's process-wide logger. Keep the
            // library loaded through collector teardown, including early errors.
            // SAFETY: both symbols are static C strings. libbpf_set_print
            // exchanges nullable callbacks and NULL disables its stderr output.
            unsafe {
                let Some(library) = NonNull::new(libc::dlopen(
                    c"libbpf.so.1".as_ptr(),
                    libc::RTLD_NOW | libc::RTLD_LOCAL,
                )) else {
                    // The collector validates the scope and compiler before reporting a missing library.
                    return Ok(None);
                };
                let ptr = libc::dlsym(library.as_ptr(), c"libbpf_set_print".as_ptr());
                if ptr.is_null() {
                    libc::dlclose(library.as_ptr());
                    return Err(CaptureError::new(
                        "capture_libbpf_symbol_missing",
                        "libbpf_set_print",
                    ));
                }
                let set_print = std::mem::transmute::<*mut libc::c_void, SetPrint>(ptr);
                Ok(Some(Self {
                    library,
                    set_print,
                    previous: set_print(None),
                }))
            }
        }
    }

    impl Drop for JsonDiagnostics {
        fn drop(&mut self) {
            // SAFETY: restore the unmodified callback before releasing our handle.
            unsafe {
                (self.set_print)(self.previous);
                libc::dlclose(self.library.as_ptr());
            }
        }
    }

    fn next_window_start(cut: Instant, published: Instant, interval: Duration) -> Instant {
        // Only the initial API publication precedes concurrent consumption.
        if published.duration_since(cut) >= interval {
            published
        } else {
            cut
        }
    }

    struct Window {
        facts: Vec<FactEnvelope>,
        snapshot: CaptureSnapshot,
    }

    fn collect(
        cli: &Cli,
        collector: &mut Collector,
        last: &mut CaptureSnapshot,
        stop: &AtomicBool,
        started: Instant,
        mut publisher: Option<&mut pipeline::Publisher<Window>>,
    ) -> Result<(), MachineError> {
        let interval = Duration::from_millis(cli.capture.window_ms);
        let mut window = next_window_start(started, Instant::now(), interval);
        let mut submitted = 0usize;
        loop {
            if stop.load(Ordering::Relaxed)
                || cli
                    .capture
                    .seconds
                    .is_some_and(|s| started.elapsed() >= Duration::from_secs(s))
            {
                return Ok(());
            }
            if !collector.scope_alive() {
                return Err(error(CaptureError::new(
                    "capture_scope_removed",
                    "target cgroup removed or replaced",
                )));
            }
            let consumed = collector.consume().map_err(error)?;
            let mut wait = Duration::from_millis(5);
            if let Some(writer) = publisher.as_deref_mut() {
                // Check even between cuts: a failed publication must stop a
                // long-running window promptly, not just at its next deadline.
                let ready = writer.ready()?;
                let elapsed = window.elapsed();
                if elapsed >= interval {
                    if cli.max_sessions.is_some_and(|max| submitted + 1 >= max) {
                        return Ok(());
                    }
                    if ready {
                        window = Instant::now();
                        *last = collector.snapshot().map_err(error)?;
                        writer.submit(Window {
                            facts: collector.take_facts(),
                            snapshot: last.clone(),
                        })?;
                        submitted += 1;
                        continue;
                    }
                    // No queue of sealed windows. Keep consuming into the same
                    // capped window, accounting for excess records as usual.
                } else {
                    wait = wait.min(interval - elapsed);
                }
            }
            if consumed == 0 {
                std::thread::sleep(wait);
            }
        }
    }

    struct Signals(Vec<signal_hook::SigId>);
    impl Drop for Signals {
        fn drop(&mut self) {
            for id in self.0.drain(..) {
                signal_hook::low_level::unregister(id);
            }
        }
    }

    fn error(error: CaptureError) -> MachineError {
        MachineError::new(
            error.code,
            ErrorCategory::Environment,
            error.to_string(),
            error.code != "capture_netns_cookie_unsupported",
            1,
        )
    }
    fn status(path: &Path, snapshot: &CaptureSnapshot) -> Result<(), MachineError> {
        let bytes = serde_json::to_vec(snapshot).map_err(|e| {
            error(CaptureError::new(
                "capture_status_encode_failed",
                e.to_string(),
            ))
        })?;
        silvortex_bounded_io::atomic_write_bounded_private_file(path, &bytes, 128 * 1024).map_err(
            |e| {
                error(CaptureError::new(
                    "capture_status_write_failed",
                    e.to_string(),
                ))
            },
        )
    }

    fn report_final_status(
        mut primary: MachineError,
        path: &Path,
        result: Result<(), MachineError>,
    ) -> MachineError {
        if let Err(secondary) = result
            && secondary.code != primary.code
        {
            primary.message = format!(
                "{}; final capture status at {} was not written [{}]: {}",
                primary.message,
                path.display(),
                secondary.code,
                secondary.message
            );
        }
        primary
    }

    pub(super) fn run(
        cli: &Cli,
        publishes_api: bool,
        start_api: impl FnOnce() -> Result<Option<crate::data_api::ApiService>, MachineError>,
    ) -> Result<i32, MachineError> {
        let options = cli
            .capture
            .options()
            .map_err(|e| error(CaptureError::new("capture_options_invalid", e)))?;
        let binding = cli.dsl_binding()?;
        let config = match binding {
            Some(binding) => SessionConfig::for_binding(binding),
            None => SessionConfig::for_template(gewyvern::template::udp_debug_template()),
        }?;
        // Validate the fixed capture binding once, before attaching or indicating
        // readiness. Clones start with empty ledgers and no frozen window.
        let config = gewyvern::live_capture::session_config(config, &options).map_err(error)?;
        let display_id = (cli.serve && !crate::serve_runtime::raw_bundle_only(cli, publishes_api))
            .then(|| config.template.id.clone());
        let empty_session = RuntimeSession::start(config)?;
        let status_path = cli.capture.status.clone().unwrap_or_else(|| {
            gewyvern::runtime_layout::runtime_layout()
                .state_root
                .join(format!("capture-{}.json", std::process::id()))
        });
        let path_key = |path: &Path| -> Result<std::path::PathBuf, MachineError> {
            let parent = path.parent().ok_or_else(|| {
                error(CaptureError::new(
                    "capture_output_invalid",
                    "output needs a parent directory",
                ))
            })?;
            let name = path.file_name().ok_or_else(|| {
                error(CaptureError::new(
                    "capture_output_invalid",
                    "output needs a file name",
                ))
            })?;
            Ok(std::fs::canonicalize(parent)
                .map_err(|e| {
                    error(CaptureError::new(
                        "capture_output_invalid",
                        format!("output parent must already exist: {e}"),
                    ))
                })?
                .join(name))
        };
        let output_path = cli.out_path.as_deref().ok_or_else(|| {
            error(CaptureError::new(
                "capture_output_invalid",
                "--out is required",
            ))
        })?;
        if path_key(Path::new(output_path))? == path_key(&status_path)? {
            return Err(error(CaptureError::new(
                "capture_output_conflict",
                "capture status and output must be different files",
            )));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut signals = Signals(Vec::new());
        for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
            signals.0.push(
                signal_hook::flag::register(signal, stop.clone()).map_err(|e| error(e.into()))?,
            );
        }
        let catalog = cli.serve.then(|| {
            crate::data_api::CaptureCatalog::bind(
                ProtocolCatalogSnapshot::discover(),
                display_id.as_deref(),
            )
        });
        let _diagnostics = if cli.json {
            JsonDiagnostics::enter().map_err(error)?
        } else {
            None
        };
        let mut collector = Collector::start(options).map_err(error)?;
        let mut last = collector.snapshot().map_err(error)?;
        status(&status_path, &last)?;
        // A listener must not advertise readiness before real BPF attachment.
        let api = match start_api() {
            Ok(api) => api,
            Err(failure) => {
                if let Ok(snapshot) = collector.finish() {
                    last = snapshot;
                }
                last.state = CaptureState::Failed;
                last.incomplete = true;
                return Err(report_final_status(
                    failure,
                    &status_path,
                    status(&status_path, &last),
                ));
            }
        };
        let api_state = api.as_ref().map(crate::data_api::ApiService::state);
        let started = Instant::now();
        let prepare = |mut facts: Vec<FactEnvelope>| {
            let mut session = empty_session.clone();
            // Kernel timestamps may interleave across CPUs; keep deterministic
            // timestamp/ID ordering inside this bounded analysis batch.
            facts.sort_by_key(|fact| (fact.ts, fact.id));
            session.ingest_batch(facts);
            let mut export = match &catalog {
                Some(run) => session.into_export_bundle_with_context(&run.context),
                None => session.into_export_bundle(),
            };
            export.ingest_trust_mode = "unverified-local".into();
            export
        };
        let clock = collector.capture_clock();
        let mut api_persist_error = None;
        let mut emit = |export: &mut ExportBundle, snapshot: &CaptureSnapshot, checkpoint: bool| {
            export.debug_summary.degraded |= snapshot.incomplete;
            export.capture = Some(snapshot.clone());
            let commit = || status(&status_path, snapshot);
            crate::serve_runtime::emit_rendered_with_checkpoint(
                cli,
                || crate::serve_runtime::single_runtime_target_name(export),
                export,
                false,
                api_state,
                crate::serve_runtime::CaptureCommit {
                    checkpoint: if checkpoint { Some(&commit) } else { None },
                    clock: Some(clock),
                    catalog: catalog.as_ref(),
                },
                |err| api_persist_error = Some(err),
            )
        };
        let mut unconfirmed = None;
        let result = (|| -> Result<(), MachineError> {
            let mut publish = |facts, snapshot: &CaptureSnapshot, checkpoint| {
                let mut export = prepare(facts);
                emit(&mut export, snapshot, checkpoint).inspect_err(|_| unconfirmed = Some(export))
            };
            if api_state.is_some() {
                publish(Vec::new(), &last, false)?;
            }
            let mut capture = |writer: Option<&mut pipeline::Publisher<Window>>| {
                let result = collect(cli, &mut collector, &mut last, &stop, started, writer);
                // Detach and drain before waiting for any outstanding write.
                let drained = collector
                    .finish()
                    .map(|snapshot| last = snapshot)
                    .map_err(error);
                result.and(drained)
            };
            if cli.serve {
                pipeline::run(
                    |batch: Window| publish(batch.facts, &batch.snapshot, true),
                    |writer| capture(Some(writer)),
                )?;
            } else {
                capture(None)?;
            }
            // No earlier publication can race this terminal (or the failure
            // recovery below); the worker has acknowledged and joined.
            publish(collector.take_facts(), &last, true)?;
            Ok(())
        })();
        if let Err(mut failure) = result {
            if !last.final_accounted
                && let Ok(snapshot) = collector.finish()
            {
                last = snapshot;
            }
            last.state = CaptureState::Failed;
            last.incomplete = true;
            if api_state.is_some() || failure.code == "capture_status_write_failed" {
                // Keep the unconfirmed window if draining produced no newer facts.
                // Do not merge two windows or charge publication failure as packet loss.
                let tail = collector.take_facts();
                let mut export = match unconfirmed {
                    Some(export) if tail.is_empty() => export,
                    _ => prepare(tail),
                };
                let _ = emit(&mut export, &last, false);
            }
            if let Some(detail) = api_persist_error {
                use crate::runtime_events::EVENT_SNAPSHOT_PERSIST_FAILED;
                failure.message.push_str(&format!(
                    "; final API snapshot persistence failed [{EVENT_SNAPSHOT_PERSIST_FAILED}]: {detail}"
                ));
            }
            return Err(report_final_status(
                failure,
                &status_path,
                status(&status_path, &last),
            ));
        }
        Ok(if last.incomplete { 3 } else { 0 })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn initial_api_publication_does_not_trigger_catch_up_after_stalls() {
            let cut = Instant::now();
            let interval = Duration::from_millis(200);
            let published = cut + Duration::from_millis(36);
            let start = next_window_start(cut, published, interval);
            assert_eq!(start + interval - published, Duration::from_millis(164));
            for duration in [interval, interval * 4 + Duration::from_millis(1)] {
                let resumed = cut + duration;
                assert_eq!(next_window_start(cut, resumed, interval), resumed);
            }
        }

        #[test]
        fn missing_kernel_capability_is_not_a_transient_load_failure() {
            let unsupported = error(CaptureError::new(
                "capture_netns_cookie_unsupported",
                "missing helper",
            ));
            assert!(!unsupported.retryable);
            assert_eq!(unsupported.exit_code, 1);
            assert!(
                error(CaptureError::new(
                    "capture_object_load_failed",
                    "other failure"
                ))
                .retryable
            );
        }

        #[test]
        fn final_status_diagnostic_preserves_primary_exit_contract() {
            let path = Path::new("status.json");
            let export =
                MachineError::new("output_write_failed", ErrorCategory::Io, "export", true, 1);
            let checkpoint = error(CaptureError::new(
                "capture_status_write_failed",
                "read-only",
            ));
            assert_eq!(report_final_status(export.clone(), path, Ok(())), export);
            assert_eq!(
                report_final_status(checkpoint.clone(), path, Err(checkpoint.clone())),
                checkpoint
            );
            let dual = report_final_status(export.clone(), path, Err(checkpoint));
            assert!(dual.message.starts_with("export;"));
            assert!(
                dual.message
                    .contains("status.json was not written [capture_status_write_failed]")
            );
            assert_eq!(
                MachineError {
                    message: export.message.clone(),
                    ..dual
                },
                export
            );
        }
    }
}
