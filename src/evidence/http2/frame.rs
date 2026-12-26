use super::super::tcp::present;
use super::Mode;
use serde::{Deserialize, Deserializer, Serialize, de};
use std::borrow::Cow;

pub(super) const DEFAULT_WINDOW: u32 = 65_535;
pub(super) const MAX_ID: u32 = 0x7fff_ffff;
pub(super) const MAX_FRAME: u32 = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Client,
    Server,
}

impl<'de> Deserialize<'de> for Side {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(transparent)]
        struct Name<'a>(#[serde(borrow)] Cow<'a, str>);
        let Name(value) = Name::deserialize(d)?;
        match value.as_ref() {
            "client" => Ok(Self::Client),
            "server" => Ok(Self::Server),
            _ => Err(de::Error::custom("expected HTTP/2 sender")),
        }
    }
}

impl Side {
    pub(super) fn peer(self) -> Self {
        match self {
            Self::Client => Self::Server,
            Self::Server => Self::Client,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Frame {
    EndStream {
        stream_id: u32,
        frame: String,
    },
    RstStream {
        stream_id: u32,
        error_code: u32,
    },
    Goaway {
        last_stream_id: u32,
        error_code: u32,
    },
    PushPromise {
        parent_stream_id: u32,
        promised_stream_id: u32,
    },
    Data {
        stream_id: u32,
        data_octets: u32,
        flow_controlled_octets: u32,
        end_stream: bool,
    },
    WindowUpdate {
        stream_id: u32,
        increment_octets: u32,
    },
    SettingsInitialWindowSize {
        initial_window_octets: u32,
        delta_octets: i64,
    },
    // These three labels require a separate observer of complete header blocks.
    RequestHeaders {
        stream_id: u32,
        end_stream: bool,
    },
    ResponseHeaders {
        stream_id: u32,
        status: u16,
        end_stream: bool,
    },
    Trailers {
        stream_id: u32,
    },
}

// Accept tags in any position without buffering a JSON tree for each frame.
// present() rejects explicit null; each variant consumes exactly its fields.
#[derive(Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Fields<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
    #[serde(default, deserialize_with = "present")]
    stream_id: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    frame: Option<String>,
    #[serde(default, deserialize_with = "present")]
    error_code: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    last_stream_id: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    parent_stream_id: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    promised_stream_id: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    data_octets: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    flow_controlled_octets: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    end_stream: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    increment_octets: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    initial_window_octets: Option<u32>,
    #[serde(default, deserialize_with = "present")]
    delta_octets: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    status: Option<u16>,
}

impl Fields<'_> {
    fn into_frame(mut self) -> Option<Frame> {
        let event = match std::mem::take(&mut self.kind).as_ref() {
            "end_stream" => Frame::EndStream {
                stream_id: self.stream_id.take()?,
                frame: self.frame.take()?,
            },
            "rst_stream" => Frame::RstStream {
                stream_id: self.stream_id.take()?,
                error_code: self.error_code.take()?,
            },
            "goaway" => Frame::Goaway {
                last_stream_id: self.last_stream_id.take()?,
                error_code: self.error_code.take()?,
            },
            "push_promise" => Frame::PushPromise {
                parent_stream_id: self.parent_stream_id.take()?,
                promised_stream_id: self.promised_stream_id.take()?,
            },
            "data" => Frame::Data {
                stream_id: self.stream_id.take()?,
                data_octets: self.data_octets.take()?,
                flow_controlled_octets: self.flow_controlled_octets.take()?,
                end_stream: self.end_stream.take()?,
            },
            "window_update" => Frame::WindowUpdate {
                stream_id: self.stream_id.take()?,
                increment_octets: self.increment_octets.take()?,
            },
            "settings_initial_window_size" => Frame::SettingsInitialWindowSize {
                initial_window_octets: self.initial_window_octets.take()?,
                delta_octets: self.delta_octets.take()?,
            },
            "request_headers" => Frame::RequestHeaders {
                stream_id: self.stream_id.take()?,
                end_stream: self.end_stream.take()?,
            },
            "response_headers" => Frame::ResponseHeaders {
                stream_id: self.stream_id.take()?,
                status: self.status.take()?,
                end_stream: self.end_stream.take()?,
            },
            "trailers" => Frame::Trailers {
                stream_id: self.stream_id.take()?,
            },
            _ => return None,
        };
        (self == Self::default()).then_some(event)
    }
}

impl<'de> Deserialize<'de> for Frame {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Fields::deserialize(d)?
            .into_frame()
            .ok_or_else(|| de::Error::custom("invalid HTTP/2 frame fields"))
    }
}

