use super::{ErrorCategory, MachineError};
use std::path::PathBuf;

#[cfg(any(target_os = "linux", test))]
#[path = "http_timing_summary.rs"]
mod timing_summary;

pub(super) const HELP: &str = "gewyvern capture-http-status --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--response-sequence | --request-timing [--rolling]] [--json]\n  Linux IPv4 loopback only. JSON: first HTTP/1.1 response status per new connection, never headers or body. --response-sequence reports up to 32 framed statuses per socket (no HEAD). --request-timing observes both directions for GET, HEAD, POST, PUT, PATCH, DELETE and OPTIONS (path or OPTIONS *), pairing interim and final statuses in order; final TTFB starts at request completion. Reports request and response header/body durations in ns; reuse_idle_ns is null for first or overlapping requests. timing_summary: nearest-rank P50/P95/P99 and slowest request per phase and total (completed only; total excludes idle). Global and by_method summaries include by_status (503) and by_status_class (5xx). Each group's phase_attribution separates observed durations from a >50% time-share inference for the slowest request and totals >= P95; not a root cause. For open sockets, open_state reports phases and optional quiet_ns since the last HTTP payload in either direction, not a timeout. Incomplete uploads report upload_progress separately from completed requests. Optional pending_signal describes observed close/reset, an open wait or early error headers, not an inferred application timeout. 8 frames per direction including interim responses, no URLs. Optional --rolling retires oldest completed pairs only; timing_summary percentiles cover retained samples. lifetime_summary covers observed completions, with inclusive P50/P95/P99 ranges and exact slowest times per phase and total, plus totals by method and status class. Its by_status counts final codes without per-code latency estimates. socket_transaction_index is absolute on this socket. first_transaction_index is the socket offset of transactions[0]. Both detailed modes can report body_progress for incomplete response bodies; chunk_remaining_bytes applies only to the current chunk. Content-Length, chunked, bodyless or close-delimited (server FIN required); no CONNECT, upgrades or stacked transfer codings. 64 connections maximum; exit 3 means incomplete.";

