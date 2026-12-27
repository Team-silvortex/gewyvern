use super::Subject;
use gewyvern_evidence::observations::{object, present};
use serde::{Deserialize, Serialize};

fn valid_sizes(payload: u32, header: Option<u16>) -> bool {
    header.is_none_or(|n| (12..=2047).contains(&n))
        && payload <= 1024 * 1024 - u32::from(header.unwrap_or(0))
}

/// The server-only capture does not identify any client-side operation.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, tag = "type", rename_all = "snake_case")]
pub enum Saved {
    Message {
        payload_bytes: u32,
    },
    HeaderMessage {
        header_bytes: u16,
        payload_bytes: u32,
    },
}

impl Saved {
    pub(super) fn sizes(&self) -> Option<(u32, Option<u16>)> {
        let (payload, header) = match *self {
            Self::Message { payload_bytes } => (payload_bytes, None),
            Self::HeaderMessage {
                payload_bytes,
                header_bytes,
            } => (payload_bytes, Some(header_bytes)),
        };
        valid_sizes(payload, header).then_some((payload, header))
    }
}

pub(super) type Trace = gewyvern_evidence::framed::Events<Marker>;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub order: u32,
    #[serde(deserialize_with = "object")]
    pub frame: Frame,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Frame {
    Subscribe {
        sid: u32,
        #[serde(default)]
        epoch: u32,
        filter: Subject,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        queue: Option<u32>,
    },
    Unsubscribe {
        sid: u32,
        #[serde(default)]
        epoch: u32,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        max_messages: Option<u32>,
    },
    Publish {
        subject: Subject,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        reply_subject: Option<Subject>,
        payload_bytes: u32,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        header_bytes: Option<u16>,
    },
    // Only the independent observer can establish that a PUB is a reply.
    Response {
        subject: Subject,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        request_order: Option<u32>,
        payload_bytes: u32,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        header_bytes: Option<u16>,
    },
    Message {
        sid: u32,
        #[serde(default)]
        epoch: u32,
        subject: Subject,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        reply_subject: Option<Subject>,
        payload_bytes: u32,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        header_bytes: Option<u16>,
        #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
        publish_order: Option<u32>,
    },
    NoResponders {
        sid: u32,
        #[serde(default)]
        epoch: u32,
        subject: Subject,
        request_order: u32,
        status: u16,
        header_bytes: u16,
        payload_bytes: u32,
    },
    Timeout {
        request_order: u32,
    },
}

impl Frame {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Publish {
                subject,
                reply_subject,
                payload_bytes,
                header_bytes,
            }
            | Self::Message {
                subject,
                reply_subject,
                payload_bytes,
                header_bytes,
                ..
            } => {
                subject.concrete()
                    && reply_subject.as_ref().is_none_or(Subject::concrete)
                    && valid_sizes(*payload_bytes, *header_bytes)
            }
            Self::Response {
                subject,
                payload_bytes,
                header_bytes,
                ..
            } => subject.concrete() && valid_sizes(*payload_bytes, *header_bytes),
            Self::NoResponders {
                subject,
                status,
                header_bytes,
                payload_bytes,
                ..
            } => {
                subject.concrete()
                    && *status == 503
                    && *payload_bytes == 0
                    && (16..=2047).contains(header_bytes)
            }
            Self::Unsubscribe { max_messages, .. } => *max_messages != Some(0),
            Self::Subscribe { .. } | Self::Timeout { .. } => true,
        }
    }
}
