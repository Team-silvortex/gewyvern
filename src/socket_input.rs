use crate::export::{ExportBundle, ExportError, fact_from_json};
use crate::ledger::FactEnvelope;
use crate::runtime::{RuntimeError, RuntimeSession, SessionConfig};
use crate::template::{Template, TemplateBinding};
use std::io::ErrorKind;
use std::io::{BufRead, BufReader, Read};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

#[cfg(target_family = "unix")]
mod unix_socket;

pub const MAX_FACT_LINE_BYTES: usize = 64 * 1024;
const MAX_FACT_COUNT: usize = 100_000;
const SOCKET_ACCEPT_TIMEOUT: Duration = Duration::from_secs(5);
const SOCKET_READ_TIMEOUT: Duration = Duration::from_secs(5);
const SOCKET_ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(25);

#[derive(Debug)]
pub enum SocketInputError {
    UnsupportedPlatform,
    BindFailed(String),
    AcceptFailed(String),
    ReadFailed(String),
    LimitExceeded(String),
    ParseFailed(ExportError),
    Runtime(RuntimeError),
}

impl SocketInputError {
    pub fn is_accept_timeout(&self) -> bool {
        matches!(
            self,
            Self::AcceptFailed(message) if message.contains("timed out waiting")
        )
    }
}

#[cfg(target_family = "unix")]
pub fn run_unix_socket_session(
    socket_path: &str,
    template: Template,
) -> Result<ExportBundle, SocketInputError> {
    unix_socket::with_listener(socket_path, |listener| {
        run_unix_socket_session_on_listener(listener, template)
    })
}

#[cfg(target_family = "unix")]
pub fn run_unix_socket_session_with_binding(
    socket_path: &str,
    binding: TemplateBinding,
) -> Result<ExportBundle, SocketInputError> {
    unix_socket::with_listener(socket_path, |listener| {
        run_unix_socket_session_on_listener_with_binding(listener, binding)
    })
}