pub(super) const REDIS_HELP: &str = "gewyvern capture-redis-resp --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--request-timing] [--json]\n  Linux IPv4 loopback only. JSON: ordered RESP2 reply types, lengths and array error counts, no keys or values; no commands by default. Optional --request-timing reports allowlisted command classes and elapsed time only for isolated serial requests (8/socket); otherwise timing is unavailable. 64 connections, 32 replies each, up to two array levels; exit 3 means incomplete.";
#[derive(Clone, Copy)]
pub(super) enum Mode {
    Http,
    Http2,
    Redis,
    Postgres,
    Memcached,
    Mysql,
    Mqtt,
    Nats,
    DnsTcp,
    Smtp,
}
pub(super) const SMTP_HELP: &str = "gewyvern capture-smtp --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--json]\n  Linux IPv4 loopback, bounded serial plaintext SMTP DATA. Distinguishes 354 readiness from the reply after the terminating dot; no addresses, text or bodies. No AUTH, TLS or PIPELINING; incomplete observations exit 3.";
pub(super) const DNS_TCP_HELP: &str = "gewyvern capture-dns-tcp --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--json]\n  Linux IPv4 loopback, plaintext single-question DNS/TCP frames per direction. ID, length, numeric question type/class, TC and header RCODE; no names, answers or inferred UDP fallback. 24 frames/direction; exit 3 means incomplete.";
pub(super) const NATS_HELP: &str = "gewyvern capture-nats --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--json]\n  Linux IPv4 loopback, plaintext Core NATS MSG/HMSG deliveries. JSON: header and payload lengths only; no subjects, subscription IDs, header text or payloads. 32 messages/socket; incomplete observations exit 3.";
pub(super) const HTTP2_HELP: &str = "gewyvern capture-http2 --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--client-resets] [--push-settings | --stream-flow] [--json]\n  Linux IPv4 loopback, plaintext prior-knowledge HTTP/2. Server END_STREAM, RST_STREAM, PUSH_PROMISE and GOAWAY. WINDOW_UPDATE counts and credit increments are separate for connection and streams. DATA totals distinguish body bytes from padding overhead. --client-resets adds client resets, credit and DATA totals; --push-settings also correlates promises with acknowledged ENABLE_PUSH settings (16 client SETTINGS frames). --stream-flow traces bidirectional DATA and WINDOW_UPDATE by stream ID in wire order per direction (0 = connection credit); DATA end_stream is inline. It also reports SETTINGS_INITIAL_WINDOW_SIZE advertisements and their signed changes, not connection grants. No window balances, header fields or content. 24 events/direction; exit 3 means incomplete.";
pub(super) const MQTT_HELP: &str = "gewyvern capture-mqtt --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--json]\n  Linux IPv4 loopback, plaintext MQTT 3.1.1 broker frames. JSON: session-present, QoS acknowledgements, packet IDs and publish lengths; no topics or payloads. 32 events/socket; exit 3 means incomplete.";
pub(super) const MYSQL_HELP: &str = "gewyvern capture-mysql --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--json]\n  Linux IPv4 loopback, plaintext direct-auth classic MySQL: one-column text rows and legacy EOF. Reports error phase, number and SQLSTATE bucket; no SQL or values. 32 events per socket; exit 3 means incomplete.";
pub(super) const MC_HELP: &str = "gewyvern capture-memcached --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--json]\n  Linux IPv4 loopback, classic binary replies only. JSON: operation, status and hit length; no keys or values. 64 connections, 32 replies each; exit 3 means incomplete.";
pub(super) const PG_HELP: &str = "gewyvern capture-postgres --capture-cgroup <absolute-client-cgroup-v2> --capture-tcp-port <port> --capture-seconds <1..300> [--json]\n  Plaintext PostgreSQL v3 simple-query backend frames on Linux IPv4 loopback. JSON: rows, ready states and error buckets; no SQL or values. 64 connections, 32 events each; exit 3 means incomplete.";
impl Mode {
    fn help(self) -> &'static str {
        match self {
            Self::Http => HELP,
            Self::Http2 => HTTP2_HELP,
            Self::Redis => REDIS_HELP,
            Self::Postgres => PG_HELP,
            Self::Memcached => MC_HELP,
            Self::Mysql => MYSQL_HELP,
            Self::Mqtt => MQTT_HELP,
            Self::Nats => NATS_HELP,
            Self::DnsTcp => DNS_TCP_HELP,
            Self::Smtp => SMTP_HELP,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Detail {
    Server,
    ResponseSequence,
    RequestTiming,
    RollingTiming,
    Resets,
    PushSettings,
    StreamFlow,
}

fn options(mode: Mode, args: &[String]) -> Result<(PathBuf, u16, u32, Detail), MachineError> {
    let invalid = || {
        MachineError::new(
            match mode {
                Mode::Http => "http_status_options_invalid",
                Mode::Http2 => "http2_options_invalid",
                Mode::Redis => "redis_resp_options_invalid",
                Mode::Postgres => "postgres_options_invalid",
                Mode::Memcached => "memcached_options_invalid",
                Mode::Mysql => "mysql_options_invalid",
                Mode::Mqtt => "mqtt_options_invalid",
                Mode::Nats => "nats_options_invalid",
                Mode::DnsTcp => "dns_tcp_options_invalid",
                Mode::Smtp => "smtp_options_invalid",
            },
            ErrorCategory::Input,
            mode.help(),
            false,
            2,
        )
    };
    let (mut scope, mut port, mut seconds, mut json) = (None, None, None, false);
    let mut iter = args.iter();
    let mut client_resets = false;
    let mut push_settings = false;
    let mut stream_flow = false;
    let mut request_timing = false;
    let mut rolling = false;
    let mut response_sequence = false;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--capture-cgroup" if scope.is_none() => {
                scope = Some(PathBuf::from(iter.next().ok_or_else(invalid)?))
            }
            "--capture-tcp-port" if port.is_none() => {
                port = Some(
                    iter.next()
                        .and_then(|v| v.parse::<u16>().ok())
                        .filter(|v| *v > 0)
                        .ok_or_else(invalid)?,
                )
            }
            "--capture-seconds" if seconds.is_none() => {
                seconds = Some(
                    iter.next()
                        .and_then(|v| v.parse::<u32>().ok())
                        .filter(|v| (1..=300).contains(v))
                        .ok_or_else(invalid)?,
                )
            }
            "--json" if !json => json = true,
            "--rolling" if matches!(mode, Mode::Http) && !rolling => rolling = true,
            "--response-sequence"
                if matches!(mode, Mode::Http) && !response_sequence && !request_timing =>
            {
                response_sequence = true
            }
            "--request-timing"
                if matches!(mode, Mode::Redis | Mode::Http)
                    && !request_timing
                    && !response_sequence =>
            {
                request_timing = true
            }
            "--client-resets" if matches!(mode, Mode::Http2) && !client_resets => {
                client_resets = true
            }
            "--push-settings" if matches!(mode, Mode::Http2) && !push_settings && !stream_flow => {
                push_settings = true
            }
            "--stream-flow" if matches!(mode, Mode::Http2) && !stream_flow && !push_settings => {
                stream_flow = true
            }
            _ => return Err(invalid()),
        }
    }
    if rolling && !request_timing {
        return Err(invalid());
    }
    Ok((
        scope.filter(|v| v.is_absolute()).ok_or_else(invalid)?,
        port.ok_or_else(invalid)?,
        seconds.ok_or_else(invalid)?,
        if response_sequence {
            Detail::ResponseSequence
        } else if rolling {
            Detail::RollingTiming
        } else if request_timing {
            Detail::RequestTiming
        } else if stream_flow {
            Detail::StreamFlow
        } else if push_settings {
            Detail::PushSettings
        } else if client_resets {
            Detail::Resets
        } else {
            Detail::Server
        },
    ))
}

