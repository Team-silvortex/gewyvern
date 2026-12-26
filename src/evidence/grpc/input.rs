use super::super::tcp::present;
use super::{InputError, MessageHeader};
use crate::evidence::http2::{self, Frame, Side};
use crate::export::observations::{bounded, object};
use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    #[serde(deserialize_with = "bounded::<_, _, 256>")]
    events: Vec<Ordered>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ordered {
    from: Side,
    #[serde(deserialize_with = "object")]
    frame: Frame,
    #[serde(default, deserialize_with = "present")]
    grpc_request: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    grpc_status: Option<u8>,
    #[serde(default, deserialize_with = "headers")]
    message_headers: Option<Vec<MessageHeader>>,
}

fn headers<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<MessageHeader>>, D::Error> {
    bounded::<_, _, 32>(d).map(Some)
}

pub(super) struct Markers {
    pub grpc_status: Option<u8>,
    pub message_headers: Vec<MessageHeader>,
}

impl Ordered {
    fn valid_markers(&self) -> bool {
        if self.grpc_status.is_some_and(|code| {
            code > 16
                || self.from != Side::Server
                || !matches!(
                    self.frame,
                    Frame::Trailers { .. }
                        | Frame::ResponseHeaders {
                            status: 200..,
                            end_stream: true,
                            ..
                        }
                )
        }) {
            return false;
        }
        if self.grpc_request != matches!(self.frame, Frame::RequestHeaders { .. }).then_some(true) {
            return false;
        }
        match (&self.frame, &self.message_headers) {
            // At most four prefix octets can have arrived in earlier DATA.
            (Frame::Data { data_octets, .. }, Some(headers)) => {
                headers.len() <= data_octets.div_ceil(5) as usize
            }
            (Frame::Data { .. }, None) | (_, Some(_)) => false,
            (Frame::Trailers { .. }, None) => self.from == Side::Server,
            _ => true,
        }
    }
}

// Project only the transport facts, keeping annotations at their original
// indexes. The HTTP/2 reader, not the RPC layer, owns stream identity.
pub(super) fn project(rows: Vec<Row>) -> Result<(http2::Report, Vec<Vec<Markers>>), InputError> {
    let mut sockets = Vec::with_capacity(rows.len());
    let mut annotations = Vec::with_capacity(rows.len());
    for (i, row) in rows.into_iter().enumerate() {
        let mut events = Vec::with_capacity(row.events.len());
        let mut markers = Vec::with_capacity(row.events.len());
        for (j, event) in row.events.into_iter().enumerate() {
            if !event.valid_markers() {
                return Err(InputError::InvalidEvent(i, j));
            }
            events.push(http2::Ordered {
                from: event.from,
                frame: event.frame,
            });
            markers.push(Markers {
                grpc_status: event.grpc_status,
                message_headers: event.message_headers.unwrap_or_default(),
            });
        }
        sockets.push(http2::Trace { events });
        annotations.push(markers);
    }
    Ok((http2::read_ordered(sockets)?, annotations))
}
