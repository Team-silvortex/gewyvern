//! Projection of the validated HTTP/2 timeline. Do not zip unequal sources.
use super::input::Markers;
use super::{
    ExchangeSummary, InputError, Messages, Outcome, Request, Reset, StatusSource, Unlinked,
    status_name,
};
use crate::evidence::http2::{self, Frame, Side, State};
use gewyvern_evidence_grpc::StreamEnd;

fn new(request: &http2::Request) -> Request {
    Request {
        connection_index: request.connection_index,
        stream_id: request.stream_id,
        request_headers_at: request.request_headers_at,
        http_status: request.status,
        grpc_status: None,
        grpc_status_name: None,
        status_at: None,
        status_source: None,
        outcome: Outcome::Pending,
        client: Messages::default(),
        server: Messages::default(),
        reset: None,
    }
}

fn observe(rpc: &mut Request, at: usize, event: &http2::Event, markers: Markers) -> bool {
    if let Some(code) = markers.grpc_status {
        rpc.grpc_status = Some(code);
        rpc.grpc_status_name = status_name(code);
        rpc.status_at = Some(at);
        rpc.status_source = Some(if matches!(event.frame, Frame::ResponseHeaders { .. }) {
            StatusSource::TrailersOnly
        } else {
            StatusSource::Trailers
        });
    }
    match event.frame {
        Frame::RstStream { error_code, .. } => {
            rpc.reset = Some(Reset {
                from: event.from,
                event_index: at,
                error_code,
            });
        }
        Frame::Data { data_octets, .. } => {
            let side = match event.from {
                Side::Client => &mut rpc.client,
                Side::Server => &mut rpc.server,
            };
            return side.consume(at, data_octets, markers.message_headers);
        }
        _ => {}
    }
    true
}

pub(super) fn read(
    transport: &http2::Report,
    markers: Vec<Vec<Markers>>,
    gaps: &mut Vec<usize>,
) -> Result<ExchangeSummary, InputError> {
    let requests = &transport
        .exchange_summary
        .as_ref()
        .ok_or(InputError::InvalidReport)?
        .requests;
    let mut summary = ExchangeSummary {
        requests: requests.iter().map(new).collect(),
        ..Default::default()
    };
    if transport.observations.len() != markers.len() {
        return Err(InputError::InvalidReport);
    }
    for (i, (row, annotations)) in transport.observations.iter().zip(markers).enumerate() {
        let events = row
            .events
            .as_ref()
            .filter(|events| events.len() == annotations.len())
            .ok_or(InputError::InvalidConnection(i))?;
        for (j, (event, markers)) in events.iter().zip(annotations).enumerate() {
            let invalid = || InputError::InvalidEvent(i, j);
            if let Some(index) = event.request_index {
                let rpc = summary.requests.get_mut(index).ok_or_else(invalid)?;
                if rpc.connection_index != i
                    || Some(rpc.stream_id) != event.frame.stream_id()
                    || !observe(rpc, j, event, markers)
                {
                    return Err(invalid());
                }
            } else if markers.grpc_status.is_some() || !markers.message_headers.is_empty() {
                // Keep late and orphan evidence separate, even when a later
                // request on another connection has the very same stream ID.
                summary.unlinked.push(Unlinked {
                    connection_index: i,
                    event_index: j,
                    stream_id: event.frame.stream_id().ok_or_else(invalid)?,
                    from: event.from,
                    issue: event.issue.ok_or_else(invalid)?,
                    grpc_status: markers.grpc_status,
                    message_headers: markers.message_headers,
                });
            }
        }
    }
    summary.finish(
        requests.iter().map(|stream| StreamEnd {
            ambiguous: stream.state == State::Ambiguous,
            response_ended: stream.response_end_at.is_some(),
        }),
        gaps,
    )?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence::{
        framed,
        grpc::{TRACE, input},
    };

    #[test]
    fn mismatched_projection_lengths_and_foreign_request_indexes_are_not_silently_zipped() {
        let raw = include_str!("../../../docs/fixtures/grpc-evidence-resets-synthetic.json");
        let project = || input::project(framed::trace_rows(raw, TRACE).unwrap()).unwrap();
        let (transport, mut annotations) = project();
        annotations.pop();
        assert_eq!(
            read(&transport, annotations, &mut vec![]).unwrap_err(),
            InputError::InvalidReport
        );
        let (transport, mut annotations) = project();
        annotations[0].pop();
        assert_eq!(
            read(&transport, annotations, &mut vec![]).unwrap_err(),
            InputError::InvalidConnection(0)
        );
        // Other stream, same stream ID in the next connection, unknown index.
        for foreign in [1, 3, usize::MAX] {
            let (mut transport, annotations) = project();
            transport.observations[0].events.as_mut().unwrap()[1].request_index = Some(foreign);
            assert_eq!(
                read(&transport, annotations, &mut vec![]).unwrap_err(),
                InputError::InvalidEvent(0, 1)
            );
        }
    }
}
