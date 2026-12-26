//! Read-only CLI wiring. Protocol modules own their help, error explanations
//! and text views; the library owns the evidence and assessment.
mod amqp;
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
use preview::{examples, gap_lines, ranked, tcp_counters, verdict};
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
    ($protocol:ident, $label:literal) => {
        report_reader!($protocol, $label, $protocol::explain)
    };
    ($protocol:ident, $label:literal, framed) => {
        report_reader!($protocol, $label, |err| {
            frame_error(
                err,
                $label,
                gewyvern::evidence::$protocol::MAX_REPORT_BYTES,
                $protocol::EXPECTED,
                $protocol::EVENT_ERROR,
            )
        })
    };
    ($protocol:ident, $label:literal, $explain:expr) => {
        Reader {
            name: stringify!($protocol),
            help: $protocol::HELP,
            run: |args| {
                use gewyvern::evidence::$protocol::{MAX_REPORT_BYTES, diagnose};
                let (path, json) = report_args(
                    args,
                    concat!("evidence_", stringify!($protocol), "_options_invalid"),
                    $protocol::HELP,
                )?;
                let raw = read_file(
                    path,
                    MAX_REPORT_BYTES,
                    concat!($label, " report"),
                    concat!("evidence_", stringify!($protocol), "_read_failed"),
                )?;
                let report = diagnose(&raw).map_err(|err| {
                    input(
                        concat!("evidence_", stringify!($protocol), "_report_invalid"),
                        ($explain)(err),
                    )
                })?;
                emit(
                    &report,
                    &report.assessment,
                    json,
                    concat!("evidence_", stringify!($protocol), "_encode_failed"),
                    $protocol::render,
                )
            },
        }
    };
}

const READERS: &[Reader] = &[
    Reader {
        name: "dns",
        help: dns::HELP,
        run: dns::run,
    },
    report_reader!(http, "HTTP"),
    report_reader!(http2, "HTTP/2"),
    report_reader!(grpc, "gRPC"),
    report_reader!(otlp, "OTLP"),
    report_reader!(redis, "Redis"),
    report_reader!(postgres, "PostgreSQL", framed),
    report_reader!(mysql, "MySQL", framed),
    report_reader!(memcached, "Memcached", framed),
    report_reader!(mqtt, "MQTT", framed),
    report_reader!(kafka, "Kafka"),
    report_reader!(amqp, "AMQP"),
    report_reader!(nats, "NATS", framed),
    report_reader!(smtp, "SMTP", framed),
];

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

fn report_args<'a>(
    args: &'a [String],
    code: &'static str,
    help: &'static str,
) -> Result<(&'a str, bool), MachineError> {
    let invalid = || input(code, help);
    let (mut path, mut json) = (None, false);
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
            _ => return Err(invalid()),
        }
    }
    Ok((path.ok_or_else(invalid)?, json))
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
