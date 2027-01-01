use std::path::PathBuf;
use std::time::Duration;
use std::{io, io::Write};

use leserpent_cli::{
    CliCommand, CliError, DaemonRetirementWaitOptions, HttpsClient, ProvisioningWaitOptions,
    RemoteTrust, RetirementWaitOptions, RuntimeWatchOptions, bootstrap_request_for,
    daemon_retirement_phase_name, daemon_retirement_request_for, export_plan,
    parse_args_with_remote, parse_authority_writer_fence, provisioning_phase_name,
    provisioning_request_for, render_bootstrap_response, render_daemon_retirement_response,
    render_provisioning_response, render_response, render_retirement_response, request_for,
    retirement_phase_name, retirement_request_for, send_bootstrap_request_with_writer_fence,
    send_daemon_retirement_request_with_writer_fence, send_provisioning_request_with_writer_fence,
    send_request_with_writer_fence, send_retirement_request_with_writer_fence, try_export_leselang,
};
use leserpent_domain::QueryResult;
use leserpent_domain::bootstrap_retirement::DaemonRetirementPhase;
use leserpent_domain::provisioning::ProvisioningPhase;
use leserpent_domain::retirement::RetirementPhase;
use leserpent_protocol::{AuthorityWriterFence, ProtocolResponse, RequestEnvelope};
use zeroize::Zeroizing;

#[path = "main/evidence.rs"]
mod evidence;
#[path = "main/protocol_review.rs"]
mod protocol_review;

fn main() {
    match run() {
        Ok(exit_code) => std::process::exit(exit_code),
        Err(CliError::Usage(message)) if message.starts_with(leserpent_cli::USAGE) => {
            println!("{message}");
        }
        Err(error) => {
            eprintln!("leserpent: {error}");
            std::process::exit(2);
        }
    }
}

fn run() -> Result<i32, CliError> {
    // Saved files are local inputs, never an authenticated daemon request.
    let args: Vec<_> = std::env::args().skip(1).collect();
    let json = args.first().is_some_and(|s| s == "--json");
    let offline = &args[usize::from(json)..];
    if let [group, verb, ..] = offline
        && group == "evidence"
        && matches!(verb.as_str(), "review" | "diagnose")
    {
        return protocol_review::run(&offline[1..], json);
    }
    if let [group, verb, inputs @ ..] = offline
        && group == "evidence"
        && verb == "compare"
    {
        let result = leserpent_protocol::saved_evidence::compare(inputs)
            .map_err(|message| CliError::Usage(message.into()))?;
        return print_comparison(result, json, false);
    }
    let options = parse_args_with_remote(
        args,
        std::env::var_os("LESERPENT_SOCKET").map(PathBuf::from),
        std::env::var("LESERPENT_REMOTE").ok(),
        std::env::var_os("LESERPENT_REMOTE_CA").map(PathBuf::from),
        std::env::var("LESERPENT_PRINCIPAL").ok(),
    )?;
    if let CliCommand::CompareLive(live) = &options.command {
        return print_comparison(evidence::compare(&options, live)?, options.json, true);
    }
    if let Some(source) = try_export_leselang(&options)? {
        print!("{source}");
        return Ok(0);
    }
    if let Some(plan) = export_plan(&options)? {
        println!("{plan}");
        return Ok(0);
    }
    let writer_id = optional_utf8_env("LESERPENT_AUTHORITY_WRITER_ID")?;
    let generation = optional_utf8_env("LESERPENT_AUTHORITY_WRITER_GENERATION")?;
    let writer_fence = parse_authority_writer_fence(writer_id.as_deref(), generation.as_deref())?;
    let transport = connect(
        options.socket.as_ref(),
        options.remote.as_ref(),
        writer_fence,
        false,
    )?;
    if let Some(request) = bootstrap_request_for(&options)? {
        let response = transport.send_bootstrap(&request)?;
        let is_error = matches!(
            response.response,
            leserpent_protocol::bootstrap::BootstrapResponse::Error(_)
        );
        match render_bootstrap_response(&response, options.json) {
            Ok(rendered) => println!("{rendered}"),
            Err(error) if is_error => {
                eprintln!("leserpent: {error}");
                return Ok(3);
            }
            Err(error) => return Err(error),
        }
        return Ok(if is_error { 3 } else { 0 });
    }
    if let Some(request) = provisioning_request_for(&options)? {
        let provision = match &options.command {
            CliCommand::RuntimeProvision(provision) => provision,
            _ => {
                return Err(CliError::Protocol(
                    "provisioning request did not originate from a runtime provision command"
                        .into(),
                ));
            }
        };
        return run_provisioning(&transport, &request, provision.wait, options.json);
    }
    if let Some(request) = daemon_retirement_request_for(&options)? {
        let retirement = match &options.command {
            CliCommand::BootstrapRetire(retirement) => retirement,
            _ => {
                return Err(CliError::Protocol(
                    "daemon retirement request did not originate from a bootstrap retire command"
                        .into(),
                ));
            }
        };
        return run_daemon_retirement(&transport, &request, retirement.wait, options.json);
    }
    if let Some(request) = retirement_request_for(&options)? {
        let retirement = match &options.command {
            CliCommand::RuntimeRetire(retirement) => retirement,
            _ => {
                return Err(CliError::Protocol(
                    "retirement request did not originate from a runtime retire command".into(),
                ));
            }
        };
        return run_retirement(&transport, &request, retirement.wait, options.json);
    }
    let request = request_for(&options)?;
    if let CliCommand::RuntimeWatch(watch) = &options.command {
        return run_watch(&transport, &request, watch, options.json);
    }
    let response = transport.send(&request)?;
    let is_error = matches!(response.response, ProtocolResponse::Error(_));
    match render_response(&response, options.json) {
        Ok(rendered) => println!("{rendered}"),
        Err(error) if is_error => {
            eprintln!("leserpent: {error}");
            return Ok(3);
        }
        Err(error) => return Err(error),
    }
    Ok(if is_error { 3 } else { 0 })
}