impl Frame {
    pub(in crate::evidence) fn stream_id(&self) -> Option<u32> {
        match *self {
            Self::Goaway { .. }
            | Self::SettingsInitialWindowSize { .. }
            | Self::WindowUpdate { stream_id: 0, .. } => None,
            Self::PushPromise {
                parent_stream_id, ..
            } => Some(parent_stream_id),
            Self::EndStream { stream_id, .. }
            | Self::RstStream { stream_id, .. }
            | Self::Data { stream_id, .. }
            | Self::WindowUpdate { stream_id, .. }
            | Self::RequestHeaders { stream_id, .. }
            | Self::ResponseHeaders { stream_id, .. }
            | Self::Trailers { stream_id } => Some(stream_id),
        }
    }

    pub(super) fn ends(&self) -> bool {
        matches!(
            self,
            Self::EndStream { .. }
                | Self::Trailers { .. }
                | Self::Data {
                    end_stream: true,
                    ..
                }
                | Self::RequestHeaders {
                    end_stream: true,
                    ..
                }
                | Self::ResponseHeaders {
                    end_stream: true,
                    ..
                }
        )
    }
}

pub(super) struct Wire {
    pub initial: u32,
    promised: u32,
}

impl Default for Wire {
    fn default() -> Self {
        Self {
            initial: DEFAULT_WINDOW,
            promised: 0,
        }
    }
}

impl Wire {
    // Validate only what each producer actually retained. No inference about
    // the order of the peer's events, even on a fully framed capture.
    pub fn accept(&mut self, mode: Mode, from: Side, frame: &Frame) -> bool {
        if frame
            .stream_id()
            .is_some_and(|id| !(1..=MAX_ID).contains(&id) || (mode == Mode::Trace && id % 2 == 0))
        {
            return false;
        }
        let server = from == Side::Server;
        let trace = mode == Mode::Trace;
        match *frame {
            Frame::EndStream { ref frame, .. } => {
                !trace && server && (frame == "headers" || frame == "data" && !mode.detailed())
            }
            Frame::RstStream { .. } => true,
            Frame::Goaway { last_stream_id, .. } => (server || trace) && last_stream_id <= MAX_ID,
            Frame::PushPromise {
                parent_stream_id,
                promised_stream_id,
            } => {
                if trace
                    || !server
                    || parent_stream_id % 2 == 0
                    || promised_stream_id > MAX_ID
                    || promised_stream_id % 2 != 0
                    || promised_stream_id <= self.promised
                {
                    return false;
                }
                self.promised = promised_stream_id;
                true
            }
            Frame::Data {
                data_octets,
                flow_controlled_octets,
                ..
            } => {
                mode.detailed()
                    && flow_controlled_octets <= MAX_FRAME
                    && data_octets <= flow_controlled_octets
                    && flow_controlled_octets - data_octets <= 256
            }
            Frame::WindowUpdate {
                increment_octets, ..
            } => mode.detailed() && (1..=MAX_ID).contains(&increment_octets),
            Frame::SettingsInitialWindowSize {
                initial_window_octets,
                delta_octets,
            } => {
                if !mode.detailed()
                    || initial_window_octets > MAX_ID
                    || delta_octets != i64::from(initial_window_octets) - i64::from(self.initial)
                {
                    return false;
                }
                self.initial = initial_window_octets;
                true
            }
            Frame::RequestHeaders { stream_id, .. } => trace && !server && stream_id % 2 == 1,
            Frame::ResponseHeaders {
                status, end_stream, ..
            } => {
                trace
                    && server
                    && matches!(status, 100 | 102..=599)
                    && (status >= 200 || !end_stream)
            }
            Frame::Trailers { .. } => trace,
        }
    }
}
