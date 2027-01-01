//! Read-only CLI wiring. Protocol modules own their help, error explanations
//! and text views; the library owns the evidence and assessment.
mod amqp;
#[path = "../../evidence/catalog.rs"]
mod catalog;
mod dns;
mod grpc;
mod http;
mod http2;
mod kafka;
mod memcached;
mod mqtt;
mod mysql;
mod nats;
mod otlp;
mod postgres;
mod preview;
mod redis;
mod smtp;

use gewyvern::evidence::{Assessment, FramedInputError};
use gewyvern::machine_error::{ErrorCategory, MachineError};
use preview::{comparison, examples, tcp_counters, verdict};
use silvortex_bounded_io::read_bounded_utf8_regular_file;
use std::path::Path;

struct Reader {
    name: &'static str,
    help: &'static str,
    run: fn(&[String]) -> Result<i32, MachineError>,
}

// Keep the public error codes static and bind each renderer to the report
// type produced by the same protocol's decoder.
macro_rules! report_reader {
    ($protocol:ident, custom) => {
        Reader {
            name: stringify!($protocol),
            help: $protocol::HELP,
            run: $protocol::run,
        }
    };
    ($protocol:ident, $label:literal, compare($unsupported:ident) $(, also($flag:literal, $extra:ident))?) => {
        report_reader!(@report $protocol, $label, $protocol::explain, $unsupported $(; $flag, $extra)?)
    };
    ($protocol:ident, $label:literal, framed, compare($unsupported:ident) $(, also($flag:literal, $extra:ident))?) => {
        report_reader!(@report $protocol, $label, |err| {
            frame_error(
                err,
                $label,
                gewyvern::evidence::$protocol::MAX_REPORT_BYTES,
                $protocol::EXPECTED,
                $protocol::EVENT_ERROR,
                concat!("--client-completed" $(, " or ", $flag)?),
            )
        }, $unsupported $(; $flag, $extra)?)
    };
    (@extra) => { None };
    (@extra $flag:literal) => { Some($flag) };
    (@report $protocol:ident, $label:literal, $explain:expr, $unsupported:ident $(; $flag:literal, $extra:ident)?) => {
        Reader {
            name: stringify!($protocol),
            help: $protocol::HELP,
            run: |args| {
                use gewyvern::evidence::$protocol as reader;
                const OPTIONS: &str = concat!("evidence_", stringify!($protocol), "_options_invalid");
                const ENCODE: &str = concat!("evidence_", stringify!($protocol), "_encode_failed");
                let options = report_args(
                    args,
                    OPTIONS,
                    $protocol::HELP,
                    report_reader!(@extra $($flag)?),
                )?;
                let raw = read_file(
                    options.path,
                    reader::MAX_REPORT_BYTES,
                    concat!($label, " report"),
                    concat!("evidence_", stringify!($protocol), "_read_failed"),
                )?;
                let invalid = |err| {
                    let code = match &err {
                        reader::InputError::$unsupported => OPTIONS,
                        _ => concat!("evidence_", stringify!($protocol), "_report_invalid"),
                    };
                    input(code, ($explain)(err))
                };
                let report = match options.client_completed {
                    Some(n) => reader::diagnose_with_client_completed(&raw, n),
                    None => reader::diagnose(&raw),
                }.map_err(invalid)?;
                $(if let Some(n) = options.additional {
                    let checked = reader::$extra(report, n).map_err(invalid)?;
                    return emit(&checked, &checked.report.assessment, options.json, ENCODE, $protocol::render_checked);
                })?
                emit(&report, &report.assessment, options.json, ENCODE, $protocol::render)
            },
        }
    };
}

macro_rules! bind_readers {
    (readers { $($reader:ident ($($cli:tt)*);)+ } policies $policies:tt) => {
        const READERS: &[Reader] = &[$(report_reader!($reader, $($cli)*)),+];
    };
}
catalog::readers!(bind_readers);

pub(super) fn print_help() {
    for (i, reader) in READERS.iter().enumerate() {
        if i != 0 {
            println!();
        }
        println!("{}", reader.help);
    }
}