#[cfg(target_family = "unix")]
pub fn remove_unix_socket_file(socket_path: &str) -> Result<(), SocketInputError> {
    use std::fs;
    use std::os::unix::fs::FileTypeExt;

    match fs::symlink_metadata(socket_path) {
        Ok(metadata) if metadata.file_type().is_socket() => fs::remove_file(socket_path)
            .map_err(|err| SocketInputError::BindFailed(err.to_string())),
        Ok(_) => Err(SocketInputError::BindFailed(format!(
            "refusing to remove non-socket path '{}'",
            socket_path
        ))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(SocketInputError::BindFailed(err.to_string())),
    }
}

#[cfg(target_family = "unix")]
pub fn bind_unix_socket_listener(
    socket_path: &str,
) -> Result<std::os::unix::net::UnixListener, SocketInputError> {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    let listener = UnixListener::bind(socket_path)
        .map_err(|err| SocketInputError::BindFailed(err.to_string()))?;
    fs::set_permissions(socket_path, fs::Permissions::from_mode(0o600))
        .map_err(|err| SocketInputError::BindFailed(err.to_string()))?;
    Ok(listener)
}

#[cfg(target_family = "unix")]
pub fn run_unix_socket_session_on_listener(
    listener: &std::os::unix::net::UnixListener,
    template: Template,
) -> Result<ExportBundle, SocketInputError> {
    let facts = collect_unix_socket_facts_on_listener(listener)?;
    run_facts_session(
        facts,
        SessionConfig::for_template(template).map_err(SocketInputError::Runtime)?,
    )
}

#[cfg(target_family = "unix")]
pub fn run_unix_socket_session_on_listener_with_binding(
    listener: &std::os::unix::net::UnixListener,
    binding: TemplateBinding,
) -> Result<ExportBundle, SocketInputError> {
    let facts = collect_unix_socket_facts_on_listener(listener)?;
    run_facts_session(
        facts,
        SessionConfig::for_binding(binding).map_err(SocketInputError::Runtime)?,
    )
}

#[cfg(target_family = "unix")]
pub fn collect_unix_socket_facts(socket_path: &str) -> Result<Vec<FactEnvelope>, SocketInputError> {
    unix_socket::with_listener(socket_path, collect_unix_socket_facts_on_listener)
}

#[cfg(target_family = "unix")]
pub fn collect_unix_socket_facts_on_listener(
    listener: &std::os::unix::net::UnixListener,
) -> Result<Vec<FactEnvelope>, SocketInputError> {
    let stream = accept_unix_stream_with_timeout(listener, SOCKET_ACCEPT_TIMEOUT)?;
    // A BSD accept can inherit O_NONBLOCK. On Darwin a client that closed
    // before accept can leave readable bytes but reject SO_RCVTIMEO. In
    // that case only drain queued data, never make an unbounded read.
    match stream.set_read_timeout(Some(SOCKET_READ_TIMEOUT)) {
        Ok(()) => stream.set_nonblocking(false),
        #[cfg(target_vendor = "apple")]
        Err(err) if err.kind() == ErrorKind::InvalidInput => stream.set_nonblocking(true),
        Err(err) => Err(err),
    }
    .map_err(|err| SocketInputError::ReadFailed(err.to_string()))?;
    collect_stream_facts(BufReader::new(stream))
}

pub fn run_tcp_socket_session(
    bind_addr: &str,
    template: Template,
) -> Result<ExportBundle, SocketInputError> {
    let listener = TcpListener::bind(bind_addr)
        .map_err(|err| SocketInputError::BindFailed(err.to_string()))?;
    run_tcp_socket_session_on_listener(&listener, template)
}

pub fn run_tcp_socket_session_with_binding(
    bind_addr: &str,
    binding: TemplateBinding,
) -> Result<ExportBundle, SocketInputError> {
    let listener = TcpListener::bind(bind_addr)
        .map_err(|err| SocketInputError::BindFailed(err.to_string()))?;
    run_tcp_socket_session_on_listener_with_binding(&listener, binding)
}

pub fn run_tcp_socket_session_on_listener(
    listener: &TcpListener,
    template: Template,
) -> Result<ExportBundle, SocketInputError> {
    let facts = collect_tcp_socket_facts_on_listener(listener)?;
    run_facts_session(
        facts,
        SessionConfig::for_template(template).map_err(SocketInputError::Runtime)?,
    )
}

pub fn run_tcp_socket_session_on_listener_with_binding(
    listener: &TcpListener,
    binding: TemplateBinding,
) -> Result<ExportBundle, SocketInputError> {
    let facts = collect_tcp_socket_facts_on_listener(listener)?;
    run_facts_session(
        facts,
        SessionConfig::for_binding(binding).map_err(SocketInputError::Runtime)?,
    )
}

pub fn collect_tcp_socket_facts(bind_addr: &str) -> Result<Vec<FactEnvelope>, SocketInputError> {
    let listener = TcpListener::bind(bind_addr)
        .map_err(|err| SocketInputError::BindFailed(err.to_string()))?;
    collect_tcp_socket_facts_on_listener(&listener)
}

pub fn collect_tcp_socket_facts_on_listener(
    listener: &TcpListener,
) -> Result<Vec<FactEnvelope>, SocketInputError> {
    let stream = accept_tcp_stream_with_timeout(listener, SOCKET_ACCEPT_TIMEOUT)?;
    stream
        .set_nonblocking(false)
        .and_then(|()| stream.set_read_timeout(Some(SOCKET_READ_TIMEOUT)))
        .map_err(|err| SocketInputError::ReadFailed(err.to_string()))?;
    collect_stream_facts(BufReader::new(stream))
}

#[cfg(test)]
fn run_stream_session<R: Read>(
    reader: BufReader<R>,
    config: SessionConfig,
) -> Result<ExportBundle, SocketInputError> {
    let facts = collect_stream_facts(reader)?;
    run_facts_session(facts, config)
}

fn run_facts_session(
    facts: Vec<FactEnvelope>,
    config: SessionConfig,
) -> Result<ExportBundle, SocketInputError> {
    let mut session = RuntimeSession::start(config).map_err(SocketInputError::Runtime)?;
    let window_end = facts
        .iter()
        .map(|fact| fact.ts)
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH);

    for fact in facts {
        session.ingest(fact);
    }
    session.freeze(window_end);
    Ok(session.into_export_bundle())
}