fn print_comparison(
    result: leserpent_protocol::saved_evidence::Comparison,
    json: bool,
    live: bool,
) -> Result<i32, CliError> {
    use leserpent_protocol::saved_evidence::{Assessment, LeseCheck, harness::Status};
    if json {
        serde_json::to_writer(io::stdout().lock(), &result)
            .map_err(|_| CliError::Protocol("cannot write evidence comparison".into()))?;
        println!();
    } else {
        println!(
            "{}: {:?}",
            if live {
                "Daemon observations"
            } else {
                "Saved evidence only"
            },
            result.assessment
        );
        evidence::print_timeline(&result.timeline);
        if let Some(review) = &result.lese_harness {
            let outcome = match review.status {
                Status::Verified { .. } => "verified (one read; not a health check)",
                Status::Unverified => "unverified (receipt mismatch)",
                Status::Unavailable => "unavailable (no receipt)",
            };
            println!("Lese Harness: timeline readback {outcome}");
        }
        if let Some(check) = &result.lese_check {
            println!("Lese rule: {check:?}");
        }
        for (label, source) in [("A", &result.left), ("B", &result.right)] {
            if let Some(session) = source.session {
                println!("{label} {}: session={session:?}", source.runtime);
                if source.capture.is_some() {
                    println!(
                        "  authority={} capture={:?}",
                        source.authority, source.status
                    );
                }
            } else {
                println!(
                    "{}/{}: {:?}",
                    source.authority, source.runtime, source.status
                );
            }
            if let Some(binding) = &source.binding {
                println!(
                    "  {} revision={} {} binding={:?}",
                    if live { "pinned" } else { "requested" },
                    binding.expected_revision,
                    if live { "session" } else { "saved" },
                    binding.check
                );
            }
            if let Some(c) = &source.capture {
                println!(
                    "  run={} state={:?} udp={} scope={} final={} incomplete={}",
                    c.run_id,
                    c.state,
                    c.udp_port,
                    &c.scope_sha256[..12],
                    c.final_accounted,
                    c.incomplete
                );
                println!(
                    "  retained={} ring_dropped={} userspace_dropped={} decode_rejected={} unsupported={} malformed={} no_cookie={}",
                    c.retained,
                    c.kernel.ring_dropped,
                    c.userspace_dropped,
                    c.decode_rejected,
                    c.kernel.unsupported,
                    c.kernel.malformed,
                    c.kernel.no_cookie
                );
                match c.facts.as_ref().and_then(|f| f.first_ms.zip(f.last_ms)) {
                    Some((first, last)) => println!(
                        "  observed_ms={first}..{last}{}",
                        if c.before_cutoff == Some(true) {
                            " (before cutoff)"
                        } else {
                            ""
                        }
                    ),
                    None => println!("  observed_ms=unknown"),
                }
            }
        }
    }
    if result
        .lese_harness
        .is_some_and(|v| !matches!(v.status, Status::Verified { .. }))
    {
        return Ok(2);
    }
    Ok(match result.lese_check {
        Some(LeseCheck::Rejected { .. }) => 3,
        None | Some(LeseCheck::Passed { .. }) => {
            if result.assessment == Assessment::OverlappingFacts {
                0
            } else {
                3
            }
        }
        Some(_) => 2,
    })
}

