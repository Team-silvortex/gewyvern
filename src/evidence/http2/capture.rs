use super::super::tcp::{BIDIRECTIONAL, INGRESS, Input, MAP_CAPACITY, Sockets, named, present};
use super::summary::Socket;
use super::{
    Data, Frame, InputError, KIND, Mode, Observation, PushSettings, Report, Side, Updates,
};
use crate::export::observations::{bounded, object};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SequenceContext {
    pub delta_from_expected: i32,
    pub payload_octets: u16,
    pub tcp_flags: u8,
    pub previous_close_flags: u8,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PaddedFrames {
    pub data: u32,
    pub headers: u32,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub push_promise: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Direction {
    // The server-only format is flat. Strip its identities before reporting;
    // the paired format must supply them on the parent instead.
    #[serde(default, deserialize_with = "present", skip_serializing)]
    socket_cookie: Option<String>,
    #[serde(default, deserialize_with = "present", skip_serializing)]
    local_port: Option<u16>,
    #[serde(default, deserialize_with = "present", skip_serializing)]
    server_payload_segments: Option<u32>,
    pub outcome: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub payload_segments: Option<u32>,
    #[serde(deserialize_with = "bounded::<_, _, 24>")]
    pub events: Vec<Frame>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    pub sequence_context: Option<SequenceContext>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub continued_header_blocks: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub priority_headers: Option<u32>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    pub padded_frames: Option<PaddedFrames>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    pub data_accounting: Option<Data>,
    #[serde(
        default,
        deserialize_with = "named",
        skip_serializing_if = "Option::is_none"
    )]
    pub window_updates: Option<Updates>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    socket_cookie: String,
    local_port: u16,
    #[serde(deserialize_with = "object")]
    server: Direction,
    #[serde(deserialize_with = "object")]
    client: Direction,
    #[serde(default, deserialize_with = "named")]
    push_settings: Option<PushSettings>,
}

struct Row {
    server: Direction,
    client: Option<Direction>,
    push: Option<PushSettings>,
}

impl Direction {
    fn observed(&self) -> bool {
        self.outcome != "not_observed"
    }

    fn framed(&self) -> bool {
        self.outcome == "framed"
    }

    fn headers(&self) -> bool {
        self.continued_header_blocks.is_some()
            || self.priority_headers.is_some()
            || self.padded_frames.is_some()
    }

    fn valid_shape(&self, mode: Mode, from: Side) -> bool {
        if self.socket_cookie.is_some()
            || self.local_port.is_some()
            || self.server_payload_segments.is_some()
        {
            return false;
        }
        if self.sequence_context.as_ref().is_some_and(|s| {
            self.outcome != "sequence_discontinuity" || s.previous_close_flags & !5 != 0
        }) {
            return false;
        }
        let payload = self.payload_segments.is_some_and(|n| n != 0);
        if self.framed() {
            return payload
                && self.continued_header_blocks != Some(0)
                && self.priority_headers != Some(0);
        }
        if !self.events.is_empty()
            || self.headers()
            || self.data_accounting.is_some()
            || self.window_updates.is_some()
        {
            return false;
        }
        match self.outcome.as_str() {
            "not_observed" => mode != Mode::Server && self.payload_segments.is_none(),
            "conflicting" => self.payload_segments.is_some() || from == Side::Client,
            "sequence_discontinuity" | "invalid_map_record" | "partial_frame" => {
                self.payload_segments.is_some()
            }
            "malformed_frame"
            | "unsupported_type"
            | "limit_reached"
            | "segment_budget_exhausted"
            | "read_failure" => payload,
            _ => false,
        }
    }

    fn read(
        &self,
        i: usize,
        from: Side,
        mode: Mode,
        socket: &mut Socket,
    ) -> Result<(), InputError> {
        if !self.valid_shape(mode, from) {
            return Err(InputError::InvalidConnection(i));
        }
        for (j, event) in self.events.iter().enumerate() {
            if !socket.lane(from).wire.accept(mode, from, event) {
                return Err(InputError::InvalidEvent(i, j));
            }
            socket.record(from, j, event);
        }
        let lane = socket.lane(from);
        let stats = &mut lane.activity;
        let padded = self.padded_frames.as_ref().map_or(0, |p| p.data);
        if let Some(p) = &self.padded_frames
            && (p.push_promise == Some(0)
                || p.push_promise.unwrap_or(0) as usize > stats.promises
                || (p.data == 0 && p.headers == 0 && p.push_promise.is_none()))
        {
            return Err(InputError::InvalidConnection(i));
        }
        let data = self.data_accounting.unwrap_or_default();
        let updates = self.window_updates.as_ref();
        let connection = updates.and_then(|u| u.connection).unwrap_or_default();
        let streams = updates.and_then(|u| u.streams).unwrap_or_default();
        if self.data_accounting.is_some_and(|d| !d.valid(padded))
            || updates.is_some_and(|u| !u.valid())
        {
            return Err(InputError::InvalidConnection(i));
        }

        if mode.detailed() {
            // A partial direction never contributes a prefix. A complete one
            // must reproduce *all* totals, independently of its sibling.
            if data != stats.data
                || padded != lane.padded
                || connection != stats.connection_grants
                || streams != stats.stream_grants
            {
                return Err(InputError::InvalidConnection(i));
            }
        } else {
            let endings = self
                .events
                .iter()
                .filter(|f| {
                    matches!(f,
                Frame::EndStream { frame, .. } if frame == "data")
                })
                .count();
            if data.frames < endings as u64 || data.frames < u64::from(padded) {
                return Err(InputError::InvalidConnection(i));
            }
            // Aggregate modes cannot attribute even a single byte to an ID.
            stats.data = data;
            stats.connection_grants = connection;
            stats.stream_grants = streams;
        }
        Ok(())
    }
}