fn collect_stream_facts<R: Read>(
    reader: BufReader<R>,
) -> Result<Vec<FactEnvelope>, SocketInputError> {
    let mut line = Vec::new();
    let mut fact_count = 0usize;
    let mut facts = Vec::new();

    let mut reader = reader;
    loop {
        line.clear();
        let read = read_capped_line(&mut reader, &mut line)?;
        if read == 0 {
            break;
        }
        let line = std::str::from_utf8(&line).map_err(|_| {
            SocketInputError::ParseFailed(ExportError::InvalidValue(
                "fact line must be utf-8".into(),
            ))
        })?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        fact_count += 1;
        if fact_count > MAX_FACT_COUNT {
            return Err(SocketInputError::LimitExceeded(format!(
                "fact count exceeded {} records",
                MAX_FACT_COUNT
            )));
        }
        let fact = fact_from_json(trimmed).map_err(SocketInputError::ParseFailed)?;
        facts.push(fact);
    }
    Ok(facts)
}

fn accept_tcp_stream_with_timeout(
    listener: &TcpListener,
    timeout: Duration,
) -> Result<std::net::TcpStream, SocketInputError> {
    listener
        .set_nonblocking(true)
        .map_err(|err| SocketInputError::AcceptFailed(err.to_string()))?;
    let deadline = Instant::now() + timeout;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = listener.set_nonblocking(false);
                return Ok(stream);
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    let _ = listener.set_nonblocking(false);
                    return Err(SocketInputError::AcceptFailed(format!(
                        "timed out waiting {}s for socket client",
                        timeout.as_secs().max(1)
                    )));
                }
                thread::sleep(SOCKET_ACCEPT_POLL_INTERVAL);
            }
            Err(err) => {
                let _ = listener.set_nonblocking(false);
                return Err(SocketInputError::AcceptFailed(err.to_string()));
            }
        }
    }
}

#[cfg(target_family = "unix")]
fn accept_unix_stream_with_timeout(
    listener: &std::os::unix::net::UnixListener,
    timeout: Duration,
) -> Result<std::os::unix::net::UnixStream, SocketInputError> {
    listener
        .set_nonblocking(true)
        .map_err(|err| SocketInputError::AcceptFailed(err.to_string()))?;
    let deadline = Instant::now() + timeout;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = listener.set_nonblocking(false);
                return Ok(stream);
            }
            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    let _ = listener.set_nonblocking(false);
                    return Err(SocketInputError::AcceptFailed(format!(
                        "timed out waiting {}s for unix socket client",
                        timeout.as_secs().max(1)
                    )));
                }
                thread::sleep(SOCKET_ACCEPT_POLL_INTERVAL);
            }
            Err(err) => {
                let _ = listener.set_nonblocking(false);
                return Err(SocketInputError::AcceptFailed(err.to_string()));
            }
        }
    }
}

fn read_capped_line<R: BufRead>(
    reader: &mut R,
    output: &mut Vec<u8>,
) -> Result<usize, SocketInputError> {
    let mut total = 0usize;
    loop {
        let available = reader
            .fill_buf()
            .map_err(|err| SocketInputError::ReadFailed(err.to_string()))?;
        if available.is_empty() {
            return Ok(total);
        }
        let newline_pos = available.iter().position(|byte| *byte == b'\n');
        let take = newline_pos
            .map(|index| index + 1)
            .unwrap_or(available.len());
        if total + take > MAX_FACT_LINE_BYTES {
            return Err(SocketInputError::LimitExceeded(format!(
                "fact line exceeded {} bytes",
                MAX_FACT_LINE_BYTES
            )));
        }
        output.extend_from_slice(&available[..take]);
        reader.consume(take);
        total += take;
        if newline_pos.is_some() {
            return Ok(total);
        }
    }
}

#[cfg(not(target_family = "unix"))]
pub fn remove_unix_socket_file(_socket_path: &str) -> Result<(), SocketInputError> {
    Err(SocketInputError::UnsupportedPlatform)
}

#[cfg(not(target_family = "unix"))]
pub fn run_unix_socket_session(
    _socket_path: &str,
    _template: Template,
) -> Result<ExportBundle, SocketInputError> {
    Err(SocketInputError::UnsupportedPlatform)
}

#[cfg(not(target_family = "unix"))]
pub fn run_unix_socket_session_with_binding(
    _socket_path: &str,
    _binding: TemplateBinding,
) -> Result<ExportBundle, SocketInputError> {
    Err(SocketInputError::UnsupportedPlatform)
}