fn connect(
    socket: Option<&PathBuf>,
    remote: Option<&leserpent_cli::RemoteOptions>,
    writer_fence: Option<AuthorityWriterFence>,
    peer: bool,
) -> Result<ActiveTransport, CliError> {
    let token = |kind| {
        let name = if peer {
            format!("LESERPENT_PEER_{kind}_TOKEN")
        } else {
            format!("LESERPENT_{kind}_TOKEN")
        };
        std::env::var(&name).map_err(|_| CliError::Configuration(format!("{name} is required")))
    };
    Ok(match (socket, remote) {
        (Some(socket), None) => {
            let token = token("IPC")?;
            ActiveTransport::Local {
                socket: socket.clone(),
                token: Zeroizing::new(token),
                writer_fence,
            }
        }
        (None, Some(remote)) => {
            let token = token("REMOTE")?;
            let client = match &remote.trust {
                RemoteTrust::CaFile(path) => HttpsClient::new(&remote.endpoint, path, token)?,
                RemoteTrust::BootstrapHandle { root, handle } => {
                    HttpsClient::new_with_bootstrap_trust(&remote.endpoint, root, handle, token)?
                }
            }
            .with_authority_writer_fence(writer_fence)?;
            ActiveTransport::Remote(client)
        }
        _ => {
            return Err(CliError::Configuration(
                "exactly one daemon transport is required for execution".into(),
            ));
        }
    })
}

fn optional_utf8_env(name: &str) -> Result<Option<String>, CliError> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(CliError::Configuration(format!(
            "{name} must contain UTF-8 text"
        ))),
    }
}

fn run_daemon_retirement(
    transport: &ActiveTransport,
    request: &leserpent_protocol::bootstrap_retirement_control::DaemonRetirementRequestEnvelope,
    wait: Option<DaemonRetirementWaitOptions>,
    json: bool,
) -> Result<i32, CliError> {
    let observations = wait.map_or(1, |options| options.count);
    let mut last_phase = None;
    for observation in 0..observations {
        let response = transport.send_daemon_retirement(request)?;
        match &response.response {
            leserpent_protocol::bootstrap_retirement_control::DaemonRetirementResponse::Error(
                _,
            ) => {
                render_error_response(render_daemon_retirement_response(&response, json));
                return Ok(3);
            }
            leserpent_protocol::bootstrap_retirement_control::DaemonRetirementResponse::State(
                state,
            ) => {
                if last_phase != Some(state.phase) {
                    println!("{}", render_daemon_retirement_response(&response, json)?);
                    io::stdout()
                        .flush()
                        .map_err(|error| CliError::Transport(error.to_string()))?;
                    last_phase = Some(state.phase);
                }
                match state.phase {
                    DaemonRetirementPhase::ServiceRetired => return Ok(0),
                    DaemonRetirementPhase::Failed => return Ok(4),
                    _ if wait.is_none() => return Ok(0),
                    _ => {}
                }
            }
        }
        if observation + 1 < observations {
            let interval_ms = wait.map(|options| options.interval_ms).ok_or_else(|| {
                CliError::Protocol("daemon retirement wait state was lost".into())
            })?;
            std::thread::sleep(Duration::from_millis(interval_ms));
        }
    }
    let retirement_id = request.request.intent.retirement_id.as_str();
    let phase = last_phase
        .map(daemon_retirement_phase_name)
        .unwrap_or("unknown");
    eprintln!(
        "leserpent: daemon retirement {} did not reach a terminal phase after {} observations (last_phase={})",
        retirement_id, observations, phase
    );
    Ok(5)
}

