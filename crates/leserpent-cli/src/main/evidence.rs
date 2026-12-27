use std::thread;
use std::time::{Duration, Instant};

use leserpent_cli::{
    CliOptions,
    evidence::{LiveOptions, Peer, Selection},
};
use leserpent_domain::{CAPABILITY_RUNTIME_READ, CapabilitySet, Principal};
use leserpent_protocol::{
    PROTOCOL_SCHEMA_VERSION, ProtocolRequest, ProtocolResponse, RequestEnvelope,
    saved_evidence::{
        ClockDirection, Comparison, Gap, Relation, Timeline,
        session::{
            CaptureReadRequest, CaptureReadResponse, SessionComparison, SessionSide, SessionStatus,
        },
    },
};

use super::{ActiveTransport, CliError, connect};

pub(super) fn compare(options: &CliOptions, live: &LiveOptions) -> Result<Comparison, CliError> {
    let primary = connect(
        options.socket.as_ref(),
        options.remote.as_ref(),
        None,
        false,
    );
    let peer = live.peer.as_ref().map(|peer| match peer {
        Peer::Socket(path) => connect(Some(path), None, None, true),
        Peer::Remote(remote) => connect(None, Some(remote), None, true),
    });
    let same_session = match &live.peer {
        None => true,
        Some(Peer::Socket(path)) => options.socket.as_ref() == Some(path),
        Some(Peer::Remote(remote)) => options
            .remote
            .as_ref()
            .is_some_and(|r| r.endpoint == remote.endpoint),
    };
    let side = |target: &Selection, transport: &Result<ActiveTransport, CliError>| {
        let result = transport
            .as_ref()
            .map_err(|_| SessionStatus::Unavailable)
            .and_then(|client| read(client, &options.principal, target));
        let (response, failure) = match result {
            Ok(read) => (Some(read), None),
            Err(status) => (None, Some(status)),
        };
        SessionSide {
            runtime_id: target.id.clone(),
            expected_revision: target.revision,
            response,
            failure,
        }
    };
    let started = Instant::now();
    let (left, right) = thread::scope(|scope| {
        let worker = thread::Builder::new()
            .spawn_scoped(scope, || side(&live.left, &primary))
            .map_err(|_| CliError::Protocol("cannot start comparison".into()))?;
        let right = side(&live.right, peer.as_ref().unwrap_or(&primary));
        let left = worker
            .join()
            .map_err(|_| CliError::Protocol("comparison interrupted".into()))?;
        Ok::<_, CliError>((left, right))
    })?;
    SessionComparison {
        left,
        right,
        same_session,
        elapsed_ms: started.elapsed().as_millis().try_into().ok(),
        since_ms: live.since_ms,
        rule: live.rule.clone(),
    }
    .compare()
    .map(|report| report.with_harness(live.harness))
    .map_err(|e| CliError::Usage(e.into()))
}

pub(super) fn print_timeline(timeline: &Timeline) {
    let relation = |value: Relation| match value {
        Relation::Overlap => "overlap",
        Relation::ABeforeB => "A before B",
        Relation::BBeforeA => "B before A",
        Relation::NotDistinct => "sources not distinguishable",
        Relation::UnknownClock => "clock offset unknown",
        Relation::Ambiguous => "uncertain within offset range",
        Relation::Unavailable => "insufficient observations",
    };
    let duration = match (timeline.overlap_ms, timeline.separation_ms) {
        (Some(0), _) => " (shared timestamp only)".to_owned(),
        (Some(ms), _) => format!(" ({ms} ms)"),
        (_, Some(ms)) => format!(" ({ms} ms apart)"),
        _ => String::new(),
    };
    println!("Recorded spans: {}{duration}", relation(timeline.reported));
    for (label, gap) in [("A", timeline.left_gap), ("B", timeline.right_gap)] {
        if let Some(reason) = gap {
            let reason = match reason {
                Gap::NoCapture => "no usable capture",
                Gap::Failed => "capture failed",
                Gap::Incomplete => "incomplete capture",
                Gap::BeforeCutoff => "before cutoff",
                Gap::StatusOnly => "status only, no event times supplied",
                Gap::EmptyWindow => "empty window",
            };
            println!("  {label} observation gap: {reason}");
        }
    }
    if let Some(clock) = &timeline.clock_b_minus_a_ms {
        let direction = match clock.direction {
            ClockDirection::BAhead => "B ahead",
            ClockDirection::BBehind => "B behind",
            ClockDirection::IncludesZero => "includes zero",
        };
        println!(
            "Estimated collector offset B - A: {:+}..{:+} ms ({direction}; pair read: {} ms)",
            clock.min, clock.max, clock.read_elapsed_ms
        );
    }
    println!(
        "Estimated relation (stable clocks): {}",
        relation(timeline.aligned)
    );
    println!("Spans do not prove continuous coverage, delivery or causality.");
}

fn read(
    transport: &ActiveTransport,
    principal: &str,
    target: &Selection,
) -> Result<CaptureReadResponse, SessionStatus> {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut request = CaptureReadRequest {
        principal: Principal {
            id: principal.into(),
        },
        capabilities: CapabilitySet::new([CAPABILITY_RUNTIME_READ]),
        runtime_id: target.id.clone(),
        expected_revision: target.revision,
        cursor: None,
    };
    loop {
        if Instant::now() >= deadline {
            return Err(SessionStatus::TimedOut);
        }
        let result = transport.send(&RequestEnvelope {
            schema_version: PROTOCOL_SCHEMA_VERSION,
            request: ProtocolRequest::CaptureRead(request.clone()),
        });
        if Instant::now() >= deadline {
            return Err(SessionStatus::TimedOut);
        }
        let response = match result.map_err(|_| SessionStatus::Unavailable)?.response {
            ProtocolResponse::CaptureRead(response) => *response,
            ProtocolResponse::Error(error) => return Err(SessionStatus::from_code(&error.code)),
            _ => return Err(SessionStatus::Invalid),
        };
        if !response.cursor.matches(&target.id, target.revision)
            || request
                .cursor
                .as_ref()
                .is_some_and(|c| c != &response.cursor)
        {
            return Err(SessionStatus::SessionChanged);
        }
        if response.publication.is_some() {
            return request
                .cursor
                .is_some()
                .then_some(response)
                .ok_or(SessionStatus::Invalid);
        }
        request.expected_revision = Some(response.cursor.revision);
        request.cursor = Some(response.cursor);
        thread::sleep(Duration::from_millis(80));
    }
}