pub(super) fn run(mode: Mode, args: &[String]) -> Result<i32, MachineError> {
    if matches!(args, [x] if x == "--help" || x == "-h") {
        println!("{}", mode.help());
        return Ok(0);
    }
    let opts = options(mode, args)?;
    #[cfg(target_os = "linux")]
    {
        use std::sync::{Arc, atomic::AtomicBool};
        let stop = Arc::new(AtomicBool::new(false));
        let signals = [libc::SIGINT, libc::SIGTERM]
            .map(|s| signal_hook::flag::register(s, Arc::clone(&stop)));
        let result = (|| {
            for signal in &signals {
                if let Err(e) = signal {
                    return Err(MachineError::new(
                        "capture_signal_failed",
                        ErrorCategory::Environment,
                        e.to_string(),
                        false,
                        1,
                    ));
                }
            }
            use gewyvern::live_capture::{observe_http_status, observe_redis_resp};
            let (report, incomplete) = match mode {
                Mode::Http2 if opts.3 == Detail::StreamFlow => {
                    gewyvern::live_capture::observe_http2_stream_flow(
                        &opts.0,
                        opts.1,
                        opts.2,
                        &stop,
                        || eprintln!("capture-http2: ready"),
                    )
                }
                Mode::Http2 if opts.3 == Detail::PushSettings => {
                    gewyvern::live_capture::observe_http2_push_settings(
                        &opts.0,
                        opts.1,
                        opts.2,
                        &stop,
                        || eprintln!("capture-http2: ready"),
                    )
                }
                Mode::Http2 if opts.3 == Detail::Resets => {
                    gewyvern::live_capture::observe_http2_with_client_resets(
                        &opts.0,
                        opts.1,
                        opts.2,
                        &stop,
                        || eprintln!("capture-http2: ready"),
                    )
                }
                Mode::Http2 => {
                    gewyvern::live_capture::observe_http2(&opts.0, opts.1, opts.2, &stop, || {
                        eprintln!("capture-http2: ready")
                    })
                }
                Mode::Smtp => {
                    gewyvern::live_capture::observe_smtp(&opts.0, opts.1, opts.2, &stop, || {
                        eprintln!("capture-smtp: ready")
                    })
                }
                Mode::DnsTcp => {
                    gewyvern::live_capture::observe_dns_tcp(&opts.0, opts.1, opts.2, &stop, || {
                        eprintln!("capture-dns-tcp: ready")
                    })
                }
                Mode::Nats => {
                    gewyvern::live_capture::observe_nats(&opts.0, opts.1, opts.2, &stop, || {
                        eprintln!("capture-nats: ready")
                    })
                }
                Mode::Mqtt => {
                    gewyvern::live_capture::observe_mqtt(&opts.0, opts.1, opts.2, &stop, || {
                        eprintln!("capture-mqtt: ready")
                    })
                }
                Mode::Mysql => {
                    gewyvern::live_capture::observe_mysql(&opts.0, opts.1, opts.2, &stop, || {
                        eprintln!("capture-mysql: ready")
                    })
                }
                Mode::Memcached => gewyvern::live_capture::observe_memcached(
                    &opts.0,
                    opts.1,
                    opts.2,
                    &stop,
                    || eprintln!("capture-memcached: ready"),
                ),
                Mode::Http if matches!(opts.3, Detail::RequestTiming | Detail::RollingTiming) => {
                    let observe = if opts.3 == Detail::RollingTiming {
                        gewyvern::live_capture::observe_http_rolling_timing
                    } else {
                        gewyvern::live_capture::observe_http_request_timing
                    };
                    observe(&opts.0, opts.1, opts.2, &stop, || {
                        eprintln!("capture-http-status: ready")
                    })
                    .map(|(mut report, incomplete)| {
                        report["timing_summary"] = timing_summary::summarize(&report);
                        (report, incomplete)
                    })
                }
                Mode::Http if opts.3 == Detail::ResponseSequence => {
                    gewyvern::live_capture::observe_http_response_sequence(
                        &opts.0,
                        opts.1,
                        opts.2,
                        &stop,
                        || eprintln!("capture-http-status: ready"),
                    )
                }
                Mode::Http => observe_http_status(&opts.0, opts.1, opts.2, &stop, || {
                    eprintln!("capture-http-status: ready")
                }),
                Mode::Redis if opts.3 == Detail::RequestTiming => {
                    gewyvern::live_capture::observe_redis_resp_timed(
                        &opts.0,
                        opts.1,
                        opts.2,
                        &stop,
                        || eprintln!("capture-redis-resp: ready"),
                    )
                }
                Mode::Redis => observe_redis_resp(&opts.0, opts.1, opts.2, &stop, || {
                    eprintln!("capture-redis-resp: ready")
                }),
                Mode::Postgres => {
                    gewyvern::live_capture::observe_postgres(&opts.0, opts.1, opts.2, &stop, || {
                        eprintln!("capture-postgres: ready")
                    })
                }
            }
            .map_err(|e| {
                MachineError::new(e.code, ErrorCategory::Environment, e.detail, true, 1)
            })?;
            println!("{report}");
            Ok(if incomplete { 3 } else { 0 })
        })();
        for id in signals.into_iter().flatten() {
            signal_hook::low_level::unregister(id);
        }
        result
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = opts;
        Err(MachineError::new(
            "capture_platform_unsupported",
            ErrorCategory::Environment,
            "TCP response capture requires Linux",
            false,
            2,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn response_sequence_is_explicit_and_http11_only() {
        let mut args: Vec<_> = "--capture-cgroup /test --capture-seconds 1 --capture-tcp-port 8080"
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        assert_eq!(options(Mode::Http, &args).unwrap().3, Detail::Server);
        args.push("--response-sequence".into());
        assert_eq!(
            options(Mode::Http, &args).unwrap().3,
            Detail::ResponseSequence
        );
        for mode in [Mode::Http2, Mode::Redis, Mode::DnsTcp] {
            assert!(options(mode, &args).is_err());
        }
        args.push("--response-sequence".into());
        assert!(options(Mode::Http, &args).is_err());
    }

    #[test]
    fn client_resets_is_explicit_and_http2_only() {
        let mut args: Vec<String> =
            "--capture-cgroup /test --capture-seconds 1 --capture-tcp-port 8080"
                .split_whitespace()
                .map(str::to_owned)
                .collect();
        assert_eq!(options(Mode::Http2, &args).unwrap().3, Detail::Server);
        let mut flow = args.clone();
        flow.push("--stream-flow".into());
        assert_eq!(options(Mode::Http2, &flow).unwrap().3, Detail::StreamFlow);
        assert!(options(Mode::Redis, &flow).is_err());
        for other in ["--stream-flow", "--push-settings"] {
            let mut invalid = flow.clone();
            invalid.push(other.into());
            assert!(options(Mode::Http2, &invalid).is_err());
        }
        let mut settings = args.clone();
        settings.push("--push-settings".into());
        assert_eq!(
            options(Mode::Http2, &settings).unwrap().3,
            Detail::PushSettings
        );
        assert!(options(Mode::Redis, &settings).is_err());
        settings.push("--client-resets".into());
        assert_eq!(
            options(Mode::Http2, &settings).unwrap().3,
            Detail::PushSettings
        );
        settings.push("--push-settings".into());
        assert!(options(Mode::Http2, &settings).is_err());
        args.push("--client-resets".into());
        assert_eq!(options(Mode::Http2, &args).unwrap().3, Detail::Resets);
        assert!(options(Mode::Http, &args).is_err());
        args.push("--client-resets".into());
        assert!(options(Mode::Http2, &args).is_err());
    }
    #[test]
    fn requires_explicit_scope_port_and_bounded_duration() {
        let parse = |s: &str| {
            options(
                Mode::Http,
                &s.split_whitespace().map(str::to_owned).collect::<Vec<_>>(),
            )
        };
        let base =
            "--capture-seconds 3 --capture-cgroup /sys/fs/cgroup/private --capture-tcp-port 8080";
        assert_eq!(parse(base).unwrap().1, 8080);
        for bad in [
            base.replace("/sys/fs/cgroup/private", "relative"),
            base.replace("8080", "0"),
            base.replace("seconds 3", "seconds 301"),
            format!("{base} --capture-seconds 4"),
            format!("{base} --serve"),
            "--json".into(),
        ] {
            assert!(parse(&bad).is_err());
        }
    }
    #[test]
    fn rolling_requires_explicit_http_timing_in_either_order() {
        let mut args: Vec<_> =
            "--capture-cgroup /test --capture-seconds 1 --capture-tcp-port 8080 --rolling"
                .split_whitespace()
                .map(str::to_owned)
                .collect();
        assert!(options(Mode::Http, &args).is_err());
        args.push("--response-sequence".into());
        assert!(options(Mode::Http, &args).is_err());
        args.pop();
        args.push("--request-timing".into());
        assert_eq!(options(Mode::Http, &args).unwrap().3, Detail::RollingTiming);
        assert!(options(Mode::Redis, &args).is_err());
        args.swap(6, 7);
        assert_eq!(options(Mode::Http, &args).unwrap().3, Detail::RollingTiming);
        args.push("--rolling".into());
        assert!(options(Mode::Http, &args).is_err());
    }

    #[test]
    fn request_timing_is_explicit_and_only_for_redis_or_http11() {
        let mut args: Vec<_> = "--capture-cgroup /test --capture-seconds 1 --capture-tcp-port 6379"
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        assert_eq!(options(Mode::Redis, &args).unwrap().3, Detail::Server);
        args.push("--request-timing".into());
        assert_eq!(
            options(Mode::Redis, &args).unwrap().3,
            Detail::RequestTiming
        );
        assert!(options(Mode::Http2, &args).is_err());
        assert_eq!(options(Mode::Http, &args).unwrap().3, Detail::RequestTiming);
        let mut combined = args.clone();
        combined.push("--response-sequence".into());
        assert!(options(Mode::Http, &combined).is_err());
        let n = combined.len();
        combined.swap(n - 1, n - 2);
        assert!(options(Mode::Http, &combined).is_err());
        args.push("--request-timing".into());
        assert!(options(Mode::Http, &args).is_err());
        assert!(options(Mode::Redis, &args).is_err());
    }
}