fn run_retirement(
    transport: &ActiveTransport,
    request: &leserpent_protocol::retirement::RetirementRequestEnvelope,
    wait: Option<RetirementWaitOptions>,
    json: bool,
) -> Result<i32, CliError> {
    let observations = wait.map_or(1, |options| options.count);
    let mut last_phase = None;
    for observation in 0..observations {
        let response = transport.send_retirement(request)?;
        match &response.response {
            leserpent_protocol::retirement::RetirementResponse::Error(_) => {
                render_error_response(render_retirement_response(&response, json));
                return Ok(3);
            }
            leserpent_protocol::retirement::RetirementResponse::State(state) => {
                if last_phase != Some(state.phase) {
                    println!("{}", render_retirement_response(&response, json)?);
                    io::stdout()
                        .flush()
                        .map_err(|error| CliError::Transport(error.to_string()))?;
                    last_phase = Some(state.phase);
                }
                match state.phase {
                    RetirementPhase::RuntimeUnregistered => return Ok(0),
                    RetirementPhase::Failed => return Ok(4),
                    _ if wait.is_none() => return Ok(0),
                    _ => {}
                }
            }
        }
        if observation + 1 < observations {
            let interval_ms = wait
                .map(|options| options.interval_ms)
                .ok_or_else(|| CliError::Protocol("retirement wait state was lost".into()))?;
            std::thread::sleep(Duration::from_millis(interval_ms));
        }
    }
    let retirement_id = request.request.intent.retirement_id.as_str();
    let phase = last_phase.map(retirement_phase_name).unwrap_or("unknown");
    eprintln!(
        "leserpent: retirement {} did not reach a terminal phase after {} observations (last_phase={})",
        retirement_id, observations, phase
    );
    Ok(5)
}

fn run_provisioning(
    transport: &ActiveTransport,
    request: &leserpent_protocol::provisioning::ProvisioningRequestEnvelope,
    wait: Option<ProvisioningWaitOptions>,
    json: bool,
) -> Result<i32, CliError> {
    let observations = wait.map_or(1, |options| options.count);
    let mut last_phase = None;
    for observation in 0..observations {
        let response = transport.send_provisioning(request)?;
        match &response.response {
            leserpent_protocol::provisioning::ProvisioningResponse::Error(_) => {
                render_error_response(render_provisioning_response(&response, json));
                return Ok(3);
            }
            leserpent_protocol::provisioning::ProvisioningResponse::State(state) => {
                if last_phase != Some(state.phase) {
                    println!("{}", render_provisioning_response(&response, json)?);
                    io::stdout()
                        .flush()
                        .map_err(|error| CliError::Transport(error.to_string()))?;
                    last_phase = Some(state.phase);
                }
                match state.phase {
                    ProvisioningPhase::RuntimeRegistered => return Ok(0),
                    ProvisioningPhase::Failed => return Ok(4),
                    _ if wait.is_none() => return Ok(0),
                    _ => {}
                }
            }
        }
        if observation + 1 < observations {
            let interval_ms = wait
                .map(|options| options.interval_ms)
                .ok_or_else(|| CliError::Protocol("provisioning wait state was lost".into()))?;
            std::thread::sleep(Duration::from_millis(interval_ms));
        }
    }
    let provisioning_id = request.request.intent.provisioning_id.as_str();
    let phase = last_phase.map(provisioning_phase_name).unwrap_or("unknown");
    eprintln!(
        "leserpent: provisioning {} did not reach a terminal phase after {} observations (last_phase={})",
        provisioning_id, observations, phase
    );
    Ok(5)
}