fn decode(text: &str, kind: &'static str, mode: Mode) -> Result<(Report, Vec<Row>), InputError> {
    let mut sockets = Sockets::default();
    if mode == Mode::Server {
        let input = Input::<Direction>::decode(text).ok_or(InputError::InvalidReport)?;
        if input.scope != INGRESS || input.kind != kind {
            return Err(InputError::InvalidReport);
        }
        let (report, rows) = Report::backend(KIND, kind, input)?;
        let mut result = Vec::with_capacity(rows.len());
        for (i, mut server) in rows.into_iter().enumerate() {
            let bad = InputError::InvalidConnection(i);
            if server.payload_segments.is_some()
                || sockets
                    .register(
                        server.socket_cookie.take().as_deref().unwrap_or_default(),
                        server.local_port.take().unwrap_or_default(),
                    )
                    .is_none()
            {
                return Err(bad);
            }
            server.payload_segments = server.server_payload_segments.take();
            result.push(Row {
                server,
                client: None,
                push: None,
            });
        }
        return Ok((report, result));
    }
    let input = Input::<Pair>::decode(text).ok_or(InputError::InvalidReport)?;
    if input.scope != BIDIRECTIONAL || input.kind != kind {
        return Err(InputError::InvalidReport);
    }
    let (report, rows) = Report::backend(KIND, kind, input)?;
    let mut result = Vec::with_capacity(rows.len());
    let (mut servers, mut clients) = (0, 0);
    for (i, pair) in rows.into_iter().enumerate() {
        if sockets
            .register(&pair.socket_cookie, pair.local_port)
            .is_none()
            || pair.push_settings.is_some() != (mode == Mode::Push)
            || (!pair.server.observed() && !pair.client.observed())
            || (!pair.server.observed() && pair.client.payload_segments.is_none())
        {
            return Err(InputError::InvalidConnection(i));
        }
        servers += usize::from(pair.server.observed());
        clients += usize::from(pair.client.observed());
        result.push(Row {
            server: pair.server,
            client: Some(pair.client),
            push: pair.push_settings,
        });
    }
    if servers > MAP_CAPACITY || clients > MAP_CAPACITY {
        return Err(InputError::InconsistentCoverage);
    }
    Ok((report, result))
}

pub(super) fn read(text: &str, kind: &'static str, mode: Mode) -> Result<Report, InputError> {
    let (mut report, rows) = decode(text, kind, mode)?;
    let mut incomplete = report
        .counters
        .as_ref()
        .is_some_and(|c| c != &Default::default());
    for (
        i,
        Row {
            server,
            client,
            push,
        },
    ) in rows.into_iter().enumerate()
    {
        let mut socket = Socket::default();
        server.read(i, Side::Server, mode, &mut socket)?;
        if let Some(client) = &client {
            client.read(i, Side::Client, mode, &mut socket)?;
        }
        let good = server.framed() && client.as_ref().is_none_or(Direction::framed);
        if let Some(join) = &push
            && !join.valid(&server.events, good)
        {
            return Err(InputError::InvalidConnection(i));
        }
        let gap = !good || push.as_ref().is_some_and(|p| !p.framed());
        incomplete |= gap;
        let metadata = server.headers()
            || client.as_ref().is_some_and(Direction::headers)
            || push.as_ref().is_some_and(PushSettings::framed);
        let (streams, interleaved_data) = socket.finish(&mut report.totals, metadata);
        report.push(Observation {
            outcome: if client.is_none() {
                server.outcome.clone()
            } else if gap {
                "incomplete".into()
            } else {
                "framed".into()
            },
            client,
            server: Some(server),
            push_settings: push,
            events: None,
            peak_open_requests: None,
            streams,
            interleaved_data,
            gap,
        });
    }
    if report.incomplete != Some(incomplete) {
        return Err(InputError::InconsistentCoverage);
    }
    Ok(report)
}