#[cfg(not(target_family = "unix"))]
pub fn collect_unix_socket_facts(
    _socket_path: &str,
) -> Result<Vec<FactEnvelope>, SocketInputError> {
    Err(SocketInputError::UnsupportedPlatform)
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_FACT_COUNT, MAX_FACT_LINE_BYTES, SocketInputError, accept_tcp_stream_with_timeout,
        collect_stream_facts, run_stream_session,
    };
    use crate::export::fact_to_json;
    use crate::ledger::{
        CpuId, FactEnvelope, FactId, FactKind, PacketDir, PacketMetaFact, SessionId,
    };
    use crate::runtime::SessionConfig;
    use crate::template::udp_debug_template;
    use std::io::BufReader;
    use std::net::TcpListener;
    use std::time::{Duration, SystemTime};

    pub(super) fn valid_fact_line() -> String {
        let packet = FactEnvelope {
            id: FactId(1),
            ts: SystemTime::UNIX_EPOCH + Duration::from_millis(10),
            cpu: CpuId(0),
            ifindex: Some(2),
            session: SessionId(1),
            fragment_id: "udp_packet_meta_fragment".into(),
            kind: FactKind::PacketMeta(PacketMetaFact {
                udp_offload: None,
                dhcpv6_endpoint: None,
                netns: 1,
                sk_cookie: Some(123),
                dir: PacketDir::Egress,
                local_port: None,
                remote_port: None,
                payload_byte0: None,
                payload_byte1: None,
                payload_prefix2: None,
                payload_prefix4: None,
                payload_byte4: None,
                payload_byte5: None,
                payload_byte9: None,
                payload_byte10: None,
                payload_byte13: None,
                payload_bytes: std::collections::BTreeMap::new(),
                l3_proto: 0x0800,
                l4_proto: 17,
                tot_len: 88,
                tcp_flags: 0,
                seq: None,
                ack: None,
                window: None,
            }),
        };
        format!("{}\n", fact_to_json(&packet))
    }

    #[test]
    fn run_stream_session_rejects_oversized_fact_line() {
        let oversized = format!("{}\n", "x".repeat(MAX_FACT_LINE_BYTES + 1));
        let err = run_stream_session(
            BufReader::new(std::io::Cursor::new(oversized.into_bytes())),
            SessionConfig::for_template(udp_debug_template()).unwrap(),
        )
        .unwrap_err();
        assert!(
            matches!(err, SocketInputError::LimitExceeded(message) if message.contains("fact line exceeded"))
        );
    }

    #[test]
    fn run_stream_session_rejects_oversized_fact_line_without_newline() {
        let oversized = "x".repeat(MAX_FACT_LINE_BYTES + 1);
        let err = run_stream_session(
            BufReader::new(std::io::Cursor::new(oversized.into_bytes())),
            SessionConfig::for_template(udp_debug_template()).unwrap(),
        )
        .unwrap_err();
        assert!(
            matches!(err, SocketInputError::LimitExceeded(message) if message.contains("fact line exceeded"))
        );
    }

    #[test]
    fn run_stream_session_rejects_excessive_fact_count() {
        let mut input = String::new();
        for _ in 0..=MAX_FACT_COUNT {
            input.push_str(&valid_fact_line());
        }
        let err = run_stream_session(
            BufReader::new(std::io::Cursor::new(input.into_bytes())),
            SessionConfig::for_template(udp_debug_template()).unwrap(),
        )
        .unwrap_err();
        assert!(
            matches!(err, SocketInputError::LimitExceeded(message) if message.contains("fact count exceeded"))
        );
    }

    #[test]
    fn collect_stream_facts_returns_all_valid_records() {
        let input = format!("{}{}", valid_fact_line(), valid_fact_line());
        let facts =
            collect_stream_facts(BufReader::new(std::io::Cursor::new(input.into_bytes()))).unwrap();
        assert_eq!(facts.len(), 2);
    }

    #[test]
    fn tcp_session_waits_for_the_rest_of_a_split_record() {
        use std::io::Write;
        use std::net::TcpStream;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let line = valid_fact_line();
        client.write_all(&line.as_bytes()[..1]).unwrap();
        let sender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            client.write_all(&line.as_bytes()[1..])
        });
        let facts = super::collect_tcp_socket_facts_on_listener(&listener);
        let sent = sender.join().unwrap();
        assert_eq!(facts.unwrap().len(), 1);
        sent.unwrap();
    }

    #[test]
    fn tcp_accept_timeout_returns_error_instead_of_waiting_forever() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener should bind");
        let started = std::time::Instant::now();
        let err = accept_tcp_stream_with_timeout(&listener, Duration::from_millis(120))
            .expect_err("accept should time out without a client");
        assert!(err.is_accept_timeout());
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