fn run_watch(
    transport: &ActiveTransport,
    request: &RequestEnvelope,
    watch: &RuntimeWatchOptions,
    json: bool,
) -> Result<i32, CliError> {
    let mut last_revision = None;
    for iteration in 0..watch.count {
        let response = transport.send(request)?;
        if matches!(response.response, ProtocolResponse::Error(_)) {
            render_error_response(render_response(&response, json));
            return Ok(3);
        }
        let revision = match &response.response {
            ProtocolResponse::Query(QueryResult::RuntimeInspect { revision, .. }) => *revision,
            _ => {
                return Err(CliError::Protocol(
                    "runtime watch received an unexpected response".into(),
                ));
            }
        };
        if last_revision != Some(revision) {
            println!("{}", render_response(&response, json)?);
            io::stdout()
                .flush()
                .map_err(|error| CliError::Transport(error.to_string()))?;
            last_revision = Some(revision);
        }
        if iteration + 1 < watch.count {
            std::thread::sleep(Duration::from_millis(watch.interval_ms));
        }
    }
    Ok(0)
}

fn render_error_response(rendered: Result<String, CliError>) {
    match rendered {
        Ok(json) => println!("{json}"),
        Err(error) => eprintln!("leserpent: {error}"),
    }
}

enum ActiveTransport {
    Local {
        socket: PathBuf,
        token: Zeroizing<String>,
        writer_fence: Option<AuthorityWriterFence>,
    },
    Remote(HttpsClient),
}

impl ActiveTransport {
    fn send(
        &self,
        request: &RequestEnvelope,
    ) -> Result<leserpent_protocol::ResponseEnvelope, CliError> {
        match self {
            Self::Local {
                socket,
                token,
                writer_fence,
            } => send_request_with_writer_fence(
                socket,
                token.as_str(),
                request,
                writer_fence.as_ref(),
            ),
            Self::Remote(client) => client.send(request),
        }
    }

    fn send_bootstrap(
        &self,
        request: &leserpent_protocol::bootstrap::BootstrapRequestEnvelope,
    ) -> Result<leserpent_protocol::bootstrap::BootstrapResponseEnvelope, CliError> {
        match self {
            Self::Local {
                socket,
                token,
                writer_fence,
            } => send_bootstrap_request_with_writer_fence(
                socket,
                token.as_str(),
                request,
                writer_fence.as_ref(),
            ),
            Self::Remote(client) => client.send_bootstrap(request),
        }
    }

    fn send_provisioning(
        &self,
        request: &leserpent_protocol::provisioning::ProvisioningRequestEnvelope,
    ) -> Result<leserpent_protocol::provisioning::ProvisioningResponseEnvelope, CliError> {
        match self {
            Self::Local {
                socket,
                token,
                writer_fence,
            } => send_provisioning_request_with_writer_fence(
                socket,
                token.as_str(),
                request,
                writer_fence.as_ref(),
            ),
            Self::Remote(client) => client.send_provisioning(request),
        }
    }

    fn send_retirement(
        &self,
        request: &leserpent_protocol::retirement::RetirementRequestEnvelope,
    ) -> Result<leserpent_protocol::retirement::RetirementResponseEnvelope, CliError> {
        match self {
            Self::Local {
                socket,
                token,
                writer_fence,
            } => send_retirement_request_with_writer_fence(
                socket,
                token.as_str(),
                request,
                writer_fence.as_ref(),
            ),
            Self::Remote(client) => client.send_retirement(request),
        }
    }

    fn send_daemon_retirement(
        &self,
        request: &leserpent_protocol::bootstrap_retirement_control::DaemonRetirementRequestEnvelope,
    ) -> Result<
        leserpent_protocol::bootstrap_retirement_control::DaemonRetirementResponseEnvelope,
        CliError,
    > {
        match self {
            Self::Local {
                socket,
                token,
                writer_fence,
            } => send_daemon_retirement_request_with_writer_fence(
                socket,
                token.as_str(),
                request,
                writer_fence.as_ref(),
            ),
            Self::Remote(client) => client.send_daemon_retirement(request),
        }
    }
}