pub(super) fn run(args: &[String]) -> Result<i32, MachineError> {
    let help = |args: &[String]| matches!(args, [flag] if matches!(flag.as_str(), "-h" | "--help"));
    if help(args) {
        print_help();
        return Ok(0);
    }
    if let Some((command, rest)) = args.split_first()
        && let Some(reader) = READERS.iter().find(|r| r.name == command)
    {
        if help(rest) {
            println!("{}", reader.help);
            return Ok(0);
        }
        return (reader.run)(rest);
    }
    let mut names = String::new();
    for (i, reader) in READERS.iter().enumerate() {
        if i != 0 {
            names.push_str(if i + 1 == READERS.len() { " or " } else { ", " });
        }
        names.push_str(reader.name);
    }
    Err(input(
        "evidence_options_invalid",
        format!("expected gewyvern evidence {names}; see gewyvern evidence --help"),
    ))
}

fn input(code: &'static str, message: impl Into<String>) -> MachineError {
    MachineError::new(code, ErrorCategory::Input, message, false, 2)
}

fn frame_error(
    err: FramedInputError,
    name: &str,
    limit: u64,
    expected: &str,
    event: &str,
    flags: &str,
) -> String {
    match err {
        FramedInputError::TooLarge => format!("{name} report exceeds {limit} bytes"),
        FramedInputError::InvalidReport => expected.to_owned(),
        FramedInputError::InvalidConnection(i) => {
            format!("inconsistent {name} observations at connections[{i}]")
        }
        FramedInputError::InvalidEvent(i, j) => format!("{event} at connections[{i}].events[{j}]"),
        FramedInputError::InconsistentCoverage => format!(
            "inconsistent {name} coverage: check incomplete, counters and connection outcomes"
        ),
        FramedInputError::OrderedTraceRequired => format!(
            "{flags} requires an ordered {name} exchange trace; backend events alone cannot establish request completions"
        ),
    }
}

fn read_file(
    path: &str,
    limit: u64,
    source: &str,
    code: &'static str,
) -> Result<String, MachineError> {
    read_bounded_utf8_regular_file(Path::new(path), limit).map_err(|_| {
        MachineError::new(
            code,
            ErrorCategory::Io,
            format!("cannot read {source}: use a regular non-symlink UTF-8 file of at most {limit} bytes"),
            false,
            2,
        )
    })
}

fn client_count(value: Option<&str>) -> Option<u64> {
    value
        .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))?
        .parse()
        .ok()
}

struct ReportArgs<'a> {
    path: &'a str,
    json: bool,
    client_completed: Option<u64>,
    additional: Option<u64>,
}

fn report_args<'a>(
    args: &'a [String],
    code: &'static str,
    help: &'static str,
    extra_flag: Option<&str>,
) -> Result<ReportArgs<'a>, MachineError> {
    let invalid = || input(code, help);
    let (mut path, mut json, mut client_completed) = (None, false, None);
    let mut additional = None;
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "--json" if !json => json = true,
            "--report" if path.is_none() => {
                path = Some(
                    args.next()
                        .filter(|p| !p.is_empty() && !p.starts_with('-'))
                        .ok_or_else(invalid)?,
                );
            }
            "--client-completed" if client_completed.is_none() => {
                client_completed = Some(client_count(args.next()).ok_or_else(invalid)?);
            }
            _ if extra_flag == Some(arg) && additional.is_none() => {
                additional = Some(client_count(args.next()).ok_or_else(invalid)?);
            }
            _ => return Err(invalid()),
        }
    }
    Ok(ReportArgs {
        path: path.ok_or_else(invalid)?,
        json,
        client_completed,
        additional,
    })
}

fn emit<T: serde::Serialize>(
    report: &T,
    assessment: &Assessment,
    json: bool,
    encode_error: &'static str,
    render: fn(&T),
) -> Result<i32, MachineError> {
    if json {
        let output = serde_json::to_string(report).map_err(|_| {
            MachineError::new(
                encode_error,
                ErrorCategory::Internal,
                "could not encode the evidence report",
                false,
                1,
            )
        })?;
        println!("{output}");
    } else {
        render(report);
    }
    Ok(if *assessment == Assessment::Observed {
        0
    } else {
        3
    })
}
