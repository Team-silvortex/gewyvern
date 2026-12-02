use crate::certificate_state_cli::{
    run_certificate_state_command, validate_certificate_state_command,
};
use crate::cli::Cli;
use crate::external_analysis::set_external_analysis_config;
use crate::runtime_config::{
    CURRENT_RUNTIME_CONFIG_SCHEMA_VERSION, RuntimeConfigFile, apply_runtime_path_overrides,
    load_runtime_config,
};
use crate::runtime_events::{EVENT_RUNTIME_CONFIG_LOADED, EVENT_RUNTIME_ROOTS_PREPARED};
use crate::runtime_logging::{init_runtime_logger, log_info_event};
use gewyvern::machine_error::{ErrorCategory, MachineError};
use gewyvern::runtime_layout::runtime_layout;
use std::path::PathBuf;

pub(crate) enum BootstrapOutcome {
    Ready(Box<Cli>),
    Completed(i32),
}

pub(crate) fn bootstrap_cli(args: Vec<String>) -> Result<BootstrapOutcome, MachineError> {
    let runtime_config = load_runtime_config().map_err(|message| {
        MachineError::new(
            "runtime_config_load_failed",
            ErrorCategory::Configuration,
            message,
            false,
            2,
        )
    })?;

    if args.first().map(String::as_str) == Some("certificate-state") {
        let command_args = &args[1..];
        validate_certificate_state_command(command_args).map_err(|message| {
            MachineError::new(
                "certificate_state_cli_invalid",
                ErrorCategory::Input,
                message,
                false,
                2,
            )
        })?;
        prepare_runtime(&runtime_config)?;
        let output = run_certificate_state_command(command_args).map_err(|message| {
            MachineError::new(
                "certificate_state_command_failed",
                ErrorCategory::Runtime,
                message,
                true,
                1,
            )
        })?;
        if !output.is_empty() {
            println!("{output}");
        }
        return Ok(BootstrapOutcome::Completed(0));
    }

    // Parse and validate the complete CLI before creating roots.
    let cli =
        Cli::from_args_with_defaults(args, runtime_config.defaults.clone()).map_err(|message| {
            MachineError::new("cli_invalid", ErrorCategory::Input, message, false, 2)
        })?;
    let created_roots = prepare_runtime(&runtime_config)?;
    initialize_runtime_logging(&cli)?;
    log_runtime_bootstrap(&runtime_config, &created_roots);
    set_external_analysis_config(cli.external_analysis_config());
    Ok(BootstrapOutcome::Ready(Box::new(cli)))
}

fn prepare_runtime(config: &RuntimeConfigFile) -> Result<Vec<PathBuf>, MachineError> {
    apply_runtime_path_overrides(config).map_err(path_override_error)?;
    runtime_layout()
        .prepare_directories()
        .map_err(runtime_layout_error)
}

fn path_override_error(message: String) -> MachineError {
    MachineError::new(
        "runtime_path_override_failed",
        ErrorCategory::Configuration,
        message,
        false,
        2,
    )
}

fn runtime_layout_error(message: String) -> MachineError {
    MachineError::new(
        "runtime_layout_prepare_failed",
        ErrorCategory::Io,
        message,
        true,
        2,
    )
}

fn initialize_runtime_logging(cli: &Cli) -> Result<(), MachineError> {
    let mut logging_config = cli.logging_config();
    if cli.json {
        // Keep stderr as one parseable machine-error envelope in JSON mode.
        logging_config.log_to_stderr = false;
    }
    if logging_config.log_file.is_none() {
        logging_config.log_file = Some(gewyvern::runtime_layout::default_runtime_log_path());
    }
    init_runtime_logger(logging_config).map_err(|message| {
        MachineError::new(
            "runtime_logging_init_failed",
            ErrorCategory::Io,
            message,
            true,
            2,
        )
    })
}

fn log_runtime_bootstrap(runtime_config: &RuntimeConfigFile, created_roots: &[PathBuf]) {
    if let Some(path) = runtime_config.source_path.as_ref() {
        log_info_event(
            "config",
            EVENT_RUNTIME_CONFIG_LOADED,
            &[
                ("path", path.display().to_string()),
                (
                    "schema_version",
                    CURRENT_RUNTIME_CONFIG_SCHEMA_VERSION.to_string(),
                ),
                ("schema_status", "current".into()),
            ],
            "loaded runtime config",
        );
    }
    if !created_roots.is_empty() {
        log_info_event(
            "startup",
            EVENT_RUNTIME_ROOTS_PREPARED,
            &[(
                "roots",
                created_roots
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            )],
            "prepared runtime roots",
        );
    }
}
